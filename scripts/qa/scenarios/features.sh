#!/usr/bin/env bash
# Feature batch: scene thumbnails, solo/mute, project BPM/key, ruler seek+play,
# horizontal scrollbar, multi-note right-click delete, and piano-key preview
# feedback. Run with a silent ALSA config so audio init cannot hang:
#   ALSA_CONFIG_PATH=$PWD/scripts/qa/alsa-null.conf bash scripts/qa/run.sh features
set -euo pipefail

OUTDIR="${1:?usage: features.sh <artifact-dir>}"
# shellcheck disable=SC1090
source "$OUTDIR/state.env"
REPO_ROOT="$(cd "$QA_DIR/../.." && pwd)"
CLI="$REPO_ROOT/target/debug/mihray-cli"
SHOT="bash $QA_DIR/shot.sh"
mkdir -p "$OUTDIR/cli" "$OUTDIR/dumps"
[[ -x "$CLI" ]] || (cd "$REPO_ROOT" && cargo build --offline --bin mihray-cli)
[[ -x "$REPO_ROOT/target/debug/mihray" ]] || (cd "$REPO_ROOT" && cargo build --offline)

sleep 1
$SHOT "$OUTDIR/00-main.png" "$OUTDIR/state.env"

# --- scene thumbnails: dark note bars inside the first scene block ---
python3 - "$OUTDIR/00-main.png" <<'PY'
import sys
from collections import Counter
from PIL import Image
im = Image.open(sys.argv[1]).convert("RGB")
# First scene block in the 1280x720 fixture window.
block = im.crop((468, 111, 553, 139))
colors = Counter(block.getdata())
base = colors.most_common(1)[0][0]
dark = sum(1 for r, g, b in block.getdata()
           if r < base[0] - 15 and g < base[1] - 15 and b < base[2] - 15)
assert dark > 30, f"scene thumbnail note pixels too few: {dark} base={base}"
print(f"scene thumbnail dark-note pixels={dark} base={base} -> PASS")
PY

# --- solo / mute persist from the GUI ---
python3 "$QA_DIR/xin.py" click 81 179
sleep 0.5
python3 - "$PROJECT" <<'PY'
import json, sys
p = json.load(open(sys.argv[1]))
assert p["tracks"][0]["solo"] is True, p["tracks"][0]
print("GUI Solo -> project.json solo=true -> PASS")
PY
$SHOT "$OUTDIR/01-solo.png" "$OUTDIR/state.env"
python3 "$QA_DIR/xin.py" click 81 179
python3 "$QA_DIR/xin.py" click 17 179
sleep 0.5
python3 - "$PROJECT" <<'PY'
import json, sys
p = json.load(open(sys.argv[1]))
t = p["tracks"][0]
assert t["solo"] is False and t["muted"] is True, t
print("GUI Solo off + Mute -> PASS")
PY
python3 "$QA_DIR/xin.py" click 17 179
sleep 0.4

# --- key signature dropdown (C -> F) ---
python3 "$QA_DIR/xin.py" click 620 9
sleep 0.4
python3 "$QA_DIR/xin.py" click 610 157
sleep 0.5
python3 - "$PROJECT" <<'PY'
import json, sys
p = json.load(open(sys.argv[1]))
assert p["key"] != "C", p["key"]
print("GUI key signature ->", p["key"], "-> PASS")
PY

# --- BPM drag value (120 -> 100); info duration must follow project BPM ---
python3 "$QA_DIR/xin.py" click 520 9
sleep 0.2
python3 "$QA_DIR/xin.py" hotkey ctrl+a
python3 "$QA_DIR/xin.py" type "100"
python3 "$QA_DIR/xin.py" key Return
sleep 0.6
python3 - "$PROJECT" <<'PY'
import json, sys
p = json.load(open(sys.argv[1]))
assert abs(p["bpm"] - 100.0) < 1e-6, p["bpm"]
print("GUI BPM ->", p["bpm"], "-> PASS")
PY
"$CLI" --project "$PROJECT" info >"$OUTDIR/cli/info-bpm.json"
python3 - "$OUTDIR/cli/info-bpm.json" <<'PY'
import json, sys
v = json.load(open(sys.argv[1]))
d = v["tracks"][0]["scenes"][0]["duration"]
assert abs(d - 1.8) < 0.02, d
print("info duration at project BPM 100 ->", d, "-> PASS")
PY
$SHOT "$OUTDIR/02-bpm-key.png" "$OUTDIR/state.env"

# --- timeline ruler: double-click seeks and starts playback ---
python3 "$QA_DIR/xin.py" click 700 85
sleep 0.08
python3 "$QA_DIR/xin.py" click 700 85
sleep 0.6
$SHOT "$OUTDIR/03-timeline-playing.png" "$OUTDIR/state.env"
python3 - "$OUTDIR/02-bpm-key.png" "$OUTDIR/03-timeline-playing.png" <<'PY'
import sys
from PIL import Image, ImageChops
a = Image.open(sys.argv[1]).convert("RGB").crop((0, 0, 420, 24))
b = Image.open(sys.argv[2]).convert("RGB").crop((0, 0, 420, 24))
diff = ImageChops.difference(a, b).convert("L")
changed = sum(1 for v in diff.getdata() if v > 12)
ratio = changed / (a.width * a.height)
assert ratio > 0.005, f"timeline ruler double-click did not change transport: {ratio}"
print(f"timeline ruler double-click transport ratio={ratio:.4f} -> PASS")
PY
python3 "$QA_DIR/xin.py" click 50 12
sleep 0.3

