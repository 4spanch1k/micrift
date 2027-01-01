//! Runs the DSP on raw little-endian f32 files so it can be compared with the Python version.
//!     cargo run --release --example dsp_dump -- <folder with wave.f32, re.f32, im.f32>

use std::{env, fs, path::PathBuf};

fn main() {
    let dir = PathBuf::from(env::args().nth(1).expect("folder"));
    let read = |name: &str| -> Vec<f32> {
        fs::read(dir.join(name))
            .expect(name)
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect()
    };
    let write = |name: &str, data: Vec<f32>| {
        let bytes: Vec<u8> = data.iter().flat_map(|x| x.to_le_bytes()).collect();
        fs::write(dir.join(name), bytes).expect(name);
    };
    write(
        "fbank.rust.f32",
        micrift_meanvc::dsp::fbank(&read("wave.f32")),
    );
    write(
        "istft.rust.f32",
        micrift_meanvc::dsp::istft(&read("re.f32"), &read("im.f32")),
    );
}
