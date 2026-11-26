#!/usr/bin/env bash
# Held piano key: mouse-down sustains and highlights a key until mouse-up.
set -euo pipefail

OUTDIR="${1:?usage: key-hold.sh <artifact-dir>}"
# shellcheck disable=SC1090
source "$OUTDIR/state.env"
SHOT="bash $QA_DIR/shot.sh"
X="python3 $QA_DIR/xin.py"

sleep 1

# Ensure the playlist is visible, then open the first clip's pattern in the roll.
$X click 25 57
sleep 0.5
$X dclick 560 144
sleep 0.8

# Hover the key before the baseline screenshot so hover is identical in all frames;
# only the held-key highlight can then change the keys crop.
$X move 370 300
sleep 0.3
$SHOT "$OUTDIR/00-piano-roll.png" "$OUTDIR/state.env"

# Hold a piano key for 1.5 s and capture at 1.0 s: the 0.18 s flash is long gone,
# so only the sustained held-key highlight keeps the keys crop different.
$X hold 370 300 1.5 &
HOLD_PID=$!
sleep 1.0
$SHOT "$OUTDIR/01-held.png" "$OUTDIR/state.env"
wait "$HOLD_PID"
sleep 0.3
$SHOT "$OUTDIR/02-released.png" "$OUTDIR/state.env"

python3 - "$OUTDIR" <<'PY'
import sys

from PIL import Image, ImageChops

OUTDIR = sys.argv[1]
KEYS_CROP = (348, 200, 410, 500)


def keys(path):
    with Image.open(path) as image:
        return image.convert("RGB").crop(KEYS_CROP)


idle = keys(f"{OUTDIR}/00-piano-roll.png")
held = keys(f"{OUTDIR}/01-held.png")
released = keys(f"{OUTDIR}/02-released.png")

for label, first, second in (
    ("held-vs-idle", idle, held),
    ("released-vs-held", held, released),
):
    bbox = ImageChops.difference(first, second).getbbox()
    if bbox is None:
        raise SystemExit(f"FAIL: {label} keys crop is identical")
    print(f"[key-hold] {label} diff bbox={bbox}")
PY

echo "[key-hold] PASS"
