"""Separate server map notification, painted frame and xdotool discovery.
Linux/X11 only, isolated 1400x900 Xvfb with python-xlib. Uses a blank profile.
"""
import argparse
import json
import os
import select
import statistics
import subprocess
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor

from Xlib import X, display

parser = argparse.ArgumentParser()
parser.add_argument("--bin", default="target/release/sigil-editor")
parser.add_argument("--runs", type=int, choices=range(1, 51), default=5)
args = parser.parse_args()
server = display.Display()
pid_key = server.intern_atom("_NET_WM_PID")
root = server.screen().root
root.change_attributes(event_mask=X.SubstructureNotifyMask)
server.sync()


def find(pid):
    subprocess.check_output(["xdotool", "search", "--sync", "--onlyvisible", "--pid", str(pid),
                             "--name", "^SIGIL$"], timeout=16)
    return time.perf_counter()


def measure(home, executor):
    start = time.perf_counter()
    app = subprocess.Popen([args.bin, "--new-window"], env=dict(os.environ, SIGIL_HOME=home))
    discovery = executor.submit(find, app.pid)
    try:
        while True:
            assert time.perf_counter() - start < 16 and app.poll() is None
            if not server.pending_events():
                select.select([server.fileno()], [], [], .1)
                continue
            event = server.next_event()
            if event.type != X.MapNotify:
                continue
            notified = time.perf_counter()
            win = event.window
            prop = win.get_full_property(pid_key, X.AnyPropertyType)
            if prop is not None and prop.value[0] == app.pid and win.get_wm_name() == 'SIGIL':
                break
        # Check the painted menu, not just a mapped black or solid surface.
        while True:
            pixels = win.get_image(0, 0, 248, 42, X.ZPixmap, 0xFFFFFFFF).data
            if len(set(pixels)) > 20:
                painted = time.perf_counter()
                break
            assert time.perf_counter() - start < 16 and app.poll() is None
            time.sleep(.002)
        discovered = discovery.result()
        return {k: round((v-start)*1000, 2) for k, v in
                (("map_event_ms", notified), ("menu_pixels_ms", painted), ("xdotool_ms", discovered))}
    finally:
        app.terminate()
        app.wait(timeout=6)


with tempfile.TemporaryDirectory() as profile, ThreadPoolExecutor(max_workers=1) as pool:
    samples = [measure(profile, pool) for _ in range(args.runs)]
print(json.dumps({"samples": samples, "median": {k: statistics.median(r[k] for r in samples)
                                                for k in samples[0]}}))
server.close()
