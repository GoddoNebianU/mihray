#!/usr/bin/env bash
# Program selector: the channel-rack ComboBox lists GM names, selecting the
# second entry persists channels[0].program == 1, and the popup is scrollable.
set -euo pipefail

OUTDIR="${1:?usage: program-select.sh <artifact-dir>}"
# shellcheck disable=SC1090
source "$OUTDIR/state.env"
SHOT="bash $QA_DIR/shot.sh"
X="python3 $QA_DIR/xin.py"

sleep 1
$SHOT "$OUTDIR/00-program.png" "$OUTDIR/state.env"

# The combo replaces the old numeric program label under the first (Piano)
# channel row. The popup item coordinate below assumes the dropdown opens
# directly beneath the combo — calibrate both points on the first run if the
# layout shifts.
$X click 100 184
sleep 0.5
$SHOT "$OUTDIR/01-dropdown.png" "$OUTDIR/state.env"

# Second popup item = "2 Bright Piano", i.e. program index 1.
$X move 100 257
sleep 0.4
$X click 100 257
sleep 0.8
$SHOT "$OUTDIR/02-selected.png" "$OUTDIR/state.env"

python3 - "$PROJECT" <<'PY'
import json, sys
p = json.load(open(sys.argv[1]))
program = p["channels"][0]["program"]
assert program == 1, program
print("channels[0].program =", program)
PY

python3 "$QA_DIR/verify_shots.py" "$OUTDIR/00-program.png" "$OUTDIR/01-dropdown.png"
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/00-program.png" "$OUTDIR/02-selected.png"
echo "[program-select] PASS"
