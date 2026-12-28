"""Real window check for bounded reads, Find, and read-only guard on a 3 GiB file.
Run under isolated Linux X11 with xdotool, ImageMagick and English Tesseract installed.
"""
import argparse
import json
import os
import re
import subprocess as sp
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


parser = argparse.ArgumentParser()
parser.add_argument("binary", nargs="?", default="target/release/sigil-editor")
parser.add_argument("--dense", action="store_true", help="Write and sync 3 GiB of text, then find a marker in the final MiB")
args = parser.parse_args()
binary = args.binary
with TemporaryDirectory() as tmp:
    root = Path(tmp)
    config = root / "profile"
    session = config / "session.json"
    shot = root / "viewport.png"
    path = root / "large.txt"
    size = 3 * 1024**3 + 9
    offset = 3 * 1024**3 - 1024**2 if args.dense else 256 * 1024
    with path.open("wb") as f:
        if args.dense:
            free = os.statvfs(root)
            if free.f_bavail * free.f_frsize < size + 1024**3:
                raise RuntimeError("Use a TMPDIR with at least 4 GiB of free space")
            block = b"active viewport\n" * 65536
            for _ in range(3072):
                f.write(block)
            f.write(b"last row\n")
            assert f.tell() == size
        else:
            f.write(b"Start of document\n" + b"active viewport\n" * 20000)
        f.seek(offset)
        f.write(b"needle floor\n" + b"updated viewport\n" * 8000)
        f.truncate(size)
        if args.dense:
            f.flush()
            os.fsync(f.fileno())
    before = path.stat()
    if not args.dense and before.st_blocks * 512 > 2 * 1024**2:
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
        started = time.monotonic()
        press("Return")
        time.sleep(1)
        until(lambda: "updatedviewport" in header(), "search result in later page", seconds=100 if args.dense else 18)
        print(f"Return to OCR confirmation including delays: {time.monotonic() - started:.2f} s")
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
