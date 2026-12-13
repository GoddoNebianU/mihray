#!/usr/bin/env python3
"""Input injection for the nested XWayland QA session.

Coordinates are WINDOW-LOCAL by default (window id from $WID, translated to
root coordinates with XTranslateCoordinates). Pass --root for absolute X
coordinates. DISPLAY comes from the environment.

XTEST is attempted first. On KWin 6.8's virtual backend Xwayland 24.1 accepts
XTest motion/buttons but KWin does not deliver them, so xin.py detects that
(by checking XQueryPointer after a probe motion) and falls back to KWin's
org_kde_kwin_fake_input protocol over MIHRAY_QA_WAYLAND_DISPLAY. That socket is
created by the harness only; the user's real Wayland session is never used.

Commands:
  origin                         print "x y" window origin on root
  pointer                        print pointer root/window coords + button mask
  focus                          print X input focus window id
  resize W H                     resize the client window
  backend                        print xtest|fake|warp input backend
  move X Y
  click X Y | rclick X Y | mclick X Y | dclick X Y
  hold X Y SECONDS               (press, wait, release)
  drag X1 Y1 X2 Y2 [--steps N]   (default 18)
  key KEYSYM                     e.g. Return, Escape, space
  hotkey MOD+MOD+KEYSYM          e.g. ctrl+s, ctrl+shift+p
  type TEXT...
  sleep SECONDS
"""
import ctypes
import ctypes.util
import os
import sys
import time

c_int = ctypes.c_int
c_uint = ctypes.c_uint
c_ulong = ctypes.c_ulong
c_char_p = ctypes.c_char_p
c_void_p = ctypes.c_void_p

x11 = ctypes.CDLL(ctypes.util.find_library("X11") or "libX11.so.6")
xtst = ctypes.CDLL(ctypes.util.find_library("Xtst") or "libXtst.so.6")

x11.XOpenDisplay.restype = c_void_p
x11.XOpenDisplay.argtypes = [c_char_p]
x11.XDefaultScreen.restype = c_int
x11.XDefaultScreen.argtypes = [c_void_p]
x11.XDefaultRootWindow.restype = c_ulong
x11.XDefaultRootWindow.argtypes = [c_void_p]
x11.XStringToKeysym.restype = c_ulong
x11.XStringToKeysym.argtypes = [c_char_p]
x11.XKeysymToKeycode.restype = ctypes.c_ubyte
x11.XKeysymToKeycode.argtypes = [c_void_p, c_ulong]
x11.XFlush.argtypes = [c_void_p]
x11.XSync.argtypes = [c_void_p, c_int]
x11.XTranslateCoordinates.argtypes = [
    c_void_p,
    c_ulong,
    c_ulong,
    c_int,
    c_int,
    ctypes.POINTER(c_int),
    ctypes.POINTER(c_int),
    ctypes.POINTER(c_ulong),
]
x11.XTranslateCoordinates.restype = c_int
x11.XQueryPointer.argtypes = [
    c_void_p,
    c_ulong,
    ctypes.POINTER(c_ulong),
    ctypes.POINTER(c_ulong),
    ctypes.POINTER(c_int),
    ctypes.POINTER(c_int),
    ctypes.POINTER(c_int),
    ctypes.POINTER(c_int),
    ctypes.POINTER(c_uint),
]
x11.XQueryPointer.restype = c_int
x11.XGetInputFocus.argtypes = [c_void_p, ctypes.POINTER(c_ulong), ctypes.POINTER(c_int)]
x11.XGetInputFocus.restype = c_int
x11.XWarpPointer.argtypes = [
    c_void_p,
    c_ulong,
    c_ulong,
    c_int,
    c_int,
    c_uint,
    c_uint,
    c_int,
    c_int,
]
x11.XWarpPointer.restype = c_int
x11.XResizeWindow.argtypes = [c_void_p, c_ulong, c_uint, c_uint]
x11.XResizeWindow.restype = c_int

xtst.XTestFakeMotionEvent.argtypes = [c_void_p, c_int, c_int, c_int, c_ulong]
xtst.XTestFakeMotionEvent.restype = c_int
xtst.XTestFakeButtonEvent.argtypes = [c_void_p, c_uint, c_int, c_ulong]
xtst.XTestFakeButtonEvent.restype = c_int
xtst.XTestFakeKeyEvent.argtypes = [c_void_p, c_uint, c_int, c_ulong]
xtst.XTestFakeKeyEvent.restype = c_int

dpy = x11.XOpenDisplay(None)
if not dpy:
    raise SystemExit("cannot open DISPLAY")
screen = x11.XDefaultScreen(dpy)
root = x11.XDefaultRootWindow(dpy)

