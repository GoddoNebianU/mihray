#!/usr/bin/env bash
# Piano-roll tools: vertical pitch drag, right-edge resize, right-click delete,
# undo/redo, and the in-app "+ Scene" button; all changes must hit disk.
set -euo pipefail

OUTDIR="${1:?usage: editor-tools.sh <artifact-dir>}"
# shellcheck disable=SC1090
source "$OUTDIR/state.env"
REPO_ROOT="$(cd "$QA_DIR/../.." && pwd)"
CLI="$REPO_ROOT/target/debug/mihray-cli"
SHOT="bash $QA_DIR/shot.sh"
mkdir -p "$OUTDIR/cli" "$OUTDIR/dumps"
[[ -x "$CLI" ]] || (cd "$REPO_ROOT" && cargo build --offline --bin mihray-cli)

sleep 1
python3 "$QA_DIR/xin.py" click 228 232
sleep 0.6
$SHOT "$OUTDIR/01-editor.png" "$OUTDIR/state.env"
"$CLI" --project "$PROJECT" notes get --track 0 --scene 0 >"$OUTDIR/cli/before.json"
python3 "$QA_DIR/notes_assert.py" count "$OUTDIR/cli/before.json" 3

# Move the C4 note up two semitones (vertical drag changes pitch).
python3 "$QA_DIR/xin.py" drag 408 580 408 548
sleep 0.5
$SHOT "$OUTDIR/02-pitch.png" "$OUTDIR/state.env"
"$CLI" --project "$PROJECT" notes get --track 0 --scene 0 >"$OUTDIR/cli/pitch.json"
python3 "$QA_DIR/notes_assert.py" contains "$OUTDIR/cli/pitch.json" 62 0

# Undo restores the pitch.
python3 "$QA_DIR/xin.py" hotkey ctrl+z
sleep 0.5
"$CLI" --project "$PROJECT" notes get --track 0 --scene 0 >"$OUTDIR/cli/pitch-undo.json"
python3 "$QA_DIR/notes_assert.py" contains "$OUTDIR/cli/pitch-undo.json" 60 0

# Drag the right edge to make the C4 note two beats long.
python3 "$QA_DIR/xin.py" drag 440 580 510 580
sleep 0.5
$SHOT "$OUTDIR/03-resize.png" "$OUTDIR/state.env"
"$CLI" --project "$PROJECT" notes get --track 0 --scene 0 >"$OUTDIR/cli/resize.json"
python3 - "$OUTDIR/cli/resize.json" <<'PY'
import json, sys
notes = json.load(open(sys.argv[1]))["notes"]
n = [x for x in notes if x["key"] == 60 and abs(x["start"]) < 1e-6]
assert n and abs(n[0]["length"] - 2.0) < 0.1, n
print("resize length ~2.0 -> PASS")
PY

python3 "$QA_DIR/xin.py" hotkey ctrl+z
sleep 0.5
"$CLI" --project "$PROJECT" notes get --track 0 --scene 0 >"$OUTDIR/cli/resize-undo.json"
python3 - "$OUTDIR/cli/resize-undo.json" <<'PY'
import json, sys
notes = json.load(open(sys.argv[1]))["notes"]
n = [x for x in notes if x["key"] == 60 and abs(x["start"]) < 1e-6]
assert n and abs(n[0]["length"] - 1.0) < 0.1, n
print("resize undo length ~1.0 -> PASS")
PY

# Right-click deletes the E4 note; Ctrl+Z brings it back.
python3 "$QA_DIR/xin.py" rclick 478 516
sleep 0.5
$SHOT "$OUTDIR/04-delete.png" "$OUTDIR/state.env"
"$CLI" --project "$PROJECT" notes get --track 0 --scene 0 >"$OUTDIR/cli/delete.json"
python3 "$QA_DIR/notes_assert.py" count "$OUTDIR/cli/delete.json" 2
python3 "$QA_DIR/xin.py" hotkey ctrl+z
sleep 0.5
"$CLI" --project "$PROJECT" notes get --track 0 --scene 0 >"$OUTDIR/cli/delete-undo.json"
python3 "$QA_DIR/notes_assert.py" count "$OUTDIR/cli/delete-undo.json" 3

# The GUI "+ Scene" button must create a valid MIDI and persist the scene.
python3 "$QA_DIR/xin.py" click 45 253
sleep 0.8
$SHOT "$OUTDIR/05-scene-added.png" "$OUTDIR/state.env"
python3 - "$PROJECT" <<'PY'
import json, sys, os
p = json.load(open(sys.argv[1]))
scenes = p["tracks"][0]["scenes"]
assert len(scenes) == 2, scenes
new = scenes[1]
assert new["file"].endswith(".mid"), new
path = os.path.join(os.path.dirname(sys.argv[1]), new["file"])
assert os.path.isfile(path), path
print("app +Scene created", new["file"], "-> PASS")
PY
"$CLI" --project "$PROJECT" notes get --track 0 --scene 1 >"$OUTDIR/cli/new-scene.json"
python3 "$QA_DIR/notes_assert.py" count "$OUTDIR/cli/new-scene.json" 0

cp "$PROJECT" "$OUTDIR/dumps/project.json"
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/01-editor.png" "$OUTDIR/02-pitch.png" | sed 's/^/[pitch] /'
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/02-pitch.png" "$OUTDIR/03-resize.png" | sed 's/^/[resize] /'
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/03-resize.png" "$OUTDIR/04-delete.png" | sed 's/^/[delete] /'
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/01-editor.png" "$OUTDIR/05-scene-added.png" | sed 's/^/[scene-add] /'
echo "[editor-tools] PASS"
