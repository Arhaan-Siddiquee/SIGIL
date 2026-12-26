use super::*;
use editor_buffer::{Buffer, Snapshot};
use egui::{Color32, Context, RichText, Ui};
use std::{
    collections::HashSet,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError, sync_channel},
    },
    time::Duration,
};

struct Invocation {
    runtime: Runtime,
    index: usize,
    source: String,
}
enum Plan {
    Run(Vec<Invocation>),
    Files(BTreeMap<PathBuf, String>),
}
type Spans = Vec<(Range<usize>, editor_language::Kind)>;
enum Response {
    Parsed(Arc<Document>, Vec<Spans>),
    Prepared(Plan),
    Finished(Vec<(Range<usize>, String)>),
    Written(Vec<PathBuf>),
}
struct Job {
    cancel: Arc<AtomicBool>,
    rx: Receiver<Result<Response, String>>,
    trusted: bool,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release)
    }
}

pub struct Notebook {
    snapshot: Option<Snapshot>,
    path: Option<PathBuf>,
    root: PathBuf,
    doc: Option<Arc<Document>>,
    colors: Vec<Spans>,
    folded: HashSet<usize>,
    page: usize,
    runtimes: BTreeMap<String, Runtime>,
    export_name: String,
    timeout: u64,
    job: Option<Job>,
    preview: Option<Plan>,
    message: String,
}
impl Default for Notebook {
    fn default() -> Self {
        Self {
            snapshot: None,
            path: None,
            root: PathBuf::new(),
            doc: None,
            colors: Vec::new(),
            folded: HashSet::new(),
            page: 0,
            runtimes: BTreeMap::new(),
            export_name: String::new(),
            timeout: 20,
            job: None,
            preview: None,
            message: String::new(),
        }
    }
}
fn colored(ui: &Ui, code: &str, spans: &Spans) -> egui::text::LayoutJob {
    use editor_language::Kind::*;
    let mut layout = egui::text::LayoutJob::default();
    let normal = ui.visuals().text_color();
    let mut push = |s: &str, color: Color32| {
        layout.append(
            s,
            0.,
            egui::TextFormat {
                font_id: egui::FontId::monospace(13.),
                color,
                ..Default::default()
            },
        );
    };
    let mut from = 0;
    for (r, kind) in spans {
        if r.start < from || code.get(r.clone()).is_none() {
            continue;
        }
        let c = if ui.visuals().dark_mode {
            match kind {
                Keyword | Operator => Color32::from_rgb(201, 157, 255),
                Comment => Color32::from_rgb(142, 157, 171),
                String => Color32::from_rgb(148, 212, 166),
                Function | Tag => Color32::from_rgb(124, 204, 255),
                Number | Type | Constant => Color32::from_rgb(245, 187, 129),
                _ => normal,
            }
        } else {
            match kind {
                Keyword | Operator => Color32::from_rgb(104, 42, 147),
                Comment => Color32::from_rgb(78, 91, 99),
                String => Color32::from_rgb(17, 102, 65),
                Function | Tag => Color32::from_rgb(0, 81, 150),
                Number | Type | Constant => Color32::from_rgb(160, 58, 0),
                _ => normal,
            }
        };
        push(&code[from..r.start], normal);
        push(&code[r.clone()], c);
        from = r.end;
    }
    push(&code[from..], normal);
    layout
}