_xtest_motion = None


def window_id():
    raw = os.environ.get("WID")
    if not raw:
        return 0
    try:
        return int(raw, 0)
    except ValueError:
        raise SystemExit(f"invalid WID: {raw!r}")


def origin():
    """Window-local (0,0) in root coordinates."""
    wid = window_id()
    if not wid:
        return 0, 0
    x = c_int(0)
    y = c_int(0)
    child = c_ulong(0)
    ok = x11.XTranslateCoordinates(
        dpy, wid, root, 0, 0, ctypes.byref(x), ctypes.byref(y), ctypes.byref(child)
    )
    return (x.value, y.value) if ok else (0, 0)


def resize(width, height):
    """Resize the app window (client area) so reflow can be checked."""
    x11.XResizeWindow(dpy, window_id(), int(width), int(height))
    flush()
    sync()


def query_pointer():
    root_ret = c_ulong(0)
    child = c_ulong(0)
    rx, ry = c_int(0), c_int(0)
    wx, wy = c_int(0), c_int(0)
    mask = c_uint(0)
    ok = x11.XQueryPointer(
        dpy, root, ctypes.byref(root_ret), ctypes.byref(child),
        ctypes.byref(rx), ctypes.byref(ry), ctypes.byref(wx), ctypes.byref(wy),
        ctypes.byref(mask),
    )
    return ok, rx.value, ry.value, wx.value, wy.value, mask.value


def input_focus():
    focus = c_ulong(0)
    revert = c_int(0)
    x11.XGetInputFocus(dpy, ctypes.byref(focus), ctypes.byref(revert))
    return focus.value


def flush():
    x11.XFlush(dpy)


def sync():
    x11.XSync(dpy, 0)


def xtest_motion_works():
    global _xtest_motion
    if _xtest_motion is not None:
        return _xtest_motion
    ok, px, py, _, _, _ = query_pointer()
    if not ok:
        _xtest_motion = False
        return False
    tx, ty = px + 16, py + 16
    xtst.XTestFakeMotionEvent(dpy, screen, tx, ty, 0)
    flush()
    sync()
    ok2, ax, ay, _, _, _ = query_pointer()
    _xtest_motion = bool(ok2 and ax == tx and ay == ty)
    if _xtest_motion:
        x11.XWarpPointer(dpy, 0, root, 0, 0, 0, 0, px, py)
        flush()
        sync()
    return _xtest_motion


def open_fake():
    try:
        from kwin_fake_input import FakeInput

        return FakeInput()
    except Exception as exc:
        if os.environ.get("MIHRAY_QA_DEBUG"):
            print(f"fake input unavailable: {exc}", file=sys.stderr)
        return None


def backend_name():
    if xtest_motion_works():
        return "xtest"
    fake = open_fake()
    if fake is not None:
        fake.close()
        return "fake"
    return "warp"


LINUX_BUTTONS = {1: 272, 2: 274, 3: 273}


def xytest_button(btn, hold=0.06):
    xtst.XTestFakeButtonEvent(dpy, btn, 1, 0)
    flush()
    time.sleep(hold)
    xtst.XTestFakeButtonEvent(dpy, btn, 0, 0)
    flush()
    sync()
    time.sleep(0.02)


def move(x, y, fake=None):
    xi, yi = int(round(x)), int(round(y))
    if xtest_motion_works():
        xtst.XTestFakeMotionEvent(dpy, screen, xi, yi, 0)
        flush()
        sync()
        return
    own = fake is None
    fake = fake or open_fake()
    if fake is not None:
        try:
            fake.move_abs(xi, yi)
            return
        finally:
            if own:
                fake.close()
    x11.XWarpPointer(dpy, 0, root, 0, 0, 0, 0, xi, yi)
    flush()


def button(x, y, btn=1, hold=0.06):
    xi, yi = int(round(x)), int(round(y))
    if xtest_motion_works():
        xtst.XTestFakeMotionEvent(dpy, screen, xi, yi, 0)
        flush()
        sync()
        xytest_button(btn, hold)
        return
    fake = open_fake()
    if fake is not None:
        try:
            fake.click_at(xi, yi, LINUX_BUTTONS.get(btn, 272), hold=hold)
            return
        finally:
            fake.close()
    x11.XWarpPointer(dpy, 0, root, 0, 0, 0, 0, xi, yi)
    flush()
    xytest_button(btn, hold)


