"""Linux X11 input-to-window-change sampling. Requires python-xlib and xdotool.
Use a dedicated 1400x900 Xvfb display. This sends real input to the focused window.
"""
import argparse
import json
import math
import os
import subprocess
import time
from pathlib import Path
from tempfile import TemporaryDirectory
from Xlib import X, XK, display
from Xlib.ext import xtest

parser = argparse.ArgumentParser()
parser.add_argument("--bin", default="target/release/sigil-editor")
parser.add_argument("--count", type=int, choices=range(5, 61), default=40)
args = parser.parse_args()


def sample(proc, path):
    connection = display.Display()
    wid = int(subprocess.check_output(["xdotool", "search", "--sync", "--onlyvisible",
                                       "--pid", str(proc.pid), "--name", "^SIGIL$"],
                                      timeout=15).splitlines()[0])
    window = connection.create_resource_object("window", wid)
    window.set_input_focus(X.RevertToParent, X.CurrentTime)
    connection.sync()
    deadline = time.monotonic() + 10
    session = path.parent / "config/session.json"
    while not session.exists() or str(path) not in session.read_text():
        if time.monotonic() >= deadline or proc.poll() is not None:
            raise RuntimeError("Document did not open")
        time.sleep(.05)
    time.sleep(1)
    # Sample only the document's first text row. Keep the pointer and all
    # changing toolbar / tab / status elements out of the capture.
    window.warp_pointer(1100, 360)
    connection.sync()
    time.sleep(.35)
    key = connection.keysym_to_keycode(XK.string_to_keysym("m"))

    def pixels():
        return window.get_image(286, 104, 688, 30, X.ZPixmap, 0xFFFFFFFF).data

    elapsed = []
    for index in range(args.count):
        if connection.get_input_focus().focus.id != wid:
            raise RuntimeError("Editor lost focus. Test stopped.")
        before = pixels()
        start = time.monotonic_ns()
        xtest.fake_input(connection, X.KeyPress, key)
        xtest.fake_input(connection, X.KeyRelease, key)
        connection.flush()
        while pixels() == before:
            if time.monotonic_ns() - start > 3_000_000_000:
                raise RuntimeError(f"No first-line response for input {index}")
            time.sleep(.001)
        elapsed.append((time.monotonic_ns() - start) / 1e6)
        time.sleep(.060)
    subprocess.run(["xdotool", "key", "ctrl+s"], check=True)
    expected = "m" * args.count
    for _ in range(120):
        if path.read_text() == expected:
            break
        time.sleep(.05)
    else:
        raise AssertionError("Input verification failed. No timing result recorded.")
    connection.close()
    timings = sorted(elapsed)
    result = {f"p{q}_ms": round(timings[math.ceil(q * args.count / 100)-1], 3)
              for q in (50, 95, 99)}
    print(json.dumps({**result, "verified_characters": args.count,
                      "samples_ms": [round(v, 3) for v in elapsed]}))


with TemporaryDirectory() as tmp:
    source = Path(tmp) / "empty.txt"
    source.touch()
    app = subprocess.Popen([args.bin, str(source)], env={**os.environ, "SIGIL_HOME": tmp + "/config"})
    try:
        sample(app, source)
    finally:
        app.terminate()
        try:
            app.wait(timeout=4)
        except subprocess.TimeoutExpired:
            app.kill()
            app.wait()
