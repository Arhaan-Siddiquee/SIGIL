# SIGIL selection SDK v1

Open Automation in the desktop app. Enter the absolute path to [the included example](../extensions/upper), choose Load / update, enable it, select text and choose Apply. Unload removes the module from this session. The extension directory stays on disk. Repeat Load / update after editing. No remote installation or automatic updating is provided.

## Install a persistent copy in dev.6

1. In **Tools → Automation**, load a directory and review its name, description and selection access. **Session access** and **Apply** use the copy in memory. **Unload** drops it.
2. Choose **Install** to save a separate, disabled copy under the user profile. **Enable** grants selection access to that copy. Choose **Run installed** to transform the active selections or use **Extension / Upper** from the command palette for the example.
3. To replace a package, load a new build with exactly the same manifest name, select **Update installed copy** and confirm. Inspect the new digest and enable it again. A failed validation leaves the installed copy alone.
4. **Disable** revokes the grant. **Remove** requires confirmation and deletes only the installed package. Use **Refresh** to see changes made by another window.

Up to 32 packages live in `extensions-v1`. Each stores a JSON header, a newline and the compiled module. A BLAKE3 hash of the name determines the filename. SIGIL rechecks the module digest and manifest before use and rejects stale grants. The digest detects changes against the reviewed copy. It cannot establish publisher identity. Protect your local profile. A scan never runs the modules. Installation and loading validate the module in the restricted runtime. Each application starts a new instance. SDK v1 does not load a Wasm component or a WIT world.

## Create a transform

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

In dev.6 the **Run profile script** command reloads the saved script at each invocation. The workspace must be trusted. Only use scripts you have inspected. The GUI's **Run on selections** button evaluates the text in the panel, including unsaved changes. To assign shortcuts in your profile, use Settings or add entries to the existing keys table.

```toml
[keys]
"Extension / Upper" = "F4"
"Run profile script" = "F9"
```

Run `cargo test -p sigil-editor automation` for transform checks and `cargo test -p editor-services` for the bundled drivers.
