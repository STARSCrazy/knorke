"""Prepare three isolated, licensed vocal takes for the playground (Python + FFmpeg)."""
from array import array
import argparse
import math
from pathlib import Path
import subprocess
import sys

RATE = 48000
BLOCK = RATE // 100
LENGTH = 0.36


def decode(args, data=None):
    cmd = ["ffmpeg", "-v", "error", *args, "-ac", "1", "-ar", str(RATE), "-f", "f32le", "-"]
    samples = array("f", subprocess.check_output(cmd, input=data))
    if sys.byteorder != "little":
        samples.byteswap()
    return samples


def rms(samples):
    return math.sqrt(sum(x * x for x in samples) / max(1, len(samples)))


def detect(samples):
    # Estimate the noise floor from the quietest fifth of the 10 ms windows.
    energy = [rms(samples[i:i + BLOCK]) for i in range(0, len(samples), BLOCK)]
    if not energy:
        raise ValueError("Empty file")
    threshold = max(sorted(energy)[len(energy) // 5] * 4, max(energy) * 0.06, 0.0001)
    runs = []
    for i, level in enumerate(energy):
        if level < threshold:
            continue
        if not runs or i - runs[-1][1] > 14:
            runs.append([i, i])
        else:
            runs[-1][1] = i
    return [(max(0, a - 3), min(len(energy), b + 8)) for a, b in runs if b - a >= 6]


def prepare(segment):
    speed = len(segment) / (RATE * LENGTH)
    if not 0.5 <= speed <= 2.0:
        raise ValueError("Choose an isolated take lasting 180 to 720 ms")
    if sys.byteorder != "little":
        segment.byteswap()
    samples = decode(["-f", "f32le", "-ar", str(RATE), "-ac", "1", "-i", "-",
                      "-af", f"atempo={speed:.6f}"], segment.tobytes())
    n = round(LENGTH * RATE)
    samples = samples[:n]
    samples.extend([0.] * (n - len(samples)))
    for i in range(n):
        fade = min(1., i / (RATE * 0.024), (n - 1 - i) / (RATE * 0.08))
        samples[i] *= fade * fade * (3 - 2 * fade)
    if rms(samples) < 0.0001:
        raise ValueError("Silent take")
    gain = min(0.10 / rms(samples), 0.78 / max(map(abs, samples)))
    result = array("h", (round(x * gain * 32767) for x in samples))
    if sys.byteorder != "little":
        result.byteswap()
    return result.tobytes()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--takes", nargs=3, type=int, default=[1, 2, 3])
    args = parser.parse_args()
    samples = decode(["-i", str(args.source), "-af", "highpass=f=105,lowpass=f=9700"])
    runs = detect(samples)
    print("Detected (seconds)", [(a / 100, b / 100) for a, b in runs])
    if len(set(args.takes)) < 3 or any(i < 1 or i > len(runs) for i in args.takes):
        parser.error("Choose three different detected takes, numbered from 1")
    clips = []
    for i in args.takes:
        a, b = runs[i - 1]
        clips.append(prepare(samples[a * BLOCK:b * BLOCK]))
    args.output.mkdir(parents=True, exist_ok=True)
    paths = [args.output / f"voice{i}.pcm" for i in range(len(clips))]
    if any(p.exists() for p in paths):
        parser.error("Output already exists. Choose a new directory.")
    for path, data in zip(paths, clips):
        with path.open("xb") as f:
            f.write(data)


if __name__ == "__main__":
    main()
