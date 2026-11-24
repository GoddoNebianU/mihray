#!/usr/bin/env bash
# S-B: app closed; build a whole piece with the CLI; reopen and verify it.
set -euo pipefail

OUTDIR="${1:?usage: agent-batch.sh <artifact-dir>}"
# shellcheck disable=SC1090
source "$OUTDIR/state.env"
REPO_ROOT="$(cd "$QA_DIR/../.." && pwd)"
CLI="$REPO_ROOT/target/debug/mihray-cli"
BIN="$REPO_ROOT/target/debug/mihray"
mkdir -p "$OUTDIR/cli" "$OUTDIR/dumps"

[[ -x "$CLI" ]] || (cd "$REPO_ROOT" && cargo build --offline --bin mihray-cli)

# Close the app: the agent works with the DAW shut down.
if kill -0 "$APP_PID" 2>/dev/null; then
    kill "$APP_PID" 2>/dev/null || true
    for _ in $(seq 1 30); do kill -0 "$APP_PID" 2>/dev/null || break; sleep 0.1; done
fi
sleep 0.3

PIECE="$OUTDIR/agentpiece"
PJ="$PIECE/project.json"
mkdir -p "$PIECE"
cli() { "$CLI" --project "$PJ" "$@"; }

cli track add --name Piano --program 0 --volume 0.8 >"$OUTDIR/cli/track0.json"
cli track add --name Bass --program 32 --volume 0.75 >"$OUTDIR/cli/track1.json"
cli track add --name Strings --program 48 --volume 0.6 >"$OUTDIR/cli/track2.json"
cli scene add --track 0 --name melody --start 0 >"$OUTDIR/cli/scene0.json"
cli scene add --track 1 --name bass --start 0 >"$OUTDIR/cli/scene1.json"
cli scene add --track 2 --name chords --start 0 >"$OUTDIR/cli/scene2.json"

cli notes set --track 0 --scene 0 --notes \
  '[{"key":60,"velocity":100,"start":0,"length":1},{"key":64,"velocity":100,"start":1,"length":1},{"key":67,"velocity":100,"start":2,"length":1},{"key":72,"velocity":110,"start":3,"length":2}]' \
  >"$OUTDIR/cli/notes0.json"
cli notes set --track 1 --scene 0 --notes \
  '[{"key":36,"velocity":110,"start":0,"length":2},{"key":43,"velocity":110,"start":2,"length":2}]' \
  >"$OUTDIR/cli/notes1.json"
cli notes set --track 2 --scene 0 --notes \
  '[{"key":60,"velocity":80,"start":0,"length":4},{"key":64,"velocity":80,"start":0,"length":4},{"key":67,"velocity":80,"start":0,"length":4}]' \
  >"$OUTDIR/cli/notes2.json"
cli project set --loop true >"$OUTDIR/cli/project.json"

cli info >"$OUTDIR/cli/info.json"
cli notes get --track 0 --scene 0 >"$OUTDIR/cli/get0.json"
cli notes get --track 1 --scene 0 >"$OUTDIR/cli/get1.json"
cli notes get --track 2 --scene 0 >"$OUTDIR/cli/get2.json"
python3 "$QA_DIR/notes_assert.py" count "$OUTDIR/cli/get0.json" 4
python3 "$QA_DIR/notes_assert.py" count "$OUTDIR/cli/get1.json" 2
python3 "$QA_DIR/notes_assert.py" count "$OUTDIR/cli/get2.json" 3
python3 - "$OUTDIR/cli/info.json" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
assert d["ok"] is True, d
tracks = d["tracks"]
assert len(tracks) == 3, len(tracks)
assert all(len(t["scenes"]) == 1 for t in tracks)
print("info tracks=3 scenes=1 each -> PASS")
PY

cp "$PJ" "$OUTDIR/dumps/project.json"
cp -a "$PIECE/midi" "$OUTDIR/dumps/midi"

# Reopen the DAW on the CLI-built project and capture what the human sees.
( cd "$PIECE" && exec "$BIN" "$PJ" ) >"$OUTDIR/app2.log" 2>&1 &
NEW_PID=$!
WID2=""
for _ in $(seq 1 150); do
    if ! kill -0 "$NEW_PID" 2>/dev/null; then echo "[S-B] reopened app exited"; cat "$OUTDIR/app2.log"; exit 1; fi
    for wid in $(xprop -root _NET_CLIENT_LIST 2>/dev/null | sed 's/.*# //; s/,/ /g'); do
        pid=$(xprop -id "$wid" _NET_WM_PID 2>/dev/null | awk '{print $3}')
        if [ "$pid" = "$NEW_PID" ]; then WID2="$wid"; break 2; fi
    done
    sleep 0.1
done
[[ -n "$WID2" ]] || { echo "[S-B] window not found"; cat "$OUTDIR/app2.log"; kill "$NEW_PID" 2>/dev/null || true; exit 1; }

{
    printf 'export DISPLAY=%q\n' "$DISPLAY"
    printf 'export WID=%q\n' "$WID2"
    printf 'export APP_PID=%q\n' "$NEW_PID"
    printf 'export OUTDIR=%q\n' "$OUTDIR"
    printf 'export PROJECT=%q\n' "$PJ"
    printf 'export QA_DIR=%q\n' "$QA_DIR"
} >"$OUTDIR/state2.env"

sleep 1
bash "$QA_DIR/shot.sh" "$OUTDIR/10-reopened.png" "$OUTDIR/state2.env"
python3 - "$OUTDIR/10-reopened.png" <<'PY'
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert("L")
h = im.histogram(); n = sum(h)
mean = sum(i*c for i,c in enumerate(h))/n
var = sum((i-mean)**2*c for i,c in enumerate(h))/n
print(f"reopened mean={mean:.2f} var={var:.2f}")
assert mean > 5 and var > 0, (mean, var)
PY

kill "$NEW_PID" 2>/dev/null || true
for _ in $(seq 1 30); do kill -0 "$NEW_PID" 2>/dev/null || break; sleep 0.1; done
kill -9 "$NEW_PID" 2>/dev/null || true
echo "[S-B] PASS"
