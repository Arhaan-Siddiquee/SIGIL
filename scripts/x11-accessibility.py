"""Read the actual AT-SPI tree and open Preferences with an accessible action.

Use a fresh, private dbus-run-session on Xvfb. Requires python3-gi,
gir1.2-atspi-2.0, libglib2.0-bin and at-spi2-core. Runs its own accessibility
bus session so it never changes accessibility settings on a user's desktop.
"""
import os
from pathlib import Path
import subprocess as sp
import sys
from tempfile import TemporaryDirectory
import time

import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib


def descendants(parent, depth=0):
    if depth > 20:
        raise RuntimeError("Unexpected depth in the accessibility tree")
    for index in range(parent.get_child_count()):
        child = parent.get_child_at_index(index)
        if child:
            yield child
            yield from descendants(child, depth + 1)


def find_button(name):
    deadline = time.monotonic() + 20
    names = set()
    while time.monotonic() < deadline:
        assert app.poll() is None, "SIGIL exited while reading the accessibility tree"
        while GLib.MainContext.default().iteration(False):
            pass
        try:
            for node in descendants(desktop):
                if node.get_process_id() != app.pid:
                    continue
                label = node.get_name()
                if label:
                    names.add(label)
                if label == name and node.get_n_actions() > 0:
                    print("Accessible control", label, node.get_role_name(), flush=True)
                    return node
        except GLib.Error as err:
            # Nodes may disappear while opening a new window.
            print("Tree changed", err, flush=True)
        time.sleep(.2)
    raise AssertionError(f"No actionable {name} control. Editor labels {sorted(names)}")


if not os.environ.get('DISPLAY') or len(sys.argv) != 2:
    raise SystemExit("Use xvfb-run /usr/bin/python3 scripts/x11-accessibility.py /path/to/sigil-editor")
with TemporaryDirectory() as tmp:
    if not os.environ.get('SIGIL_PRIVATE_ACCESSIBILITY_BUS'):
        # Do not reuse a desktop session or its dconf database.
        env = {k: v for k, v in os.environ.items() if k not in
               {'DBUS_SESSION_BUS_ADDRESS', 'AT_SPI_BUS_ADDRESS', 'XDG_RUNTIME_DIR'}}
        env.update(HOME=tmp, XDG_CONFIG_HOME=tmp, XDG_CACHE_HOME=tmp,
                   XDG_DATA_HOME=tmp, XDG_RUNTIME_DIR=tmp, SIGIL_PRIVATE_ACCESSIBILITY_BUS="1")
        sp.run(["dbus-run-session", "--", sys.executable, *sys.argv], check=True, env=env, timeout=65)
        sys.exit(0)
    sp.run(["gdbus", "call", "--session", "--dest", "org.a11y.Bus",
            "--object-path", "/org/a11y/bus", "--method", "org.freedesktop.DBus.Properties.Set",
            "org.a11y.Status", "IsEnabled", "<true>"], check=True, timeout=10)
    Atspi.init()
    desktop = Atspi.get_desktop(0)
    sample = Path(tmp) / "accessible.rs"
    sample.write_text("fn main() {}")
    app = sp.Popen([sys.argv[1], sample], env=dict(os.environ, SIGIL_HOME=tmp))
    try:
        button = find_button("Settings")
        assert button.do_action(0), "AT-SPI declined Settings"
        find_button("Edit TOML")
        print("AT-SPI opened Preferences and found Edit TOML")
    finally:
        app.terminate()
        try:
            app.wait(timeout=5)
        except sp.TimeoutExpired:
            app.kill()
            app.wait()
        Atspi.exit()
