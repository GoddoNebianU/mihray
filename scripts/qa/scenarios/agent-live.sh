#!/usr/bin/env bash
# S-A: watch an agent add notes step by step via the CLI, then undo/redo in-app.
set -euo pipefail

OUTDIR="${1:?usage: agent-live.sh <artifact-dir>}"
# shellcheck disable=SC1090
source "$OUTDIR/state.env"
REPO_ROOT="$(cd "$QA_DIR/../.." && pwd)"
CLI="$REPO_ROOT/target/debug/mihray-cli"
SHOT="bash $QA_DIR/shot.sh"
mkdir -p "$OUTDIR/cli" "$OUTDIR/dumps"

[[ -x "$CLI" ]] || (cd "$REPO_ROOT" && cargo build --offline --bin mihray-cli)
sha256sum "$PROJECT" >"$OUTDIR/dumps/project-before.sha"

sleep 1
$SHOT "$OUTDIR/00-main.png" "$OUTDIR/state.env"
python3 "$QA_DIR/xin.py" click 228 232
sleep 0.6
$SHOT "$OUTDIR/01-editor-before.png" "$OUTDIR/state.env"

"$CLI" --project "$PROJECT" notes get --track 0 --scene 0 >"$OUTDIR/cli/00-before.json"
python3 "$QA_DIR/notes_assert.py" count "$OUTDIR/cli/00-before.json" 3

add() { # json name shot
    "$CLI" --project "$PROJECT" notes add --track 0 --scene 0 --notes "$1" >"$OUTDIR/cli/$2.json"
    sleep 0.5
    $SHOT "$OUTDIR/$3" "$OUTDIR/state.env"
}

add '[{"key":61,"velocity":96,"start":0.5,"length":0.5}]' step1 02-step1.png
add '[{"key":63,"velocity":96,"start":1.5,"length":0.5}]' step2 03-step2.png
add '[{"key":65,"velocity":96,"start":2.5,"length":0.5}]' step3 04-step3.png
"$CLI" --project "$PROJECT" notes get --track 0 --scene 0 >"$OUTDIR/cli/03-after.json"
python3 "$QA_DIR/notes_assert.py" count "$OUTDIR/cli/03-after.json" 6

# Ctrl+Z must undo exactly the last external write (and persist it back).
python3 "$QA_DIR/xin.py" hotkey ctrl+z
sleep 0.5
$SHOT "$OUTDIR/05-undo.png" "$OUTDIR/state.env"
"$CLI" --project "$PROJECT" notes get --track 0 --scene 0 >"$OUTDIR/cli/04-undo.json"
python3 "$QA_DIR/notes_assert.py" count "$OUTDIR/cli/04-undo.json" 5
python3 "$QA_DIR/notes_assert.py" equal "$OUTDIR/cli/step2.json" "$OUTDIR/cli/04-undo.json"

python3 "$QA_DIR/xin.py" hotkey ctrl+shift+z
sleep 0.5
$SHOT "$OUTDIR/06-redo.png" "$OUTDIR/state.env"
"$CLI" --project "$PROJECT" notes get --track 0 --scene 0 >"$OUTDIR/cli/05-redo.json"
python3 "$QA_DIR/notes_assert.py" count "$OUTDIR/cli/05-redo.json" 6
python3 "$QA_DIR/notes_assert.py" equal "$OUTDIR/cli/step3.json" "$OUTDIR/cli/05-redo.json"

python3 "$QA_DIR/verify_shots.py" "$OUTDIR/01-editor-before.png" "$OUTDIR/02-step1.png" | sed 's/^/[step1] /'
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/02-step1.png" "$OUTDIR/03-step2.png" | sed 's/^/[step2] /'
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/03-step2.png" "$OUTDIR/04-step3.png" | sed 's/^/[step3] /'
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/04-step3.png" "$OUTDIR/05-undo.png" | sed 's/^/[undo] /'
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/05-undo.png" "$OUTDIR/06-redo.png" | sed 's/^/[redo] /'

sha256sum "$PROJECT" >"$OUTDIR/dumps/project-after.sha"
cmp "$OUTDIR/dumps/project-before.sha" "$OUTDIR/dumps/project-after.sha"
cp "$PROJECT" "$OUTDIR/dumps/project.json"
echo "[S-A] PASS"
