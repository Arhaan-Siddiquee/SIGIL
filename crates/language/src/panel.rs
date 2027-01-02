use crate::{
    Action, Panel,
    document::Doc,
    lsp::FEATURES,
    profiles::{self, Config},
    session::{Command, Patch, Result, Row, Session, Start, View},
    syntax::Lines,
};
use egui::{Context, Ui};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Default)]
pub(crate) struct Services {
    root: PathBuf,
    trusted: bool,
    config: Option<Config>,
    loading: Option<crossbeam_channel::Receiver<Result<Config>>>,
    form: Option<Form>,
    sessions: Vec<Session>,
    selected: [usize; 3],
    error: String,
    search: String,
    expression: String,
    condition: String,
    log_point: String,
    exceptions: BTreeSet<String>,
    proposal: Option<Arc<Patch>>,
    semantic: Option<Arc<Lines>>,
}

struct Form {
    id: &'static str,
    panel: Panel,
    executable: String,
    args: String,
    hint: &'static str,
    launch: String,
    launch_source: PathBuf,
}
impl Form {
    fn new(id: &'static str, panel: Panel, doc: &Doc, root: &Path, config: &Config) -> Self {
        let profile = config.get(panel, root, id);
        let (default, args, hint) = profiles::defaults(id, panel);
        let executable = profile
            .map(|p| p.program.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| default.into());
        let args = profile
            .map(|p| json!(p.args))
            .unwrap_or_else(|| json!(args))
            .to_string();
        let launch = profile
            .map(|p| p.launch.clone())
            .filter(Value::is_object)
            .unwrap_or_else(|| {
                let mut data = json!({"program":doc.path,"cwd":root});
                if id == "python" {
                    data["console"] = json!("internalConsole");
                    data["justMyCode"] = json!(true);
                }
                data
            });
        Self {
            panel,
            id,
            executable,
            args,
            hint,
            launch: launch.to_string(),
            launch_source: doc.path.clone(),
        }
    }
    fn choose_server(&mut self, preset: (&str, &[&str], &'static str)) {
        self.executable = preset.0.into();
        self.args = json!(preset.1).to_string();
        self.hint = preset.2;
    }

    fn start(&self, root: &Path, doc: &Doc, config: &Config) -> Result<Start> {
        let p = config.get(self.panel, root, self.id);
        let args: Vec<String> = serde_json::from_str(&self.args)
            .map_err(|_| "Arguments must be a JSON list of strings")?;
        if args.len() > 128 || self.args.len() > 65536 {
            return Err("Too many launcher arguments".into());
        }
        let id = p
            .and_then(|p| p.server_id.clone())
            .unwrap_or_else(|| self.id.into());
        Ok(Start {
            root: root.to_owned(),
            roots: p.map(|p| p.roots.clone()).unwrap_or_default(),
            panel: self.panel,
            id,
            program: self.executable.trim().to_string(),
            args,
            options: p.map(|p| p.options.clone()).unwrap_or_default(),
            settings: p.map(|p| p.settings.clone()).unwrap_or_default(),
            doc: doc.clone(),
        })
    }
}
impl Services {
    pub fn update(&mut self, ctx: &Context, root: &Path, trusted: bool, doc: &Doc) {
        if self.root != root || self.trusted != trusted {
            self.sessions.clear();
            self.proposal = None;
            self.form = None;
            self.error.clear();
            self.root = root.to_owned();
            self.trusted = trusted;
        }
        self.semantic = None;
        let id = profiles::id(&doc.path);
        for s in &mut self.sessions {
            s.refresh();
            if s.panel == Panel::Language && s.id == id {
                s.sync(doc, ctx);
                if let Some((old, lines)) = &s.view.sem
                    && old.current(doc)
                {
                    self.semantic = Some(lines.clone());
                }
            }
        }
        if self.proposal.as_ref().is_some_and(|p| !p.doc.current(doc)) {
            self.proposal = None;
        }
    }

