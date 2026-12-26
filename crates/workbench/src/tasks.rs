use crate::{
    packs::{Catalog, Picker},
    process::{Cancel, Job, Result, Step},
};
use egui::{RichText, ScrollArea, Ui};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

#[derive(Default, Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Definition {
    pub command: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
    pub depends: Vec<String>,
    pub timeout_secs: Option<u64>,
}
fn expand(name: &str, defs: &BTreeMap<String, Definition>, root: &Path) -> Result<Vec<Step>> {
    struct Walk<'a> {
        root: &'a Path,
        defs: &'a BTreeMap<String, Definition>,
        done: BTreeSet<String>,
        path: BTreeSet<String>,
        steps: Vec<Step>,
    }
    impl Walk<'_> {
        fn visit(&mut self, k: &str) -> Result<()> {
            if self.done.contains(k) {
                return Ok(());
            }
            if self.path.len() >= 64 || self.steps.len() >= 128 {
                return Err("Task graph is too large".into());
            }
            if !self.path.insert(k.to_owned()) {
                return Err(format!("Dependency cycle at {k}"));
            }
            let def = self
                .defs
                .get(k)
                .ok_or_else(|| format!("Unknown task {k}"))?;
            if def.command.is_empty()
                || def.cwd.is_absolute()
                || def.cwd.components().any(|c| {
                    !matches!(
                        c,
                        std::path::Component::CurDir | std::path::Component::Normal(_)
                    )
                })
            {
                return Err(format!(
                    "Invalid command or relative working directory in {k}"
                ));
            }
            for reference in &def.depends {
                self.visit(reference)?;
            }
            self.path.remove(k);
            self.done.insert(k.to_owned());
            self.steps.push(Step {
                exe: (&def.command).into(),
                args: def.args.iter().map(Into::into).collect(),
                env: def.env.clone(),
                cwd: self.root.join(&def.cwd),
                timeout: def.timeout_secs.map(Duration::from_secs),
                ..Step::default()
            });
            Ok(())
        }
    }
    let mut walk = Walk {
        root,
        defs,
        done: BTreeSet::new(),
        path: BTreeSet::new(),
        steps: vec![],
    };
    walk.visit(name)?;
    Ok(walk.steps)
}

