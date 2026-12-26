//! Each request is constructed offline, displayed, and sent at most once after a
//! separate user action. Results can only leave this crate as review proposals.
mod context;
mod storage;
mod transport;
use crossbeam_channel::{Receiver, Sender, bounded};
use egui::{Context, Ui};
use ropey::Rope;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use zeroize::{Zeroize, Zeroizing};

type Result<T> = std::result::Result<T, String>;
pub type Change = (PathBuf, String, String);
type Source<'a> = (&'a Path, &'a Rope, Range<usize>);

#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
enum Provider {
    #[default]
    Off,
    Ollama,
    OpenAi,
    Claude,
    Codex,
    Acp,
    Mcp,
    Filter,
}
impl Provider {
    fn label(self) -> &'static str {
        match self {
            Self::Off => "Disabled",
            Self::Ollama => "Ollama",
            Self::OpenAi => "OpenAI-compatible",
            Self::Claude => "Claude Code",
            Self::Codex => "Codex CLI",
            Self::Acp => "ACP agent",
            Self::Mcp => "MCP server",
            Self::Filter => "External stdin agent",
        }
    }
    fn http(self) -> bool {
        matches!(self, Self::Ollama | Self::OpenAi)
    }
}
const PROVIDERS: [Provider; 8] = [
    Provider::Off,
    Provider::Ollama,
    Provider::OpenAi,
    Provider::Claude,
    Provider::Codex,
    Provider::Acp,
    Provider::Mcp,
    Provider::Filter,
];
const MCP: [&str; 4] = [
    "tools/list",
    "resources/list",
    "resources/read",
    "tools/call",
];

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Request {
    provider: Provider,
    endpoint: String,
    model: String,
    executable: String,
    args: String,
    limit_kib: usize,
    authenticated: bool,
    #[serde(skip)]
    prompt: String,
    #[serde(skip)]
    history: String,
    #[serde(skip)]
    kind: String,
    #[serde(skip)]
    mcp_method: String,
}
impl Default for Request {
    fn default() -> Self {
        Self {
            provider: Provider::Off,
            endpoint: String::new(),
            model: String::new(),
            executable: String::new(),
            args: "[]".into(),
            limit_kib: 32,
            authenticated: false,
            prompt: String::new(),
            history: String::new(),
            kind: "Ask".into(),
            mcp_method: "tools/list".into(),
        }
    }
}
impl Request {
    fn new(provider: Provider) -> Self {
        let mut r = Self {
            provider,
            ..Default::default()
        };
        match provider {
            Provider::Ollama => r.endpoint = "http://127.0.0.1:11434/api/chat".into(),
            Provider::OpenAi => r.endpoint = "http://127.0.0.1:8080/v1/chat/completions".into(),
            Provider::Claude => r.executable = "claude".into(),
            Provider::Codex => r.executable = "codex".into(),
            Provider::Mcp => r.prompt = "{}".into(),
            _ => (),
        }
        r
    }
}
struct Plan {
    request: Request,
    payload: String,
    target: String,
    files: BTreeMap<String, context::Approved>,
}
struct Job {
    root: PathBuf,
    request: Request,
    mode: usize,
    active: Option<(PathBuf, Rope, Range<usize>)>,
    extra: String,
}
fn target(r: &Request) -> Result<String> {
    if r.provider == Provider::Off {
        return Err("Choose a provider first".into());
    }
    if r.provider.http() {
        if r.model.trim().is_empty() || context::private(&r.model) {
            return Err("Enter a model ID without credentials".into());
        }
        let url = url::Url::parse(&r.endpoint).map_err(|_| "Invalid endpoint")?;
        let local = matches!(url.host(),Some(url::Host::Ipv4(ip)) if ip.is_loopback())
            || matches!(url.host(),Some(url::Host::Ipv6(ip)) if ip.is_loopback())
            || url.host_str() == Some("localhost");
        if !(url.scheme() == "https" || (url.scheme() == "http" && local))
            || url.host().is_none()
            || url.password().is_some()
            || !url.username().is_empty()
            || url.query().is_some()
            || url.fragment().is_some()
            || context::private(url.as_str())
        {
            return Err("Use HTTPS or loopback HTTP. Credentials, query parameters and fragments in endpoints are prohibited.".into());
        }
        if url.as_str().len() > 224 {
            return Err("Endpoint too long".into());
        }
        Ok(url.to_string())
    } else {
        let exe = storage::executable(&r.executable)?;
        let args = transport::arguments(r)?;
        if context::private(&r.executable) || context::private(&args.join(" ")) {
            return Err("Keep credentials out of launcher arguments".into());
        }
        Ok(exe
            .into_os_string()
            .into_string()
            .map_err(|_| "Use a UTF-8 program path")?)
    }
}

