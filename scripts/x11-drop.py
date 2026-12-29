"""Check desktop drops, clipboard and resizing on a private X11 display.

Run with xdotool and python-xlib on Xvfb. For --scale 1.5 use 2000x1300
or larger. This process acts as the Xdnd source for temporary files only.
"""
import argparse
import json
import os
from pathlib import Path
import select
import subprocess as sp
from tempfile import TemporaryDirectory
import time

from Xlib import X, display, protocol


def wait_for(condition, message, timeout=12):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        assert app.poll() is None, "Editor closed unexpectedly"
        if condition():
            return
        time.sleep(.06)
    raise AssertionError(message)


def session():
    return json.loads(state.read_text()) if state.exists() else {}


def key(combo):
    assert server.get_input_focus().focus == target
    sp.run(["xdotool", "key", "--clearmodifiers", combo], check=True, timeout=10)
    time.sleep(.28)


def drop(path):
    """Send a URI list through the same X11 selection exchange as a file manager."""
    atom = server.intern_atom
    content = (path.as_uri() + "\r\n").encode('ascii')
    mime = atom("text/uri-list")
    selection = atom("XdndSelection")
    source.set_selection_owner(selection, X.CurrentTime)
    assert server.get_selection_owner(selection) == source
    assert target.get_full_property(atom("XdndAware"), X.AnyPropertyType) is not None

    def send(name, *values):
        target.send_event(protocol.event.ClientMessage(
            window=target, client_type=atom(name),
            data=(32, [source.id, *values])))
        server.flush()

    send("XdndEnter", 5 << 24, mime, 0, 0)
    send("XdndPosition", 0, (340 << 16) | 220, X.CurrentTime, atom("XdndActionCopy"))
    sent = accepted = served = False
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        if not server.pending_events():
            select.select([server.fileno()], [], [], .1)
            continue
        event = server.next_event()
        if event.type == X.SelectionRequest:
            assert event.selection == selection and event.target == mime
            assert event.requestor == target and event.property
            target.change_property(event.property, mime, 8, content)
            target.send_event(protocol.event.SelectionNotify(
                time=event.time, requestor=target, selection=selection,
                target=mime, property=event.property))
            server.flush()
            served = True
        if event.type == X.ClientMessage:
            assert event.data[1][0] == target.id
            if event.client_type == atom("XdndStatus"):
                assert event.data[1][1] & 1
                accepted = True
            if event.client_type == atom("XdndFinished"):
                assert sent and event.data[1][1] & 1
                return
        if accepted and served and not sent:
            time.sleep(.35)
            assert str(path) not in session().get("roots", [])
            assert session().get("active") != str(path)
            send("XdndDrop", 0, X.CurrentTime, 0, 0)
            sent = True
    raise AssertionError(f"Incomplete Xdnd exchange for {path.name}")


def size():
    rect = target.get_geometry()
    return rect.width, rect.height


def resize(width, height):
    target.configure(width=width, height=height)
    server.sync()
    wait_for(lambda: size() == (width, height), "Window did not resize")
    time.sleep(.5)


parser = argparse.ArgumentParser()
parser.add_argument("binary")
parser.add_argument("--scale", type=float, default=1.0, choices=(1.0, 1.5, 2.0))
args = parser.parse_args()
server = display.Display()
source = server.screen().root.create_window(0, 0, 10, 10, 0, X.CopyFromParent)
with TemporaryDirectory() as temp:
    home = Path(temp) / "profile"
    state = home / "session.json"
    root = Path(temp) / "workspace #1"
    root.mkdir()
    original = root / "code λ.rs"
    original.write_text("// नमस्ते 🌿\nfn main() {}\n", encoding="utf-8")
    destination = root / "copy 100%.rs"
    destination.write_text("replace me")
    env = dict(os.environ, SIGIL_HOME=str(home), WINIT_X11_SCALE_FACTOR=str(args.scale))
    app = sp.Popen([args.binary, "--new-window"], env=env)
    try:
        xid = sp.check_output(["xdotool", "search", "--sync", "--onlyvisible", "--pid",
                              str(app.pid), "--name", "^SIGIL$"], timeout=25).splitlines()[0]
        target = server.create_resource_object("window", int(xid))
        target.set_input_focus(X.RevertToParent, X.CurrentTime)
        server.sync()
        time.sleep(1.5)
        print("Scale", args.scale, "initial window", size(), flush=True)
        assert all(abs(round(d * args.scale) - observed) <= 1
                   for d, observed in zip((1240, 795), size()))
        drop(root)
        wait_for(lambda: session().get("roots", [])[:1] == [str(root)], "Folder did not open")
        drop(original)
        wait_for(lambda: session().get("active") == str(original), "Source did not open")
        resize(round(640 * args.scale), round(420 * args.scale))
        key("ctrl+a")
        key("ctrl+c")
        drop(destination)
        wait_for(lambda: session().get("active") == str(destination), "Destination did not open")
        key("ctrl+a")
        key("ctrl+v")
        key("ctrl+s")
        wait_for(lambda: destination.read_bytes() == original.read_bytes(), "Clipboard round trip failed")
        resize(round(1200 * args.scale), round(780 * args.scale))
        key("ctrl+z")
        key("ctrl+s")
        wait_for(lambda: destination.read_bytes() == b"replace me", "Undo failed after resizing")
        assert original.read_text(encoding="utf-8") == "// नमस्ते 🌿\nfn main() {}\n"
        target.send_event(protocol.event.ClientMessage(
            window=target, client_type=server.intern_atom("WM_PROTOCOLS"),
            data=(32, [server.intern_atom("WM_DELETE_WINDOW"), X.CurrentTime, 0, 0, 0])))
        server.sync()
        assert app.wait(timeout=12) == 0
        print("Folder and file drops, resize, Unicode copy/paste, save and undo passed")
    finally:
        if app.poll() is None:
            app.kill()
            app.wait()
        server.close()
