use super::*;
use egui::{Context, RichText, TextBuffer, TextEdit, Ui};
use std::{
    any::TypeId,
    collections::VecDeque,
    sync::{
        Arc,
        mpsc::{Receiver, SyncSender, TryRecvError, sync_channel},
    },
};

// The visible UTF-8 cache only satisfies TextBuffer::as_str. Every mutation
// reaches the source rope immediately via its absolute document coordinates.
struct Mapped<'a> {
    source: &'a mut Source,
    base: usize,
    cache: String,
    error: Option<String>,
}
impl<'a> Mapped<'a> {
    fn new(source: &'a mut Source, range: Range<usize>) -> Self {
        let base = range.start;
        let cache = source.live.rope().slice(range).to_string();
        Self {
            source,
            base,
            cache,
            error: None,
        }
    }
}
impl TextBuffer for Mapped<'_> {
    fn is_mutable(&self) -> bool {
        true
    }
    fn as_str(&self) -> &str {
        &self.cache
    }
    fn insert_text(&mut self, text: &str, index: usize) -> usize {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let pos = self.base + index.min(self.cache.chars().count());
        if let Err(e) = self.source.edit(pos..pos, &text) {
            self.error = Some(e);
            return 0;
        }
        self.cache.insert_text(&text, index)
    }
    fn delete_char_range(&mut self, r: Range<usize>) {
        let end = self.cache.chars().count();
        let r = r.start.min(end)..r.end.min(end);
        if r.is_empty() {
            return;
        }
        if let Err(e) = self.source.edit(self.base + r.start..self.base + r.end, "") {
            self.error = Some(e);
            return;
        }
        self.cache.delete_char_range(r);
    }
    fn type_id(&self) -> TypeId {
        TypeId::of::<Mapped<'static>>()
    }
}

fn file_count(n: usize) -> String {
    if n == 1 {
        "1 file".into()
    } else {
        format!("{n} files")
    }
}

struct Diff {
    source: usize,
    text: String,
    lines: Vec<Range<usize>>,
    hunks: Vec<Hunk>,
}

// Ranges refer to immutable snapshots captured at review time. The header
// points into rendered rows only. Never parse displayed source as patch data.
#[derive(Clone, Debug)]
struct Hunk {
    header: usize,
    before: Range<usize>,
    after: Range<usize>,
    selected: bool,
}

impl Diff {
    fn selected(&self) -> bool {
        self.hunks.iter().any(|h| h.selected)
    }
}

fn approved(file: Source, hunks: Vec<Hunk>) -> Result<Source, String> {
    if hunks.iter().all(|h| h.selected) {
        return Ok(file);
    }
    let changes = hunks
        .into_iter()
        .filter(|h| h.selected)
        .map(|h| (h.before, file.live.rope().slice(h.after).to_string()))
        .collect();
    let mut subset = Source::new(file.original, Vec::new(), None);
    subset.splice(changes)?;
    Ok(subset)
}

