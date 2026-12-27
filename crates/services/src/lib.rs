//! Embedded Wasm reference extensions. The guest chooses a typed service code.
//! Host capability and input checks apply independently of the guest policy.
//! No guest has network, filesystem or shell imports.
mod database;
mod host;
mod ui;
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
pub use ui::Services;
use wasmi::{Config, Engine, Linker, Module, Store, StoreLimits, StoreLimitsBuilder};
const GUESTS: [(&str, &str); 3] = [
    (
        include_str!("../plugins/database.json"),
        include_str!("../plugins/database.wat"),
    ),
    (
        include_str!("../plugins/rest.json"),
        include_str!("../plugins/rest.wat"),
    ),
    (
        include_str!("../plugins/tests.json"),
        include_str!("../plugins/tests.wat"),
    ),
];

#[derive(Deserialize)]
struct Manifest {
    version: u8,
    title: String,
    capabilities: Vec<String>,
    fields: Vec<Field>,
    actions: Vec<String>,
}
#[derive(Deserialize)]
struct Field {
    key: String,
    label: String,
    #[serde(default)]
    initial: String,
    #[serde(default)]
    options: Vec<String>,
    #[serde(default)]
    rows: usize,
    #[serde(default)]
    when: String,
}
#[derive(Clone, Debug, Default)]
struct Request {
    plugin: usize,
    action: usize,
    values: BTreeMap<String, String>,
    root: PathBuf,
    page: usize,
}
impl Request {
    fn get(&self, key: &str) -> &str {
        self.values.get(key).map_or("", String::as_str)
    }
    fn route(&self, auth: Authorization) -> Result<u32, String> {
        let (raw, wat) = GUESTS.get(self.plugin).ok_or("Unknown extension")?;
        let manifest: Manifest = serde_json::from_str(raw).map_err(stringify)?;
        if manifest.version != 1 || self.action == 0 || self.action > manifest.actions.len() {
            return Err("Unsupported operation".into());
        }
        let mut flags = i32::from(auth.trusted) | (i32::from(auth.confirmed) << 1);
        let bytes = match self.plugin {
            0 => {
                if self.get("driver") == "PostgreSQL" {
                    flags |= 4
                }
                if auth.write {
                    flags |= 8
                }
                self.get("sql").len()
            }
            1 => host::expand(self, "body")?.len(),
            2 => {
                flags |= match self.get("driver") {
                    "Python unittest" => 4,
                    "Go" => 8,
                    "Cargo" => 0,
                    _ => return Err("Unknown test runner".into()),
                };
                self.get("test").len()
            }
            _ => return Err("Unknown extension".into()),
        };
        let mut cfg = Config::default();
        cfg.consume_fuel(true);
        let engine = Engine::new(&cfg);
        let module = Module::new(&engine, &wat::parse_str(wat).map_err(stringify)?[..])
            .map_err(stringify)?;
        if module.imports().next().is_some() {
            return Err("Imports denied".into());
        }
        let limits = StoreLimitsBuilder::new()
            .memory_size(65536)
            .table_elements(0)
            .tables(0)
            .instances(1)
            .memories(1)
            .build();
        let mut store = Store::new(&engine, limits);
        store.limiter(|s| s);
        store.set_fuel(8192).map_err(stringify)?;
        let guest = Linker::<StoreLimits>::new(&engine)
            .instantiate_and_start(&mut store, &module)
            .map_err(stringify)?;
        let route = guest
            .get_typed_func::<(i32, i32, i32), i32>(&store, "route")
            .map_err(stringify)?;
        let code = route
            .call(
                &mut store,
                (
                    self.action as i32,
                    flags,
                    i32::try_from(bytes).map_err(stringify)?,
                ),
            )
            .map_err(stringify)? as u32;
        let cap =
            match (self.plugin, code) {
                (0, 101..=103) => "sqlite",
                (0, 111..=113) => "psql",
                (1, 201..=207) => "curl",
                (2, 301..=303) => "cargo",
                (2, 311..=313) => "unittest",
                (2, 321..=323) => "go",
                _ => return Err(
                    "Extension denied the request. Check approval, size, body and required fields."
                        .into(),
                ),
            };
        if !auth.trusted
            || !auth.confirmed
            || !manifest.capabilities.iter().any(|c| c == cap)
            || code % 10 != self.action as u32
            || matches!(code, 103 | 113) && !auth.write
        {
            return Err("Host capability denied".into());
        }
        Ok(code)
    }
}
#[derive(Clone, Copy, Default)]
struct Authorization {
    trusted: bool,
    confirmed: bool,
    write: bool,
}
#[derive(Default, Debug)]
struct Output {
    text: String,
    columns: Vec<String>,
    rows: Vec<Vec<String>>,
    more: bool,
    tests: Vec<String>,
    links: Vec<(PathBuf, usize)>,
}
fn stringify(err: impl std::fmt::Display) -> String {
    err.to_string()
}
fn checked(root: &Path, relative: &Path) -> Result<PathBuf, String> {
    let root = root.canonicalize().map_err(stringify)?;
    if relative.is_absolute()
        || relative.components().any(|c| match c {
            std::path::Component::Normal(n) => n == ".git" || n.to_string_lossy().contains(':'),
            std::path::Component::CurDir => false,
            _ => true,
        })
    {
        return Err("Choose a workspace-relative path".into());
    }
    let joined = root.join(relative);
    let actual = if joined.exists() {
        joined.canonicalize().map_err(stringify)?
    } else {
        let parent = joined
            .parent()
            .ok_or("Missing parent directory")?
            .canonicalize()
            .map_err(stringify)?;
        parent.join(joined.file_name().ok_or("Missing name")?)
    };
    if !actual.starts_with(root)
        || actual != joined
        || std::fs::symlink_metadata(&joined).is_ok_and(|m| m.is_symlink())
    {
        return Err("Refusing a symlink or path outside the workspace".into());
    }
    Ok(actual)
}
fn run(
    req: &Request,
    auth: Authorization,
    stop: &std::sync::Arc<AtomicBool>,
) -> Result<Output, String> {
    if stop.load(Ordering::Acquire) {
        return Err("Cancelled".into());
    }
    let code = req.route(auth)?;
    match code {
        101..=113 => database::query(req, code, stop),
        201..=207 => host::send(req, code, stop),
        301..=323 => host::tests(req, code, stop),
        _ => Err("Unknown operation".into()),
    }
}

#[cfg(test)]
mod tests;
