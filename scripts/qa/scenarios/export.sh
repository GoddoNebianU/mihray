#!/usr/bin/env bash
# Export QA: CLI WAV + MP3, GUI WAV (background thread), media validity, no leftovers.
set -euo pipefail

OUTDIR="${1:?usage: export.sh <artifact-dir>}"
# shellcheck disable=SC1090
source "$OUTDIR/state.env"
REPO_ROOT="$(cd "$QA_DIR/../.." && pwd)"
CLI="$REPO_ROOT/target/debug/mihray-cli"
SHOT="bash $QA_DIR/shot.sh"
PROJECT_DIR="$(dirname "$PROJECT")"
mkdir -p "$OUTDIR/cli" "$OUTDIR/dumps"
[[ -x "$CLI" ]] || (cd "$REPO_ROOT" && cargo build --offline --bin mihray-cli)

sha256sum "$PROJECT" >"$OUTDIR/dumps/project-before.sha"
sleep 1
$SHOT "$OUTDIR/00-main.png" "$OUTDIR/state.env"

# CLI export while the GUI is open: WAV and MP3.
"$CLI" --project "$PROJECT" export --output "$OUTDIR/cli-mix.wav" >"$OUTDIR/cli/wav.json"
python3 "$QA_DIR/media_check.py" wav "$OUTDIR/cli-mix.wav" 44100
python3 - "$OUTDIR/cli/wav.json" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
assert d["ok"] and d["format"] == "wav", d
assert d["frames"] == round(d["duration"] * d["sample_rate"]), (d["frames"], d["duration"])
assert d["bytes"] > 44
print(f"cli wav frames={d['frames']} duration={d['duration']:.3f} bytes={d['bytes']} -> PASS")
PY

"$CLI" --project "$PROJECT" export --output "$OUTDIR/cli-mix.mp3" >"$OUTDIR/cli/mp3.json"
python3 "$QA_DIR/media_check.py" mp3 "$OUTDIR/cli-mix.mp3" 44100
python3 - "$OUTDIR/cli/mp3.json" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
assert d["ok"] and d["format"] == "mp3", d
assert d["bytes"] > 1000
print(f"cli mp3 duration={d['duration']:.3f} bytes={d['bytes']} -> PASS")
PY

# GUI export: type a project-relative path and click Export (background thread).
python3 "$QA_DIR/xin.py" click 600 36
sleep 0.2
python3 "$QA_DIR/xin.py" hotkey ctrl+a
python3 "$QA_DIR/xin.py" type "gui-export.wav"
sleep 0.2
python3 "$QA_DIR/xin.py" click 855 36
GUI_WAV="$PROJECT_DIR/gui-export.wav"
for _ in $(seq 1 100); do
    [[ -s "$GUI_WAV" ]] && break
    sleep 0.1
done
[[ -s "$GUI_WAV" ]] || { echo "[export] GUI export file missing"; exit 1; }
sleep 0.6
$SHOT "$OUTDIR/01-gui-exported.png" "$OUTDIR/state.env"
python3 "$QA_DIR/media_check.py" wav "$GUI_WAV" 44100
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/00-main.png" "$OUTDIR/01-gui-exported.png" | sed 's/^/[gui-status] /'

if compgen -G "$PROJECT_DIR/.mihray-export-*.wav" >/dev/null; then
    echo "[export] temp WAV left behind"
    exit 1
fi

sha256sum "$PROJECT" >"$OUTDIR/dumps/project-after.sha"
cmp "$OUTDIR/dumps/project-before.sha" "$OUTDIR/dumps/project-after.sha"
cp "$PROJECT" "$OUTDIR/dumps/project.json"
ls -l "$OUTDIR"/cli-mix.wav "$OUTDIR"/cli-mix.mp3 "$GUI_WAV" >"$OUTDIR/dumps/outputs.txt"
echo "[export] PASS"