impl Notebook {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn cancel(&self) {
        if let Some(job) = &self.job {
            job.cancel.store(true, Ordering::Release)
        }
    }
    fn start(
        &mut self,
        ctx: &Context,
        trusted: bool,
        work: impl FnOnce(&AtomicBool) -> Result<Response, String> + Send + 'static,
    ) {
        if self.busy() {
            return;
        }
        let (tx, rx) = sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let signal = cancel.clone();
        let ctx = ctx.clone();
        let started = std::thread::Builder::new()
            .name("notebook".into())
            .spawn(move || {
                let _ = tx.send(work(&signal));
                ctx.request_repaint()
            });
        match started {
            Err(e) => self.message = e.to_string(),
            Ok(_) => {
                self.job = Some(Job {
                    cancel,
                    rx,
                    trusted,
                })
            }
        }
    }
    fn sync(
        &mut self,
        ctx: &Context,
        root: &Path,
        path: Option<&Path>,
        buf: &mut Buffer,
        trusted: bool,
    ) {
        let same = self.root == root
            && self.path.as_deref() == path
            && self.snapshot.as_ref().is_some_and(|s| s.is_current(buf));
        if let Some(job) = &self.job {
            if !same || job.trusted && !trusted {
                job.cancel.store(true, Ordering::Release)
            }
            let result = match job.rx.try_recv() {
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err("Notebook worker stopped".into()),
                Ok(v) => v,
            };
            self.job = None;
            if same {
                match result {
                    Ok(Response::Parsed(doc, colors)) => {
                        for block in &doc.blocks {
                            self.runtimes
                                .entry(block.language.clone())
                                .or_insert_with(|| Runtime::for_language(&block.language));
                        }
                        self.doc = Some(doc);
                        self.colors = colors;
                    }
                    Ok(Response::Prepared(plan)) => self.preview = Some(plan),
                    Ok(Response::Written(paths)) => {
                        self.message = format!("Created {} files", paths.len())
                    }
                    Ok(Response::Finished(edits)) => {
                        let count = edits.len();
                        if buf.apply_edits(edits) {
                            self.message =
                                format!("Inserted results for {count} blocks. Save to persist.");
                            ctx.request_repaint();
                        }
                    }
                    Err(e) => self.message = e,
                }
            } else {
                self.message = "Document changed. No background result was inserted.".into();
            }
        }
        if !same {
            if self.root != root || self.path.as_deref() != path {
                self.folded.clear();
                self.page = 0;
                self.export_name = path
                    .and_then(Path::file_stem)
                    .and_then(|v| v.to_str())
                    .map_or_else(|| "notebook".into(), |v| format!("{v}-export"));
                self.message.clear();
            }
            self.root = root.to_owned();
            self.path = path.map(Path::to_owned);
            self.preview = None;
            self.doc = None;
            let snapshot = buf.snapshot();
            self.snapshot = Some(snapshot.clone());
            self.start(ctx, false, move |cancel| {
                if snapshot.rope().len_bytes() > MAX_SOURCE {
                    return Err("Notebook view is limited to 2 MiB".into());
                }
                let doc = Document::parse(&snapshot.rope().to_string())?;
                let mut colors = Vec::new();
                for block in &doc.blocks {
                    if cancel.load(Ordering::Acquire) {
                        return Err("Cancelled".into());
                    }
                    colors.push(editor_language::highlight_block(
                        &block.language,
                        &block.source,
                    ))
                }
                Ok(Response::Parsed(Arc::new(doc), colors))
            });
        }
    }

