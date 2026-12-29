use signalsmith_stretch::Stretch;
use std::{env, error::Error, fs, io::Write};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().collect();
    if !(5..=7).contains(&args.len()) {
        return Err(
            "Usage: render_voice INPUT.f32 OUTPUT.f32 WINDOW INTERVAL [256|480] [--denoise]".into(),
        );
    }
    let block_size = if args.len() >= 6 {
        args[5].parse()?
    } else {
        256
    };
    let denoise = args.get(6).is_some_and(|arg| arg == "--denoise");
    if ![256, 480].contains(&block_size)
        || (args.len() == 7 && !denoise)
        || (denoise && block_size != 480)
    {
        return Err("Use block size 256 or 480; denoise requires 480".into());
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
    samples.resize(
        (samples.len() + latency + if denoise { 480 } else { 0 }).div_ceil(block_size) * block_size,
        0.0,
    );
    let mut noise = denoise.then(nnnoiseless::DenoiseState::new);
    let mut output = fs::File::create(&args[2])?;
    for block in samples.chunks(block_size) {
        let mut source = [0.0; 480];
        source[..block_size].copy_from_slice(block);
        if let Some(state) = noise.as_mut() {
            let mut input = [0.0; 480];
            let mut output = [0.0; 480];
            for (dst, sample) in input.iter_mut().zip(source) {
                *dst = sample.clamp(-1.0, 32767.0 / 32768.0) * 32768.0;
            }
            state.process_frame(&mut output, &input);
            for (sample, denoised) in source.iter_mut().zip(output) {
                *sample = denoised / 32768.0;
            }
        }
        let mut processed = [0.0; 480];
        stretch.process(&source[..block_size], &mut processed[..block_size]);
        for sample in &processed[..block_size] {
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
