#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod accessible;
mod automation;
mod brand;
mod canvas;
mod commands;
mod config;
mod conflicts;
mod diagnostics;
mod files;
mod interface;
mod keys;
#[cfg(target_os = "linux")]
mod linux_gpu;
mod local_search;
mod native_menu;
mod panes;
mod picker;
mod storage;
mod updates;
use brand::{NAME, VERSION};
use config::Settings;
use editor_buffer::{Buffer, Selection};
use editor_language::{Action, Language};
use editor_workbench::Workbench;
use eframe::egui;
use egui::{Context, ViewportCommand};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use storage::{Tab, Worker, message};

fn stamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros() as u64
}
#[derive(Default)]
struct Prompt {
    browser: Option<picker::Browser>,
    kind: String,
    input: String,
    fresh: bool,
    selected: usize,
    subject: PathBuf,
}
struct App {
    native_menu: native_menu::NativeMenu,
    updates: updates::Updates,
    cfg: Settings,
    keys: keys::Keys,
    renderer: Option<canvas::Renderer>,
    tabs: Vec<Tab>,
    current: usize,
    groups: panes::Groups,
    focus_only: bool,
    restoring: Option<storage::Restore>,
    serial: u64,
    lang: Language,
    tools: Workbench,
    search: editor_search::Search,
    automation: automation::Automation,
    #[cfg(feature = "agents")]
    agents: editor_agent::Agents,
    notebook: editor_notebook::Notebook,
    services: editor_services::Services,
    worker: Worker,
    pending: usize,
    ready: bool,
    fresh: bool,
    roots: Vec<PathBuf>,
    recent: Vec<PathBuf>,
    recovery: Vec<(PathBuf, Option<PathBuf>)>,
    trusted: bool,
    files: Vec<(PathBuf, bool)>,
    collapsed: HashSet<PathBuf>,
    scan_id: u64,
    side: bool,
    zen: bool,
    fullscreen: bool,
    bottom: String,
    modal: Prompt,
    settings: bool,
    diagnostics: diagnostics::Diagnostics,
    review: Option<conflicts::Review>,
    help: bool,
    toast: String,
    until: Instant,
    cancel: Arc<AtomicBool>,
    quit: bool,
    close: Option<u64>,
    style_dirty: bool,
    loaded_focus: bool,
    drag: Option<PathBuf>,
}
impl App {
    fn new(ctx: &Context, args: Vec<PathBuf>, fresh: bool) -> Self {
        let mut app = Self {
            native_menu: Default::default(),
            updates: Default::default(),
            cfg: Default::default(),
            keys: Default::default(),
            renderer: None,
            tabs: vec![],
            current: 0,
            groups: Default::default(),
            focus_only: false,
            restoring: None,
            serial: stamp(),
            lang: Default::default(),
            tools: Default::default(),
            search: Default::default(),
            automation: Default::default(),
            #[cfg(feature = "agents")]
            agents: Default::default(),
            notebook: Default::default(),
            services: Default::default(),
            worker: Worker::new(ctx),
            pending: 0,
            ready: false,
            fresh,
            roots: vec![],
            recent: vec![],
            recovery: vec![],
            trusted: false,
            files: vec![],
            collapsed: Default::default(),
            scan_id: 0,
            side: true,
            zen: false,
            fullscreen: false,
            bottom: String::new(),
            modal: Default::default(),
            settings: false,
            diagnostics: Default::default(),
            review: None,
            help: false,
            toast: String::new(),
            until: Instant::now(),
            cancel: Default::default(),
            quit: false,
            close: None,
            style_dirty: true,
            loaded_focus: false,
            drag: None,
        };
        app.init(args);
        app
    }
    fn cancellation(&mut self) -> Arc<AtomicBool> {
        self.cancel.store(true, Ordering::Release);
        self.cancel = Default::default();
        self.cancel.clone()
    }
    fn focus(&mut self) {
        if let Some(t) = self.tabs.get_mut(self.current) {
            self.groups.show(t.id);
            t.focus()
        }
    }
    fn notice(&mut self, s: impl Into<String>) {
        self.toast = s.into();
        self.until = Instant::now() + Duration::from_secs(6)
    }
    fn apply(&mut self, mut s: Settings) {
        s.profile_theme = self.cfg.profile_theme.take();
        self.keys.reset(&s.mode);
        self.diagnostics.days = s.log_days;
        if s.keys.keys().any(|k| k.starts_with("Extension / ")) {
            self.ensure_extensions();
        }
        self.cfg = s;
        self.style_dirty = true;
    }
    fn persist(&mut self) {
        let s = self.cfg.clone();
        self.style_dirty = true;
        self.job(true, move || match s.save() {
            Ok(()) => Box::new(move |app| {
                app.diagnostics.days = s.log_days;
            }),
            Err(e) => message(e),
        });
    }
    fn reload_config(&mut self) {
        self.job(true, || match Settings::read() {
            Ok(s) => Box::new(move |app| {
                if app.cfg != s {
                    app.apply(s)
                }
            }),
            Err(e) => diagnostics::issue(diagnostics::Event::SettingsRejected, e),
        });
    }
    fn validate_language(&mut self, ctx: &Context) {
        let root = self.root();
        self.tools.sync(&root, self.trusted);
        if let Some(t) = self.tabs.get(self.current)
            && t.page.is_none()
        {
            let virtual_path = root.join(format!("untitled-{}.txt", t.id));
            let path = t.path.as_ref().unwrap_or(&virtual_path);
            self.lang.update(
                ctx,
                &root,
                self.trusted && path.starts_with(&root),
                path,
                t.buf.id(),
                t.buf.rope(),
                t.buf.primary().head,
            );
            self.lang.set_anchor(t.buf.primary().anchor);
        } else {
            self.lang.suspend();
        }
        while let Some(action) = self.lang.action() {
            match action {
                Action::Navigate { path, line, column } => {
                    self.open(path, Some((line, column)), false, false)
                }
                Action::Select { start, end } => {
                    if let Some(t) = self.tabs.get_mut(self.current) {
                        t.buf.set_selections(vec![Selection {
                            anchor: start,
                            head: end,
                        }]);
                        t.focus()
                    }
                }
                Action::Review(files) => {
                    if !self.trusted {
                        self.notice("Trust this workspace before reviewing server changes.");
                        continue;
                    }
                    let dirty = self
                        .tabs
                        .iter()
                        .filter(|t| t.buf.dirty() || t.saving)
                        .filter_map(|t| t.path.clone())
                        .collect();
                    match self.search.review_sources(ctx, &root, files, dirty) {
                        Ok(()) => self.bottom = "Search".into(),
                        Err(e) => self.notice(e),
                    }
                }
                Action::Replace {
                    path,
                    revision,
                    text,
                    stops,
                } => {
                    if let Some(t) = self.tabs.iter_mut().find(|t| {
                        t.path.as_ref() == Some(&path) && t.buf.id() == revision && t.page.is_none()
                    }) {
                        t.buf.select_all();
                        t.buf.insert(&text);
                        if !stops.is_empty() && self.keys.mode != keys::Mode::Standard {
                            self.keys.mode = keys::Mode::Insert;
                        }
                        t.view.start_fields(&mut t.buf, stops);
                        t.focus()
                    } else {
                        self.notice("Source changed. Request the edit again.")
                    }
                }
            }
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        while let Ok(reply) = self.worker.rx.try_recv() {
            self.pending = self.pending.saturating_sub(1);
            reply(self);
        }
        if self.style_dirty {
            self.cfg.colors().apply(ctx, self.cfg.reduce_motion);
            self.style_dirty = false
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.quit {
            if self.tabs.iter().any(|t| t.saving) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.notice("A save is in progress")
            } else if self.search.pending()
                || self.search.busy()
                || self.tabs.iter().any(|t| t.buf.dirty())
            {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.ask("Quit")
            }
        }
        for file in ctx.input(|i| i.raw.dropped_files.clone()) {
            if let Some(p) = file.path {
                self.open(p, None, false, false)
            }
        }
        let focused = ctx.input(|i| i.focused);
        if focused && !self.loaded_focus && self.ready {
            self.reload_config();
            self.profile_event("focus", None);
            if let Some(t) = self.tabs.get(self.current)
                && t.path.is_some()
                && t.page.is_none()
                && !t.saving
            {
                let snap = t.buf.snapshot();
                let id = t.id;
                self.job(false, move || {
                    let changed = snap.changed_on_disk().unwrap_or(true);
                    Box::new(move |app| {
                        if let Some(t) = app
                            .tabs
                            .iter_mut()
                            .find(|t| t.id == id && t.buf.id() == snap.id() && !t.saving)
                        {
                            let report = changed && !t.conflict;
                            t.conflict = changed;
                            if report {
                                app.record(diagnostics::Event::DiskConflict);
                            }
                        }
                    })
                });
            }
        }
        self.loaded_focus = focused;
        self.dispatch_menu(ctx);
        if self.modal.kind.is_empty() && !self.settings && !self.help && !self.updates.open {
            self.shortcuts(ctx)
        }
        self.validate_language(ctx);
        self.layout(ctx);
        if !self.keys.command.is_empty() {
            let cmd = std::mem::take(&mut self.keys.command);
            if cmd == "Find previous" {
                self.local_query("Find previous", &self.keys.search.clone());
            } else if cmd == "Find next" {
                self.local_query("Find", &self.keys.search.clone());
            } else if matches!(cmd.as_str(), "Expand syntax selection" | "Back" | "Forward") {
                self.command(&cmd, ctx);
            } else {
                self.ask(&cmd)
            }
        }
        self.maintain(ctx);
        if self.quit {
            ctx.send_viewport_cmd(ViewportCommand::Close)
        }
    }
    fn on_exit(&mut self) {
        self.native_menu = Default::default();
        self.updates.cancel();
        self.cancel.store(true, Ordering::Release)
    }
}
fn main() {
    if let Some(result) = updates::cli() {
        if let Err(e) = result {
            eprintln!("Update failed · {e}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(result) = editor_language::installed::cli(std::env::args_os().skip(1)) {
        if let Err(message) = result {
            eprintln!("Grammar error: {message}");
            std::process::exit(1);
        }
        return;
    }
    let mut args = vec![];
    let mut fresh = false;
    let cli = std::env::args_os().skip(1);
    #[cfg(target_os = "linux")]
    let mut cli = cli.peekable();
    #[cfg(target_os = "linux")]
    let renderer = linux_gpu::Startup::select(
        cli.peek().map(|s| s.as_os_str()),
        std::env::var_os("WGPU_BACKEND").as_deref(),
    );
    #[cfg(target_os = "linux")]
    if renderer == linux_gpu::Startup::ForcedGl {
        cli.next();
    }
    for arg in cli {
        if arg == "--version" {
            println!("{NAME} {VERSION}");
            return;
        }
        if arg == "--new-window" {
            fresh = true;
            continue;
        }
        args.push(PathBuf::from(arg))
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1240., 795.])
            .with_min_inner_size([600., 390.])
            .with_icon(interface::icon()),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    #[cfg(target_os = "linux")]
    let options = renderer.options(options);
    if let Err(e) = eframe::run_native(
        NAME,
        options,
        Box::new(move |cc| {
            if std::env::var_os("SIGIL_RENDER_INFO").is_some()
                && let Some(state) = &cc.wgpu_render_state
            {
                eprintln!("{:?}", state.adapter.get_info())
            }
            let mut app = App::new(&cc.egui_ctx, args, fresh);
            app.install_menu(cc);
            Ok(Box::new(app))
        }),
    ) {
        #[cfg(target_os = "linux")]
        renderer.retry(&e);
        let error = format!(
            "{NAME} could not start its native renderer. Check the display connection and graphics driver. {e}"
        );
        eprintln!("{error}");
        #[cfg(target_os = "windows")]
        show_startup_failure(&error);
        std::process::exit(1)
    }
}

// GUI subsystem builds usually have no stderr visible to the person launching
// from Explorer. Report startup errors even when wgpu could not create a window.
#[cfg(target_os = "windows")]
fn show_startup_failure(error: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(
            hwnd: *mut std::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            flags: u32,
        ) -> i32;
    }
    let text: Vec<_> = error.encode_utf16().chain([0]).collect();
    let caption: Vec<_> = NAME.encode_utf16().chain([0]).collect();
    // SAFETY: the buffers are NUL terminated and remain live until the
    // synchronous dialog returns. A null owner is valid for this Win32 API.
    unsafe {
        MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), 0x10);
    }
}
