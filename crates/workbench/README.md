# SIGIL workbench

Open a folder, inspect its contents and grant trust before using integrated tools. Trust applies to the whole root, its wrappers, hooks, scripts and build tools. Closing a panel leaves jobs running. **Stop** cancels a task. Switching roots or revoking trust requests cancellation of the old workspace's jobs. Unsandboxed tools inherit your local permissions and may contact external services.

## Terminal and Git

- **Terminal** starts a shell only on **+ Shell**. It uses portable-pty for the PTY and vt100 for screen state, with direct egui cell painting. Eight sessions, a two-way split and 2,048 lines of scrollback per session are supported. Drag to select, hold Shift to override mouse reporting, and Ctrl-click a path to open it relative to the original root. Review multiline pastes before sending.
- **Git** starts with **Refresh**. Open the actual repository root. **Live** refreshes every five seconds while status is visible. Enable **Keys** for J/K selection, S stage, U unstage, D diff, R refresh and Enter to open. Right-click a change for history or blame. Select changed lines in the diff to stage a subset. Git checks patch context. Rename-only, binary or mode changes require whole-file staging.
- **Prepare interactive rebase** accepts a base such as `HEAD~3`. Review ordering and pick/drop/fixup/squash actions. A clean working tree and unchanged HEAD are required. Merges are rejected. **Three sides** shows conflict bases and variants. Choose **Open working file** and **Resolve conflicts in this buffer**, or use **Edit → Resolve conflicts** on a file containing Git markers. Previous and Next move between blocks. Take ours, theirs, both (ours first) or the base if the merge includes a diff3 base. Each choice can be undone. Manual changes invalidate the scan. Save and stage separately after reviewing the entire file. After resolving every file, select **Continue merge**, **Continue cherry-pick** or **Continue rebase**, as appropriate. Confirm the command before continuing. Nested, malformed or non-text conflicts require manual attention. Network commands use configured Git helpers and disable terminal password prompts. Do not place tokens in URLs.

Git commands use the confirmed workspace. Starting SIGIL from another Git command no longer carries its alternate repository, worktree or index location into the Git panel. User shell sessions retain their normal environment. For **Clone into subfolder** and **Add worktree**, choose a new directory below the workspace. SIGIL rechecks the destination after confirmation and rejects existing folders, linked parents and Git metadata. Pull uses fast-forward only. If branches diverge, inspect the changes before merging.

## Module preferences

In a workspace with several projects, **Packs** lists discovered tools by folder. **Activate** and **Deactivate** apply until rescan. **Add pack** makes a pack available at the root for the session. To persist per-folder choices, append a table for an existing directory to the workspace's `.sigil/tasks.toml` and select **Rescan**. For example, if `apps/shop` has a package.json and Python scripts without a Python manifest, use

```toml
[modules."apps/shop"]
add_packs = ["Python"]
disabled_packs = ["Web"]
```

Other Web projects stay active. Module preferences merge with automatic discovery without running tools. Root-level `disabled_packs` applies everywhere. Use `.` for the workspace root, forward slashes for nested paths and no symlinks or parent traversal. Pack names are Rust, Go, Python, Maven, Gradle, CMake, Ninja, Make, Bazel, Shell, Web, Android, SwiftPM and Xcode. The scan accepts up to 128 configured folders, 512 pack entries, 16 directory levels and 60,000 filesystem entries.

## Tasks and packs

User settings live in `$SIGIL_HOME/tasks.toml` or the platform config directory under `sigil/tasks.toml`. The workspace file `.sigil/tasks.toml` adds or overrides task definitions. Profiles for shells and Macs are permitted only in user settings. Select **Rescan** to reload. Example workspace file

```toml
disabled_packs = ["Web"]

[tasks.check]
command = "cargo"
args = ["check", "--offline"]
cwd = "."
timeout_secs = 120

[tasks.test]
depends = ["check"]
command = "cargo"
args = ["test", "--offline"]
env = { RUST_BACKTRACE = "1" }
```

