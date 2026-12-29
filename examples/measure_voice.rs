use signalsmith_stretch::Stretch;

const SAMPLE_RATE: usize = 48_000;
const BLOCK: usize = 256;

fn main() {
    for config in [None, Some((960, 240)), Some((1920, 480)), Some((2880, 720))] {
        let mut stretch = match config {
            Some((window, interval)) => Stretch::new(1, window, interval),
            None => Stretch::preset_cheaper(1, SAMPLE_RATE as u32),
        };
        stretch.set_transpose_factor_semitones(4.0, None);
        stretch.set_formant_factor_semitones(2.0, true);
        let mut output = Vec::with_capacity(SAMPLE_RATE * 2);
        for block in 0..375 {
            let mut input = [0.0; BLOCK];
            for (index, sample) in input.iter_mut().enumerate() {
                let frame = block * BLOCK + index;
                *sample =
                    (std::f32::consts::TAU * 220.0 * frame as f32 / SAMPLE_RATE as f32).sin() * 0.2;
            }
            let mut shifted = [0.0; BLOCK];
            stretch.process(input, &mut shifted);
            output.extend(shifted);
        }
        let crossings = output[SAMPLE_RATE..2 * SAMPLE_RATE]
            .windows(2)
            .filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0)
            .count();
        println!(
            "{config:?}: input={} output={} frames, positive crossings={} Hz",
            stretch.input_latency(),
            stretch.output_latency(),
            crossings
        );
    }
}
