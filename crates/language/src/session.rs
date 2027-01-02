//! The UI owns a bounded command sender. The worker owns all paths, protocol state,
//! subprocess I/O and conversion work. UI snapshots are replaced, never queued.
use crate::{
    Panel,
    document::{self, Doc, MAX_SOURCE, uri},
    rpc::Transport,
    syntax::Lines,
};
use crossbeam_channel::{Receiver, Sender, bounded};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

pub(crate) type Result<T> = std::result::Result<T, String>;

#[derive(Clone)]
pub(crate) struct Start {
    pub root: PathBuf,
    pub roots: Vec<PathBuf>,
    pub panel: Panel,
    pub id: String,
    pub program: String,
    pub args: Vec<String>,
    pub options: Value,
    pub settings: Value,
    pub doc: Doc,
}

#[derive(Clone, Default)]
pub(crate) struct Row {
    pub label: String,
    pub jump: Option<(PathBuf, usize, usize)>,
    pub patch: Option<Arc<Patch>>,
    pub workspace: Option<Arc<Vec<editor_search::Source>>>,
    pub links: Vec<(&'static str, &'static str, Value)>,
}

impl Row {
    pub fn text(label: impl Into<String>) -> Self {
        Self {
            label: clip(&label.into(), 4096),
            ..Default::default()
        }
    }
    pub fn link(mut self, title: &'static str, method: &'static str, params: Value) -> Self {
        self.links.push((title, method, params));
        self
    }
    pub fn location(mut self, path: Option<PathBuf>, line: usize, column: usize) -> Self {
        self.jump = path.map(|p| (p, line, column));
        self
    }
}

pub(crate) struct Patch {
    pub stops: crate::snippets::Stops,
    pub doc: Doc,
    pub preview: String,
    pub text: String,
}
#[derive(Clone, Default)]
pub(crate) struct View {
    pub status: String,
    pub ready: bool,
    pub closed: bool,
    pub started: bool,
    pub progress: crate::progress::Progress,
    pub waiting: usize,
    pub error: String,
    pub caps: Arc<Value>,
    pub results: Arc<Vec<Row>>,
    pub messages: VecDeque<Arc<str>>,
    pub diagnostic: Arc<Vec<Row>>,
    pub threads: Arc<Vec<Row>>,
    pub paused: bool,
    pub points: Arc<Vec<Row>>,
    pub stack: Arc<Vec<Row>>,
    pub scopes: Arc<Vec<Row>>,
    pub watches: Arc<BTreeMap<String, String>>,
    pub frame: Option<i64>,
    pub thread: Option<i64>,
    pub sem: Option<(Doc, Arc<Lines>)>,
    pub shown: Option<Doc>,
}
impl View {
    pub fn log(&mut self, msg: &str) {
        if msg.trim().is_empty() {
            return;
        }
        if self.messages.len() >= 120 {
            self.messages.pop_front();
        }
        self.messages.push_back(clip(msg.trim_end(), 2048).into());
    }
    pub fn supports(&self, field: &str) -> bool {
        supported(&self.caps[field])
    }
}
pub(crate) fn supported(v: &Value) -> bool {
    v.is_object() || v.as_bool() == Some(true)
}
pub(crate) fn clip(s: &str, limit: usize) -> String {
    if s.len() <= limit {
        return s.into();
    }
    let mut end = limit;
    while !s.is_char_boundary(end) {
        end -= 1
    }
    format!("{}…", &s[..end])
}