Tasks run argument arrays without implicit shell expansion. Dependencies run in order once, with cycle detection. Working directories must stay inside the root after resolving symlinks. The task output ring is bounded to 256 KiB. Live tasks occupy one of eight slots. File diagnostics link to the source file.

**Packs** reads manifests without launching tools. Select a module, inspect command arguments, then approve a run. Tool versions are queried only on request. The web pack chooses the manager from the lockfile or package metadata. Start the dev script and copy a detected loopback URL into the preview, or enter a URL manually. HMR is supplied by the project's dev server. Linux native preview requires GTK 3, WebKitGTK 4.1 and /usr/bin/python3. The macOS helper uses xcrun Swift with WKWebView. Windows requires PowerShell, WebView2 Runtime, and SIGIL_WEBVIEW2 pointing at the WebView2 .NET Framework SDK assemblies and matching WebView2Loader.dll. Preview windows run in their own processes.

The Android pack uses installed command-line tools. Set JAVA_HOME and ANDROID_HOME, use a Gradle wrapper where available, and enter a module, variant, serial or AVD as appropriate. Approve SDK licenses separately. Signing keys remain under the project's own control. No Android Studio installation is required.

## Mac profiles

First confirm a trusted host key and an SSH agent in OpenSSH. Create a dedicated remote project directory. Both sides need rsync for incremental file transfers. Example user settings

```toml
[shells]
login = ["/bin/bash", "-l"]

[macs.development]
host = "build-mac"
directory = "/Users/developer/Project"
artifact = "artifacts/Project.ipa"
```

Select the profile from SwiftPM or Xcode. Check the Mac, preview sync and verify exclusions before sending anything. The transfer excludes common private files and applies rsync exclusion filters from .gitignore and .sigilignore. These are rsync rules with different semantics from Git. It overwrites changed files without deleting extras. Artifact fetch skips existing files. Use a dedicated Mac directory per module. Cancel cuts the local SSH session. Check remote operations after a disconnect before retrying.

## Validation boundaries

Linux tests cover an interactive shell, terminal resize, a real full-screen vi save, Git fixtures including partial stage and rebase, cancellation, nested manifests, offline Cargo execution, task ordering, remote command quoting and preview URL checks. Run `cargo test -p editor-workbench -- --include-ignored` on Unix with vi supporting -u NONE and -i NONE. Linux WebKitGTK was also exercised manually under Xvfb.

Hosted Ubuntu additionally exercised Node, npm, Bash, Python, Go, Make, CMake, CTest and Ninja, plus Android debug APK and AAB generation using a Java activity, Gradle 8.11.1, AGP 8.9.2, SDK 35 and JDK 17. Run the ignored packs::integration cases with the indicated toolchains installed. Windows Server 2025 passed installed and portable keyboard edits. Mac editing, physical Android devices and remote Mac operation still need verification. Limitations include incomplete VT keyboard and style compatibility, no automatic server discovery beyond task output, no full visual merge editor, no Android project generator or Gradle model synchronization, and no remote DAP tunnel. Stopping commands cannot guarantee termination of detached daemons or disconnected remote processes.

The hosted Android emulator test uses a fresh API 34 AVD under KVM. The pack lists devices, installs the APK, launches the activity, runs AndroidJUnitRunner and stops the emulator. The harness checks UI text, Logcat and both JVM and instrumentation test XML. It uses an isolated runner with SDK license input closed. See [the workflow](../../.github/workflows/toolchains.yml).

The hosted macOS 15 test exercised SwiftPM build and test, enumerated simulators and cross-built a library with Xcode 16.4. Run `bash validation/apple/run.sh` from the checkout on a Mac with Xcode, XcodeGen and an iPhone simulator runtime to test a SwiftUI app. The script creates and removes a private simulator. On the hosted Mac it installed and launched the app and verified the SwiftUI view appeared on iOS 26.2. The test uses the desktop pack's scheme, build, boot, install, launch and shutdown actions. It checks a file created by the view's onAppear handler.
