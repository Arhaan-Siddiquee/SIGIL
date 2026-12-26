# Decisions
- SIGIL is the owner-selected name. Keep visible names in the app branding module, packaging metadata and site. Configuration uses a stable directory plus SIGIL_HOME override.
- Stable Rust, resolver 3. Pin resolved dependencies in the workspace lockfile. Isolate the comparison harness under validation.
- Compare standalone GPUI and egui/winit on wgpu. Use a single runtime renderer. Shape editor text with COSMIC Text to support complex scripts. Measure on the actual display backend before reporting timing.
- Shell commands require local approval. Trust is session-local and separate from merely opening a directory.
