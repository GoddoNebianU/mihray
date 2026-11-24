#!/usr/bin/env python3
"""Assertions on `mihray-cli notes get` JSON output.

usage:
  notes_assert.py count FILE N
  notes_assert.py equal FILE_A FILE_B
  notes_assert.py contains FILE KEY START
"""
import json
import sys
from pathlib import Path


def notes(path):
    data = json.loads(Path(path).read_text())
    if not data.get("ok"):
        raise SystemExit(f"{path}: not ok: {data}")
    return data.get("notes", [])


def key_of(note):
    return (float(note["start"]), int(note["key"]), float(note["length"]))


cmd = sys.argv[1]
if cmd == "count":
    n = notes(sys.argv[2])
    want = int(sys.argv[3])
    ok = len(n) == want
    print(f"count={len(n)} want={want} -> {'PASS' if ok else 'FAIL'}")
    sys.exit(0 if ok else 1)
if cmd == "equal":
    a = sorted(notes(sys.argv[2]), key=key_of)
    b = sorted(notes(sys.argv[3]), key=key_of)
    ok = a == b
    print(f"notes_equal={ok} a={len(a)} b={len(b)} -> {'PASS' if ok else 'FAIL'}")
    sys.exit(0 if ok else 1)
if cmd == "contains":
    n = notes(sys.argv[2])
    key = int(sys.argv[3])
    start = float(sys.argv[4])
    ok = any(int(x["key"]) == key and abs(float(x["start"]) - start) < 1e-6 for x in n)
    print(f"contains key={key} start={start} -> {'PASS' if ok else 'FAIL'}")
    sys.exit(0 if ok else 1)
raise SystemExit("unknown command")
