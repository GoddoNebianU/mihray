#!/usr/bin/env bash
# Smoke: capture idle UI, click Play via XTEST, capture playing UI, verify.
set -euo pipefail

OUTDIR="${1:-${OUTDIR:-}}"
: "${OUTDIR:?usage: smoke.sh <artifact-dir>}"
# shellcheck disable=SC1090
source "$OUTDIR/state.env"

echo "[smoke] window origin: $(python3 "$QA_DIR/xin.py" origin)"
echo "[smoke] input backend: $(python3 "$QA_DIR/xin.py" backend)"
sleep 1

bash "$QA_DIR/shot.sh" "$OUTDIR/00-initial.png" "$OUTDIR/state.env"

python3 "$QA_DIR/xin.py" click 22 12
sleep 0.8

bash "$QA_DIR/shot.sh" "$OUTDIR/01-playing.png" "$OUTDIR/state.env"

python3 "$QA_DIR/verify_shots.py" "$OUTDIR/00-initial.png" "$OUTDIR/01-playing.png"
