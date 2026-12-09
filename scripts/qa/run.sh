#!/usr/bin/env bash
# Reusable GUI QA harness for mihray.
#
#   bash scripts/qa/run.sh <scenario>
#
# Runs a private KWin Wayland session with a virtual output and XWayland,
# launches the app forced onto X11, then executes scenarios/<scenario>.sh.
# The real KDE/Wayland session is never touched: DISPLAY, WAYLAND_DISPLAY and
# WAYLAND_SOCKET are stripped before KWin starts, and this script re-execs
# itself under a private dbus-run-session.
#
# Teardown is PID-scoped only; never use process-name pattern kills.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

# ---------------------------------------------------------------------------
# 1. Re-exec under an isolated D-Bus session (once).
# ---------------------------------------------------------------------------
if [[ -z "${MIHRAY_QA_IN_DBUS:-}" ]]; then
    command -v dbus-run-session >/dev/null 2>&1 || {
        echo "[qa] dbus-run-session not found" >&2
        exit 127
    }
    # Keep the isolated bus + activated services off the caller's pipes: they
    # inherit descriptors and can otherwise keep a pipe open after KWin exits.
    RUN_TOKEN="$$-$(date +%s)-$RANDOM"
    export MIHRAY_QA_IN_DBUS=1
    export MIHRAY_QA_RUN_TOKEN="$RUN_TOKEN"
    export MIHRAY_QA_SOCKET="wayland-qa-$RUN_TOKEN"
    RUNTIME_DIR="${XDG_RUNTIME_DIR:-/tmp}"
    LOG="$(mktemp "${TMPDIR:-/tmp}/mihray-qa-dbus.XXXXXX.log")"

    cleanup_parent() {
        local rc=$? envf pid alive
        trap - EXIT INT TERM
        local pids=()
        for envf in /proc/[0-9]*/environ; do
            [[ -r "$envf" ]] || continue
            pid="${envf#/proc/}"
            pid="${pid%/environ}"
            [[ "$pid" == "$$" ]] && continue
            if cat "$envf" 2>/dev/null | tr '\0' '\n' | grep -qx "MIHRAY_QA_RUN_TOKEN=$RUN_TOKEN"; then
                pids+=("$pid")
            fi
        done
        for pid in "${pids[@]}"; do kill -TERM "$pid" 2>/dev/null || true; done
        for _ in $(seq 1 30); do
            alive=0
            for pid in "${pids[@]}"; do
                kill -0 "$pid" 2>/dev/null && alive=1
            done
            (( alive )) || break
            sleep 0.1
        done
        for pid in "${pids[@]}"; do kill -KILL "$pid" 2>/dev/null || true; done
        rm -f "$RUNTIME_DIR/$MIHRAY_QA_SOCKET" "$RUNTIME_DIR/$MIHRAY_QA_SOCKET.lock"
        rm -f "$LOG"
        exit "$rc"
    }
    trap cleanup_parent EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM

    set +e
    dbus-run-session -- bash "$SCRIPT_DIR/run.sh" "$@" >"$LOG" 2>&1
    rc=$?
    set -e
    grep -E '^\[(qa|inner|smoke)\]|^PASS:|^FAIL:|^(00|01)-[^ ]+\.png:|^diff:' "$LOG" || true
    if (( rc != 0 )); then
        echo "--- full harness log ($LOG) ---"
        cat "$LOG"
    fi
    exit "$rc"
fi

export PYTHONDONTWRITEBYTECODE=1

