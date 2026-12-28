//! Opt-in local diagnostics. Only fixed event codes can reach this sink.
//! Do not add arbitrary strings, paths, captured output or project identifiers.
use crate::{App, brand::home, config::atomic, storage::Reply};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Read},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

const NAME: &str = "diagnostics-v1.log";
const MAGIC: &str = "# SIGIL local diagnostics v1\n";
const KEEP: usize = 512;
const LIMIT: u64 = 32 * 1024;
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Event {
    SessionOpened,
    SettingsRejected,
    OpenFailed,
    UndoLoadFailed,
    SaveFailed,
    UndoStoreFailed,
    RecoveryAvailable,
    RecoveryFailed,
    RecoveryOpened,
    WorkerInterrupted,
    DiskConflict,
}

#[derive(Clone, Copy)]
enum Action {
    Record(Event),
    View,
    Clear,
}

fn invalid() -> io::Error {
    ErrorKind::InvalidData.into()
}

fn regular(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(m) if m.is_file() && m.len() <= LIMIT => Ok(true),
        Ok(_) => Err(invalid()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn journal(dir: &Path, days: u8, now: u64, action: Action) -> io::Result<String> {
    if days > 90 {
        return Err(invalid());
    }
    if days == 0 && matches!(action, Action::Record(_)) {
        return Ok(String::new());
    }
    if !dir.symlink_metadata()?.is_dir() {
        return Err(invalid());
    }
    let guard = dir.join("diagnostics-v1.lock");
    let mut options = OpenOptions::new();
    options.write(true);
    if !regular(&guard)? {
        options.create_new(true);
    }
    let lock = options.open(guard)?;
    lock.try_lock().map_err(io::Error::from)?;
    let file = dir.join(NAME);
    let mut entries = std::collections::VecDeque::new();
    let mut original = String::new();
    if regular(&file)? {
        File::open(&file)?
            .take(LIMIT + 1)
            .read_to_string(&mut original)?;
        if original.len() as u64 > LIMIT {
            return Err(invalid());
        }
        let lines = original.strip_prefix(MAGIC).ok_or_else(invalid)?;
        for line in lines.lines() {
            let (time, code) = line.split_once(' ').ok_or_else(invalid)?;
            let seconds = time.parse::<u64>().map_err(|_| invalid())?;
            let code: Event = serde_json::from_value(serde_json::Value::String(code.to_owned()))
                .map_err(|_| invalid())?;
            if days == 0 || now.saturating_sub(seconds) < u64::from(days) * 86400 {
                entries.push_back((seconds, code));
            }
        }
    }
    match action {
        Action::Clear => {
            if !original.is_empty() {
                fs::remove_file(file)?;
            }
            return Ok(String::new());
        }
        Action::Record(e) => entries.push_back((now, e)),
        Action::View => (),
    }
    while entries.len() > KEEP {
        entries.pop_front();
    }
    let mut clean = MAGIC.to_owned();
    for (seconds, event) in entries {
        use std::fmt::Write;
        let name = serde_json::to_value(event).map_err(|_| invalid())?;
        let event = name.as_str().ok_or_else(invalid)?;
        writeln!(clean, "{seconds} {event}").expect("formatting into a string");
    }
    if (!original.is_empty() && clean != original) || matches!(action, Action::Record(_)) {
        atomic(&file, clean.as_bytes())?;
    }
    Ok(clean[MAGIC.len()..].to_owned())
}

#[derive(Default)]
pub struct Diagnostics {
    pub days: u8,
    pub view: Option<String>,
    pub confirming: bool,
    pub error: bool,
}

impl App {
    fn diagnostic_job(&mut self, action: Action) {
        let days = self.diagnostics.days;
        self.job(true,move ||{
            let now=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
            let result=journal(&home(),days,now,action);
            Box::new(move |app|{
                match result {
                    Ok(text)=>{
                        app.diagnostics.error=false;
                        if !matches!(action,Action::Record(_)){
                            app.diagnostics.view=Some(text);
                            app.diagnostics.confirming=false;
                        }
                    }
                    Err(_)=>{
                        app.diagnostics.error=true;
                        if !matches!(action,Action::Record(_)){
                            app.notice("Local log unavailable. Check the profile for a busy, linked or invalid log file.");
                        }
                    }
                }
            })
        });
    }
    pub fn record(&mut self, event: Event) {
        if self.diagnostics.days > 0 {
            self.diagnostic_job(Action::Record(event));
        }
    }
    pub fn diagnostics_view(&mut self, ctx: &egui::Context) {
        if self.diagnostics.view.is_none() {
            return;
        }
        let mut open = true;
        let mut action = None;
        egui::Window::new("Local diagnostics")
            .open(&mut open)
            .default_width(445.)
            .show(ctx, |ui| {
                ui.weak(
                    "Unix time in seconds and event type. Stored locally in diagnostics-v1.log.",
                );
                ui.horizontal(|ui| {
                    if ui.button("Refresh").clicked() {
                        action = Some(Action::View);
                    }
                    if self.diagnostics.confirming {
                        if ui.button("Confirm deletion").clicked() {
                            action = Some(Action::Clear);
                        }
                        if ui.button("Cancel").clicked() {
                            self.diagnostics.confirming = false;
                        }
                    } else if ui.button("Clear log").clicked() {
                        self.diagnostics.confirming = true;
                    }
                });
                let text = self.diagnostics.view.as_deref().unwrap_or_default();
                if text.is_empty() {
                    ui.label("No recorded events.");
                } else {
                    egui::ScrollArea::vertical()
                        .max_height(310.)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(egui::RichText::new(text).monospace())
                                    .selectable(true),
                            );
                        });
                }
            });
        if let Some(a) = action {
            self.diagnostic_job(a);
        }
        if !open {
            self.diagnostics.view = None;
            self.diagnostics.confirming = false;
        }
    }
    pub fn view_log(&mut self) {
        self.diagnostic_job(Action::View);
    }
}

