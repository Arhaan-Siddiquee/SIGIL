#!/usr/bin/env python3
"""Build packages on a native host. Requires Python >= 3.11. Never publishes."""
import argparse
import hashlib
import json
import os
import platform
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
APP = "sigil-editor"
PRODUCT = "SIGIL"
DIST = ROOT / "dist"
CACHE = ROOT / ".cache" / "packaging"
SVG = ROOT / "assets" / "sigil.svg"
REPO = "https://github.com/Arhaan-Siddiquee/SIGIL"
VERSION = tomllib.loads((ROOT / "crates/app/Cargo.toml").read_text())["package"]["version"]
SYSTEM = {"Darwin": "macos", "Linux": "linux", "Windows": "windows"}[platform.system()]
ARCH = {"amd64": "x86_64", "x86_64": "x86_64", "arm64": "aarch64", "aarch64": "aarch64"}[platform.machine().lower()]
STEM = f"{PRODUCT}-{VERSION}-{SYSTEM}-{ARCH}"


def run(*args, **kwargs):
    subprocess.run(args, check=True, **kwargs)


def output(*args, **kwargs):
    return subprocess.check_output(args, **kwargs).decode().strip()


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def put(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8", newline="\n")


def inventory(metadata, host, out):
    """Cargo dependency closure on this host, including build inputs but excluding dev edges."""
    packages = {p["id"]: p for p in metadata["packages"]}
    root = next(p["id"] for p in packages.values() if p["name"] == APP and not p["source"])
    graph = {}
    for node in metadata["resolve"]["nodes"]:
        graph[node["id"]] = {dep["pkg"] for dep in node["deps"]
                             if any(kind["kind"] != "dev" for kind in dep["dep_kinds"])}
    seen, queue = set(), [root]
    while queue:
        node = queue.pop()
        if node not in seen:
            seen.add(node)
            queue.extend(graph[node])
    checks = {(p["name"], p["version"]): p.get("checksum") for p in
              tomllib.loads((ROOT / "Cargo.lock").read_text())["package"]}
    refs = {ident: f"pkg:cargo/{packages[ident]['name']}@{packages[ident]['version']}" for ident in seen}

    def component(ident):
        package = packages[ident]
        name, version = package["name"], package["version"]
        value = {"type": "application" if ident == root else "library",
                 "name": name, "version": version, "bom-ref": refs[ident]}
        if package["source"]:
            value["purl"] = refs[ident]
        checksum = checks.get((name, version))
        if checksum:
            value["hashes"] = [{"alg": "SHA-256", "content": checksum}]
        license_name = package["license"] or ("MIT" if not package["source"] else "NOASSERTION")
        value["licenses"] = [{"license": {"name": license_name}}]
        return value

    keys = sorted(seen, key=lambda i: refs[i])
    sbom = {
        "bomFormat": "CycloneDX", "specVersion": "1.5", "version": 1,
        "metadata": {"component": component(root),
                     "properties": [{"name": "sigil:cargo-target", "value": host}]},
        "components": [component(i) for i in keys if i != root],
        "dependencies": [{"ref": refs[i], "dependsOn": sorted(refs[d] for d in graph[i])} for i in keys],
    }
    put(out / f"{STEM}.cdx.json", json.dumps(sbom, indent=2) + "\n")
    # Group identical license files, preserving all individual copyright notices.
    notices = ["SIGIL third-party Rust components", f"Target {host}",
               "Includes build-time dependencies. Each package remains under its stated terms.", ""]
    texts = {}
    for ident in keys:
        p = packages[ident]
        base = Path(p["manifest_path"]).parent
        local_patch = base.resolve().is_relative_to((ROOT / "vendor").resolve())
        if not p["source"] and not local_patch:
            continue
        label = f"{p['name']} {p['version']}"
        origin = (f"{REPO}/tree/v{VERSION}/vendor/{p['name']}" if local_patch else
                  f"https://crates.io/crates/{p['name']}/{p['version']}")
        notices.append(f"{label} | {p['license'] or 'see included license'} | "
                       f"{origin}")
        files = {x for x in base.iterdir() if x.name.upper().startswith(
            ("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT", "UNLICENSE"))}
        if p["license_file"]:
            files.add(Path(p["license_file"]))
        for file in sorted(files):
            if not file.is_file() or file.is_symlink() or not file.resolve().is_relative_to(base.resolve()):
                continue
            data = file.read_text(encoding="utf-8", errors="replace").strip()
            if data and "\0" not in data:
                texts.setdefault(data, []).append(f"{label} / {file.name}")
    for text, labels in texts.items():
        notices.extend(["", " · ".join(labels), "", text])
    put(out / f"{STEM}-NOTICES.txt", "\n".join(notices) + "\n")


def docs(directory, out):
    directory.mkdir(exist_ok=True, parents=True)
    shutil.copy2(ROOT / "LICENSE", directory / "LICENSE.txt")
    shutil.copy2(out / f"{STEM}-NOTICES.txt", directory / "THIRD-PARTY-NOTICES.txt")
    shutil.copy2(out / f"{STEM}.cdx.json", directory / "sigil.cdx.json")


def fetch(name, url, expected):
    CACHE.mkdir(parents=True, exist_ok=True)
    path = CACHE / name
    if not path.is_file() or digest(path) != expected:
        tmp = path.with_suffix(".part")
        run("curl", "--proto", "=https", "--proto-redir", "=https", "--fail", "--silent",
            "--show-error", "--location", "--retry", "3", "-o", tmp, url)
        if digest(tmp) != expected:
            raise SystemExit(f"SHA-256 mismatch for {name}")
        tmp.replace(path)
    return path


def desktop_files(dest, binary, out):
    files = {binary: dest / "usr/bin" / APP,
             HERE / f"{APP}.desktop": dest / "usr/share/applications" / f"{APP}.desktop",
             SVG: dest / "usr/share/icons/hicolor/scalable/apps" / f"{APP}.svg"}
    for source, target in files.items():
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, target)
        target.chmod(0o755 if source == binary else 0o644)
    docs(dest / "usr/share/doc" / APP, out)


