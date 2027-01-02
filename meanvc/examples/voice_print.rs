//! Turns a voice sample (raw 16 kHz little-endian f32) into the voice print the app loads.
//!     cargo run --release --example voice_print -- <libonnxruntime> <speaker.onnx> <voice.f32> <spk.f32>

use std::{env, fs, path::Path};

use micrift_meanvc::{onnx::voice_print, stream::Error};

fn main() -> Result<(), Error> {
    let args: Vec<String> = env::args().skip(1).collect();
    let [library, speaker, voice, output] = &args[..] else {
        return Err("expected: library speaker.onnx voice.f32 spk.f32".into());
    };
    let samples: Vec<f32> = fs::read(voice)?
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    let print = voice_print(Path::new(library), Path::new(speaker), &samples)?;
    let bytes: Vec<u8> = print.iter().flat_map(|x| x.to_le_bytes()).collect();
    fs::write(output, bytes)?;
    Ok(())
}
