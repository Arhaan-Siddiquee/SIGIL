# Native release builds

Use Python 3.11+ and stable Rust from a host matching the target. Run `python3 packaging/release.py` from the workspace, or add `--built` only after a fresh locked release build. The staging directory is temporary. Outputs in `dist/` include packages, per-host checksums, Cargo notices and a CycloneDX 1.5 inventory. The inventory includes target-filtered Rust build inputs. It does not inventory host libraries or external SDKs.

- Linux requires curl, dpkg-deb, objdump and desktop-file-utils. The first AppImage build downloads appimagetool 1.9.1 and the Type 2 runtime dated 20251108 from upstream and checks pinned SHA-256 values. RPM builds run when rpmbuild is available. Check the required glibc version with `dpkg-deb -f dist/*.deb Depends`. The AppImage also uses host glibc. Use `--appimage-extract-and-run` if FUSE is unavailable.
- Windows uses Inno Setup 6. The per-user installer offers PATH and context menu integration without overwriting default file associations. Extract the portable ZIP to a writable directory and run Portable.cmd to store configuration alongside the program. For authorized signing, install signtool, provide a certificate in the Windows store and set SIGIL_WINDOWS_CERT_SHA1. SIGIL_TIMESTAMP_URL is optional.
- macOS uses codesign and hdiutil. Default bundles are ad hoc signed and unnotarized. Set SIGIL_MAC_SIGN_IDENTITY for Developer ID signing. Only set SIGIL_MAC_NOTARY_PROFILE when authorized to upload the DMG through a configured notarytool keychain profile.

The platform icons in `assets/` are generated from `sigil.svg`. Regenerate them after artwork changes with Inkscape, Pillow and `python3 packaging/icons.py`. The script decodes each generated image to check the result. Native packaging does not require either graphics tool.

The native workflow uploads short-lived build artifacts. Only the owner on main may request a prerelease. Use a manual dispatch with the exact version tag and the prerelease checkbox. Only successful native jobs upload packages. A failed audit prevents publication. Existing releases are never overwritten. Verify GitHub runner availability, storage quotas and license notices before distributing.

After publishing, use `python3 scripts/verify-release.py vX.Y.Z --pin` with the exact release tag to download and check each public asset. Add `--reuse` to revalidate cached downloads instead of fetching matching bytes again. Review and commit the generated `website/releases.js` manifest. The published downloads workflow checks the manifest, starts the DEB in a Wayland session, exercises editing and sparse-file navigation on X11, and checks the RPM in a disposable Fedora container. A failed check requires investigation before advertising support.

The checksums detect accidental corruption. They are not signed update manifests. No automatic update or rollback mechanism is implied.
