"""Check the installed app, a real foreground PTY and the system clipboard.
Run on a fresh private 1400x900 Xvfb display at scale 1 with xdotool, xclip
and ImageMagick. Pass the path to sigil-editor. Never use a shared display.
"""
import os
import json
from pathlib import Path
import subprocess as sp
import sys
from tempfile import TemporaryDirectory
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / 'scripts'))
from sigil_x11 import Window, key, x


def move(win, col, row):
    x("mousemove", "--window", win, col, row)
    time.sleep(.20)


def drag(win, path):
    start, *points = path
    move(win, *start)
    x("mousedown", 1)
    try:
        time.sleep(.25)
        for point in points:
            move(win, *point)
        time.sleep(.3)
    finally:
        x("mouseup", 1)
    time.sleep(.6)


def highlighted_row(win):
    # The terminal marks matching rows across the width. Ignore glyphs by
    # reading a column beyond the end of the longest emitted line.
    raw = sp.check_output(["import", "-window", win, "-crop", "1x260+480+482",
                           "-depth", "8", "rgb:-"], timeout=15)
    rows = [482 + i // 3 for i in range(0, len(raw), 3)
            if raw[i] > raw[i + 1] > raw[i + 2] and raw[i] > 65]
    assert 15 <= len(rows) <= 19, rows
    return rows[len(rows) // 2]


def clip():
    return sp.check_output(["xclip", "-selection", "clipboard", "-o"], timeout=5)


assert x("getdisplaygeometry") == "1400 900"
assert sp.run(["xdotool", "search", "--onlyvisible", "--name", "."],
              stdout=sp.DEVNULL).returncode == 1, "Use a fresh Xvfb display"
with TemporaryDirectory() as temp:
    base = Path(temp)
    folder, profile = base / "fixture", base / "profile"
    folder.mkdir()
    profile.mkdir()
    file = folder / "example.rs"
    file.write_text("fn main() {}")
    linked = folder / "next.rs"
    linked.write_text("fn greet() {}")
    (profile / "settings.toml").write_text('[keys]\n"Workspace trust"="F8"\n"Terminal"="F7"\n')
    helper = base / "read-pty"
    # Only record input. The helper never evaluates the clipboard as code.
    helper.write_text(r"""#!/usr/bin/env python3
import os, time, tty
from pathlib import Path

assert os.isatty(0) and os.isatty(1)
tty.setraw(0)
time.sleep(.85)
Path("initial").write_text(str(os.get_terminal_size(0).lines))
os.write(1, b'\x1b[?2004h')
for i in range(1500):
    os.write(1, (('MAGNET' if i == 200 else 'scroll') + '-%04d\r\n' % i).encode())
os.write(1, b'BOTTOM')
history = bytearray()
with Path("received").open('wb', buffering=0) as f:
    while True:
        data = os.read(0, 1024)
        if not data:
            break
        Path("rows").write_text(str(os.get_terminal_size(0).lines))
        f.write(data)
        history.extend(data)
        if history.endswith(b'one\ntwo\x1b[201~'):
            os.write(1, b'\x1b[2J\x1b[H\x1b[?1000h\x1b[?1006hCLICK')
        if history.endswith(b'1m'):
            os.write(1, b'\x1b[?1000l\x1b[?1006l\x1b[2J\x1b[Hnext.rs:1:1')
""")
    helper.chmod(0o700)
    output = folder / "received"
    env = dict(os.environ, SIGIL_HOME=str(profile), SHELL=str(helper))
    with Window(sys.argv[1], folder, file, env) as app:
        key("F8")
        app.click(383, 445)
        key("F7")
        time.sleep(.8)
        app.click(145, 704)
        app.wait(output.exists, "The foreground reader did not open")
        time.sleep(.6)
        drag(app.win, [(500, row) for row in range(652, 371, -20)])
        app.click(68, 454)
        x("type", "--delay", 70, "MAGNET")
        time.sleep(.4)
        app.click(176, 454)
        row = highlighted_row(app.win)
        drag(app.win, [(col, row) for col in (10, 23, 41, 68, 90)])
        app.click(318, 459)
        assert clip() == b"MAGNET-0200"
        app.click(255, 459)  # Bottom
        app.click(300, 459)  # Paste
        single = b"\x1b[200~MAGNET-0200\x1b[201~"
        app.wait(lambda: output.read_bytes() == single, "Wrong bracketed single-line paste")
        assert int((folder / "rows").read_text()) > int((folder / "initial").read_text())
        sp.run(["xclip", "-selection", "clipboard", "-i"], input=b"one\ntwo",
               stdout=sp.DEVNULL, stderr=sp.DEVNULL, timeout=5, check=True)
        time.sleep(.45)
        key("ctrl+v")
        assert output.read_bytes() == single
        app.click(280, 490)  # Discard
        assert output.read_bytes() == single
        app.click(300, 459)
        assert output.read_bytes() == single
        app.click(200, 490)  # Paste lines
        app.wait(lambda: output.read_bytes() == single + b"\x1b[200~one\ntwo\x1b[201~",
                 "Confirmed paste did not reach the PTY exactly once")
        time.sleep(.7)
        app.click(35, 490)
        mouse = b"\x1b[<0;4;1M\x1b[<0;4;1m"
        assert output.read_bytes().endswith(mouse), output.read_bytes()
        x("keydown", "ctrl")
        try:
            app.click(35, 490)
        finally:
            x("keyup", "ctrl")
        session = profile / "session.json"
        app.wait(lambda: session.exists() and json.loads(session.read_text()).get('active') == str(linked),
                 "Ctrl-click did not open the path printed by the PTY")
        assert file.read_text() == "fn main() {}"
        assert linked.read_text() == "fn greet() {}"
        print("Passed scrollback, selection, clipboard, resize, bracketed paste, mouse reports and file link.")
