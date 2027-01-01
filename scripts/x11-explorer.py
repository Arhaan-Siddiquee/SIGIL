"""Move a file from the native file list on an isolated X11 display."""
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import time
from sigil_x11 import Window, key, x


def drag(app, source, target):
    x("mousemove", "--window", app.win, 47, source)
    time.sleep(.25)
    x("mousedown", 1)
    time.sleep(.15)
    for y in (source-10, target+5, target):
        x("mousemove", "--window", app.win, 47, y)
        time.sleep(.18)
    x("mouseup", 1)
    time.sleep(.5)


with TemporaryDirectory() as tmp:
    root = Path(tmp) / "project"
    root.mkdir()
    folder, source, active = root / "folder", root / "move.txt", root / "open.rs"
    folder.mkdir()
    source.write_text("Keep my contents.")
    active.write_text("fn main() {}")
    with Window(sys.argv[1], root, active, dict(os.environ, SIGIL_HOME=str(Path(tmp) / "profile"))) as app:
        drag(app, 139, 116)
        folder.rmdir()
        key("Return")
        time.sleep(.45)
        assert source.exists() and not folder.exists()
        folder.mkdir()
        drag(app, 139, 116)
        key("Escape")
        assert source.exists() and not (folder / source.name).exists()
        drag(app, 139, 116)
        key("Return")
        app.wait(lambda: (folder / source.name).exists(), "Drop was not applied")
        assert not source.exists()
        assert (folder / source.name).read_text() == "Keep my contents."
        print("Explorer drag to folder and confirmation passed.")
