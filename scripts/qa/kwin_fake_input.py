#!/usr/bin/env python3
"""Minimal org_kde_kwin_fake_input client for the private nested KWin.

Xwayland 24.1 forwards XTest through libei; KWin 6.8's virtual backend accepts
the requests but does not deliver them to clients. KWin's fake-input protocol
injects pointer/keys at compositor level and works headlessly.

Safety: this module connects only when MIHRAY_QA_WAYLAND_DISPLAY is set by
inner.sh. It never falls back to an ambient WAYLAND_DISPLAY, so it cannot touch
the user's real session.
"""
import ctypes
import ctypes.util
import os
import time


class FakeInputUnavailable(RuntimeError):
    pass


class _WlMessage(ctypes.Structure):
    _fields_ = [
        ("name", ctypes.c_char_p),
        ("signature", ctypes.c_char_p),
        ("types", ctypes.POINTER(ctypes.c_void_p)),
    ]


class _WlInterface(ctypes.Structure):
    _fields_ = [
        ("name", ctypes.c_char_p),
        ("version", ctypes.c_int),
        ("method_count", ctypes.c_int),
        ("methods", ctypes.POINTER(_WlMessage)),
        ("event_count", ctypes.c_int),
        ("events", ctypes.POINTER(_WlMessage)),
    ]


def _load():
    try:
        return ctypes.CDLL(ctypes.util.find_library("wayland-client") or "libwayland-client.so.0")
    except OSError as exc:
        raise FakeInputUnavailable(str(exc)) from exc


_wl = None


def _lib():
    global _wl
    if _wl is None:
        _wl = _load()
        _wl.wl_display_connect.restype = ctypes.c_void_p
        _wl.wl_display_connect.argtypes = [ctypes.c_char_p]
        _wl.wl_display_disconnect.argtypes = [ctypes.c_void_p]
        _wl.wl_display_roundtrip.restype = ctypes.c_int
        _wl.wl_display_roundtrip.argtypes = [ctypes.c_void_p]
        _wl.wl_display_flush.restype = ctypes.c_int
        _wl.wl_display_flush.argtypes = [ctypes.c_void_p]
        _wl.wl_proxy_get_version.restype = ctypes.c_uint
        _wl.wl_proxy_get_version.argtypes = [ctypes.c_void_p]
        _wl.wl_proxy_add_listener.restype = ctypes.c_int
        _wl.wl_proxy_add_listener.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p]
        _wl.wl_proxy_marshal_flags.restype = ctypes.c_void_p
        _wl.wl_proxy_marshal_flags.argtypes = [
            ctypes.c_void_p,
            ctypes.c_uint,
            ctypes.POINTER(_WlInterface),
            ctypes.c_uint,
            ctypes.c_uint,
        ]
    return _wl


_METHODS = (_WlMessage * 13)(
    _WlMessage(b"authenticate", b"ss", None),
    _WlMessage(b"pointer_motion", b"ff", None),
    _WlMessage(b"button", b"uu", None),
    _WlMessage(b"axis", b"uf", None),
    _WlMessage(b"touch_down", b"uff", None),
    _WlMessage(b"touch_motion", b"uff", None),
    _WlMessage(b"touch_up", b"u", None),
    _WlMessage(b"touch_cancel", b"", None),
    _WlMessage(b"touch_frame", b"", None),
    _WlMessage(b"pointer_motion_absolute", b"ff", None),
    _WlMessage(b"keyboard_key", b"uu", None),
    _WlMessage(b"destroy", b"", None),
    _WlMessage(b"keyboard_keysym", b"uu", None),
)
_FAKE_IFACE = _WlInterface(b"org_kde_kwin_fake_input", 6, 13, _METHODS, 0, None)

_REG_METHODS = (_WlMessage * 1)(_WlMessage(b"bind", b"usun", None))
_REG_EVENTS = (_WlMessage * 2)(
    _WlMessage(b"global", b"usu", None),
    _WlMessage(b"global_remove", b"u", None),
)
_REG_IFACE = _WlInterface(b"wl_registry", 1, 1, _REG_METHODS, 2, _REG_EVENTS)

