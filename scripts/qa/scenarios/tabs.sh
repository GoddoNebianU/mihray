#!/usr/bin/env bash
# Piano-roll tabs: the old 返回播放列表 button is gone, and the 播放列表 tab
# still closes the editor. Tab coordinates may need calibration on the first run.
set -euo pipefail

OUTDIR="${1:?usage: tabs.sh <artifact-dir>}"
# shellcheck disable=SC1090
source "$OUTDIR/state.env"
SHOT="bash $QA_DIR/shot.sh"
X="python3 $QA_DIR/xin.py"

sleep 1
# Open the first clip's pattern in the piano roll.
$X dclick 560 178
sleep 0.8
# Park the pointer on the canvas so hover previews match in 00 and 01.
$X move 900 600
sleep 0.3
$SHOT "$OUTDIR/00-piano-roll.png" "$OUTDIR/state.env"

# This position held the removed 返回播放列表 button; it must be a no-op.
$X click 1200 105
$X move 900 600
sleep 0.5
$SHOT "$OUTDIR/01-old-button.png" "$OUTDIR/state.env"
if ! python3 "$QA_DIR/crop_diff.py" "$OUTDIR/00-piano-roll.png" "$OUTDIR/01-old-button.png" 345 70 1270 700 0.001; then
    echo "[tabs] FAIL: clicking the old 返回播放列表 position changed the editor area" >&2
    exit 1
fi

# The 播放列表 tab still closes the editor and returns to the playlist.
$X click 25 78
$X move 900 600
sleep 0.6
$SHOT "$OUTDIR/02-playlist.png" "$OUTDIR/state.env"
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/00-piano-roll.png" "$OUTDIR/02-playlist.png"

echo "[tabs] PASS"