enum Event {
    Plan(Arc<Plan>),
    Text(String),
    Usage(String),
    Status(String),
    Profile(Request),
    History(String),
    Done,
    Failed(String),
}
struct Task {
    stop: Arc<AtomicBool>,
    tx: Sender<Event>,
    ctx: Context,
}
impl Task {
    fn send(&self, event: Event) -> Result<()> {
        self.tx.send(event).map_err(|_| "Cancelled")?;
        self.ctx.request_repaint();
        Ok(())
    }
    fn cancelled(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}
struct Flight {
    stop: Arc<AtomicBool>,
    rx: Receiver<Event>,
}
impl Drop for Flight {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
impl Flight {
    fn spawn(ctx: Context, f: impl FnOnce(&Task) -> Result<()> + Send + 'static) -> Self {
        let (tx, rx) = bounded(64);
        let stop = Arc::new(AtomicBool::new(false));
        let t = Task {
            stop: stop.clone(),
            tx,
            ctx,
        };
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&t)))
                .unwrap_or_else(|_| Err("Agent worker stopped".into()));
            let _ = t.send(match result {
                Ok(()) => Event::Done,
                Err(e) => Event::Failed(e),
            });
        });
        Self { stop, rx }
    }
}

#[derive(Default)]
pub struct Agents {
    root: PathBuf,
    request: Request,
    mode: usize,
    extra: String,
    key: String,
    flight: Option<Flight>,
    prepared: Option<Arc<Plan>>,
    sent: Option<Arc<Plan>>,
    output: String,
    status: String,
    usage: String,
    history: String,
    keep: bool,
    include_history: bool,
    error: String,
    changes: Option<Vec<Change>>,
}
impl Drop for Agents {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

impl Agents {
    /// Call on workspace close or trust revocation, even with the panel hidden.
    pub fn suspend(&mut self) {
        *self = Self::default();
    }
    fn poll(&mut self) {
        let Some(f) = &self.flight else {
            return;
        };
        while let Ok(event) = f.rx.try_recv() {
            match event {
                Event::Plan(p) => self.prepared = Some(p),
                Event::Text(text) => self.output.push_str(&text),
                Event::Usage(text) => self.usage = text,
                Event::Status(text) => self.status = text,
                Event::Profile(profile) => {
                    self.request = profile;
                    self.key.zeroize();
                    self.mode = 0;
                    self.extra.clear();
                    self.prepared = None;
                }
                Event::History(history) => self.history = history,
                Event::Done => {
                    self.flight = None;
                    if let Some(p) = self.sent.take() {
                        if p.request.kind == "Propose edits" && p.request.provider != Provider::Mcp
                        {
                            match context::proposals(&p, &self.output) {
                                Ok((answer, changes)) => {
                                    self.output = answer;
                                    if !changes.is_empty() {
                                        self.changes = Some(changes);
                                    }
                                }
                                Err(e) => self.error = e,
                            }
                        }
                        if p.request.provider != Provider::Mcp {
                            self.history.push_str(&format!(
                                "\nYou\n{}\nAssistant\n{}\n",
                                p.request.prompt, self.output
                            ));
                            if self.history.len() > 262144 {
                                let cut =
                                    self.history.ceil_char_boundary(self.history.len() - 262144);
                                self.history.drain(..cut);
                            }
                        }
                        self.status = "Response received".into();
                    }
                    break;
                }
                Event::Failed(e) => {
                    self.error = e;
                    self.status.clear();
                    self.flight = None;
                    self.sent = None;
                    break;
                }
            }
        }
    }
    fn start(&mut self, ui: &Ui, f: impl FnOnce(&Task) -> Result<()> + Send + 'static) {
        self.error.clear();
        self.status.clear();
        self.flight = Some(Flight::spawn(ui.ctx().clone(), f));
    }
    fn reset(&mut self) {
        self.key.zeroize();
        self.output.clear();
        self.status.clear();
        self.error.clear();
        self.usage.clear();
        self.history.clear();
        self.changes = None;
        self.include_history = false;
        self.keep = false;
        self.mode = 0;
        self.extra.clear();
    }

