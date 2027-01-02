//! The three MeanVC 2 networks, run with ONNX Runtime loaded from a library at run time.

use std::path::Path;

use ort::{inputs, memory::Allocator, session::Session, value::Tensor};

use crate::dsp::{MEL_BINS, SPEC_BINS};
use crate::stream::{Error, Model, Reset, BN};

const STEPS: usize = 3;
const KEEP: usize = 100; // mel frames the voice model remembers; more makes it slower and slower
const ATT: [usize; 4] = [6, 4, 8, 128];
const CNN: [usize; 4] = [6, 1, 256, 8];

pub struct Onnx {
    content: Session,
    dit: Session,
    vocoder: Session,
    speaker: Vec<f32>,
    att: Vec<f32>,
    cnn: Vec<f32>,
    keys: Vec<f32>,
    values: Vec<f32>,
    cached: usize,
}

fn session(folder: &Path, name: &str) -> Result<Session, Error> {
    Ok(Session::builder()?
        .with_intra_threads(4)?
        .commit_from_file(folder.join(name))?)
}

fn floats<const N: usize>(shape: [usize; N], data: &[f32]) -> Result<Tensor<f32>, Error> {
    Ok(Tensor::from_array((shape, data.to_vec()))?)
}

/// The voice model's cache, which has no frames before the first chunk.
fn cache(frames: usize, data: &[f32]) -> Result<Tensor<f32>, Error> {
    if frames == 0 {
        return Ok(Tensor::new(&Allocator::default(), [4_usize, 1, 2, 0, 64])?);
    }
    floats([4, 1, 2, frames, 64], data)
}

fn number(value: i64) -> Result<Tensor<i64>, Error> {
    Ok(Tensor::from_array(([0_usize; 0], vec![value]))?)
}

/// The 256 numbers that describe a voice, from 16 kHz audio in -1..1. The network that makes
/// them is the largest of all and is needed only here, so it can run ahead of time.
pub fn voice_print(library: &Path, speaker: &Path, voice: &[f32]) -> Result<Vec<f32>, Error> {
    ort::init_from(library.to_string_lossy().into_owned()).commit()?;
    let mut model = Session::builder()?
        .with_intra_threads(4)?
        .commit_from_file(speaker)?;
    let wave: Vec<f32> = voice.iter().map(|x| x * (32768.0 / 32767.0)).collect();
    let out = model.run(inputs!["wave" => floats([1, wave.len()], &wave)?])?;
    Ok(out[0].try_extract_tensor::<f32>()?.1.to_vec())
}

impl Onnx {
    /// `library` is `libonnxruntime.dylib`; `folder` holds the int8 models; `voice` is a [`voice_print`].
    pub fn load(library: &Path, folder: &Path, voice: Vec<f32>) -> Result<Self, Error> {
        ort::init_from(library.to_string_lossy().into_owned()).commit()?;
        Ok(Self {
            content: session(folder, "content_160ms.onnx")?,
            dit: session(folder, "dit_120ms.onnx")?,
            vocoder: session(folder, "vocoder.onnx")?,
            speaker: voice,
            att: vec![0.0; ATT.iter().product()],
            cnn: vec![0.0; CNN.iter().product()],
            keys: Vec::new(),
            values: Vec::new(),
            cached: 0,
        })
    }
}

/// The last `keep` of `have` frames in each of the cache's 8 blocks of 64 values per frame.
fn newest(cache: &[f32], have: usize, keep: usize) -> Vec<f32> {
    cache
        .chunks_exact(have * 64)
        .flat_map(|block| &block[(have - keep) * 64..])
        .copied()
        .collect()
}

impl Reset for Onnx {
    fn reset(&mut self) {
        self.att.fill(0.0);
        self.cnn.fill(0.0);
        self.keys.clear();
        self.values.clear();
        self.cached = 0;
    }
}

impl Model for Onnx {
    fn content(&mut self, fbank: &[f32], offset: i64) -> Result<Vec<f32>, Error> {
        let out = self.content.run(inputs![
            "fbank" => floats([1, fbank.len() / MEL_BINS, MEL_BINS], fbank)?,
            "offset" => number(offset)?,
            "att_cache" => floats(ATT, &self.att)?,
            "cnn_cache" => floats(CNN, &self.cnn)?,
        ])?;
        self.att = out[1].try_extract_tensor::<f32>()?.1.to_vec();
        self.cnn = out[2].try_extract_tensor::<f32>()?.1.to_vec();
        Ok(out[0].try_extract_tensor::<f32>()?.1.to_vec())
    }

    fn mel(&mut self, x: &mut [f32], cond: &[f32], offset: i64) -> Result<(), Error> {
        let frames = x.len() / MEL_BINS;
        let time = |i: usize| (1.0 - i as f64 / STEPS as f64) as f32; // as numpy.linspace
        for i in 0..STEPS {
            let out = self.dit.run(inputs![
                "x" => floats([1, frames, MEL_BINS], x)?,
                "t" => floats([1], &[time(i)])?,
                "r" => floats([1], &[time(i + 1)])?,
                "cond" => floats([1, frames, BN], cond)?,
                "spk" => floats([1, self.speaker.len()], &self.speaker)?,
                "offset" => number(offset)?,
                "k_cache" => cache(self.cached, &self.keys)?,
                "v_cache" => cache(self.cached, &self.values)?,
            ])?;
            for (value, change) in x.iter_mut().zip(out[0].try_extract_tensor::<f32>()?.1) {
                *value -= (time(i) - time(i + 1)) * change;
            }
            // Only the last step's cache carries over to the next chunk.
            if i == STEPS - 1 {
                let (shape, keys) = out[1].try_extract_tensor::<f32>()?;
                let have = shape[3] as usize;
                let keep = have.min(KEEP);
                self.keys = newest(keys, have, keep);
                self.values = newest(out[2].try_extract_tensor::<f32>()?.1, have, keep);
                self.cached = keep;
            }
        }
        Ok(())
    }

    fn vocode(&mut self, mel: &[f32]) -> Result<(Vec<f32>, Vec<f32>), Error> {
        let frames = mel.len() / MEL_BINS;
        let mut channels = vec![0.0; mel.len()];
        for t in 0..frames {
            for m in 0..MEL_BINS {
                channels[m * frames + t] = (mel[t * MEL_BINS + m] + 1.0) / 2.0;
            }
        }
        let out = self
            .vocoder
            .run(inputs!["mel" => floats([1, MEL_BINS, frames], &channels)?])?;
        let re = out[0].try_extract_tensor::<f32>()?.1.to_vec();
        debug_assert_eq!(re.len() % SPEC_BINS, 0);
        Ok((re, out[1].try_extract_tensor::<f32>()?.1.to_vec()))
    }
}
