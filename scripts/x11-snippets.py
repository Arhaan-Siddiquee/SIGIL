"""Exercise the renderer, key routing, multi-caret snippet state and actual saved bytes."""
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import time
from sigil_x11 import Window, key, x


def type_text(text):
    x("type", "--clearmodifiers", "--delay", "42", text)
    time.sleep(.35)


with TemporaryDirectory() as temp:
    root = Path(temp)
    project, home = root / "project", root / "profile"
    project.mkdir()
    home.mkdir()
    (home / "settings.toml").write_text('[keys]\n"Insert snippet"="F4"\n')
    sample = project / "main.ts"
    sample.write_text("")
    with Window(sys.argv[1], project, sample, dict(os.environ, SIGIL_HOME=str(home))) as app:
        key("F4")
        type_text("emit(${1:name}, ${2:value}, $1)$0")
        key("Return")
        type_text("alpha")
        key("Tab")
        type_text("item")
        key("shift+Tab")
        type_text("beta")
        key("Tab")
        key("Tab")
        type_text(";")
        key("ctrl+s")
        expected = "emit(beta, item, beta);"
        app.wait(lambda: sample.read_text() == expected,
                 f"Tab stops or mirrors incorrect. Saved {sample.read_text()!r}")
        print("Native snippet mirrors, backward and forward navigation and final caret passed.")
