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


def modal_checks(path):
    prompt('ctrl+shift+p', 'Vim')
    write("gg2jf(di(")
    key('ctrl+s')
    expect(path, "fn main() {\n    let f = 1;\n    call();\n}\n", "Vim inside parentheses")
    key("ctrl+z","ctrl+s")
    expect(path, original, "Vim text object undo")
    write("gg")
    key('colon')
    time.sleep(.5)
    write("%s/call/work/g")
    key("Return")
    time.sleep(.7)
    key("ctrl+s")
    expect(path,original.replace("call", "work"), "Ex document substitution")
    key("ctrl+z","ctrl+s")
    expect(path,original, "single substitution undo")
    write("gg2jfc")
    key("ctrl+shift+e")
    prompt('ctrl+shift+p', 'Uppercase')
    key('ctrl+s')
    expect(path,original.replace("call","CALL"), "Tree-sitter selection and transform")
    key("ctrl+z")
    write("gg")
    key("ctrl+q")
    write("2jld")
    key("ctrl+s")
    expect(path,"".join(row[2:] if i<3 else row for i,row in enumerate(original.splitlines(True))),"Vim visual block delete")
    key("ctrl+z","ctrl+s")
    expect(path,original,"visual block undo")
    key("ctrl+a", "ctrl+c")
    write("gg")
    key("ctrl+v")
    write("jd")
    key("ctrl+s")
    expect(path, "n main() {\n   let f = 1;\n    call(α, β);\n}\n", "Vim paste shortcut enters block with a populated clipboard")
    key("ctrl+z", "ctrl+s")
    expect(path, original, "second visual block undo")
    prompt("ctrl+shift+p","Select")
    write("%S")
    time.sleep(.5)
    write(r"\s+")
    key("Return")
    time.sleep(.7)
    prompt('ctrl+shift+p','Number selections')
    key("ctrl+s")
    expect(path,"1 2 3\n    4 5 6 7\n    8 9\n10\n","regex split and selection numbering")
    key("ctrl+z","ctrl+s")
    expect(path,original,"multi-selection undo")


binary = sys.argv[1] if len(sys.argv) > 1 else 'target/release/sigil-editor'
with TemporaryDirectory() as tmp:
    home = Path(tmp) / 'profile'
    session = home / "session.json"
    root = Path(tmp) / 'private example'
    root.mkdir()
    sample = root / "alpha.txt"
    second = root / "two words.txt"
    original="fn main() {\n    let f = 1;\n    call(α, β);\n}\n"
    modal="--modal" in sys.argv
    if modal:
        sample=root / "modal.rs"
    sample.write_text(original if modal else "oak oak")
    second.write_text("world")
    app = sp.Popen([binary, str(root), str(sample)], env={**os.environ, 'SIGIL_HOME': str(home)})
    try:
        win = sp.check_output(["xdotool", "search", "--sync", "--onlyvisible",
                               "--pid", str(app.pid), "--name", "^SIGIL$"], timeout=15)
        x("windowfocus", win.decode().splitlines()[0])
        active(sample)
        time.sleep(1.1)
        if modal:
            modal_checks(sample)
            sys.exit(0)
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
