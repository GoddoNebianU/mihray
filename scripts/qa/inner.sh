#!/usr/bin/env bash
# Runs INSIDE the private KWin session (started by kwin-session.sh).
#
#   inner.sh <project> <artifact-dir> <scenario>
#
# KWin supplies DISPLAY/WAYLAND_DISPLAY for its private XWayland. We force the
# app to X11, launch it, wait for its window, publish state.env, and execute
# the scenario. The app is always killed by its recorded PID.
set -uo pipefail

PROJECT="${1:?usage: inner.sh <project> <artifact-dir> <scenario>}"
OUTDIR="${2:?usage: inner.sh <project> <artifact-dir> <scenario>}"
SCENARIO="${3:?usage: inner.sh <project> <artifact-dir> <scenario>}"

QA_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$QA_DIR/../.." && pwd)"
BIN="$REPO_ROOT/target/debug/mihray"
SCENARIO_FILE="$QA_DIR/scenarios/$SCENARIO.sh"
mkdir -p "$OUTDIR"

[[ -f "$SCENARIO_FILE" ]] || {
    echo "[inner] unknown scenario: $SCENARIO" >&2
    exit 2
}

APP_PID=""

pid_alive() { kill -0 "$1" 2>/dev/null; }

term_then_kill() { # pid
    local pid="$1" i
    pid_alive "$pid" || return 0
    kill -TERM "$pid" 2>/dev/null || return 0
    for i in $(seq 1 30); do
        pid_alive "$pid" || return 0
        sleep 0.1
    done
    kill -KILL "$pid" 2>/dev/null || true
}

