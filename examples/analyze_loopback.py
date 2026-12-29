"""Analyze one capture_loopback run; offset must come from its console output."""

import sys
from pathlib import Path

import numpy as np


if len(sys.argv) != 3:
    raise SystemExit("Usage: python analyze_loopback.py PREFIX FIRST_B_MINUS_A_NS")
prefix = Path(sys.argv[1])
offset_seconds = int(sys.argv[2]) / 1e9


def load(suffix):
    filename = Path(f"{prefix}-{suffix}.f32")
    samples = np.fromfile(filename, dtype="<f4")
    times = np.fromfile(f"{filename}.ns", dtype="<u8").astype(np.float64) / 1e9
    if len(samples) != len(times) or len(times) < 48000:
        raise SystemExit(f"Invalid capture {filename}")
    differences = np.diff(times)
    if np.any(differences <= 0) or np.max(differences) > 0.002:
        raise SystemExit(f"Non-monotonic timestamps or gap greater than 2 ms in {filename}")
    return samples, times


a, ta = load("a")
b, tb = load("b")
tb += offset_seconds
start, end = max(ta[0], tb[0]), min(ta[-1], tb[-1])
if end - start < 2:
    raise SystemExit("Captures do not overlap sufficiently")
grid = np.arange(start, end, 1 / 8000)
a = np.interp(grid, ta, a)
b = np.interp(grid, tb, b)


def envelope(samples):
    length = len(samples) // 40
    return np.sqrt(np.mean(samples[: length * 40].reshape(length, 40) ** 2, axis=1))


a, b = envelope(a), envelope(b)
delays = []
for index in range(0, len(a) - 260, 200):
    reference = a[index : index + 200]
    if reference.std() < 0.0005:
        continue
    scores = [np.corrcoef(reference, b[index + lag : index + lag + 200])[0, 1] for lag in range(61)]
    if not np.isfinite(scores).any():
        continue
    lag = int(np.nanargmax(scores))
    if 0 < lag < 60 and scores[lag] >= 0.5:
        delays.append(lag * 5)
if not delays:
    raise SystemExit("No sufficiently correlated speech windows")
print(f"Accepted windows: {len(delays)}; delays in ms: {delays}")
print(f"p50/p95 in ms: {np.percentile(delays, [50, 95])}")
print("CPAL timestamps estimate device buffering; this does not calibrate BlackHole input bias.")
