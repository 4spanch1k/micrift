use signalsmith_stretch::Stretch;
use std::{env, error::Error, fs, io::Write};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().collect();
    if args.len() != 5 {
        return Err(
            "Usage: render_voice INPUT.f32 OUTPUT.f32 WINDOW INTERVAL (0 0 = cheaper preset)"
                .into(),
        );
    }
    let window: usize = args[3].parse()?;
    let interval: usize = args[4].parse()?;
    let mut stretch = if window == 0 && interval == 0 {
        Stretch::preset_cheaper(1, 48_000)
    } else if (256..=8192).contains(&window) && (64..=window / 2).contains(&interval) {
        Stretch::new(1, window, interval)
    } else {
        return Err("Invalid window or interval".into());
    };
    stretch.set_transpose_factor_semitones(4.0, None);
    stretch.set_formant_factor_semitones(2.0, true);
    let bytes = fs::read(&args[1])?;
    if bytes.len() % 4 != 0 {
        return Err("Input must contain mono little-endian f32 samples".into());
    }
    let mut samples: Vec<f32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    let latency = stretch.input_latency() + stretch.output_latency();
    samples.resize((samples.len() + latency).div_ceil(256) * 256, 0.0);
    let mut output = fs::File::create(&args[2])?;
    for block in samples.as_chunks::<256>().0 {
        let mut processed = [0.0; 256];
        stretch.process(block, &mut processed);
        for sample in processed {
            output.write_all(&sample.to_le_bytes())?;
        }
    }
    println!(
        "input/output latency: {}/{} frames",
        stretch.input_latency(),
        stretch.output_latency()
    );
    Ok(())
}
