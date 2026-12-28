# Verified checkpoints

The project is under development. Source for each acceptance item lives in [state.json](state.json). Regenerate [FEATURE_MATRIX.md](FEATURE_MATRIX.md) with `python3 scripts/matrix.py`.

## 2026-12-27 · Desktop and services

- GitHub b9a8d25 applied MIT. 837feec integrated the Rust workspace, wgpu window, editor, protocols, workbench, notebooks and agent support. df42e23 added native packaging. cf90ddd integrated service extensions and fixed platform-specific tests. 9a05b23 upgraded SQLite and added an installed Windows window check.
- The isolated GPUI harness passed cargo check. The wgpu release rendered in Linux X11. Core tests cover Unicode, differential edits, multi-cursor transactions, branching history, large-file streaming, stale edits, partial write rollback, forty-file replacement and undo.
- Local fmt, strict all-target Clippy, locked release and 67 default tests passed. The default suite omits 13 external tests. Individual external cases are recorded separately in [language](crates/language), [workbench](crates/workbench), [agent](crates/agent) and [service](crates/services) notes.
- Explicit service checks included a real vi PTY session, Git stage and commit, local PostgreSQL, Python debugpy, a BSP test peer invoking rustc, MCP filesystem and a local WebKitGTK preview. Model protocols used loopback fixtures only. Native LLDB could not launch under the host's ptrace restriction.

## 2026-12-27 · Distribution

