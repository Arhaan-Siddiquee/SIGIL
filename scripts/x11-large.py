"""Real window check for bounded reads, Find, and read-only guard on a 3 GiB file.
Run under isolated Linux X11 with xdotool, ImageMagick and English Tesseract installed.
"""
import json
import os
import re
import subprocess as sp
import sys
import time
from pathlib import Path
from tempfile import TemporaryDirectory


def until(test, description, seconds=18):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        assert app.poll() is None, "Unexpected exit"
        if test():
            return
        time.sleep(.25)
    raise RuntimeError("Timed out waiting for " + description)


def header():
    # Read only the header and first rows. OCR verifies what the user can see.
    sp.run(["import", "-window", win, "-crop", "980x180+234+63", str(shot)], check=True, timeout=10)
    pixels = sp.check_output(["convert", str(shot), "-colorspace", "gray", "-negate",
                               "-resize", "250%", "-contrast-stretch", "3%x4%", "png:-"], timeout=5)
    result = sp.check_output(["tesseract", "stdin", "stdout", "--psm", "6"], input=pixels,
                             stderr=sp.DEVNULL, timeout=10).decode()
    print("Header", result[:175].replace('\n', ' '), flush=True)
    return re.sub(r'[^a-z0-9]', '', result.lower())


def press(s):
    sp.run(["xdotool", "key", "--clearmodifiers", s], check=True)
    time.sleep(.55)


binary = sys.argv[1] if len(sys.argv) > 1 else "target/release/sigil-editor"
with TemporaryDirectory() as tmp:
    root = Path(tmp)
    config = root / "profile"
    session = config / "session.json"
    shot = root / "viewport.png"
    path = root / "large.txt"
    size = 3 * 1024**3 + 9
    offset = 256 * 1024
    with path.open("wb") as f:
        f.write(b"Start of document\n" + b"active viewport\n" * 20000)
        f.seek(offset)
        f.write(b"needle floor\n" + b"updated viewport\n" * 8000)
        f.truncate(size)
    before = path.stat()
    if before.st_blocks * 512 > 2 * 1024**2:
        raise RuntimeError("Use a filesystem supporting sparse files")
    config.mkdir()
    (config / "settings.toml").write_text("size = 22.0\n")
    app = sp.Popen([binary, str(path)], env={**os.environ, "SIGIL_HOME": str(config)})
    try:
        win = sp.check_output(["xdotool", "search", "--sync", "--onlyvisible", "--pid",
                               str(app.pid), "--name", "^SIGIL$"], timeout=20).decode().splitlines()[0]
        sp.run(["xdotool", "windowfocus", win], check=True)
        until(lambda: session.exists() and json.loads(session.read_text()).get("active") == str(path),
              "large file open")
        time.sleep(1)
        until(lambda: "activeviewport" in header(), "first page")
        press("ctrl+f")
        sp.run(["xdotool", "type", "--delay", "60", "needle"], check=True)
        time.sleep(.7)
        press("Return")
        time.sleep(1)
        until(lambda: "updatedviewport" in header(), "search result in later page")
        press("x")
        press("ctrl+s")
        time.sleep(.8)
        after = path.stat()
        assert (before.st_ino, before.st_mtime_ns, size) == (after.st_ino, after.st_mtime_ns, after.st_size)
        peak = int(re.search(r"VmHWM:\s+(\d+)", Path(f"/proc/{app.pid}/status").read_text())[1])
        assert peak < 512 * 1024, f"Process peak RSS {peak} KiB exceeded test guard"
        print(f"Opened {size} bytes, found marker at {offset}, read-only save rejected, peak {peak} KiB.")
    finally:
        if app.poll() is None:
            app.terminate()
            try:
                app.wait(5)
            except sp.TimeoutExpired:
                app.kill()
                app.wait()
