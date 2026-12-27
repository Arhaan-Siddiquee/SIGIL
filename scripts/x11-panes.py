"""Edit independent files in a nested layout, then relaunch the actual desktop.
Run with python-xlib and xdotool on a private 1400x900 X11 display.
"""
import json
import os
from pathlib import Path
import subprocess as sp
import sys
from tempfile import TemporaryDirectory
import time
from Xlib import X, display, protocol


binary = sys.argv[1] if len(sys.argv) > 1 else "target/release/sigil-editor"


def xtool(*args):
    sp.run(["xdotool", *map(str, args)], check=True, timeout=12)


def key(combo):
    xtool("key", "--clearmodifiers", combo)
    time.sleep(.45)


def read():
    return json.loads(session.read_text()) if session.is_file() else {}


def wait(predicate, cause):
    for _ in range(180):
        if predicate():
            return
        assert app.poll() is None, "editor unexpectedly exited"
        time.sleep(.08)
    raise AssertionError(f"{cause}. Current session {read()}")


def documents(tree):
    if not tree:
        return []
    if "Tab" in tree:
        return [Path(tree["Tab"])]
    split = tree["Pair"]
    return documents(split["first"]) + documents(split["second"])


def launch(*docs):
    global app, window, connection
    app = sp.Popen([binary, *docs], env={**os.environ, "SIGIL_HOME": str(home)})
    xid = int(sp.check_output(["xdotool", "search", "--sync", "--onlyvisible", "--pid",
                               str(app.pid), "--name", "^SIGIL$"], timeout=24).splitlines()[0])
    connection = display.Display()
    window = connection.create_resource_object("window", xid)
    window.set_input_focus(X.RevertToParent, X.CurrentTime)
    connection.sync()
    time.sleep(1.3)


def close():
    window.send_event(protocol.event.ClientMessage(
        window=window, client_type=connection.intern_atom("WM_PROTOCOLS"),
        data=(32, [connection.intern_atom("WM_DELETE_WINDOW"), X.CurrentTime, 0, 0, 0])))
    connection.sync()
    assert app.wait(timeout=12) == 0
    connection.close()


def check_active(p):
    wait(lambda: read().get("active") == str(p), f"Expected active file {p}")


def edit(p, letter):
    key("ctrl+a")
    key(letter)
    key("ctrl+s")
    wait(lambda: p.read_text() == letter, f"Change did not reach {p}")


def snapshot(label):
    if os.environ.get("SIGIL_TEST_CAPTURE"):
        sp.run(["import", "-window", str(window.id),
                str(Path(os.environ["SIGIL_TEST_CAPTURE"]) / (label + ".webp"))], check=True)


with TemporaryDirectory() as tmp:
    home = Path(tmp) / "home"
    home.mkdir()
    session = home / "session.json"
    (home / "settings.toml").write_text('[keys]\n"Pin tab" = "F8"\n')
    files = [Path(tmp) / f"source {n}.rs" for n in range(3)]
    for n, path in enumerate(files):
        path.write_text(f"fn example_{n}() {{}}\n")
    app = None
    try:
        launch(*files)
        wait(lambda: len(read().get("open", [])) == 3, "Failed opening three files")
        key("ctrl+backslash")
        wait(lambda: len(documents(read().get("panes"))) == 2, "First split failed")
        key("ctrl+shift+backslash")
        wait(lambda: len(documents(read().get("panes"))) == 3, "Nested split failed")
        layout = read()["panes"]
        assert layout["Pair"]["direction"] == "Right"
        assert layout["Pair"]["second"]["Pair"]["direction"] == "Down"
        a, b, c = documents(layout)
        assert {a, b, c} == set(files)
        check_active(c)
        key("F8")
        wait(lambda: read()["pinned"] == [str(c)], "Pin missing")
        snapshot("split")
        print("Opened three independent documents in a nested layout.", flush=True)
        # The initial desktop is 1240 x 795 with a 232 pixel sidebar.
        xtool("mousemove", "--window", window.id, 736, 350)
        time.sleep(.4)
        xtool("mousedown", "1")
        time.sleep(.3)
        for x in (750, 785, 820):
            xtool("mousemove", "--window", window.id, x, 350)
            time.sleep(.25)
        xtool("mouseup", "1")
        wait(lambda: read()["panes"]["Pair"]["ratio"] > .55, "Divider did not resize")
        resized = read()["panes"]
        edit(c, "c")
        key("F6")
        check_active(a)
        edit(a, "a")
        key("F6")
        check_active(b)
        key("ctrl+alt+f")
        snapshot("focus")
        edit(b, "b")
        key("ctrl+alt+f")
        key("shift+F6")
        check_active(a)
        assert read()["panes"] == resized
        assert [doc.read_text() for doc in [a, b, c]] == ["a", "b", "c"]
        close()
        print("Resized, focused and edited all three without crossing buffers.", flush=True)
        before = session.stat().st_mtime_ns
        launch()
        wait(lambda: session.stat().st_mtime_ns != before, "Session did not reopen")
        assert read()["panes"] == resized and read()["pinned"] == [str(c)]
        check_active(a)
        key("F6")
        check_active(b)
        # A click on the visible canvas must transfer editing focus without swapping layout.
        xtool("mousemove", "--window", window.id, 405, 250)
        xtool("click", "1")
        check_active(a)
        assert read()["panes"] == resized
        key("F6")
        check_active(b)
        key("ctrl+alt+w")
        check_active(c)
        assert documents(read()["panes"]) == [a, c]
        assert len(read()["open"]) == 3
        close()
        print("Restart preserved geometry, focus and pin. Closing a pane kept the file open.", flush=True)
        # A removed source in a split must not prevent the remaining files from opening.
        a.unlink()
        before = session.stat().st_mtime_ns
        launch()
        wait(lambda: session.stat().st_mtime_ns != before and len(read()["open"]) == 2,
             "Session blocked on missing path")
        check_active(c)
        assert documents(read()["panes"]) == [c]
        key("ctrl+backslash")
        check_active(b)
        key("ctrl+backslash")
        wait(lambda: documents(read()["panes"]) == [b], "Single pane did not retain current file")
        close()
        print("Missing file collapsed its own branch and retained the remaining tabs.")
    finally:
        if app and app.poll() is None:
            app.kill()
            app.wait()
