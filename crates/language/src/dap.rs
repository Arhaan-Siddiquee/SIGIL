//! DAP lifecycle and immutable UI snapshots. Only explicit launch and attach
//! requests create a debuggee. A reverse runInTerminal request is never honored.
use crate::session::{Pending, Result, Row, Worker, clip};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

#[derive(Default)]
pub(crate) struct Debug {
    pub launched: bool,
    initialized: bool,
    configuring: bool,
    points: BTreeMap<PathBuf, Vec<Value>>,
    filters: Vec<String>,
}

fn rows(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten().take(256)
}
fn name(v: &Value) -> &str {
    v["name"].as_str().unwrap_or_default()
}
fn variable(v: &Value, label: String) -> Row {
    let row = Row::text(label);
    if v["variablesReference"].as_i64().unwrap_or(0) > 0 {
        row.link(
            "Inspect",
            "variables",
            json!({"variablesReference":v["variablesReference"]}),
        )
    } else {
        row
    }
}

impl Worker {
    fn push_breakpoints(&mut self, path: &PathBuf) -> Result<()> {
        let Some(points) = self.dap.points.get(path) else {
            return Ok(());
        };
        self.request(
            "setBreakpoints",
            json!({"source":{"path":path},"breakpoints":points,"sourceModified":false}),
        )
    }
    fn finish_config(&mut self) -> Result<()> {
        if self.dap.configuring
            && !self
                .pending
                .values()
                .any(|p| matches!(p.method, "setBreakpoints" | "setExceptionBreakpoints"))
        {
            self.dap.configuring = false;
            if self.view.supports("supportsConfigurationDoneRequest") {
                self.request("configurationDone", json!({}))?;
            }
        }
        Ok(())
    }
    fn set_breakpoint(&mut self, point: Value) -> Result<()> {
        let path = self
            .file(Some(self.doc.path.clone()))
            .ok_or("Select a saved source inside your workspace")?;
        let line = point["line"]
            .as_u64()
            .filter(|n| *n > 0)
            .ok_or("Choose a source line")?;
        if self.dap.points.len() >= 8 && !self.dap.points.contains_key(&path) {
            return Err("Breakpoint file limit reached".into());
        }
        let items = self.dap.points.entry(path.clone()).or_default();
        if let Some(idx) = items.iter().position(|p| p["line"] == line) {
            items.remove(idx);
        } else if items.len() < 128 {
            items.push(point);
        } else {
            return Err("Breakpoint limit reached".into());
        }
        let mut visible = Vec::new();
        for (path, points) in &self.dap.points {
            for p in points {
                let line = p["line"].as_u64().unwrap_or(1) as usize;
                let label = format!(
                    "{}:{} {} {}",
                    path.file_name().unwrap_or_default().to_string_lossy(),
                    line,
                    p["condition"].as_str().unwrap_or(""),
                    p["logMessage"].as_str().unwrap_or("")
                );
                visible.push(Row::text(label).location(
                    Some(path.clone()),
                    line.saturating_sub(1),
                    0,
                ));
            }
        }
        self.view.points = Arc::new(visible);
        if self.dap.initialized {
            self.push_breakpoints(&path)?;
        }
        Ok(())
    }
    pub fn debug_request(&mut self, name: &'static str, args: Value) -> Result<()> {
        match name {
            "launch" | "attach" => {
                if self.view.started {
                    return Err("A debuggee is already active".into());
                }
                if !args.is_object() {
                    return Err("Launch arguments must be a JSON object".into());
                }
                self.request(name, args)?;
                self.view.started = true;
                self.dap.launched = name == "launch";
                self.view.status = "Starting debuggee…".into();
                Ok(())
            }
            "toggleBreakpoint" => self.set_breakpoint(args),
            "exceptionFilters" => {
                self.dap.filters = rows(&args)
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect();
                if self.dap.initialized {
                    self.request(
                        "setExceptionBreakpoints",
                        json!({"filters":self.dap.filters}),
                    )?;
                }
                Ok(())
            }
            "watch" => {
                if self.view.watches.len() >= 8 {
                    return Err("Maximum eight live watches".into());
                }
                let expression = args.as_str().ok_or("Invalid expression")?;
                Arc::make_mut(&mut self.view.watches).insert(expression.into(), "Pending".into());
                if let Some(frame) = self.view.frame {
                    self.request(
                        "evaluate",
                        json!({"expression":expression,"frameId":frame,"context":"watch"}),
                    )?;
                }
                Ok(())
            }
            "removeWatch" => {
                Arc::make_mut(&mut self.view.watches).remove(args.as_str().unwrap_or(""));
                Ok(())
            }
            "scopes" => {
                let frame = args["frameId"].as_i64().ok_or("Missing frame")?;
                self.retire_inspection(false);
                self.view.frame = Some(frame);
                self.request("scopes", args)?;
                for expr in self.view.watches.keys().cloned().collect::<Vec<_>>() {
                    self.request(
                        "evaluate",
                        json!({"frameId":frame,"expression":expr,"context":"watch"}),
                    )?;
                }
                Ok(())
            }
            "continue" | "next" | "stepIn" | "stepOut" | "restart" | "terminate" => {
                self.request(name, args)?;
                self.retire_inspection(true);
                Ok(())
            }
            "stackTrace" => {
                self.retire_inspection(true);
                self.view.thread = args["threadId"].as_i64();
                self.request("stackTrace", args)
            }
            _ => self.request(name, args),
        }
    }
    // Frame and variable references expire on resume. Retire request IDs
    // immediately so late successes and failures cannot affect another stop.
    fn retire_inspection(&mut self, stack: bool) {
        self.pending.retain(|_, p| {
            !matches!(p.method, "scopes" | "variables" | "evaluate")
                && !(stack && matches!(p.method, "stackTrace" | "threads"))
        });
        if stack {
            self.view.stack = Arc::default();
        }
        for value in Arc::make_mut(&mut self.view.watches).values_mut() {
            *value = "Pending".into();
        }
        self.view.scopes = Arc::default();
        self.view.frame = None;
        self.view.results = Arc::default();
    }
    fn clear_frames(&mut self) {
        self.retire_inspection(true);
        self.view.paused = false;
    }
    pub fn debug_event(&mut self, event: &str, data: &Value) -> Result<()> {
        match event {
            "initialized" => {
                self.dap.initialized = true;
                self.dap.configuring = true;
                for path in self.dap.points.keys().cloned().collect::<Vec<_>>() {
                    self.push_breakpoints(&path)?;
                }
                if self.view.caps["exceptionBreakpointFilters"].is_array() {
                    self.request(
                        "setExceptionBreakpoints",
                        json!({"filters":self.dap.filters}),
                    )?;
                }
                self.finish_config()?;
            }
            "stopped" => {
                self.clear_frames();
                self.view.paused = true;
                self.view.thread = data["threadId"].as_i64();
                self.view.status =
                    format!("Paused · {}", data["reason"].as_str().unwrap_or("event"));
                self.request("threads", json!({}))?;
            }
            "continued" => {
                self.clear_frames();
                self.view.status = "Running".into();
            }
            "thread" if self.view.thread.is_none() && data["reason"] == "started" => {
                self.view.thread = data["threadId"].as_i64();
            }
            "debugpyWaitingForServer" => {
                if let (Some(host), Some(port)) = (data["host"].as_str(), data["port"].as_u64())
                    && let Ok(host) = host.parse::<std::net::IpAddr>()
                    && let Ok(port) = u16::try_from(port)
                    && port != 0
                {
                    let addr = std::net::SocketAddr::new(host, port);
                    self.view.log(&format!("Waiting for debugpy at {addr}"));
                }
            }
            "output" => self.view.log(data["output"].as_str().unwrap_or_default()),
            "process" => self.view.log(&format!("Process {}", name(data))),
            "exited" | "terminated" => {
                self.clear_frames();
                self.view.started = false;
                self.view.thread = None;
                self.view.threads = Arc::default();
                self.dap.initialized = false;
                self.view.status = if event == "exited" {
                    format!("Exit {}", data["exitCode"])
                } else {
                    "Terminated".into()
                };
                self.view.log(&self.view.status.clone());
            }
            "progressStart" | "progressUpdate" => {
                self.view.log(data["message"].as_str().unwrap_or_default())
            }
            _ => (),
        }
        Ok(())
    }
    pub fn debug_response(&mut self, p: Pending, v: &Value) -> Result<()> {
        match p.method {
            "initialize" => {
                self.view.ready = true;
                self.view.caps = Arc::new(v.clone());
                self.view.status = "Ready · configure breakpoints and launch".into();
            }
            "launch" | "attach" | "configurationDone" | "restart" => {
                if !self.view.paused {
                    self.view.status = "Running".into();
                }
            }
            "setBreakpoints" => {
                for b in rows(&v["breakpoints"]) {
                    let state = if b["verified"] == true {
                        "Verified"
                    } else {
                        "Pending or rejected"
                    };
                    self.view.log(&format!(
                        "{state} breakpoint · {} {}",
                        b["line"],
                        b["message"].as_str().unwrap_or("")
                    ));
                }
                self.finish_config()?;
            }
            "setExceptionBreakpoints" => self.finish_config()?,
            "threads" => {
                let mut threads = Vec::new();
                for t in rows(&v["threads"]) {
                    if self.view.thread.is_none() {
                        self.view.thread = t["id"].as_i64();
                    }
                    threads.push(Row::text(format!("{} · {}", t["id"], name(t))).link(
                        "Stack",
                        "stackTrace",
                        json!({"threadId":t["id"],"levels":64}),
                    ));
                }
                self.view.threads = Arc::new(threads);
                if let Some(id) = self.view.thread
                    && self.view.paused
                {
                    self.request("stackTrace", json!({"threadId":id,"levels":64}))?;
                }
            }
            "stackTrace" if self.view.paused => {
                let mut stack = Vec::new();
                for frame in rows(&v["stackFrames"]) {
                    let path = self.file(frame["source"]["path"].as_str().map(PathBuf::from));
                    let line = (frame["line"].as_u64().unwrap_or(1) as usize).saturating_sub(1);
                    let col = (frame["column"].as_u64().unwrap_or(1) as usize).saturating_sub(1);
                    stack.push(
                        Row::text(format!(
                            "{} · {}:{}",
                            name(frame),
                            name(&frame["source"]),
                            line + 1
                        ))
                        .location(path, line, col)
                        .link(
                            "Scopes",
                            "scopes",
                            json!({"frameId":frame["id"]}),
                        ),
                    );
                }
                self.view.stack = Arc::new(stack);
                if let Some(id) = v["stackFrames"].get(0).and_then(|f| f["id"].as_i64()) {
                    self.debug_request("scopes", json!({"frameId":id}))?;
                }
            }
            "scopes" if self.view.paused => {
                self.view.scopes = Arc::new(
                    rows(&v["scopes"])
                        .map(|s| variable(s, name(s).into()))
                        .collect(),
                );
                if let Some(scope) = rows(&v["scopes"]).find(|s| {
                    s["expensive"] != true && s["variablesReference"].as_i64().unwrap_or(0) > 0
                }) {
                    self.request(
                        "variables",
                        json!({"variablesReference":scope["variablesReference"]}),
                    )?;
                }
            }
            "variables" if self.view.paused => {
                self.view.results = Arc::new(
                    rows(&v["variables"])
                        .map(|item| {
                            variable(
                                item,
                                format!(
                                    "{} = {}",
                                    name(item),
                                    item["value"].as_str().unwrap_or("")
                                ),
                            )
                        })
                        .collect(),
                );
            }
            "evaluate" => {
                let result = clip(v["result"].as_str().unwrap_or(""), 4096);
                if p.args["context"] == "watch" {
                    if let Some(value) = Arc::make_mut(&mut self.view.watches)
                        .get_mut(p.args["expression"].as_str().unwrap_or(""))
                    {
                        *value = result;
                    }
                } else {
                    self.view.log(&result);
                    self.view.results = Arc::new(vec![variable(v, result)]);
                }
            }
            _ => (),
        }
        Ok(())
    }
}
