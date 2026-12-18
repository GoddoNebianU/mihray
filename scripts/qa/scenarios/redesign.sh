#!/usr/bin/env bash
# Redesign: FL-style shell screenshots (playlist, File menu, dialogs, Mixer, piano roll, clip drag).
set -euo pipefail

OUTDIR="${1:?usage: redesign.sh <artifact-dir>}"
# shellcheck disable=SC1090
source "$OUTDIR/state.env"
SHOT="bash $QA_DIR/shot.sh"
X="python3 $QA_DIR/xin.py"

sleep 1
$SHOT "$OUTDIR/00-playlist.png" "$OUTDIR/state.env"

# File menu (Export / New / Open / Close / Settings live here).
$X click 20 10
sleep 0.4
$SHOT "$OUTDIR/01-file-menu.png" "$OUTDIR/state.env"

# New Project dialog (do not confirm; backdrop click cancels).
$X click 47 37
sleep 0.5
$SHOT "$OUTDIR/02-new-dialog.png" "$OUTDIR/state.env"
$X click 1200 700
sleep 0.3

# Project Settings dialog (Key + SoundFont).
$X click 20 10
sleep 0.3
$X click 47 164
sleep 0.5
$SHOT "$OUTDIR/03-settings.png" "$OUTDIR/state.env"
$X click 1200 700
sleep 0.3

# Export Audio dialog.
$X click 20 10
sleep 0.3
$X click 47 196
sleep 0.5
$SHOT "$OUTDIR/04-export.png" "$OUTDIR/state.env"
$X click 1200 700
sleep 0.3

# Mixer tab.
$X click 96 78
sleep 0.6
$SHOT "$OUTDIR/05-mixer.png" "$OUTDIR/state.env"

# Back to playlist, then open the first clip's pattern in the piano roll.
$X click 25 78
sleep 0.5
$X dclick 560 178
sleep 0.8
$SHOT "$OUTDIR/06-piano-roll.png" "$OUTDIR/state.env"

# Close the piano roll and return to the playlist.
$X click 25 78
sleep 0.6
$SHOT "$OUTDIR/07-back-to-playlist.png" "$OUTDIR/state.env"

# Drag the first clip right; the app must persist the new beat start as v2 JSON.
$X drag 560 178 660 178
sleep 0.8
$SHOT "$OUTDIR/08-clip-dragged.png" "$OUTDIR/state.env"
python3 -c 'import json,sys; p=json.load(open(sys.argv[1])); assert p.get("version")==2, p.get("version"); s=p["tracks"][0]["clips"][0]["start"]; assert s>2.0, s; print("clip start after drag =", s)' "$PROJECT"

python3 "$QA_DIR/verify_shots.py" "$OUTDIR/00-playlist.png" "$OUTDIR/02-new-dialog.png"
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/00-playlist.png" "$OUTDIR/05-mixer.png"
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/00-playlist.png" "$OUTDIR/06-piano-roll.png"
echo "[redesign] PASS"
