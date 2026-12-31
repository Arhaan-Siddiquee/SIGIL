"""Verify a real SIGIL window over a private desktop session bus."""
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import time
from gi.repository import Gio, GLib
from sigil_x11 import Window

service = "com.canonical.AppMenu.Registrar"
registrar = "/com/canonical/AppMenu/Registrar"
iface = "com.canonical.dbusmenu"
bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
registration = {}
xml = f"""<node><interface name='{service}'>
<method name='RegisterWindow'><arg type='u' direction='in'/><arg type='o' direction='in'/></method>
</interface></node>"""


def call(conn, dest, path, interface, method, params, reply):
    return conn.call_sync(dest, path, interface, method, params, GLib.VariantType.new(reply),
                          Gio.DBusCallFlags.NONE, 5000, None).unpack()


def record(conn, sender, path, interface, method, args, invocation):
    xid, obj = args.unpack()
    registration.update(sender=sender, xid=xid, path=obj)
    invocation.return_value(GLib.Variant("()", ()))


def registered():
    context = GLib.MainContext.default()
    while context.pending():
        context.iteration(False)
    return registration


def menu(conn, name, params, reply="()"):
    return call(conn, registration["sender"], registration["path"], iface, name, params, reply)


def click(command, conn=bus):
    menu(conn, "Event", GLib.Variant("(isvu)", (ids[command], "clicked", GLib.Variant("i", 0), 0)))
    time.sleep(.35)


assert call(bus, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus",
            "RequestName", GLib.Variant("(su)", (service, 4)), "(u)") == (1,)
description = Gio.DBusNodeInfo.new_for_xml(xml)
bus.register_object(registrar, description.interfaces[0], record, None, None)
with TemporaryDirectory() as folder:
    base = Path(folder)
    work = base / "workspace"
    work.mkdir()
    sample = work / "sample.txt"
    sample.write_text("editable")
    with Window(sys.argv[1], work, sample, dict(os.environ, SIGIL_HOME=str(base / "home"))) as app:
        app.wait(registered, "No native appmenu registration")
        assert registration["xid"] == int(app.win)
        rev, root = menu(bus, "GetLayout", GLib.Variant("(iias)", (0, -1, [])), "(u(ia{sv}av))")
        assert rev == 1 and root[0] == 0
        assert [group[1]["label"] for group in root[2]] == ["File", "Edit", "View", "Tools"]
        ids = {item[1]["label"]: item[0] for group in root[2] for item in group[2]}
        peer = Gio.DBusConnection.new_for_address_sync(os.environ["DBUS_SESSION_BUS_ADDRESS"],
            Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION,
            None, None)
        try:
            click("Duplicate lines", peer)
            raise AssertionError("Unrelated bus peer could execute commands")
        except GLib.Error as e:
            assert "AccessDenied" in str(e), e
        finally:
            peer.close_sync(None)
        click("Duplicate lines")
        click("Save")
        app.wait(lambda: sample.read_text() == "editable\neditable", "Global menu failed to edit and save")
        print("Verified appmenu hierarchy, caller checks, native command routing and saved contents.")
