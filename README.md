# SIGIL

[Official website](https://sigil-editor.vercel.app/) · [Downloads](https://sigil-editor.vercel.app/#download) · [Guide](https://sigil-editor.vercel.app/guide.html) · [Releases](https://github.com/Arhaan-Siddiquee/SIGIL/releases)

SIGIL is an experimental native code editor for local development. Rust, wgpu, winit, egui and COSMIC Text power the desktop shell. The editor can open and save files offline. No account or model is required.

**Development prerelease.** [Windows x64 installer](https://github.com/Arhaan-Siddiquee/SIGIL/releases/download/v0.1.0-dev.8/SIGIL-0.1.0-dev.8-windows-x86_64-setup.exe) · [All 12 packages and checksums](https://sigil-editor.vercel.app/#download) · [Release notes](https://github.com/Arhaan-Siddiquee/SIGIL/releases/tag/v0.1.0-dev.8).

**Branch builds** · [Native checks](https://github.com/Arhaan-Siddiquee/SIGIL/actions/workflows/ci.yml?query=branch%3Asigil-dev8) publish temporary archives for successful platform jobs. GitHub requires sign-in and expires these archives after seven days. Use the latest tested commit and review [security notes](SECURITY.md). This is a development branch. The website still offers dev.7. See [development notes](CHANGELOG.md) and [manual update setup](packaging/README.md#signed-update-feeds-in-dev8).

Dev.8 adds [linked snippet fields](https://sigil-editor.vercel.app/guide.html#snippets), native menus, trusted [Lua profile commands](docs/EXTENSIONS.md#profile-automation-in-dev8), cancellable language server progress and checks against overwriting Explorer destinations. Manual update feeds require a separately trusted public key. No channel is enabled by default.

Dev.7 added [Git conflict review](https://sigil-editor.vercel.app/guide.html#conflicts), extra checks on clone and worktree destinations, module-specific tools and a TypeScript 7 launcher. Review each version of a change, edit the result, then save and stage separately.

Dev.6 added a file browser, installable local selection extensions, trusted Lua reload on request, language and workspace preferences, settings transfer and optional local diagnostics. Choose **Browse** with Alt+B in Open path, Open folder and Save as. Alt+Up opens the parent.

Dev.5 added editable references, cross-file rename review and individual hunk selection. Inspect the preview before applying edits. Unchecked changes are dropped on write. Save backups before trying multi-file operations.

The [native checks](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/53161804286) ran on Windows Server 2025 x64, Windows 11 ARM64, Ubuntu 24.04 x64 and ARM64 and macOS 15 on Intel and Apple Silicon. The [toolchain checks](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/53161804274) exercised local language servers, debuggers, project builds and Android and iOS simulator workflows. Detailed interactive tests also ran on Debian 13 x64. Windows and Linux packages are unsigned. Mac images have ad hoc signatures without Apple notarization. Check the SHA-256 before installing. Linux users of dev.1 and dev.2 should upgrade for the [D-Bus fix](SECURITY.md).

See [the feature matrix](FEATURE_MATRIX.md) and [test record](PROGRESS.md) for limitations. The MIT license applies to SIGIL. Dependencies retain their own licenses.

## Run

Install current stable Rust with Cargo and the platform's native build tools. Linux needs a C/C++ toolchain, pkg-config, fontconfig, X11 or Wayland, libxkbcommon and a Vulkan or EGL driver. On Debian, install build-essential, pkg-config, libfontconfig1-dev, libxkbcommon-dev, libx11-dev, libwayland-dev, libvulkan1 and mesa-vulkan-drivers.

```sh
git clone https://github.com/Arhaan-Siddiquee/SIGIL.git
cd SIGIL
cargo run --locked --release -p sigil-editor -- .
```

Drop files and folders on the window. Ctrl+O accepts paths, Ctrl+P filters workspace files and Ctrl+Shift+P lists commands. Use Command on macOS. Alt-click adds a cursor. Ctrl+D selects another occurrence. Ctrl+Shift+F opens mapped search results. F1 shows shortcuts. Use the lower-left mode button for Standard, Vim or Select. The modal keymaps are subsets.

The status at top right begins **Restricted**. Only grant session trust to a project whose scripts and tools you intend to run. Use Terminal, Tasks, Git, Language, Debug and Packs to activate local integrations. Toolchains, language servers and adapters must be installed separately. Web previews, package managers and user-configured agents may connect to external services.

## Settings and data

Use Settings or the Edit settings TOML command. SIGIL_HOME selects a portable configuration folder. Otherwise the app uses the OS configuration directory under sigil. Recovery snapshots can contain private source. Enable **Keep undo after saving** to remember previous revisions between launches. This stores text under the local profile’s undo folder and defaults to off. Use File → Restore after a crash. The optional Agents panel can be compiled out with `--no-default-features` on the editor package.

### Scoped settings and backups

Use **Settings → Edit TOML** to add rules in your own profile. An example follows.

```toml
[language.rust]
tabs = 4
wrap = false

[workspace."/home/me/projects/app"]
use_spaces = true
tabs = 2

[workspace."/home/me/projects/app".language.python]
tabs = 4
```

Choose an absolute folder path. Single-quoted TOML keys can contain Windows backslashes. Platform values override global ones. The detected language, nearest configured ancestor directory and its language-specific rule apply in that order. Options are `tabs`, `use_spaces`, `wrap`, `relative`, `ligatures`, `minimap`, `font`, `size` and `line_height`. Rules apply per pane and come from the profile. A downloaded project cannot define them. Use **Reload settings** after external changes.

**Export settings** copies the saved settings including comments to a new path. **Import settings** requests confirmation, validates a TOML file and backs up the previous file next to the active profile before replacing it. Only import a profile you have reviewed. The limit is 1 MiB. This does not transfer credentials, workspace trust, extension files, recovery or AI conversations.

**Settings → Local diagnostics** controls a private event journal. See [privacy and retention](SECURITY.md#local-event-journal).

## Development

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release -p sigil-editor --locked
python3 scripts/matrix.py --check
```

External protocol tests require their matching programs. See crates/language/src/live.rs for prerequisites and selection. Ordinary tests use temporary files and local tools. See [architecture](ARCHITECTURE.md), [decisions](DECISIONS.md), [measurements](BENCHMARKS.md) and [blockers](BLOCKERS.md).

The desktop command is `sigil-editor [folder] [file ...]`. `--new-window` skips reopening the previous session. Use the signed-in user's OS permissions and choose a writable location for SIGIL_HOME. Windows portable users can launch Portable.cmd.

See [keymaps](docs/KEYS.md), [extension SDK](docs/EXTENSIONS.md), [agents](crates/agent), [servers and debuggers](crates/language), [tasks and toolchains](crates/workbench), [service extensions](crates/services), [contributing](CONTRIBUTING.md), [security](SECURITY.md) and [release notes](CHANGELOG.md). Each platform package includes third-party license notices and a CycloneDX inventory. Run `python3 packaging/release.py` with Python 3.11 or later and the platform tools in the native CI workflow to build locally.
