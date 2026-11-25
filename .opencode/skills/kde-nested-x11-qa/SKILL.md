---
name: kde-nested-x11-qa
description: >-
  Screenshot and drive a Linux GUI app inside a private nested KWin Wayland
  session on XWayland. Use when the real KDE session is locked or unavailable,
  or when normal capture fails: "screenshot a GUI app while the KDE session is
  locked", "headless GUI QA on KWin Wayland", "XTEST click nested XWayland",
  "capture a window without portal/spectacle". Works for Rust/egui/eframe and
  any X11 client; never touches the live session.
---

# KDE nested X11 QA

Private KWin Wayland session + XWayland + XTEST. The real session (e.g.
`wayland-1`, `DISPLAY=:0`/`:1`) is never contacted, locked or unlocked.

## When to use

- The user's KDE session is locked: portals/spectacle return black or time out.
- You need deterministic screenshots and synthetic clicks for an X11 app.
- CI/headless box with a compositor but no usable X server.
- Do NOT use for native Wayland clients; this harness forces X11
  (`WINIT_UNIX_BACKEND=x11`, `WAYLAND_DISPLAY`/`WAYLAND_SOCKET` unset).

## Quick start (mihray repo)

```bash
cd /home/goddonebianu/Code/mihray
bash scripts/qa/run.sh smoke

# If PipeWire/Pulse stream creation hangs, force a silent ALSA null sink:
ALSA_CONFIG_PATH=$PWD/scripts/qa/alsa-null.conf bash scripts/qa/run.sh smoke
```

The script re-execs itself under `dbus-run-session`, starts:

```text
kwin_wayland --virtual --socket wayland-qa-$$ --width 1440 --height 900 \
  --no-lockscreen --no-global-shortcuts --no-kactivities --xwayland \
  --exit-with-session=$PWD/scripts/qa/kwin-session.sh
```

then `scripts/qa/inner.sh` launches `target/debug/mihray <fixture-project>`,
writes `<artifact-dir>/state.env`, and runs `scripts/qa/scenarios/<name>.sh`.
Artifacts land in `scripts/qa/artifacts/<timestamp>-<scenario>/`; exit status is
the scenario's status.

## Coordinates

- Default is **window-local** (origin from `$WID` via `XTranslateCoordinates`).
- Smoke uses `(22,12)` for Play; it was verified against the rendered button
  box `(9,3)-(41,20)` in the 1280x720 window.
- `xin.py` commands: `origin`, `pointer`, `focus`, `backend`, `move`,
  `click`, `rclick`, `mclick`, `drag`, `key`, `hotkey`, `type`, `sleep`.
  `backend` prints `xtest`, `fake` or `warp` for the active injection path.
- Pass `--root` before a command for absolute X coordinates.
- Example: `python3 "$QA_DIR/xin.py" click 22 12` clicks Play at window-local
  (22,12). `python3 "$QA_DIR/xin.py" origin` prints the window offset.
- Always source `state.env` in scenarios; it exports
  `DISPLAY`, `WID`, `APP_PID`, `OUTDIR`, `PROJECT`, `QA_DIR`, `SCENARIO`.

## Capture

```bash
bash scripts/qa/shot.sh "$OUTDIR/00-initial.png" "$OUTDIR/state.env"
```

This runs `ffmpeg -f x11grab -draw_mouse 0 -window_id "$WID" -i "$DISPLAY"`.
The nested compositor's ScreenShot2 API hangs and ImageMagick `import` cannot
address the window; ffmpeg x11grab is the reliable path.

## Adding a scenario

Create `scripts/qa/scenarios/<name>.sh`:

```bash
#!/usr/bin/env bash
set -euo pipefail
OUTDIR="${1:?}"
source "$OUTDIR/state.env"
sleep 1
bash "$QA_DIR/shot.sh" "$OUTDIR/00-initial.png" "$OUTDIR/state.env"
python3 "$QA_DIR/xin.py" click 22 12
sleep 0.8
bash "$QA_DIR/shot.sh" "$OUTDIR/01-playing.png" "$OUTDIR/state.env"
python3 "$QA_DIR/verify_shots.py" "$OUTDIR/00-initial.png" "$OUTDIR/01-playing.png"
```

`verify_shots.py` enforces >10 kB, mean luminance >5, variance >0, and a
non-None `ImageChops` diff bbox. The fixture (`fixture.py`) is regenerated per
run under the artifact dir, never in the repo or `/tmp/mihray_demo`.

## Pitfalls

- **Portal black screenshots**: `org.freedesktop.portal.Screenshot` /
  spectacle / flameshot target the real locked session. Do not use them.
- **Wayland leaks**: unset `WAYLAND_DISPLAY`/`WAYLAND_SOCKET` for the app and
  leave `WINIT_UNIX_BACKEND=x11`; otherwise it may connect to the real session
  or fail to map an X11 window.
- **KWin 6.8 exit syntax**: `--exit-with-session` takes exactly one program
  path; `--exit-with-session -- bash inner.sh …` is rejected/ignored. Use the
  `kwin-session.sh` wrapper, which forwards env to `inner.sh` with args.
- **Never touch the real session**: strip `DISPLAY`/`WAYLAND_*`/`XAUTHORITY`
  when starting KWin; never `pkill -f kwin_wayland`/`mihray`. Kill only PIDs
  recorded by the harness (app first, then KWin) and remove
  `$XDG_RUNTIME_DIR/wayland-qa-*` sockets.
- **XTest is accepted but dead here**: on KWin 6.8's virtual backend +
  Xwayland 24.1, `XTestFakeMotionEvent`/`XTestFakeButtonEvent` return success
  but are not delivered to clients. `xin.py` probes motion with
  `XQueryPointer`; when it fails it uses KWin's
  `org_kde_kwin_fake_input` protocol (`kwin_fake_input.py`) over the private
  `MIHRAY_QA_WAYLAND_DISPLAY`. XTest remains the primary path on normal X
  servers. Never point the fake-input client at an ambient `WAYLAND_DISPLAY`.
- **Leftover D-Bus services**: the private bus can leave
  `xdg-desktop-portal-kde` behind. `run.sh` tags the run with
  `MIHRAY_QA_RUN_TOKEN`, kills remaining tagged PIDs (TERM then KILL) and
  removes the exact `wayland-qa-*` socket. Never fall back to `pkill -f`.
- **Window id format**: `xprop -root _NET_CLIENT_LIST` yields hex ids; `WID`
  is stored as-is and accepted by both `xin.py` and ffmpeg. Wait up to 20 s
  for the id; do not screenshot before the client is mapped.
- **Audio/startup failures**: the app exits if CPAL finds no output device.
  Its stderr is always in `<artifact-dir>/app.log`; report it, do not patch
  the app to work around it. On machines where PipeWire/Pulse stream creation
  hangs during startup, run the harness with
  `ALSA_CONFIG_PATH=$PWD/scripts/qa/alsa-null.conf`; this makes audio silent
  but keeps all GUI behavior testable.
- **Scenario coverage**: `features` exercises the current GUI batch (scene
  thumbnails, solo/mute, project BPM/key, timeline and piano-roll ruler
  seek/play, bottom horizontal scrollbar, right-click multi-note delete, and
  piano-key feedback). `editor-tools`, `layout-guards`, `agent-live`,
  `agent-structural`, and `export` remain regression scenarios.
- **Build**: the harness runs `cargo build --offline` only when the binary is
  missing or older than `src/`, `Cargo.toml`, `Cargo.lock`. Source is never
  edited.
- **Repeat runs**: each run gets a unique artifact dir, socket name and
  fixture copy; safe to run twice in a row.
