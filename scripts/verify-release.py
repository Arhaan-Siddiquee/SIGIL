"""Pin a public release for the website after checking every asset over HTTPS."""
import argparse
import hashlib
import json
import re
import subprocess as sp
import tempfile
import zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("tag")
parser.add_argument("--out", type=Path, default=Path("dist/public"))
parser.add_argument("--pin", action="store_true")
parser.add_argument("--github-cli", action="store_true",
                    help="Use the GitHub CLI for release metadata only. All assets still download anonymously.")
parser.add_argument("--reuse", action="store_true",
                    help="Recheck an existing download against the public API before reusing it")
args = parser.parse_args()
if not re.fullmatch(r"v\d+\.\d+\.\d+(?:-[a-z0-9.-]+)?", args.tag):
    raise SystemExit("Invalid version")
repo = "Arhaan-Siddiquee/SIGIL"
base = f"https://github.com/{repo}/releases/"
args.out.mkdir(parents=True, exist_ok=True)


def fetch(url, path):
    sp.run(["curl", "--fail", "--show-error", "--silent", "--location",
            "--proto", "=https", "--proto-redir", "=https", "--retry", "3",
            "--connect-timeout", "15", "--max-time", "150", url, "-o", path], check=True)


def checksum(path):
    with path.open("rb") as handle:
        return hashlib.file_digest(handle, "sha256").hexdigest()


def verify(item):
    name = item["name"]
    if (not re.fullmatch(r"SIGIL-[a-zA-Z0-9._-]+", name)
            or not name.startswith(f"SIGIL-{args.tag[1:]}-")
            or item["browser_download_url"] != base + "download/" + args.tag + "/" + name
            or item["state"] != "uploaded" or item["size"] <= 0):
        raise ValueError(f"Invalid release asset {name}")
    target = args.out / name
    with tempfile.TemporaryDirectory(dir=args.out) as tmp:
        cached = (args.reuse and not target.is_symlink() and target.is_file()
                  and target.stat().st_size == item["size"]
                  and "sha256:" + checksum(target) == item["digest"])
        path = target if cached else Path(tmp) / name
        if not cached:
            fetch(item["browser_download_url"], path)
        actual = checksum(path)
        if path.stat().st_size != item["size"] or item["digest"] != "sha256:" + actual:
            raise ValueError(f"Incorrect size or digest for {name}")
        if name.endswith(".zip"):
            with zipfile.ZipFile(path) as archive:
                if archive.testzip() or not {"SIGIL/sigil-editor.exe", "SIGIL/Portable.cmd"} <= set(archive.namelist()):
                    raise ValueError("Portable ZIP failed integrity checks")
        if not cached:
            path.replace(target)
    print("Verified", name, actual, flush=True)
    return name, actual


def check_inventory(prefix):
    inventory = json.loads((args.out / (prefix + ".cdx.json")).read_bytes())
    notices = (args.out / (prefix + "-NOTICES.txt")).read_text(encoding="utf-8")
    root = inventory['metadata']['component']
    if (inventory['bomFormat'] != 'CycloneDX' or root['name'] != 'sigil-editor'
            or root['version'] != args.tag[1:]):
        raise ValueError(f"Unexpected inventory identity for {prefix}")
    properties = {p['name']: p['value'] for p in inventory['metadata']['properties']}
    platform, architecture = prefix.rsplit('-', 2)[-2:]
    token = {'macos': 'darwin', 'linux': 'linux', 'windows': 'windows'}[platform]
    target = properties['sigil:cargo-target']
    if not target.startswith(architecture + '-') or token not in target.split('-'):
        raise ValueError(f"Wrong target {target} for {prefix}")
    ids = {root['bom-ref']}
    for component in inventory['components']:
        key = component['bom-ref']
        name = component['name']
        version = component['version']
        if key in ids:
            raise ValueError(f"Repeated component {key}")
        ids.add(key)
        if not component.get('licenses') or any(
                entry['license']['name'] in ('', 'NOASSERTION') for entry in component['licenses']):
            raise ValueError(f"Missing license for {key}")
        if not name.startswith('editor-') and f"{name} {version} | " not in notices:
            raise ValueError(f"Missing third-party notice for {key}")
        if 'purl' in component and not any(
                h['alg'] == 'SHA-256' and re.fullmatch(r'[a-f0-9]{64}', h['content'])
                for h in component.get('hashes', [])):
            raise ValueError(f"Missing registry digest for {key}")
    edges = inventory['dependencies']
    if ({d['ref'] for d in edges} != ids or len(edges) != len(ids)
            or any(set(d['dependsOn']) - ids for d in edges)):
        raise ValueError(f"Inconsistent dependency graph for {prefix}")
    print(f"Verified {target} inventory and notices for {len(ids)-1} Cargo components.")


with tempfile.TemporaryDirectory() as temp:
    record = Path(temp) / "release.json"
    if args.github_cli:
        with record.open("wb") as target:
            sp.run(["gh", "api", "--hostname", "github.com", f"repos/{repo}/releases/tags/{args.tag}"],
                   stdout=target, check=True, timeout=60)
    else:
        fetch(f"https://api.github.com/repos/{repo}/releases/tags/{args.tag}", record)
    release = json.loads(record.read_bytes())
if (release["tag_name"] != args.tag or release["draft"] or not release["assets"]
        or release["html_url"] != base + "tag/" + args.tag):
    raise SystemExit("Release identity mismatch")
with ThreadPoolExecutor(max_workers=4) as pool:
    files = dict(pool.map(verify, release["assets"]))
manifests = [f for f in files if f.endswith("-SHA256SUMS.txt")]
listed = {}
for manifest in manifests:
    prefix = manifest.removesuffix("-SHA256SUMS.txt")
    for line in (args.out / manifest).read_text().splitlines():
        digest, name = line.split("  ", 1)
        if not name.startswith((prefix + ".", prefix + "-")) or name in listed:
            raise SystemExit("Invalid manifest entry")
        listed[name] = digest
if not manifests or listed != {k: v for k, v in files.items() if k not in manifests}:
    raise SystemExit("Release checksums and public assets differ")
for manifest in manifests:
    check_inventory(manifest.removesuffix("-SHA256SUMS.txt"))
if args.pin:
    pin = {k: release[k] for k in ("tag_name", "html_url", "prerelease", "published_at")}
    pin["assets"] = [{k: a[k] for k in ("name", "size", "digest", "browser_download_url")}
                     for a in release["assets"] if not a["name"].endswith((".txt", ".json"))]
    Path("website/releases.js").write_text("window.sigilRelease = " + json.dumps(pin, indent=2) + ";\n")
print(f"{len(files)} public assets verified against the API and {len(manifests)} platform manifests.")
