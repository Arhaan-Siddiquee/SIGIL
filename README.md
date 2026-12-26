# SIGIL

SIGIL is an experimental native code editor for local development. Rust, wgpu, winit, egui and COSMIC Text power the desktop shell. The editor can open and save files offline. No account or model is required.

**Development build.** Linux x86-64 is the current test host. See [the feature matrix](FEATURE_MATRIX.md) for incomplete workflows and [the test record](PROGRESS.md) for the limits of platform validation. Save backups before trying multi-file operations. The MIT license applies to SIGIL. Dependencies retain their own licenses.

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

Use Settings or the Edit settings TOML command. SIGIL_HOME selects a portable configuration folder. Otherwise the app uses the OS configuration directory under sigil. Recovery snapshots can contain private source. Use File → Restore after a crash. The optional Agents panel can be compiled out with `--no-default-features` on the editor package.

## Development

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release -p sigil-editor --locked
python3 scripts/matrix.py --check
```

External protocol tests require their matching programs. See crates/language/src/live.rs for prerequisites and selection. Ordinary tests use temporary files and local tools. See [architecture](ARCHITECTURE.md), [decisions](DECISIONS.md), [measurements](BENCHMARKS.md) and [blockers](BLOCKERS.md).
