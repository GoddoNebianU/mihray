#!/usr/bin/env bash
# Runtime project lifecycle: close to welcome, reopen the fixture, create a new project.
set -euo pipefail

OUTDIR="${1:?usage: lifecycle.sh <artifact-dir>}"
# shellcheck disable=SC1090
source "$OUTDIR/state.env"
SHOT="bash $QA_DIR/shot.sh"
X="python3 $QA_DIR/xin.py"

sleep 1
$SHOT "$OUTDIR/00-project.png" "$OUTDIR/state.env"

# File -> Close Project -> welcome state.
$X click 20 10
sleep 0.3
$X click 47 240
sleep 0.8
$SHOT "$OUTDIR/01-closed.png" "$OUTDIR/state.env"

# File -> Open Project opens the desktop portal file chooser, answered here by
# portal-stub.py (started by run.sh before KWin claims the portal bus name).
$X click 20 10
sleep 0.3
$X click 47 67
sleep 1.2
$SHOT "$OUTDIR/03-reopened.png" "$OUTDIR/state.env"
grep -q '^responded ' "$OUTDIR/portal-stub.log"

# File -> New Project -> accept the prefilled new project path.
NEW="$(dirname "$PROJECT")/new-project.json"
$X click 20 10
sleep 0.3
$X click 47 37
sleep 0.6
$SHOT "$OUTDIR/04-new-dialog.png" "$OUTDIR/state.env"
$X move 818 426
sleep 0.4
$X click 818 426
sleep 0.8
$SHOT "$OUTDIR/05-new-project.png" "$OUTDIR/state.env"

test -f "$NEW"
python3 -c 'import json,sys; p=json.load(open(sys.argv[1])); assert p.get("version")==2, p.get("version"); assert p["channels"]==[] and p["patterns"]==[] and p["tracks"]==[]; print("new project ok")' "$NEW"

python3 "$QA_DIR/verify_shots.py" "$OUTDIR/00-project.png" "$OUTDIR/01-closed.png"
# The reopened project view must replace the welcome screen after Open.
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/01-closed.png" "$OUTDIR/03-reopened.png"
test "$(stat -c%s "$OUTDIR/03-reopened.png")" -ge "$(stat -c%s "$OUTDIR/01-closed.png")"
echo "[lifecycle] PASS"