# Long note + two notes stacked exactly on the original C4, so one cursor point
# covers three notes. The app watcher must hot-reload them before the editor opens.
"$CLI" --project "$PROJECT" notes add --track 0 --scene 0 \
  --notes '[{"key":72,"velocity":80,"start":64,"length":1}]' >"$OUTDIR/cli/add-long.json"
"$CLI" --project "$PROJECT" notes add --track 0 --scene 0 \
  --notes '[{"key":60,"velocity":60,"start":0,"length":1},{"key":60,"velocity":70,"start":0,"length":1}]' >"$OUTDIR/cli/add-stacked.json"
sleep 0.6
"$CLI" --project "$PROJECT" notes get --track 0 --scene 0 >"$OUTDIR/cli/before-delete.json"
python3 - "$OUTDIR/cli/before-delete.json" <<'PY'
import json, sys
n = json.load(open(sys.argv[1]))["notes"]
assert len(n) == 6, n
print("notes before editor = 6 (3 original + long + 2 stacked) -> PASS")
PY

# --- open the piano roll ---
python3 "$QA_DIR/xin.py" click 228 232
sleep 0.9
$SHOT "$OUTDIR/10-editor.png" "$OUTDIR/state.env"

# --- ruler double-click seeks and starts playback ---
python3 "$QA_DIR/xin.py" click 650 100
sleep 0.08
python3 "$QA_DIR/xin.py" click 650 100
sleep 0.6
$SHOT "$OUTDIR/11-ruler-playing.png" "$OUTDIR/state.env"
python3 - "$OUTDIR/10-editor.png" "$OUTDIR/11-ruler-playing.png" <<'PY'
import sys
from PIL import Image, ImageChops
a = Image.open(sys.argv[1]).convert("RGB").crop((0, 0, 420, 24))
b = Image.open(sys.argv[2]).convert("RGB").crop((0, 0, 420, 24))
diff = ImageChops.difference(a, b).convert("L")
changed = sum(1 for v in diff.getdata() if v > 12)
ratio = changed / (a.width * a.height)
assert ratio > 0.005, f"transport did not change after ruler double-click: {ratio}"
print(f"ruler double-click changed transport pixels ratio={ratio:.4f} -> PASS")
PY
python3 "$QA_DIR/xin.py" click 50 12
sleep 0.3

# --- horizontal scrollbar drag pans the grid ---
$SHOT "$OUTDIR/12-grid-before.png" "$OUTDIR/state.env"
python3 "$QA_DIR/xin.py" drag 700 705 1000 705
sleep 0.6
$SHOT "$OUTDIR/13-grid-after.png" "$OUTDIR/state.env"
python3 - "$OUTDIR/12-grid-before.png" "$OUTDIR/13-grid-after.png" <<'PY'
import sys
from PIL import Image, ImageChops
a = Image.open(sys.argv[1]).convert("RGB").crop((370, 120, 1272, 690))
b = Image.open(sys.argv[2]).convert("RGB").crop((370, 120, 1272, 690))
diff = ImageChops.difference(a, b).convert("L")
changed = sum(1 for v in diff.getdata() if v > 12)
ratio = changed / (a.width * a.height)
assert ratio > 0.005, f"grid did not pan after scrollbar drag: {ratio}"
print(f"scrollbar drag changed grid pixels ratio={ratio:.4f} -> PASS")
PY
# Jump the view back to the start before right-clicking the C4 stack.
python3 "$QA_DIR/xin.py" click 320 705
sleep 0.5

# --- right-click deletes every note under the pointer; one Ctrl+Z restores all ---
python3 "$QA_DIR/xin.py" rclick 405 374
sleep 0.5
$SHOT "$OUTDIR/14-delete-all.png" "$OUTDIR/state.env"
"$CLI" --project "$PROJECT" notes get --track 0 --scene 0 >"$OUTDIR/cli/after-delete.json"
python3 - "$OUTDIR/cli/after-delete.json" <<'PY'
import json, sys
n = json.load(open(sys.argv[1]))["notes"]
assert len(n) == 3, n
print("right-click removed all 3 stacked C4 notes -> PASS")
PY
python3 "$QA_DIR/xin.py" hotkey ctrl+z
sleep 0.5
"$CLI" --project "$PROJECT" notes get --track 0 --scene 0 >"$OUTDIR/cli/after-undo.json"
python3 - "$OUTDIR/cli/after-undo.json" <<'PY'
import json, sys
n = json.load(open(sys.argv[1]))["notes"]
assert len(n) == 6, n
print("one Ctrl+Z restored all 3 notes -> PASS")
PY

# --- piano-key press produces visual feedback (audio is silent under null ALSA) ---
$SHOT "$OUTDIR/15-key-before.png" "$OUTDIR/state.env"
python3 "$QA_DIR/xin.py" click 340 371
sleep 0.02
$SHOT "$OUTDIR/16-key-flash.png" "$OUTDIR/state.env"
python3 - "$OUTDIR/15-key-before.png" "$OUTDIR/16-key-flash.png" <<'PY'
import sys
from PIL import Image, ImageChops
a = Image.open(sys.argv[1]).convert("RGB").crop((307, 355, 369, 390))
b = Image.open(sys.argv[2]).convert("RGB").crop((307, 355, 369, 390))
diff = ImageChops.difference(a, b).convert("L")
changed = sum(1 for v in diff.getdata() if v > 12)
assert changed > 20, f"piano key did not visibly react: {changed}"
print(f"piano key visual feedback changed {changed} px -> PASS")
PY

cp "$PROJECT" "$OUTDIR/dumps/project.json"
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/00-main.png" "$OUTDIR/10-editor.png" | sed 's/^/[editor] /'
echo "[features] PASS"
