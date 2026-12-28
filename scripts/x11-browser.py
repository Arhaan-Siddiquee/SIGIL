"""Open, edit, save and navigate via SIGIL's in-app folder browser on isolated X11."""
import json
import os
from pathlib import Path
import subprocess as sp
import sys
from tempfile import TemporaryDirectory
import time


def x(*args):
    return sp.check_output(["xdotool", *map(str, args)], timeout=12, text=True).strip()


def key(combo):
    assert x("getwindowfocus") == win
    x("key", "--clearmodifiers", combo)
    time.sleep(.38)


def type_text(s):
    assert x("getwindowfocus") == win
    x("type", "--clearmodifiers", "--delay", 46, "--", s)
    time.sleep(.3)


def wait(test, reason):
    for _ in range(100):
        if test():
            return
        time.sleep(.06)
    raise AssertionError((reason, json.loads(session.read_text()).get("active")))


def active(p):
    wait(lambda: session.exists() and json.loads(session.read_text()).get("active") == str(p), p)


with TemporaryDirectory() as tmp:
    root = Path(tmp) / "example"
    profile = Path(tmp) / "profile"
    session = profile / "session.json"
    folder = root / "nested directory"
    folder.mkdir(parents=True)
    initial = root / "initial.txt"
    initial.write_text("keep")
    dot = folder / ".notes"
    dot.write_text("private")
    for i in range(34):
        (folder / f"example {i:02}.txt").write_text(str(i))
    with sp.Popen([sys.argv[1], root, initial], env=dict(os.environ, SIGIL_HOME=str(profile))) as editor:
        try:
            win = x("search","--sync","--onlyvisible","--pid",editor.pid,"--name","^SIGIL$").splitlines()[0]
            x("windowfocus", win)
            active(initial)
            time.sleep(.65)
            key("ctrl+o")
            key("alt+b")
            type_text("nested")
            key("Return")
            type_text(".notes")
            key("Return")
            active(dot)
            print("Entered directory and opened a filtered dotfile", flush=True)
            key("ctrl+k")
            key("alt+b")
            type_text("nested")
            key("Return")
            key("ctrl+Return")
            time.sleep(.6)
            key("ctrl+o")
            key("alt+b")
            type_text("example 33")
            key("Return")
            active(folder / "example 33.txt")
            key("ctrl+a")
            type_text("replacement")
            key("ctrl+shift+s")
            key("alt+b")
            key("alt+Up")
            key("ctrl+Return")
            key("End")
            type_text("copy saved.txt")
            key("Return")
            saved = root / "copy saved.txt"
            active(saved)
            assert saved.read_text() == "replacement"
            assert (folder/"example 33.txt").read_text() == "33"
            assert dot.read_text() == "private" and initial.read_text() == "keep"
            print("Changed workspace root, navigated up, saved a separate copy and kept originals")
        finally:
            editor.terminate()
