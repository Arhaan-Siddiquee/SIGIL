"""Verify actual SIGIL shortcut routing to an isolated PTY on a new X11 display."""
import os
from pathlib import Path
import subprocess as sp
import sys
from tempfile import TemporaryDirectory
import time


def x(*args):
    return sp.check_output(["xdotool", *map(str, args)], timeout=14, text=True).strip()


def key(name):
    x("key", "--clearmodifiers", name)
    time.sleep(.36)


def click(a, b):
    x("mousemove", "--window", win, a, b)
    time.sleep(.25)
    x("click", 1)
    time.sleep(.6)


def wait(check, message):
    for _ in range(70):
        assert proc.poll() is None, "SIGIL exited"
        if check():
            return
        time.sleep(.1)
    raise AssertionError(message)


with TemporaryDirectory() as name:
    base = Path(name)
    home = base / "profile"
    home.mkdir()
    workspace = base / "private workspace"
    workspace.mkdir()
    source = workspace / "sample.rs"
    source.write_text("fn main() {}")
    (home / "settings.toml").write_text('[keys]\n"Workspace trust"="F8"\n"Terminal"="F7"\n')
    helper = base / "read-pty"
    helper.write_text(r"""#!/usr/bin/env python3
import os, tty
from pathlib import Path
assert os.isatty(0) and os.isatty(1)
tty.setraw(0)
os.write(1,b'\x1b[?1049h\x1b[?1h\x1b[5 q')
with Path('received').open('wb', buffering=0) as f:
    while True:
        data=os.read(0,1024)
        if not data:break
        f.write(data)
        if b'!' in data: break
os.write(1,b'\x1b[?1049l')
""")
    helper.chmod(0o700)
    proc = sp.Popen([sys.argv[1], workspace, source], env=dict(os.environ, SIGIL_HOME=str(home), SHELL=str(helper)))
    output = workspace / "received"
    try:
        win = x("search", "--sync", "--onlyvisible", "--pid", proc.pid, "--name", "^SIGIL$").splitlines()[0]
        x("windowfocus", win)
        time.sleep(1.4)
        key("F8")
        click(383, 445)
        key("F7")
        time.sleep(.8)
        click(145, 704)
        wait(output.exists, "PTY helper never opened in the workspace")
        time.sleep(.6)
        for action in ["ctrl+w", "ctrl+d", "ctrl+p", "F1", "Up", "ctrl+Left", "shift+F6", "ctrl+bracketright", "exclam"]:
            key(action)
        wait(lambda: output.read_bytes().endswith(b'!'), f"Missing terminal input {output.read_bytes()!r}")
        want = b"\x17\x04\x10\x1bOP\x1bOA\x1b[1;5D\x1b[17;2~\x1d!"
        assert output.read_bytes() == want, output.read_bytes()
        print("Focused terminal received Ctrl+W/D/P, F1, arrows, Shift+F6, Ctrl+] and text in application mode.")
        key("F7")
        click(441, 118)
        key("ctrl+End")
        key("x")
        key("ctrl+s")
        wait(lambda: source.read_text() == "fn main() {}x", "Editor did not regain shortcuts")
        print("Editor regained Save and retained its original tab.")
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=6)
        except sp.TimeoutExpired:
            proc.kill()
            proc.wait()
