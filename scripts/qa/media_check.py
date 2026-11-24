#!/usr/bin/env python3
"""Validate an exported WAV/MP3: duration, format, and non-silent audio.

usage: media_check.py wav PATH [EXPECTED_SAMPLE_RATE]
       media_check.py mp3 PATH [EXPECTED_SAMPLE_RATE]
"""
import math
import struct
import subprocess
import sys
import wave


def rms_peak(samples):
    if not samples:
        return 0.0, 0
    acc = 0
    peak = 0
    for v in samples:
        acc += v * v
        av = abs(v)
        if av > peak:
            peak = av
    return math.sqrt(acc / len(samples)) / 32768.0, peak


def check_wav(path, expected_sr=None):
    with wave.open(path, "rb") as w:
        channels = w.getnchannels()
        width = w.getsampwidth()
        rate = w.getframerate()
        frames = w.getnframes()
        data = w.readframes(frames)
    expected = frames * channels * width
    assert len(data) == expected, (len(data), expected)
    samples = struct.unpack("<%dh" % (len(data) // 2), data)
    rms, peak = rms_peak(samples)
    ok = channels == 2 and width == 2 and frames > 0 and rms > 1e-6
    if expected_sr is not None:
        ok = ok and rate == int(expected_sr)
    print(
        f"wav channels={channels} width={width} rate={rate} frames={frames} "
        f"rms={rms:.6f} peak={peak} -> {'PASS' if ok else 'FAIL'}"
    )
    return ok


def check_mp3(path, expected_sr=None):
    proc = subprocess.run(
        [
            "ffmpeg",
            "-v",
            "error",
            "-i",
            path,
            "-f",
            "s16le",
            "-ac",
            "2",
            "-ar",
            str(expected_sr or 44100),
            "-",
        ],
        capture_output=True,
        check=True,
    )
    raw = proc.stdout
    samples = struct.unpack("<%dh" % (len(raw) // 2), raw)
    rms, peak = rms_peak(samples)
    duration = len(samples) / 2 / float(expected_sr or 44100)
    ok = len(raw) > 0 and rms > 1e-6 and duration > 0
    print(
        f"mp3 samples={len(samples)} rate={expected_sr or 44100} "
        f"duration={duration:.3f}s rms={rms:.6f} peak={peak} -> {'PASS' if ok else 'FAIL'}"
    )
    return ok


if __name__ == "__main__":
    if len(sys.argv) < 3:
        raise SystemExit("usage: media_check.py wav|mp3 PATH [EXPECTED_SR]")
    kind, path = sys.argv[1], sys.argv[2]
    sr = int(sys.argv[3]) if len(sys.argv) > 3 else None
    if kind == "wav":
        good = check_wav(path, sr)
    elif kind == "mp3":
        good = check_mp3(path, sr)
    else:
        raise SystemExit("format must be wav or mp3")
    sys.exit(0 if good else 1)