pub(crate) enum Command {
    Sync(Doc),
    CancelWork(Value),
    File(crate::FileChange, bool),
    Request(&'static str, Value, Doc),
    Cancel,
}

pub(crate) struct Session {
    pub panel: Panel,
    pub id: String,
    pub name: String,
    pub view: Arc<View>,
    tx: Sender<Command>,
    rx: Receiver<Arc<View>>,
    pub last: Option<Doc>,
}

impl Session {
    pub fn connect(ctx: egui::Context, start: Start) -> Self {
        let (tx, commands) = bounded(8);
        let (views, rx) = bounded(1);
        let stale = rx.clone();
        let default = Arc::new(View {
            status: "Starting…".into(),
            ..Default::default()
        });
        let session = Self {
            panel: start.panel,
            id: crate::profiles::id(&start.doc.path).into(),
            name: start.program.clone(),
            view: default.clone(),
            tx,
            rx,
            last: Some(start.doc.clone()),
        };
        std::thread::spawn(move || {
            let publish = |v: Arc<View>| {
                let _ = stale.try_recv();
                let _ = views.try_send(v);
                ctx.request_repaint();
            };
            let mut final_state = default;
            let result = Worker::new(start).and_then(|mut w| {
                let result = w.run(commands, &publish);
                w.shutdown();
                final_state = Arc::new(w.view);
                result
            });
            let v = Arc::make_mut(&mut final_state);
            v.ready = false;
            v.closed = true;
            v.waiting = 0;
            v.status = "Stopped".into();
            if let Err(e) = result {
                v.error = e;
            }
            publish(final_state);
        });
        session
    }
    pub fn refresh(&mut self) {
        if let Ok(v) = self.rx.try_recv() {
            self.view = v;
        }
        if self.tx.is_full() {
            return;
        }
        if self.panel == Panel::Language && self.view.closed {
            self.last = None;
        }
    }
    pub fn send(&self, cmd: Command) -> Result<()> {
        self.tx.try_send(cmd).map_err(|e| {
            if e.is_full() {
                "Session busy, retry".into()
            } else {
                "Session stopped".into()
            }
        })
    }
    pub fn sync(&mut self, doc: &Doc, ctx: &egui::Context) {
        if self.panel != Panel::Language
            || self.view.closed
            || self.last.as_ref().is_some_and(|d| d.current(doc))
        {
            return;
        }
        if self.send(Command::Sync(doc.clone())).is_ok() {
            self.last = Some(doc.clone());
        } else {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

pub(crate) struct Pending {
    pub method: &'static str,
    pub args: Value,
    pub doc: Doc,
    pub started: Instant,
}

pub(crate) struct Worker {
    pub start: Start,
    pub view: View,
    pub doc: Doc,
    pub version: i32,
    pub opened: bool,
    pub roots: Vec<PathBuf>,
    pub pending: BTreeMap<u64, Pending>,
    pub subscriptions: crate::operations::Subscriptions,
    pub dap: crate::dap::Debug,
    pub diagnostics: Vec<Value>,
    pub targets: Vec<Value>,
    transport: Transport,
    next: u64,
}

impl Worker {
    pub fn new(start: Start) -> Result<Self> {
        let mut roots = Vec::new();
        for root in std::iter::once(&start.root).chain(&start.roots) {
            if !root.is_dir() || !root.is_absolute() {
                return Err("Choose an existing absolute workspace folder".into());
            }
            roots.push(root.canonicalize().map_err(|e| e.to_string())?);
        }
        if start.panel == Panel::Language && !allowed(&roots, &start.doc.path) {
            return Err("Open a file inside an approved workspace folder first".into());
        }
        if start.panel == Panel::Language && start.doc.text.len_bytes() > MAX_SOURCE {
            return Err("Language server sync disabled above 2 MiB".into());
        }
        let transport = Transport::start(&start.program, &start.args, &start.root)?;
        let mut w = Self {
            view: View {
                status: "Initializing…".into(),
                ..Default::default()
            },
            doc: start.doc.clone(),
            start,
            transport,
            next: 0,
            roots,
            version: 0,
            opened: false,
            pending: BTreeMap::new(),
            subscriptions: Default::default(),
            dap: Default::default(),
            diagnostics: vec![],
            targets: vec![],
        };
        let (method, args) = match w.start.panel {
            Panel::Language => ("initialize", w.lsp_init()?),
            Panel::Debug => (
                "initialize",
                json!({"clientID":"sigil","adapterID":w.start.id,"pathFormat":"path","linesStartAt1":true,
                "columnsStartAt1":true,"supportsVariableType":true,"supportsVariablePaging":false,"supportsRunInTerminalRequest":false,
                "supportsProgressReporting":true,"supportsInvalidatedEvent":false}),
            ),
            Panel::Build => (
                "build/initialize",
                json!({"displayName":"SIGIL","version":env!("CARGO_PKG_VERSION"),"bspVersion":"2.1.0",
                "rootUri":uri(&w.start.root)?,"capabilities":{"languageIds":["java","kotlin","scala","rust","cpp","c","swift","python","typescript"]}}),
            ),
        };
        w.request(method, args)?;
        Ok(w)
    }
    fn run(&mut self, commands: Receiver<Command>, publish: &impl Fn(Arc<View>)) -> Result<()> {
        let mut repaint = Instant::now();
        let mut changed = true;
        loop {
            if changed && Instant::now() >= repaint {
                self.view.waiting = self.pending.len();
                publish(Arc::new(self.view.clone()));
                repaint = Instant::now() + Duration::from_millis(16);
                changed = false;
            }
            let wait = if changed {
                repaint.saturating_duration_since(Instant::now())
            } else if self.pending.is_empty() {
                Duration::from_secs(3600)
            } else {
                Duration::from_secs(1)
            };
            crossbeam_channel::select_biased! {
                recv(commands) -> cmd=>{
                    let Ok(cmd)=cmd else {return Ok(())};
                    self.view.error.clear();
                    if let Err(e)=self.command(cmd){self.view.error=e;}
                    changed=true;
                }
                recv(self.transport.incoming) -> msg=>{
                    let value=msg.map_err(|_|"Protocol disconnected")??;
                    self.message(value)?;
                    changed=true;
                }
                default(wait)=>{}
            }
            let expired = self
                .pending
                .iter()
                .find(|(_, p)| {
                    p.started.elapsed() > Duration::from_secs(60)
                        && !matches!(
                            p.method,
                            "launch"
                                | "attach"
                                | "buildTarget/test"
                                | "buildTarget/compile"
                                | "buildTarget/run"
                        )
                })
                .map(|(id, _)| *id);
            if let Some(id) = expired {
                let p = self.pending.remove(&id).unwrap();
                if p.method.ends_with("initialize") {
                    return Err("Initialization timed out".into());
                }
                self.view.error = format!("{} timed out", p.method);
                changed = true;
            }
        }
    }
    fn command(&mut self, cmd: Command) -> Result<()> {
        match cmd {
            Command::Sync(doc) => {
                if self.view.ready {
                    self.lsp_sync(doc)?
                } else {
                    self.doc = doc;
                }
            }
            Command::Cancel => self.cancel()?,
            Command::CancelWork(token) => self.cancel_work(token)?,
            Command::File(change, directory) => self.file_change(change, directory)?,
            Command::Request(name, params, doc) => {
                if !self.view.ready {
                    return Err("Wait for initialization".into());
                }
                match self.start.panel {
                    Panel::Language => {
                        self.lsp_sync(doc)?;
                        self.lsp_request(name, params)?;
                    }
                    Panel::Debug => {
                        self.doc = doc;
                        self.debug_request(name, params)?;
                    }
                    Panel::Build => self.build_request(name, params)?,
                }
            }
        }
        Ok(())
    }
    pub fn request(&mut self, method: &'static str, args: Value) -> Result<()> {
        if self.pending.len() >= 32 {
            return Err("Too many pending requests".into());
        }
        self.next += 1;
        let id = self.next;
        self.raw(if self.start.panel == Panel::Debug {
            json!({"seq":id,"type":"request","command":method,"arguments":args})
        } else {
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":args})
        })?;
        self.pending.insert(
            id,
            Pending {
                method,
                args,
                doc: self.doc.clone(),
                started: Instant::now(),
            },
        );
        Ok(())
    }
    pub fn raw(&self, v: Value) -> Result<()> {
        self.transport.send(v)
    }
    pub fn notify(&self, method: &str, args: Value) -> Result<()> {
        self.raw(json!({"jsonrpc":"2.0","method":method,"params":args}))
    }
    pub fn cancel(&mut self) -> Result<()> {
        let ids: Vec<_> = self
            .pending
            .iter()
            .filter(|(_, p)| !matches!(p.method, "initialize" | "build/initialize" | "cancel"))
            .map(|(&id, _)| id)
            .collect();
        for id in ids.into_iter().take(12) {
            if self.start.panel == Panel::Debug {
                if !self.view.supports("supportsCancelRequest") {
                    return Err(
                        "Adapter does not support cancellation. Stop the session instead.".into(),
                    );
                }
                self.request("cancel", json!({"requestId":id}))?;
            } else {
                self.notify("$/cancelRequest", json!({"id":id}))?;
            }
            self.pending.remove(&id);
        }
        Ok(())
    }
    pub fn file(&self, path: Option<PathBuf>) -> Option<PathBuf> {
        path.filter(|p| allowed(&self.roots, p))
    }
    pub fn local(&self, url: &Value) -> Option<PathBuf> {
        self.file(document::file_uri(url))
    }
    fn message(&mut self, v: Value) -> Result<()> {
        let debug = self.start.panel == Panel::Debug;
        if debug && v["type"] == "request" {
            self.next += 1;
            return self.raw(json!({"type":"response","seq":self.next,"request_seq":v["seq"],"command":v["command"],"success":false,"message":"Reverse requests are disabled"}));
        }
        if debug && v["type"] == "event" {
            return self.debug_event(v["event"].as_str().unwrap_or_default(), &v["body"]);
        }
        if !debug && let Some(method) = v["method"].as_str() {
            return self.server_message(method, &v["params"], v.get("id"));
        }
        let Some(id) = v[if debug { "request_seq" } else { "id" }].as_u64() else {
            return Ok(());
        };
        let Some(p) = self.pending.remove(&id) else {
            return Ok(());
        };
        if !v["error"].is_null() || (debug && v["success"] != true) {
            let reason = if debug {
                &v["message"]
            } else {
                &v["error"]["message"]
            };
            self.view.error = format!(
                "{}: {}",
                p.method,
                clip(reason.as_str().unwrap_or("Request failed"), 1024)
            );
            if p.method.ends_with("initialize") {
                return Err(self.view.error.clone());
            }
            if matches!(p.method, "launch" | "attach") {
                self.view.started = false;
            }
            return Ok(());
        }
        let result = &v[if debug { "body" } else { "result" }];
        let outcome = match self.start.panel {
            Panel::Language => self.lsp_response(p, result),
            Panel::Debug => self.debug_response(p, result),
            Panel::Build => self.build_response(p, result),
        };
        if let Err(e) = outcome {
            if !self.view.ready {
                return Err(e);
            }
            self.view.error = e;
        }
        Ok(())
    }
    fn shutdown(&mut self) {
        if self.view.ready {
            match self.start.panel {
                Panel::Debug => {
                    let _ =
                        self.request("disconnect", json!({"terminateDebuggee":self.dap.launched}));
                }
                panel => {
                    let build = panel == Panel::Build;
                    if !build
                        && self.opened
                        && let Ok(url) = uri(&self.doc.path)
                    {
                        let _ = self
                            .notify("textDocument/didClose", json!({"textDocument":{"uri":url}}));
                    }
                    let _ = self.request(
                        if build { "build/shutdown" } else { "shutdown" },
                        Value::Null,
                    );
                    let deadline = Instant::now() + Duration::from_millis(400);
                    while let Ok(Ok(v)) = self.transport.incoming.recv_deadline(deadline) {
                        if v["id"].as_u64() == Some(self.next) {
                            break;
                        }
                    }
                    let _ = self.notify(if build { "build/exit" } else { "exit" }, Value::Null);
                }
            }
        }
        self.transport.finish(Duration::from_millis(500));
    }
}

pub(crate) fn allowed(roots: &[PathBuf], path: &Path) -> bool {
    path.is_absolute()
        && path.is_file()
        && path
            .canonicalize()
            .is_ok_and(|p| roots.iter().any(|root| p.starts_with(root)))
}
