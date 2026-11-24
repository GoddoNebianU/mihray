#!/usr/bin/env bash
# S-C: structural/mixer CLI edits while the piano roll is open must keep it open,
# and external note edits must stay undoable after those project.json reloads.
set -euo pipefail

OUTDIR="${1:?usage: agent-structural.sh <artifact-dir>}"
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
$SHOT "$OUTDIR/01-editor-before.png" "$OUTDIR/state.env"
"$CLI" --project "$PROJECT" notes get --track 0 --scene 0 >"$OUTDIR/cli/before.json"

# Mixer-only project.json change: no schedule rebuild, editor stays open.
"$CLI" --project "$PROJECT" track set --track 0 --program 40 --volume 0.45 >"$OUTDIR/cli/mixer.json"
sleep 0.7
$SHOT "$OUTDIR/02-mixer.png" "$OUTDIR/state.env"
python3 "$QA_DIR/crop_diff.py" "$OUTDIR/01-editor-before.png" "$OUTDIR/02-mixer.png" 305 460 365 720 0.03 \
    | sed 's/^/[editor-stays-mixer] /'

# Schedule-affecting change (scene start): editor must stay open too.
"$CLI" --project "$PROJECT" scene set --track 0 --scene 0 --start 2.0 >"$OUTDIR/cli/start.json"
sleep 0.7
$SHOT "$OUTDIR/03-scene-start.png" "$OUTDIR/state.env"
python3 "$QA_DIR/crop_diff.py" "$OUTDIR/01-editor-before.png" "$OUTDIR/03-scene-start.png" 305 460 365 720 0.03 \
    | sed 's/^/[editor-stays-start] /'

# External note write is visible and undoable even after project reloads.
"$CLI" --project "$PROJECT" notes add --track 0 --scene 0 --notes \
  '[{"key":81,"velocity":100,"start":1.0,"length":0.5}]' >"$OUTDIR/cli/add.json"
sleep 0.6
$SHOT "$OUTDIR/04-note.png" "$OUTDIR/state.env"
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/03-scene-start.png" "$OUTDIR/04-note.png" | sed 's/^/[note-visible] /'
"$CLI" --project "$PROJECT" notes get --track 0 --scene 0 >"$OUTDIR/cli/after-add.json"

python3 "$QA_DIR/xin.py" hotkey ctrl+z
sleep 0.6
$SHOT "$OUTDIR/05-undo.png" "$OUTDIR/state.env"
"$CLI" --project "$PROJECT" notes get --track 0 --scene 0 >"$OUTDIR/cli/undo.json"
python3 "$QA_DIR/notes_assert.py" equal "$OUTDIR/cli/before.json" "$OUTDIR/cli/undo.json"

# Adding a scene on another track while the editor is open.
"$CLI" --project "$PROJECT" scene add --track 1 --name extra --start 6.0 >"$OUTDIR/cli/scene-add.json"
sleep 0.7
$SHOT "$OUTDIR/06-scene-added.png" "$OUTDIR/state.env"
python3 "$QA_DIR/crop_diff.py" "$OUTDIR/01-editor-before.png" "$OUTDIR/06-scene-added.png" 305 460 365 720 0.03 \
    | sed 's/^/[editor-stays-scene-add] /'

cp "$PROJECT" "$OUTDIR/dumps/project.json"
python3 - "$PROJECT" <<'PY'
import json, sys
p = json.load(open(sys.argv[1]))
assert len(p["tracks"][1]["scenes"]) == 2, p["tracks"][1]["scenes"]
assert p["tracks"][0]["program"] == 40
assert abs(p["tracks"][0]["scenes"][0]["start"] - 2.0) < 1e-6
print("project structure assertions -> PASS")
PY
echo "[S-C] PASS"
