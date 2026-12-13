#!/usr/bin/env bash
# Confirm-delete persistence: the modal stays visible until 确定/取消, 确定
# removes the pattern and its clips, and "+" re-adds a pattern with no clip.
# Popup coordinates may need calibration on the first run.
set -euo pipefail

OUTDIR="${1:?usage: pattern-delete.sh <artifact-dir>}"
# shellcheck disable=SC1090
source "$OUTDIR/state.env"
SHOT="bash $QA_DIR/shot.sh"
X="python3 $QA_DIR/xin.py"

sleep 1
$SHOT "$OUTDIR/00-before.png" "$OUTDIR/state.env"
cp "$PROJECT" "$OUTDIR/00-before.json"

# Patterns "−" targets the selected pattern (the fixture selects the first one).
$X click 320 533
sleep 1.0
$SHOT "$OUTDIR/01-confirm-modal.png" "$OUTDIR/state.env"

python3 "$QA_DIR/verify_shots.py" "$OUTDIR/00-before.png" "$OUTDIR/01-confirm-modal.png"
# The open modal dims the window; an unchanged modal region means it vanished.
if python3 "$QA_DIR/crop_diff.py" "$OUTDIR/00-before.png" "$OUTDIR/01-confirm-modal.png" 430 280 850 440 0.005; then
    echo "[pattern-delete] FAIL: confirm modal is gone one second after clicking Patterns -" >&2
    exit 1
fi

# 确定 is the red modal button (headless layout puts its center at 489,389).
$X move 798 404
sleep 0.4
$X click 798 404
sleep 0.8
$SHOT "$OUTDIR/02-deleted.png" "$OUTDIR/state.env"
cp "$PROJECT" "$OUTDIR/02-deleted.json"

python3 - "$OUTDIR/00-before.json" "$PROJECT" <<'PY'
import json
import sys

before = json.load(open(sys.argv[1]))
after = json.load(open(sys.argv[2]))
before_ids = {pattern["id"] for pattern in before["patterns"]}
after_ids = {pattern["id"] for pattern in after["patterns"]}
removed = before_ids - after_ids
assert len(removed) == 1, (sorted(before_ids), sorted(after_ids))
deleted_id = removed.pop()
assert after_ids == before_ids - {deleted_id}, (sorted(before_ids), sorted(after_ids))
before_clips = [clip for track in before["tracks"] for clip in track["clips"]]
assert any(clip["pattern"] == deleted_id for clip in before_clips), before_clips
after_clips = [clip for track in after["tracks"] for clip in track["clips"]]
assert all(clip["pattern"] != deleted_id for clip in after_clips), after_clips
assert all(clip["pattern"] in after_ids for clip in after_clips), after_clips
print(f"[pattern-delete] pattern {deleted_id} and its clips are gone")
PY

# Patterns "+" adds a pattern and must not create any clip.
$X click 288 533
sleep 0.6
$SHOT "$OUTDIR/03-readded.png" "$OUTDIR/state.env"

python3 - "$OUTDIR/02-deleted.json" "$PROJECT" <<'PY'
import json
import sys

deleted = json.load(open(sys.argv[1]))
after = json.load(open(sys.argv[2]))
assert len(after["patterns"]) == len(deleted["patterns"]) + 1, (
    len(after["patterns"]),
    len(deleted["patterns"]),
)
clips_before = sum(len(track["clips"]) for track in deleted["tracks"])
clips_after = sum(len(track["clips"]) for track in after["tracks"])
assert clips_after == clips_before, (clips_after, clips_before)
print(f"[pattern-delete] + added one pattern; clips stayed at {clips_after}")
PY

echo "[pattern-delete] PASS"
