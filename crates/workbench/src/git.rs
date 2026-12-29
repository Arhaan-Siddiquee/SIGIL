//! Git CLI integration. Literal pathspecs, NUL delimited porcelain and explicit write reviews.
use crate::process::{Cancel, Job, Result, Step};
use egui::{Color32, Key, RichText, ScrollArea, Ui};
use std::{
    collections::BTreeSet,
    io::Write,
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};

fn command(root: &Path, args: &[&str]) -> Step {
    let mut git = Step::new(
        root,
        "git",
        &[
            "--no-pager",
            "--literal-pathspecs",
            "--no-optional-locks",
            "-c",
            "color.ui=false",
            "-c",
            "core.fsmonitor=false",
        ],
    );
    git.args.extend(args.iter().map(Into::into));
    for (k, v) in [
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GIT_EDITOR", "true"),
        ("LC_ALL", "C"),
    ] {
        git.env.insert(k.into(), v.into());
    }
    git
}
fn run(root: &Path, args: &[&str], stop: &Cancel) -> Result<String> {
    let bytes = command(root, args).capture(stop)?;
    String::from_utf8(bytes)
        .map_err(|_| "Output is not UTF-8. Use Git directly for this path or binary file.".into())
}

#[derive(Debug)]
struct Status {
    branch: String,
    files: Vec<Change>,
    tracked: bool,
}
#[derive(Debug)]
struct Change {
    index: u8,
    tree: u8,
    path: String,
    old: Option<String>,
}
impl Change {
    fn conflict(&self) -> bool {
        matches!(
            [self.index, self.tree],
            [b'U', _] | [_, b'U'] | [b'A', b'A'] | [b'D', b'D']
        )
    }
    fn staged(&self) -> bool {
        !matches!(self.index, b' ' | b'?') && !self.conflict()
    }
    fn dirty(&self) -> bool {
        self.tree != b' '
    }
    fn stage(&self, root: &Path, remove: bool, has_head: bool) -> Step {
        let mut cmd = if remove {
            if has_head {
                command(root, &["restore", "--staged", "--"])
            } else {
                command(root, &["rm", "--cached", "--"])
            }
        } else {
            command(root, &["add", "--"])
        };
        cmd.args.push(self.path.clone().into());
        if let Some(old) = &self.old
            && (remove && self.index == b'R' || !remove && self.tree == b'R')
        {
            cmd.args.push(old.into());
        }
        cmd
    }
}
fn parse_status(bytes: &str) -> Result<Status> {
    let mut fields = bytes.split_terminator('\0');
    let branch = fields
        .next()
        .and_then(|s| s.strip_prefix("## "))
        .ok_or("Malformed Git branch record")?
        .to_owned();
    let mut status = Status {
        tracked: !branch.starts_with("No commits yet") && !branch.starts_with("Initial commit"),
        branch,
        files: vec![],
    };
    while let Some(entry) = fields.next() {
        let [index, tree, b' ', ..] = *entry.as_bytes() else {
            return Err("Malformed Git status record".into());
        };
        let old = if [index, tree].iter().any(|v| matches!(v, b'R' | b'C')) {
            Some(fields.next().ok_or("Incomplete rename")?.into())
        } else {
            None
        };
        status.files.push(Change {
            index,
            tree,
            path: entry[3..].into(),
            old,
        });
    }
    Ok(status)
}
fn scan(root: &Path, stop: &Cancel) -> Result<Status> {
    parse_status(&run(
        root,
        &[
            "status",
            "-z",
            "--porcelain=v1",
            "--branch",
            "--untracked-files=all",
        ],
        stop,
    )?)
}

