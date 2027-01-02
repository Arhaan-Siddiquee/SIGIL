# Changelog

## [0.1.0-dev.8](https://github.com/Arhaan-Siddiquee/SIGIL/releases/tag/v0.1.0-dev.8) · Development prerelease

- Navigate completion fields, type into linked placeholders and see the active parameter in signature help.
- Show concurrent language server tasks, cancel individual work tokens and send filtered explorer changes to subscribed sessions.
- Copy folder trees through temporary staging, reject linked paths and refuse to replace existing move destinations.
- Check opt-in, independently signed update manifests, verify downloaded installers, and back up and restore portable Linux AppImages. Production feed setup is pending.
- Connect native macOS and Windows menus and X11 AppMenu registrars to the editor command catalog.
- Read the source editor and move its primary caret or selection with an accessibility client. Large documents expose a labelled excerpt around the caret.
- Expand Vim motions, counted text objects, visual blocks, register history and macro replay. Add regex splitting, exclusion, reverse search, multi-cursor syntax expansion and undoable Ex substitutions.
- Search immutable snapshots in a cancellable worker. Ignore stale results after edits or a tab change.
- On Linux, initialize Vulkan first and retry graphics startup once with OpenGL when needed. Explicit WGPU_BACKEND preferences still take precedence over automatic selection.
- Release terminal input channels when shells exit, even when their scrollback stays open. Test PowerShell input and resize under ConPTY.
- Pass terminal chords to the foreground PTY, keep Commands and the terminal toggle accessible, and send modified cursor, function and mouse events.
- Use upstream zbus 5.19.3 and zvariant 5.15.2 to address RUSTSEC-2026-0740, RUSTSEC-2026-0741 and RUSTSEC-2026-0752.
- Install and validate trusted local Tree-sitter highlight grammars in a separate process.
- Prevent late debugger lookups from replacing the active stack or showing stale errors after resume.
- Enable Lua profile commands, selection workflows, keyboard shortcuts, event hooks and temporary theme overrides for a trusted session. See [extension setup](docs/EXTENSIONS.md).

## 0.1.0-dev.7 · Git conflict review

- Choose ours, theirs, both or the diff3 base for individual conflict blocks. Review in the working buffer, undo a choice and save or stage separately.
- Continue a merge or cherry-pick after reviewing and staging resolved files. Recheck clone and worktree paths and isolate Git panel commands from unrelated repository environment variables.
- Configure additional packs and disabled tools per module in a workspace.
- Choose the TypeScript 7 native server from the Language launcher. Correct guidance for tsserver and SQL server dependencies.

## 0.1.0-dev.6 · Local extensions and settings

- Browse a directory from Open path, Open folder or Save as. Use Alt+B to browse and Alt+Up to navigate to the parent.
- Install, enable, update and remove local selection extensions. Newly installed and updated copies start disabled. Run them through the palette or shortcuts. Load a trusted Lua script from disk on each invocation.
- Configure indentation and appearance by language and workspace in your local profile.
- Import and export saved TOML. Import requires confirmation and saves a backup first. Export refuses to overwrite an existing path.
- Enable a local event log with a retention limit. It starts disabled.
- Correct Alt-drag across tabs and undo a whole selection gesture with Ctrl+U.

## 0.1.0-dev.5 · Cross-file review

- Open language server references as editable excerpts. Review multi-file renames and code actions before writing to the active workspace.
- Select individual hunks or whole files in Search, including changes from an AI proposal. Grouped undo restores the files you changed. Checkboxes start selected. Writing discards unchecked edits.
- The test suite exercises a real two-file TypeScript rename, compilation and undo, Markdown and TOML symbols and SQL schema completion.

## 0.1.0-dev.4 · Editor panes

- Split a pane to the right or below. Drag a divider to resize, or double-click to balance it. F6 and Shift+F6 switch between panes. Closing a pane keeps the tab available.
- Focus mode temporarily hides other panes and tools. Zen hides the rest of the interface.
- Reopening a saved session restores file-backed tabs, pins, pane sizes and focus. Missing files collapse their own branch. Startup prioritizes the active file, visible panes and pins within a 16-file limit.
- Added a keyboard test that edits three real files, resizes the view and relaunches the installed desktop.


## 0.1.0-dev.3 · Linux accessibility reliability

- The Linux D-Bus transport accepts forward-compatible header fields and flags. This addresses the service interruption described in RUSTSEC-2026-0724 through a local backport. See [security notes](SECURITY.md).
- Source integrity checks compare the patched library to its registry origin. The license and local version appear in Linux release notices and inventory.
- Added a SwiftUI simulator workflow check for Apple machines with Xcode and an installed simulator runtime.

## 0.1.0-dev.2 · Recovery and installation

- Enable **Keep undo after saving** to reopen a saved file with its undo branches. This is off by default. Earlier text stays in the local profile. Changed files on disk take priority over history.
- The recovery picker now displays the source name and supports arrow keys and Enter.
- Windows Setup can launch the editor on completion. The optional Open With task now registers the source extensions. A graphics startup error opens a dialog when launching from Explorer.
- Added package checks for opening source files, Windows shell integration, saved history and crash recovery. See [the test ledger](FEATURE_MATRIX.md) for platform coverage.

## 0.1.0-dev.1 · Development preview

- Native wgpu desktop, Unicode rope editing, branching undo, autosave, recovery and a paged large-file viewer.
- Workspace search, editable source excerpts, grouped write rollback and keyboard editing modes.
- Incremental syntax, configurable LSP, DAP and BSP processes, integrated PTYs, Git and local tasks.
- On-demand project tools, notebook execution, restricted WebAssembly transforms, trusted Lua, service panels and explicit agent context previews.
- Per-platform packaging, software inventories, checksums and a standalone documentation site.

Use backups. This build does not establish complete Vim or Helix behavior, full LSP refactoring, support for all adapters, mobile builds, remote Mac operation or live model inference. Consult [the ledger](FEATURE_MATRIX.md) and [published packages](https://github.com/Arhaan-Siddiquee/SIGIL/releases).
