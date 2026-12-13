#!/usr/bin/env bash
# Playlist horizontal scroll: a clip whose start scrolls left of the viewport
# must stay hard-clipped inside the lane and never paint over the gutter.
set -euo pipefail

OUTDIR="${1:?usage: playlist-scroll.sh <artifact-dir>}"
# shellcheck disable=SC1090
source "$OUTDIR/state.env"
SHOT="bash $QA_DIR/shot.sh"
X="python3 $QA_DIR/xin.py"

sleep 1
$X move 1200 600
$SHOT "$OUTDIR/00-initial.png" "$OUTDIR/state.env"

# Zoom in three times, then drag the horizontal scrollbar far right so the
# clip's start moves left of the lane's left edge (into the gutter space).
$X click 585 107
$X click 585 107
$X click 585 107
sleep 0.5
$X drag 700 670 1150 670
$X move 1200 600
sleep 0.5
$SHOT "$OUTDIR/01-scrolled.png" "$OUTDIR/state.env"

# The track-list gutter (crop 346,121 -> 510,300) must be pixel-identical:
# before the fix the scrolled clip fill bleeds into this region.
python3 - "$OUTDIR/00-initial.png" "$OUTDIR/01-scrolled.png" <<'PY'
from PIL import Image, ImageChops
import sys

CROP = (346, 121, 510, 300)
before = Image.open(sys.argv[1]).convert("RGB").crop(CROP)
after = Image.open(sys.argv[2]).convert("RGB").crop(CROP)
diff = ImageChops.difference(before, after)
bbox = diff.getbbox()
assert bbox is None, f"gutter changed after scroll: bbox={bbox}"
print("[playlist-scroll] gutter crop is pixel-identical")
PY

echo "[playlist-scroll] PASS"
