#!/usr/bin/env bash
# redesign-v2: full visual/state sweep for the themed UI.
#
# Covers project view, File menu, New/Save As/Settings/Export dialogs, Channel
# Rack, Pattern Picker, playlist selection + drag, Mixer, piano roll, the
# delete-confirmation modal, an in-dialog error, a long channel name, a narrow
# window, the welcome screen, and the empty project state.
#
# Every image is written to the artifact directory; persistent state is
# asserted against project.json.
set -euo pipefail

OUTDIR="${1:?usage: redesign-v2.sh <artifact-dir>}"
# shellcheck disable=SC1090
source "$OUTDIR/state.env"
SHOT="bash $QA_DIR/shot.sh"
X="python3 $QA_DIR/xin.py"
PROJECT_DIR="$(dirname "$PROJECT")"

shot() { $SHOT "$OUTDIR/$1.png" "$OUTDIR/state.env"; }

sleep 1
$X move 1200 650

# 00: project open (Channel Rack + Pattern Picker + playlist).
shot 00-project
test "$(stat -c%s "$OUTDIR/00-project.png")" -gt 10000

# 01: File menu with shortcut hints.
$X click 20 10
sleep 0.4
shot 01-file-menu

# 02: New Project dialog.
$X click 47 37
sleep 0.5
shot 02-new-dialog
$X click 1200 700
sleep 0.3

# 03: Save As dialog.
$X click 20 10
sleep 0.3
$X click 47 136
sleep 0.5
shot 03-save-as
$X click 1200 700
sleep 0.3

# 04: Project Settings dialog.
$X click 20 10
sleep 0.3
$X click 47 164
sleep 0.5
shot 04-settings
$X click 1200 700
sleep 0.3

# 05: Export Audio dialog.
$X click 20 10
sleep 0.3
$X click 47 196
sleep 0.5
shot 05-export
$X click 1200 700
sleep 0.3

# 06: Channel Rack program dropdown (then close it).
$X click 100 184
sleep 0.5
shot 06-channel-program
$X key Escape
sleep 0.3

# 07: Mixer strips.
$X click 96 78
sleep 0.6
shot 07-mixer
$X click 25 78
sleep 0.5

# 08: selected clip, then drag it one bar and assert the persisted start.
$X click 560 178
sleep 0.4
shot 08-clip-selected
$X drag 560 178 660 178
sleep 0.8
shot 09-clip-dragged
python3 - "$PROJECT" <<'PY'
import json, sys
p = json.load(open(sys.argv[1]))
s = p["tracks"][0]["clips"][0]["start"]
assert p.get("version") == 2, p.get("version")
assert s > 2.0, s
print("[redesign-v2] clip start after drag =", s)
PY

# 10: piano roll for the dragged clip; the 播放列表 tab closes it.
$X dclick 660 178
sleep 0.8
$X move 900 600
sleep 0.3
shot 10-piano-roll
$X click 25 78
sleep 0.5

# 11: delete-confirmation modal; 取消 must leave the project untouched.
cp "$PROJECT" "$OUTDIR/before-cancel.json"
$X click 320 533
sleep 0.8
shot 11-confirm-modal
python3 - "$OUTDIR/11-confirm-modal.png" <<'PY'
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert("RGB")
danger = any(
    im.getpixel((x, y)) == (90, 42, 44)
    for x in range(740, 850)
    for y in range(380, 420)
)
assert danger, "confirm modal danger button is missing"
print("[redesign-v2] confirm modal is open")
PY
$X move 695 404
sleep 0.4
$X click 695 404
sleep 0.6
python3 - "$OUTDIR/before-cancel.json" "$PROJECT" <<'PY'
import json, sys
before = json.load(open(sys.argv[1]))
after = json.load(open(sys.argv[2]))
assert before["patterns"] == after["patterns"], (before["patterns"], after["patterns"])
assert sum(len(t["clips"]) for t in before["tracks"]) == sum(
    len(t["clips"]) for t in after["tracks"]
)
print("[redesign-v2] cancel left patterns and clips untouched")
PY

# 12: long channel name: double-click rename, type, Enter, assert persistence.
$X dclick 47 147
sleep 0.4
$X hotkey ctrl+a
$X type "Lead Synth Pad Wide Ensemble"
$X key Return
sleep 0.6
shot 12-long-name
python3 - "$PROJECT" <<'PY'
import json, sys
p = json.load(open(sys.argv[1]))
name = p["channels"][0]["name"]
assert name == "Lead Synth Pad Wide Ensemble", name
print("[redesign-v2] channel name =", name)
PY

# 13: in-dialog error: clear the New Project path and confirm; no file may be
# created and the dialog must remain with an error banner.
rm -f "$PROJECT_DIR/new-project.json"
$X click 20 10
sleep 0.3
$X click 47 37
sleep 0.5
$X hotkey ctrl+a
$X key BackSpace
sleep 0.2
$X move 818 426
sleep 0.4
$X click 818 426
sleep 0.6
shot 13-error
python3 - "$OUTDIR/13-error.png" <<'PY'
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert("RGB")
banner = any(
    im.getpixel((x, y)) == (58, 31, 33)
    for x in range(400, 900)
    for y in range(250, 520)
)
assert banner, "error banner is missing"
print("[redesign-v2] error banner is visible")
PY
test ! -f "$PROJECT_DIR/new-project.json"
$X click 1200 700
sleep 0.3

# 14: narrow window at 900x640; must still render a non-empty UI.
$X resize 900 640
sleep 0.8
shot 14-narrow
python3 - "$OUTDIR/14-narrow.png" <<'PY'
import sys
from PIL import Image, ImageStat
im = Image.open(sys.argv[1]).convert("L")
assert im.size == (900, 640), im.size
stat = ImageStat.Stat(im)
assert stat.mean[0] > 5.0, stat.mean[0]
assert stat.var[0] > 0.0, stat.var[0]
print("[redesign-v2] narrow window", im.size, "mean", round(stat.mean[0], 2))
PY

# 15: welcome screen (File -> Close), back at the normal window size.
$X resize 1280 720
sleep 0.8
$X move 25 78
$X click 20 10
sleep 0.3
$X click 47 240
sleep 0.8
shot 15-welcome
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/00-project.png" "$OUTDIR/15-welcome.png"

# 16: empty project from the welcome card (New Project + confirm).
$X click 640 263
sleep 0.5
$X move 818 426
sleep 0.4
$X click 818 426
sleep 0.8
shot 16-empty
test -f "$PROJECT_DIR/new-project.json"
python3 - "$PROJECT_DIR/new-project.json" <<'PY'
import json, sys
p = json.load(open(sys.argv[1]))
assert p.get("version") == 2, p.get("version")
assert p["channels"] == [] and p["patterns"] == [] and p["tracks"] == []
print("[redesign-v2] empty project state")
PY

python3 "$QA_DIR/verify_shots.py" "$OUTDIR/04-settings.png" "$OUTDIR/05-export.png"
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/00-project.png" "$OUTDIR/07-mixer.png"
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/00-project.png" "$OUTDIR/10-piano-roll.png"
echo "[redesign-v2] PASS"