def linux(binary, tmp, out):
    arch = {"x86_64": "amd64", "aarch64": "arm64"}[ARCH]
    # A Debian prerelease sorts before its final version.
    deb_version = VERSION.replace("-", "~", 1)
    debroot = tmp / "debian"
    desktop_files(debroot, binary, out)
    symbols = output("objdump", "-T", binary)
    glibc = max((tuple(map(int, v.split("."))) for v in re.findall(r"GLIBC_(\d+\.\d+(?:\.\d+)?)", symbols)))
    size = sum((p.stat().st_size + 1023) // 1024 for p in debroot.rglob("*") if p.is_file())
    put(debroot / "DEBIAN/control", f"""Package: {APP}
Version: {deb_version}
Architecture: {arch}
Maintainer: Arhaan Siddiquee <85843373+Arhaan-Siddiquee@users.noreply.github.com>
Section: editors
Priority: optional
Installed-Size: {size}
Homepage: {REPO}
Depends: libc6 (>= {'.'.join(map(str, glibc))}), libgcc-s1, libxkbcommon0, libwayland-client0 | libx11-6, libvulkan1 | libegl1
Recommends: fonts-dejavu-core, libxcursor1, libxrandr2, libx11-xcb1, libxkbcommon-x11-0
Suggests: git, python3, libwebkit2gtk-4.1-0
Description: SIGIL native code editor
 Native editor with local files and on-demand developer tools.
""")
    debroot.chmod(0o755)
    deb = out / f"{STEM}.deb"
    run("dpkg-deb", "--root-owner-group", "-Zxz", "-z4", "--build", debroot, deb)
    run("dpkg-deb", "--extract", deb, tmp / "installed")
    actual = output(tmp / "installed/usr/bin" / APP, "--version")
    if actual != f"{PRODUCT} {VERSION}":
        raise SystemExit(f"Unexpected DEB binary version {actual!r}")
    appdir = tmp / "SIGIL.AppDir"
    desktop_files(appdir, binary, out)
    shutil.copy2(HERE / f"{APP}.desktop", appdir / f"{APP}.desktop")
    shutil.copy2(SVG, appdir / f"{APP}.svg")
    (appdir / "AppRun").symlink_to(f"usr/bin/{APP}")
    (appdir / ".DirIcon").symlink_to(f"{APP}.svg")
    toolname = f"appimagetool-{ARCH}.AppImage"
    tool = fetch(toolname, f"https://github.com/AppImage/appimagetool/releases/download/1.9.1/{toolname}",
                 {"x86_64": "ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0",
                  "aarch64": "f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158"}[ARCH])
    runtime = fetch(f"runtime-{ARCH}", f"https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-{ARCH}",
                    {"x86_64": "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d",
                     "aarch64": "00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444"}[ARCH])
    tool.chmod(0o755)
    image = out / f"{STEM}.AppImage"
    run(tool, "--appimage-extract-and-run", "--no-appstream", "--runtime-file", runtime,
        appdir, image, cwd=tmp, env={**os.environ, "ARCH": ARCH, "VERSION": VERSION})
    image.chmod(0o755)
    if output(image, "--appimage-extract-and-run", "--version", cwd=tmp) != f"{PRODUCT} {VERSION}":
        raise SystemExit("AppImage could not start in extraction mode")
    if shutil.which("rpmbuild"):
        rpm = tmp / "rpm"
        for sub in ("BUILD", "BUILDROOT", "RPMS", "SOURCES", "SPECS", "SRPMS"):
            (rpm / sub).mkdir(parents=True)
        spec = rpm / "SPECS/sigil.spec"
        put(spec, f"""Name: {APP}
Version: {deb_version}
Release: 1
Summary: SIGIL native code editor
License: MIT
URL: {REPO}
%global debug_package %{{nil}}
%description
Native code editor with on-demand tools.
%install
mkdir -p "%{{buildroot}}"
cp -a "{debroot}/usr" "%{{buildroot}}/"
%files
/usr/bin/{APP}
/usr/share/applications/{APP}.desktop
/usr/share/icons/hicolor/scalable/apps/{APP}.svg
/usr/share/doc/{APP}
""")
        run("rpmbuild", "--define", f"_topdir {rpm}", "-bb", spec)
        built, = list((rpm / "RPMS").rglob("*.rpm"))
        run("rpm", "--checksig", "--nosignature", built)
        if f"/usr/bin/{APP}" not in output("rpm", "-qlp", built).splitlines():
            raise SystemExit("RPM does not contain the native editor")
        shutil.copy2(built, out / f"{STEM}.rpm")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--built", action="store_true", help="Use the freshly built native release binary")
    parser.add_argument("--out", default=DIST, type=Path)
    args = parser.parse_args()
    os.chdir(ROOT)
    if not args.built:
        run("cargo", "build", "--locked", "-p", APP, "--release")
    rustc = output("rustc", "-vV")
    host = next(line.split()[1] for line in rustc.splitlines() if line.startswith("host:"))
    if not host.startswith(ARCH + "-"):
        raise SystemExit(f"Use a native host for {host}")
    metadata = json.loads(output("cargo", "metadata", "--format-version=1", "--locked", "--filter-platform", host))
    binary = Path(metadata["target_directory"]) / "release" / (APP + (".exe" if SYSTEM == "windows" else ""))
    if not binary.is_file():
        raise SystemExit(f"Missing {binary}. Build the application first.")
    args.out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="sigil-build-") as temp:
        tmp = Path(temp).resolve()
        out = tmp / "packages"
        out.mkdir()
        inventory(metadata, host, out)
        if SYSTEM == "linux":
            linux(binary, tmp, out)
        elif SYSTEM == "windows":
            windows(binary, tmp, out)
        else:
            macos(binary, tmp, out)
        checks = "".join(f"{digest(f)}  {f.name}\n" for f in sorted(out.iterdir()))
        put(out / f"{STEM}-SHA256SUMS.txt", checks)
        for file in sorted(out.iterdir()):
            target = args.out / file.name
            shutil.copy2(file, target)
            if digest(file) != digest(target):
                raise SystemExit(f"Copy verification failed: {target.name}")
            print(target)