fn preview(files: &[Source], cancel: &AtomicBool) -> Result<Vec<Diff>, String> {
    let mut diffs = Vec::new();
    let mut total = 0;
    for (i, file) in files.iter().enumerate().filter(|(_, s)| s.dirty()) {
        if cancel.load(Ordering::Acquire) {
            return Err("Cancelled".into());
        }
        let old = file.original.rope().to_string();
        let new = file.live.rope().to_string();
        if old == new {
            continue;
        }
        let changes = similar::TextDiff::configure()
            .timeout(std::time::Duration::from_millis(100))
            .diff_lines(&old, &new);
        let mut text = String::new();
        let mut lines = Vec::new();
        let mut hunks = Vec::new();
        for hunk in changes.unified_diff().context_radius(2).iter_hunks() {
            if cancel.load(Ordering::Relaxed) {
                return Err("Cancelled".into());
            }
            if hunks.len() >= 4096 {
                return Err("Too many hunks. Reduce query scope.".into());
            }
            let mut ops = hunk
                .ops()
                .iter()
                .filter(|op| op.tag() != similar::DiffTag::Equal);
            let first = ops.next().ok_or("Missing hunk changes")?;
            let last = ops.next_back().unwrap_or(first);
            let old = file.original.rope();
            let new = file.live.rope();
            hunks.push(Hunk {
                header: lines.len(),
                before: old.line_to_char(first.old_range().start)
                    ..old.line_to_char(last.old_range().end),
                after: new.line_to_char(first.new_range().start)
                    ..new.line_to_char(last.new_range().end),
                selected: true,
            });
            let mut offset = text.len();
            use std::fmt::Write;
            write!(&mut text, "{hunk}").map_err(|e| e.to_string())?;
            total += std::mem::size_of::<Hunk>();
            for line in text[offset..].split_inclusive('\n') {
                total += line.len() + std::mem::size_of::<Range<usize>>();
                if total > 64 * 1024 * 1024 {
                    return Err("Diff exceeds 64 MiB. Reduce query scope.".into());
                }
                lines.push(offset..offset + line.trim_end_matches('\n').len());
                offset += line.len();
            }
        }
        diffs.push(Diff {
            source: i,
            text,
            lines,
            hunks,
        });
    }
    if diffs.is_empty() {
        return Err("No source differences. Discard unchanged edits to clear.".into());
    }
    Ok(diffs)
}

enum Event {
    Review(Vec<Diff>),
    Hit(Box<Source>),
    Loaded(Vec<Source>, String),
    Summary(Summary),
    Error(String),
    Saved(Result<Group, Failure>),
    Undone(Result<Vec<PathBuf>, Failure>),
}
struct Job {
    rx: Receiver<Event>,
    cancel: Arc<AtomicBool>,
    scanning: bool,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed)
    }
}

#[derive(Default)]
pub struct Search {
    options: Options,
    replacement: String,
    history: VecDeque<Options>,
    job: Option<Job>,
    sources: Vec<Source>,
    root: PathBuf,
    note: String,
    context: usize,
    page: usize,
    epoch: u64,
    changes: Vec<PathBuf>,
    undo: Option<Group>,
    review: Vec<Diff>,
    review_file: usize,
    undo_root: PathBuf,
    recovery: bool,
}

