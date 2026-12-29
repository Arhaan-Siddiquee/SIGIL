"""Linux/X11. Measure launch to xdotool discovery, process RSS and idle ticks, never FPS."""
from process_sample import descendants
import argparse
import json
import os
import platform
import subprocess as sp
import tempfile
import time
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("--bin", default="target/release/sigil-editor")
parser.add_argument("--runs", type=int, default=4)
parser.add_argument("--idle", type=float, default=5)
parser.add_argument("--baseline", type=Path)
args = parser.parse_args()


def measure(home):
    start = time.perf_counter()
    proc = sp.Popen([args.bin, "--new-window"], env={**os.environ, "SIGIL_HOME": home})
    root = Path("/proc") / str(proc.pid)

    def ticks():
        fields = (root / "stat").read_text().split()
        return int(fields[13]) + int(fields[14])

    try:
        sp.check_output(["xdotool", "search", "--sync", "--onlyvisible", "--pid", str(proc.pid),
                         "--name", "^SIGIL$"], timeout=14)
        mapped = (time.perf_counter() - start) * 1000
        time.sleep(1.5)
        tick0 = ticks()
        t0 = time.perf_counter()
        time.sleep(args.idle)
        used = (ticks() - tick0) / os.sysconf("SC_CLK_TCK")
        elapsed = time.perf_counter() - t0
        status = (root / "status").read_text().splitlines()
        memory = {s.split(":")[0]: int(s.split()[1]) for s in status if s.startswith(("VmRSS:", "VmHWM:"))}
        children = descendants(proc.pid)
        return {"xdotool_ms": round(mapped, 2), "rss_kib": memory["VmRSS"], "peak_kib": memory["VmHWM"],
                "idle_cpu_percent": round(100 * used / elapsed, 3), "child_count": len(children)}
    finally:
        proc.terminate()
        try:
            proc.wait(4)
        except sp.TimeoutExpired:
            proc.kill()
            proc.wait()


with tempfile.TemporaryDirectory() as folder:
    data = {"host": platform.platform(), "version": sp.check_output([args.bin, "--version"], text=True).strip(),
            "idle_s": args.idle, "child_sampler": "ps-tree-v1",
            "samples": [measure(folder) for _ in range(args.runs)]}
if args.baseline:
    from statistics import median
    before = json.loads(args.baseline.read_text())
    if data["host"] != before["host"] or data["idle_s"] != before["idle_s"]:
        raise SystemExit("Use the same host and idle interval")
    for row in before["samples"]:
        if "xdotool_ms" not in row and "map_ms" in row:
            row["xdotool_ms"] = row.pop("map_ms")
    data["median_delta"] = {key: round(median(row[key] for row in data["samples"]) -
                                       median(row[key] for row in before["samples"]), 3)
                            for key in data["samples"][0]
                            if key != "child_count" or before.get("child_sampler") == data["child_sampler"]}
print(json.dumps(data, indent=2))
