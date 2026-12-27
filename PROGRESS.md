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
- C and Rust fixtures compiled and executed, and LLDB-DAP completed initialization. Breakpoints remain blocked on the local container. The separate Mac job in [52083205535](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52083205535) is under review.