def double_button(x, y, btn=1, hold=0.04, gap=0.06):
    """Two presses on one input connection so the double-click lands inside egui's window."""
    xi, yi = int(round(x)), int(round(y))
    if xtest_motion_works():
        xtst.XTestFakeMotionEvent(dpy, screen, xi, yi, 0)
        flush()
        sync()
        xytest_button(btn, hold)
        time.sleep(gap)
        xytest_button(btn, hold)
        return
    fake = open_fake()
    if fake is not None:
        try:
            fake.move_abs(xi, yi)
            time.sleep(0.05)
            for press in range(2):
                fake.button(LINUX_BUTTONS.get(btn, 272), 1)
                time.sleep(hold)
                fake.button(LINUX_BUTTONS.get(btn, 272), 0)
                if press == 0:
                    time.sleep(gap)
            time.sleep(0.05)
            return
        finally:
            fake.close()
    move(x, y)
    x11.XWarpPointer(dpy, 0, root, 0, 0, 0, 0, xi, yi)
    flush()
    xytest_button(btn, hold)
    time.sleep(gap)
    xytest_button(btn, hold)


def hold(x, y, seconds, btn=1):
    xi, yi = int(round(x)), int(round(y))
    if xtest_motion_works():
        xtst.XTestFakeMotionEvent(dpy, screen, xi, yi, 0)
        flush()
        sync()
        xtst.XTestFakeButtonEvent(dpy, btn, 1, 0)
        flush()
        sync()
        time.sleep(seconds)
        xtst.XTestFakeButtonEvent(dpy, btn, 0, 0)
        flush()
        sync()
        time.sleep(0.05)
        return
    fake = open_fake()
    if fake is not None:
        try:
            fake.move_abs(xi, yi)
            time.sleep(0.05)
            fake.button(LINUX_BUTTONS.get(btn, 272), 1)
            time.sleep(seconds)
            fake.button(LINUX_BUTTONS.get(btn, 272), 0)
            time.sleep(0.05)
            return
        finally:
            fake.close()
    x11.XWarpPointer(dpy, 0, root, 0, 0, 0, 0, xi, yi)
    flush()
    xtst.XTestFakeButtonEvent(dpy, btn, 1, 0)
    flush()
    sync()
    time.sleep(seconds)
    xtst.XTestFakeButtonEvent(dpy, btn, 0, 0)
    flush()
    sync()
    time.sleep(0.05)


def drag(x1, y1, x2, y2, steps=18, button_id=1, settle=0.05):
    if xtest_motion_works():
        move(x1, y1)
        time.sleep(0.05)
        xtst.XTestFakeButtonEvent(dpy, button_id, 1, 0)
        flush()
        time.sleep(0.08)
        for i in range(1, steps + 1):
            move(x1 + (x2 - x1) * i / steps, y1 + (y2 - y1) * i / steps)
            time.sleep(settle / 2)
        time.sleep(0.08)
        xtst.XTestFakeButtonEvent(dpy, button_id, 0, 0)
        flush()
        sync()
        time.sleep(0.1)
        return
    fake = open_fake()
    if fake is not None:
        try:
            fake.drag(x1, y1, x2, y2, LINUX_BUTTONS.get(button_id, 272), steps, settle)
            return
        finally:
            fake.close()
    move(x1, y1)
    x11.XWarpPointer(dpy, 0, root, 0, 0, 0, 0, int(x1), int(y1))
    flush()
    xtst.XTestFakeButtonEvent(dpy, button_id, 1, 0)
    flush()
    for i in range(1, steps + 1):
        x = x1 + (x2 - x1) * i / steps
        y = y1 + (y2 - y1) * i / steps
        x11.XWarpPointer(dpy, 0, root, 0, 0, 0, 0, int(x), int(y))
        flush()
        time.sleep(settle / 2)
    xtst.XTestFakeButtonEvent(dpy, button_id, 0, 0)
    flush()
    sync()
    time.sleep(0.1)


def keysym(name):
    ks = x11.XStringToKeysym(name.encode())
    if ks == 0:
        raise SystemExit(f"unknown keysym: {name}")
    return int(ks)


def keycode(name):
    code = x11.XKeysymToKeycode(dpy, keysym(name))
    if not code:
        raise SystemExit(f"keysym has no keycode: {name}")
    return code


def xytest_tap(name, mods=()):
    codes = [keycode(m) for m in mods]
    for c in codes:
        xtst.XTestFakeKeyEvent(dpy, c, 1, 0)
    flush()
    time.sleep(0.03)
    c = keycode(name)
    xtst.XTestFakeKeyEvent(dpy, c, 1, 0)
    flush()
    time.sleep(0.05)
    xtst.XTestFakeKeyEvent(dpy, c, 0, 0)
    flush()
    for c in reversed(codes):
        xtst.XTestFakeKeyEvent(dpy, c, 0, 0)
    flush()
    sync()
    time.sleep(0.08)


