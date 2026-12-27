# Verification boundaries

- The desktop is a development build. The [ledger](FEATURE_MATRIX.md) tracks missing software separately from hardware and permissions.
- Local Linux testing uses virtualized Mesa software Vulkan and authenticated X11. Physical GPU timing, battery, multi-monitor and screen reader coverage require other setups. This host refuses native LLDB launch via ptrace. Python debugpy works.
- Android builds and device checks need an installed SDK, a compatible JDK and a real device or emulator. No licenses were accepted. Apple app builds, signing and remote Mac testing need an authorized Mac with Xcode, host keys and provisioning. Building the editor on macOS does not verify an iOS project.
- Provider inference and credential-store integration need a configured endpoint or authorized local model. Tests used local protocol peers and an installed MCP server. No external model prompt was sent.
- There are no Windows code-signing, Apple Developer ID or notary credentials in this project. Hosted CI can verify only the named runners. Consumer Windows 10/11, Intel macOS and ARM Linux require separate coverage.
- The GitHub policy check reported maintenance warnings for paste, ttf-parser, zbus_names, zvariant and zvariant_derive. Track upstream migration and review transitive licenses. The SQLite advisory that failed the previous check was addressed without an ignore rule.
