# SIGIL selection SDK v1

Open Automation in the desktop app. Enter the absolute path to [the included example](../extensions/upper), choose Load / update, enable it, select text and choose Apply. Unload removes the module from this session. The extension directory stays on disk. Repeat Load / update after editing. No remote installation or automatic updating is provided.

Create a directory with these two plain-text files.

**extension.toml**

```toml
api = 1
name = "Underscores"
description = "Replace spaces with underscores"
capabilities = ["selection"]
```

**module.wat**

```wat
(module
  (func (export "map_scalar") (param i32) (result i32)
    (select (i32.const 95) (local.get 0)
      (i32.eq (local.get 0) (i32.const 32)))))
```

A binary module.wasm takes precedence over module.wat. The function receives one Unicode scalar value per call and returns one valid scalar. The only supported capability is selection. Imports are rejected. Each invocation uses a fresh Wasmi store with 4,000,000 fuel, at most one 8 MiB memory, one table of up to 4,096 elements and one instance. Cancellation is checked between scalars. Invalid scalars, traps and mismatched revisions prevent replacement. This core Wasm interface does not load WASI components.

## Host services and scripts

The three [bundled service extensions](../crates/services) have a separate internal API. They use native forms, guest action checks and host-side approval. User transforms cannot access those drivers.

Trusted Lua can define `function transform(text, index) return string.upper(text) end` in the Automation panel. Use Run on selections to evaluate the current script. Save and read transform.lua in the configuration directory. Treat Lua as code running with your own permissions. The transform path has execution limits but provides no security sandbox.

Run `cargo test -p sigil-editor automation` for transform checks and `cargo test -p editor-services` for the bundled drivers.
