"""Install a real native parser, force a fault and verify the GUI remains editable."""
import json
import os
from pathlib import Path
import subprocess as sp
import sys
from tempfile import TemporaryDirectory
import tomllib
from sigil_x11 import Window, key

binary = Path(sys.argv[1]).resolve()
cargo = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
version = next(p["version"] for p in tomllib.loads(Path("Cargo.lock").read_text())["package"]
               if p["name"] == "tree-sitter-json")
parser = next((cargo / "registry/src").glob(f"*/tree-sitter-json-{version}/src/parser.c"))


def call(*args, stdin=b"", ok=True, **extra):
    r = sp.run([binary, *args], input=stdin, capture_output=True, env={**env, **extra}, timeout=12)
    assert (r.returncode == 0) == ok and r.returncode >= 0, (args, r.returncode, r.stderr)
    return r


with TemporaryDirectory() as name:
    base = Path(name)
    home, work = base / "home", base / "work"
    home.mkdir()
    work.mkdir()
    env = dict(os.environ, SIGIL_HOME=str(home))
    lib = base / "parser.so"
    helper = base / "fault.c"
    helper.write_text(r"""
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
__attribute__((constructor)) static void check_process(void) {
    char *marker = getenv("SIGIL_TEST_GRAMMAR_MARK");
    if (marker) {
        FILE *f = fopen(marker, "a");
        if (f) { fprintf(f,"%d\n", getpid()); fclose(f); }
    }
    if (getenv("SIGIL_TEST_GRAMMAR_CRASH")) abort();
    if (getenv("SIGIL_TEST_GRAMMAR_HANG")) sleep(30);
}
""")
    sp.run(["cc", "-shared", "-fPIC", "-I", parser.parent, parser, helper, "-o", lib], check=True)
    query = base / "query.scm"
    query.write_text("(number) @number")
    args = ["--install-grammar", "sjson", "tree_sitter_json", lib, query]
    call(*args, ok=False)
    args.append("--allow-native")
    call(*args, ok=False, SIGIL_TEST_GRAMMAR_CRASH="1")
    call(*args, ok=False, SIGIL_TEST_GRAMMAR_HANG="1")
    query.write_text("(missing_node) @bad")
    call(*args, ok=False)
    query.write_text("(number) @number")
    call(*args)
    call(*args, ok=False)
    source = '{"λ":123}'
    r = call("--check-grammar", "sjson", stdin=source.encode())
    assert json.loads(r.stdout) == [[6, 9, "Number"]], r.stdout
    (home / "settings.toml").write_text('[keys]\n"Workspace trust"="F8"\n')
    sample, marker = work / "example.sjson", base / "pids"
    sample.write_text(source)
    with Window(binary, work, sample, dict(env, SIGIL_TEST_GRAMMAR_MARK=str(marker),
                                           SIGIL_TEST_GRAMMAR_CRASH="1")) as app:
        assert not marker.exists(), "Executed native parser before workspace trust"
        key("F8")
        app.click(383, 445)
        app.wait(lambda: marker.exists() and marker.stat().st_size, "Missing grammar invocation")
        assert all(int(pid) != app.proc.pid for pid in marker.read_text().splitlines())
        key("ctrl+End")
        key("space")
        key("ctrl+s")
        app.wait(lambda: sample.read_text() == source + " ", "Save failed after parser fault")
    (home / "grammars/sjson/highlights.scm").write_text("(string) @string")
    call("--check-grammar", "sjson", stdin=source.encode(), ok=False)
    call("--remove-grammar", "sjson", ok=False)
    call("--remove-grammar", "sjson", "--confirm")
    assert not (home / "grammars/sjson").exists()
    print("Grammar install, preflight, Unicode spans, consent, fault isolation, save and removal passed.")