cleanup() {
    local rc=$?
    trap - EXIT INT TERM
    if [[ -n "${APP_PID:-}" ]] && pid_alive "$APP_PID"; then
        # Guard against PID reuse: only kill the app binary we launched.
        if [[ -r "/proc/$APP_PID/exe" && \
              "$(readlink -f "/proc/$APP_PID/exe" 2>/dev/null)" == "$(readlink -f "$BIN")" ]]; then
            term_then_kill "$APP_PID"
            wait "$APP_PID" 2>/dev/null || true
        fi
    fi
    printf '%s\n' "$rc" >"$OUTDIR/inner.rc"
    exit "$rc"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# ---------------------------------------------------------------------------
# 1. Locate the private XWayland display. KWin normally passes DISPLAY.
# ---------------------------------------------------------------------------
if [[ -z "${DISPLAY:-}" ]]; then
    echo "[inner] DISPLAY not set by KWin; scanning recent X sockets" >&2
    orig="${MIHRAY_QA_ORIG_DISPLAY:-}"
    for sock in $(find /tmp/.X11-unix -maxdepth 1 -type s -name 'X*' 2>/dev/null | sort -r); do
        num="${sock##*/X}"
        [[ "$num" =~ ^[0-9]+$ ]] || continue
        [[ ":$num" == "$orig" ]] && continue
        [[ "$num" == "0" || "$num" == "1" ]] && continue
        if DISPLAY=":$num" xprop -root >/dev/null 2>&1; then
            export DISPLAY=":$num"
            break
        fi
    done
fi
[[ -n "${DISPLAY:-}" ]] || {
    echo "[inner] no usable XWayland DISPLAY" >&2
    exit 1
}

# Xwayland is up, but wait for the root window to answer before launching.
ok=0
for _ in $(seq 1 100); do
    if xprop -root >/dev/null 2>&1; then ok=1; break; fi
    sleep 0.1
done
(( ok )) || {
    echo "[inner] XWayland DISPLAY=$DISPLAY is not answering" >&2
    exit 1
}

# ---------------------------------------------------------------------------
# 2. Force X11 (never Wayland) for the app.
# ---------------------------------------------------------------------------
export MIHRAY_QA_WAYLAND_DISPLAY="${WAYLAND_DISPLAY:-}"
export MIHRAY_QA_WAYLAND_SOCKET="${WAYLAND_SOCKET:-}"
export WINIT_UNIX_BACKEND=x11
unset WAYLAND_DISPLAY WAYLAND_SOCKET
[[ -n "${XAUTHORITY:-}" ]] && export XAUTHORITY || unset XAUTHORITY

if [[ ! -x "$BIN" ]]; then
    echo "[inner] binary missing; building target/debug/mihray"
    if ! ( cd "$REPO_ROOT" && cargo build --offline ) >"$OUTDIR/build.log" 2>&1; then
        echo "[inner] build failed; see $OUTDIR/build.log" >&2
        tail -40 "$OUTDIR/build.log" >&2 || true
        exit 1
    fi
fi

# ---------------------------------------------------------------------------
# 3. Launch the app. Capture stdout+stderr for audio/startup failures.
# ---------------------------------------------------------------------------
echo "[inner] DISPLAY=$DISPLAY launching $BIN $PROJECT"
(
    cd "$(dirname "$PROJECT")" || exit 1
    exec "$BIN" "$PROJECT"
) >"$OUTDIR/app.log" 2>&1 &
APP_PID=$!
printf '%s\n' "$APP_PID" >"$OUTDIR/app.pid"

# ---------------------------------------------------------------------------
# 4. Wait up to 20 s for _NET_CLIENT_LIST to expose the app window.
# ---------------------------------------------------------------------------
WID=""
deadline=$((SECONDS + 20))
while (( SECONDS < deadline )); do
    if ! pid_alive "$APP_PID"; then
        echo "[inner] app exited before a window appeared; app.log:" >&2
        cat "$OUTDIR/app.log" >&2 || true
        exit 1
    fi

    raw="$(xprop -root _NET_CLIENT_LIST 2>/dev/null | sed -n 's/.*# //p')"
    raw="${raw//,/ }"
    first=""
    for w in $raw; do
        [[ -n "$first" ]] || first="$w"
        wpid="$(xprop -id "$w" _NET_WM_PID 2>/dev/null | sed -n 's/.*= *//p')"
        if [[ "$wpid" == "$APP_PID" ]]; then
            WID="$w"
            break
        fi
    done
    if [[ -z "$WID" && -n "$first" ]]; then
        # Fallback: this X server is private, so the only managed window is ours.
        for w in $raw; do
            name="$(xprop -id "$w" _NET_WM_NAME WM_NAME 2>/dev/null)"
            if [[ "$name" == *mihray* ]]; then WID="$w"; break; fi
        done
        [[ -n "$WID" ]] || WID="$first"
    fi
    [[ -n "$WID" ]] && break
    sleep 0.2
done

if [[ -z "$WID" ]]; then
    echo "[inner] timed out waiting for a window (DISPLAY=$DISPLAY)" >&2
    if pid_alive "$APP_PID"; then
        echo "[inner] app still running (PID $APP_PID); app.log:" >&2
    else
        echo "[inner] app exited; app.log:" >&2
    fi
    cat "$OUTDIR/app.log" >&2 || true
    exit 1
fi

# Give eframe one frame to paint before state.env is consumed by a scenario.
sleep 0.2

# ---------------------------------------------------------------------------
# 5. Publish aggregate state and run the scenario.
# ---------------------------------------------------------------------------
{
    printf 'export DISPLAY=%q\n' "$DISPLAY"
    printf 'export WID=%q\n' "$WID"
    printf 'export APP_PID=%q\n' "$APP_PID"
    printf 'export OUTDIR=%q\n' "$OUTDIR"
    printf 'export PROJECT=%q\n' "$PROJECT"
    printf 'export QA_DIR=%q\n' "$QA_DIR"
    printf 'export SCENARIO=%q\n' "$SCENARIO"
} >"$OUTDIR/state.env"

echo "[inner] DISPLAY=$DISPLAY WID=$WID APP_PID=$APP_PID"

set +e
bash "$SCENARIO_FILE" "$OUTDIR"
SCENARIO_RC=$?
set -e

# Scenario finished: kill the app by recorded PID (SIGTERM, then SIGKILL).
if pid_alive "$APP_PID"; then
    term_then_kill "$APP_PID"
    wait "$APP_PID" 2>/dev/null || true
fi
APP_PID=""

exit "$SCENARIO_RC"
