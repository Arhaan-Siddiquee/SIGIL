"""Run two native Linux builds on a private X display. Only modifies temporary copies.

python3 scripts/x11-update-rollback.py <older-dist> <newer-checkout>
The second checkout must contain the matching dist/ and packaging/sign-update.py.
"""
from pathlib import Path
import hashlib
import json
import os
import shutil
import signal
import subprocess as sp
import sys
import time
from tempfile import TemporaryDirectory

from Xlib import X, display, protocol
from sigil_x11 import Window, key, x


class Portable(Window):
    def __init__(self, image, root):
        self.proc = sp.Popen([image, "--appimage-extract-and-run", root / "src", root / "src/main.rs"],
                             env=dict(os.environ, SIGIL_HOME=str(root / "profile")), start_new_session=True)

    def __enter__(self):
        try:
            # The extraction runtime owns the UI child. Match its process group.
            for _ in range(120):
                assert self.proc.poll() is None, "AppImage exited"
                windows = sp.run(["xdotool", "search", "--onlyvisible", "--name", "^SIGIL$"],
                                 capture_output=True, text=True, timeout=3).stdout
                for win in windows.splitlines():
                    if os.getpgid(int(x("getwindowpid", win))) == self.proc.pid:
                        self.win = win
                        x("windowfocus", win)
                        time.sleep(1.5)
                        key("F4")
                        return self
                time.sleep(.1)
            raise AssertionError("Missing AppImage window")
        except BaseException:
            self.close()
            raise

    def close(self):
        try:
            if hasattr(self, "win") and self.proc.poll() is None:
                conn = display.Display()
                target = conn.create_resource_object("window", int(self.win))
                target.send_event(protocol.event.ClientMessage(
                    window=target, client_type=conn.intern_atom("WM_PROTOCOLS"),
                    data=(32, [conn.intern_atom("WM_DELETE_WINDOW"), X.CurrentTime, 0, 0, 0])))
                conn.sync()
                conn.close()
                assert self.proc.wait(timeout=12) == 0
        finally:
            if self.proc.poll() is None:
                os.killpg(self.proc.pid, signal.SIGKILL)
                self.proc.wait()


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def version(image):
    return sp.check_output([image, "--appimage-extract-and-run", "--version"],
                           timeout=20, text=True).strip()


with TemporaryDirectory(dir="/tmp") as directory:
    root = Path(directory)
    older, = Path(sys.argv[1]).glob("*.AppImage")
    checkout = Path(sys.argv[2])
    newer, = (checkout / "dist").glob("*.AppImage")
    live = root / "Editor.AppImage"
    shutil.copy2(older, live)
    old, new = digest(older), digest(newer)
    before, after = version(live), version(newer)
    assert old != new and before != after
    home, feed = root / "profile", root / "feed"
    home.mkdir()
    feed.mkdir()
    (root / "src").mkdir()
    (root / "src/main.rs").write_text("fn main() {}")
    (home / "settings.toml").write_text('[keys]\n"Updates"="F4"\n')
    shutil.copyfile(newer, feed / newer.name)
    sums = newer.with_name(newer.stem + "-SHA256SUMS.txt")
    shutil.copyfile(sums, feed / sums.name)
    secret = root / "key"
    sp.run(["openssl", "genpkey", "-algorithm", "ed25519", "-out", secret], check=True)
    report = sp.check_output([sys.executable, checkout / "packaging/sign-update.py", feed,
                              "--key", secret], text=True)
    pub, = [line for line in report.splitlines() if line.startswith("public_key")]
    (home / "updates.toml").write_text(pub + "\npreviews = true\nsource = " + json.dumps(str(feed)) + "\n")
    with Portable(live, root) as app:
        app.click(291, 286)
        app.click(305, 407)
        app.wait((home / "downloads" / newer.name).exists, "Staging failed")
        time.sleep(.5)
        app.click(325, 503)
        x("click", "--repeat", "5", "5")
        time.sleep(.6)
        assert digest(live) == old
        app.click(325, 509)
        app.wait(lambda: digest(live) == new, "Installation failed")
    assert version(live) == after
    assert digest(home / "rollback" / (old + ".AppImage")) == old
    with Portable(live, root) as app:
        app.click(325, 339)
        assert digest(live) == new
        app.click(325, 385)
        app.wait(lambda: digest(live) == old, "Rollback failed")
    assert version(live) == before
    print(f"Verified AppImage install, relaunch and recovery ({before} -> {after} -> {before}).")
