"""Repeated editing and undo with X11 focus, memory and descriptor sampling.
Use an isolated Xvfb session. Emits JSON for comparisons across similar hosts.
"""
import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess as sp
import tempfile
import time

parser = argparse.ArgumentParser()
parser.add_argument("--bin", default="target/release/sigil-editor")
parser.add_argument("--cycles", type=int, default=100)
args = parser.parse_args()
if not 10 <= args.cycles <= 10000:
    parser.error("Choose between 10 and 10,000 cycles")


def x(*args):
    return sp.check_output(["xdotool", *map(str, args)], text=True, timeout=20).strip()


def save(value):
    assert x("getwindowfocus") == win
    x("key", "--clearmodifiers", "ctrl+s")
    for _ in range(120):
        if doc.read_bytes() == value:
            time.sleep(.20)
            return
        assert app.poll() is None
        time.sleep(.05)
    raise AssertionError("The editor did not save the expected bytes")


def sample():
    status = (proc / "status").read_text().splitlines()
    rss = int(next(line for line in status if line.startswith("VmRSS:")).split()[1])
    kids = set()
    for path in (proc / 'task').glob('*/children'):
        try:
            kids.update(path.read_text().split())
        except FileNotFoundError:
            pass
    return dict(rss_kib=rss, descriptors=len(list((proc / 'fd').iterdir())),
                threads=len(list((proc / 'task').iterdir())), children=len(kids))


with tempfile.TemporaryDirectory() as base:
    root = Path(base)/"fixture"
    root.mkdir()
    doc = root/"main.rs"
    initial = b'fn main() { println!("Hello"); }\n'
    doc.write_bytes(initial)
    start = time.monotonic()
    samples = []
    with sp.Popen([args.bin, "--new-window", root, doc],
                  env=dict(os.environ, SIGIL_HOME=str(Path(base)/"config"))) as app:
        proc = Path("/proc") / str(app.pid)
        try:
            win = x("search", "--sync", "--onlyvisible", "--pid", app.pid, "--name", "^SIGIL$").splitlines()[0]
            x("windowfocus", win)
            time.sleep(1.4)
            for cycle in range(args.cycles):
                assert x("getwindowfocus") == win
                x("key", "--clearmodifiers", "ctrl+End")
                time.sleep(.13)
                char = chr(ord('a') + cycle % 26)
                x("key", "--clearmodifiers", char)
                time.sleep(.15)
                save(initial + char.encode())
                assert x("getwindowfocus") == win
                x("key", "--clearmodifiers", "ctrl+z")
                time.sleep(.18)
                save(initial)
                samples.append(sample())
                if (cycle + 1) % 20 == 0:
                    print(json.dumps(dict(cycles=cycle + 1, **samples[-1])), flush=True)
        finally:
            app.terminate()
            app.wait(6)
    assert doc.read_bytes() == initial
    result = {
        "version": sp.check_output([args.bin, "--version"], text=True).strip(),
        "cycles": len(samples), "wall_seconds": round(time.monotonic() - start, 1),
        "first_five_median": {k: statistics.median(r[k] for r in samples[:5]) for k in samples[0]},
        "last_five_median": {k: statistics.median(r[k] for r in samples[-5:]) for k in samples[0]},
        "maximum": {k: max(r[k] for r in samples) for k in samples[0]}
    }
    print(json.dumps(result), flush=True)
    assert result["maximum"]["children"] == 0
