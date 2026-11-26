#!/usr/bin/env python3
"""Write a deterministic mihray QA project: two tracks + valid format-0 SMFs.

Usage: python3 fixture.py <project-dir>

The project is always written under the caller-provided directory, so runs
never touch the repository's project.json or /tmp/mihray_demo.
"""
import json
import os
import struct
import sys


def vlq(n: int) -> bytes:
    """Variable-length quantity (SMF delta times)."""
    out = [n & 0x7F]
    n >>= 7
    while n:
        out.append((n & 0x7F) | 0x80)
        n >>= 7
    return bytes(reversed(out))


def smf(notes, bpm=120.0, ppq=480) -> bytes:
    """Format 0, one track, tempo meta + note on/off pairs + EndOfTrack.

    notes: list of (tick, key, velocity, length_ticks)
    """
    tempo = int(round(60_000_000 / bpm))
    events = [(0, b"\xFF\x51\x03" + tempo.to_bytes(3, "big"))]
    for start, key, vel, length in notes:
        events.append((start, bytes([0x90, key & 0x7F, vel & 0x7F])))
        events.append((start + length, bytes([0x80, key & 0x7F, 0])))
    # At equal ticks, note-offs sort before note-ons.
    events.sort(key=lambda e: (e[0], 0 if e[1][0] == 0x80 else 1))

    track = bytearray()
    prev = 0
    for tick, data in events:
        track += vlq(tick - prev) + data
        prev = tick
    end = max([e[0] for e in events] + [0]) + 1
    track += vlq(end - prev) + b"\xFF\x2F\x00"

    header = b"MThd" + struct.pack(">IHHH", 6, 0, 1, ppq)
    return header + b"MTrk" + struct.pack(">I", len(track)) + bytes(track)


def write(path: str, data: bytes) -> None:
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(data)


def main(root: str) -> None:
    root = os.path.abspath(root)
    os.makedirs(root, exist_ok=True)

    # a.mid: C4 E4 G4, one beat each at 120 bpm.
    a = [(0, 60, 100, 480), (480, 64, 90, 480), (960, 67, 80, 480)]
    # b.mid: low bass line C2 G2 A#2.
    b = [(0, 36, 100, 960), (960, 43, 90, 960), (1920, 46, 80, 480)]
    write(os.path.join(root, "midi", "a.mid"), smf(a))
    write(os.path.join(root, "midi", "b.mid"), smf(b))

    project = {
        "version": 2,
        "soundfont": "/usr/share/soundfonts/FluidR3_GM.sf2",
        "loop_playback": False,
        "bpm": 120.0,
        "key": "C",
        "channels": [
            {
                "id": 0,
                "name": "Piano",
                "midi_channel": 0,
                "program": 0,
                "volume": 0.8,
                "pan": 0.0,
                "muted": False,
                "solo": False,
                "articulation": "sustain",
            },
            {
                "id": 1,
                "name": "Bass",
                "midi_channel": 1,
                "program": 32,
                "volume": 0.7,
                "pan": 0.0,
                "muted": False,
                "solo": False,
                "articulation": "sustain",
            },
        ],
        "patterns": [
            {"id": 0, "name": "verse", "file": "midi/a.mid"},
            {"id": 1, "name": "bassline", "file": "midi/b.mid"},
        ],
        "tracks": [
            {
                "id": 0,
                "name": "Piano",
                "muted": False,
                "solo": False,
                "linked_channel": 0,
                "clips": [
                    {"pattern": 0, "start": 0.0, "length": None, "offset": 0.0, "muted": False}
                ],
            },
            {
                "id": 1,
                "name": "Bass",
                "muted": False,
                "solo": False,
                "linked_channel": 1,
                "clips": [
                    {"pattern": 1, "start": 6.0, "length": None, "offset": 0.0, "muted": False}
                ],
            },
        ],
    }
    with open(os.path.join(root, "project.json"), "w") as f:
        json.dump(project, f, indent=2)
        f.write("\n")
    print(root)


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "/tmp/mihray_qa/fixture")