usage() {
    echo "usage: bash scripts/qa/run.sh <scenario>" >&2
    echo "available:" >&2
    for f in "$SCRIPT_DIR"/scenarios/*.sh; do
        [[ -e "$f" ]] && echo "  $(basename "$f" .sh)" >&2
    done
    exit 2
}

[[ $# -ge 1 ]] || usage
SCENARIO="$1"
shift || true
SCENARIO_FILE="$SCRIPT_DIR/scenarios/$SCENARIO.sh"
[[ -f "$SCENARIO_FILE" ]] || {
    echo "[qa] unknown scenario: $SCENARIO" >&2
    usage
}

# ---------------------------------------------------------------------------
# 2. Fresh artifact directory + fixture (never touches repo project.json).
# ---------------------------------------------------------------------------
STAMP="$(date +%Y%m%d-%H%M%S)"
OUTDIR="$SCRIPT_DIR/artifacts/${STAMP}-${SCENARIO}"
n=1
while [[ -e "$OUTDIR" ]]; do
    OUTDIR="$SCRIPT_DIR/artifacts/${STAMP}-${SCENARIO}-${n}"
    n=$((n + 1))
done
PROJECT_DIR="$OUTDIR/project"
PROJECT_FILE="$PROJECT_DIR/project.json"
mkdir -p "$PROJECT_DIR"

python3 "$SCRIPT_DIR/fixture.py" "$PROJECT_DIR" >"$OUTDIR/fixture.log" 2>&1 || {
    echo "[qa] fixture generation failed; see $OUTDIR/fixture.log" >&2
    exit 1
}

# ---------------------------------------------------------------------------
# 3. Build the app if the binary is missing or older than its inputs.
#    Building is allowed; source files are never modified.
# ---------------------------------------------------------------------------
BIN="$REPO_ROOT/target/debug/mihray"
needs_build=0
if [[ ! -x "$BIN" ]]; then
    needs_build=1
elif [[ -n "$(find "$REPO_ROOT/src" "$REPO_ROOT/Cargo.toml" "$REPO_ROOT/Cargo.lock" \
        -type f -newer "$BIN" -print -quit 2>/dev/null)" ]]; then
    needs_build=1
fi
if (( needs_build )); then
    echo "[qa] building target/debug/mihray (cargo build --offline)"
    if ! ( cd "$REPO_ROOT" && cargo build --offline ) >"$OUTDIR/build.log" 2>&1; then
        echo "[qa] build failed; see $OUTDIR/build.log" >&2
        tail -40 "$OUTDIR/build.log" >&2 || true
        exit 1
    fi
fi
[[ -x "$BIN" ]] || {
    echo "[qa] app binary missing: $BIN" >&2
    exit 1
}

# ---------------------------------------------------------------------------
# 4. Launch a private nested KWin. KWin gets DISPLAY/WAYLAND_* stripped so it
#    can never attach to the user's locked session.
# ---------------------------------------------------------------------------
SOCKET="${MIHRAY_QA_SOCKET:-wayland-qa-$$}"
RUNTIME_DIR="${XDG_RUNTIME_DIR:-/tmp}"
SOCKET_PATH="$RUNTIME_DIR/$SOCKET"
rm -f "$SOCKET_PATH" "$SOCKET_PATH.lock"

export MIHRAY_QA_QA_DIR="$SCRIPT_DIR"
export MIHRAY_QA_REPO_ROOT="$REPO_ROOT"
export MIHRAY_QA_ORIG_DISPLAY="${DISPLAY:-}"
export MIHRAY_QA_PROJECT="$PROJECT_FILE"
export MIHRAY_QA_OUTDIR="$OUTDIR"
export MIHRAY_QA_SCENARIO="$SCENARIO"
export MIHRAY_QA_SOCKET="$SOCKET"

KWIN_PID=""
APP_PID=""
PORTAL_STUB_PID=""

pid_alive() { kill -0 "$1" 2>/dev/null; }

proc_has_arg() { # pid needle
    [[ -r "/proc/$1/cmdline" ]] || return 1
    tr '\0' '\n' <"/proc/$1/cmdline" 2>/dev/null | grep -Fqx -- "$2"
}

app_pid_matches() { # pid
    [[ -r "/proc/$1/exe" ]] || return 1
    [[ "$(readlink -f "/proc/$1/exe" 2>/dev/null)" == "$(readlink -f "$BIN")" ]]
}

kwin_pid_matches() { # pid
    proc_has_arg "$1" "$SOCKET"
}

term_then_kill() { # pid
    local pid="$1" i
    pid_alive "$pid" || return 0
    kill -TERM "$pid" 2>/dev/null || return 0
    for i in $(seq 1 50); do
        pid_alive "$pid" || return 0
        sleep 0.1
    done
    kill -KILL "$pid" 2>/dev/null || true
}

cleanup() {
    local rc=$?
    trap - EXIT INT TERM

    # App first, then KWin. Only kill PIDs that still point at our artifacts.
    if [[ -f "$OUTDIR/state.env" ]]; then
        local recorded_app
        recorded_app="$(sed -n 's/^\(export \)\{0,1\}APP_PID=\([0-9][0-9]*\)$/\2/p' "$OUTDIR/state.env" | head -n1)"
        [[ -n "$recorded_app" ]] && APP_PID="$recorded_app"
    fi
    if [[ -n "${APP_PID:-}" ]] && pid_alive "$APP_PID" && app_pid_matches "$APP_PID"; then
        term_then_kill "$APP_PID"
    fi
    if [[ -n "${KWIN_PID:-}" ]] && pid_alive "$KWIN_PID" && kwin_pid_matches "$KWIN_PID"; then
        term_then_kill "$KWIN_PID"
    fi
    if [[ -n "${PORTAL_STUB_PID:-}" ]] && pid_alive "$PORTAL_STUB_PID"; then
        term_then_kill "$PORTAL_STUB_PID"
    fi

    rm -f "$SOCKET_PATH" "$SOCKET_PATH.lock"
    exit "$rc"
}
trap cleanup EXIT INT TERM

echo "[qa] artifacts: $OUTDIR"

# The file chooser is a desktop-portal dialog owned by the compositor's
# session, which the nested harness cannot capture or drive. Claim
# org.freedesktop.portal.Desktop before KWin can activate the real portal, and
# answer OpenFile with the fixture so File -> Open still tests the app's real
# portal request path end to end.
if [[ "$SCENARIO" == "lifecycle" ]]; then
    python3 "$SCRIPT_DIR/portal-stub.py" "$PROJECT_FILE" \
        >"$OUTDIR/portal-stub.log" 2>&1 &
    PORTAL_STUB_PID=$!
    for _ in $(seq 1 50); do
        grep -q '^ready$' "$OUTDIR/portal-stub.log" 2>/dev/null && break
        sleep 0.1
    done
fi

echo "[qa] starting nested KWin (socket $SOCKET, virtual 1440x900)"

env -u DISPLAY -u WAYLAND_DISPLAY -u WAYLAND_SOCKET -u XAUTHORITY \
    kwin_wayland \
    --virtual \
    --socket "$SOCKET" \
    --width 1440 --height 900 \
    --no-lockscreen \
    --no-global-shortcuts \
    --no-kactivities \
    --xwayland \
    --exit-with-session="$SCRIPT_DIR/kwin-session.sh" \
    >"$OUTDIR/kwin.log" 2>&1 &
KWIN_PID=$!
echo "[qa] KWin PID $KWIN_PID"

# ---------------------------------------------------------------------------
# 5. Wait for KWin to finish (it exits when kwin-session.sh/inner.sh exits).
# ---------------------------------------------------------------------------
set +e
wait "$KWIN_PID"
KWIN_RC=$?
set -e
KWIN_PID="" # reaped; cleanup must not signal a recycled PID

if [[ ! -f "$OUTDIR/inner.rc" ]]; then
    echo "[qa] KWin exited (rc=$KWIN_RC) before the scenario completed" >&2
    tail -60 "$OUTDIR/kwin.log" >&2 || true
    tail -40 "$OUTDIR/app.log" >&2 || true
    exit 1
fi
INNER_RC="$(cat "$OUTDIR/inner.rc" 2>/dev/null || echo 1)"

if [[ -f "$OUTDIR/state.env" ]]; then
    # shellcheck disable=SC1090
    . "$OUTDIR/state.env"
    echo "[qa] DISPLAY=$DISPLAY"
    echo "[qa] WID=$WID"
    echo "[qa] APP_PID=$APP_PID"
fi
echo "[qa] scenario=$SCENARIO inner_rc=$INNER_RC kwin_rc=$KWIN_RC"

exit "$INNER_RC"
