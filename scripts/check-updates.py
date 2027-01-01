"""Sign a copy of a built package with an ephemeral test identity and test the shipping CLI."""
from pathlib import Path
import hashlib
import json
import os
import shutil
import subprocess as sp
import sys
from tempfile import TemporaryDirectory

binary = Path(sys.argv[1]).resolve()
source = Path(sys.argv[2]).resolve()


def run(*args, ok=True):
    child = sp.run(args, env=dict(os.environ, SIGIL_HOME=str(home)), capture_output=True, timeout=30)
    assert (child.returncode == 0) == ok and child.returncode >= 0, (args, child.stderr.decode())
    return child.stdout.decode()


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


with TemporaryDirectory() as tmp:
    base = Path(tmp)
    home, feed = base / "local profile", base / "local feed"
    home.mkdir()
    feed.mkdir()
    image, = source.glob("*.AppImage")
    pkg = feed / image.name
    checks = image.stem + "-SHA256SUMS.txt"
    shutil.copyfile(image, pkg)
    shutil.copyfile(source / checks, feed / checks)
    key = base / "ephemeral"
    run(binary, "--check-update", ok=False)
    run("openssl", "genpkey", "-algorithm", "ed25519", "-out", key)
    report = run(sys.executable, "packaging/sign-update.py", feed, "--key", key)
    pub, = [line for line in report.splitlines() if line.startswith("public_key")]
    profile = home / "updates.toml"
    settings = pub + "\nsource = " + json.dumps(str(feed)) + "\n"
    profile.write_text(settings)
    if "-dev." in image.name:
        run(binary, "--check-update", ok=False)
    profile.write_text(settings + "previews = true\n")
    manifest = feed / "sigil-update-v1.txt"
    envelope = manifest.read_bytes()
    manifest.write_bytes(envelope + b" ")
    run(binary, "--check-update", ok=False)
    manifest.write_bytes(envelope)
    run(binary, "--check-update")
    assert not (home / "downloads").exists()
    with pkg.open("r+b") as f:
        b = f.read(1)
        f.seek(0)
        f.write(bytes([b[0] ^ 1]))
    run(binary, "--stage-update", ok=False)
    assert not list((home / "downloads").iterdir())
    shutil.copyfile(image, pkg)
    dest = home / "downloads" / pkg.name
    if "--gui" in sys.argv[3:]:
        from sigil_x11 import Window, key as press
        (home / "settings.toml").write_text('[keys]\n"Updates"="F4"\n')
        workspace = base / "workspace"
        workspace.mkdir()
        sample = workspace / "sample.rs"
        sample.write_text("fn main() {}")
        with Window(binary, workspace, sample, dict(os.environ, SIGIL_HOME=str(home))) as app:
            press("F4")
            app.click(291, 286)
            assert not dest.exists(), "Checking must not copy the package"
            app.click(305, 407)
            app.wait(dest.exists, "Signed update could not be staged through the desktop panel")
            assert digest(dest) == digest(image)
            print("Desktop check and separate staging action passed.")
    run(binary, "--stage-update")
    assert digest(dest) == digest(image)
    extracted = base / "unpacked"
    extracted.mkdir()
    sp.run([dest, "--appimage-extract"], cwd=extracted, stdout=sp.DEVNULL, check=True, timeout=30)
    app = extracted / "squashfs-root/usr/bin/sigil-editor"
    assert digest(app) == digest(binary)
    assert sp.check_output([app, "--version"]) == sp.check_output([binary, "--version"])
    print("Isolated publisher key, channel policy, tampered signature and package rejection, staged binary and launch passed.")