    pub fn file_change(&mut self, change: crate::FileChange, directory: bool) {
        for session in &self.sessions {
            if session.panel == Panel::Language
                && session.view.ready
                && !session.view.closed
                && let Err(e) = session.send(Command::File(change.clone(), directory))
            {
                self.error = format!(
                    "{} missed a file event · {e}. Restart the language server to rescan.",
                    session.name
                );
            }
        }
    }

    pub fn saved(&mut self, path: &Path) {
        for session in &self.sessions {
            if session.panel == Panel::Language
                && session.view.ready
                && let Some(doc) = session.last.as_ref()
                && doc.path == path
                && !session.view.caps["textDocumentSync"]["save"].is_null()
                && session.view.caps["textDocumentSync"]["save"] != false
            {
                let _ = session.send(Command::Request(
                    "textDocument/didSave",
                    Value::Null,
                    doc.clone(),
                ));
            }
        }
    }

    pub fn semantic(&self, line: usize) -> Option<&[crate::Span]> {
        self.semantic.as_ref()?.get(&line).map(Vec::as_slice)
    }
    fn load(&mut self, ctx: &Context) -> bool {
        if self.config.is_some() {
            return true;
        }
        if let Some(rx) = &self.loading {
            if let Ok(result) = rx.try_recv() {
                self.loading = None;
                self.config = Some(result.unwrap_or_else(|e| {
                    self.error = e;
                    Config::default()
                }));
                return true;
            }
        } else {
            let (tx, rx) = crossbeam_channel::bounded(1);
            self.loading = Some(rx);
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(Config::read());
                ctx.request_repaint();
            });
        }
        false
    }

    pub fn show(&mut self, ui: &mut Ui, panel: Panel, doc: &Doc, action: &mut Option<Action>) {
        if !self.trusted {
            ui.label("Trust this workspace before starting external tools.");
            return;
        }
        if !self.load(ui.ctx()) {
            ui.spinner();
            return;
        }
        let id = profiles::id(&doc.path);
        let slot = panel as usize;
        let group = |s: &Session| s.panel == panel && (panel != Panel::Language || s.id == id);
        let available = self
            .sessions
            .iter()
            .enumerate()
            .filter(|(_, s)| group(s))
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        if !available.contains(&self.selected[slot])
            && let Some(idx) = available.first()
        {
            self.selected[slot] = *idx;
        }
        let active = self.selected[slot];
        let exists = available.contains(&active);
        let config = self.config.as_ref().unwrap();
        if self
            .form
            .as_ref()
            .is_none_or(|f| f.panel != panel || f.id != id)
        {
            self.form = Some(Form::new(id, panel, doc, &self.root, config));
            self.exceptions.clear();
            self.proposal = None;
        }
        let form = self.form.as_mut().unwrap();
        let mut start = false;
        let mut reload = false;
        let mut remove = None;
        let mut restart = false;
        ui.horizontal_wrapped(|ui| {
            ui.strong(match panel {
                Panel::Language => "Language servers",
                Panel::Debug => "Debug adapters",
                Panel::Build => "Build servers",
            });
            ui.weak(id);
            if !self.sessions.is_empty() && ui.small_button("Stop all").clicked() {
                self.sessions.clear();
            }
        });
        if exists && self.sessions.is_empty() {
            return;
        }
        egui::CollapsingHeader::new("Launcher").id_salt((panel,id,!exists)).default_open(!exists).show(ui,|ui|{
            ui.horizontal_wrapped(|ui|{
                ui.label("Executable");
                ui.add(egui::TextEdit::singleline(&mut form.executable).desired_width(260.));
                ui.label("Arguments");
                ui.add(egui::TextEdit::singleline(&mut form.args).desired_width(260.));
                if ui.add_enabled(!form.executable.trim().is_empty()&&self.sessions.len()<8,egui::Button::new("Start session")).clicked(){start=true;}
                if ui.small_button("Reload servers.toml").clicked(){reload=true;}
                if panel == Panel::Language && matches!(id, "typescript" | "typescriptreact" | "javascript" | "javascriptreact") {
                    ui.menu_button("TypeScript server", |ui| {
                        if ui.button("TypeScript 7 · native").clicked() {
                            form.choose_server(profiles::TSC_NATIVE);
                            ui.close();
                        }
                        if ui.button("TypeScript 5 · language server").clicked() {
                            form.choose_server(profiles::defaults(id, panel));
                            ui.close();
                        }
                    });
                }
            });
            if let Some(p)=config.get(panel,&self.root,id) {
                for root in &p.roots{ui.label(format!("Additional authorized root · {}",root.display()));}
            }
            ui.weak(form.hint);
            ui.weak("Starting an external tool gives it your account’s access to this workspace. Review the executable, arguments and configuration first.");
        });
        if !available.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for &idx in &available {
                    let session = &self.sessions[idx];
                    if ui
                        .selectable_label(active == idx, format!("{} · {}", idx + 1, session.name))
                        .clicked()
                    {
                        self.selected[slot] = idx;
                    }
                }
            });
        }
        if exists {
            let s = &self.sessions[active];
            let view = s.view.clone();
            let v = &view;
            ui.horizontal_wrapped(|ui| {
                ui.label(&v.status);
                if v.waiting > 0 {
                    ui.small(format!("{} pending", v.waiting));
                }
                if v.waiting > 0
                    && v.ready
                    && (panel != Panel::Debug || v.supports("supportsCancelRequest"))
                    && ui.button("Cancel requests").clicked()
                    && let Err(e) = s.send(Command::Cancel)
                {
                    self.error = e;
                }
                if ui.small_button("Restart adapter/server").clicked() {
                    remove = Some(active);
                    restart = true;
                }
                if ui
                    .small_button(if v.closed { "Close" } else { "Stop session" })
                    .clicked()
                {
                    remove = Some(active);
                }
            });
            if !v.closed {
                for (index, task) in v.progress.active().enumerate() {
                    ui.push_id(("server-work", index), |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(&task.title);
                            if let Some(p) = task.percentage {
                                ui.add(
                                    egui::ProgressBar::new(f32::from(p) / 100.)
                                        .desired_width(84.)
                                        .show_percentage(),
                                );
                            }
                            if !task.message.is_empty() {
                                ui.label(&task.message);
                            }
                            if task.cancelling {
                                ui.weak("Cancellation requested");
                            } else if task.cancellable
                                && ui.small_button("Cancel task").clicked()
                                && let Err(e) = s.send(Command::CancelWork(task.token.clone()))
                            {
                                self.error = e;
                            }
                        })
                    });
                }
            }
            if !v.error.is_empty() {
                ui.colored_label(ui.visuals().error_fg_color, &v.error);
            }
            let mut command = None;
            if v.ready {
                match panel {
                    Panel::Language => {
                        ui.horizontal_wrapped(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.search)
                                    .hint_text("New name / workspace query")
                                    .desired_width(220.),
                            );
                            for &(title, name, cap) in FEATURES {
                                if !v.supports(cap) {
                                    continue;
                                }
                                if name == "textDocument/semanticTokens/full"
                                    && !crate::session::supported(&v.caps[cap]["full"])
                                {
                                    continue;
                                }
                                if ui.button(title).clicked() {
                                    command = Some((name, json!(self.search)));
                                }
                            }
                        });
                    }
                    Panel::Debug => debug_controls(
                        ui,
                        v,
                        doc,
                        form,
                        &mut self.condition,
                        &mut self.log_point,
                        &mut self.exceptions,
                        &mut self.expression,
                        &mut command,
                        &mut self.error,
                    ),
                    Panel::Build => {
                        if ui.button("Refresh targets").clicked() {
                            command = Some(("workspace/buildTargets", json!({})));
                        }
                    }
                }
            }
            let response_current =
                panel != Panel::Language || v.shown.as_ref().is_none_or(|d| d.current(doc));
            if response_current && !v.closed {
                for (label, rows) in [
                    ("Breakpoints", &v.points),
                    ("Threads", &v.threads),
                    ("Stack", &v.stack),
                    ("Scopes", &v.scopes),
                    ("Diagnostics", &v.diagnostic),
                    ("Results", &v.results),
                ] {
                    if rows.is_empty() {
                        continue;
                    }
                    egui::CollapsingHeader::new(format!("{} · {}", label, rows.len()))
                        .id_salt((label, panel, active))
                        .default_open(label != "Threads")
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt(("session", label))
                                .max_height(190.)
                                .show(ui, |ui| {
                                    for (idx, row) in rows.iter().enumerate() {
                                        ui.push_id(idx, |ui| {
                                            draw_row(
                                                ui,
                                                row,
                                                action,
                                                &mut command,
                                                &mut self.proposal,
                                            )
                                        });
                                    }
                                });
                        });
                }
            }
            if panel == Panel::Language
                && let Some(p) = self.proposal.clone()
            {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Apply to editor").clicked() && p.doc.current(doc) {
                        *action = Some(Action::Replace {
                            path: doc.path.clone(),
                            revision: doc.revision,
                            text: p.text.clone(),
                            stops: p.stops.clone(),
                        });
                        self.proposal = None;
                    }
                    if ui.button("Reject").clicked() {
                        self.proposal = None;
                    }
                });
                if let Some(p) = &self.proposal {
                    ui.monospace(&p.preview);
                }
            }
            if !v.messages.is_empty() {
                ui.collapsing("Session output", |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("server-output")
                        .max_height(160.)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            for text in &v.messages {
                                ui.monospace(text.as_ref());
                            }
                        });
                });
            }
            if let Some((name, args)) = command {
                let mut target = doc.clone();
                if name == "previewCompletion"
                    && let Some(original) = &v.shown
                {
                    target = original.clone();
                }
                self.error = s
                    .send(Command::Request(name, args, target))
                    .err()
                    .unwrap_or_default();
            }
        }
        if start || restart {
            match form.start(&self.root, doc, config) {
                Ok(opts) => {
                    if let Some(idx) = remove.take() {
                        self.sessions.remove(idx);
                    }
                    self.selected[slot] = self.sessions.len();
                    self.sessions.push(Session::connect(ui.ctx().clone(), opts));
                    self.error.clear();
                }
                Err(e) => {
                    self.error = e;
                    remove = None;
                }
            }
        }
        if let Some(idx) = remove {
            self.sessions.remove(idx);
            self.proposal = None;
        }
        if reload {
            self.config = None;
            self.form = None;
            self.error.clear();
            ui.ctx().request_repaint();
        }
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.error);
        }
    }
}