#[derive(Default)]
struct Diff {
    header: String,
    hunks: Vec<String>,
    staged: bool,
    selected: BTreeSet<(usize, usize)>,
}
impl Diff {
    fn parse(text: &str, staged: bool) -> Self {
        let mut out = Self {
            staged,
            ..Default::default()
        };
        for line in text.split_inclusive('\n') {
            if line.starts_with("@@ ") {
                out.hunks.push(line.into());
            } else if let Some(h) = out.hunks.last_mut() {
                h.push_str(line);
            } else {
                out.header.push_str(line);
            }
        }
        out
    }
    fn patch(&self, root: &Path, h: usize) -> Result<Step> {
        let hunk = self.hunks.get(h).ok_or("No hunk")?;
        let mut text = self.header.clone();
        if !self.selected.iter().any(|&(i, _)| i == h) {
            text.push_str(hunk);
        } else {
            if hunk.contains("\n\\ No newline") {
                return Err("Use the whole hunk at an unterminated final line".into());
            }
            for (i, line) in hunk.split_inclusive('\n').enumerate() {
                if !line.starts_with(['+', '-']) || self.selected.contains(&(h, i)) {
                    text.push_str(line);
                } else if line.starts_with(if self.staged { '+' } else { '-' }) {
                    text.push(' ');
                    text.push_str(&line[1..]);
                }
            }
        }
        let mut step = command(
            root,
            &["apply", "--cached", "--recount", "--whitespace=nowarn"],
        );
        if self.staged {
            step.args.push("--reverse".into());
        }
        step.args.push("-".into());
        step.stdin = text.into_bytes();
        Ok(step)
    }
}
fn diff(root: &Path, file: &str, staged: bool, stop: &Cancel) -> Result<Diff> {
    let mut args = vec![
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--no-renames",
        "--src-prefix=a/",
        "--dst-prefix=b/",
    ];
    if staged {
        args.push("--cached");
    }
    args.extend(["--", file]);
    let text = run(root, &args, stop)?;
    if text.is_empty() {
        return Err(
            "No tracked changes on this side. Stage new files before inspecting their diff.".into(),
        );
    }
    if text.len() > 512 * 1024 {
        return Err("Diff exceeds 512 KiB. Use Git in the terminal to inspect it.".into());
    }
    Ok(Diff::parse(&text, staged))
}
#[derive(Debug, Clone)]
struct Rebase {
    base: String,
    head: String,
    todo: Vec<(String, String, String)>,
}
impl Rebase {
    fn load(root: &Path, base: &str, stop: &Cancel) -> Result<Self> {
        if base.is_empty() {
            return Err("Select a base commit".into());
        }
        let hash = run(
            root,
            &[
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{base}^{{commit}}"),
            ],
            stop,
        )?;
        let base = hash.trim().to_owned();
        let head = run(root, &["rev-parse", "HEAD"], stop)?.trim().to_owned();
        let range = format!("{base}..{head}");
        run(root, &["merge-base", "--is-ancestor", &base, &head], stop)?;
        if !run(root, &["rev-list", "--merges", &range], stop)?.is_empty() {
            return Err("This range contains merges. Use Git's --rebase-merges workflow.".into());
        }
        let mut todo = vec![];
        for line in run(root, &["log", "--reverse", "--format=%H %s", &range], stop)?.lines() {
            let (hash, subject) = line.split_once(' ').unwrap_or((line, ""));
            if hash.len() < 40 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
                return Err("Invalid commit hash".into());
            }
            todo.push(("pick".into(), hash.into(), subject.into()));
        }
        if todo.is_empty() {
            return Err("No commits after the selected base".into());
        }
        Ok(Self { base, head, todo })
    }
    fn run(&self, root: &Path, stop: &Cancel) -> Result<String> {
        if run(root, &["rev-parse", "HEAD"], stop)?.trim() != self.head {
            return Err("Branch moved. Refresh the rebase plan.".into());
        }
        if !scan(root, stop)?.files.is_empty() {
            return Err("Start with a clean working tree".into());
        }
        if self
            .todo
            .iter()
            .find(|(op, _, _)| op != "drop")
            .is_none_or(|(op, _, _)| op != "pick")
        {
            return Err("The first retained commit must be a pick".into());
        }
        let mut file = tempfile::NamedTempFile::new().map_err(|e| e.to_string())?;
        for (op, hash, _) in &self.todo {
            if !matches!(op.as_str(), "pick" | "drop" | "fixup" | "squash") {
                return Err("Unsupported operation".into());
            }
            writeln!(file, "{op} {hash}").map_err(|e| e.to_string())?;
        }
        let mut cmd = command(root, &["rebase", "-i", &self.base]);
        cmd.env
            .insert("GIT_SEQUENCE_EDITOR".into(), "cp \"$SIGIL_TODO\"".into());
        cmd.env.insert(
            "SIGIL_TODO".into(),
            file.path().to_str().ok_or("Invalid temp path")?.into(),
        );
        Ok(String::from_utf8_lossy(&cmd.capture(stop)?).into_owned())
    }
}
enum View {
    Log(String),
    Diff(Diff),
    Merge(PathBuf, [String; 3]),
    Plan(Rebase),
}
enum Action {
    Refresh,
    Changes(String, bool),
    Merge(String),
    Plan(String),
    Run(Step),
    Rewrite(Rebase),
}
struct Update {
    repo: PathBuf,
    status: Option<Status>,
    view: Option<View>,
    message: String,
}
fn work(root: &Path, act: Action, stop: &Cancel) -> Result<Update> {
    let mut repo = root.to_owned();
    let mut status = None;
    let mut view = None;
    let mut message = String::new();
    match act {
        Action::Refresh => {
            let path = run(root, &["rev-parse", "--show-toplevel"], stop)?;
            let resolved = PathBuf::from(path.trim_end_matches(['\n', '\r']));
            if resolved.canonicalize().map_err(|e| e.to_string())?
                != root.canonicalize().map_err(|e| e.to_string())?
            {
                return Err(format!(
                    "Open and trust the repository root first: {}",
                    resolved.display()
                ));
            }
            repo = resolved;
            status = Some(scan(&repo, stop)?);
        }
        Action::Changes(path, staged) => view = Some(View::Diff(diff(root, &path, staged, stop)?)),
        Action::Merge(p) => {
            let mut fields = [String::new(), String::new(), String::new()];
            for (i, field) in fields.iter_mut().enumerate() {
                stop.check()?;
                *field = run(root, &["show", &format!(":{}:{p}", i + 1)], stop)
                    .unwrap_or_else(|e| format!("Unavailable · {e}"));
            }
            view = Some(View::Merge(root.join(p), fields));
        }
        Action::Plan(base) => view = Some(View::Plan(Rebase::load(root, &base, stop)?)),
        Action::Run(cmd) => {
            let mut bytes = vec![];
            let mut truncated = false;
            let result = cmd.run(stop, |_, chunk| {
                if bytes.len() + chunk.len() <= 1024 * 1024 {
                    bytes.extend_from_slice(chunk);
                } else {
                    truncated = true;
                }
            });
            let mut text = String::from_utf8_lossy(&bytes).into_owned();
            if truncated {
                text.push_str("\n[Output limited to 1 MiB]");
            }
            if let Err(e) = result {
                return Err(format!("{e}\n{text}"));
            }
            if !text.trim().is_empty() {
                view = Some(View::Log(text));
            }
            message = "Git completed".into();
            status = scan(root, stop).ok();
        }
        Action::Rewrite(plan) => {
            message = plan.run(root, stop)?;
            status = Some(scan(root, stop)?);
        }
    }
    Ok(Update {
        repo,
        status,
        view,
        message,
    })
}