def windows(binary, tmp, out):
    stage = tmp / "SIGIL"
    docs(stage, out)
    exe = stage / binary.name
    shutil.copy2(binary, exe)
    shutil.copy2(SVG, stage / "sigil.svg")
    # ImageMagick renders the project's own vector artwork for Windows shell icons.
    run("magick", "-background", "none", SVG, "-define", "icon:auto-resize=256,128,64,48,32,16", stage / "sigil.ico")
    win_cert = os.environ.get("SIGIL_WINDOWS_CERT_SHA1")

    def sign(path):
        if win_cert:
            args = ["signtool.exe", "sign", "/sha1", win_cert, "/fd", "SHA256"]
            if timestamp := os.environ.get("SIGIL_TIMESTAMP_URL"):
                args.extend(["/tr", timestamp, "/td", "SHA256"])
            run(*args, path)
            run("signtool.exe", "verify", "/pa", path)

    sign(exe)
    with zipfile.ZipFile(out / f"{STEM}-portable.zip", "w", zipfile.ZIP_DEFLATED, compresslevel=7) as z:
        for f in sorted(stage.iterdir()):
            z.write(f, f"SIGIL/{f.name}")
        z.writestr("SIGIL/Portable.cmd", '@echo off\r\nsetlocal\r\nset "SIGIL_HOME=%~dp0UserData"\r\n'
                                         'start "" "%~dp0sigil-editor.exe" %*\r\n')
    script = tmp / "sigil.iss"
    shutil.copy2(HERE / script.name, script)
    exts = "txt md rs go py c h cpp hpp js ts tsx jsx css html json toml yaml java kt swift sh".split()
    put(tmp / "associations.iss", "".join(
        f'Root: HKCU; Subkey: "Software\\Classes\\.{ext}\\OpenWithProgids"; ValueName: "SIGIL.Source"; '
        'ValueType: string; ValueData: ""; Flags: uninsdeletevalue; Tasks: associate\n' for ext in exts))
    iscc = shutil.which("ISCC.exe") or Path(os.environ["ProgramFiles(x86)"]) / "Inno Setup 6/ISCC.exe"
    numeric = ".".join((VERSION.split("-")[0], "0"))
    arch = "arm64" if ARCH == "aarch64" else "x64compatible"
    run(iscc, "/Qp", f"/DSigilVersion={VERSION}", f"/DNumericVersion={numeric}",
        f"/DSigilArchitecture={arch}", f"/DStage={stage}", f"/DDestination={out}",
        f"/DPackageName={STEM}-setup", script)
    installer = out / f"{STEM}-setup.exe"
    if not installer.is_file():
        raise SystemExit("Inno Setup did not emit the installer")
    sign(installer)


