"""Round-trip saved undo through an ordinary WM_DELETE close and a fresh process.
Run under an isolated X11 display with xdotool and python-xlib installed.
"""
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import time
from Xlib import X, display, protocol


def until(proc, test, failure):
    for _ in range(160):
        if test():
            return
        assert proc.poll() is None, "Editor closed unexpectedly"
        time.sleep(.08)
    raise RuntimeError(failure)


def exercise(root, filename, undo):
    app = subprocess.Popen([binary, str(filename)], env={**os.environ, "SIGIL_HOME": str(root)})
    try:
        win_id = int(subprocess.check_output(["xdotool", "search", "--sync", "--onlyvisible",
                                              "--pid", str(app.pid), "--name", "^SIGIL$"],
                                             timeout=15).splitlines()[0])
        connection = display.Display()
        window = connection.create_resource_object("window", win_id)
        window.set_input_focus(X.RevertToParent, X.CurrentTime)
        connection.sync()
        session = root / "session.json"
        until(app, lambda: session.exists() and json.loads(session.read_text())["active"] == str(filename),
              "Source was not opened")
        time.sleep(.75)

        def key(value):
            subprocess.run(["xdotool", "key", value], check=True)
            time.sleep(.4)

        key("ctrl+z" if undo else "m")
        key("ctrl+s")
        wanted = "sample\n" if undo else "msample\n"
        until(app, lambda: filename.read_text() == wanted, "Incorrect text after save")
        until(app, lambda: any((root / "undo").glob("*.undo")), "Missing saved branch history")
        time.sleep(.55)
        window.send_event(protocol.event.ClientMessage(
            window=window, client_type=connection.intern_atom("WM_PROTOCOLS"),
            data=(32, [connection.intern_atom("WM_DELETE_WINDOW"), X.CurrentTime, 0, 0, 0])))
        connection.sync()
        assert app.wait(timeout=12) == 0, "Unclean exit"
        connection.close()
    finally:
        if app.poll() is None:
            app.kill()
            app.wait()


binary = sys.argv[1] if len(sys.argv) > 1 else "target/release/sigil-editor"
with TemporaryDirectory() as tmp:
    config = Path(tmp) / "config"
    config.mkdir()
    (config / "settings.toml").write_text("retain_saved_undo = true\n")
    path = Path(tmp) / "text.txt"
    path.write_text("sample\n")
    exercise(config, path, False)
    (config / "session.json").unlink()
    exercise(config, path, True)
    print("Saved undo survived clean shutdown and independent reopen.")
