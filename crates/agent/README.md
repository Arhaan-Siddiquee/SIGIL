# Optional agents

Agents start disabled. Trust the workspace, open **Agents**, choose a provider and configure the requested program or endpoint. **Prepare local preview** runs locally. Inspect the exact context and destination, then approve once to launch or send. There is no automatic repository scan for prompt content.

- **Ollama** uses the full chat URL, normally `http://127.0.0.1:11434/api/chat`. **OpenAI-compatible** uses a full chat-completions URL. Enter the installed or hosted model ID. Both use a separately installed `curl` with streaming, no redirect following and HTTP limited to loopback. HTTP credentials, when enabled, are requested from the OS store for that endpoint. Linux uses a kernel keyring and the key may expire with the login session. There is no plaintext fallback.
- **Claude Code**, **Codex CLI**, **ACP** and **External stdin agent** start an explicitly approved installed program in a temporary directory. ACP uses stdio protocol v1. A stdin agent receives one JSON prompt on stdin and returns text on stdout. Programs retain your account permissions, inherited environment and independent network behavior. Only launch programs and arguments you trust. The temporary directory provides no security sandbox.
- **MCP** offers resource and tool discovery, resource reads and explicitly approved tool calls. Enter JSON parameters, inspect the preview and approve that operation. Reverse filesystem, tool execution and permission requests are declined. MCP output is displayed locally.
- **Propose edits** asks for a JSON answer and exact replacements. Every change must match a unique occurrence inside an approved excerpt. Review proposals in the editable search view before saving. Invalid paths, overlapping edits and ambiguous source matches reject the proposal.

Choose an active selection, the active file, or explicit workspace-relative paths. The context builder checks ignore rules, including `.sigilignore`, rejects symlinks and sensitive names, and screens for common secret patterns. Screening cannot detect every secret. Review all text before transmitting. Limits are 12 files, 1 MiB per source, 1–512 KiB for the prompt and 1 MiB for the response. Cancel stops the local transport. A provider may retain an already transmitted request or continue billing it.

**Save local profile** stores settings in `agent.toml` under the platform config directory's `sigil` folder or `SIGIL_HOME`. Keep credentials out of executable arguments and profile fields. Local conversation persistence is opt-in plaintext under `conversations/`. Including conversation history in a prompt requires separate selection. Disabling future saves leaves prior files intact.

## Verification

Debian 13 x86_64, stable Rust 1.101.0. All ten tests passed with `curl` 8.14.1, Node 24.24.0 and the external `@modelcontextprotocol/server-filesystem` 2.6.0 program. The default suite omits the MCP test. The installed binary was under `/tmp/sigil-mcp/node_modules/.bin` on the test runner.

```sh
cargo test -p editor-agent --lib
PATH="/tmp/sigil-mcp/node_modules/.bin:$PATH" cargo test -p editor-agent --lib -- --include-ignored
cargo clippy -p editor-agent --all-targets -- -D warnings
```

The tests exercised a real MCP subprocess listing tools and reading one temporary file, real stdin subprocesses and cancellation, 1,500 lines with a hidden panel, local HTTP stream fixtures for both formats, Unicode selection scoping, two-file proposal validation, disabled defaults, ignore rules, context limits, profile privacy and endpoint restrictions. The HTTP fixtures do not perform inference. No cloud account or model was contacted.

Live Ollama, external model endpoints, Codex, Claude Code, ACP, OS keyring persistence and non-Linux behavior remain unverified. Prompt tasks operate through a panel. Inline ghost text, automatic tool chaining and persistent remote agent sessions are outside the current implementation.

## Local inference through the desktop

The separate dev.4 X11 test used llama.cpp b13368 and Qwen2.5-Coder-0.5B-Instruct Q4_K_M (GGUF SHA-256 `1d9614638d18024d0fbb36575a15f1302a3adf044df10345688ec4f6e1c4ff32`). Neither ships with SIGIL. Use a private Xvfb display with xdotool, ImageMagick, Tesseract with English data, Python 3 and curl. Supply your own trusted server binary and model.

```sh
xvfb-run -a -s '-screen 0 1400x900x24' bash validation/agent/x11-local.sh /absolute/llama-server /absolute/model.gguf target/release/sigil-editor
```

The server listens only on loopback in offline mode. The schema sets a response format with no paths or replacements included. The test checks a local context preview, requests edits to two temporary files and checks both originals before approval. It changes the second proposal in the editor, writes the changes, compares both files with the expected bytes and undoes the grouped write. It also checks that no conversation directory appeared. This test is specific to the supplied model, generation settings and desktop geometry.
