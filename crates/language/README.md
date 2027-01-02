# Syntax and developer services

Open a source file. The **Language** panel exposes the Tree-sitter outline and selection expansion. The parser runs in the background with one pending snapshot and an incremental tree for the current document. Files over 2 MiB keep plain editing and skip syntax and LSP text sync. Notebook workers can use `highlight_block` with UTF-8 byte ranges.

After trusting the workspace, review the executable and JSON argument array in **Launcher**. **Start session** starts a local stdio process. A server, adapter or build launcher runs with your account permissions and can load project code and contact the network. No executable is installed by the editor. Windows users can launch `node.exe` with an absolute JS entry point when a package supplies only a command script.

- **Language** displays server-advertised operations. Review changes before applying them to the open document. Revisions must match. For references, multi-file rename and code actions, choose **Open editable excerpts**. Review the source buffers in Search, edit individual excerpts if needed and choose **Review**. Check each file and hunk before writing. Unchecked changes are discarded on write. Partial renames can break code, so run the project checks after saving. Use the grouped undo before making further changes to those files.
- **Debug** starts the adapter separately from the program. Toggle breakpoints, review the launch or attach JSON, then choose **Launch** or **Attach**. Use a compiled binary with LLDB. Expressions can run code in the debuggee.
- **Build** uses an explicitly configured stdio BSP launcher. Inspect discovered targets before starting compile, run or test requests.

## TypeScript launchers

In a trusted JS or TS workspace open **Language → Launcher → TypeScript server** to fill in the executable and arguments. Review the fields and select **Start session** separately. This does not install packages, start a process automatically or change your saved settings. With TypeScript 7, choose **native**. With a separate typescript-language-server, use a TypeScript version containing tsserver. We tested TypeScript 5.9.3 with typescript-language-server 6.1.0. That server failed to initialize with TypeScript 7.1.2 alone.

To keep the native setting, put the following in your own `servers.toml`. Use the same fields under `language.typescriptreact`, `language.javascript` or `language.javascriptreact` for other file types.

```toml
[language.typescript]
program = "tsc"
args = ["--lsp", "--stdio"]
```

With TypeScript 7.1.2 on PATH, `cargo test --locked -p editor-language --lib live::native_typescript_workspace -- --ignored --exact` exercises cross-file references, a rename preview, refusal when a file is dirty, commit, compilation and grouped undo. For Go, `live::go_symbols` checks that an actual gopls updates positions and names after a buffer change.

## Configuration

Use `servers.toml` in the platform config directory under `sigil`, or in `SIGIL_HOME` when set. Use **Reload servers.toml** and restart affected sessions. Workspace overrides use the exact absolute root. Additional roots explicitly expand server access. Keep secrets out of the file.

```toml
[language.rust]
program = "rust-analyzer"
args = []
options = { checkOnSave = false }

[debug.python]
program = "python3"
args = ["-m", "debugpy.adapter"]

[workspace."/absolute/project".typescript]
program = "typescript-language-server"
args = ["--stdio"]

[build.java]
program = "sbt"
args = ["-bsp"]
```

## Verification

Tests ran on Debian 13 x86_64 with stable Rust 1.101.0. The normal library suite passed eight tests including Unicode edits, protocol framing and real parser fixtures covering Rust, C, C++, Go, Python, Java, Kotlin, Swift, JavaScript, TypeScript, JSX, TSX, HTML, CSS, JSON, YAML, TOML, Markdown, Bash and SQL. The HTML fixture also checked embedded JavaScript. Grammar fixtures establish syntax support only.

Six external test cases passed on the restarted Linux runner. Use equivalent local installations when the temporary test paths no longer exist. The table records the tested programs and scope.

| Case | Test executable or module | Observed |
| --- | --- | --- |
| rust_analyzer | `/home/agent/.cargo/bin/rust-analyzer` 1.101.0 | Rust symbols before and after an unsaved edit |
| clangd | `/tmp/lang-native/clangd/data/bin/clangd` 22.1.1 | C and C++ symbol updates |
| python_pyright | `/tmp/lang-node/node_modules/.bin/pyright-langserver` 1.1.414 | Python symbol updates |
| tsserver | `/tmp/lang-node/node_modules/.bin/typescript-language-server` 6.1.0 with TypeScript 5.9.3 and Node 24.24.0 | JS, JSX, TS, TSX symbols and TypeScript rename preview without a disk write |
| python_debugpy | `python3 -m debugpy.adapter`, Python 3.12.16, debugpy 1.8.23 under `/tmp/lang-dap` | Launch, breakpoint, stack, variables, watch, step, evaluate, continue and exit code 0 |
| bsp_with_rustc | `python3 crates/language/tests/bsp_fixture.py` launched by the test | Test BSP peer, target discovery and actual rustc metadata compilation. Third-party build servers remain unverified. |

