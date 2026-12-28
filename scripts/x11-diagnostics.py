"""Confirm that a failed real open never records supplied paths in diagnostic logs."""
from pathlib import Path
import os
import re
import subprocess as sp
import sys
import tempfile
import time


def exercise(home, config):
    home.mkdir()
    (home / "settings.toml").write_text(config)
    secret = home.parent / "private-client-key-12345.txt"
    log = home / "diagnostics-v1.log"
    args = [sys.argv[1], "--new-window", str(secret)]
    with sp.Popen(args, env=dict(os.environ, SIGIL_HOME=str(home))) as app:
        try:
            win = sp.check_output(["xdotool", "search", "--sync", "--onlyvisible",
                                   "--pid", str(app.pid), "--name", "^SIGIL$"],
                                  timeout=20, text=True).splitlines()[0]
            sp.run(["xdotool", "windowfocus", win], check=True)
            for _ in range(120):
                assert app.poll() is None
                if log.exists() and "open-failed" in log.read_text():
                    break
                if not config and (home / "session.json").exists():
                    time.sleep(.65)
                    break
                time.sleep(.08)
            if config:
                text = log.read_text()
                assert re.fullmatch(r"# SIGIL local diagnostics v1\n\d+ session-opened\n\d+ open-failed\n", text), text
                assert not (log.stat().st_mode & 0o077)
                assert str(home) not in text and secret.name not in text
            else:
                assert not log.exists()
                assert not (home / "diagnostics-v1.lock").exists()
        finally:
            app.terminate()
            app.wait(6)
            time.sleep(.45)  # Allow X servers that reset after their last client to restart.


with tempfile.TemporaryDirectory() as tmp:
    base = Path(tmp)
    exercise(base / "disabled", "")
    exercise(base / "enabled", "log_days = 7\n")
    print("Off by default. Opt-in journal only recorded session-opened and open-failed without the path.")
