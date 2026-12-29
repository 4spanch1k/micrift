"""Compare rendered LibriSpeech files using a rough envelope and pitch tracker."""

import sys
from pathlib import Path

import numpy as np
from scipy.io import wavfile
from scipy.signal import correlate, resample_poly


def envelope(samples):
    count = len(samples) // 40
    return np.sqrt(np.mean(samples[: count * 40].reshape(count, 40) ** 2, axis=1))


def fundamental(samples):
    samples = samples - np.mean(samples)
    if np.sqrt(np.mean(samples * samples)) < 0.003:
        return None
    samples = samples * np.hanning(len(samples))
    correlation = correlate(samples, samples, mode="full", method="fft")[len(samples) - 1 :]
    if correlation[0] == 0:
        return None
    correlation /= correlation[0]
    lag = 18 + np.argmax(correlation[18:115])
    return 8000 / lag if correlation[lag] >= 0.6 else None


def main():
    if len(sys.argv) != 2:
        raise SystemExit("Usage: python analyze_voice.py DIRECTORY")

    folder = Path(sys.argv[1])
    rate, original = wavfile.read(folder / "1688-142285-0007.wav")
    if rate != 16000 or original.ndim != 1:
        raise SystemExit("Expected the mono 16 kHz LibriSpeech source")
    original = resample_poly(original.astype(np.float64), 1, 2)
    reference = envelope(original)

    for name in ("preset", "960-240", "1920-480", "2880-720"):
        rate, output = wavfile.read(folder / f"speech-{name}.wav")
        if rate != 48000 or output.ndim != 1 or output.dtype != np.int16:
            raise SystemExit(f"Unexpected format: speech-{name}.wav")
        output = resample_poly(output.astype(np.float64) / 32768, 1, 6)
        output_envelope = envelope(output)
        scores = []
        for shift in range(81):
            length = min(len(reference), len(output_envelope) - shift)
            scores.append(np.corrcoef(reference[:length], output_envelope[shift : shift + length])[0, 1])
        delay = int(np.argmax(scores))
        shifts = []
        for start in range(0, len(original) - 320, 80):
            output_start = start + delay * 40
            if output_start + 320 > len(output):
                break
            source_f0 = fundamental(original[start : start + 320])
            output_f0 = fundamental(output[output_start : output_start + 320])
            if source_f0 and output_f0:
                shifts.append(12 * np.log2(output_f0 / source_f0))
        if not shifts:
            raise SystemExit(f"No voiced frames found for {name}")
        print(
            f"{name}: envelope lag={delay * 5} ms, correlation={scores[delay]:.3f}, "
            f"voiced frames={len(shifts)}, median shift={np.median(shifts):.2f} semitones, "
            f"p10/p90={np.percentile(shifts, [10, 90])}"
        )


if __name__ == "__main__":
    main()