Reproduce those six cases from the workspace root after installing the tools. The optional directories below are specific to this test environment.

```sh
export PATH="/tmp/lang-native/clangd/data/bin:/tmp/lang-node/node_modules/.bin:$PATH"
export PYTHONPATH=/tmp/lang-dap
export CARGO_NET_OFFLINE=true
cargo test -p editor-language --lib
for case in rust_analyzer clangd python_pyright tsserver python_debugpy bsp_with_rustc
do
  cargo test -p editor-language --lib "live::$case" -- --ignored --exact || exit 1
done
```

**Native debug is blocked on this host.** The `native_lldb` case compiled C with GCC 14.2.0 and initialized `/tmp/lldb/usr/lib/llvm-19/bin/lldb-dap` 19.1.7. The first launch failed with `ptrace failed: Operation not permitted`. Rerun on a host permitting native debugging. On a separate GitHub-hosted Ubuntu 24.04 runner, [native_lldb](https://github.com/Arhaan-Siddiquee/SIGIL/actions/runs/52084606361/job/161049080605) passed C and Rust launch, breakpoint, variable, stack, step and continue assertions using LLDB 18. A separate rerun passed HTML, CSS and JSON against vscode-langservers-extracted 4.10.0 and YAML against yaml-language-server 2.0.0. Bash 5.8.1 initially returned no symbols while fetching workspace configuration. A bounded repeat of the actual request passed both original and edited symbol assertions. The separate native_compile_and_handshake case passed with both C and Rust, including standalone execution and LLDB-DAP initialization. To run the entire external suite, install all tools named in `src/live.rs` and use `cargo test -p editor-language --lib live:: -- --ignored`.

The Language panel shows simultaneous server progress, percentages and messages. Cancel task is available for cancellable work tokens. Request cancellation stays separate. File creation, rename, move and trash send matching post-operation notifications to running servers. Filters respect workspace boundaries, file or folder type, filename patterns and case sensitivity. Both static and dynamic registrations are supported. This covers operations inside SIGIL, excluding external filesystem monitoring and server edits before a move.

Completion previews retain numbered fields and repeated placeholders. See [keyboard editing](../../docs/KEYS.md). Signature help shows the active overload, parameter and documentation. Edits spanning separate roots, nested snippet expressions, variables and transforms, and additional server workflows still need work. Imported grammars use a separate helper. Built-in grammars still run on a thread in the editor process.

## Local server versions

The Linux Go symbol and incremental edit case passed with gopls 0.16.1 and Go 1.24.4. Verify that `go version` reports the Go toolchain. Some environments supply an unrelated executable called go. The Markdown test used Marksman 2026-12-18. For TOML, use the Taplo 0.10.0 release with LSP support. The npm CLI tested here lacked that feature. For SQL completion, install sql-language-server 1.7.1 and vscode-languageserver-protocol 3.17.5 under the same local npm prefix. A fresh install selecting protocol 3.18.7 failed to launch. Our SQL fixture uses a local JSON schema and makes no database connections.

## Language server review checks

SIGIL accepts text edits to existing local files under the active root. The protocol worker resolves UTF-16 ranges against normalized snapshots. Dirty or changed targets, overlapping edits, unknown versions, linked paths, annotated operations, file creation, renaming or deletion and server-initiated writes are refused. Results are limited to 512 files, 4,096 ranges and 32 MiB of source and replacement text with a 2 MiB limit per input. Servers may supply unversioned edits for closed documents. SIGIL checks for disk changes from preview through save. Inspect the proposed text because the server may have indexed an older version.

Run the following cases individually with the server executables on PATH. The two-file test uses TypeScript 5.9.3 and typescript-language-server 6.1.0, compiles the renamed project, and verifies byte-for-byte undo. The other cases used Marksman 2026-12-18, Taplo 0.10.0 and sql-language-server 1.7.1 with vscode-languageserver-protocol 3.17.5. SQL completion uses the server's JSON schema adapter offline.

```sh
for case in typescript_workspace tsserver marksman taplo sql_completion
do
  cargo test --locked -p editor-language --lib "live::$case" -- --ignored --exact || exit 1
done
```

For the full desktop test on Linux, use an empty Xvfb display with default SIGIL fonts and scaling. Install xdotool, ImageMagick, English Tesseract, TypeScript and its language server, then run the following command. The script creates and trusts a temporary project and never touches an existing user profile.

```sh
xvfb-run -a -s '-screen 0 1400x900x24' python3 scripts/x11-rename.py target/release/sigil-editor
```
