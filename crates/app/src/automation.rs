use super::*;
use crate::storage::Reply;
use command_group::CommandGroup;
use serde::Deserialize;
use std::{
    fs,
    io::{Read, Write},
    process::{Command, Stdio},
    thread,
};
use wasmi::{Config, Engine, Linker, Module, Store, StoreLimits, StoreLimitsBuilder};
mod profile;
mod registry;

const CAP: usize = 2 * 1024 * 1024;
fn text(e: impl ToString) -> String {
    e.to_string()
}
fn read(mut f: impl Read) -> Result<Vec<u8>, String> {
    let mut v = Vec::new();
    f.by_ref()
        .take((CAP + 1) as u64)
        .read_to_end(&mut v)
        .map_err(text)?;
    if v.len() > CAP {
        return Err("Output exceeds 2 MiB".into());
    }
    Ok(v)
}
pub fn run(cmd: &mut Command, input: &str, cancel: &AtomicBool) -> Result<String, String> {
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled".into());
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .group_spawn()
        .map_err(text)?;
    let mut stdin = child.inner().stdin.take().ok_or("No stdin")?;
    let stdout = child.inner().stdout.take().ok_or("No stdout")?;
    let stderr = child.inner().stderr.take().ok_or("No stderr")?;
    let src = input.as_bytes().to_vec();
    let (tx, rx) = std::sync::mpsc::channel();
    let tx2 = tx.clone();
    thread::spawn(move || {
        let _ = stdin.write_all(&src);
    });
    thread::spawn(move || {
        let _ = tx.send((true, read(stdout)));
    });
    thread::spawn(move || {
        let _ = tx2.send((false, read(stderr)));
    });
    let start = Instant::now();
    let mut out = None;
    let mut err = None;
    loop {
        while let Ok((stdout, result)) = rx.try_recv() {
            if stdout {
                out = Some(result)
            } else {
                err = Some(result)
            }
        }
        if cancel.load(Ordering::Acquire) || start.elapsed() > Duration::from_secs(15) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Cancelled or timed out after 15 s".into());
        }
        if out.is_some()
            && err.is_some()
            && let Some(status) = child.try_wait().map_err(text)?
        {
            let errors = err.take().unwrap()?;
            if !status.success() {
                return Err(format!("{status} · {}", String::from_utf8_lossy(&errors)));
            }
            return String::from_utf8(out.take().unwrap()?).map_err(text);
        }
        thread::sleep(Duration::from_millis(12));
    }
}
fn shell(root: &Path, script: &str) -> Command {
    #[cfg(windows)]
    let mut cmd = Command::new(std::env::var_os("SIGIL_SHELL").unwrap_or("powershell.exe".into()));
    #[cfg(not(windows))]
    let mut cmd = Command::new(std::env::var_os("SIGIL_SHELL").unwrap_or("/bin/sh".into()));
    #[cfg(windows)]
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", script]);
    #[cfg(not(windows))]
    cmd.args(["-c", script]);
    cmd.current_dir(root);
    cmd
}
fn lua_transform(
    code: &str,
    input: &[String],
    stop: Arc<AtomicBool>,
) -> Result<Vec<String>, String> {
    use mlua::{HookTriggers, Lua, VmState};
    let lua = Lua::new();
    lua.set_memory_limit(16 * 1024 * 1024).map_err(text)?;
    let start = Instant::now();
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(5000),
        move |_, _| {
            if stop.load(Ordering::Acquire) || start.elapsed() > Duration::from_millis(750) {
                return Err(mlua::Error::runtime("Lua interrupted"));
            }
            Ok(VmState::Continue)
        },
    )
    .map_err(text)?;
    lua.load(code)
        .set_name("transform.lua")
        .exec()
        .map_err(text)?;
    let f: mlua::Function = lua.globals().get("transform").map_err(text)?;
    let mut bytes = 0;
    input
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let next = f.call::<String>((s.as_str(), i + 1)).map_err(text)?;
            bytes += next.len();
            if bytes > CAP {
                return Err("Script output exceeds budget".into());
            }
            Ok(next)
        })
        .collect()
}
#[derive(Clone, Default, Deserialize, Debug, serde::Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Extension {
    api: u32,
    name: String,
    capabilities: Vec<String>,
    #[serde(default)]
    description: String,
}
#[derive(Default)]
pub struct Automation {
    profile: profile::Profile,
    path: String,
    enabled: bool,
    manifest: Option<Extension>,
    module: Vec<u8>,
    script: String,
    log: String,
    installed: registry::Library,
    loading: bool,
}
fn load_extension(dir: &Path) -> Result<(Extension, Vec<u8>), String> {
    let read_file = |name: &str| -> Result<Vec<u8>, String> {
        let p = dir.join(name);
        if p.is_symlink() || !p.is_file() {
            return Err(format!("Invalid file {name}"));
        }
        read(fs::File::open(p).map_err(text)?)
    };
    let manifest: Extension =
        toml::from_str(&String::from_utf8(read_file("extension.toml")?).map_err(text)?)
            .map_err(text)?;
    registry::validate(&manifest)?;
    let module = if dir.join("module.wasm").exists() {
        read_file("module.wasm")?
    } else {
        wat::parse_bytes(&read_file("module.wat")?)
            .map_err(text)?
            .into_owned()
    };
    if module.len() > CAP {
        return Err("Compiled module exceeds 2 MiB".into());
    }
    wasm_transform(&module, &[], &AtomicBool::new(false))?;
    Ok((manifest, module))
}
fn wasm_transform(
    bytes: &[u8],
    input: &[String],
    stop: &AtomicBool,
) -> Result<Vec<String>, String> {
    let mut cfg = Config::default();
    cfg.consume_fuel(true);
    let engine = Engine::new(&cfg);
    let module = Module::new(&engine, bytes).map_err(text)?;
    if module.imports().next().is_some() {
        return Err("Extension imports are denied".into());
    }
    let limits = StoreLimitsBuilder::new()
        .memory_size(8 * 1024 * 1024)
        .table_elements(4096)
        .tables(1)
        .memories(1)
        .instances(1)
        .trap_on_grow_failure(true)
        .build();
    let mut store = Store::new(&engine, limits);
    store.limiter(|s| s);
    store.set_fuel(4_000_000).map_err(text)?;
    let instance = Linker::<StoreLimits>::new(&engine)
        .instantiate_and_start(&mut store, &module)
        .map_err(text)?;
    let transform = instance
        .get_typed_func::<i32, i32>(&store, "map_scalar")
        .map_err(text)?;
    input
        .iter()
        .map(|s| {
            s.chars()
                .map(|ch| {
                    if stop.load(Ordering::Acquire) {
                        return Err("Extension cancelled".to_owned());
                    }
                    let next = transform.call(&mut store, ch as i32).map_err(text)?;
                    char::from_u32(next as u32)
                        .ok_or_else(|| "Invalid Unicode scalar returned".into())
                })
                .collect()
        })
        .collect()
}
fn profile_script(path: &Path) -> Result<String, String> {
    if !path.symlink_metadata().map_err(text)?.is_file() {
        return Err("Expected a regular Lua file in the profile.".into());
    }
    String::from_utf8(read(fs::File::open(path).map_err(text)?)?).map_err(text)
}
enum Transform {
    Pipe(String),
    Script(String),
    Profile,
    Command(String, String),
    Wasm(Vec<u8>),
    Installed(registry::Entry),
}
impl App {
    pub(crate) fn run_profile_script(&mut self) {
        self.transform(Transform::Profile);
    }
    pub fn pipe(&mut self, cmd: &str) {
        if !cmd.trim().is_empty() {
            self.transform(Transform::Pipe(cmd.into()))
        }
    }
    fn transform(&mut self, mode: Transform) {
        let root = self.root();
        if !self.trusted
            && matches!(
                mode,
                Transform::Pipe(_)
                    | Transform::Script(_)
                    | Transform::Profile
                    | Transform::Command(..)
            )
        {
            self.notice("Trust the workspace before running local commands.");
            return;
        }
        let Some(t) = self.tabs.get(self.current) else {
            return;
        };
        if t.page.is_some()
            || t.buf.selections.len() > 512
            || t.buf
                .selections
                .iter()
                .map(|s| s.range().len())
                .sum::<usize>()
                > CAP / 4
        {
            self.notice("Requires editable selections under 512 Ki characters and 512 cursors");
            return;
        }
        let rev = t.buf.id();
        let id = t.id;
        let ss = t.buf.selections.clone();
        let input = t.buf.selection_texts();
        let cancel = self.cancellation();
        self.job(false, move || {
            let result = match mode {
                Transform::Pipe(cmd) => {
                    let mut sum = 0;
                    input
                        .iter()
                        .map(|s| {
                            let v = run(&mut shell(&root, &cmd), s, &cancel)?;
                            sum += v.len();
                            if sum > CAP {
                                return Err("Pipe results exceed budget".into());
                            }
                            Ok(v)
                        })
                        .collect()
                }
                Transform::Script(code) => lua_transform(&code, &input, cancel.clone()),
                Transform::Profile => profile_script(&brand::home().join("transform.lua"))
                    .and_then(|code| lua_transform(&code, &input, cancel.clone())),
                Transform::Command(name, hash) => {
                    profile::run(&name, &hash, &input, cancel.clone())
                }
                Transform::Wasm(bytes) => wasm_transform(&bytes, &input, &cancel),
                Transform::Installed(entry) => {
                    registry::apply(&brand::home(), &entry, &input, &cancel)
                }
            };
            Box::new(move |app| match result {
                Err(e) => {
                    app.automation.log = e.clone();
                    app.notice(e)
                }
                Ok(output) => {
                    if let Some(t) = app
                        .tabs
                        .iter_mut()
                        .find(|t| t.id == id && t.buf.id() == rev && t.buf.selections == ss)
                        && !cancel.load(Ordering::Acquire)
                    {
                        t.buf.replace_selections(&output);
                        t.focus();
                        app.automation.log = format!("Applied to {} selections", output.len());
                    } else {
                        app.notice("Document changed or command cancelled. Results discarded.")
                    }
                }
            })
        });
    }
    pub fn automation_panel(&mut self, ui: &mut egui::Ui) {
        let mut op = None;
        let mut change = None;
        egui::ScrollArea::vertical().show(ui,|ui|{
            ui.horizontal_wrapped(|ui|{
                if ui.button("Pipe selections").clicked(){self.ask("Pipe")}
                if ui.button("Cancel current transform").clicked(){self.cancel.store(true,Ordering::Release)}
            });
            ui.separator();ui.strong("Local WebAssembly extension");
            let a=&mut self.automation;
            ui.horizontal_wrapped(|ui|{
                ui.add(egui::TextEdit::singleline(&mut a.path).hint_text("Extension directory"));
                if ui.add_enabled(!a.loading, egui::Button::new("Load / update")).clicked(){op=Some(0)}
                if a.loading {ui.label("Checking module…");}
            });
            if let Some(ext)=&a.manifest{
                ui.horizontal_wrapped(|ui|{
                    ui.label(&ext.name);ui.label(&ext.description);ui.weak("Selection access only");
                    ui.checkbox(&mut a.enabled,"Session access");
                    if ui.add_enabled(a.enabled,egui::Button::new("Apply")).clicked(){op=Some(1)}
                    if ui.button("Unload").clicked(){op=Some(2)}
                });
            }
            change=a.installed.show(ui,a.manifest.as_ref(),&a.module);
            if !a.log.is_empty() {ui.monospace(&a.log);}
            ui.separator();
            ui.strong("Profile automation · config.lua");
            ui.weak("Enable your own commands and hooks for this trusted session. Reload on focus, file open and save.");
            ui.horizontal_wrapped(|ui| {
                let label=if a.profile.active {"Disable automation"} else {"Enable automation"};
                if ui.add_enabled(self.trusted,egui::Button::new(label)).clicked(){op=Some(7)}
                if ui.add_enabled(a.profile.active,egui::Button::new("Reload automation")).clicked(){op=Some(8)}
                if a.profile.pending.is_some() {ui.label("Reading config.lua…");}
            });
            ui.separator();
            ui.strong("Trusted Lua");
            ui.weak("Code runs locally with your permissions. Define function transform(text, index) and return a string. Every run reloads this source.");
            ui.add(egui::TextEdit::multiline(&mut a.script).code_editor().desired_width(f32::INFINITY).desired_rows(4));
            ui.horizontal_wrapped(|ui|{
                if ui.button("Read transform.lua").clicked(){op=Some(3)}
                if ui.button("Save transform.lua").clicked(){op=Some(4)}
                if ui.add_enabled(self.trusted,egui::Button::new("Run on selections")).clicked(){op=Some(5)}
                if ui.add_enabled(self.trusted,egui::Button::new("Run profile script")).on_hover_text("Read the saved transform.lua from disk and run it on the selection").clicked(){op=Some(6)}
            });
        });
        if let Some(action) = change {
            self.registry_action(action);
        }
        let p = brand::home().join("transform.lua");
        match op {
            Some(0) => {
                self.automation.installed.clear_confirmation();
                let path = PathBuf::from(&self.automation.path);
                self.automation.loading = self.job(false, move || {
                    let r = load_extension(&path);
                    Box::new(move |app| {
                        let a = &mut app.automation;
                        a.installed.clear_confirmation();
                        a.loading = false;
                        match r {
                            Ok((ext, bytes)) => {
                                a.module = bytes;
                                a.manifest = Some(ext);
                                a.enabled = false;
                                a.log = "Loaded. Review and enable to grant access.".into()
                            }
                            Err(e) => {
                                a.manifest = None;
                                a.enabled = false;
                                a.module.clear();
                                a.log = e;
                            }
                        }
                    })
                });
            }
            Some(1) => self.transform(Transform::Wasm(self.automation.module.clone())),
            Some(2) => {
                self.automation.installed.clear_confirmation();
                self.automation.manifest = None;
                self.automation.module.clear();
                self.automation.enabled = false;
            }
            Some(3) => {
                self.job(true, move || -> Reply {
                    match profile_script(&p) {
                        Ok(s) => Box::new(move |app| app.automation.script = s),
                        Err(e) => message(e),
                    }
                });
            }
            Some(4) => {
                let s = self.automation.script.clone();
                self.job(true, move || match config::atomic(&p, s.as_bytes()) {
                    Ok(()) => message("Saved trusted Lua"),
                    Err(e) => message(e),
                });
            }
            Some(5) => self.transform(Transform::Script(self.automation.script.clone())),
            Some(6) => self.run_profile_script(),
            Some(7) => self.toggle_profile(),
            Some(8) => self.reload_profile(),
            _ => (),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reload_lua() {
        let input = ["abc".to_owned()];
        for (f, expected) in [("upper", "ABC"), ("reverse", "cba")] {
            assert_eq!(
                lua_transform(
                    &format!("function transform(s) return s:{f}() end"),
                    &input,
                    Default::default()
                )
                .unwrap(),
                [expected]
            );
        }
    }
    #[test]
    fn limits() {
        for wat in [
            r#"(module (import "env" "net" (func)))"#,
            r#"(module(memory 256)(func(export "map_scalar")(param i32)(result i32)local.get 0))"#,
            r#"(module(func(export "map_scalar")(param i32)(result i32)(loop br 0) unreachable))"#,
        ] {
            assert!(
                wasm_transform(
                    &wat::parse_str(wat).unwrap(),
                    &["a".into()],
                    &AtomicBool::new(false)
                )
                .is_err()
            )
        }
    }
    #[test]
    fn example() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions/upper");
        let (_, bytes) = load_extension(&path).unwrap();
        assert_eq!(
            wasm_transform(&bytes, &["rust 🦀".into()], &AtomicBool::new(false)).unwrap(),
            ["RUST 🦀"]
        )
    }
    #[cfg(unix)]
    #[test]
    fn pipeline() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            run(
                &mut shell(dir.path(), "tr a-z A-Z"),
                "hello",
                &AtomicBool::new(false)
            )
            .unwrap(),
            "HELLO"
        );
        assert!(
            run(
                &mut shell(dir.path(), "echo error >&2; exit 7"),
                "",
                &AtomicBool::new(false)
            )
            .unwrap_err()
            .contains("error")
        );
    }
}