pub fn issue(event: Event, notice: impl ToString) -> Reply {
    let notice = notice.to_string();
    Box::new(move |app| {
        app.record(event);
        app.notice(notice);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_private_expiry_and_clear() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let file = dir.join(NAME);
        let record = Action::Record(Event::OpenFailed);
        journal(dir, 0, 10, record).unwrap();
        assert_eq!(dir.read_dir().unwrap().count(), 0);
        journal(dir, 1, 10, record).unwrap();
        journal(dir, 1, 11, Action::Record(Event::SaveFailed)).unwrap();
        assert_eq!(
            journal(dir, 1, 86410, Action::View).unwrap(),
            "11 save-failed\n"
        );
        assert!(!fs::read_to_string(&file).unwrap().contains("open-failed"));
        assert_eq!(
            journal(dir, 0, 99999, Action::View).unwrap(),
            "11 save-failed\n"
        );
        journal(dir, 0, 99999, Action::Clear).unwrap();
        assert!(!file.exists());
        assert!(journal(dir, 91, 1, record).is_err());
    }

    #[test]
    fn limit_and_unknown_data_fail_closed() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let file = dir.join(NAME);
        let record = Action::Record(Event::OpenFailed);
        fs::write(&file, format!("{MAGIC}{}", "10 open-failed\n".repeat(KEEP))).unwrap();
        let output = journal(dir, 7, 14, record).unwrap();
        assert_eq!(output.lines().count(), KEEP);
        assert!(output.ends_with("14 open-failed\n"));
        for bad in [
            format!("{MAGIC}10 private-filename\n"),
            "unrelated".into(),
            "x".repeat(LIMIT as usize + 1),
        ] {
            fs::write(&file, &bad).unwrap();
            for action in [Action::View, Action::Clear, record] {
                assert!(journal(dir, 7, 14, action).is_err());
                assert_eq!(fs::read_to_string(&file).unwrap(), bad);
            }
        }
    }
    #[cfg(unix)]
    #[test]
    fn refuses_links_and_writer_contention() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let other = dir.join("outside");
        fs::write(&other, "unrelated").unwrap();
        std::os::unix::fs::symlink(&other, dir.join(NAME)).unwrap();
        let record = Action::Record(Event::OpenFailed);
        assert!(journal(dir, 2, 12, record).is_err());
        assert_eq!(fs::read_to_string(other).unwrap(), "unrelated");
        fs::remove_file(dir.join(NAME)).unwrap();
        let lock = File::open(dir.join("diagnostics-v1.lock")).unwrap();
        lock.try_lock().unwrap();
        assert!(journal(dir, 2, 12, record).is_err());
        assert!(!dir.join(NAME).exists());
    }
}
