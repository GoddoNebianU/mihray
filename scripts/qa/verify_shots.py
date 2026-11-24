#!/usr/bin/env python3
"""Validate two window screenshots from a QA scenario.

Usage: python3 verify_shots.py <initial.png> <after.png>

Fails unless both PNGs decode, are >10 kB, have mean luminance >5 and
variance >0, and differ (ImageChops bounding box is not None).
"""
import os
import sys

from PIL import Image, ImageChops, ImageStat

MIN_BYTES = 10 * 1024
MIN_MEAN = 5.0


def luminance_stats(path):
    with Image.open(path) as im:
        im.load()
        gray = im.convert("L")
        stat = ImageStat.Stat(gray)
        return im.size, stat.mean[0], stat.var[0]


def main():
    if len(sys.argv) != 3:
        print(__doc__, file=sys.stderr)
        return 2
    first, second = sys.argv[1], sys.argv[2]
    failures = []

    for path in (first, second):
        size_bytes = os.path.getsize(path)
        dims, mean, var = luminance_stats(path)
        print(
            f"{os.path.basename(path)}: bytes={size_bytes} size={dims[0]}x{dims[1]} "
            f"mean={mean:.2f} variance={var:.2f}"
        )
        if size_bytes <= MIN_BYTES:
            failures.append(f"{path}: file size {size_bytes} <= {MIN_BYTES}")
        if mean <= MIN_MEAN:
            failures.append(f"{path}: mean luminance {mean:.2f} <= {MIN_MEAN}")
        if var <= 0:
            failures.append(f"{path}: variance {var:.2f} <= 0")

    with Image.open(first) as a, Image.open(second) as b:
        diff = ImageChops.difference(a.convert("RGB"), b.convert("RGB"))
        bbox = diff.getbbox()
        hist = diff.convert("L").histogram()
        changed = a.size[0] * a.size[1] - hist[0]
    print(f"diff: bbox={bbox} changed_pixels={changed}")
    if bbox is None:
        failures.append("screenshots are identical (diff bbox is None)")

    if failures:
        for failure in failures:
            print(f"FAIL: {failure}", file=sys.stderr)
        return 1
    print("PASS: both screenshots are non-black and differ")
    return 0


if __name__ == "__main__":
    sys.exit(main())
