//! Opt-in, session-scoped automation for the user's own config.lua.
//! Treat scripts as trusted local code. The limits are for responsiveness.
use super::{CAP, profile_script, text};
use crate::{App, brand, commands};
use mlua::{Function, HookTriggers, Lua, LuaOptions, StdLib, Table, VmState};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Profile {
    pub(super) active: bool,
    pub(super) pending: Option<Arc<AtomicBool>>,
    pub(super) commands: Vec<(String, String)>,
    fingerprint: String,
}

struct Update {
    commands: Vec<(String, String)>,
    fingerprint: String,
    theme: Option<String>,
    message: Option<String>,
}

fn fingerprint(code: &str) -> String {
    blake3::hash(code.as_bytes()).to_hex().to_string()
}

fn load(code: &str, stop: Arc<AtomicBool>) -> Result<(Lua, Table), String> {
    let lua = Lua::new_with(
        StdLib::TABLE | StdLib::STRING | StdLib::UTF8 | StdLib::MATH,
        LuaOptions::default(),
    )
    .map_err(text)?;
    lua.set_memory_limit(16 * 1024 * 1024).map_err(text)?;
    for name in [
        "dofile",
        "loadfile",
        "load",
        "collectgarbage",
        "pcall",
        "xpcall",
        "print",
        "warn",
    ] {
        lua.globals().set(name, mlua::Value::Nil).map_err(text)?;
    }
    let start = Instant::now();
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(4096),
        move |_, _| {
            if stop.load(Ordering::Acquire) || start.elapsed() > Duration::from_millis(500) {
                return Err(mlua::Error::runtime("Profile automation interrupted"));
            }
            Ok(VmState::Continue)
        },
    )
    .map_err(text)?;
    let table = lua
        .load(code)
        .set_name("config.lua")
        .eval::<Table>()
        .map_err(text)?;
    Ok((lua, table))
}

fn definitions(table: &Table) -> Result<Vec<(String, String, Function)>, String> {
    let mut defs = Vec::new();
    if let Some(items) = table.get::<Option<Table>>("commands").map_err(text)? {
        for item in items.sequence_values::<Table>() {
            let item = item.map_err(text)?;
            let name = item.get::<String>("name").map_err(text)?;
            let key = item
                .get::<Option<String>>("key")
                .map_err(text)?
                .unwrap_or_default();
            let run = item.get::<Function>("run").map_err(text)?;
            if defs.len() >= 64
                || name.trim() != name
                || name.is_empty()
                || name.len() > 80
                || name.chars().any(char::is_control)
                || key.len() > 64
                || !commands::valid(&key)
                || defs
                    .iter()
                    .any(|(n, k, _)| *n == name || (!key.is_empty() && key == *k))
            {
                return Err("Invalid or duplicate Lua command or shortcut (maximum 64)".into());
            }
            defs.push((name, key, run));
        }
    }
    Ok(defs)
}

fn evaluate(
    code: &str,
    event: &str,
    filename: Option<String>,
    stop: Arc<AtomicBool>,
) -> Result<Update, String> {
    let (_lua, table) = load(code, stop)?;
    let commands = definitions(&table)?
        .into_iter()
        .map(|(name, key, _)| (format!("Lua / {name}"), key))
        .collect();
    let mut theme = table.get::<Option<String>>("theme").map_err(text)?;
    let mut message = None;
    if let Some(hooks) = table.get::<Option<Table>>("on").map_err(text)?
        && let Some(hook) = hooks.get::<Option<Function>>(event).map_err(text)?
        && let Some(reply) = hook.call::<Option<Table>>(filename).map_err(text)?
    {
        theme = reply
            .get::<Option<String>>("theme")
            .map_err(text)?
            .or(theme);
        message = reply.get::<Option<String>>("message").map_err(text)?;
    }
    if !matches!(
        theme.as_deref(),
        None | Some("Graphite" | "Paper" | "Contrast")
    ) {
        return Err("Expected Graphite, Paper or Contrast in config.lua".into());
    }
    if message
        .as_ref()
        .is_some_and(|s| s.len() > 512 || s.chars().any(char::is_control))
    {
        return Err("Hook messages must fit a single line of 512 bytes".into());
    }
    Ok(Update {
        commands,
        fingerprint: fingerprint(code),
        theme,
        message,
    })
}

fn transform(
    code: &str,
    name: &str,
    expected: &str,
    input: &[String],
    stop: Arc<AtomicBool>,
) -> Result<Vec<String>, String> {
    if fingerprint(code) != expected {
        return Err(
            "config.lua changed. Reload profile automation before running its commands.".into(),
        );
    }
    let (_lua, table) = load(code, stop.clone())?;
    let (_, _, run) = definitions(&table)?
        .into_iter()
        .find(|(n, _, _)| n == name)
        .ok_or("Unknown Lua command")?;
    let mut total = 0;
    input
        .iter()
        .enumerate()
        .map(|(i, s)| {
            if stop.load(Ordering::Acquire) {
                return Err("Cancelled".into());
            }
            let result = run.call::<String>((s.as_str(), i + 1)).map_err(text)?;
            total += result.len();
            if total > CAP {
                return Err("Lua selections exceed 2 MiB".into());
            }
            Ok(result)
        })
        .collect()
}

