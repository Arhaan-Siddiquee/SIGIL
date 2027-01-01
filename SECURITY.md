# Security and privacy

This is a development prerelease. Keep an independent backup of projects. For a suspected vulnerability use the [repository Security tab](https://github.com/Arhaan-Siddiquee/SIGIL/security) if private reporting is available. Otherwise contact the maintainer through the public profile to request a private channel. Do not post exploit details, credentials, private files, logs with personal paths or sensitive project names in public issues.

## Data and network

Ordinary local editing requires no account, server connection, online version check or subscription. There is no first-party telemetry, advertising, repository upload or automatic crash upload. The desktop stores settings, session paths, recovery text and optional persistent history in the OS configuration directory under sigil or SIGIL_HOME. Protect this directory like your source folders. Agent history is optional plaintext. HTTP agent credential storage uses OS facilities where available. Do not put secrets in command arguments, profiles or task files.

Trust is an execution decision. Read project scripts before enabling it. External commands retain the user's operating system permissions. Disabling trust cannot retract data already sent, undo committed operations or reliably stop detached processes.

Component | Possible network use
---|---
Git, shell, tasks, notebooks and Lua | Remotes, credential helpers, hooks, user commands, dependency resolution and arbitrary trusted scripts
Language servers, build servers and debug adapters | Project configuration and tool-specific telemetry, dependency downloads or debugger traffic
Web previews and SDKs | Dev servers, subresources, platform updates and package downloads
Mac bridge | User-selected SSH host, incremental file sync and artifacts. Provision host keys and review excludes before sending
Native grammars | Trusted local libraries can access the network and files with the user's permissions. SIGIL loads them in separate processes during explicit installation, checks and trusted document highlighting
Local WebAssembly transforms | No imports, no filesystem, network or process API
Bundled services | Explicit HTTP(S) destinations, PostgreSQL and project test commands after review
Agents | Selected endpoint or program after context preview and approval. External programs can access files and network independently. Secret filters are incomplete
Opt-in updates | Local folder or manually requested HTTPS downloads from GitHub and its asset hosts through system curl. No periodic requests
Website | Vercel static hosting, public GitHub release discovery and GitHub-hosted downloads

## Verification boundary

Compare each package against the published SHA-256 and inspect the corresponding software bill of materials. Checksums detect accidental changes but do not authenticate the publisher. Windows and Linux artifacts are unsigned. The macOS build path uses an ad hoc signature unless owner credentials are supplied. No automated updater is enabled. Manual upgrades require a verified download and backup.

The Linux offline smoke test observes dynamically linked connect, sendto and sendmsg and permits local display transport. It does not cover direct syscalls or all third-party libraries. Untrusted native grammar isolation, comprehensive log redaction, OS publisher signing, reproducible builds and system installer rollback remain open. See [the ledger](FEATURE_MATRIX.md).

## Linux accessibility dependency

Linux prereleases through dev.7 include older zbus code. The dev.3 compatibility change covered [RUSTSEC-2026-0724](https://rustsec.org/advisories/RUSTSEC-2026-0724.html). The dev.8 branch now uses upstream 5.19.3 for [RUSTSEC-2026-0752](https://rustsec.org/advisories/RUSTSEC-2026-0752.html) and [RUSTSEC-2026-0740](https://rustsec.org/advisories/RUSTSEC-2026-0740.html) and zvariant 5.15.2 for [RUSTSEC-2026-0741](https://rustsec.org/advisories/RUSTSEC-2026-0741.html). Existing published packages do not gain these fixes automatically.

## Local extension grants

Dev.6 stores local extension copies and grants in the profile. Install and update start disabled. The user enables selection access separately. An enabled transform runs on request. The host checks its manifest and BLAKE3 digest before passing selections to the isolated guest and again before returning a result. Grant changes in another window require a refresh to update the list. A writable profile is a trust boundary. Keep it outside untrusted repositories. The transform.lua command runs explicitly. In dev.8, a separate config.lua can subscribe to profile events only after workspace trust and explicit session activation. Keep both files under your control.

## Local event journal

In dev.6 source, the top-level TOML setting `log_days` defaults to 0. It accepts 1–90 days when enabled. SIGIL records an epoch timestamp and a fixed event code for session startup, local file problems, recovery, settings rejection, conflicts and interrupted workers. No arbitrary error strings, workspace paths, document names, selections, shell output, credentials or identifiers can be supplied to the event sink. Data stays in `diagnostics-v1.log` in the profile and is never automatically sent elsewhere. Crash recovery files and session paths remain separate.

The journal retains at most 512 events. It prunes old entries on the next logged event or reading the enabled journal. Setting zero stops future recording and preserves any existing log. Use **Settings → Local diagnostics → View or clear log** to inspect entries and confirm deletion. A second writer, malformed log, link or oversized data can cause a record to be dropped. There is no background log server. The journal is intended for local troubleshooting and does not provide a complete audit trail.

## Manual updates

The dev.8 update path reads the local profile's separate updates.toml. Importing normal settings cannot set its publisher key. Opening the panel makes no update request. Checking and fetching are separate actions. Keep the profile outside untrusted folders. Local folders on network mounts can use the network.

Verification uses ed25519-dalek strict signature checks before parsing the JSON, an exact product and schema, OS and architecture selection, channel and version checks, a maximum 90-day validity interval and a 512 MiB artifact limit. The signed package length and SHA-256 must match. The publisher key is independent of Authenticode and Developer ID. No production key is configured. See [publisher and recovery steps](packaging/README.md#signed-update-feeds-in-dev8).

A compromised signing key or a writable local profile can break this trust boundary. The client rejects versions below the running binary but lacks a separate key rotation or transparency service. Use an authenticated channel to replace the key after a suspected compromise. Rollback explicitly restores an older local image and can restore security issues.