- The first audit including bundled SQLite failed. The next policy job passed with rusqlite 0.44 and libsqlite3-sys 0.41. Check [run 52053289424](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52053289424) for platform gates.
- Ubuntu x64 CI generated DEB, AppImage and RPM, checked the AppImage version and RPM contents, installed the DEB, saw the X11 window and removed the package. The extracted local DEB passed real file edit, undo, save, forced exit and recovery. The local extracted AppImage passed these actions under the Linux network guard. The smoke script now waits for file evidence after an initial timing failure under load.
- The [production site](https://sigil-editor.vercel.app/) returned HTTP 200. Browser tests exercised screenshot changes, theme switching, platform selectors and the guide at widths 320, 390, 768 and 1440. Initial tests with the public API disabled verified the empty download state.

## Public prerelease

- The Windows x64 job installed SIGIL, compared the installed and portable executables to the build, launched the installed program and uninstalled it. The runner used Windows Server 2025. The macOS job was cancelled, skipping the initial publication.
- GitHub 4e1afbe triggered [promotion 52083205594](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52083205594) for the two successful native jobs. The workflow checked source SHA, job identities, native archive digests and package manifests. The [public prerelease](https://github.com/Arhaan-Siddiquee/SIGIL/releases/tag/v0.1.0-dev.1) targets 9a05b23.
- All 11 public assets were downloaded independently and matched the API digest and both package manifests. The public DEB passed guarded offline edits and crash recovery. The AppImage passed the same desktop workflow in extraction mode. The first recovery retry timed out under load. The harness now waits for the restored session before saving.
- A real browser downloaded the Windows installer via [the site](https://sigil-editor.vercel.app/#download) and matched its SHA-256. With release API requests disabled, the fallback manifest showed five correct package links on all four layouts. The site and desktop are independent.
- C and Rust fixtures compiled and executed, and LLDB-DAP completed initialization. Breakpoints remain blocked on the local container. The macOS 15 Apple Silicon job in [52083205535](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52083205535) verified the ad hoc signature, checked and mounted the DMG and ran SIGIL --version.

## Three native downloads and toolchains

- [Apple Silicon promotion](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52084283079) checked that 4e1afbe differed from 9a05b23 only in the release workflow. The ad hoc signed DMG, notices, checksum manifest and SBOM were attached to the existing prerelease. All 15 public files passed digest verification. A second live browser run exercised all six links, four viewport sizes and an actual Windows installer download. The extracted RPM executable passed the X11 workflow. Its code and data sections matched the DEB despite packaging differences. Installation on an RPM distribution remains unverified.
- [Installed toolchain checks](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52084606361) exercised SIGIL task planning and execution for CMake, CTest, Ninja, Make, Node, npm, Bash, Python and Go. LLDB stopped, inspected and stepped both Rust and C programs. The Android pack built a debug APK and AAB for a small Java project using preinstalled SDK 35. No emulator, connected device or release signing check ran.
- All 12 individually requested external cases passed on the local rerun after installing the CLI programs. These include ten language and protocol cases, interactive vi and MCP filesystem. Native LLDB launch required the separate hosted runner. See BENCHMARKS.md for the actual input sampling results.

## Saved undo and installer checks

- The previous [native run](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52084606291) passed policy and all three desktop jobs at cb8fd3f. Local dev.2 passed formatting, strict Clippy, 69 default tests and a locked release build. The Linux default suite skips 17 tests that need installed external tools.
- A real X11 session saved a change, closed via WM_DELETE, started a new process and undid the saved edit. A separate process recovered an unsaved change after a forced exit using the new keyboard picker. Tests cover stale, corrupt and oversized history. Settings default to keeping no saved undo journal.
- Windows shell checks now inspect per-user PATH, shortcuts, file and folder commands and Open With registration after setup and removal. The macOS smoke test now opens a Swift source file using the executable in the mounted image.

## Public 0.1.0-dev.2 and compatibility maintenance

- [Release gate 52086257157](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52086257157) published source 80e17af. Windows Server 2025 checked the installed window and source argument, shell registrations, PATH, Start and uninstall. The mounted ad hoc Mac bundle opened a Swift file. Linux installed and removed the package, recovered from a forced exit and preserved opt-in undo across a clean restart.
- b97a90d added a direct Windows x64 download and local package verification. ca14089 pinned the six verified packages. A real browser retrieved the installer from production. The local file checker accepted it and rejected damaged and truncated files without network requests. All four widths passed with the GitHub API unavailable.
- [Published package checks](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52128144460) downloaded 15 files, verified three manifests, installed the DEB, observed a submitted Wayland buffer, exercised X11 and verified RPM installation and removal on Fedora 44. Linux desktop tests exercised the DEB, extracted AppImage and RPM payload under network instrumentation. A previous dev.1 run produced an extra letter under concurrent input load. An isolated repeat and the dev.2 checks passed. Retest under load.
- [Installed toolchains](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52084606361) completed after retrying the cancelled Mac job. Xcode 16.4 built and tested a Swift package and compiled the library for an iPhone simulator.
- A subsequent policy run reported RUSTSEC-2026-0724 for zbus. Linux dev.3 keeps AccessKit and includes a verified compatibility patch. Local Clippy and 71 workspace tests passed, with 17 external tests excluded by default. The original registry finding remains visible in the separate provenance check. See [source and audit details](vendor/README.md).

## 2026-12-28 · Public dev.3 checks

- [Release 52129719168](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52129719168) published 8e2076a. afdaae8 restored manual-only publishing. The [native rerun](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52132093655) passed policy and all three builds. Local Linux passed formatting, strict Clippy, 71 default tests and a locked release build. Seventeen installed-tool cases are outside the default suite.
- [Public downloads 52132164630](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52132164630) verified 15 files, three manifests and platform inventories. Windows Server 2025 installed and removed the package. Installed and portable launches opened independent profiles and passed replace, save, undo and resave. Ubuntu submitted a Wayland buffer and passed the X11 suite. Fedora 44 installed, verified and removed the RPM.
- A local recovery test timed out during concurrent browser testing. An isolated rerun and the downloaded DEB, AppImage and RPM payloads passed offline edits, forced termination, recovery and resave. No non-loopback connect, sendto or sendmsg calls were observed by the guard. The DEB opened the sparse 3 GiB fixture at a peak 94,296 KiB RSS locally and 167,552 KiB on Actions. See [measurements](BENCHMARKS.md).
- [Toolchain run 52132093745](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52132093745) exercised a real Android 34 emulator, JVM and instrumentation tests and SwiftUI on iOS 26.2 Simulator. The test harness created the Android AVD and started the emulator. SIGIL listed devices, installed the APK, launched the activity, ran instrumentation and shut the emulator down. The harness verified rendered text and Logcat. On macOS, pack commands built, installed and launched the iOS app. Its onAppear handler wrote a verified marker.
- At 627aa69 the [public site](https://sigil-editor.vercel.app/#download) serves all six dev.3 packages. Chromium 141 downloaded the actual Windows setup and verified the digest. A changed byte and a truncated file were rejected locally. Tests at 320, 390, 768 and 1440 pixels exercised keyboard navigation, four desktop captures and the guide with GitHub API calls blocked. The cached manifest matched production byte for byte.

## 2026-12-28 · Pane layout qualification

- The dev.4 candidate adds nested, resizable panes, focus mode, keyboard pane navigation, saved layouts and pins. The file-backed startup limit remains 16. Each tab appears in at most one pane. Untitled content stays in recovery.
- The first X11 run found a shifted backslash event reported as a pipe. The corrected shortcut passed on a fresh run. The test opened three files, resized a divider, focused and edited each buffer, confirmed independent disk contents, switched panes by mouse and keyboard, restored the layout, closed a pane without closing its file, and reopened after removing a file from the temporary fixture. Local formatting, strict Clippy, 75 default tests and a locked release build passed. Seventeen installed-tool tests were excluded by default.
- The additional ARM Linux, Intel Mac and ARM Windows jobs need individual confirmation. The candidate has a one-time release gate restricted to the owner, branch, version, successful policy and all requested platforms.

## 2026-12-28 · Local inference and packaging

- A local llama.cpp session on X11 produced two changes through the agent panel. The automated test verified the originals before approval, edited one proposal, saved both source files, undid the grouped write and checked opt-in history remained off. The test is reproducible using [the agent guide](crates/agent/README.md).
- In [run 52166450213](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52166450213), policy and both Linux architectures passed. The Windows ARM64 compiler and tests succeeded, then ImageMagick failed to render the installer icon. Intel macOS waited on a Homebrew tool installation. The corrected packaging uses the same original artwork rendered ahead of time. Regeneration produced byte-identical icons and every image decoded. Rerun the full six-target gate before publishing.

## 2026-12-28 · Public dev.4

- [Native qualification](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52168023602) passed policy, Windows and Linux x64 and ARM64, and Intel Mac on 5818d5c. GitHub cancelled the unassigned Apple Silicon job and [second runner image](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52243297387). The site explicitly retains the tested dev.3 DMG for that CPU.
- GitHub denied creating an older tag in 52243777311. [Promotion](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52243982805) checked that only the workflow changed since qualification, validated five successful jobs and their archive digests, published 11 packages and verified all 26 assets. The [live site](https://sigil-editor.vercel.app/#download) served the pinned inventory at four widths without the discovery API. The Windows x64 setup download matched SHA-256. Damaged and truncated copies failed local verification.
- [Public install checks](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52244914795) passed both Ubuntu targets and Windows x64. The latter exercised editing, save, undo and resave in both installed and portable apps. Windows ARM64 opened a file but could not take keyboard focus. Linux x64 also passed offline recovery using the DEB, extracted AppImage and RPM. The network guard observed no non-loopback connection or send attempt in that exercise.

## 2026-12-28 · Native cross-file review

- The [Windows download check](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52317509364) now confirms a two-line clipboard copy before replacement. The earlier test sometimes typed before selection took effect. Setup and portable x64 both passed. Windows ARM64 opened both profiles and exited cleanly. A pre-existing Windows welcome host kept focus and the keyboard check is recorded separately as blocked.
- The dev.5 source maps references and server workspace edits onto Search buffers. Checkboxes select independent hunks or whole files. All eight combinations of insertion, deletion and replacement preserved UTF-8, CRLF and the original final newline state on undo.
- Debian 13 x64 passed fmt, strict Clippy and 79 default tests. The suite excluded 21 external cases. Five [real server tests](crates/language/README.md#language-server-review-checks) ran separately. TypeScript found three exact ranges, held changes for review, refused a dirty target, saved two files, compiled them and reversed both changes. Markdown and TOML answered symbol requests after editing. SQL returned a table name from the fixture schema.

## 2026-12-28 · Desktop rename and hunk review

- The native TypeScript test on d65f682 opened three linked references, requested a rename, excluded one file and one hunk, wrote just the selected import, then restored the original files byte for byte. Review showed uneven line alignment. A follow-up left-aligns virtualized diff rows and fixes singular counts. The rebuilt release passed [the complete X11 test](scripts/x11-rename.py) on a fresh display. Formatting, strict Clippy and all 79 default tests passed.
- [Installed toolchains](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52318163739) passed the TypeScript compile and undo, native debugger, Android APK, AAB and emulator jobs. Check Swift separately before claiming current coverage.
