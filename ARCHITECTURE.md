# SIGIL architecture

The Rust workspace uses stable Cargo and one desktop renderer. The static site under website is distributed independently. No web engine, compiler, AI inference runtime or language server is part of the editor shell.

## Desktop

- `crates/app` owns windows, document tabs, selection modes, the command registry, trust, settings, recovery and service panels. eframe delivers winit events to egui and paints with wgpu. COSMIC Text shapes source lines. The editor canvas caches rendered rows and paints the visible region. Menus are in-window egui controls.
- `crates/buffer` stores Unicode text in Ropey snapshots. Edits, selections and branching history use character indices. Byte and UTF-16 positions are converted at boundaries. Snapshots carry revision and identity. The storage worker routes file operations and save receipts back to the matching document. Saving rejects stale content and unsafe links. A separate private snapshot or bounded streaming reader handles large files.
- `crates/search` scans with ignore rules and regex or structural queries. Editable excerpts map into source buffers. Grouped writes check baselines, retain recovery information and try to restore earlier files on failure. Multi-file filesystem transactions cannot guarantee atomicity across a machine crash.
- `crates/language` maintains an incremental Tree-sitter tree and communicates with user-installed LSP, DAP and BSP peers over framed stdio. Edits apply to a matching document revision. Multi-document server edits are refused. Third-party parsers run in process.
- `crates/workbench` handles PTYs, VT screen state, Git, task dependencies, pack discovery, previews and remote Mac commands. Shells, Git hooks and project tools use the local account. Desktop web previews launch as separate platform-specific helpers on request.
- `crates/notebook` parses ordinary source and result blocks, exports documents and invokes trusted runtimes. `crates/agent` accepts explicit context and returns validated proposals to the search editor. Both have their own cancellation and input checks.
- `app/automation` hosts restricted core Wasm transforms and trusted Lua. The profile registry checks bounded local packages on a worker. Writes take a profile lock. The command palette only indexes enabled transforms and each invocation verifies the stored grant again. `crates/services` hosts three bundled Wasm policy modules and separate Rust drivers for database, HTTP and test operations.

## Runtime boundaries

Queue-based workers signal the UI to repaint when results arrive. Stale jobs are rejected by revision checks where implemented. Trust starts off and is scoped to the running workspace. Tools require explicit activation. Review the [security notes](SECURITY.md) before granting trust. Limits are local to each subsystem. A global scheduler, comprehensive busy-thread profiling, full process isolation and hard native parser timeouts remain open.

The desktop application and the public site share branding and documentation only. The site resolves release assets from the designated GitHub repository. SIGIL reads no website state.

## Working tree and module boundaries

Git's three-way view reads the index stages for a specific path. Opening the working file is a separate action. Marker analysis runs on a cancellable snapshot. Choosing a side deletes unwanted character ranges in one buffer transaction, including markers. A modified snapshot must be rescanned. Save and stage remain independent actions.

Pack discovery merges bounded workspace module declarations with manifest scanning. Configuration can add a pack to an existing directory or mark it inactive. It does not spawn tools. Language launcher presets also populate only editable fields. A separate request from a trusted workspace starts the selected program.

### Accessible text

When AccessKit is active, each canvas publishes a multiline text input with a bounded excerpt around the primary caret. Runs store grapheme byte lengths and absolute rope scalar boundaries. Selection requests must target the last exposed runs in the same buffer revision. The editor releases its snapshot when accessibility turns off. Paged text is read-only. The text window is limited to 32,768 scalar values and 512 lines, plus a terminal caret position.
