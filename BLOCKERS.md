# Verification boundaries

- The desktop is a development build. The [ledger](FEATURE_MATRIX.md) tracks missing software separately from hardware and permissions.
- Local Linux testing uses virtualized Mesa software Vulkan and authenticated X11. Physical GPU timing, battery, multi-monitor and screen reader coverage require other setups. This host refuses native LLDB launch via ptrace. Python debugpy works. LLDB passed the same native launch test on GitHub Ubuntu for both C and Rust.
- A hosted JDK 17 and Android SDK 35 generated a debug APK and AAB. No device test, instrumentation or production signing has been performed. No SDK licenses were accepted on the owner’s behalf. Apple app builds, signing and remote Mac testing need an authorized Mac with Xcode, host keys and provisioning. Building the editor on macOS does not verify an iOS project.
- Provider inference and credential-store integration need a configured endpoint or authorized local model. Tests used local protocol peers and an installed MCP server. No external model prompt was sent.
- There are no Windows code-signing, Apple Developer ID or notary credentials in this project. Hosted CI can verify only the named runners. Consumer Windows 10/11, Intel macOS and ARM Linux require separate coverage.
- The GitHub policy check reported maintenance warnings for paste, ttf-parser, zbus_names, zvariant and zvariant_derive. Track upstream migration and review transitive licenses. The SQLite advisory that failed the previous check was addressed without an ignore rule.
