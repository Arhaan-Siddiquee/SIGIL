"""Exercise Alt-drag across tab stops in a fresh 1400x900 Xvfb session."""
import os
from pathlib import Path
import subprocess as sp
import sys
from tempfile import TemporaryDirectory
import time


def x(*args):
    return sp.check_output(["xdotool", *map(str, args)], timeout=12, text=True).strip()


def event(*args):
    assert x("getwindowfocus") == win
    x(*args)
    time.sleep(.22)


def save(expected):
    event("key", "ctrl+s")
    for _ in range(50):
        if source.read_text() == expected:
            return
        time.sleep(.08)
    raise AssertionError((source.read_text(), expected))


with TemporaryDirectory() as folder:
    root = Path(folder)
    profile = root / "profile"
    profile.mkdir()
    (profile / "settings.toml").write_text("tabs = 4\n")
    source = root / "block.txt"
    original = "a\t12tail\n    34tail\nb\t56tail\n"
    source.write_text(original)
    with sp.Popen([sys.argv[1], source], env=dict(os.environ, SIGIL_HOME=str(profile))) as editor:
        try:
            win = x("search", "--sync", "--onlyvisible", "--pid", editor.pid, "--name", "^SIGIL$").splitlines()[0]
            x("windowfocus", win)
            time.sleep(1.2)
            event("mousemove", "--window", win, 335, 117)
            event("keydown", "Alt_L")
            event("mousedown", 1)
            try:
                event("mousemove", "--window", win, 344, 139)
                event("mousemove", "--window", win, 353, 163)
            finally:
                x("mouseup", 1, "keyup", "Alt_L")
            time.sleep(.3)
            event("key", "ctrl+u")
            event("key", "w")
            save("w" + original)
            event("key", "ctrl+z")
            save(original)
            event("mousemove", "--window", win, 353, 163)
            event("keydown", "Alt_L")
            event("mousedown", 1)
            try:
                event("mousemove", "--window", win, 344, 139)
                event("mousemove", "--window", win, 335, 117)
            finally:
                x("mouseup", 1, "keyup", "Alt_L")
            time.sleep(.3)
            event("key", "q")
            save("a\tqtail\n    qtail\nb\tqtail\n")
            event("key", "ctrl+z")
            save(original)
            print("Two-way Alt-drag, selection undo, three replacements and one grouped undo passed.")
        finally:
            editor.terminate()