pub(super) fn run(
    name: &str,
    expected: &str,
    input: &[String],
    stop: Arc<AtomicBool>,
) -> Result<Vec<String>, String> {
    let code = profile_script(&brand::home().join("config.lua"))?;
    transform(&code, name, expected, input, stop)
}

impl App {
    pub(crate) fn disable_profile(&mut self) {
        let p = std::mem::take(&mut self.automation.profile);
        if let Some(stop) = p.pending {
            stop.store(true, Ordering::Release);
        }
        if p.active {
            self.cancel.store(true, Ordering::Release);
        }
        if self.cfg.profile_theme.take().is_some() {
            self.style_dirty = true;
        }
    }

    pub(crate) fn toggle_profile(&mut self) {
        if self.automation.profile.active {
            self.disable_profile();
            self.notice("Profile automation disabled");
        } else if self.trusted {
            self.automation.profile.active = true;
            self.profile_event("load", None);
        } else {
            self.notice("Trust the workspace before enabling config.lua");
        }
    }

    pub(crate) fn reload_profile(&mut self) {
        if self.automation.profile.active {
            self.profile_event("reload", None);
        } else {
            self.notice("Enable profile automation first");
        }
    }

    pub(crate) fn profile_event(&mut self, event: &'static str, path: Option<PathBuf>) {
        if !self.trusted
            || !self.automation.profile.active
            || path.as_ref().is_some_and(|p| !p.starts_with(self.root()))
        {
            return;
        }
        let filename = path.and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
        let stop = Arc::new(AtomicBool::new(false));
        if let Some(previous) = self.automation.profile.pending.replace(stop.clone()) {
            previous.store(true, Ordering::Release);
        }
        let queued = self.job(false, move || {
            if stop.load(Ordering::Acquire) {
                return Box::new(|_| {});
            }
            let result = profile_script(&brand::home().join("config.lua"))
                .and_then(|code| evaluate(&code, event, filename, stop.clone()));
            Box::new(move |app| {
                if !app.trusted || stop.load(Ordering::Acquire) {
                    return;
                }
                let p = &mut app.automation.profile;
                p.pending = None;
                match result {
                    Ok(update) => {
                        p.commands = update.commands;
                        p.fingerprint = update.fingerprint;
                        if app.cfg.profile_theme != update.theme {
                            app.cfg.profile_theme = update.theme;
                            app.style_dirty = true;
                        }
                        let log = format!("config.lua · {} commands · {event}", p.commands.len());
                        app.automation.log = log.clone();
                        if let Some(message) = update.message {
                            app.notice(message);
                        } else if matches!(event, "load" | "reload") {
                            app.notice(log);
                        }
                    }
                    Err(e) => {
                        app.disable_profile();
                        let msg = format!(
                            "Automation disabled · {}",
                            e.chars().take(512).collect::<String>()
                        );
                        app.automation.log = msg.clone();
                        app.notice(msg);
                    }
                }
            })
        });
        if !queued {
            self.disable_profile();
        }
    }

    pub(crate) fn profile_command(&mut self, name: &str) {
        let p = &self.automation.profile;
        if self.trusted && p.active && p.pending.is_none() {
            self.transform(super::Transform::Command(
                name.to_owned(),
                p.fingerprint.clone(),
            ));
        } else {
            self.notice("Profile automation disabled or reloading");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCRIPT: &str = r#"return { theme="Paper",
        on={save=function(file) return {theme="Contrast",message="Saved "..file} end},
        commands={{name="Convert",key="F9",run=function(s,i) return i..":"..s end}}}"#;

    #[test]
    fn commands_and_save_subscription() {
        let loaded = evaluate(SCRIPT, "load", None, Default::default()).unwrap();
        assert_eq!(loaded.theme.as_deref(), Some("Paper"));
        assert_eq!(loaded.commands, [("Lua / Convert".into(), "F9".into())]);
        let saved = evaluate(SCRIPT, "save", Some("δ.rs".into()), Default::default()).unwrap();
        assert_eq!(saved.theme.as_deref(), Some("Contrast"));
        assert_eq!(saved.message.as_deref(), Some("Saved δ.rs"));
        let result = transform(
            SCRIPT,
            "Convert",
            &saved.fingerprint,
            &["one".into(), "λ".into()],
            Default::default(),
        )
        .unwrap();
        assert_eq!(result, ["1:one", "2:λ"]);
        assert!(
            transform(
                "error('changed')",
                "Convert",
                &saved.fingerprint,
                &[],
                Default::default()
            )
            .unwrap_err()
            .starts_with("config.lua changed")
        );
    }

    #[test]
    fn rejects_invalid_profiles_and_cancels_loops() {
        for code in [
            "return {theme='Unknown'}",
            "return {commands={{name='bad',key='bogus',run=function() end}}}",
            "local c={name='twice',run=function() end};return {commands={c,c}}",
            "return {on={load=function() return {message=string.rep('a',513)} end}}",
            "return {commands={{name='No operation'}}}",
            "os.execute('exit')",
        ] {
            assert!(
                evaluate(code, "load", None, Default::default()).is_err(),
                "{code}"
            );
        }
        assert!(
            evaluate(
                "while true do end",
                "load",
                None,
                Arc::new(AtomicBool::new(true))
            )
            .is_err()
        );
    }
}