#[derive(Default)]
pub(crate) struct Git {
    repo: PathBuf,
    job: Option<Job<Update>>,
    status: Option<Status>,
    selected: usize,
    view: Option<View>,
    message: String,
    error: String,
    commit: String,
    operation: usize,
    argument: String,
    secondary: String,
    pending: Option<Action>,
    side_by_side: bool,
    live: bool,
    last: Option<Instant>,
    focus: bool,
}
#[derive(Copy, Clone)]
struct Op {
    label: &'static str,
    args: &'static [&'static str],
    hint: &'static str,
    confirm: bool,
}
macro_rules! op {($label:literal,[$($arg:literal),*],$hint:literal,$confirm:literal)=>{Op{label:$label,args:&[$($arg),*],hint:$hint,confirm:$confirm}}}
const OPS: &[Op] = &[
    op!(
        "History",
        ["log", "-100", "--oneline", "--decorate", "--graph"],
        "",
        false
    ),
    op!("Branches", ["branch", "-avv"], "", false),
    op!("Create branch", ["switch", "-c", "$"], "new name", true),
    op!("Switch branch", ["switch", "--", "$"], "name", true),
    op!(
        "Delete merged branch",
        ["branch", "-d", "--", "$"],
        "name",
        true
    ),
    op!("List remotes", ["remote"], "", false),
    op!("Add remote", ["remote", "add", "$", "%"], "name", true),
    op!("Fetch", ["fetch"], "", true),
    op!("Pull fast-forward only", ["pull", "--ff-only"], "", true),
    op!("Push current branch", ["push"], "", true),
    op!(
        "Publish on origin",
        ["push", "-u", "origin", "HEAD"],
        "",
        true
    ),
    op!("Tags", ["tag", "-l"], "", false),
    op!("Tag HEAD", ["tag", "$"], "name", true),
    op!(
        "Stash tracked changes",
        ["stash", "push", "-m", "$"],
        "description",
        true
    ),
    op!("Stashes", ["stash", "list"], "", false),
    op!("Apply stash", ["stash", "apply", "$"], "stash@{0}", true),
    op!("Cherry-pick", ["cherry-pick", "$"], "commit", true),
    op!("Merge", ["merge", "--no-edit", "$"], "branch", true),
    op!("Prepare interactive rebase", [], "base, e.g. HEAD~3", false),
    op!("Continue rebase", ["rebase", "--continue"], "", true),
    op!("Abort rebase", ["rebase", "--abort"], "", true),
    op!("List worktrees", ["worktree", "list"], "", false),
    op!(
        "Add worktree",
        ["worktree", "add", "$", "%"],
        "directory",
        true
    ),
    op!("Submodule status", ["submodule", "status"], "", false),
    op!(
        "Initialize submodules",
        ["submodule", "update", "--init", "--recursive"],
        "",
        true
    ),
    op!("Initialize repository", ["init"], "", true),
    op!(
        "Clone into subfolder",
        ["clone", "--", "$", "%"],
        "URL",
        true
    ),
];
fn operation(root: &Path, op: Op, a: &str, b: &str) -> Result<Action> {
    if op.args.is_empty() {
        return Ok(Action::Plan(a.to_owned()));
    }
    let mut args = vec![];
    for &part in op.args {
        let value = match part {
            "$" => a,
            "%" => b,
            _ => part,
        };
        if matches!(part, "$" | "%")
            && (value.trim().is_empty() || value.starts_with('-') || value.contains(['\r', '\n']))
        {
            return Err("Enter a nonempty argument without leading '-' or line breaks".into());
        }
        args.push(value);
    }
    if args[0] == "clone" || args.starts_with(&["worktree", "add"]) {
        let path = Path::new(if args[0] == "clone" { b } else { a });
        if !path.components().all(|c| matches!(c, Component::Normal(_))) {
            return Err("Choose a new subdirectory of the workspace".into());
        }
    }
    Ok(Action::Run(command(root, &args)))
}

