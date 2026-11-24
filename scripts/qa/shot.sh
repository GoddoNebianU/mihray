#!/usr/bin/env bash
# Capture the mihray window from the nested XWayland session.
# Requires state.env (DISPLAY, WID) in the same directory.
#
#   bash scripts/qa/shot.sh <out.png> [state.env]
#
# state.env is normally <OUTDIR>/state.env and contains DISPLAY/WID. Uses
# ffmpeg's x11grab -window_id. Portals/spectacle are unusable while the real
# KDE session is locked; ImageMagick import cannot capture the nested
# compositor correctly either.
set -euo pipefail

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUT="${1:?usage: shot.sh <out.png> [state.env]}"
if [[ $# -ge 2 ]]; then
    STATE="$2"
elif [[ -n "${OUTDIR:-}" && -f "$OUTDIR/state.env" ]]; then
    STATE="$OUTDIR/state.env"
else
    STATE="$DIR/state.env"
fi
[[ -f "$STATE" ]] || {
    echo "[shot] state file not found: $STATE" >&2
    exit 1
}
# shellcheck disable=SC1090
source "$STATE"

: "${DISPLAY:?state.env has no DISPLAY}"
: "${WID:?state.env has no WID}"

MOUSE=0
[[ "${SHOT_DRAW_MOUSE:-0}" == "1" ]] && MOUSE=1

rm -f "$OUT"
if ! ffmpeg -hide_banner -loglevel error \
    -f x11grab -draw_mouse "$MOUSE" -window_id "$WID" -i "$DISPLAY" \
    -frames:v 1 -y "$OUT" 2>"$OUT.ffmpeg.log"; then
    echo "[shot] ffmpeg failed for DISPLAY=$DISPLAY WID=$WID" >&2
    cat "$OUT.ffmpeg.log" >&2 || true
    exit 1
fi
[[ -s "$OUT" ]] || {
    echo "[shot] ffmpeg produced no data: $OUT" >&2
    exit 1
}
ls -l "$OUT"
