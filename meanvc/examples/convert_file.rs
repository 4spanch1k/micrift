//! Converts raw 16 kHz little-endian f32 audio the way live audio would be processed, and times it.
//!     cargo run --release --example convert_file -- <libonnxruntime> <models> <voice.f32> <in.f32> <out.f32>

use std::{env, fs, path::Path, time::Instant};

use micrift_meanvc::{
    onnx::{voice_print, Onnx},
    stream::Error,
    stream::Stream,
};

fn read(path: &str) -> Result<Vec<f32>, Error> {
    Ok(fs::read(path)?
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect())
}

fn main() -> Result<(), Error> {
    let args: Vec<String> = env::args().skip(1).collect();
    let [library, models, voice, input, output] = &args[..] else {
        return Err("expected: library models voice.f32 in.f32 out.f32".into());
    };
    let (library, models) = (Path::new(library), Path::new(models));
    let print = voice_print(library, &models.join("speaker.onnx"), &read(voice)?)?;
    let model = Onnx::load(library, models, print)?;
    let mut stream = Stream::new(model);
    let mut audio = read(input)?;
    audio.extend([0.0; 8000]);
    let (mut out, mut times) = (Vec::new(), Vec::new());
    for piece in audio.chunks(160) {
        let began = Instant::now();
        let converted = stream.feed(piece)?;
        if !converted.is_empty() {
            times.push(began.elapsed().as_secs_f64() * 1000.0);
            out.extend(converted);
        }
    }
    times.sort_by(f64::total_cmp);
    println!(
        "{:.0} s in; each 120 ms piece computed in median {:.0} ms, p99 {:.0} ms",
        audio.len() as f64 / 16000.0,
        times[times.len() / 2],
        times[times.len() * 99 / 100]
    );
    let bytes: Vec<u8> = out.iter().flat_map(|x| x.to_le_bytes()).collect();
    fs::write(output, bytes)?;
    Ok(())
}