impl Git {
    pub(super) fn merge_path(&self) -> Option<PathBuf> {
        match &self.view {
            Some(View::Merge(path, _)) => Some(path.clone()),
            _ => None,
        }
    }
    fn dispatch(&mut self, ctx: &egui::Context, root: &Path, action: Action) {
        if self.job.is_some() {
            return;
        }
        let root = root.to_owned();
        self.error.clear();
        self.message.clear();
        self.last = Some(Instant::now());
        self.job = Some(Job::spawn(ctx, move |stop| work(&root, action, &stop)));
    }
    fn receive(&mut self) {
        if let Some(response) = self.job.as_ref().and_then(Job::poll) {
            self.job = None;
            match response {
                Err(e) => {
                    self.error = e;
                    self.live = false;
                }
                Ok(update) => {
                    self.message = update.message;
                    self.repo = update.repo;
                    if let Some(status) = update.status {
                        let last = self
                            .status
                            .as_ref()
                            .and_then(|s| s.files.get(self.selected));
                        self.selected = last
                            .and_then(|old| status.files.iter().position(|f| f.path == old.path))
                            .unwrap_or(0);
                        self.status = Some(status);
                    }
                    self.view = update.view;
                }
            }
        }
    }
    pub fn show(&mut self, ui: &mut Ui, root: &Path) -> Option<PathBuf> {
        self.receive();
        let mut trigger = None;
        let mut confirm = None;
        let mut path = None;
        if let Some(pending) = self.pending.take() {
            match &pending {
                Action::Run(cmd) => {
                    ui.strong("Review Git command");
                    ui.monospace(cmd.display());
                }
                Action::Rewrite(plan) => {
                    ui.strong(format!(
                        "Rewrite {} commits? Dropped commits will be removed from this branch.",
                        plan.todo.len()
                    ));
                }
                _ => (),
            }
            ui.weak("This can change files or history, contact remotes and run configured hooks. Save open files first.");
            ui.horizontal(|ui| {
                if ui.button("Run").clicked() {
                    self.dispatch(ui.ctx(), root, pending);
                } else if !ui.button("Cancel").clicked() {
                    self.pending = Some(pending);
                }
            });
            return None;
        }
        if let Some(job) = &self.job {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Git is working");
                if ui.button("Stop").clicked() {
                    job.cancel();
                }
            });
            return None;
        }
        let mut key = None;
        if self.focus && !ui.ctx().wants_keyboard_input() {
            key = ui.input(|i| {
                [Key::S, Key::U, Key::R, Key::D, Key::Enter, Key::J, Key::K]
                    .iter()
                    .copied()
                    .find(|&k| i.modifiers.is_none() && i.key_pressed(k))
            });
        }
        let op = OPS[self.operation];
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Refresh")
                .on_hover_text("R · Read repository state")
                .clicked()
                || key == Some(Key::R)
            {
                trigger = Some(Action::Refresh);
            }
            if let Some(s) = &self.status {
                ui.strong(&s.branch);
                ui.checkbox(&mut self.live, "Live")
                    .on_hover_text("Refresh every 5 seconds while the status list is visible");
            }
            ui.toggle_value(&mut self.focus, "Keys").on_hover_text(
                "J/K select  ·  S stage  ·  U unstage  ·  D diff  ·  Enter open  ·  R refresh",
            );
            egui::ComboBox::from_id_salt("git-op")
                .selected_text(op.label)
                .show_ui(ui, |ui| {
                    for (n, x) in OPS.iter().enumerate() {
                        ui.selectable_value(&mut self.operation, n, x.label);
                    }
                });
            let op = OPS[self.operation];
            if !op.hint.is_empty() {
                ui.add(
                    egui::TextEdit::singleline(&mut self.argument)
                        .hint_text(op.hint)
                        .desired_width(148.),
                );
            }
            if op.args.contains(&"%") {
                ui.add(
                    egui::TextEdit::singleline(&mut self.secondary)
                        .hint_text(match op.args[0] {
                            "clone" => "new folder",
                            "remote" => "remote URL",
                            _ => "branch",
                        })
                        .desired_width(150.),
                );
            }
            if ui
                .add_enabled(
                    self.status.is_some()
                        || matches!(op.args.first(), Some(&"init") | Some(&"clone")),
                    egui::Button::new("Go"),
                )
                .clicked()
            {
                match operation(root, op, &self.argument, &self.secondary) {
                    Ok(cmd) if op.confirm => confirm = Some(cmd),
                    Ok(cmd) => trigger = Some(cmd),
                    Err(e) => self.error = e,
                }
            }
        });
        if self.status.is_none() {
            ui.weak(
                "Refresh to inspect Git, or choose Initialize repository or Clone into subfolder.",
            );
        }
        if !self.error.is_empty() {
            ui.horizontal(|ui| {
                if ui.button("Dismiss error").clicked() {
                    self.error.clear();
                }
                ui.weak("Refresh after correcting the problem.");
            });
            ScrollArea::both()
                .max_height(88.)
                .id_salt("git-error")
                .show(ui, |ui| {
                    ui.colored_label(ui.visuals().error_fg_color, &self.error);
                });
        }
        if !self.message.is_empty() {
            ui.weak(&self.message);
        }
        if let Some(status) = &self.status {
            if self.live && self.view.is_none() {
                let delay = Duration::from_secs(5)
                    .saturating_sub(self.last.map(|t| t.elapsed()).unwrap_or_default());
                if delay.is_zero() {
                    trigger = Some(Action::Refresh);
                } else {
                    ui.ctx().request_repaint_after(delay);
                }
            }
            if self.view.is_none() && !status.files.is_empty() {
                if key == Some(Key::J) {
                    self.selected = (self.selected + 1).min(status.files.len() - 1);
                }
                if key == Some(Key::K) {
                    self.selected = self.selected.saturating_sub(1);
                }
            }
            if self.view.is_none() {
                let can_commit = status.files.iter().any(Change::staged);
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.commit)
                            .hint_text("Commit message")
                            .desired_rows(1)
                            .desired_width(280.),
                    );
                    for (caption, amend) in [("Commit", false), ("Amend", true)] {
                        if ui
                            .add_enabled(
                                !self.commit.trim().is_empty()
                                    && (if amend { status.tracked } else { can_commit }),
                                egui::Button::new(caption),
                            )
                            .clicked()
                        {
                            let mut args = vec!["commit"];
                            if amend {
                                args.push("--amend");
                            }
                            args.extend(["-m", &self.commit]);
                            confirm = Some(Action::Run(command(root, &args)));
                        }
                    }
                    if status.files.is_empty() {
                        ui.weak("No changes.");
                    }
                });
                let row = ui
                    .text_style_height(&egui::TextStyle::Button)
                    .max(ui.spacing().interact_size.y);
                ScrollArea::both().id_salt("git-list").show_rows(
                    ui,
                    row,
                    status.files.len(),
                    |ui, range| {
                        for n in range {
                            let f = &status.files[n];
                            let active = n == self.selected;
                            ui.horizontal(|ui| {
                                let label = format!(
                                    "{}{}  {}",
                                    f.index as char,
                                    f.tree as char,
                                    f.path.escape_debug()
                                );
                                let r =
                                    ui.selectable_label(active, RichText::new(label).monospace());
                                if r.clicked() {
                                    self.selected = n;
                                }
                                if r.double_clicked() || active && key == Some(Key::Enter) {
                                    path = Some(root.join(&f.path));
                                }
                                if active && matches!(key, Some(Key::J | Key::K)) {
                                    r.scroll_to_me(None);
                                }
                                if f.dirty()
                                    && (ui.button("Stage").clicked()
                                        || active && key == Some(Key::S))
                                {
                                    let action = Action::Run(f.stage(root, false, status.tracked));
                                    if f.conflict() {
                                        confirm = Some(action);
                                    } else {
                                        trigger = Some(action);
                                    }
                                }
                                if f.staged()
                                    && (ui.button("Unstage").clicked()
                                        || active && key == Some(Key::U))
                                {
                                    trigger =
                                        Some(Action::Run(f.stage(root, true, status.tracked)));
                                }
                                if f.conflict() && ui.button("Three sides").clicked() {
                                    self.selected = n;
                                    trigger = Some(Action::Merge(f.path.clone()));
                                }
                                if f.dirty()
                                    && f.tree != b'?'
                                    && !f.conflict()
                                    && (ui.button("Diff").clicked()
                                        || active && key == Some(Key::D))
                                {
                                    self.selected = n;
                                    trigger = Some(Action::Changes(f.path.clone(), false));
                                }
                                if f.staged()
                                    && (ui.button("Staged diff").clicked()
                                        || active && !f.dirty() && key == Some(Key::D))
                                {
                                    self.selected = n;
                                    trigger = Some(Action::Changes(f.path.clone(), true));
                                }
                                r.context_menu(|ui| {
                                    if ui.button("Open file").clicked() {
                                        path = Some(root.join(&f.path));
                                        ui.close();
                                    }
                                    if ui.button("History").clicked() {
                                        trigger = Some(Action::Run(command(
                                            root,
                                            &["log", "--oneline", "--follow", "--", &f.path],
                                        )));
                                        ui.close();
                                    }
                                    if ui.button("Blame").clicked() {
                                        trigger = Some(Action::Run(command(
                                            root,
                                            &["blame", "--", &f.path],
                                        )));
                                        ui.close();
                                    }
                                });
                            });
                        }
                    },
                );
            }
        }
        let mut back = false;
        if let Some(view) = self.view.as_mut() {
            let file = self
                .status
                .as_ref()
                .and_then(|s| s.files.get(self.selected));
            ui.horizontal_wrapped(|ui| {
                back = ui.button("Back to status").clicked();
                if let View::Merge(working, _) = view {
                    if ui
                        .button("Open working file")
                        .on_hover_text(working.display().to_string())
                        .clicked()
                    {
                        path = Some(working.clone());
                    }
                } else if matches!(view, View::Diff(_))
                    && let Some(f) = file
                {
                    if ui
                        .button(format!("Open {}", f.path.escape_debug()))
                        .clicked()
                    {
                        path = Some(root.join(&f.path));
                    }
                    ui.toggle_value(&mut self.side_by_side, "Side by side");
                }
            });
            ScrollArea::both().id_salt("git-detail").show(ui,|ui|{
                match view{
                    View::Log(text)=>{ui.monospace(&*text);},
                    View::Diff(d)=>{
                        ui.monospace(&d.header);
                        if d.hunks.is_empty(){ui.weak("Use whole-file staging for mode changes or binary data.");}
                        for (n,chunk) in d.hunks.iter().enumerate(){
                            let caption=if d.staged{"Unstage"}else{"Stage"};
                            let unit=if d.selected.iter().any(|(h,_)|*h==n){"selection"}else{"hunk"};
                            ui.horizontal(|ui|{
                                if ui.button(format!("{caption} {unit}")).clicked(){
                                    match d.patch(root,n){Ok(cmd)=>trigger=Some(Action::Run(cmd)),Err(e)=>self.error=e}
                                }
                                ui.monospace(chunk.lines().next().unwrap_or_default());
                            });
                            for (i,line) in chunk.lines().enumerate().skip(1){
                                let deleted=line.starts_with('-');
                                let added=line.starts_with('+');
                                let mut text=RichText::new(line).monospace();
                                if deleted||added{
                                    text=text.color(if deleted{Color32::from_rgb(220,94,100)}else{Color32::from_rgb(57,174,116)});
                                    ui.horizontal(|ui|{
                                        if self.side_by_side&&added{ui.add_space(ui.available_width().clamp(240.,1200.)*0.5);}
                                        if ui.selectable_label(d.selected.contains(&(n,i)),text).on_hover_text("Toggle this line").clicked()&&!d.selected.insert((n,i)){d.selected.remove(&(n,i));}
                                    });
                                }else if self.side_by_side{
                                    ui.columns(2,|cols|{for col in cols{col.label(text.clone());}});
                                }else{ui.label(text);}
                            }
                        }
                    }
                    View::Merge(_,parts)=>{
                        ui.weak("Select Resolve conflicts above the working file to choose sides. Review the result, then save and stage it separately.");
                        ui.columns(3,|cols|{
                            for ((col,part),label) in cols.iter_mut().zip(parts).zip(["Base","Ours","Theirs"]){
                                col.strong(label);col.monospace(&*part);
                            }
                        });
                    }
                    View::Plan(plan)=>{
                        let mut swap=None;
                        for (i,(op,hash,subject)) in plan.todo.iter_mut().enumerate(){
                            ui.horizontal(|ui|{
                                if i>0&&ui.button("Up").clicked(){swap=Some(i);}
                                egui::ComboBox::from_id_salt(("commit",i)).selected_text(op.clone()).show_ui(ui,|ui|{
                                    for label in ["pick","drop","fixup","squash"]{ui.selectable_value(op,label.into(),label);}
                                });
                                ui.monospace(&hash[..8]);ui.label(&*subject);
                            });
                        }
                        if let Some(i)=swap{plan.todo.swap(i,i-1);}
                        if ui.button("Review rebase").clicked(){confirm=Some(Action::Rewrite(Rebase{base:plan.base.clone(),head:plan.head.clone(),todo:plan.todo.clone()}));}
                    }
                }
            });
        }
        if back {
            self.view = None;
            trigger = Some(Action::Refresh);
        }
        if confirm.is_some() {
            self.pending = confirm;
        } else if let Some(action) = trigger {
            self.dispatch(ui.ctx(), root, action);
        }
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn repo() -> tempfile::TempDir {
        let temp = tempfile::tempdir().unwrap();
        let p = temp.path();
        let stop = Cancel::default();
        for args in [
            &["init", "-b", "main"][..],
            &["config", "user.name", "Fixture"],
            &["config", "user.email", "fixture@example.invalid"],
            &["config", "commit.gpgsign", "false"],
            &["config", "core.autocrlf", "false"],
        ] {
            run(p, args, &stop).unwrap();
        }
        temp
    }
    #[test]
    fn parse_paths_and_conflicts() {
        let parsed =
            parse_status("## main\0R  new name\0old name\0UU conflicted\0?? with\nnewline\0")
                .unwrap();
        assert_eq!(parsed.files[0].old.as_deref(), Some("old name"));
        assert!(parsed.files[1].conflict());
        assert_eq!(parsed.files[2].path, "with\nnewline");
        assert!(parse_status("## main\0R  broken\0").is_err());
    }
    #[test]
    fn interactive_staging_and_commit() {
        let temp = repo();
        let p = temp.path();
        let stop = Cancel::default();
        let name = "-a [file].txt";
        let path = p.join(name);
        std::fs::write(&path, "one\ntwo\nthree\n").unwrap();
        let status = scan(p, &stop).unwrap();
        assert!(!status.tracked);
        status.files[0]
            .stage(p, false, false)
            .capture(&stop)
            .unwrap();
        assert!(scan(p, &stop).unwrap().files[0].staged());
        run(p, &["commit", "-m", "Initial"], &stop).unwrap();
        let modified = "one\nnew\ntwo\nnewer\nthree\n";
        std::fs::write(&path, modified).unwrap();
        let mut d = diff(p, name, false, &stop).unwrap();
        let line = d.hunks[0].lines().position(|s| s == "+new").unwrap();
        d.selected.insert((0, line));
        d.patch(p, 0).unwrap().capture(&stop).unwrap();
        let show = || run(p, &["show", &format!(":{name}")], &stop).unwrap();
        assert_eq!(show(), "one\nnew\ntwo\nthree\n");
        diff(p, name, true, &stop)
            .unwrap()
            .patch(p, 0)
            .unwrap()
            .capture(&stop)
            .unwrap();
        assert_eq!(show(), "one\ntwo\nthree\n");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), modified);
        diff(p, name, false, &stop)
            .unwrap()
            .patch(p, 0)
            .unwrap()
            .capture(&stop)
            .unwrap();
        assert_eq!(show(), modified);
        run(p, &["commit", "-m", "Second"], &stop).unwrap();
        assert!(scan(p, &stop).unwrap().files.is_empty());
    }
    #[test]
    fn rewrites_only_reviewed_clean_history() {
        let temp = repo();
        let p = temp.path();
        let stop = Cancel::default();
        for name in ["Initial", "A", "B"] {
            std::fs::write(p.join(name), name).unwrap();
            run(p, &["add", "--", name], &stop).unwrap();
            run(p, &["commit", "-m", name], &stop).unwrap();
        }
        let mut plan = Rebase::load(p, "HEAD~2", &stop).unwrap();
        plan.todo[1].0 = "fixup".into();
        plan.run(p, &stop).unwrap();
        assert_eq!(
            run(p, &["rev-list", "--count", "HEAD"], &stop)
                .unwrap()
                .trim(),
            "2"
        );
        assert!(plan.run(p, &stop).is_err());
        assert!(p.join("A").exists() && p.join("B").exists());
    }
}
