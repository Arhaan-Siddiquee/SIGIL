# Contributing

Build from the [README](README.md). Use a small branch and include a regression test with each fix. State your OS, architecture, Rust version and the commands you ran. Exercise UI changes in a native window. Include reproduction steps and screenshots using a temporary project without private information.

Run formatting, strict Clippy, locked workspace tests and a release build. Keep external integration cases isolated from normal tests and document their prerequisites. Never mark a missing platform, external service or hardware test as passed. Update scope or state when evidence changes, then regenerate the ledger with `python3 scripts/matrix.py`.

Do not commit signing material, credentials, generated installers, editor history or user data. Keep dependencies compatible with redistribution and update the lockfile. See [SECURITY.md](SECURITY.md) for private reports.