def macos(binary, tmp, out):
    stage = tmp / "image"
    app = stage / "SIGIL.app"
    executable = app / "Contents/MacOS" / APP
    resources = app / "Contents/Resources"
    docs(resources, out)
    executable.parent.mkdir(parents=True)
    shutil.copy2(binary, executable)
    iconset = tmp / "SIGIL.iconset"
    iconset.mkdir()
    for size in (16, 32, 128, 256, 512):
        for scale in (1, 2):
            name = f"icon_{size}x{size}" + ("@2x" if scale == 2 else "") + ".png"
            run("rsvg-convert", "-w", str(size * scale), "-o", iconset / name, SVG)
    run("iconutil", "--convert", "icns", iconset, "-o", resources / "SIGIL.icns")
    version = VERSION.split("-")[0]
    info = {
        "CFBundleName": PRODUCT, "CFBundleIdentifier": "io.github.arhaan-siddiquee.sigil",
        "CFBundleExecutable": APP, "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": version, "CFBundleVersion": version,
        "CFBundleIconFile": "SIGIL.icns", "NSHighResolutionCapable": True,
        "LSApplicationCategoryType": "public.app-category.developer-tools",
    }
    (app / "Contents/Info.plist").write_bytes(plistlib.dumps(info))
    signing = os.environ.get("SIGIL_MAC_SIGN_IDENTITY")
    profile = os.environ.get("SIGIL_MAC_NOTARY_PROFILE")
    if profile and not signing:
        raise SystemExit("A Developer ID identity is required for notarization")
    if signing:
        run("codesign", "--force", "--sign", signing, "--options", "runtime", "--timestamp", app)
    else:
        run("codesign", "--force", "--sign", "-", app)
    run("codesign", "--verify", "--strict", app)
    run(executable, "--version")
    (stage / "Applications").symlink_to("/Applications", target_is_directory=True)
    dmg = out / f"{STEM}.dmg"
    run("hdiutil", "create", "-volname", PRODUCT, "-srcfolder", stage, "-format", "UDZO", dmg)
    if signing:
        run("codesign", "--sign", signing, "--timestamp", dmg)
    if profile:
        run("xcrun", "notarytool", "submit", dmg, "--keychain-profile", profile, "--wait")
        run("xcrun", "stapler", "staple", dmg)
        run("xcrun", "stapler", "validate", dmg)
    run("hdiutil", "verify", dmg)


if __name__ == "__main__":
    main()
