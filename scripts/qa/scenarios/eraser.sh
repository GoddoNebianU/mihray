#!/usr/bin/env bash
# Held right-click paint-eraser: sweep across a vertical stack, verify disk, undo once.
set -euo pipefail

OUTDIR="${1:?usage: eraser.sh <artifact-dir>}"
# shellcheck disable=SC1090
source "$OUTDIR/state.env"
REPO_ROOT="$(cd "$QA_DIR/../.." && pwd)"
CLI="$REPO_ROOT/target/debug/mihray-cli"
SHOT="bash $QA_DIR/shot.sh"

# Stack three notes at the same beat/channel so one held right-drag can sweep them all.
"$CLI" -p "$PROJECT" notes clear --pattern verse >/dev/null
"$CLI" -p "$PROJECT" notes set --pattern verse --channel Piano \
  --notes '[{"key":60,"velocity":100,"start":0,"length":1},{"key":64,"velocity":100,"start":0,"length":1},{"key":67,"velocity":100,"start":0,"length":1}]' >/dev/null
sleep 0.5

# Open the "verse" pattern in the piano roll by double-clicking its row in the Picker.
python3 "$QA_DIR/xin.py" dclick 28 365
sleep 0.8
$SHOT "$OUTDIR/00-piano-roll.png" "$OUTDIR/state.env"
"$CLI" -p "$PROJECT" notes get --pattern verse > "$OUTDIR/before.json"
python3 - "$OUTDIR/before.json" <<'PY'
import json, sys
notes = json.load(open(sys.argv[1]))["notes"]
assert len(notes) == 3, notes
PY

# Hold right mouse and sweep vertically across all three stacked notes.
python3 "$QA_DIR/xin.py" drag 425 375 425 260 --button 3 --steps 30
python3 "$QA_DIR/xin.py" move 900 600
sleep 0.5
$SHOT "$OUTDIR/01-erased.png" "$OUTDIR/state.env"
"$CLI" -p "$PROJECT" notes get --pattern verse > "$OUTDIR/after.json"
python3 - "$OUTDIR/after.json" <<'PY'
import json, sys
notes = json.load(open(sys.argv[1]))["notes"]
assert len(notes) == 0, notes
PY

# One Ctrl+Z must restore the whole hold.
python3 "$QA_DIR/xin.py" hotkey ctrl+z
python3 "$QA_DIR/xin.py" move 900 600
sleep 0.5
$SHOT "$OUTDIR/02-undone.png" "$OUTDIR/state.env"
"$CLI" -p "$PROJECT" notes get --pattern verse > "$OUTDIR/undo.json"
python3 - "$OUTDIR/undo.json" <<'PY'
import json, sys
notes = json.load(open(sys.argv[1]))["notes"]
assert len(notes) == 3, notes
PY

python3 "$QA_DIR/verify_shots.py" "$OUTDIR/00-piano-roll.png" "$OUTDIR/01-erased.png"
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/01-erased.png" "$OUTDIR/02-undone.png"
echo "[eraser] PASS"
