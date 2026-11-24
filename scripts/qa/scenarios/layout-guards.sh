#!/usr/bin/env bash
# UI guards: Space in a text field must not toggle playback; deleting the open
# scene closes the piano roll; both must persist to project.json.
set -euo pipefail

OUTDIR="${1:?usage: layout-guards.sh <artifact-dir>}"
# shellcheck disable=SC1090
source "$OUTDIR/state.env"
CLI="$(cd "$QA_DIR/../.." && pwd)/target/debug/mihray-cli"
SHOT="bash $QA_DIR/shot.sh"
mkdir -p "$OUTDIR/cli" "$OUTDIR/dumps"
[[ -x "$CLI" ]] || (cd "$(dirname "$CLI")/../.." && cargo build --offline --bin mihray-cli)

sleep 1
$SHOT "$OUTDIR/01-main.png" "$OUTDIR/state.env"

# Type a space into the track-name field. If Space leaks to the transport the
# Play label becomes Pause; the transport crop must stay unchanged.
python3 "$QA_DIR/xin.py" click 275 115
sleep 0.2
python3 "$QA_DIR/xin.py" type " X"
sleep 0.6
$SHOT "$OUTDIR/02-spaced-name.png" "$OUTDIR/state.env"
python3 "$QA_DIR/crop_diff.py" "$OUTDIR/01-main.png" "$OUTDIR/02-spaced-name.png" 0 0 45 25 0.01 \
    | sed 's/^/[transport-unchanged] /'
python3 - "$PROJECT" <<'PY'
import json, sys
p = json.load(open(sys.argv[1]))
name = p["tracks"][0]["name"]
assert " " in name and name.endswith("X"), name
print("track name contains a typed space -> PASS")
PY

# Open the editor, then delete the open scene from the left panel.
python3 "$QA_DIR/xin.py" click 228 232
sleep 0.6
$SHOT "$OUTDIR/03-editor.png" "$OUTDIR/state.env"
python3 "$QA_DIR/xin.py" click 250 232
sleep 0.8
$SHOT "$OUTDIR/04-scene-removed.png" "$OUTDIR/state.env"
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/01-main.png" "$OUTDIR/03-editor.png" | sed 's/^/[editor-opened] /'
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/03-editor.png" "$OUTDIR/04-scene-removed.png" | sed 's/^/[editor-closed] /'
python3 - "$PROJECT" <<'PY'
import json, sys
p = json.load(open(sys.argv[1]))
assert p["tracks"][0]["scenes"] == [], p["tracks"][0]["scenes"]
print("scene removed from project.json -> PASS")
PY

cp "$PROJECT" "$OUTDIR/dumps/project.json"
echo "[layout-guards] PASS"
