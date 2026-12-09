#!/usr/bin/env python3
"""Headless org.freedesktop.portal.FileChooser for the QA harness.

Owns org.freedesktop.portal.Desktop on the private session bus and answers
OpenFile with the given path, so File -> Open exercises the real XDG portal
code path without a compositor-owned dialog (which the nested harness cannot
capture or drive).

    python3 portal-stub.py <file-to-return>
"""
import sys

import gi

gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib

if len(sys.argv) != 2:
    raise SystemExit(__doc__)

target = Gio.File.new_for_path(sys.argv[1]).get_uri()
connection = Gio.bus_get_sync(Gio.BusType.SESSION, None)
loop = GLib.MainLoop()

INTROSPECTION = """
<node>
  <interface name="org.freedesktop.portal.FileChooser">
    <method name="OpenFile">
      <arg type="s" direction="in" name="parent_window"/>
      <arg type="s" direction="in" name="title"/>
      <arg type="a{sv}" direction="in" name="options"/>
      <arg type="o" direction="out" name="handle"/>
    </method>
  </interface>
</node>
"""


def on_method_call(conn, sender, object_path, interface, method, params, invocation):
    _parent, _title, options = params.unpack()
    token = options.get("handle_token")
    if isinstance(token, GLib.Variant):
        token = token.get_string()
    token = token or "stub"
    unique = sender.lstrip(":").replace(".", "_")
    request = f"/org/freedesktop/portal/desktop/request/{unique}/{token}"
    invocation.return_value(GLib.Variant("(o)", (request,)))
    print(f"OpenFile token={token} -> {request}", flush=True)

    def respond():
        conn.emit_signal(
            None,
            request,
            "org.freedesktop.portal.Request",
            "Response",
            GLib.Variant("(ua{sv})", (0, {"uris": GLib.Variant("as", [target])})),
        )
        print(f"responded {target}", flush=True)
        return GLib.SOURCE_REMOVE

    GLib.idle_add(respond)


node = Gio.DBusNodeInfo.new_for_xml(INTROSPECTION)
connection.register_object(
    "/org/freedesktop/portal/desktop", node.interfaces[0], on_method_call, None, None
)

reply = connection.call_sync(
    "org.freedesktop.DBus",
    "/org/freedesktop/DBus",
    "org.freedesktop.DBus",
    "RequestName",
    GLib.Variant("(su)", ("org.freedesktop.portal.Desktop", 0)),
    None,
    Gio.DBusCallFlags.NONE,
    -1,
    None,
)
if reply.unpack()[0] not in (1, 4):
    raise SystemExit(f"could not own portal bus name: {reply.unpack()[0]}")
print("ready", flush=True)
loop.run()