type Request = Option<(&'static str, Value)>;
fn draw_row(
    ui: &mut Ui,
    row: &Row,
    action: &mut Option<Action>,
    command: &mut Request,
    proposal: &mut Option<Arc<Patch>>,
) {
    ui.horizontal_wrapped(|ui| {
        if let Some((path, line, column)) = &row.jump {
            if ui.link(&row.label).clicked() {
                *action = Some(Action::Navigate {
                    path: path.clone(),
                    line: *line,
                    column: *column,
                });
            }
        } else {
            ui.label(&row.label);
        }
        for (label, name, args) in &row.links {
            if ui.small_button(*label).clicked() {
                *command = Some((name, args.clone()));
            }
        }
        if let Some(sources) = &row.workspace
            && ui.button("Open editable excerpts").clicked()
        {
            *action = Some(Action::Review(sources.clone()));
        }
        if let Some(p) = &row.patch
            && ui.button("Review changes").clicked()
        {
            *proposal = Some(p.clone());
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn debug_controls(
    ui: &mut Ui,
    v: &View,
    doc: &Doc,
    form: &mut Form,
    condition: &mut String,
    log: &mut String,
    exceptions: &mut BTreeSet<String>,
    expression: &mut String,
    command: &mut Request,
    error: &mut String,
) {
    ui.horizontal_wrapped(|ui| {
        if v.supports("supportsConditionalBreakpoints") {
            ui.add(
                egui::TextEdit::singleline(condition)
                    .hint_text("Condition")
                    .desired_width(130.),
            );
        }
        if v.supports("supportsLogPoints") {
            ui.add(
                egui::TextEdit::singleline(log)
                    .hint_text("Log message")
                    .desired_width(130.),
            );
        }
        let line = doc.text.char_to_line(doc.cursor) + 1;
        if ui.button(format!("Toggle breakpoint · {line}")).clicked() {
            let mut point = json!({"line":line});
            if v.supports("supportsConditionalBreakpoints") && !condition.is_empty() {
                point["condition"] = json!(condition);
            }
            if v.supports("supportsLogPoints") && !log.is_empty() {
                point["logMessage"] = json!(log);
            }
            *command = Some(("toggleBreakpoint", point));
        }
        for item in v.caps["exceptionBreakpointFilters"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if let (Some(id), Some(label)) = (item["filter"].as_str(), item["label"].as_str()) {
                let mut checked = exceptions.contains(id);
                if ui.checkbox(&mut checked, label).changed() {
                    if checked {
                        exceptions.insert(id.into());
                    } else {
                        exceptions.remove(id);
                    }
                    *command = Some(("exceptionFilters", json!(exceptions)));
                }
            }
        }
    });
    if !v.started {
        ui.label("Launch or attach arguments · JSON object");
        if form.launch_source != doc.path && ui.button("Reset program path to this file").clicked()
        {
            if let Ok(mut opts) = serde_json::from_str::<Value>(&form.launch)
                && opts.is_object()
            {
                opts["program"] = json!(doc.path);
                form.launch = opts.to_string();
                form.launch_source = doc.path.clone();
            } else {
                *error = "Correct the launch JSON first".into();
            }
        }
        ui.add(
            egui::TextEdit::multiline(&mut form.launch)
                .desired_rows(2)
                .code_editor()
                .desired_width(f32::INFINITY),
        );
        ui.horizontal(|ui| {
            for (label, name) in [("Launch", "launch"), ("Attach", "attach")] {
                if ui.button(label).clicked() {
                    match serde_json::from_str::<Value>(&form.launch) {
                        Ok(v) if v.is_object() => *command = Some((name, v)),
                        _ => *error = "Enter valid adapter launch or attach JSON".into(),
                    }
                }
            }
        });
    } else {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Threads").clicked() {
                *command = Some(("threads", json!({})));
            }
            if let Some(t) = v.thread {
                for (label, name) in [
                    ("Continue", "continue"),
                    ("Step into", "stepIn"),
                    ("Step over", "next"),
                    ("Step out", "stepOut"),
                    ("Pause", "pause"),
                ] {
                    if (name == "pause") != v.paused && ui.button(label).clicked() {
                        *command = Some((name, json!({"threadId":t})));
                    }
                }
            }
            if v.supports("supportsRestartRequest") && ui.button("Restart program").clicked() {
                *command = Some(("restart", json!({})));
            }
            if v.supports("supportsTerminateRequest") && ui.button("Terminate program").clicked() {
                *command = Some(("terminate", json!({})));
            }
        });
    }
    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::TextEdit::singleline(expression)
                .hint_text("Debug expression")
                .desired_width(230.),
        );
        if !expression.trim().is_empty() {
            if ui.button("Watch").clicked() {
                *command = Some(("watch", json!(expression)));
            }
            if let Some(frame) = v.frame
                && ui.button("Evaluate").clicked()
            {
                *command = Some((
                    "evaluate",
                    json!({"context":"repl","expression":expression,"frameId":frame}),
                ));
            }
        }
    });
    for (expr, value) in v.watches.iter() {
        ui.horizontal_wrapped(|ui| {
            ui.monospace(format!("{expr} = {value}"));
            if ui.small_button("Remove").clicked() {
                *command = Some(("removeWatch", json!(expr)));
            }
        });
    }
}
