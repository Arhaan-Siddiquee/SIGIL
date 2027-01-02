"""Check trusted Lua commands, key reload, hooks, undo and revocation in a real window."""
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import time
from Xlib import X, display
from sigil_x11 import Window, key


def light():
    data = window.get_image(880, 215, 10, 10, X.ZPixmap, 0xffffffff).data
    return sum(data) / len(data) > 160


def convert():
    key("ctrl+a")
    key("F9")
    time.sleep(.55)
    key("ctrl+s")


with TemporaryDirectory() as name:
    base = Path(name)
    home, work = base / "home", base / "work"
    home.mkdir()
    work.mkdir()
    sample = work / "script.txt"
    sample.write_text("abc")
    (home / "settings.toml").write_text("""[keys]
"Workspace trust"="F8"
"Toggle profile automation"="F4"
"Reload profile automation"="F10"
""")
    config = home / "config.lua"
    script = """return {
      theme="Paper",
      on={ save=function(filename)
          if filename=="script.txt" then return {theme="Contrast"} end
      end },
      commands={{name="Convert",key="F9",run=function(s) return s:upper() end}}
    }"""
    config.write_text(script)
    with Window(sys.argv[1], work, sample, dict(os.environ, SIGIL_HOME=str(home))) as app:
        server = display.Display()
        window = server.create_resource_object("window", int(app.win))
        key("F4")
        convert()
        assert sample.read_text() == "abc" and not light(), "Untrusted script ran"
        key("F8")
        app.click(383, 445)
        assert not light(), "Trust alone enabled config.lua"
        key("F4")
        app.wait(light, "Missing theme on profile activation")
        convert()
        app.wait(lambda: sample.read_text() == "ABC", "Lua key did not transform selection")
        app.wait(lambda: not light(), "Missing save hook")
        config.write_text(script.replace("upper()", "reverse()"))
        convert()
        assert sample.read_text() == "ABC", "Stale binding executed changed code"
        key("F10")
        app.wait(light, "Reload did not apply profile theme")
        convert()
        app.wait(lambda: sample.read_text() == "CBA", "Did not run reloaded command")
        app.wait(lambda: not light(), "Save event lost on reload")
        key("ctrl+z")
        key("ctrl+s")
        app.wait(lambda: sample.read_text() == "ABC", "Undo lost original buffer")
        key("F8")
        app.click(383, 445)
        convert()
        assert sample.read_text() == "ABC" and not light(), "Revoked command remained active"
        server.close()
    print("Profile trust, named shortcut, stale command rejection, reload, save hook, undo and revocation passed.")
