# Decisions

- The owner selected SIGIL and MIT. Desktop constants live in app/src/brand.rs. Packaging and website metadata use the same name. SIGIL_HOME redirects local data.
- Use stable Rust and Cargo resolver 3. Check in Cargo.lock. Standalone GPUI 0.3 compiled in the isolated validation harness. wgpu with eframe also demonstrated actual rendering, input and recovery on Linux and exposes AccessKit. Ship only the latter. No GPUI runtime or comparative performance claim.
- Map private immutable files only. Linux attempts a copy-on-write clone for a safe read-only map. If unavailable, bounded reads avoid mappings that could fault on external truncation. Large file mode defaults to 128 MiB.
- Use the portable-pty API for the transport and vt100 for emulation. They ran a real modal terminal application in the Linux test. Evaluate any replacement against the same tests before adoption.
- Prefer configured tools using ordinary arguments, stdio and documented protocols. Toolchain and browser discovery must not run project code. Shell pipes and scripts are explicit trust boundaries. Native parser crashes and deliberately detached children remain risks.
- Wasmi currently runs import-free core modules with fixed limits. Do not advertise general WASI, arbitrary UI plugins or a Lua sandbox. Data, HTTP and test forms use purpose-specific host drivers.
- Ship unsigned development builds through GitHub Releases only after policy and per-target tests. Distribute the static site on the owner's Vercel Hobby project. No desktop login, usage analytics, central database or first-party inference service.
- The initial services build failed Cargo audit on libsqlite3-sys 0.35.0. Upgrade rusqlite to 0.44.0 and libsqlite3-sys to 0.41.0. Register the SQLite progress and authorization hooks with checked results. The follow-up policy job passed.
- Use upstream zbus 5.19.3 with the existing AccessKit and AT-SPI adapters. Retire the 5.19.0 backport because upstream now covers both D-Bus advisories. Keep both header regression tests and scan the registry identity directly.

### TypeScript server choice

TypeScript 7.1.2 supports native stdio LSP with `tsc --lsp --stdio`. The separate typescript-language-server 6.1.0 needs a compatible tsserver. Keep the established default and expose the native option explicitly so users with pinned project compilers can control the server version. Never probe a project executable merely to choose this preset.

### Conflict resolution

Preserve the user's working text outside each conflict. Apply deletions against the precise snapshot instead of reconstructing the file from index versions. This retains mixed line endings, surrounding edits and a single undo transaction. Do not implicitly save, stage or accept a conflict.

### dev.8 Linux graphics startup

Initialize Vulkan alone on Linux to avoid eagerly loading the OpenGL backend. A wgpu startup error before application creation re-executes the same Linux binary once with a GL-only first argument and the original CLI inputs. This avoids a second winit event loop and avoids passing a new environment override to user tasks. Use `--renderer=gl` as the first argument to force GL. An existing `WGPU_BACKEND` setting opts out of automatic retry. Other operating systems retain their previous wgpu setup. Device loss after startup is separate.
- Use Muda 0.22.3 on macOS and Windows with its native AppKit and Win32 backends and default features disabled. It is dual licensed MIT or Apache-2.0. Keep shortcut handling in SIGIL. On X11, export the shared menu through the existing zbus library for desktops with an AppMenu registrar. Keep the in-window fallback on Linux to support Wayland and desktops without a global menu.

- The update channel is manually selected. Use ed25519-dalek 3.0.0 (BSD-3-Clause) and SHA-2 0.11.3 (MIT or Apache-2.0) to verify exact bytes and isolate publisher trust from imported settings. A local feed supports offline testing. GitHub checks use the platform curl executable with bounded downloads. Only the publisher handles the private key.

### Terminal emulation

Keep portable-pty 0.9 for process I/O and vt100 for the terminal screen. Only a running session holds the input sender. Keeping a tab open after exit preserves the screen and allows the writer thread to finish.

On Debian x64 we compiled the MIT-licensed libghostty-vt 1.1.0 source and its matching dependencies with Zig 0.17.1. The [C probe](docs/validation/ghostty.c) passed one-byte writes of UTF-8, cursor movement, alternate screen transitions and resize. The probe requires libghostty-vt on the pkg-config and shared library paths. Our current Rust implementation already passes these kinds of screen checks and real PTY interaction. A switch would introduce a C interface, a new build tool and six native library builds. Revisit that tradeoff if real terminal applications expose specific emulation gaps.
