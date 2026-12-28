"""Check a local SDK v1 installation and two real Lua runs on an isolated Xvfb.
Requires SIGIL defaults, a 1400x900 display and xdotool. Only our scratch
directory receives trust. No existing profile, project or script is used.
"""
from contextlib import contextmanager
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
from tempfile import TemporaryDirectory
import time


def x(*args):
    return sp.check_output(["xdotool", *map(str, args)], timeout=12, text=True).strip()


def wait(check):
    for _ in range(100):
        if check():
            return
        time.sleep(.06)
    raise AssertionError("Expected change did not arrive")


@contextmanager
def launch():
    with sp.Popen([sys.argv[1], source], env=dict(os.environ, SIGIL_HOME=str(profile))) as app:
        try:
            wid = x("search", "--sync", "--onlyvisible", "--pid", app.pid, "--name", "^SIGIL$").splitlines()[0]
            x("windowfocus", wid)
            time.sleep(1.2)
            yield wid
        finally:
            app.terminate()


def key(combo):
    assert x("getwindowfocus") == win
    x("key", "--clearmodifiers", combo)
    time.sleep(.4)


def click(a, b):
    assert x("getwindowfocus") == win
    x("mousemove", "--window", win, a, b)
    time.sleep(.14)
    x("click", 1)
    time.sleep(.5)


def save(text):
    key("ctrl+s")
    wait(lambda: source.read_text() == text)


def entries():
    return list((profile / "extensions-v1").glob("*.sge"))


def enabled():
    file, = entries()
    return json.loads(file.read_bytes().split(b"\n", 1)[0])["enabled"]


with TemporaryDirectory() as directory:
    profile = Path(directory) / "profile"
    profile.mkdir()
    (profile / "settings.toml").write_text(
        '[keys]\n"Automation"="F7"\n"Workspace trust"="F8"\n'
        '"Extension / Upper"="F4"\n"Run profile script"="F9"\n')
    project = Path(directory) / "empty"
    project.mkdir()
    source = project / "example.txt"
    original = "abc\ndef"
    source.write_text(original)
    folder = Path(directory) / "dev"
    shutil.copytree(Path(__file__).resolve().parents[1] / "extensions" / "upper", folder)
    with launch() as win:
        key("ctrl+a")
        key("F7")
        click(107, 630)
        x("type", "--delay", 35, "--", folder)
        time.sleep(.35)
        click(336, 628)  # load
        click(34, 717)   # install
        wait(entries)
        assert not enabled()
        click(243, 749)  # enable
        wait(enabled)
        click(332, 747)
        save(original.upper())
        key("ctrl+z")
        save(original)
    folder.rename(folder.with_name("source-moved"))
    time.sleep(.6)
    with launch() as win:
        assert enabled()
        key("ctrl+a")
        key("F4")
        save(original.upper())
        key("ctrl+z")
        save(original)
        key("ctrl+a")
        key("ctrl+shift+p")
        x("type", "--delay", 50, "--", "Extension / Upper")
        time.sleep(.35)
        key("Return")
        save(original.upper())
        key("ctrl+z")
        save(original)
        print("Installed keyboard shortcut and command palette executed the transform", flush=True)
        key("ctrl+a")
        key("F7")
        click(334, 690)
        save(original.upper())
        key("ctrl+z")
        save(original)
        click(247, 690)
        wait(lambda: not enabled())
        click(410, 690)
        assert entries(), "No removal without confirmation"
        click(211, 720)
        wait(lambda: not entries())
        print("Installed disabled, enabled, edited, restarted without source, edited, disabled and removed", flush=True)
        (profile / "transform.lua").write_text("function transform(s) return 'UNTRUSTED' end\n")
        click(350, 116)
        key("ctrl+a")
        key("F9")
        key("ctrl+s")
        assert source.read_text() == original
        key("F8")
        click(383, 445)
        for method, result in [("upper", original.upper()), ("reverse", original[::-1])]:
            (profile / "transform.lua").write_text(f"function transform(s) return s:{method}() end\n")
            click(350, 116)
            key("ctrl+a")
            x("mousemove", "--window", win, 605, 657)
            x("click", "--repeat", 7, "--delay", 93, 5)
            time.sleep(.6)
            click(63, 750)   # read transform.lua
            click(320, 750)  # run
            save(result)
            key("ctrl+z")
            save(original)
        (profile / "transform.lua").write_text("function transform(s) return 'read from disk' end\n")
        click(350, 116)
        key("ctrl+a")
        key("F9")
        save("read from disk")
        key("ctrl+z")
        save(original)
        print("Ran both trusted Lua revisions without restart and undid each transformation")
