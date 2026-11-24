#!/usr/bin/env bash
# KWin session entry point. KWin's --exit-with-session takes exactly one
# program path (KWin 6.8 rejects `--exit-with-session -- bash inner.sh ...`),
# so this tiny wrapper forwards the environment to inner.sh with real args.
set -euo pipefail

: "${MIHRAY_QA_QA_DIR:?missing MIHRAY_QA_QA_DIR}"
: "${MIHRAY_QA_PROJECT:?missing MIHRAY_QA_PROJECT}"
: "${MIHRAY_QA_OUTDIR:?missing MIHRAY_QA_OUTDIR}"
: "${MIHRAY_QA_SCENARIO:?missing MIHRAY_QA_SCENARIO}"

exec bash "$MIHRAY_QA_QA_DIR/inner.sh" \
    "$MIHRAY_QA_PROJECT" \
    "$MIHRAY_QA_OUTDIR" \
    "$MIHRAY_QA_SCENARIO"