impl Search {
    pub fn changed(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.changes)
    }
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn pending(&self) -> bool {
        self.sources.iter().any(Source::dirty)
    }
    fn begin(
        &mut self,
        ctx: &Context,
        root: &Path,
        scan: bool,
        work: impl FnOnce(&AtomicBool, &SyncSender<Event>, &Context) -> Result<Event, String>
        + Send
        + 'static,
    ) -> Result<(), String> {
        if self.busy() {
            return Err("Wait for the current operation to finish".into());
        }
        let (tx, rx) = sync_channel(8);
        let pending = Arc::new(AtomicBool::new(false));
        let cancel = pending.clone();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("multibuffer".into())
            .spawn(move || {
                let event = work(&cancel, &tx, &ctx).unwrap_or_else(Event::Error);
                let _ = tx.send(event);
                ctx.request_repaint();
            })
            .map_err(|e| e.to_string())?;
        self.job = Some(Job {
            rx,
            cancel: pending,
            scanning: scan,
        });
        self.root = root.to_owned();
        self.note = if scan { "Searching…" } else { "Working…" }.into();
        self.review.clear();
        Ok(())
    }
    fn can_load(&self) -> Result<(), String> {
        if self.pending() {
            Err("Review or discard existing excerpt edits first".into())
        } else if self.recovery {
            Err("Finish recovering the previous write first".into())
        } else {
            Ok(())
        }
    }
    /// Transfer protocol snapshots without flattening their source mappings.
    /// Check tabs and the disk again at handoff and again at commit.
    pub fn review_sources(
        &mut self,
        ctx: &Context,
        root: &Path,
        files: Arc<Vec<Source>>,
        dirty: Vec<PathBuf>,
    ) -> Result<(), String> {
        self.can_load()?;
        let workspace = root.to_owned();
        self.begin(ctx, root, false, move |cancel, _, _| {
            let root = workspace.canonicalize().map_err(|e| e.to_string())?;
            for src in files.iter() {
                if cancel.load(Ordering::Relaxed) {
                    return Err("Review cancelled".into());
                }
                if !src.path().starts_with(&root) {
                    return Err("Workspace changed".into());
                }
                check(src.original(), &dirty)?;
            }
            let note = if files.iter().any(Source::dirty) {
                "Language server edits. Review before writing."
            } else {
                "Reference excerpts"
            };
            Ok(Event::Loaded(Arc::unwrap_or_clone(files), note.into()))
        })
    }
    pub fn propose(
        &mut self,
        ctx: &Context,
        root: &Path,
        edits: Vec<(PathBuf, String, String)>,
    ) -> Result<(), String> {
        self.can_load()?;
        let path = root.to_owned();
        self.begin(ctx, root, false, move |_, _, _| {
            Ok(Event::Loaded(
                proposals(&path, edits)?,
                "Proposed changes. Edit and review before writing.".into(),
            ))
        })
    }
    pub fn references(
        &mut self,
        ctx: &Context,
        root: &Path,
        refs: Vec<(PathBuf, Range<usize>)>,
    ) -> Result<(), String> {
        self.can_load()?;
        let path = root.to_owned();
        self.begin(ctx, root, false, move |_, _, _| {
            Ok(Event::Loaded(
                references(&path, refs)?,
                "Reference excerpts".into(),
            ))
        })
    }
    fn start(&mut self, ctx: &Context, root: &Path) -> Result<(), String> {
        self.can_load()?;
        let path = root.to_owned();
        let options = self.options.clone();
        self.begin(ctx, root, true, move |cancel, tx, ctx| {
            let summary = scan(&path, &options, cancel, |src| {
                let ok = tx.send(Event::Hit(Box::new(src))).is_ok();
                ctx.request_repaint();
                ok
            })?;
            Ok(Event::Summary(summary))
        })?;
        self.history.retain(|opt| opt != &self.options);
        self.history.push_front(self.options.clone());
        self.history.truncate(20);
        self.sources.clear();
        self.epoch += 1;
        self.page = 0;
        Ok(())
    }
    /// Poll from the application's frame loop if this panel is collapsed.
    pub fn poll(&mut self) {
        while let Some(job) = &self.job {
            let msg = match job.rx.try_recv() {
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    Event::Error("Worker exited unexpectedly. Check files before retrying.".into())
                }
                Ok(e) => e,
            };
            match msg {
                Event::Review(diffs) => {
                    self.note = "Choose files and hunks. Writing discards unchecked edits.".into();
                    self.review = diffs;
                    self.review_file = 0;
                }
                Event::Hit(source) => {
                    self.sources.push(*source);
                    continue;
                }
                Event::Loaded(files, note) => {
                    self.note = note;
                    self.sources = files;
                    self.page = 0;
                    self.epoch += 1;
                }
                Event::Summary(result) => {
                    self.note = format!(
                        "{} matches · {} files · {} skipped{}",
                        result.hits,
                        result.files,
                        result.skipped,
                        if result.truncated {
                            " · limited, narrow the search"
                        } else {
                            ""
                        }
                    );
                }
                Event::Error(e) => self.note = e,
                Event::Saved(Ok(group)) => {
                    self.changes.extend(group.paths());
                    self.note = format!("Saved {}", file_count(group.members.len()));
                    self.sources.clear();
                    self.undo_root = self.root.clone();
                    self.undo = Some(group);
                    self.epoch += 1;
                }
                Event::Undone(Ok(paths)) => {
                    self.note = format!("Restored {}", file_count(paths.len()));
                    self.changes.extend(paths);
                    self.recovery = false;
                    self.sources.clear();
                    self.epoch += 1;
                }
                Event::Saved(Err(e)) | Event::Undone(Err(e)) => {
                    self.note = e.message;
                    if let Some(group) = e.recovery {
                        self.changes.extend(group.paths());
                        self.undo_root = self.root.clone();
                        self.undo = Some(group);
                        self.recovery = true;
                    }
                }
            }
            self.job = None;
        }
    }
    fn apply(&mut self, ctx: &Context, root: &Path, dirty: &[PathBuf]) -> Result<(), String> {
        let files = self
            .review
            .iter()
            .filter(|d| d.selected())
            .map(|d| (self.sources[d.source].clone(), d.hunks.clone()))
            .collect::<Vec<_>>();
        if files.is_empty() {
            return Err("Select at least one file to write".into());
        }
        let dirty = dirty.to_vec();
        self.begin(ctx, root, false, move |_, _, _| {
            let selected = files
                .into_iter()
                .map(|(f, h)| approved(f, h))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Event::Saved(commit(&selected, &dirty)))
        })
    }
    fn stage(
        &mut self,
        ctx: &Context,
        root: &Path,
        which: Option<(usize, usize)>,
    ) -> Result<(), String> {
        let mut files = self.sources.clone();
        let replacement = self.replacement.clone();
        self.begin(ctx, root, false, move |_, _, _| {
            let mut total = 0;
            let mut bytes = 0;
            for (i, src) in files.iter_mut().enumerate() {
                if which.is_some_and(|(index, _)| index != i) {
                    continue;
                }
                total += src.replace(which.map(|(_, hit)| hit), &replacement)?;
                bytes += src.live().rope().len_bytes();
                if bytes > 64 * 1024 * 1024 {
                    return Err("Combined replacement exceeds 64 MiB".into());
                }
            }
            Ok(Event::Loaded(
                files,
                format!("{total} replacements staged. Review to write."),
            ))
        })
    }
    fn restore(&mut self, ctx: &Context, root: &Path, dirty: &[PathBuf]) -> Result<(), String> {
        let Some(group) = self.undo.take() else {
            return Err("No write to undo".into());
        };
        let dirty = dirty.to_vec();
        let backup = Group {
            members: group.members.clone(),
        };
        if let Err(e) = self.begin(ctx, root, false, move |_, _, _| {
            Ok(Event::Undone(group.undo(&dirty)))
        }) {
            self.undo = Some(backup);
            return Err(e);
        }
        Ok(())
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        root: &Path,
        dirty: &[PathBuf],
    ) -> Option<(PathBuf, usize)> {
        self.poll();
        let ctx = ui.ctx().clone();
        let mut submit = false;
        ui.horizontal_wrapped(|ui| {
            let edit = ui.add(
                TextEdit::singleline(&mut self.options.query)
                    .hint_text("Find in workspace")
                    .desired_width(175.),
            );
            submit = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui
                .add_enabled(
                    !self.busy() && !self.options.query.is_empty(),
                    egui::Button::new("Search"),
                )
                .clicked()
            {
                submit = true
            }
            if let Some(job) = &self.job
                && job.scanning
                && ui.button("Cancel").clicked()
            {
                job.cancel.store(true, Ordering::Relaxed);
            }
            if !self.history.is_empty() {
                ui.menu_button("History", |ui| {
                    for query in &self.history {
                        if ui.button(&query.query).clicked() {
                            self.options = query.clone();
                            ui.close();
                        }
                    }
                });
            }
        });
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("match-mode")
                .selected_text(format!("{:?}", self.options.mode))
                .show_ui(ui, |ui| {
                    for mode in [
                        Mode::Literal,
                        Mode::Regex,
                        Mode::Rust,
                        Mode::Python,
                        Mode::JavaScript,
                        Mode::TypeScript,
                    ] {
                        ui.selectable_value(&mut self.options.mode, mode, format!("{mode:?}"));
                    }
                });
            if matches!(self.options.mode, Mode::Literal | Mode::Regex) {
                ui.checkbox(&mut self.options.case_sensitive, "Case");
                ui.checkbox(&mut self.options.whole_word, "Word");
            } else {
                ui.weak("Tree-sitter query with @match");
            }
            ui.collapsing("Filters", |ui| {
                ui.add(
                    TextEdit::singleline(&mut self.options.include)
                        .hint_text("Include · **/*.rs,**/*.py"),
                );
                ui.add(
                    TextEdit::singleline(&mut self.options.exclude)
                        .hint_text("Exclude · **/generated/**"),
                );
            });
        });
        if submit && let Err(e) = self.start(&ctx, root) {
            self.note = e
        }
        let same_root = self.root == root;
        if !same_root && (!self.sources.is_empty() || self.undo.is_some()) {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("Results belong to {}", self.root.display()),
            );
        }
        let pending = self.pending();
        let can_edit = !self.busy() && same_root && !self.recovery && self.review.is_empty();
        ui.horizontal_wrapped(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.replacement)
                    .hint_text("Replace with")
                    .desired_width(175.),
            );
            if ui
                .add_enabled(
                    can_edit && !self.sources.is_empty(),
                    egui::Button::new("Replace all"),
                )
                .on_hover_text("Stage in source buffers. Disk stays untouched until review.")
                .clicked()
                && let Err(e) = self.stage(&ctx, root, None)
            {
                self.note = e
            }
            if pending {
                if ui
                    .add_enabled(can_edit, egui::Button::new("Review"))
                    .clicked()
                {
                    let files = self.sources.clone();
                    if let Err(e) = self.begin(&ctx, root, false, move |cancel, _, _| {
                        preview(&files, cancel).map(Event::Review)
                    }) {
                        self.note = e
                    }
                }
                if ui
                    .add_enabled(
                        !self.busy() && !self.recovery,
                        egui::Button::new("Discard edits"),
                    )
                    .clicked()
                {
                    for source in &mut self.sources {
                        source.discard()
                    }
                    self.review.clear();
                    self.epoch += 1;
                    self.note = "Excerpt edits discarded".into();
                }
            }
            if self.undo.is_some()
                && ui
                    .add_enabled(
                        !self.busy() && self.undo_root == root && (!pending || self.recovery),
                        egui::Button::new(if self.recovery {
                            "Retry recovery"
                        } else {
                            "Undo last write"
                        }),
                    )
                    .clicked()
                && let Err(e) = self.restore(&ctx, root, dirty)
            {
                self.note = e
            }
        });
        if !self.note.is_empty() {
            ui.weak(&self.note);
        }
        if !self.review.is_empty() {
            ui.separator();
            let count = self.review.iter().filter(|d| d.selected()).count();
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !self.busy() && same_root && count > 0,
                        egui::Button::new(format!("Write {}", file_count(count))),
                    )
                    .clicked()
                    && let Err(e) = self.apply(&ctx, root, dirty)
                {
                    self.note = e
                }
                if ui.button("Back to edits").clicked() {
                    self.review.clear();
                }
            });
            if self.review.is_empty() {
                return None;
            }
            egui::ScrollArea::vertical()
                .id_salt("review-list")
                .max_height(102.)
                .show(ui, |ui| {
                    for (index, d) in self.review.iter_mut().enumerate() {
                        let src = &self.sources[d.source];
                        let path = src
                            .path()
                            .strip_prefix(root)
                            .unwrap_or(src.path())
                            .to_string_lossy();
                        ui.horizontal(|ui| {
                            let mut all = d.hunks.iter().all(|h| h.selected);
                            let partial = !all && d.selected();
                            if ui
                                .add(egui::Checkbox::new(&mut all, "").indeterminate(partial))
                                .on_hover_text("Include all hunks in this file")
                                .changed()
                            {
                                for h in &mut d.hunks {
                                    h.selected = all;
                                }
                            }
                            if ui
                                .selectable_label(index == self.review_file, path)
                                .clicked()
                            {
                                self.review_file = index;
                            }
                        });
                    }
                });
            let d = &mut self.review[self.review_file];
            let row_height = ui
                .text_style_height(&egui::TextStyle::Monospace)
                .max(ui.spacing().interact_size.y);
            egui::ScrollArea::both()
                .id_salt(("diff", self.review_file))
                .auto_shrink([false, false])
                .show_rows(ui, row_height, d.lines.len(), |ui, rows| {
                    let mut next = d.hunks.partition_point(|h| h.header < rows.start);
                    for i in rows {
                        let line = &d.text[d.lines[i].clone()];
                        if let Some(h) = d.hunks.get_mut(next)
                            && h.header == i
                        {
                            ui.checkbox(
                                &mut h.selected,
                                RichText::new(line)
                                    .monospace()
                                    .color(ui.visuals().hyperlink_color),
                            )
                            .on_hover_text("Include this hunk when writing the file");
                            next += 1;
                            continue;
                        }
                        let color = match line.as_bytes().first() {
                            Some(b'+') => {
                                if ui.visuals().dark_mode {
                                    egui::Color32::LIGHT_GREEN
                                } else {
                                    egui::Color32::DARK_GREEN
                                }
                            }
                            Some(b'-') => ui.visuals().error_fg_color,
                            Some(b'@') => ui.visuals().hyperlink_color,
                            _ => ui.visuals().text_color(),
                        };
                        // Keep the same left margin on all visible source lines.
                        // The fixed height must match the virtual hunk-header rows.
                        ui.horizontal(|ui| {
                            ui.set_min_height(row_height);
                            ui.add_space(ui.spacing().icon_width + ui.spacing().icon_spacing);
                            ui.add(
                                egui::Label::new(RichText::new(line).color(color).monospace())
                                    .extend(),
                            );
                        });
                    }
                });
            return None;
        }
        let spans: Vec<_> = self
            .sources
            .iter()
            .enumerate()
            .flat_map(|(i, s)| s.excerpts(self.context).into_iter().map(move |e| (i, e)))
            .collect();
        if spans.is_empty() {
            return None;
        }
        const PAGE: usize = 6;
        let pages = spans.len().div_ceil(PAGE);
        self.page = self.page.min(pages - 1);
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
            ui.label("Context");
            if ui
                .add(egui::DragValue::new(&mut self.context).range(0..=25))
                .changed()
            {
                self.epoch += 1;
            }
        });
        let mut open = None;
        let mut replace = None;
        let mut discard = None;
        let mut reject = None;
        egui::ScrollArea::vertical()
            .id_salt("search excerpts")
            .show(ui, |ui| {
                for (i, e) in spans.into_iter().skip(self.page * PAGE).take(PAGE) {
                    let src = &mut self.sources[i];
                    let hit = e.hits.start;
                    let first = src.live.rope().char_to_line(src.hits[hit].range.start);
                    let title = src
                        .path()
                        .strip_prefix(root)
                        .unwrap_or(src.path())
                        .to_string_lossy()
                        .into_owned();
                    let edited = ui.push_id((self.epoch, i, hit), |ui| {
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            if ui.link(format!("{title} · {}", first + 1)).clicked() {
                                open = Some((src.path().to_owned(), first))
                            }
                            if src.dirty() {
                                ui.label(RichText::new("●").color(ui.visuals().warn_fg_color));
                                if ui
                                    .add_enabled(can_edit, egui::Button::new("Revert file"))
                                    .clicked()
                                {
                                    discard = Some(i)
                                }
                            }
                            if can_edit {
                                if let Some(n) = e.hits.clone().find(|&h| !src.hits[h].changed)
                                    && ui.small_button("Replace next").clicked()
                                {
                                    replace = Some((i, n))
                                }
                                if let Some(n) = e.hits.clone().find(|&h| src.hits[h].changed)
                                    && ui.small_button("Revert match").clicked()
                                {
                                    reject = Some((i, n))
                                }
                            }
                        });
                        if src.dirty() {
                            let old = src.original.rope();
                            let start = src.hits[hit].original.start;
                            let end = src.hits[e.hits.end - 1].original.end;
                            let from = old.line_to_char(old.char_to_line(start));
                            let to = old.line_to_char(old.char_to_line(end) + 1);
                            let before = old.slice(from..to.min(from + 8192)).to_string();
                            ui.collapsing("Original", |ui| {
                                ui.monospace(before);
                            });
                        }
                        let max = src.live.rope().len_chars();
                        let start = e.chars.start.min(max);
                        let end = e.chars.end.min(max).min(start + 16384);
                        if end < e.chars.end {
                            ui.weak("Partial view · open file for more");
                        }
                        let mut view = Mapped::new(src, start..end);
                        let r = ui.add_enabled(
                            can_edit,
                            TextEdit::multiline(&mut view)
                                .code_editor()
                                .desired_width(f32::INFINITY)
                                .desired_rows(1)
                                .id_salt(("excerpt", start)),
                        );
                        if let Some(error) = view.error {
                            self.note = error
                        }
                        if r.changed() {
                            ctx.request_repaint();
                        }
                        r.changed()
                    });
                    if edited.inner {
                        break;
                    }
                }
            });
        if let Some(i) = discard {
            self.sources[i].discard();
            self.epoch += 1;
        } else if let Some((i, h)) = reject {
            let src = &mut self.sources[i];
            let old = src
                .original
                .rope()
                .slice(src.hits[h].original.clone())
                .to_string();
            match src.edit(src.hits[h].range.clone(), &old) {
                Err(e) => self.note = e,
                Ok(()) => {
                    src.hits[h].changed = false;
                    if src.live.rope() == src.original.rope() {
                        src.discard()
                    }
                    self.epoch += 1;
                }
            }
        } else if let Some(which) = replace
            && let Err(e) = self.stage(&ctx, root, Some(which))
        {
            self.note = e
        }
        open
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn approve_any_combination_and_restore_original_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let path = root.join("review.rs");
        let keep = "a\nb\nc\nd\ne\nf\ng\n";
        let old = format!("// 😀\n{keep}remove\n{keep}end");
        let new = format!("// 😀\n@@ addition\n{keep}{keep}replacement\n");
        let original = old.replace('\n', "\r\n");
        std::fs::write(&path, &original).unwrap();
        for mask in 0..8 {
            let files = proposals(&root, vec![(path.clone(), old.clone(), new.clone())]).unwrap();
            let d = preview(&files, &AtomicBool::new(false)).unwrap().remove(0);
            assert_eq!(d.hunks.len(), 3);
            let mut hunks = d.hunks;
            for (i, h) in hunks.iter_mut().enumerate() {
                assert!(d.text[d.lines[h.header].clone()].starts_with("@@ "));
                h.selected = mask & (1 << i) != 0;
            }
            let expected = format!(
                "// 😀\n{}{keep}{}{keep}{}",
                if mask & 1 != 0 { "@@ addition\n" } else { "" },
                if mask & 2 != 0 { "" } else { "remove\n" },
                if mask & 4 != 0 {
                    "replacement\n"
                } else {
                    "end"
                }
            );
            let subset = approved(files[0].clone(), hunks).unwrap();
            assert_eq!(subset.live().rope().to_string(), expected);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
            if mask != 0 {
                let group = commit(&[subset], &[]).unwrap();
                assert_eq!(
                    std::fs::read_to_string(&path).unwrap(),
                    expected.replace('\n', "\r\n")
                );
                group.undo(&[]).unwrap();
                assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
            }
        }
    }

    #[test]
    fn text_edit_writes_directly_through_mapping() {
        let mut source = Source::new(
            Buffer::new("header\nfoo\nbar\nlater"),
            vec![7..10, 15..20],
            None,
        );
        {
            let mut view = Mapped::new(&mut source, 7..10);
            view.delete_char_range(0..3);
            view.insert_text("🙂updated", 0);
            assert_eq!(
                view.source.live.rope().to_string(),
                "header\n🙂updated\nbar\nlater"
            );
        }
        assert_eq!(source.hits[1].range, 20..25);
    }
}
