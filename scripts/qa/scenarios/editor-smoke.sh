#!/usr/bin/env bash
# Editor smoke: open the piano roll, create a note, undo, redo; capture evidence.
set -euo pipefail

OUTDIR="${1:?usage: editor-smoke.sh <artifact-dir>}"
# shellcheck disable=SC1090
source "$OUTDIR/state.env"
SHOT="bash $QA_DIR/shot.sh"

echo "[editor] backend: $(python3 "$QA_DIR/xin.py" backend)"
sleep 1
$SHOT "$OUTDIR/00-main.png" "$OUTDIR/state.env"

# "Edit" button on the first scene row (Piano / verse).
python3 "$QA_DIR/xin.py" click 228 232
sleep 0.6
$SHOT "$OUTDIR/01-editor.png" "$OUTDIR/state.env"

# Create a note in the piano-roll grid.
python3 "$QA_DIR/xin.py" click 450 600
sleep 0.4
$SHOT "$OUTDIR/02-note.png" "$OUTDIR/state.env"

# Undo and redo the note creation.
python3 "$QA_DIR/xin.py" hotkey ctrl+z
sleep 0.4
$SHOT "$OUTDIR/03-undo.png" "$OUTDIR/state.env"
python3 "$QA_DIR/xin.py" hotkey ctrl+shift+z
sleep 0.4
$SHOT "$OUTDIR/04-redo.png" "$OUTDIR/state.env"

python3 "$QA_DIR/verify_shots.py" "$OUTDIR/00-main.png" "$OUTDIR/01-editor.png"
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/02-note.png" "$OUTDIR/03-undo.png"
