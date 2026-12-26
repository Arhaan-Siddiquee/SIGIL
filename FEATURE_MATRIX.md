# Acceptance ledger

IDs use the phase number and criterion. P26 tracks the cross-cutting performance targets. Grouped criteria require every named behavior to pass. Unchecked platforms carry no support claim. See BLOCKERS.md and module notes for test boundaries.

ID | Feature | Status | Module | Tests | Platform verification | Remaining work
---|---|---|---|---|---|---
P00.01 | Foundation · Existing repository and service inspection | VERIFIED | Git and services | Inspected empty tree, repository list and hosting tier | Debian 13 | No designated remote
P00.02 | Foundation · Stable Rust and Cargo workspace | PENDING | — | — | — | Implement and validate all listed criteria
P00.03 | Foundation · GPUI and wgpu native probes | PENDING | — | — | — | Implement and validate all listed criteria
P00.04 | Foundation · PTY, syntax, protocol and component probes | PENDING | — | — | — | Implement and validate all listed criteria
P00.05 | Foundation · Dependency availability and license checks | PENDING | — | — | — | Implement and validate all listed criteria
P00.06 | Foundation · Reproducible CI and developer commands | PENDING | — | — | — | Implement and validate all listed criteria
P00.07 | Foundation · Feature ledger and machine checkpoints | PENDING | — | — | — | Implement and validate all listed criteria
P01.01 | Native · Desktop window with GPU, event-driven frame scheduling and cleanup | PENDING | — | — | — | Implement and validate all listed criteria
P01.02 | Native · Advanced shaping, glyph caching, fallback, Unicode, emoji, ligatures and bidi | PENDING | — | — | — | Implement and validate all listed criteria
P01.03 | Native · High DPI, multi-monitor, resize | PENDING | — | — | — | Implement and validate all listed criteria
P01.04 | Native · Native menus | PENDING | — | — | — | Implement and validate all listed criteria
P01.05 | Native · Keyboard, clipboard, mouse, wheel and trackpad | PENDING | — | — | — | Implement and validate all listed criteria
P01.06 | Native · Drag and drop | PENDING | — | — | — | Implement and validate all listed criteria
P01.07 | Native · IME composition | PENDING | — | — | — | Implement and validate all listed criteria
P01.08 | Native · Accessibility and screen readers | PENDING | — | — | — | Implement and validate all listed criteria
P01.09 | Native · Graphics errors and software fallback | PENDING | — | — | — | Implement and validate all listed criteria
P01.10 | Native · Windows, macOS and Linux behavior | PENDING | — | — | — | Implement and validate all listed criteria
P02.01 | Text · Rope insert, delete, incremental UTF-8 snapshots and transactions | PENDING | — | — | — | Implement and validate all listed criteria
P02.02 | Text · UTF-16, byte, character, line and grapheme indexing | PENDING | — | — | — | Implement and validate all listed criteria
P02.03 | Text · Multiple selections and cursors, rectangular ranges and selection history | PENDING | — | — | — | Implement and validate all listed criteria
P02.04 | Text · Indent, outdent, line and word commands, clipboard and tab width | PENDING | — | — | — | Implement and validate all listed criteria
P02.05 | Text · Soft wrap | PENDING | — | — | — | Implement and validate all listed criteria
P02.06 | Text · Encoding and line endings | PENDING | — | — | — | Implement and validate all listed criteria
P02.07 | Text · External modifications, conflict resolution and atomic save | PENDING | — | — | — | Implement and validate all listed criteria
P02.08 | Text · Autosave, crash recovery and unsaved restore | PENDING | — | — | — | Implement and validate all listed criteria
P02.09 | Text · Branching undo, redo, visual tree and persistent history | PENDING | — | — | — | Implement and validate all listed criteria
P02.10 | Text · Configurable 128 MiB threshold, read-only map or safe streaming after truncation | PENDING | — | — | — | Implement and validate all listed criteria
P02.11 | Text · Paged viewport, lazy decoding, binary detection, bounded memory and syntax limits | PENDING | — | — | — | Implement and validate all listed criteria
P02.12 | Text · Incremental indexing, large search and safe editable transition | PENDING | — | — | — | Implement and validate all listed criteria
P02.13 | Text · Ordinary to multi-GiB tests | PENDING | — | — | — | Implement and validate all listed criteria
P03.01 | Workspace · Multi-root, open folders and files, recent projects and session | PENDING | — | — | — | Implement and validate all listed criteria
P03.02 | Workspace · Explorer create, rename, move, copy, safeguarded delete and reveal | PENDING | — | — | — | Implement and validate all listed criteria
P03.03 | Workspace · Drag organization | PENDING | — | — | — | Implement and validate all listed criteria
P03.04 | Workspace · Tabs, pinning and previews | PENDING | — | — | — | Implement and validate all listed criteria
P03.05 | Workspace · Split, nested groups and multiple windows | PENDING | — | — | — | Implement and validate all listed criteria
P03.06 | Workspace · Breadcrumbs, gutter, relative numbers, minimap and status | PENDING | — | — | — | Implement and validate all listed criteria
P03.07 | Workspace · Palette, fuzzy files, symbols and go to line | PENDING | — | — | — | Implement and validate all listed criteria
P03.08 | Workspace · Bookmarks, cursor history and navigation | PENDING | — | — | — | Implement and validate all listed criteria
P03.09 | Workspace · Diagnostics, problems, output, configurable sidebars and resizable panels | PENDING | — | — | — | Implement and validate all listed criteria
P03.10 | Workspace · Focus, Zen and fullscreen | PENDING | — | — | — | Implement and validate all listed criteria
P03.11 | Workspace · Settings UI, shortcuts and themes | PENDING | — | — | — | Implement and validate all listed criteria
P04.01 | Language · Incremental Tree-sitter parsing and highlighting | PENDING | — | — | — | Implement and validate all listed criteria
P04.02 | Language · Injections, folds, brackets, pairs and indentation | PENDING | — | — | — | Implement and validate all listed criteria
P04.03 | Language · Structural selection, outline, syntax navigation and comments | PENDING | — | — | — | Implement and validate all listed criteria
P04.04 | Language · Grammar installation and error isolation | PENDING | — | — | — | Implement and validate all listed criteria
P04.05 | Language · Asynchronous LSP discovery, install help, configuration, lifecycle, multiple servers and roots | PENDING | — | — | — | Implement and validate all listed criteria
P04.06 | Language · Incremental sync, cancellation, progress and file events | PENDING | — | — | — | Implement and validate all listed criteria
P04.07 | Language · Completion, snippets, hover and signatures | PENDING | — | — | — | Implement and validate all listed criteria
P04.08 | Language · Definition, declaration, implementation, references and rename | PENDING | — | — | — | Implement and validate all listed criteria
P04.09 | Language · Diagnostics, actions, formatting, inlays and semantic tokens | PENDING | — | — | — | Implement and validate all listed criteria
P04.10 | Language · Workspace and document symbols, call and type hierarchy, workspace edits | PENDING | — | — | — | Implement and validate all listed criteria
P04.11 | Language · Rust, C, C++, Go, Python and Java workflows | PENDING | — | — | — | Implement and validate all listed criteria
P04.12 | Language · Kotlin, Swift, JS, TS, JSX and TSX workflows | PENDING | — | — | — | Implement and validate all listed criteria
P04.13 | Language · HTML, CSS, JSON, YAML, TOML, Markdown, Bash and SQL workflows | PENDING | — | — | — | Implement and validate all listed criteria
P04.14 | Language · Additional grammar and server configuration | PENDING | — | — | — | Implement and validate all listed criteria
P05.01 | Search · Ignore-aware regex, literal, case, word, inclusion and exclusion | PENDING | — | — | — | Implement and validate all listed criteria
P05.02 | Search · Streaming results, cancellation and history | PENDING | — | — | — | Implement and validate all listed criteria
P05.03 | Search · Replace, replace all and previews | PENDING | — | — | — | Implement and validate all listed criteria
P05.04 | Search · Structural search | PENDING | — | — | — | Implement and validate all listed criteria
P05.05 | Search · Editable mapped multibuffer with overlapping excerpts and context | PENDING | — | — | — | Implement and validate all listed criteria
P05.06 | Search · Reference and AI excerpts, simultaneous edits and navigation | PENDING | — | — | — | Implement and validate all listed criteria
P05.07 | Search · Stale detection, grouped multi-file undo, failed-write rollback and recovery | PENDING | — | — | — | Implement and validate all listed criteria
P06.01 | Modes · Runtime CUA, native shortcuts and configuration | PENDING | — | — | — | Implement and validate all listed criteria
P06.02 | Modes · Vim normal, insert, visual, visual line, block, replace and operator pending | PENDING | — | — | — | Implement and validate all listed criteria
P06.03 | Modes · Counts, motions, text objects, operators, marks, jumps and registers | PENDING | — | — | — | Implement and validate all listed criteria
P06.04 | Modes · Macros, search, repeat, ex actions, mappings and leader | PENDING | — | — | — | Implement and validate all listed criteria
P06.05 | Modes · Selection-first primary, expansion, rotation, splitting and regex | PENDING | — | — | — | Implement and validate all listed criteria
P06.06 | Modes · Structural, filter, index and named registers and transformations | PENDING | — | — | — | Implement and validate all listed criteria
P06.07 | Modes · Multi-cursor in all modes | PENDING | — | — | — | Implement and validate all listed criteria
P06.08 | Modes · Trusted Unix and Windows pipes with cancellation, timeout, errors and grouped undo | PENDING | — | — | — | Implement and validate all listed criteria
P06.09 | Modes · Executable mapping compatibility tests and documentation | PENDING | — | — | — | Implement and validate all listed criteria
P07.01 | Terminal · Evaluate libghostty-vt, emulator and PTY layers | PENDING | — | — | — | Implement and validate all listed criteria
P07.02 | Terminal · Unix PTY, ConPTY, Bash, Zsh, Fish, WSL, PowerShell and cmd profiles | PENDING | — | — | — | Implement and validate all listed criteria
P07.03 | Terminal · Tabs, splits, cwd, task invocation and process termination | PENDING | — | — | — | Implement and validate all listed criteria
P07.04 | Terminal · ANSI, true color, Unicode, alternate screen and cursor styles | PENDING | — | — | — | Implement and validate all listed criteria
P07.05 | Terminal · Scrollback, search, selection, clipboard and resize | PENDING | — | — | — | Implement and validate all listed criteria
P07.06 | Terminal · Mouse reporting, bracketed paste, links and shortcuts | PENDING | — | — | — | Implement and validate all listed criteria
P07.07 | Terminal · Interactive full-screen programs and exit status | PENDING | — | — | — | Implement and validate all listed criteria
P08.01 | Git · Detection, init, clone, status and diffs | PENDING | — | — | — | Implement and validate all listed criteria
P08.02 | Git · Stage, unstage, commit, amend and branch operations | PENDING | — | — | — | Implement and validate all listed criteria
P08.03 | Git · Remotes, credential helper, fetch, pull, push and tags | PENDING | — | — | — | Implement and validate all listed criteria
P08.04 | Git · Stash, cherry-pick, merge, rebase and conflict resolution | PENDING | — | — | — | Implement and validate all listed criteria
P08.05 | Git · History, blame, worktrees and submodules | PENDING | — | — | — | Implement and validate all listed criteria
P08.06 | Git · Decorations, inline, side-by-side and three-way editor | PENDING | — | — | — | Implement and validate all listed criteria
P08.07 | Git · Interactive status, keyboard, contextual actions, expandable changes and refresh | PENDING | — | — | — | Implement and validate all listed criteria
P08.08 | Git · Hunk and selected-line staging, commit and rebase editors | PENDING | — | — | — | Implement and validate all listed criteria
P08.09 | Git · Destructive safeguards | PENDING | — | — | — | Implement and validate all listed criteria
P09.01 | Build · Workspace and user task profiles, environment, cwd and dependencies | PENDING | — | — | — | Implement and validate all listed criteria
P09.02 | Build · Run, build, clean, test, background, cancel, status, output and diagnostics | PENDING | — | — | — | Implement and validate all listed criteria
P09.03 | Build · BSP and dedicated adapters | PENDING | — | — | — | Implement and validate all listed criteria
P09.04 | Build · Cargo, Gradle, Maven, Bazel, CMake, Ninja and Make | PENDING | — | — | — | Implement and validate all listed criteria
P09.05 | Build · npm, pnpm, Yarn, Bun, Go, Python and SwiftPM | PENDING | — | — | — | Implement and validate all listed criteria
P09.06 | Build · DAP launch, attach, configuration, restart, stop and sessions | PENDING | — | — | — | Implement and validate all listed criteria
P09.07 | Build · Breakpoints, conditions, logpoints and exceptions | PENDING | — | — | — | Implement and validate all listed criteria
P09.08 | Build · Stepping, continue, pause, call stacks, threads and variables | PENDING | — | — | — | Implement and validate all listed criteria
P09.09 | Build · Watches, console and source mapping | PENDING | — | — | — | Implement and validate all listed criteria
P09.10 | Build · Native, Rust, Python, JS, Java, Android and Swift adapter validation | PENDING | — | — | — | Implement and validate all listed criteria
P10.01 | Extensions · Versioned sandbox SDK, WASI and WIT components | PENDING | — | — | — | Implement and validate all listed criteria
P10.02 | Extensions · Manifest and capability enforcement for workspace, files, processes and network | PENDING | — | — | — | Implement and validate all listed criteria
P10.03 | Extensions · Memory, CPU, cancellation, isolation and recovery | PENDING | — | — | — | Implement and validate all listed criteria
P10.04 | Extensions · Install, remove, enable, disable, update, compatibility and diagnostics | PENDING | — | — | — | Implement and validate all listed criteria
P10.05 | Extensions · Lifecycle, native panels, buttons, forms, lists, trees, tables, tabs and text | PENDING | — | — | — | Implement and validate all listed criteria
P10.06 | Extensions · Icons, progress, notifications, decorations, menus and commands | PENDING | — | — | — | Implement and validate all listed criteria
P10.07 | Extensions · SQLite and PostgreSQL schema, connections, queries, pages and writes | PENDING | — | — | — | Implement and validate all listed criteria
P10.08 | Extensions · REST methods, headers, bodies, variables, responses and history | PENDING | — | — | — | Implement and validate all listed criteria
P10.09 | Extensions · Test discovery, single and suite runs, results and failure navigation | PENDING | — | — | — | Implement and validate all listed criteria
P10.10 | Extensions · Trusted Lua live reload, automation, keybindings, commands and hooks | PENDING | — | — | — | Implement and validate all listed criteria
P10.11 | Extensions · Text transformations, events, workflows, themes and errors | PENDING | — | — | — | Implement and validate all listed criteria
P11.01 | AI · Disabled-by-default providers, discovery and settings | PENDING | — | — | — | Implement and validate all listed criteria
P11.02 | AI · ACP, MCP tools, resources and context | PENDING | — | — | — | Implement and validate all listed criteria
P11.03 | AI · Claude Code, Codex CLI, terminal agents | PENDING | — | — | — | Implement and validate all listed criteria
P11.04 | AI · Ollama, local and OpenAI-compatible endpoints | PENDING | — | — | — | Implement and validate all listed criteria
P11.05 | AI · Streaming, sessions, opt-in history, limits and usage | PENDING | — | — | — | Implement and validate all listed criteria
P11.06 | AI · Explicit file, selection and workspace context preview with ignore and secret exclusions | PENDING | — | — | — | Implement and validate all listed criteria
P11.07 | AI · Inline prompts and completion, explain, refactor, errors and tests | PENDING | — | — | — | Implement and validate all listed criteria
P11.08 | AI · Multi-file editable proposals, diff approval by hunk and file, rollback | PENDING | — | — | — | Implement and validate all listed criteria
P11.09 | AI · Cancellation, tool approvals and OS credential storage | PENDING | — | — | — | Implement and validate all listed criteria
P12.01 | Packs · Recognize JS/TS, Vite, Rust, Go, Python, Java, Gradle, Android, CMake, Bazel, SwiftPM and Xcode manifests without execution | PENDING | — | — | — | Implement and validate all listed criteria
P12.02 | Packs · Manual and automatic configuration, multiple packs and nested module roots | PENDING | — | — | — | Implement and validate all listed criteria
P12.03 | Packs · Discovery, guidance, versions, idle shutdown and resource accounting | PENDING | — | — | — | Implement and validate all listed criteria
P13.01 | Web · HTML, CSS, JS, TS, React, Next, Vue, Svelte, Angular, Vite and Node | PENDING | — | — | — | Implement and validate all listed criteria
P13.02 | Web · Dev server discovery, ports, start, stop, build and test | PENDING | — | — | — | Implement and validate all listed criteria
P13.03 | Web · Activated-only WebView2, WKWebView or WebKitGTK helper and cleanup | PENDING | — | — | — | Implement and validate all listed criteria
P13.04 | Web · Responsive preview, live reload, navigation, URL, refresh, devtools and console | PENDING | — | — | — | Implement and validate all listed criteria
P13.05 | Web · External browser handoff | PENDING | — | — | — | Implement and validate all listed criteria
P14.01 | Android · JDK 17 and compatible versions, SDK discovery, setup and package management | PENDING | — | — | — | Implement and validate all listed criteria
P14.02 | Android · Command-line tools, sdkmanager, avdmanager, adb, build-tools and emulator | PENDING | — | — | — | Implement and validate all listed criteria
P14.03 | Android · Templates, import, wrapper sync, module selection, dependencies and variants | PENDING | — | — | — | Implement and validate all listed criteria
P14.04 | Android · Debug and release APK and AAB builds | PENDING | — | — | — | Implement and validate all listed criteria
P14.05 | Android · Devices, AVD creation, launch and shutdown | PENDING | — | — | — | Implement and validate all listed criteria
P14.06 | Android · Install, run, Logcat, diagnostics, language and debug | PENDING | — | — | — | Implement and validate all listed criteria
P14.07 | Android · Unit and instrumentation tests, resources and manifest navigation | PENDING | — | — | — | Implement and validate all listed criteria
P14.08 | Android · Local signing, explicit license approvals and physical or emulator evidence | PENDING | — | — | — | Implement and validate all listed criteria
P15.01 | Apple · Swift, SwiftPM, SourceKit, xcodebuild, xcrun, simctl, lldb-dap and Tuist | PENDING | — | — | — | Implement and validate all listed criteria
P15.02 | Apple · Project creation, import, scheme, target, configuration and dependencies | PENDING | — | — | — | Implement and validate all listed criteria
P15.03 | Apple · Simulator lifecycle, build, run, test, debug, install, logs and archive | PENDING | — | — | — | Implement and validate all listed criteria
P15.04 | Apple · Resources, diagnostics, Xcode, SwiftUI and signing handoff | PENDING | — | — | — | Implement and validate all listed criteria
P15.05 | Apple · Multiple SSH Mac profiles, agent, strict host validation and tool discovery | PENDING | — | — | — | Implement and validate all listed criteria
P15.06 | Apple · Encrypted incremental sync, ignore, path mapping and artifact retrieval | PENDING | — | — | — | Implement and validate all listed criteria
P15.07 | Apple · Remote build, tests, simulator, logs, diagnostics and debug | PENDING | — | — | — | Implement and validate all listed criteria
P15.08 | Apple · Recovery, cancellation, guidance and real Mac verification | PENDING | — | — | — | Implement and validate all listed criteria
P16.01 | Backend · Rust, Go, Python and Java toolchains, initialization and dependencies | PENDING | — | — | — | Implement and validate all listed criteria
P16.02 | Backend · C, C++, Node, TypeScript and shell development | PENDING | — | — | — | Implement and validate all listed criteria
P16.03 | Backend · Virtual environments, build, run, test, debug and profiles | PENDING | — | — | — | Implement and validate all listed criteria
P16.04 | Backend · Format, lint, docs, env, services and diagnostic navigation | PENDING | — | — | — | Implement and validate all listed criteria
P17.01 | Notebooks · Plain text hierarchy, folding, lists, checkboxes, links, tables, metadata and TODO | PENDING | — | — | — | Implement and validate all listed criteria
P17.02 | Notebooks · Named blocks, syntax, references and tangling | PENDING | — | — | — | Implement and validate all listed criteria
P17.03 | Notebooks · Trusted single and selected execution, environments and cancellation | PENDING | — | — | — | Implement and validate all listed criteria
P17.04 | Notebooks · Inline persistent results, Markdown and HTML exports | PENDING | — | — | — | Implement and validate all listed criteria
P18.01 | Ownership · TOML global, workspace, per-language and platform overrides | PENDING | — | — | — | Implement and validate all listed criteria
P18.02 | Ownership · Keybindings, themes, font, line height, ligatures, cursor, indent, formatting and autosave | PENDING | — | — | — | Implement and validate all listed criteria
P18.03 | Ownership · Terminal profiles, servers, extensions, AI and packs | PENDING | — | — | — | Implement and validate all listed criteria
P18.04 | Ownership · Performance, reduced motion and accessibility | PENDING | — | — | — | Implement and validate all listed criteria
P18.05 | Ownership · Import, export, validation, reload, reset and portable mode | PENDING | — | — | — | Implement and validate all listed criteria
P18.06 | Ownership · Graphical settings, direct editing and comment preservation | PENDING | — | — | — | Implement and validate all listed criteria
P19.01 | Design · Original logo, icons, typography, keyboard hierarchy and spacing | PENDING | — | — | — | Implement and validate all listed criteria
P19.02 | Design · Dark, light, contrast and configurable accents | PENDING | — | — | — | Implement and validate all listed criteria
P19.03 | Design · Context menus, tooltips, notifications, loading, empty and error states | PENDING | — | — | — | Implement and validate all listed criteria
P19.04 | Design · Onboarding, welcome, workspace switcher, shortcuts and help | PENDING | — | — | — | Implement and validate all listed criteria
P19.05 | Design · Accessible focus, reduced motion, multiple DPI, sizes and resolutions | PENDING | — | — | — | Implement and validate all listed criteria
P20.01 | Security · Workspace trust, permissions, credentials and configuration validation | PENDING | — | — | — | Implement and validate all listed criteria
P20.02 | Security · Paths, symlinks, safe writes and crash recovery | PENDING | — | — | — | Implement and validate all listed criteria
P20.03 | Security · Process supervision, argument handling and extension isolation | PENDING | — | — | — | Implement and validate all listed criteria
P20.04 | Security · Dependency and license audits | PENDING | — | — | — | Implement and validate all listed criteria
P20.05 | Security · Local logs, redaction and retention | PENDING | — | — | — | Implement and validate all listed criteria
P20.06 | Security · Integrity, secure packages and transparent updates | PENDING | — | — | — | Implement and validate all listed criteria
P20.07 | Security · Zero first-party telemetry, account-free offline use and controlled network inspection | PENDING | — | — | — | Implement and validate all listed criteria
P20.08 | Security · External network behavior documentation | PENDING | — | — | — | Implement and validate all listed criteria
P21.01 | Testing · Unit, property, differential, Unicode, undo and multi-cursor | PENDING | — | — | — | Implement and validate all listed criteria
P21.02 | Testing · Multibuffer, configuration, filesystem failure and crash recovery | PENDING | — | — | — | Implement and validate all listed criteria
P21.03 | Testing · Protocol, real LSP and DAP, Git, terminal and extension fixtures | PENDING | — | — | — | Implement and validate all listed criteria
P21.04 | Testing · UI, accessibility and cross-platform smoke | PENDING | — | — | — | Implement and validate all listed criteria
P21.05 | Testing · Performance, large files, leaks, child cleanup, offline, long stability and regression | PENDING | — | — | — | Implement and validate all listed criteria
P21.06 | Testing · Rust repo, TS refactor, Python and native debug | PENDING | — | — | — | Implement and validate all listed criteria
P21.07 | Testing · Dozens of files, Git stage/commit and terminal applications | PENDING | — | — | — | Implement and validate all listed criteria
P21.08 | Testing · Sandbox extension, script reload and AI multi-file review | PENDING | — | — | — | Implement and validate all listed criteria
P21.09 | Testing · Web preview, Android device, Mac and remote Mac | PENDING | — | — | — | Implement and validate all listed criteria
P21.10 | Testing · Crash restore, multi-GiB and offline | PENDING | — | — | — | Implement and validate all listed criteria
P21.11 | Testing · fmt, clippy, tests, release, audits and integration gates | PENDING | — | — | — | Implement and validate all listed criteria
P22.01 | Packaging · Windows 10/11 x64 and ARM64, installer and portable ZIP | PENDING | — | — | — | Implement and validate all listed criteria
P22.02 | Packaging · Start menu, PATH, Open With, associations, context menu and uninstall | PENDING | — | — | — | Implement and validate all listed criteria
P22.03 | Packaging · Intel and Apple Silicon bundle, DMG, signing and notarization | PENDING | — | — | — | Implement and validate all listed criteria
P22.04 | Packaging · Linux x64 and ARM64 AppImage, DEB, RPM, desktop entry and icon | PENDING | — | — | — | Implement and validate all listed criteria
P22.05 | Packaging · Wayland and X11 tests | PENDING | — | — | — | Implement and validate all listed criteria
P22.06 | Packaging · Versions, notes, checksums and SBOM | PENDING | — | — | — | Implement and validate all listed criteria
P22.07 | Packaging · Opt-in checks, verified update manifests, rollback and failure recovery | PENDING | — | — | — | Implement and validate all listed criteria
P22.08 | Packaging · Native runner install and uninstall validation | PENDING | — | — | — | Implement and validate all listed criteria
P23.01 | Repository · README, development, build, tests, architecture, contribution, security and changelog | PENDING | — | — | — | Implement and validate all listed criteria
P23.02 | Repository · Extension SDK, compatibility, notices and owner license | PENDING | — | — | — | Implement and validate all listed criteria
P23.03 | Repository · Windows, Linux and macOS CI, cache, gates and security | PENDING | — | — | — | Implement and validate all listed criteria
P23.04 | Repository · Packaging and gated version releases | PENDING | — | — | — | Implement and validate all listed criteria
P23.05 | Repository · Verified buildable main, milestones, remote permissions and authorized release upload | PENDING | — | — | — | Implement and validate all listed criteria
P24.01 | Site · Isolated static, responsive branded animated site and interactive demonstration | PENDING | — | — | — | Implement and validate all listed criteria
P24.02 | Site · Authentic screenshot, features, benchmarks, architecture, languages and platforms | PENDING | — | — | — | Implement and validate all listed criteria
P24.03 | Site · Extensions, AI, privacy, documentation, shortcuts and config | PENDING | — | — | — | Implement and validate all listed criteria
P24.04 | Site · Installation, release history, changelog, FAQ, security and GitHub | PENDING | — | — | — | Implement and validate all listed criteria
P24.05 | Site · Light/dark, reduced motion, accessible navigation, SEO and social | PENDING | — | — | — | Implement and validate all listed criteria
P24.06 | Site · OS detection, platform selection, latest stable, real links and checksums | PENDING | — | — | — | Implement and validate all listed criteria
P24.07 | Site · Authorized free deployment and live URL and download checks | PENDING | — | — | — | Implement and validate all listed criteria
P25.01 | Audit · Repository-wide feature, integration, control and crash audit | PENDING | — | — | — | Implement and validate all listed criteria
P25.02 | Audit · Resource, dependency, performance, accessibility and platform audit | PENDING | — | — | — | Implement and validate all listed criteria
P25.03 | Audit · Documentation, installer, update and privacy audit | PENDING | — | — | — | Implement and validate all listed criteria
P25.04 | Audit · Fixes and retest against all acceptance criteria | PENDING | — | — | — | Implement and validate all listed criteria
P26.01 | Performance · 120 Hz and 8.33 ms, adaptive refresh, input-to-render and frame percentiles | PENDING | — | — | — | Implement and validate all listed criteria
P26.02 | Performance · Idle CPU, no redraw loop, startup cold under 1s and warm under 500ms | PENDING | — | — | — | Implement and validate all listed criteria
P26.03 | Performance · Process under 150 MB, aim 100 MB, GPU, children and total workspace | PENDING | — | — | — | Implement and validate all listed criteria
P26.04 | Performance · No eager server, browser, AI, mobile or unnecessary workers | PENDING | — | — | — | Implement and validate all listed criteria
P26.05 | Performance · Bounded queues, memory, large files, search, LSP, extension and battery metrics | PENDING | — | — | — | Implement and validate all listed criteria
P26.06 | Performance · Repeatable hardware, OS, datasets, methodology and regression tracking | PENDING | — | — | — | Implement and validate all listed criteria