    fn prepare(&mut self, ctx: &Context, doc: Arc<Document>, which: Vec<usize>) {
        let profiles = self.runtimes.clone();
        self.start(ctx, false, move |_| {
            if which.is_empty() {
                return Err("Select one or more source blocks first".into());
            }
            let mut invocations = Vec::new();
            let mut bytes = 0;
            for index in which {
                let block = &doc.blocks[index];
                let source = doc.expanded(index)?;
                bytes += source.len();
                if bytes > MAX_SOURCE {
                    return Err("Combined scripts exceed 2 MiB".into());
                }
                let runtime = profiles
                    .get(&block.language)
                    .ok_or("Missing runtime")?
                    .clone();
                if runtime.program.trim().is_empty() {
                    return Err(format!(
                        "Choose an executable for {} in Runtimes",
                        block.language
                    ));
                }
                invocations.push(Invocation {
                    runtime,
                    index,
                    source,
                });
            }
            Ok(Response::Prepared(Plan::Run(invocations)))
        })
    }
    fn approve(&mut self, ctx: &Context, doc: Arc<Document>, trusted: bool) {
        if !trusted {
            return;
        }
        let Some(plan) = self.preview.take() else {
            return;
        };
        let root = self.root.clone();
        let timeout = Duration::from_secs(self.timeout);
        self.start(ctx, true, move |cancel| {
            if cancel.load(Ordering::Acquire) {
                return Err("Cancelled".into());
            }
            match plan {
                Plan::Run(invocations) => {
                    let mut edits = Vec::new();
                    let mut total = 0;
                    for i in invocations {
                        let output =
                            execute(&root, trusted, &i.runtime, &i.source, timeout, cancel)
                                .map_err(|e| format!("Block {} · {e}", i.index + 1))?;
                        let edit = doc.blocks[i.index].result_edit(&output);
                        total += edit.1.len();
                        if total > MAX_SOURCE {
                            return Err("Combined results exceed 2 MiB".into());
                        }
                        edits.push(edit);
                    }
                    if cancel.load(Ordering::Acquire) {
                        return Err("Cancelled".into());
                    }
                    Ok(Response::Finished(edits))
                }
                Plan::Files(files) => write_new(&root, trusted, &files).map(Response::Written),
            }
        })
    }
    pub fn show(
        &mut self,
        ui: &mut Ui,
        root: &Path,
        trusted: bool,
        path: Option<&Path>,
        buf: &mut Buffer,
    ) {
        let ctx = ui.ctx().clone();
        self.sync(&ctx, root, path, buf, trusted);
        if let Some(job) = &self.job {
            ui.horizontal(|ui| {
                ui.spinner();
                if job.trusted && ui.button("Cancel").clicked() {
                    self.cancel()
                }
                ui.label(if job.trusted {
                    "Running…"
                } else {
                    "Reading notebook…"
                });
            });
            return;
        }
        if !self.message.is_empty() {
            ui.weak(&self.message);
        }
        let Some(doc) = self.doc.clone() else { return };
        if let Some(plan) = self.preview.as_ref() {
            ui.strong(format!("Review in {}", root.display()));
            match plan {
                Plan::Run(_) => {
                    ui.label(format!(
                        "This code has your account's permissions. Timeout per block is {} s.",
                        self.timeout
                    ));
                }
                Plan::Files(_) => {
                    ui.label("Only new files in existing workspace directories will be created.");
                }
            };
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(trusted, egui::Button::new("Approve and continue"))
                    .clicked()
                {
                    self.approve(&ctx, doc.clone(), trusted);
                }
                if ui.button("Cancel").clicked() {
                    self.preview = None;
                }
            });
            egui::ScrollArea::vertical().show(ui, |ui| match &self.preview {
                Some(Plan::Run(items)) => {
                    for item in items {
                        ui.separator();
                        ui.label(format!(
                            "Block {} · {} {:?} <temporary .{} file>",
                            item.index + 1,
                            item.runtime.program,
                            item.runtime.args,
                            item.runtime.extension
                        ));
                        ui.monospace(&item.source);
                    }
                }
                Some(Plan::Files(files)) => {
                    for (path, code) in files {
                        ui.separator();
                        ui.strong(path.display().to_string());
                        ui.monospace(code);
                    }
                }
                None => {}
            });
            return;
        }
        if !trusted {
            ui.weak("Trust this workspace to run code or generate files.");
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    trusted && !doc.blocks.is_empty(),
                    egui::Button::new("Run selection"),
                )
                .clicked()
            {
                self.prepare(&ctx, doc.clone(), doc.selected(&buf.selections));
            }
            if ui
                .add_enabled(
                    trusted && doc.blocks.iter().any(|b| b.tangle.is_some()),
                    egui::Button::new("Tangle"),
                )
                .clicked()
            {
                let d = doc.clone();
                self.start(&ctx, false, move |_| {
                    d.tangle().map(Plan::Files).map(Response::Prepared)
                });
            }
            ui.menu_button("Export", |ui| {
                ui.label("New file name without extension");
                ui.text_edit_singleline(&mut self.export_name);
                for ext in ["md", "html"] {
                    if ui
                        .add_enabled(
                            trusted && !self.export_name.trim().is_empty(),
                            egui::Button::new(format!(".{ext}")),
                        )
                        .clicked()
                    {
                        let d = doc.clone();
                        let path = PathBuf::from(format!("{}.{ext}", self.export_name));
                        self.start(&ctx, false, move |_| {
                            runtime::safe_name(&path)?;
                            let text = if ext == "md" { d.markdown() } else { d.html() };
                            Ok(Response::Prepared(Plan::Files(BTreeMap::from([(
                                path, text,
                            )]))))
                        });
                        ui.close();
                    }
                }
            });
            ui.menu_button("Runtimes", |ui| {
                ui.add(
                    egui::DragValue::new(&mut self.timeout)
                        .range(1..=300)
                        .suffix(" s timeout"),
                );
                for (language, runtime) in &mut self.runtimes {
                    ui.collapsing(language, |ui| {
                        ui.label("Executable");
                        ui.text_edit_singleline(&mut runtime.program);
                        ui.label("Arguments, one per line");
                        let mut args = runtime.args.join("\n");
                        if ui.text_edit_multiline(&mut args).changed() {
                            runtime.args = args.split('\n').map(str::to_owned).collect()
                        }
                        if ui.button("Reset runtime").clicked() {
                            *runtime = Runtime::for_language(language);
                        }
                    });
                }
            });
        });
        if doc.rows.is_empty() {
            ui.weak("Write * TODO Title and a #+begin_src python … #+end_src block, or a fenced Markdown block.");
        }
        let mut hidden = None;
        let mut visible = Vec::new();
        for (i, row) in doc.rows.iter().enumerate() {
            if let Kind::Heading { level, .. } = row.kind {
                if hidden.is_some_and(|n| level <= n) {
                    hidden = None;
                }
                if hidden.is_some() {
                    continue;
                }
                if self.folded.contains(&i) {
                    hidden = Some(level)
                }
            } else if hidden.is_some() {
                continue;
            }
            visible.push(i);
        }
        const PAGE: usize = 150;
        let pages = visible.len().div_ceil(PAGE).max(1);
        self.page = self.page.min(pages - 1);
        if pages > 1 {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(self.page > 0, egui::Button::new("Previous"))
                    .clicked()
                {
                    self.page -= 1;
                }
                ui.label(format!("{} / {pages}", self.page + 1));
                if ui
                    .add_enabled(self.page + 1 < pages, egui::Button::new("Next"))
                    .clicked()
                {
                    self.page += 1;
                }
            });
        }
        egui::ScrollArea::vertical()
            .id_salt(("notebook", self.page))
            .show(ui, |ui| {
                for &i in visible.iter().skip(self.page * PAGE).take(PAGE) {
                    let row = &doc.rows[i];
                    ui.push_id(i, |ui| match &row.kind {
                        Kind::Heading { level, title, todo } => {
                            ui.separator();
                            ui.horizontal_wrapped(|ui| {
                                ui.add_space(8. * level.saturating_sub(1).min(6) as f32);
                                if ui
                                    .small_button(if self.folded.contains(&i) {
                                        "+"
                                    } else {
                                        "−"
                                    })
                                    .clicked()
                                    && !self.folded.remove(&i)
                                {
                                    self.folded.insert(i);
                                }
                                if let Some((range, done)) = todo
                                    && ui
                                        .small_button(if *done { "DONE" } else { "TODO" })
                                        .clicked()
                                {
                                    buf.apply_edits(vec![(
                                        range.clone(),
                                        if *done {
                                            "TODO".to_owned()
                                        } else {
                                            "DONE".to_owned()
                                        },
                                    )]);
                                }
                                if ui.link(RichText::new(title).strong()).clicked() {
                                    buf.set_selections(vec![Selection::caret(row.pos)])
                                }
                            });
                        }
                        Kind::Checkbox {
                            mark,
                            checked,
                            label,
                        } => {
                            let mut on = *checked;
                            if ui.checkbox(&mut on, label).changed() {
                                buf.apply_edits(vec![(
                                    *mark..*mark + 1,
                                    if on { "X".to_owned() } else { " ".to_owned() },
                                )]);
                            }
                        }
                        Kind::Code(n) => {
                            let b = &doc.blocks[*n];
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .link(format!("{} · {}", row.line + 1, b.language))
                                    .clicked()
                                {
                                    buf.set_selections(vec![Selection::caret(row.pos)])
                                }
                                if let Some(name) = &b.name {
                                    ui.weak(name);
                                }
                                if ui.add_enabled(trusted, egui::Button::new("Run")).clicked() {
                                    self.prepare(&ctx, doc.clone(), vec![*n]);
                                }
                                if let Some(target) = &b.tangle {
                                    ui.weak(target.display().to_string());
                                }
                            });
                            ui.label(colored(ui, &b.source, &self.colors[*n]));
                            if !b.output.is_empty() {
                                ui.weak("Results");
                                ui.monospace(&b.output);
                            }
                        }
                        Kind::Link { target, label } => {
                            if target.starts_with("https://") || target.starts_with("http://") {
                                ui.hyperlink_to(label, target);
                            } else if ui.link(label).on_hover_text(target).clicked() {
                                let key = target.trim_start_matches(['#', '*']);
                                if let Some(&n) = doc.names.get(key) {
                                    buf.set_selections(vec![Selection::caret(
                                        doc.blocks[n].span.start,
                                    )])
                                } else if let Some(dest) = doc.rows.iter().find(
                                    |r| matches!(&r.kind,Kind::Heading{title,..} if title==key),
                                ) {
                                    buf.set_selections(vec![Selection::caret(dest.pos)])
                                } else {
                                    ctx.copy_text(target.to_owned());
                                    self.message = "Copied link target".into()
                                }
                            }
                        }
                        Kind::Metadata => {
                            ui.weak(&row.text);
                        }
                        Kind::Table => {
                            ui.monospace(&row.text);
                        }
                        Kind::Text | Kind::List => {
                            ui.label(&row.text);
                        }
                    });
                }
            });
    }
}
