"""Estimate rough pitch shift on the V3 speech renders."""

import sys
from pathlib import Path

import numpy as np
from scipy.io import wavfile
from scipy.signal import resample_poly

from analyze_voice import envelope, fundamental


if len(sys.argv) != 2:
    raise SystemExit("Usage: python analyze_multi_voice.py V3_DIRECTORY")
root = Path(sys.argv[1])
for folder in sorted(root.iterdir()):
    if not folder.is_dir():
        continue
    rate, source = wavfile.read(folder / "original.wav")
    if rate != 16000 or source.ndim != 1:
        raise SystemExit(f"Expected a mono 16 kHz source in {folder}")
    source = resample_poly(source.astype(np.float64), 1, 2)
    source_envelope = envelope(source)
    for preset in ("performance", "balanced", "quality"):
        for mode in ("off", "on"):
            path = folder / f"{preset}-{mode}.wav"
            rate, output = wavfile.read(path)
            if rate != 48000 or output.ndim != 1 or output.dtype != np.int16:
                raise SystemExit(f"Unexpected format: {path}")
            output = resample_poly(output.astype(np.float64) / 32768, 1, 6)
            output_envelope = envelope(output)
            scores = []
            for lag in range(81):
                length = min(len(source_envelope), len(output_envelope) - lag)
                scores.append(np.corrcoef(source_envelope[:length], output_envelope[lag : lag + length])[0, 1])
            lag = int(np.argmax(scores))
            shifts = []
            for index in range(0, len(source) - 320, 80):
                out_index = index + lag * 40
                if out_index + 320 > len(output):
                    break
                original_f0 = fundamental(source[index : index + 320])
                output_f0 = fundamental(output[out_index : out_index + 320])
                if original_f0 and output_f0:
                    shifts.append(12 * np.log2(output_f0 / original_f0))
            if not shifts:
                raise SystemExit(f"No voiced frames: {path}")
            print(
                f"{folder.name} {preset} {mode}: envelope lag={lag * 5} ms, "
                f"correlation={scores[lag]:.3f}, voiced frames={len(shifts)}, "
                f"median shift={np.median(shifts):.2f}, p10/p90={np.percentile(shifts, [10, 90])}"
            )
