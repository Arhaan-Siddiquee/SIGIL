"""Create one detached, offline-signed SIGIL update envelope from verified release packages."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory
import time
import tomllib

root = Path(__file__).resolve().parents[1]
version = tomllib.loads((root / "crates/app/Cargo.toml").read_text())["package"]["version"]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("directory", type=Path, help="Directory containing verified release installers")
parser.add_argument("--key", type=Path, required=True, help="Owner-managed Ed25519 PEM outside the source tree")
parser.add_argument("--days", type=int, choices=range(1, 91), default=30, metavar="1..90")
args = parser.parse_args()
out = args.directory.resolve()
key = args.key.resolve(strict=True)
if key.is_relative_to(root) or key.is_relative_to(out) or not key.is_file():
    raise SystemExit("Keep signing material outside the repository and distribution directory.")


def openssl(*flags):
    return subprocess.check_output(["openssl", *flags], timeout=90)


der = openssl("pkey", "-in", key, "-pubout", "-outform", "DER")
if len(der) != 44 or not der.startswith(bytes.fromhex("302a300506032b6570032100")):
    raise SystemExit("Expected an Ed25519 private key.")
files = []
pattern = re.compile(r"SIGIL-" + re.escape(version) +
                     r"-(?:linux-(?:x86_64|aarch64)\.AppImage|macos-(?:x86_64|aarch64)\.dmg|windows-(?:x86_64|aarch64)-setup\.exe)")
for p in sorted(out.iterdir()):
    if not pattern.fullmatch(p.name):
        continue
    if p.is_symlink() or not p.is_file() or not 0 < p.stat().st_size <= 512 * 1024 ** 2:
        raise SystemExit(f"Invalid package {p.name}")
    with p.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    checks = p.name.split("-setup.exe")[0] if p.name.endswith("-setup.exe") else p.stem
    sums = out / (checks + "-SHA256SUMS.txt")
    if sums.is_symlink() or f"{digest}  {p.name}" not in sums.read_text().splitlines():
        raise SystemExit(f"Checksum verification failed for {p.name}")
    files.append({"file": p.name, "bytes": p.stat().st_size, "sha256": digest})
if not files:
    raise SystemExit(f"No matching {version} packages in the distribution directory.")
now = int(time.time())
payload = json.dumps({"schema": 1, "product": "SIGIL", "version": version, "created": now,
                      "expires": now + 86400 * args.days, "packages": files},
                     separators=(",", ":"), sort_keys=True).encode()
with TemporaryDirectory() as temp:
    data = Path(temp) / "manifest.json"
    data.write_bytes(payload)
    sig = openssl("pkeyutl", "-sign", "-rawin", "-inkey", key, "-in", data)
    if len(sig) != 64:
        raise SystemExit("Unexpected signature length")
    with (out / "sigil-update-v1.txt").open("xb") as dest:
        dest.write(sig.hex().encode() + b"\n" + payload)
print(f"Signed {len(files)} package(s) for {version}.")
print(f'public_key = "{der[-32:].hex()}"')
