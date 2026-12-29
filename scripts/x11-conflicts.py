"""Resolve real diff3 markers on a clean 1400x900 Xvfb desktop.
The editor controls work without trust. Only trust a fresh scratch repository
for the last case, which checks the Git panel's working-file entry point.
"""
import os
from pathlib import Path
import subprocess as sp
import sys
from tempfile import TemporaryDirectory
import time


def x(*args):
    return sp.check_output(["xdotool", *map(str, args)], text=True, timeout=15).strip()


def key(shortcut):
    assert x("getwindowfocus") == win
    x("key", "--clearmodifiers", shortcut)
    time.sleep(.44)


def click(xpos, ypos):
    assert x("getwindowfocus") == win
    x("mousemove", "--window", win, xpos, ypos)
    time.sleep(.22)
    x("click", 1)
    time.sleep(.56)


def wait_for(expected):
    for _ in range(60):
        if file.read_bytes() == expected:
            return
        time.sleep(.05)
    raise AssertionError((expected, file.read_bytes()))


with TemporaryDirectory() as scratch:
    home = Path(scratch)
    root = home / "context"
    root.mkdir()
    profile = home / "profile"
    profile.mkdir()
    (profile / "settings.toml").write_text('[keys]\n"Resolve conflicts"="F4"\n"Git"="F7"\n"Workspace trust"="F8"\n')
    env = dict(os.environ, SIGIL_HOME=str(profile), GIT_CONFIG_NOSYSTEM="1",
               GIT_CONFIG_GLOBAL=os.devnull, GIT_TERMINAL_PROMPT="0")
    for name in ("GIT_DIR", "GIT_INDEX_FILE", "GIT_WORK_TREE", "GIT_COMMON_DIR"):
        env.pop(name, None)

    def git(*args, code=0):
        task = sp.run(["git", "-c", "user.name=Fixture", "-c",
                       "user.email=fixture@example.invalid", "-c", "merge.conflictStyle=diff3",
                       *args], cwd=root, env=env, stdout=sp.PIPE, timeout=10)
        assert task.returncode == code, (args, task.stdout)
        return task.stdout

    git("init", "-q", "-b", "main")
    git("config", "user.name", "SIGIL fixture")
    git("config", "user.email", "fixture@example.invalid")
    file = root / "merge.txt"
    file.write_text("head\ncommon\ntail\n")
    git("add", "merge.txt")
    git("commit", "-qm", "common")
    git("switch", "-qc", "feature")
    file.write_text("head\ntheirs\ntail\n")
    git("commit", "-qam", "incoming")
    git("switch", "-q", "main")
    file.write_text("head\nours\ntail\n")
    git("commit", "-qam", "local")
    git("merge", "feature", code=1)
    original = file.read_bytes()
    unmerged = git("ls-files", "-u")
    assert len(unmerged.splitlines()) == 3 and b"|||||||" in original

    with sp.Popen([sys.argv[1], root, file], env=env) as editor:
        try:
            win = x("search", "--sync", "--onlyvisible", "--pid", editor.pid,
                    "--name", "^SIGIL$").splitlines()[0]
            x("windowfocus", win)
            time.sleep(1.4)
            for xpos, lines in ((490, b"theirs"), (575, b"ours\ntheirs"),
                                (655, b"common"), (410, b"ours")):
                key("F4")
                time.sleep(.4)
                click(xpos, 112)
                assert file.read_bytes() == original
                key("ctrl+s")
                wait_for(b"head\n" + lines + b"\ntail\n")
                assert git("ls-files", "-u") == unmerged
                key("ctrl+z")
                key("ctrl+s")
                wait_for(original)
                assert git("ls-files", "-u") == unmerged
            print("Chose theirs, both, base and ours. Each explicit save and undo matched. Index unchanged.")
            key("ctrl+w")
            key("F8")
            click(383, 445)  # trust our own new temporary project
            key("F7")
            click(38, 705)  # Refresh
            time.sleep(.8)
            click(224, 750)  # Three sides
            time.sleep(.8)
            click(165, 682)  # Open working file
            time.sleep(.7)
            click(320, 112)  # Resolve conflicts in this buffer
            click(490, 112)  # theirs
            assert file.read_bytes() == original
            key("ctrl+s")
            wait_for(b"head\ntheirs\ntail\n")
            assert git("ls-files", "-u") == unmerged
            print("Reopened from Three sides, selected a side and saved with no implicit staging.")
            click(43, 682)  # Back to status
            click(152, 750)  # Stage opens a command review
            assert git("ls-files", "-u") == unmerged
            click(77, 750)  # Cancel
            assert git("ls-files", "-u") == unmerged
            click(152, 750)
            assert git("ls-files", "-u") == unmerged
            click(26, 750)  # explicitly run Stage
            for _ in range(60):
                if not git("ls-files", "-u"):
                    break
                time.sleep(.05)
            assert git("show", ":merge.txt") == file.read_bytes()
            assert not git("ls-files", "-u")
            print("Stage required confirmation and indexed exactly the saved resolution.")
        finally:
            editor.terminate()