#[derive(Clone)]
pub(crate) struct Plan {
    pub name: String,
    pub steps: Vec<Step>,
    pub mapping: Option<String>,
    pub notice: String,
}
impl Plan {
    pub fn new(name: impl Into<String>, steps: Vec<Step>) -> Self {
        Self {
            name: name.into(),
            steps,
            mapping: None,
            notice: String::new(),
        }
    }
}
#[derive(Default)]
struct Output {
    bytes: Vec<u8>,
    version: u64,
    dropped: bool,
}
impl Output {
    fn push(&mut self, data: &[u8]) {
        self.bytes.extend_from_slice(data);
        if self.bytes.len() > 256 * 1024 {
            self.dropped = true;
            self.bytes.drain(..self.bytes.len() - 192 * 1024);
        }
        self.version = self.version.wrapping_add(1);
    }
}
fn follow_link(line: &str, cwd: &Path, mapping: Option<&str>) -> Option<PathBuf> {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(
            r#"(?x)(?:^|\s|["'])([^\s"']+\.[A-Za-z0-9]+)(?::\d+|\(\d+|",\sline\s\d+)"#,
        )
        .unwrap()
    });
    let capture = re.captures(line)?;
    let raw = capture.get(1)?.as_str();
    let local = if let Some(remote) = mapping {
        raw.strip_prefix(remote)?.strip_prefix('/')?
    } else {
        raw
    };
    Some(cwd.join(local))
}
fn preview_link(log: &str) -> Option<String> {
    static PORT: OnceLock<regex::Regex> = OnceLock::new();
    let re = PORT.get_or_init(|| {
        regex::Regex::new(r"https?://(127\.0\.0\.1|localhost|0\.0\.0\.0|\[::1\]):([0-9]{1,5})\b")
            .unwrap()
    });
    let c = re.captures(log)?;
    let port = c[2].parse::<u16>().ok()?;
    if port == 0 {
        return None;
    }
    Some(c[0].replace("0.0.0.0", "127.0.0.1"))
}
fn run_chain(
    steps: Vec<Step>,
    stop: Cancel,
    root: &Path,
    mut output: impl FnMut(&[u8]),
) -> Result<()> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    for mut step in steps {
        stop.check()?;
        step.cwd = step.cwd.canonicalize().map_err(|e| e.to_string())?;
        if !step.cwd.starts_with(&root) {
            return Err("Task working directory leaves the workspace".into());
        }
        output(format!("\n› {}\n", step.display()).as_bytes());
        step.run(&stop, |_, bytes| output(bytes))?;
    }
    Ok(())
}
struct Run {
    plan: Plan,
    job: Option<Job<()>>,
    out: Arc<Mutex<Output>>,
    text: Vec<String>,
    version: u64,
    status: String,
    start: Instant,
    link: Option<String>,
    failed: bool,
}
impl Run {
    fn new(ctx: &egui::Context, plan: Plan, root: &Path) -> Self {
        let out = Arc::new(Mutex::new(Output::default()));
        let shared = out.clone();
        let steps = plan.steps.clone();
        let context = ctx.clone();
        let root = root.to_owned();
        let job = Job::spawn(ctx, move |stop| {
            run_chain(steps, stop, &root, |bytes| {
                if let Ok(mut state) = shared.lock() {
                    state.push(bytes);
                }
                context.request_repaint_after(Duration::from_millis(60));
            })
        });
        Self {
            job: Some(job),
            out,
            plan,
            version: 0,
            text: vec![],
            status: "Running".into(),
            start: Instant::now(),
            link: None,
            failed: false,
        }
    }
    fn receive(&mut self) {
        if let Some(done) = self.job.as_ref().and_then(Job::poll) {
            self.job = None;
            self.failed = done.is_err();
            self.status = format!(
                "{} · {:.2}s",
                done.err().unwrap_or_else(|| "Succeeded".into()),
                self.start.elapsed().as_secs_f32()
            );
        }
        if let Ok(shared) = self.out.try_lock()
            && shared.version != self.version
        {
            self.version = shared.version;
            let bytes = shared.bytes.clone();
            let dropped = shared.dropped;
            drop(shared);
            let s = String::from_utf8_lossy(&bytes);
            self.link = preview_link(&s);
            let mut lines = vec![];
            if dropped {
                lines.push("[Older output discarded]".into());
            }
            lines.extend(s.lines().map(|s| s.chars().take(8192).collect::<String>()));
            self.text = lines;
        }
    }
}
#[derive(Default)]
pub(crate) struct Tools {
    pub catalog: Option<Catalog>,
    discovery: Option<Job<Catalog>>,
    error: String,
    scanned: bool,
    picker: Picker,
    runs: Vec<Run>,
    selected: usize,
    pending: Option<Plan>,
    command: String,
}
impl Tools {
    pub fn inspect(&mut self, ctx: &egui::Context, root: &Path, force: bool) {
        if (!self.scanned || force) && self.discovery.is_none() {
            self.scanned = true;
            let dir = root.to_owned();
            self.discovery = Some(Job::spawn(ctx, move |stop| Catalog::scan(&dir, &stop)));
        }
        if let Some(done) = self.discovery.as_ref().and_then(Job::poll) {
            self.discovery = None;
            match done {
                Ok(catalog) => {
                    self.catalog = Some(catalog);
                    self.error.clear();
                    self.picker.reset();
                }
                Err(e) => {
                    self.error = e;
                    self.catalog = None;
                }
            }
        }
    }
    pub fn show(&mut self, ui: &mut Ui, root: &Path, packs: bool) -> Option<PathBuf> {
        let mut open = None;
        let mut rescan = false;
        if let Some(plan) = self.pending.take() {
            ui.horizontal_wrapped(|ui|{
                ui.strong(format!("Run {}?",plan.name));
                ui.weak("Tasks run with your account permissions. Review each command, including dependencies.");
            });
            if !plan.notice.is_empty() {
                ui.colored_label(ui.visuals().warn_fg_color, &plan.notice);
            }
            ScrollArea::vertical()
                .max_height((ui.available_height() - 35.).max(42.))
                .show(ui, |ui| {
                    for s in &plan.steps {
                        ui.weak(s.cwd.display().to_string());
                        ui.monospace(s.display());
                        if !s.env.is_empty() {
                            ui.weak(format!(
                                "Environment overrides · {}",
                                s.env.keys().cloned().collect::<Vec<_>>().join(", ")
                            ));
                        }
                    }
                });
            ui.horizontal(|ui| {
                if ui.button("Run now").clicked() {
                    self.runs.push(Run::new(ui.ctx(), plan, root));
                    self.selected = self.runs.len() - 1;
                } else if !ui.button("Cancel").clicked() {
                    self.pending = Some(plan);
                }
            });
            return None;
        }
        for run in &mut self.runs {
            run.receive();
        }
        let allow = self.runs.len() < 8;
        ui.horizontal_wrapped(|ui| {
            if self.discovery.is_some() {
                ui.spinner();
                ui.label("Reading manifests…");
            } else {
                rescan = ui.button("Rescan").clicked();
            }
            if !allow {
                ui.weak("Close a finished task to free a slot.");
            }
            if let Some(catalog) = &self.catalog {
                ui.weak(format!(
                    "{} modules · {} custom tasks",
                    catalog.modules.len(),
                    catalog.defs.len()
                ));
                if catalog.limited {
                    ui.weak("Scan limit reached. Open a smaller project root.");
                }
                if catalog.workspace_config && ui.button("Edit tasks").clicked() {
                    open = Some(root.join(".sigil/tasks.toml"));
                }
            }
            if !self.error.is_empty() {
                ui.colored_label(ui.visuals().error_fg_color, &self.error);
            }
        });
        if rescan {
            self.inspect(ui.ctx(), root, true);
        }
        let available = ui.available_height();
        let limit = if self.runs.is_empty() {
            available
        } else {
            (available * 0.42).max(42.)
        };
        ScrollArea::vertical().id_salt("tool-actions").max_height(limit).show(ui,|ui|{
            ui.add_enabled_ui(allow,|ui|{
                if let Some(catalog)=&self.catalog{
                    if packs{
                        match self.picker.show(ui,root,catalog,&mut open){
                            Ok(Some(plan))=>self.pending=Some(plan),Ok(None)=>(),Err(e)=>self.error=e
                        }
                    }else{
                        ui.horizontal_wrapped(|ui|{
                            for name in catalog.defs.keys(){
                                if ui.button(name).clicked(){
                                    match expand(name,&catalog.defs,root){
                                        Ok(steps)=>self.pending=Some(Plan::new(name,steps)),Err(e)=>self.error=e
                                    }
                                }
                            }
                            if catalog.defs.is_empty(){ui.weak("Define tasks in .sigil/tasks.toml or choose a module in Packs.");}
                        });
                    }
                }
                if !packs{
                    ui.horizontal_wrapped(|ui|{
                        ui.add(egui::TextEdit::singleline(&mut self.command).desired_width(350.).hint_text("program arguments   ·   no shell expansion"));
                        if ui.button("Review command").clicked(){
                            match shlex::split(&self.command){
                                Some(parts)if !parts.is_empty()=>{
                                    let argv=parts.iter().skip(1).map(String::as_str).collect::<Vec<_>>();
                                    self.pending=Some(Plan::new(&parts[0],vec![Step::new(root,&parts[0],&argv)]));
                                }
                                _=>self.error="Enter a program and balanced quotes".into()
                            }
                        }
                    });
                }
            });
        });
        let mut close = false;
        ui.horizontal_wrapped(|ui| {
            for (idx, item) in self.runs.iter().enumerate() {
                let dot = if item.job.is_some() {
                    "●"
                } else if item.failed {
                    "!"
                } else {
                    "✓"
                };
                if ui
                    .selectable_label(idx == self.selected, format!("{dot} {}", item.plan.name))
                    .clicked()
                {
                    self.selected = idx;
                }
            }
        });
        if let Some(run) = self.runs.get_mut(self.selected) {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&run.status).strong());
                if let Some(job) = &run.job {
                    if ui.button("Stop").clicked() {
                        job.cancel();
                    }
                } else {
                    if ui
                        .add_enabled(allow, egui::Button::new("Run again"))
                        .clicked()
                    {
                        self.pending = Some(run.plan.clone());
                    }
                    close = ui.button("Close").clicked();
                }
                if let Some(url) = &run.link {
                    if ui.button(format!("Open {url}")).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                    if ui.button("Use preview URL").clicked() {
                        self.picker.url = url.clone();
                    }
                }
                if ui.button("Copy output").clicked() {
                    ui.ctx().copy_text(run.text.join("\n"));
                }
            });
            let height = ui.text_style_height(&egui::TextStyle::Monospace);
            ScrollArea::both()
                .stick_to_bottom(true)
                .id_salt(("task-log", self.selected))
                .show_rows(ui, height, run.text.len(), |ui, range| {
                    for idx in range {
                        let line = &run.text[idx];
                        let cwd = &run.plan.steps.last().expect("nonempty task").cwd;
                        if let Some(path) = follow_link(line, cwd, run.plan.mapping.as_deref()) {
                            if ui
                                .link(RichText::new(line).monospace())
                                .on_hover_text("Open diagnostic file")
                                .clicked()
                            {
                                open = Some(path);
                            }
                        } else {
                            ui.monospace(line);
                        }
                    }
                });
        }
        if close {
            self.runs.remove(self.selected);
            self.selected = self.selected.min(self.runs.len().saturating_sub(1));
        }
        open
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dependency_order_cycle_and_cwd() {
        let mut defs = BTreeMap::new();
        for (name, deps) in [
            ("check", vec![]),
            ("build", vec!["check"]),
            ("test", vec!["check", "build"]),
        ] {
            defs.insert(
                name.to_owned(),
                Definition {
                    command: name.into(),
                    depends: deps.into_iter().map(String::from).collect(),
                    ..Default::default()
                },
            );
        }
        let root = Path::new(".");
        assert_eq!(
            expand("test", &defs, root)
                .unwrap()
                .iter()
                .map(Step::display)
                .collect::<Vec<_>>(),
            ["check", "build", "test"]
        );
        defs.get_mut("check").unwrap().depends.push("test".into());
        assert!(expand("test", &defs, root).is_err());
        defs.get_mut("build").unwrap().cwd = "../escape".into();
        assert!(expand("build", &defs, root).is_err());
    }
    #[test]
    fn parse_diagnostics_and_urls() {
        let p = Path::new("project");
        assert_eq!(
            follow_link(" --> src/main.rs:10:5", p, None),
            Some(p.join("src/main.rs"))
        );
        assert_eq!(
            follow_link(
                "/Users/build/test.swift:3:9: error",
                p,
                Some("/Users/build")
            ),
            Some(p.join("test.swift"))
        );
        assert_eq!(
            preview_link(" Local: http://localhost:5173/").as_deref(),
            Some("http://localhost:5173")
        );
        assert!(preview_link("http://example.com:123/").is_none());
    }
}