    fn config(&mut self, ui: &mut Ui) {
        let mut provider = self.request.provider;
        ui.horizontal_wrapped(|ui| {
            ui.strong("Provider");
            egui::ComboBox::from_id_salt("agent-provider")
                .selected_text(provider.label())
                .show_ui(ui, |ui| {
                    for p in PROVIDERS {
                        ui.selectable_value(&mut provider, p, p.label());
                    }
                });
            if ui.button("Find installed tools").clicked() {
                self.start(ui, |t| t.send(Event::Status(storage::discover())));
            }
            if ui.button("Load profile").clicked() {
                self.reset();
                self.start(ui, |t| t.send(Event::Profile(storage::load()?)));
            }
        });
        if provider != self.request.provider {
            self.reset();
            self.request = Request::new(provider);
        }
        if provider == Provider::Off || self.flight.is_some() {
            return;
        }
        let r = &mut self.request;
        if provider.http() {
            ui.horizontal_wrapped(|ui| {
                ui.label("Full chat URL");
                if ui
                    .add(egui::TextEdit::singleline(&mut r.endpoint).desired_width(325.))
                    .changed()
                {
                    self.key.zeroize();
                    r.authenticated = false;
                }
                ui.label("Model");
                ui.text_edit_singleline(&mut r.model);
                ui.checkbox(&mut r.authenticated, "Bearer key from OS store");
            });
            if r.authenticated {
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.key)
                            .password(true)
                            .hint_text("New key · never stored in TOML"),
                    );
                    if ui
                        .add_enabled(!self.key.is_empty(), egui::Button::new("Save to OS store"))
                        .clicked()
                    {
                        let key = Zeroizing::new(std::mem::take(&mut self.key));
                        let request = self.request.clone();
                        self.start(ui, move |task| {
                            storage::store(&request, &key)?;
                            task.send(Event::Status("Key saved for this endpoint".into()))
                        });
                    }
                });
            }
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.label("Program");
                ui.text_edit_singleline(&mut r.executable);
                if matches!(provider, Provider::Acp | Provider::Mcp | Provider::Filter) {
                    ui.label("Arguments · JSON array");
                    ui.text_edit_singleline(&mut r.args);
                }
            });
            ui.weak("External programs inherit your user permissions and may use their own credentials, settings and network. Only launch trusted programs.");
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Context budget");
            ui.add(
                egui::DragValue::new(&mut self.request.limit_kib)
                    .range(1..=512)
                    .suffix(" KiB"),
            );
            if ui.button("Save local profile").clicked() {
                let request = self.request.clone();
                self.start(ui, move |t| {
                    storage::save(&request)?;
                    t.send(Event::Status("Profile saved locally".into()))
                });
            }
        });
    }

    fn compose(&mut self, ui: &mut Ui, source: Option<Source<'_>>) {
        let r = &mut self.request;
        if r.provider == Provider::Mcp {
            self.mode = 0;
            self.extra.clear();
            ui.horizontal_wrapped(|ui| {
                for method in MCP {
                    if ui
                        .selectable_label(r.mcp_method == method, method)
                        .clicked()
                    {
                        r.mcp_method = method.into();
                        r.prompt = match method {
                            "tools/call" => r#"{"name":"","arguments":{}}"#,
                            "resources/read" => r#"{"uri":""}"#,
                            _ => "{}",
                        }
                        .into();
                    }
                }
            });
            ui.label("MCP request parameters · JSON object");
        } else {
            ui.horizontal_wrapped(|ui| {
                for kind in [
                    "Ask",
                    "Explain",
                    "Explain error",
                    "Complete selection",
                    "Generate tests",
                    "Refactor",
                    "Propose edits",
                ] {
                    ui.selectable_value(&mut r.kind, kind.into(), kind);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.strong("Context");
                ui.selectable_value(&mut self.mode, 0, "None");
                ui.selectable_value(&mut self.mode, 1, "Selection");
                ui.selectable_value(&mut self.mode, 2, "Active file");
                ui.checkbox(&mut self.include_history, "Include conversation");
            });
            ui.collapsing("Additional workspace files", |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut self.extra)
                        .desired_rows(2)
                        .hint_text("One workspace-relative path per line"),
                );
            });
        }
        ui.add(
            egui::TextEdit::multiline(&mut r.prompt)
                .desired_width(f32::INFINITY)
                .desired_rows(3)
                .hint_text("Prompt · do not include secrets"),
        );
        if ui.button("Prepare local preview").clicked() {
            let mut request = self.request.clone();
            if self.include_history && request.provider != Provider::Mcp {
                request.history = self.history.clone();
            }
            let active = source.map(|(p, t, range)| (p.to_owned(), t.clone(), range));
            let job = Job {
                root: self.root.clone(),
                request,
                mode: self.mode,
                active,
                extra: self.extra.clone(),
            };
            self.start(ui, move |t| {
                t.send(Event::Plan(Arc::new(context::prepare(job)?)))
            });
        }
        if self.request.provider != Provider::Mcp {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.keep, "Save future turns locally as plain text");
                if ui.button("New conversation").clicked() {
                    self.reset();
                    self.request.prompt.clear();
                }
                if ui.button("Load saved history").clicked() {
                    let root = self.root.clone();
                    self.start(ui, move |task| {
                        task.send(Event::History(storage::read_history(&root)?))
                    });
                }
            });
            if !self.history.is_empty() {
                ui.collapsing("Conversation", |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("agent-history")
                        .max_height(180.)
                        .show(ui, |ui| {
                            ui.label(&self.history);
                        });
                });
            }
        }
    }
    fn approve(&mut self, ui: &mut Ui, plan: Arc<Plan>) {
        let r = &plan.request;
        ui.strong(format!("{} · {}", r.provider.label(), plan.target));
        if r.provider.http() {
            ui.label(format!(
                "Model {} · {} · streaming",
                r.model,
                if r.authenticated {
                    "OS credential"
                } else {
                    "no credential"
                }
            ));
        } else if let Ok(args) = transport::arguments(r) {
            ui.monospace(serde_json::json!(args).to_string());
        }
        ui.label(format!(
            "Exact context · {} bytes · {} files",
            plan.payload.len(),
            plan.files.len()
        ));
        egui::ScrollArea::vertical()
            .id_salt("agent-plan")
            .max_height(230.)
            .show(ui, |ui| {
                ui.monospace(&plan.payload);
            });
        if r.provider == Provider::Mcp && r.mcp_method == "tools/call" {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "This tool may change external state. Check the tool and arguments.",
            );
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(if r.provider == Provider::Mcp {
                    "Approve and execute request once"
                } else {
                    "Approve and send once"
                })
                .clicked()
            {
                self.output.clear();
                self.usage.clear();
                self.changes = None;
                self.sent = Some(plan.clone());
                self.prepared = None;
                let root = self.root.clone();
                let keep = self.keep;
                let prior = self.history.clone();
                let plan = plan.clone();
                self.start(ui, move |task| {
                    let answer = transport::run(task, &plan)?;
                    if keep && plan.request.provider != Provider::Mcp {
                        storage::append(&root, &prior, &plan.request.prompt, &answer)?;
                    }
                    Ok(())
                });
            }
            if ui.button("Back to prompt").clicked() {
                self.prepared = None;
            }
        });
    }
    pub fn show(
        &mut self,
        ui: &mut Ui,
        root: &Path,
        trusted: bool,
        source: Option<Source<'_>>,
    ) -> Option<Vec<Change>> {
        if !trusted || self.root != root {
            self.suspend();
            self.root = root.to_owned();
        }
        self.poll();
        if !trusted {
            ui.label("Trust this workspace to use external agents.");
            return None;
        }
        if self.flight.is_some() {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label("Working…");
                if ui.button("Cancel").clicked() {
                    self.flight = None;
                    self.sent = None;
                    self.status = "Cancelled".into();
                }
            });
        } else if let Some(p) = self.prepared.clone() {
            self.approve(ui, p);
        } else {
            self.config(ui);
            if self.flight.is_none() && self.request.provider != Provider::Off {
                self.compose(ui, source);
            }
        }
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.error);
        }
        if !self.status.is_empty() {
            ui.label(&self.status);
        }
        if !self.usage.is_empty() {
            ui.small(&self.usage);
        }
        if !self.output.is_empty() {
            egui::ScrollArea::vertical()
                .id_salt("agent-response")
                .max_height(260.)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    ui.label(&self.output);
                });
        }
        if let Some(changes) = &self.changes {
            if ui
                .button(format!("Review edits in {} files", changes.len()))
                .clicked()
            {
                return self.changes.take();
            }
            if ui.button("Reject changes").clicked() {
                self.changes = None;
            }
        }
        None
    }
}

#[cfg(test)]
mod tests;
