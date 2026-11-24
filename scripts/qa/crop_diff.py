#!/usr/bin/env python3
"""Compare a crop of two screenshots; exit 0 when the crop is effectively unchanged.

usage: crop_diff.py A.png B.png X0 Y0 X1 Y1 [MAX_RATIO]
"""
import sys

from PIL import Image, ImageChops

if len(sys.argv) < 7:
    raise SystemExit("usage: crop_diff.py A B X0 Y0 X1 Y1 [MAX_RATIO]")
a_path, b_path = sys.argv[1], sys.argv[2]
box = tuple(int(v) for v in sys.argv[3:7])
max_ratio = float(sys.argv[7]) if len(sys.argv) > 7 else 0.02
a = Image.open(a_path).convert("RGB").crop(box)
b = Image.open(b_path).convert("RGB").crop(box)
diff = ImageChops.difference(a, b).convert("L")
hist = diff.histogram()
total = sum(hist)
changed = sum(c for level, c in enumerate(hist) if level > 12)
ratio = changed / total if total else 1.0
bbox = diff.point(lambda v: 255 if v > 12 else 0).getbbox()
print(
    f"crop={box} changed={changed}/{total} ratio={ratio:.5f} "
    f"max={max_ratio:.3f} bbox={bbox} -> {'PASS' if ratio <= max_ratio else 'FAIL'}"
)
sys.exit(0 if ratio <= max_ratio else 1)
