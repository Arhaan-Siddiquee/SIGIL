"""Exercise an installed TypeScript language server in SIGIL on isolated X11.
Run in a fresh 1400x900 Xvfb with xdotool, ImageMagick and English Tesseract.
This test only grants trust to its own temporary TypeScript fixture.
"""
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import tempfile
import time


def command(*args):
    return sp.check_output(args, timeout=15).decode().strip()


def x(*args):
    return command("xdotool", *map(str, args))


def focused():
    assert app.poll() is None and x("getwindowfocus") == window


def click(xpos, ypos):
    focused()
    x("mousemove", "--window", window, xpos, ypos)
    time.sleep(.16)
    x("click", "1")
    time.sleep(.52)


def keys(*sequence):
    focused()
    x("key", "--clearmodifiers", *sequence)
    time.sleep(.5)


def observe(pattern, seconds=12):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        focused()
        command("import", "-window", window, screen)
        command("convert", screen, "-resize", "200%", "-colorspace", "Gray", "-negate", negative)
        text = command("tesseract", negative, "stdout", "--psm", "11")
        text = " ".join(text.split())
        if re.search(pattern, text, re.I):
            return
        time.sleep(.2)
    raise AssertionError(f"Missing {pattern}. Last visible text {text[-560:]}")


def contents():
    return (api.read_bytes(), use.read_bytes())


def wait_bytes(expected):
    for _ in range(100):
        if contents() == expected:
            return
        time.sleep(.08)
    assert contents() == expected, contents()


def drag_panel(y, target):
    focused()
    x("mousemove", "--window", window, 510, y, "mousedown", 1)
    time.sleep(.2)
    for i in range(1, 6):
        x("mousemove", "--window", window, 510, y + (target-y)*i//5)
        time.sleep(.08)
    x("mouseup", 1)
    time.sleep(.4)


def exercise():
    keys("ctrl+Home")
    keys(*(["Right"]*19))
    keys("F8")
    observe("Confirm")
    click(383, 445)
    keys("F7")
    observe("Start session")
    click(754, 711)
    observe("References", 35)
    time.sleep(1.2)
    click(685, 690)
    observe("3 references across 2 files")
    click(270, 650)
    observe("Reference excerpts")
    assert contents() == before
    click(298, 531)
    click(69, 559)
    focused()
    x("type", "--clearmodifiers", "--delay", 60, "--", "renamed")
    time.sleep(.5)
    click(757, 560)
    observe("3 edits across 2 files")
    click(221, 718)
    observe("Review before writing")
    drag_panel(518, 209)
    drag_panel(413, 142)
    observe("renamed")
    click(308, 415)
    observe("Write 2 files")
    click(51, 533)
    observe("import")
    click(15, 678)  # exclude second hunk in use.ts
    click(14, 501)  # exclude all of api.ts
    observe("Write 1 file")
    assert contents() == before
    click(53, 476)
    wait_bytes((before[0], before[1].replace(b"sigil_demo", b"renamed", 1)))
    observe("Undo last write")
    click(335, 729)
    wait_bytes(before)
    observe("Restored 1 file")
    print("TypeScript UI passed references, rename, file and hunk exclusion, write and byte-exact undo.")


os.environ["OMP_THREAD_LIMIT"] = "1"
assert x("getdisplaygeometry") == "1400 900"
assert sp.run(["xdotool", "search", "--onlyvisible", "--name", "."], stdout=sp.DEVNULL).returncode == 1
with tempfile.TemporaryDirectory() as temp:
    base = Path(temp)
    root = base/"ts"
    root.mkdir()
    profile = base/"profile"
    profile.mkdir()
    (profile/"settings.toml").write_text('[keys]\n"Language"="F7"\n"Workspace trust"="F8"\n')
    (root/"tsconfig.json").write_text('{"compilerOptions":{"strict":true,"types":[],"noEmit":true},"files":["api.ts","use.ts"]}')
    api, use = root/"api.ts", root/"use.ts"
    api.write_text("export function sigil_demo() { return 42; }\n")
    use.write_text("import { sigil_demo } from './api';\nconst icon = '🦀';\nconst a = 10;\n"
                   "const b = a + 1;\nconst c = b + 1;\nconst d = c + 1;\nconst e = d + 1;\n"
                   "const f = e + 1;\nconst result = sigil_demo();\n\n", encoding="utf-8")
    before = contents()
    screen, negative = base/"screen.png", base/"negative.png"
    with sp.Popen([str(Path(sys.argv[1]).resolve()), root, api], env=dict(os.environ, SIGIL_HOME=str(profile))) as app:
        try:
            window = x("search", "--sync", "--onlyvisible", "--pid", app.pid, "--name", "^SIGIL$").splitlines()[0]
            x("windowfocus", window)
            time.sleep(1.2)
            exercise()
        finally:
            if app.poll() is None:
                x("key", "--window", window, "ctrl+q")
                try:
                    app.wait(timeout=6)
                except sp.TimeoutExpired:
                    app.terminate()
