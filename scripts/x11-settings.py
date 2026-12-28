"""Exercise profile transfer and layered indentation against a fresh desktop."""
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import time


def x(*args):
    return sp.check_output(["xdotool", *map(str, args)], timeout=15, text=True).strip()


def key(*keys):
    assert x("getwindowfocus") == win
    x("key", "--clearmodifiers", *keys)
    time.sleep(.52)


def type_text(text):
    assert x("getwindowfocus") == win
    x("type", "--clearmodifiers", "--delay", 55, "--", text)
    time.sleep(.5)


def await_text(path, expected):
    for _ in range(80):
        if path.is_file() and path.read_text() == expected:
            return
        time.sleep(.1)
    raise AssertionError((path.name, expected, path.read_text() if path.exists() else 'missing'))


with tempfile.TemporaryDirectory() as directory:
    base = Path(directory)
    root = base / "workspace"
    root.mkdir()
    profile = base / "profile"
    profile.mkdir()
    settings = profile / "settings.toml"
    saved = "# Personal\ntabs = 4\n[keys]\n'Export settings' = 'F7'\n'Import settings' = 'F8'\n"
    settings.write_text(saved)
    imported = f"""# New profile
tabs = 3
[language.rust]
tabs = 5
[workspace.'{root}']
tabs = 6
[workspace.'{root}'.language.rust]
tabs = 2
"""
    (root / "new.toml").write_text(imported)
    source = root / "lib.rs"
    source.write_text("")
    with sp.Popen([sys.argv[1], root, source], env=dict(os.environ, SIGIL_HOME=str(profile))) as app:
        try:
            win = x("search", "--sync", "--onlyvisible", "--pid", app.pid, "--name", "^SIGIL$").splitlines()[0]
            x("windowfocus", win)
            time.sleep(1.4)
            key("F7")
            type_text("out.toml")
            key("Return")
            await_text(root / "out.toml", saved)
            key("F8")
            type_text("new.toml")
            key("Return")
            assert settings.read_text() == saved, "Import must wait for explicit confirmation"
            sp.run(["import", "-window", win, str(base / "modal.png")], check=True)
            data = sp.check_output(["convert", str(base / "modal.png"), "-resize", "200%", "-colorspace", "Gray", "-negate", "png:-"])
            tsv = sp.check_output(["tesseract", "stdin", "stdout", "--psm", "11", "tsv"], input=data, env=dict(os.environ, OMP_THREAD_LIMIT="1"))
            buttons = [r.split("\t") for r in tsv.decode().splitlines() if r.endswith("\tConfirm")]
            assert buttons
            left, top, width, height = map(int, buttons[-1][6:10])
            x("mousemove", "--window", win, (left+width//2)//2, (top+height//2)//2)
            time.sleep(.25)
            x("click", "1")
            await_text(settings, imported)
            backup, = profile.glob("settings-before-import-*.toml")
            assert backup.read_text() == saved
            time.sleep(.8)
            key("Tab")
            type_text("ok")
            key("ctrl+s")
            await_text(source, "  ok")
            print("Saved comments, exact backup, import confirmation and workspace Rust indentation verified.")
        finally:
            app.terminate()
            app.wait(6)
