"""Open and edit a private scratch copy of a real rust-lang/rust archive.
Use Xvfb and xdotool. Only regular source and manifest files are extracted.
Nothing in the downloaded repository is executed or explicitly trusted.
"""
import argparse
import json
import os
from pathlib import Path, PurePosixPath
import subprocess as sp
import tarfile
import tempfile
import time

parser = argparse.ArgumentParser()
parser.add_argument("archive", type=Path)
parser.add_argument("--bin", default="target/release/sigil-editor")
args = parser.parse_args()


def x(*parts):
    return sp.check_output(["xdotool", *map(str, parts)], timeout=20, text=True).strip()


def press(*sequence):
    assert x("getwindowfocus") == win
    x("key", "--clearmodifiers", "--delay", 98, *sequence)
    time.sleep(.58)


def wait(test):
    for _ in range(250):
        assert app.poll() is None
        if test():
            return
        time.sleep(.08)
    raise AssertionError("Expected file content or session state was never observed")


with tempfile.TemporaryDirectory() as temp:
    profile = Path(temp)/"profile"
    root = Path(temp)/"rust"
    count = total = 0
    with tarfile.open(args.archive, "r|gz") as archive:
        for member in archive:
            parts = PurePosixPath(member.name).parts
            if (not member.isfile() or len(parts) < 2 or parts[0] == "/" or ".." in parts
                    or not parts[-1].endswith((".rs", ".toml"))):
                continue
            path = root.joinpath(*parts[1:])
            total += member.size
            assert total < 1024**3 and count < 200000
            path.parent.mkdir(parents=True, exist_ok=True)
            with path.open("xb") as file:
                file.write(archive.extractfile(member).read())
            count += 1
    source = root/"compiler/rustc_driver/src/lib.rs"
    other = root/"compiler/rustc_middle/src/lib.rs"
    assert count > 5000 and source.is_file() and other.is_file()
    print(f"Extracted {count} Rust and TOML files, {total} bytes", flush=True)
    original = source.read_bytes()
    assert original and b"\r" not in original
    session = profile/"session.json"
    with sp.Popen([args.bin, root, source], env=dict(os.environ, SIGIL_HOME=str(profile))) as app:
        try:
            win = x("search", "--sync", "--onlyvisible", "--pid", app.pid, "--name", "^SIGIL$").splitlines()[0]
            x("windowfocus", win)
            wait(lambda: session.exists() and json.loads(session.read_text()).get("active") == str(source))
            time.sleep(1.2)
            press("ctrl+Home")
            press("x", "ctrl+s")
            wait(lambda: source.read_bytes() == b"x"+original)
            press("ctrl+z", "ctrl+s")
            wait(lambda: source.read_bytes() == original)
            press("ctrl+o")
            x("type", "--clearmodifiers", "--delay", 40, "--", str(other.relative_to(root)))
            press("Return")
            wait(lambda: json.loads(session.read_text()).get("active") == str(other))
            status = Path(f"/proc/{app.pid}/status").read_text().splitlines()
            print("Edited rustc_driver, undid and reopened rustc_middle by path.", next(s for s in status if s.startswith("VmHWM:")))
        finally:
            app.terminate()
            app.wait(6)
