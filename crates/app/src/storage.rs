//! Messages carry immutable snapshots to a bounded worker. Apply replies only to
//! the matching document and revision. A single writer orders recovery and saves.
use super::*;
use crate::diagnostics::{Event, issue};
use crate::{brand::home, config::atomic};
use crossbeam_channel::{Receiver, Sender, bounded};
use editor_buffer::{LargeFile, Opened};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

pub type Reply = Box<dyn FnOnce(&mut App) + Send>;
type Job = Box<dyn FnOnce() -> Reply + Send>;
pub struct Worker {
    tx: Sender<Job>,
    io: Sender<Job>,
    pub rx: Receiver<Reply>,
}
impl Worker {
    pub fn new(ctx: &egui::Context) -> Self {
        let (tx, rx) = bounded::<Job>(24);
        let (io, files) = bounded::<Job>(24);
        let (end, out) = bounded(64);
        for jobs in [rx.clone(), rx, files] {
            let end = end.clone();
            let ctx = ctx.clone();
            thread::spawn(move || {
                while let Ok(job) = jobs.recv() {
                    let v = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job))
                        .unwrap_or_else(|_| {
                            issue(
                                Event::WorkerInterrupted,
                                "Worker failed. Operation interrupted.",
                            )
                        });
                    if end.send(v).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Self { tx, io, rx: out }
    }
}
pub fn message(s: impl ToString) -> Reply {
    let s = s.to_string();
    Box::new(move |app| app.notice(s))
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Session {
    roots: Vec<PathBuf>,
    recent: Vec<PathBuf>,
    open: Vec<(PathBuf, usize)>,
    active: Option<PathBuf>,
    panes: Option<panes::Pane<PathBuf>>,
    pinned: Vec<PathBuf>,
}
impl Session {
    fn startup_files(&self) -> Vec<(PathBuf, usize)> {
        let mut visible = HashSet::new();
        if let Some(panes) = &self.panes {
            panes.collect(&mut visible)
        }
        let pins: HashSet<_> = self.pinned.iter().collect();
        let mut files = self.open.clone();
        // Preserve order inside each priority group. Issue at most 16 concurrent requests.
        files.sort_by_key(|(p, _)| {
            (
                Some(p) != self.active.as_ref(),
                !visible.contains(p),
                !pins.contains(p),
            )
        });
        files.truncate(panes::LIMIT);
        files
    }
}
pub struct Restore {
    data: Session,
    left: usize,
}
pub struct Page {
    pub file: Arc<LargeFile>,
    pub offset: u64,
}
pub struct Tab {
    pub id: u64,
    pub buf: Buffer,
    pub path: Option<PathBuf>,
    pub view: canvas::View,
    pub page: Option<Page>,
    pub pinned: bool,
    pub preview: bool,
    pub saving: bool,
    pub conflict: bool,
    pub recent_rev: u64,
    pub due: Option<Instant>,
    pub recovery: PathBuf,
    pub back: Vec<usize>,
    pub forward: Vec<usize>,
}
const PAGE: usize = 64 * 1024;
impl Tab {
    pub fn name(&self) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|x| x.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("Untitled {}", self.id % 10000))
    }
    pub fn record_jump(&mut self, from: usize) {
        if self.back.last() != Some(&from) {
            if self.back.len() >= 256 {
                self.back.remove(0);
            }
            self.back.push(from);
        }
        self.forward.clear();
    }
    pub fn jump(&mut self, at: usize) {
        self.record_jump(self.buf.primary().head);
        self.buf.set_selections(vec![Selection::caret(at)]);
        self.focus()
    }
    pub fn focus(&mut self) {
        self.view.focus = true;
        self.view.follow = true;
    }
    fn load(path: &Path, limit: u64) -> io::Result<(Buffer, Option<Page>)> {
        match editor_buffer::open(path, limit)? {
            Opened::Text(b) => Ok((b, None)),
            Opened::Large(file) => {
                let text = file.page(0, PAGE)?;
                Ok((
                    Buffer::new(&text),
                    Some(Page {
                        file: Arc::new(file),
                        offset: 0,
                    }),
                ))
            }
        }
    }
}
impl App {
    pub fn job(&mut self, write: bool, task: impl FnOnce() -> Reply + Send + 'static) -> bool {
        let queue = if write {
            &self.worker.io
        } else {
            &self.worker.tx
        };
        if queue.try_send(Box::new(task)).is_err() {
            self.notice("Background queue full. Retry when current tasks finish.");
            false
        } else {
            self.pending += 1;
            true
        }
    }
    pub fn init(&mut self, args: Vec<PathBuf>) {
        self.job(false, || {
            let fonts = cosmic_text::FontSystem::new();
            Box::new(move |app| {
                app.renderer = Some(canvas::Renderer::new(fonts));
                app.focus()
            })
        });
        self.job(true, move || {
            let file = home().join("settings.toml");
            let init = if !file.exists() {
                Settings::default().save()
            } else {
                Ok(())
            };
            let settings = init.and_then(|_| Settings::read());
            let session = fs::read(home().join("session.json"))
                .ok()
                .and_then(|s| serde_json::from_slice::<Session>(&s).ok())
                .unwrap_or_default();
            let files = session.startup_files();
            let mut recover = Vec::new();
            if let Ok(items) = fs::read_dir(home().join("recovery")) {
                for e in items.flatten().take(128) {
                    if e.path().extension().is_some_and(|x| x == "json")
                        && e.file_type().is_ok_and(|t| t.is_file())
                    {
                        recover.push((e.path(), Buffer::recovery_source(&e.path())))
                    }
                }
                recover.sort_by(|a, b| b.0.cmp(&a.0));
            }
            Box::new(move |app| {
                if let Ok(cfg) = settings {
                    app.apply(cfg);
                    app.record(Event::SessionOpened);
                } else if let Err(err) = settings {
                    app.notice(err)
                }
                if !recover.is_empty() {
                    app.record(Event::RecoveryAvailable);
                }
                app.recovery = recover;
                app.recent = session.recent.clone();
                if args.is_empty() && !app.fresh {
                    app.roots = session.roots.clone();
                    app.scan();
                    if !files.is_empty() {
                        app.restoring = Some(Restore {
                            data: session,
                            left: files.len(),
                        });
                        for (p, line) in files {
                            app.open_internal(p, Some((line, 0)), false, false, true);
                        }
                    }
                } else {
                    for p in args {
                        app.open(p, None, false, false)
                    }
                }
                app.ready = true;
            })
        });
    }
    fn restored(&mut self) {
        let Some(pending) = &mut self.restoring else {
            return;
        };
        pending.left -= 1;
        if pending.left != 0 {
            return;
        }
        let Some(restore) = self.restoring.take() else {
            return;
        };
        let s = restore.data;
        self.tabs.sort_by_key(|t| {
            s.open
                .iter()
                .position(|(p, _)| t.path.as_ref() == Some(p))
                .unwrap_or(usize::MAX)
        });
        for tab in &mut self.tabs {
            tab.pinned = tab.path.as_ref().is_some_and(|p| s.pinned.contains(p));
            tab.view.focus = false;
        }
        self.groups = panes::Groups::restore(s.panes.as_ref(), |path| {
            self.tabs
                .iter()
                .find(|t| t.path.as_ref() == Some(path))
                .map(|t| t.id)
        });
        self.current = s
            .active
            .and_then(|p| self.tabs.iter().position(|t| t.path.as_ref() == Some(&p)))
            .or_else(|| {
                self.groups
                    .order()
                    .first()
                    .and_then(|id| self.tabs.iter().position(|t| t.id == *id))
            })
            .unwrap_or_default();
        self.focus();
        self.session();
    }
    pub fn session(&mut self) {
        if !self.ready || self.restoring.is_some() {
            return;
        }
        if let Some(t) = self.tabs.get(self.current) {
            self.groups.show(t.id);
        }
        self.groups.changed = false;
        let data = Session {
            panes: self
                .groups
                .snapshot(|id| self.tabs.iter().find(|t| t.id == id)?.path.clone()),
            pinned: self
                .tabs
                .iter()
                .filter(|t| t.pinned)
                .filter_map(|t| t.path.clone())
                .collect(),
            roots: self.roots.clone(),
            recent: self.recent.clone(),
            active: self.tabs.get(self.current).and_then(|t| t.path.clone()),
            open: self
                .tabs
                .iter()
                .filter_map(|t| {
                    t.path
                        .clone()
                        .map(|p| (p, t.buf.rope().char_to_line(t.buf.primary().head)))
                })
                .collect(),
        };
        self.job(true, move || {
            match serde_json::to_vec(&data)
                .map_err(io::Error::other)
                .and_then(|s| atomic(&home().join("session.json"), &s))
            {
                Ok(()) => Box::new(|_| {}),
                Err(e) => message(e),
            }
        });
    }
    pub fn scan(&mut self) {
        self.scan_id += 1;
        let generation = self.scan_id;
        let root = self.root();
        self.files.clear();
        if root.as_os_str().is_empty() {
            return;
        }
        self.job(false, move || {
            let mut list = Vec::new();
            for entry in ignore::WalkBuilder::new(&root)
                .hidden(false)
                .follow_links(false)
                .filter_entry(|x| {
                    !matches!(
                        x.file_name().to_str(),
                        Some(".git" | "node_modules" | "target" | ".sigil-trash")
                    )
                })
                .build()
                .flatten()
                .take(50001)
            {
                if entry.depth() == 0 || entry.path_is_symlink() {
                    continue;
                }
                let dir = entry.file_type().is_some_and(|v| v.is_dir());
                if !dir && !entry.file_type().is_some_and(|v| v.is_file()) {
                    continue;
                }
                list.push((entry.into_path(), dir));
            }
            list.sort_unstable();
            Box::new(move |app| {
                if app.scan_id == generation {
                    app.files = list;
                    if app.files.len() >= 50000 {
                        app.notice("Explorer stopped at 50,000 entries. Open a subfolder for more.")
                    }
                }
            })
        });
    }
    pub fn root(&self) -> PathBuf {
        self.roots.first().cloned().unwrap_or_default()
    }
    pub fn activate(&mut self, p: PathBuf) {
        self.roots.retain(|v| v != &p);
        self.roots.insert(0, p.clone());
        self.recent.retain(|v| v != &p);
        self.recent.insert(0, p);
        self.recent.truncate(20);
        self.trusted = false;
        self.disable_profile();
        #[cfg(feature = "agents")]
        self.agents.suspend();
        self.notebook.cancel();
        self.services.suspend();
        self.cancel.store(true, Ordering::Release);
        self.lang = Default::default();
        self.collapsed.clear();
        self.scan();
        self.session();
    }
    pub fn add(&mut self, b: Buffer, page: Option<Page>, path: Option<PathBuf>, preview: bool) {
        if preview
            && let Some(i) = self
                .tabs
                .iter()
                .position(|t| t.preview && !t.pinned && !t.buf.dirty() && !t.saving)
        {
            self.remove(i)
        }
        self.serial += 1;
        let id = self.serial;
        let recovery = home().join("recovery").join(format!("{id}.json"));
        self.current = self.tabs.len();
        let rev = b.id();
        self.tabs.push(Tab {
            id,
            buf: b,
            path,
            view: Default::default(),
            page,
            pinned: false,
            preview,
            saving: false,
            conflict: false,
            recent_rev: rev,
            due: None,
            recovery,
            back: Vec::new(),
            forward: Vec::new(),
        });
        self.focus();
        self.session();
        if let Some(p) = self.tabs[self.current].path.clone() {
            self.profile_event("open", Some(p));
        }
    }
    pub fn remove(&mut self, i: usize) {
        let old = self.tabs.remove(i);
        if self.review.as_ref().is_some_and(|r| r.tab == old.id) {
            self.review = None;
        }
        let path = old.recovery;
        self.job(true, move || {
            let _ = fs::remove_file(path);
            Box::new(|_| {})
        });
        if i < self.current || self.current == self.tabs.len() {
            self.current = self.current.saturating_sub(1)
        }
        if let Some(next) = self.groups.remove(old.id)
            && let Some(index) = self.tabs.iter().position(|t| t.id == next)
        {
            self.current = index;
        }
        self.focus();
        self.session();
    }
    pub fn open(&mut self, p: PathBuf, loc: Option<(usize, usize)>, reload: bool, preview: bool) {
        self.open_internal(p, loc, reload, preview, false)
    }
    fn open_internal(
        &mut self,
        p: PathBuf,
        loc: Option<(usize, usize)>,
        reload: bool,
        preview: bool,
        restoring: bool,
    ) {
        if !restoring
            && !reload
            && let Some(i) = self.tabs.iter().position(|t| t.path.as_ref() == Some(&p))
        {
            self.current = i;
            self.tabs[i].preview &= preview;
            self.navigate(loc);
            return;
        }
        let limit = self.cfg.large_mib * 1024 * 1024;
        let resume_history = self.cfg.retain_saved_undo && !reload;
        let old = self
            .tabs
            .iter()
            .find(|t| t.path.as_ref() == Some(&p))
            .map(|t| (t.id, t.buf.id()));
        let task = move || -> Reply {
            let p = match p.canonicalize() {
                Ok(p) => p,
                Err(e) => return issue(Event::OpenFailed, format!("{} · {e}", p.display())),
            };
            if p.is_dir() {
                return Box::new(move |app| app.activate(p));
            }
            let (mut b, page) = match Tab::load(&p, limit) {
                Ok(v) => v,
                Err(e) => return issue(Event::OpenFailed, format!("{} · {e}", p.display())),
            };
            let history_error = if resume_history && page.is_none() {
                b.resume_undo(&home().join("undo")).err()
            } else {
                None
            };
            Box::new(move |app| {
                if let Some(e) = history_error {
                    app.record(Event::UndoLoadFailed);
                    app.notice(format!("Opened file without undo history · {e}"));
                }
                if app.roots.is_empty()
                    && let Some(dir) = p.parent()
                {
                    app.activate(dir.to_owned())
                }
                if let Some(i) = app.tabs.iter().position(|t| t.path.as_ref() == Some(&p)) {
                    app.current = i;
                    if reload {
                        let t = &mut app.tabs[i];
                        if old != Some((t.id, t.buf.id())) || t.saving {
                            app.notice("Reload skipped because the tab changed.");
                            return;
                        }
                        let caret = t.buf.primary().head;
                        t.buf = b;
                        t.buf.set_selections(vec![Selection::caret(caret)]);
                        t.page = page;
                        t.conflict = false;
                        t.view = Default::default();
                        t.due = Some(Instant::now());
                        app.lang = Default::default();
                    }
                } else {
                    app.add(b, page, Some(p), preview)
                }
                app.navigate(loc);
            })
        };
        if !self.job(false, move || {
            let apply = task();
            Box::new(move |app| {
                apply(app);
                if restoring {
                    app.restored()
                }
            })
        }) && restoring
        {
            self.restored();
        }
    }
    pub fn navigate(&mut self, loc: Option<(usize, usize)>) {
        if let Some(t) = self.tabs.get_mut(self.current) {
            if let Some((n, col)) = loc {
                let p = t.buf.from_utf16(n, col).unwrap_or_else(|| {
                    t.buf
                        .rope()
                        .line_to_char(n.min(t.buf.rope().len_lines() - 1))
                });
                t.jump(p)
            }
            t.focus()
        }
    }
    pub fn save(&mut self, path: Option<PathBuf>, force: bool) {
        let Some(t) = self.tabs.get(self.current) else {
            return;
        };
        if t.saving || t.page.is_some() {
            return;
        }
        let Some(p) = path.or_else(|| t.path.clone()) else {
            self.ask("Save as");
            return;
        };
        let snap = t.buf.snapshot();
        let archive = self.cfg.retain_saved_undo.then(|| t.buf.clone());
        let id = t.id;
        if self
            .tabs
            .iter()
            .any(|t| t.id != id && t.path.as_ref() == Some(&p))
        {
            self.notice("Already open in another tab");
            return;
        }
        self.tabs[self.current].saving = self.job(true, move || {
            let saved = snap.save(&p, force);
            let history_error = match (archive, &saved) {
                (Some(mut snapshot), Ok(receipt)) => {
                    snapshot.mark_saved(receipt.clone());
                    snapshot.persist_undo(&home().join("undo")).err()
                }
                _ => None,
            };
            Box::new(move |app| {
                let Some(t) = app.tabs.iter_mut().find(|t| t.id == id) else {
                    return;
                };
                t.saving = false;
                match saved {
                    Ok(receipt) => {
                        t.buf.mark_saved(receipt);
                        app.lang.saved(&p);
                        let new = t.path != t.buf.path().map(Path::to_path_buf);
                        t.path = t.buf.path().map(Path::to_path_buf);
                        t.conflict = false;
                        t.preview = false;
                        t.due = Some(Instant::now());
                        if let Some(e) = history_error {
                            app.record(Event::UndoStoreFailed);
                            app.notice(format!(
                                "Saved file, but undo history could not be stored · {e}"
                            ));
                        } else {
                            app.notice(format!("Saved {}", p.display()));
                        }
                        if new {
                            app.scan()
                        }
                        if p == home().join("settings.toml") {
                            app.reload_config();
                        }
                        if p == home().join("config.lua") {
                            app.profile_event("reload", None);
                        } else {
                            app.profile_event("save", Some(p.clone()));
                        }
                        app.session();
                    }
                    Err(e) => {
                        t.conflict = t.path.as_ref() == Some(&p);
                        app.record(Event::SaveFailed);
                        app.notice(format!("Save failed · {e}"))
                    }
                }
            })
        });
    }
    pub fn maintain(&mut self, ctx: &egui::Context) {
        if self.groups.changed {
            self.session()
        }
        let now = Instant::now();
        let mut jobs = vec![];
        let mut autosave = false;
        for (i, t) in self.tabs.iter_mut().enumerate() {
            if t.page.is_some() {
                continue;
            }
            if t.recent_rev != t.buf.id() {
                t.recent_rev = t.buf.id();
                t.preview = false;
                t.due = Some(now + Duration::from_millis(650));
            }
            if let Some(due) = t.due {
                if now < due {
                    ctx.request_repaint_after(due - now);
                    continue;
                }
                t.due = None;
                let dirty = t.buf.dirty();
                autosave |= dirty
                    && i == self.current
                    && self.cfg.autosave
                    && !t.conflict
                    && !t.saving
                    && t.path.is_some();
                jobs.push((t.id, t.recovery.clone(), dirty.then(|| t.buf.clone())));
            }
        }
        for (id, path, b) in jobs {
            let history = self.cfg.persistent_undo;
            if !self.job(true, move || {
                if let Some(b) = b {
                    if let Err(e) = fs::create_dir_all(path.parent().unwrap())
                        .and_then(|_| b.checkpoint(&path, history))
                    {
                        return message(format!("Recovery failed · {e}"));
                    }
                } else {
                    let _ = fs::remove_file(path);
                }
                Box::new(|_| {})
            }) && let Some(t) = self.tabs.iter_mut().find(|t| t.id == id)
            {
                t.due = Some(now + Duration::from_secs(1));
                ctx.request_repaint_after(Duration::from_secs(1))
            }
        }
        if autosave {
            self.save(None, false)
        }
    }
    pub fn recover(&mut self, path: PathBuf) {
        self.job(true, move || match Buffer::restore(&path) {
            Err(e) => issue(Event::RecoveryFailed, e),
            Ok(b) => Box::new(move |app| {
                let source = b.path().map(Path::to_path_buf);
                if let Some(i) = app
                    .tabs
                    .iter()
                    .position(|t| source.is_some() && t.path == source)
                {
                    if app.tabs[i].buf.dirty() || app.tabs[i].saving {
                        app.notice("Close the modified source before restoring");
                        return;
                    }
                    app.remove(i);
                }
                app.add(b, None, source, false);
                app.tabs[app.current].recovery = path.clone();
                app.record(Event::RecoveryOpened);
                app.recovery.retain(|(p, _)| p != &path);
            }),
        });
    }
    pub fn page(&mut self, offset: u64, query: Option<String>, edit: bool) {
        let Some(t) = self.tabs.get(self.current) else {
            return;
        };
        let Some(page) = &t.page else { return };
        let file = page.file.clone();
        let id = t.id;
        let prev = page.offset;
        let cancel = self.cancellation();
        self.job(false, move || {
            let pos = if let Some(q) = query {
                match file.find(&q, offset, &cancel) {
                    Ok(Some(p)) => p,
                    Ok(None) => return message("No later match"),
                    Err(e) => return message(e),
                }
            } else {
                offset
            };
            let loaded = if edit {
                file.edit(256 * 1024 * 1024)
            } else {
                file.page(pos, PAGE).map(|s| Buffer::new(&s))
            };
            match loaded {
                Err(e) => message(e),
                Ok(b) => Box::new(move |app| {
                    if let Some(t) = app.tabs.iter_mut().find(|t| t.id == id)
                        && let Some(p) = t.page.as_mut()
                        && p.offset == prev
                    {
                        p.offset = pos;
                        if edit {
                            t.page = None
                        }
                        t.buf = b;
                        t.view = Default::default();
                        t.focus();
                    }
                }),
            }
        });
    }
    pub fn file_op(&mut self, op: &str, source: PathBuf, input: &str) {
        let root = self.root();
        let dest = root.join(input);
        let op = op.to_owned();
        if root.as_os_str().is_empty()
            || source == root
            || self.tabs.iter().any(|t| {
                t.path.as_ref().is_some_and(|p| p.starts_with(&source))
                    && matches!(op.as_str(), "Move" | "Trash")
            })
        {
            self.notice("Close affected files first. The workspace root is protected.");
            return;
        }
        self.job(true, move || {
            let execute = || -> io::Result<PathBuf> {
                if matches!(op.as_str(), "Trash" | "Move" | "Copy")
                    && (!source.canonicalize()?.starts_with(&root) || source.is_symlink())
                {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                let dest = if op == "Trash" {
                    let d = root.join(".sigil-trash");
                    if !d.exists() {
                        fs::create_dir(&d)?
                    }
                    if d.is_symlink() {
                        return Err(io::ErrorKind::PermissionDenied.into());
                    }
                    d.join(format!(
                        "{}-{}",
                        stamp(),
                        source.file_name().unwrap_or_default().to_string_lossy()
                    ))
                } else {
                    dest
                };
                let parent = dest
                    .parent()
                    .ok_or(io::ErrorKind::InvalidInput)?
                    .canonicalize()?;
                if !parent.starts_with(&root)
                    || dest.try_exists()?
                    || dest.is_symlink()
                    || dest.file_name().is_none()
                {
                    return Err(io::Error::other(
                        "Choose a new path within the active workspace",
                    ));
                }
                match op.as_str() {
                    "New file" => {
                        fs::File::create_new(&dest)?;
                    }
                    "New directory" => fs::create_dir(&dest)?,
                    "Copy" => {
                        let mut f = fs::File::create_new(&dest)?;
                        io::copy(&mut fs::File::open(&source)?, &mut f)?;
                        f.sync_all()?;
                    }
                    "Move" | "Trash" => fs::rename(&source, &dest)?,
                    _ => return Err(io::ErrorKind::InvalidInput.into()),
                }
                Ok(dest)
            };
            match execute() {
                Err(e) => message(e),
                Ok(path) => Box::new(move |app| {
                    app.scan();
                    if op == "New file" {
                        app.open(path, None, false, false)
                    } else {
                        app.notice(format!("Updated {}", path.display()))
                    }
                }),
            }
        });
    }
}

#[cfg(test)]
mod session_tests {
    use super::*;
    #[test]
    fn legacy_session_and_startup_limit() {
        let mut s: Session =
            serde_json::from_str(r#"{"open":[["src/lib.rs",12]],"active":"src/lib.rs"}"#).unwrap();
        assert!(s.panes.is_none() && s.pinned.is_empty());
        assert_eq!(s.startup_files(), vec![(PathBuf::from("src/lib.rs"), 12)]);
        s.open = (0..40)
            .map(|i| (PathBuf::from(format!("file-{i}")), i))
            .collect();
        s.pinned.push("file-33".into());
        s.active = Some("file-39".into());
        s.panes = Some(panes::Pane::Tab("file-34".into()));
        let start = s.startup_files();
        assert_eq!(start.len(), panes::LIMIT);
        assert_eq!(
            start[..4].iter().map(|(_, n)| *n).collect::<Vec<_>>(),
            [39, 34, 33, 0]
        );
    }
}