_GLOBAL_CB = ctypes.CFUNCTYPE(
    None, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_uint, ctypes.c_char_p, ctypes.c_uint
)
_REMOVE_CB = ctypes.CFUNCTYPE(None, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_uint)


class _RegistryListener(ctypes.Structure):
    _fields_ = [("global_cb", _GLOBAL_CB), ("global_remove_cb", _REMOVE_CB)]


def _fixed(value):
    return ctypes.c_int(int(round(float(value) * 256)))


class FakeInput:
    def __init__(self):
        sock = os.environ.get("MIHRAY_QA_WAYLAND_DISPLAY")
        if not sock:
            raise FakeInputUnavailable("not in the harness Wayland session")
        os.environ["WAYLAND_DISPLAY"] = sock
        self._lib = _lib()
        self._fake = ctypes.c_void_p()
        self._display = self._lib.wl_display_connect(None)
        if not self._display:
            raise FakeInputUnavailable("cannot connect to private Wayland socket")
        self._listener = _RegistryListener(
            _GLOBAL_CB(self._on_global), _REMOVE_CB(self._on_remove)
        )
        self._register()
        self._version = 6
        self._call(0, b"mihray-qa", b"nested GUI QA")
        time.sleep(0.1)

    def _on_global(self, data, registry, name, interface, version):
        if interface == b"org_kde_kwin_fake_input":
            regver = self._lib.wl_proxy_get_version(registry)
            self._fake.value = self._lib.wl_proxy_marshal_flags(
                ctypes.c_void_p(registry),
                0,
                ctypes.byref(_FAKE_IFACE),
                regver,
                0,
                ctypes.c_uint(name),
                _FAKE_IFACE.name,
                ctypes.c_uint(min(version, 6)),
                None,
            )

    def _on_remove(self, data, registry, name):
        pass

    def _register(self):
        dpyver = self._lib.wl_proxy_get_version(self._display)
        registry = self._lib.wl_proxy_marshal_flags(
            ctypes.c_void_p(self._display),
            1,
            ctypes.byref(_REG_IFACE),
            dpyver,
            0,
            None,
        )
        self._lib.wl_proxy_add_listener(
            ctypes.c_void_p(registry), ctypes.byref(self._listener), None
        )
        self._lib.wl_display_roundtrip(ctypes.c_void_p(self._display))
        if not self._fake.value:
            self.close()
            raise FakeInputUnavailable("org_kde_kwin_fake_input not advertised")

    def _call(self, opcode, *args):
        self._lib.wl_proxy_marshal_flags(
            self._fake, opcode, None, self._version, 0, *args
        )
        self._lib.wl_display_flush(ctypes.c_void_p(self._display))
        self._lib.wl_display_roundtrip(ctypes.c_void_p(self._display))

    def move_abs(self, x, y):
        self._call(9, _fixed(x), _fixed(y))

    def button(self, linux_button, state):
        self._call(2, ctypes.c_uint(linux_button), ctypes.c_uint(1 if state else 0))

    def key(self, keysym, state):
        self._call(12, ctypes.c_uint(keysym), ctypes.c_uint(1 if state else 0))

    def click_at(self, x, y, linux_button=272, hold=0.15):
        self.move_abs(x, y)
        time.sleep(0.05)
        self.button(linux_button, 1)
        time.sleep(hold)
        self.button(linux_button, 0)
        time.sleep(0.05)

    def drag(self, x1, y1, x2, y2, linux_button=272, steps=18, settle=0.05):
        self.move_abs(x1, y1)
        time.sleep(0.08)
        self.button(linux_button, 1)
        for i in range(1, steps + 1):
            self.move_abs(x1 + (x2 - x1) * i / steps, y1 + (y2 - y1) * i / steps)
            time.sleep(settle / 2)
        self.button(linux_button, 0)
        time.sleep(0.05)

    def tap_keysym(self, keysym, mods=()):
        for mod in mods:
            self.key(mod, 1)
        self.key(keysym, 1)
        time.sleep(0.05)
        self.key(keysym, 0)
        for mod in reversed(mods):
            self.key(mod, 0)
        time.sleep(0.05)

    def close(self):
        if self._display:
            self._lib.wl_display_disconnect(ctypes.c_void_p(self._display))
            self._display = None
