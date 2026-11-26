#!/usr/bin/env bash
# Explicit clip length is authoritative: an empty pattern's clip can be
# resized and keeps its new length instead of clamping to the pattern end.
set -euo pipefail

OUTDIR="${1:?usage: clip-length.sh <artifact-dir>}"
# shellcheck disable=SC1090
source "$OUTDIR/state.env"
REPO_ROOT="$(cd "$QA_DIR/../.." && pwd)"
CLI="$REPO_ROOT/target/debug/mihray-cli"
SHOT="bash $QA_DIR/shot.sh"
X="python3 $QA_DIR/xin.py"

# An empty pattern plus a lane and a 6-beat clip starting at beat 10.
"$CLI" -p "$PROJECT" pattern add --name Empty >/dev/null
"$CLI" -p "$PROJECT" track add --name EmptyLane >/dev/null
"$CLI" -p "$PROJECT" clip add --track EmptyLane --pattern Empty --start 10 --length 6 >/dev/null

# Wait for the 100 ms watcher to pick the new lane/clip up.
sleep 0.8
$X move 1200 600
$SHOT "$OUTDIR/00-empty-clip.png" "$OUTDIR/state.env"

# Drag the clip's right edge +64 px (2 beats at 32 ppb) from 6 to 8 beats.
$X drag 1022 255 1086 255
$X move 1200 600
sleep 0.8
$SHOT "$OUTDIR/01-resized-clip.png" "$OUTDIR/state.env"

python3 - "$PROJECT" "$OUTDIR/00-empty-clip.png" "$OUTDIR/01-resized-clip.png" <<'PY'
import json
import sys

from PIL import Image, ImageChops

project = json.load(open(sys.argv[1]))
lane = next(track for track in project["tracks"] if track["name"] == "EmptyLane")
assert len(lane["clips"]) == 1, lane["clips"]
length = lane["clips"][0]["length"]
assert length == 8.0, f"explicit clip length clamped: {length}"
print("[clip-length] EmptyLane clip length =", length)

before = Image.open(sys.argv[2]).convert("RGB")
after = Image.open(sys.argv[3]).convert("RGB")
assert ImageChops.difference(before, after).getbbox() is not None, "resize not visible"
PY

echo "[clip-length] PASS"
