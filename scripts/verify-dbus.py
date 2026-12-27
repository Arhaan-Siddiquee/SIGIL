"""Check the Linux compatibility backport and audit its registry origin too.

Run after cargo audit. cargo-audit omits local path dependencies, so additionally
audit the exact upstream identity against the same database. Never exclude zbus
globally. Any new advisory, unexpected dependency, file change or tool error fails.
"""
from pathlib import Path
from tempfile import TemporaryDirectory
import argparse
import hashlib
import json
import subprocess
import tarfile
import tomllib


VERSION = '5.19.0'
LOCAL = VERSION + '+sigil.1'
SHA = '5db4be7c075cb421e4b7ee645541604239bd243ba7c357511f4ff3a74b555907'
ARCHIVE = 'zbus-' + VERSION
REMEDIATED = 'RUSTSEC-2026-0724'
ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / 'vendor' / 'zbus'
args = argparse.ArgumentParser(description=__doc__)
args.add_argument('--archive', type=Path)
args.add_argument('--db', type=Path)
args = args.parse_args()


def require(ok, reason):
    if not ok:
        raise SystemExit(reason)


def contents(root):
    files = {}
    for p in root.rglob('*'):
        require(not p.is_symlink(), f'Unexpected symlink {p}')
        if p.is_file():
            files[p.relative_to(root)] = hashlib.sha256(p.read_bytes()).hexdigest()
    return files


with TemporaryDirectory() as folder:
    tmp = Path(folder)
    source = args.archive or tmp / 'source.crate'
    if not args.archive:
        subprocess.run(['curl', '--fail', '--silent', '--show-error', '--proto', '=https',
                        '--retry', '3', '-o', source,
                        f'https://static.crates.io/crates/zbus/{ARCHIVE}.crate'], check=True)
    require(hashlib.sha256(source.read_bytes()).hexdigest() == SHA, 'Upstream archive changed')
    with tarfile.open(source) as archive:
        members = [entry for entry in archive if entry.isfile() and
                   (entry.name.startswith(ARCHIVE + '/src/') or entry.name in
                    {ARCHIVE + '/' + n for n in ('Cargo.toml', 'LICENSE', 'README.md')})]
        archive.extractall(tmp, members=members, filter='data')
    original = tmp / ARCHIVE
    subprocess.run(['patch', '--batch', '--fuzz=0', '-p1', '-i', ROOT / 'vendor/zbus.patch'],
                   cwd=original, check=True)
    require(contents(original) == contents(SRC), 'Vendored code differs from reviewed patch')
    lock = (ROOT / 'Cargo.lock').read_text()
    entries = [p for p in tomllib.loads(lock)['package'] if p['name'] == 'zbus']
    require(len(entries) == 1 and entries[0]['version'] == LOCAL and 'source' not in entries[0],
            'Expected the reviewed local zbus dependency exclusively')
    prefix = 'name = "zbus"\nversion = '
    original_identity = (prefix + f'"{VERSION}"\n'
                         'source = "registry+https://github.com/rust-lang/crates.io-index"\n'
                         f'checksum = "{SHA}"')
    source_lock = tmp / 'Cargo.lock'
    require(lock.count(prefix + f'"{LOCAL}"') == 1, 'Unexpected lock format')
    source_lock.write_text(lock.replace(prefix + f'"{LOCAL}"', original_identity))
    command = ['cargo', 'audit', '--no-fetch', '--file', source_lock, '--json']
    if args.db:
        command.extend(['--db', args.db])
    report = subprocess.run(command, capture_output=True, text=True)
    require(report.returncode in (0, 1) and report.stdout, report.stderr or 'Audit failed')
    findings = json.loads(report.stdout)['vulnerabilities']['list']
    for finding in findings:
        package = finding['package']
        advisory = finding['advisory']['id']
        print(package['name'], package['version'], advisory, finding['advisory']['title'])
        require((package['name'], package['version'], advisory) == ('zbus', VERSION, REMEDIATED),
                'Unaddressed upstream vulnerability')
    require(report.returncode == int(bool(findings)), 'Unexpected audit exit status')
    print('Verified upstream SHA-256, exact source delta and advisory coverage. '
          'Native Linux tests separately exercise both protocol changes.')
