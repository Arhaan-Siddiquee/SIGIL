"""Exercise an installed TypeScript language server in SIGIL on isolated X11.
Run in a fresh 1400x900 Xvfb with xdotool, ImageMagick and English Tesseract.
This test only grants trust to its own temporary TypeScript fixture.
"""
import json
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


def divider():
    # The dock can grow after the search results arrive. Read the first
    # continuous separator below the editor, independent of text or wrapping.
    focused()
    width, height = map(int, command("identify", "-format", "%w %h", screen).split())
    raw = sp.check_output(["import", "-window", window, "-depth", "8", "rgb:-"], timeout=8)
    assert len(raw) == width * height * 3
    for y in range(160, height - 110):
        at = y * width * 3
        pixel = raw[at:at+3]
        if pixel == bytes((39, 44, 52)) and raw[at:at+width*3] == pixel * width:
            return y
    raise AssertionError("No full-width separator on the default dark desktop")


def drag_panel(y, target):
    focused()
    x("mousemove", "--window", window, 510, y)
    time.sleep(.28)
    x("mousedown", 1)
    time.sleep(.2)
    for i in range(1, 6):
        x("mousemove", "--window", window, 510, y + (target-y)*i//5)
        time.sleep(.14)
    time.sleep(.2)
    x("mouseup", 1)
    time.sleep(.4)


# Opt-in Linux measurements. Read only the isolated editor process tree.
# PSS apportions shared libraries. A sum of RSS would double-count shared pages.
samples = []
children = set()


def sample(stage):
    if not os.getenv("SIGIL_BENCH_PROCESSES"):
        return
    descendants = {}
    for line in command("ps", "-e", "-o", "pid=,ppid=").splitlines():
        pid, parent = map(int, line.split())
        descendants.setdefault(parent, []).append(pid)
    seen = set()
    pending = [app.pid]
    totals = dict(stage=stage, editor_rss_kib=0, editor_pss_kib=0, children=0,
                  child_rss_kib=0, child_pss_kib=0)
    while pending:
        pid = pending.pop()
        if pid in seen:
            continue
        seen.add(pid)
        proc = Path("/proc") / str(pid)
        try:
            memory = (proc / "smaps_rollup").read_text()
        except ProcessLookupError:
            continue
        except FileNotFoundError:
            if pid == app.pid:
                raise
            continue
        group = "editor" if pid == app.pid else "child"
        if group == "child":
            children.add(pid)
            totals["children"] += 1
        for key in ("Rss", "Pss"):
            size = int(re.search(r"^" + key + r":\s+(\d+) kB", memory, re.M)[1])
            totals[f"{group}_{key.lower()}_kib"] += size
        pending.extend(descendants.get(pid, ()))
    totals["total_pss_kib"] = totals["editor_pss_kib"] + totals["child_pss_kib"]
    samples.append(totals)
    print(json.dumps(totals), flush=True)


def check_cleanup():
    if not samples:
        return
    assert samples[0]["children"] == 0 and samples[1]["children"] > 0, samples
    for _ in range(100):
        alive = [pid for pid in children if Path(f"/proc/{pid}").exists()]
        if not alive:
            print("All sampled language server processes exited")
            return
        time.sleep(.1)
    raise AssertionError(f"Remaining child process IDs: {alive}")


def exercise():
    keys("ctrl+Home")
    keys(*(["Right"]*19))
    keys("F8")
    observe("Confirm")
    click(383, 445)
    keys("F7")
    observe("Start session")
    sample("before_start")
    if os.getenv("SIGIL_TS_NATIVE"):
        click(1015, 711)
        observe("TypeScript 7")
        click(1015, 737)
    click(754, 711)
    observe("References", 35)
    time.sleep(1.2)
    click(685, 690)
    observe("3 references across 2 files")
    sample("references")
    click(270, 650)
    observe("Reference excerpts")
    assert contents() == before
    keys("F7")
    observe("3 references across 2 files")
    click(69, 559)
    focused()
    x("type", "--clearmodifiers", "--delay", 60, "--", "renamed")
    time.sleep(.5)
    click(757, 560)
    observe("3 edits across 2 files")
    sample("rename")
    click(221, 718)
    observe("Review before writing")
    time.sleep(.65)
    # Resize with feedback. Egui sometimes advances by only one frame while
    # the headless compositor processes the pointer events.
    for _ in range(6):
        y = divider()
        if y <= 305:
            break
        # The top painted pixel can be claimed by the text canvas above
        # the dock. Start inside the dock's resize handle.
        drag_panel(y + 2, 185)
        x("mousemove", "--window", window, 700, 90)
        time.sleep(.4)
    offset = divider() - 301
    assert -130 <= offset <= 4, f"Dock stayed collapsed at {offset+301}"
    observe("renamed")
    click(308, 415 + offset)
    observe("Write 2 files")
    click(51, 533 + offset)
    observe("import")
    click(15, 678 + offset)  # exclude second hunk in use.ts
    click(14, 501 + offset)  # exclude all of api.ts
    observe("Write 1 file")
    assert contents() == before
    click(53, 476 + offset)
    wait_bytes((before[0], before[1].replace(b"sigil_demo", b"renamed", 1)))
    observe("Undo last write")
    click(335, 729 + offset)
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
    check_cleanup()
