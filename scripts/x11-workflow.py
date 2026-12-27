"""Exercise installed SIGIL through a real X11 window on an isolated display.
Needs xdotool. Never pass a profile or a project to this test.
"""
from pathlib import Path
from tempfile import TemporaryDirectory
import json
import os
import subprocess as sp
import sys
import time


def wait(test, message):
    for _ in range(140):
        assert app.poll() is None, "Editor exited unexpectedly"
        if test():
            return
        time.sleep(.08)
    raise AssertionError(message)


def x(*args):
    sp.run(["xdotool", *args], check=True, timeout=10)


def key(*sequence):
    for action in sequence:
        x('key', '--clearmodifiers', action)
        time.sleep(.32)


def write(s):
    x('type', '--clearmodifiers', '--delay', '55', '--', s)
    time.sleep(.35)


def prompt(shortcut, s):
    key(shortcut)
    time.sleep(.5)
    write(s)
    key("Return")
    time.sleep(.5)


def active(file):
    wait(lambda: session.exists() and json.loads(session.read_text()).get('active') == str(file),
         f'Not showing {file.name}')


def expect(path, value, description):
    try:
        wait(lambda: path.exists() and path.read_text() == value, description)
    except AssertionError:
        if path.exists():
            print("Actual file contents:", repr(path.read_text()), flush=True)
        raise
    print("Passed", description, flush=True)


binary = sys.argv[1] if len(sys.argv) > 1 else 'target/release/sigil-editor'
with TemporaryDirectory() as tmp:
    home = Path(tmp) / 'profile'
    session = home / "session.json"
    root = Path(tmp) / 'private example'
    root.mkdir()
    sample = root / "alpha.txt"
    second = root / "two words.txt"
    sample.write_text("oak oak")
    second.write_text("world")
    app = sp.Popen([binary, str(root), str(sample)], env={**os.environ, 'SIGIL_HOME': str(home)})
    try:
        win = sp.check_output(["xdotool", "search", "--sync", "--onlyvisible",
                               "--pid", str(app.pid), "--name", "^SIGIL$"], timeout=15)
        x("windowfocus", win.decode().splitlines()[0])
        active(sample)
        time.sleep(1.1)
        key('ctrl+Home', 'ctrl+d', 'ctrl+d', 'x', 'ctrl+s')
        expect(sample, "x x", "replace two selections")
        key("ctrl+z", "ctrl+s")
        expect(sample, "oak oak", "grouped undo")
        key('ctrl+a', 'ctrl+c', 'ctrl+End', 'ctrl+v', 'ctrl+s')
        expect(sample, "oak oakoak oak", "copy and paste through X11 clipboard")
        prompt('ctrl+p', 'twowords')
        active(second)
        prompt('ctrl+shift+p', 'Vim')
        write("ihello ")
        key('Escape', 'ctrl+s')
        expect(second, "hello world", "fuzzy open and Vim insert")
        prompt('ctrl+shift+p', 'Select')
        write('%cbranch')
        key('Escape', 'ctrl+s')
        expect(second, "branch", "selection-first select all and change")
        prompt('ctrl+shift+p', 'Standard')
        key('ctrl+n')
        write("independent")
        prompt("ctrl+s", "saved file.txt")
        new = root / 'saved file.txt'
        expect(new, 'independent', 'new document and Save As with spaces')
        active(new)
        key('ctrl+End')
        write(" local")
        new.write_text("external")
        key('ctrl+s')
        time.sleep(1.5)
        assert new.read_text() == 'external', "Editor overwrote an external change"
        key('ctrl+shift+s')
        time.sleep(.6)
        key('ctrl+a')
        write("separate.txt")
        key("Return")
        expect(root / 'separate.txt', 'independent local', 'save a conflicted edit to a new path')
        assert new.read_text() == 'external'
        print("Passed external write protection and independent save", flush=True)
    except Exception:
        if os.environ.get("SIGIL_TEST_SHOT"):
            sp.run(["import", "-window", "root", os.environ['SIGIL_TEST_SHOT']], check=False)
        raise
    finally:
        if app.poll() is None:
            app.terminate()
            try:
                app.wait(timeout=6)
            except sp.TimeoutExpired:
                app.kill()
                app.wait()