def tap(name, mods=()):
    if xtest_motion_works():
        xytest_tap(name, mods)
        return
    fake = open_fake()
    if fake is not None:
        try:
            fake.tap_keysym(keysym(name), tuple(keysym(m) for m in mods))
            return
        finally:
            fake.close()
    xytest_tap(name, mods)


CHAR_NAMES = {
    " ": "space",
    ".": "period",
    ",": "comma",
    "/": "slash",
    "\\": "backslash",
    "-": "minus",
    "_": "underscore",
    "=": "equal",
    "+": "plus",
    ":": "colon",
    ";": "semicolon",
    "'": "apostrophe",
    '"': "quotedbl",
    "(": "parenleft",
    ")": "parenright",
    "[": "bracketleft",
    "]": "bracketright",
}
MODS = {
    "ctrl": "Control_L",
    "control": "Control_L",
    "shift": "Shift_L",
    "alt": "Alt_L",
    "meta": "Alt_L",
    "super": "Super_L",
}


def text_key(ch):
    if ch.isupper():
        return ch.lower(), ("Shift_L",)
    if ch.isdigit():
        return ch, ()
    if ch.isalpha():
        return ch, ()
    if ch in CHAR_NAMES:
        return CHAR_NAMES[ch], ()
    raise SystemExit(f"unsupported char: {ch!r}")


def type_text(text):
    if xtest_motion_works():
        for ch in text:
            name, mods = text_key(ch)
            xytest_tap(name, mods)
        return
    fake = open_fake()
    if fake is not None:
        try:
            for ch in text:
                name, mods = text_key(ch)
                fake.tap_keysym(keysym(name), tuple(keysym(m) for m in mods))
            return
        finally:
            fake.close()
    for ch in text:
        name, mods = text_key(ch)
        xytest_tap(name, mods)


def parse_coords(args, local):
    if len(args) < 2:
        raise SystemExit("expected X Y")
    ox, oy = origin() if local else (0, 0)
    try:
        x, y = float(args[0]), float(args[1])
    except ValueError:
        raise SystemExit("expected numeric X Y")
    return ox + x, oy + y


def main():
    argv = sys.argv[1:]
    if not argv:
        raise SystemExit(__doc__)
    local = True
    if argv[0] == "--root":
        local = False
        argv = argv[1:]
    cmd, a = argv[0], argv[1:]

    if cmd == "origin":
        print(*origin())
    elif cmd == "pointer":
        ok, rx, ry, wx, wy, mask = query_pointer()
        print(f"ok={ok} root=({rx},{ry}) window=({wx},{wy}) mask=0x{mask:x}")
    elif cmd == "focus":
        print(f"0x{input_focus():x}")
    elif cmd == "backend":
        print(backend_name())
    elif cmd == "resize":
        if len(a) < 2:
            raise SystemExit("resize needs WIDTH HEIGHT")
        resize(int(a[0]), int(a[1]))
    elif cmd == "move":
        move(*parse_coords(a, local))
    elif cmd == "click":
        button(*parse_coords(a, local), btn=1)
    elif cmd == "rclick":
        button(*parse_coords(a, local), btn=3)
    elif cmd == "mclick":
        button(*parse_coords(a, local), btn=2)
    elif cmd == "dclick":
        double_button(*parse_coords(a, local), btn=1)
    elif cmd == "hold":
        if len(a) < 3:
            raise SystemExit("hold needs X Y SECONDS")
        hold(*parse_coords(a[:2], local), seconds=float(a[2]))
    elif cmd == "drag":
        if len(a) < 4:
            raise SystemExit("drag needs X1 Y1 X2 Y2")
        steps = 18
        button_id = 1
        if "--steps" in a:
            i = a.index("--steps")
            steps = int(a[i + 1])
            a = a[:i] + a[i + 2:]
        if "--button" in a:
            i = a.index("--button")
            button_id = int(a[i + 1])
            a = a[:i] + a[i + 2:]
        ox, oy = origin() if local else (0, 0)
        drag(
            ox + float(a[0]),
            oy + float(a[1]),
            ox + float(a[2]),
            oy + float(a[3]),
            steps=steps,
            button_id=button_id,
        )
    elif cmd == "key":
        tap(a[0])
    elif cmd == "hotkey":
        parts = a[0].split("+")
        mods = tuple(MODS[p.lower()] for p in parts[:-1] if p.lower() in MODS)
        tap(parts[-1], mods)
    elif cmd == "type":
        type_text(" ".join(a))
    elif cmd == "sleep":
        time.sleep(float(a[0]))
    else:
        raise SystemExit(f"unknown command: {cmd}\n\n{__doc__}")


if __name__ == "__main__":
    main()
