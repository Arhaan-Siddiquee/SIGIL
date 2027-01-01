use super::*;
use egui::{Key, KeyboardShortcut, Modifiers};
use std::process::Command;

pub const TOOLS: &[&str] = &[
    "Search",
    "Terminal",
    "Git",
    "Tasks",
    "Packs",
    "Language",
    "Debug",
    "Build",
    "History",
    "Notebook",
    #[cfg(feature = "agents")]
    "Agents",
    "Services",
    "Automation",
];
pub const COMMANDS: &[(&str, &str)] = &[
    ("Commands", "Ctrl+Shift+P"),
    ("Quick open", "Ctrl+P"),
    ("Open path", "Ctrl+O"),
    ("Open folder", "Ctrl+K"),
    ("New", "Ctrl+N"),
    ("Save", "Ctrl+S"),
    ("Save as", "Ctrl+Shift+S"),
    ("Close", "Ctrl+W"),
    ("New window", "Ctrl+Shift+N"),
    ("Split", "Ctrl+Backslash"),
    ("Split right", "Ctrl+Alt+Backslash"),
    ("Split down", "Ctrl+Shift+Backslash"),
    ("Close pane", "Ctrl+Alt+W"),
    ("Next pane", "F6"),
    ("Previous pane", "Shift+F6"),
    ("Focus mode", "Ctrl+Alt+F"),
    ("Toggle sidebar", "Ctrl+B"),
    ("Terminal", "Ctrl+Backtick"),
    ("Find", "Ctrl+F"),
    ("Search", "Ctrl+Shift+F"),
    ("Insert snippet", ""),
    ("Go to line", "Ctrl+G"),
    ("Settings", "Ctrl+Comma"),
    ("Updates", ""),
    ("Help", "F1"),
    ("Bookmark", "Ctrl+F2"),
    ("Next bookmark", "F2"),
    ("Fullscreen", "F11"),
    ("Zen", "Ctrl+Alt+Z"),
    ("Back", "Alt+ArrowLeft"),
    ("Forward", "Alt+ArrowRight"),
    ("Next tab", "Ctrl+Tab"),
    ("Duplicate lines", "Ctrl+Shift+D"),
    ("Delete lines", "Ctrl+Shift+K"),
    ("Undo selection", "Ctrl+U"),
    ("Mode", ""),
    ("Wrap", ""),
    ("Minimap", ""),
    ("Relative numbers", ""),
    ("Select regex", ""),
    ("Split selections", ""),
    ("Exclude selections", ""),
    ("Expand syntax selection", "Ctrl+Shift+E"),
    ("Filter selections", ""),
    ("Number selections", ""),
    ("Uppercase", ""),
    ("Lowercase", ""),
    ("Pipe", ""),
    ("Edit settings TOML", ""),
    ("Import settings", ""),
    ("Export settings", ""),
    ("Reload settings", ""),
    ("Restore", ""),
    ("Workspace trust", ""),
    ("Reveal", ""),
    ("Notebook", ""),
    #[cfg(feature = "agents")]
    ("Agents", ""),
    ("History", ""),
    ("Git", ""),
    ("Tasks", ""),
    ("Packs", ""),
    ("Language", ""),
    ("Build", ""),
    ("Debug", ""),
    ("Services", ""),
    ("Automation", ""),
    ("Run profile script", ""),
    ("Toggle profile automation", ""),
    ("Reload profile automation", ""),
    ("Resolve conflicts", ""),
    ("Close panel", ""),
    ("Pin tab", ""),
    ("Standard", ""),
    ("Vim", ""),
    ("Select", ""),
    ("Save as UTF-8", ""),
    ("Use LF", ""),
    ("Use CRLF", ""),
];
fn shortcut(s: &str) -> Option<KeyboardShortcut> {
    let mut m = Modifiers::NONE;
    let mut key = None;
    for word in s.split('+') {
        match word {
            "Ctrl" | "Cmd" => m.command = true,
            "Alt" => m.alt = true,
            "Shift" => m.shift = true,
            "" => return None,
            _ => {
                if key.is_some() {
                    return None;
                }
                key = Some(Key::from_name(word)?);
            }
        }
    }
    Some(KeyboardShortcut::new(m, key?))
}
pub fn valid(binding: &str) -> bool {
    binding.is_empty() || shortcut(binding).is_some()
}
pub fn fuzzy(s: &str, query: &str) -> Option<usize> {
    let s = s.to_lowercase();
    let lower = query.to_lowercase();
    let mut offset = 0;
    let mut cost = 0;
    for c in lower.chars() {
        let n = s[offset..].find(c)?;
        offset += n + c.len_utf8();
        cost += n;
    }
    Some(cost + s.len() / 4)
}
pub fn reveal(p: PathBuf) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let proc = Command::new("explorer.exe").arg("/select,").arg(p).status();
    #[cfg(target_os = "macos")]
    let proc = Command::new("open").arg("-R").arg(p).status();
    #[cfg(target_os = "linux")]
    let proc = Command::new("xdg-open")
        .arg(p.parent().unwrap_or(&p))
        .status();
    if proc.map_err(|e| e.to_string())?.success() {
        Ok(())
    } else {
        Err("File manager failed".into())
    }
}
impl App {
    pub fn ask(&mut self, name: &str) {
        if name == "Commands" {
            self.ensure_extensions();
        }
        let input = match name {
            "Save as" => self
                .tabs
                .get(self.current)
                .and_then(|t| t.path.as_ref())
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            "Find" => self
                .tabs
                .get(self.current)
                .map(|t| t.buf.rope().slice(t.buf.primary().range()).to_string())
                .filter(|x| x.len() < 512 && !x.contains('\n'))
                .unwrap_or_default(),
            _ => String::new(),
        };
        self.modal = Prompt {
            kind: name.into(),
            fresh: true,
            input,
            ..Default::default()
        };
    }
    pub fn shortcuts(&mut self, ctx: &Context) {
        let mut found = None;
        let terminal = self.bottom == "Terminal"
            && !self.focus_only
            && !self.zen
            && self.tools.terminal_focused(ctx);
        for (name, default) in self.automation.commands() {
            // Pass Ctrl+D, Ctrl+W and function keys to the foreground PTY.
            if terminal && !matches!(name, "Terminal" | "Commands" | "Close panel") {
                continue;
            }
            if name == "Open path"
                && self.keys.mode == keys::Mode::Normal
                && !self.cfg.keys.contains_key(name)
            {
                continue;
            }
            let binding = self.cfg.keys.get(name).map_or(default, String::as_str);
            if let Some(sc) = shortcut(binding)
                && ctx.input_mut(|i| {
                    let Some(at) = i.events.iter().position(|ev| {
                        let egui::Event::Key {
                            key,
                            modifiers,
                            pressed: true,
                            ..
                        } = ev
                        else {
                            return false;
                        };
                        // Shift+backslash is reported as a pipe by some keyboard layouts.
                        let shifted = modifiers.shift
                            && *key == Key::Pipe
                            && sc.logical_key == Key::Backslash;
                        (*key == sc.logical_key || shifted) && modifiers.matches_exact(sc.modifiers)
                    }) else {
                        return false;
                    };
                    i.events.remove(at);
                    true
                })
            {
                found = Some(name.to_owned());
                break;
            }
        }
        if let Some(cmd) = found {
            self.command(&cmd, ctx)
        }
    }
    pub fn close_tab(&mut self, i: usize) {
        if let Some(t) = self.tabs.get(i) {
            if t.saving {
                self.notice("Save still in progress")
            } else if t.buf.dirty() {
                self.close = Some(t.id);
                self.ask("Discard")
            } else {
                self.remove(i)
            }
        }
    }
    fn split_pane(&mut self, direction: panes::Direction) {
        if self.tabs.is_empty() {
            self.notice("Open a file to split the editor");
            return;
        }
        self.groups.show(self.tabs[self.current].id);
        let visible = self.groups.order();
        if visible.len() >= panes::LIMIT {
            self.notice("Close a pane before adding another");
            return;
        }
        let old = self.current;
        let next = (1..self.tabs.len())
            .map(|d| (old + d) % self.tabs.len())
            .find(|&i| !visible.contains(&self.tabs[i].id));
        let i = if let Some(i) = next {
            i
        } else {
            // Give a new pane its own untitled buffer until the user opens a file.
            self.add(Buffer::new(""), None, None, false);
            self.groups.show(self.tabs[old].id);
            self.current
        };
        if self.groups.split(self.tabs[i].id, direction) {
            self.zen = false;
            self.focus_only = false;
            self.current = i;
            self.focus();
        }
    }
    pub fn command(&mut self, cmd: &str, ctx: &Context) {
        if let Some(name) = cmd.strip_prefix("Lua / ") {
            self.profile_command(name);
            return;
        }
        if let Some(name) = cmd.strip_prefix("Extension / ") {
            self.run_installed(name);
            return;
        }
        if TOOLS.contains(&cmd) {
            if self.bottom == cmd && !self.focus_only && !self.zen {
                self.bottom.clear();
                self.focus()
            } else {
                self.bottom = cmd.into();
                self.focus_only = false;
                self.zen = false
            }
            return;
        }
        match cmd {
            "Commands" | "Quick open" | "Open path" | "Open folder" | "Find" | "Go to line"
            | "Select regex" | "Filter selections" | "Split selections" | "Exclude selections"
            | "Insert snippet" | "Pipe" | "Workspace trust" | "Save as" | "Restore"
            | "Import settings" | "Export settings" => self.ask(cmd),
            "Edit settings TOML" => {
                self.settings = false;
                self.open(brand::home().join("settings.toml"), None, false, false)
            }
            "Reload settings" => self.reload_config(),
            "Run profile script" => self.run_profile_script(),
            "Toggle profile automation" => self.toggle_profile(),
            "Reload profile automation" => self.reload_profile(),
            "Resolve conflicts" => self.review_conflicts(),
            "New" => self.add(Buffer::new(""), None, None, false),
            "New window" => {
                self.job(false, || {
                    match std::env::current_exe()
                        .and_then(|exe| Command::new(exe).arg("--new-window").spawn())
                    {
                        Ok(mut child) => {
                            std::thread::spawn(move || {
                                let _ = child.wait();
                            });
                            Box::new(|_| {})
                        }
                        Err(e) => message(e),
                    }
                });
            }
            "Save" => self.save(None, false),
            "Close" => self.close_tab(self.current),
            "Split" if self.groups.multiple() => {
                self.groups.single();
                self.focus()
            }
            "Split" | "Split right" => self.split_pane(panes::Direction::Right),
            "Split down" => self.split_pane(panes::Direction::Down),
            "Close pane" | "Next pane" | "Previous pane" => {
                if self.groups.multiple() {
                    let next = if cmd == "Close pane" {
                        self.groups.remove(self.tabs[self.current].id)
                    } else {
                        self.groups.step(cmd == "Previous pane")
                    };
                    if let Some(id) = next
                        && let Some(i) = self.tabs.iter().position(|t| t.id == id)
                    {
                        self.current = i;
                        self.focus();
                    }
                } else {
                    self.notice("Only one pane is open")
                }
            }
            "Focus mode" => {
                self.zen = false;
                self.focus_only = !self.focus_only;
                self.focus();
            }
            "Toggle sidebar" => {
                self.side = self.focus_only || self.zen || !self.side;
                self.focus_only = false;
                self.zen = false;
            }
            "Close panel" => {
                self.bottom.clear();
                self.focus()
            }
            "Settings" => self.settings = true,
            "Updates" => self.show_updates(),
            "Help" => self.help = true,
            "Fullscreen" => {
                self.fullscreen = !self.fullscreen;
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen))
            }
            "Zen" => self.zen = !self.zen,
            "Next tab" if !self.tabs.is_empty() => {
                self.current = (self.current + 1) % self.tabs.len();
                self.focus()
            }
            "Mode" => {
                self.cfg.mode = match self.cfg.mode.as_str() {
                    "Standard" => "Vim",
                    "Vim" => "Select",
                    _ => "Standard",
                }
                .into();
                self.keys.reset(&self.cfg.mode);
                self.persist()
            }
            "Standard" | "Vim" | "Select" => {
                self.cfg.mode = cmd.into();
                self.keys.reset(cmd);
                self.persist();
                self.focus()
            }
            "Wrap" => {
                self.cfg.wrap = !self.cfg.wrap;
                self.persist()
            }
            "Relative numbers" => {
                self.cfg.relative = !self.cfg.relative;
                self.persist()
            }
            "Minimap" => {
                self.cfg.minimap = !self.cfg.minimap;
                self.persist()
            }
            "Reveal" => {
                if let Some(path) = self.tabs.get(self.current).and_then(|t| t.path.clone()) {
                    self.job(false, move || match reveal(path) {
                        Ok(()) => Box::new(|_| {}),
                        Err(e) => message(e),
                    });
                }
            }
            _ => {
                if let Some(t) = self.tabs.get_mut(self.current) {
                    let b = &mut t.buf;
                    let l = b.rope().char_to_line(b.primary().head);
                    match cmd {
                        "Bookmark" => {
                            if !t.view.marks.remove(&l) {
                                t.view.marks.insert(l);
                            }
                        }
                        "Next bookmark" => {
                            if let Some(&line) = t
                                .view
                                .marks
                                .range(l + 1..)
                                .next()
                                .or_else(|| t.view.marks.first())
                            {
                                keys::go(b, line, 0)
                            }
                        }
                        "Pin tab" => {
                            t.pinned = !t.pinned;
                            self.groups.changed = true;
                            t.preview = false
                        }
                        "Back" => {
                            if let Some(p) = t.back.pop() {
                                t.forward.push(b.primary().head);
                                b.set_selections(vec![Selection::caret(p)])
                            }
                        }
                        "Forward" => {
                            if let Some(p) = t.forward.pop() {
                                t.back.push(b.primary().head);
                                b.set_selections(vec![Selection::caret(p)])
                            }
                        }
                        "Expand syntax selection" if t.page.is_none() => {
                            let out = b
                                .selections
                                .iter()
                                .map(|s| {
                                    self.lang
                                        .expand(b.rope(), s.anchor, s.head)
                                        .map(|(lo, hi)| {
                                            if s.head < s.anchor {
                                                Selection {
                                                    anchor: hi,
                                                    head: lo,
                                                }
                                            } else {
                                                Selection {
                                                    anchor: lo,
                                                    head: hi,
                                                }
                                            }
                                        })
                                        .unwrap_or(*s)
                                })
                                .collect::<Vec<_>>();
                            if out == b.selections {
                                self.notice("No larger syntax node available for this revision.");
                            } else {
                                b.set_selections(out);
                            }
                        }
                        "Undo selection" => {
                            b.undo_selection();
                        }
                        _ if t.page.is_some() => self.notice("Read-only page"),
                        "Duplicate lines" => b.duplicate_lines(),
                        "Delete lines" => b.delete_lines(),
                        "Use LF" => b.set_ending(editor_buffer::Ending::Lf),
                        "Use CRLF" => b.set_ending(editor_buffer::Ending::CrLf),
                        "Save as UTF-8" => b.set_encoding(editor_buffer::Encoding::Utf8),
                        "Number selections" | "Uppercase" | "Lowercase" => {
                            let v = b
                                .selection_texts()
                                .iter()
                                .enumerate()
                                .map(|(i, t)| match cmd {
                                    "Uppercase" => t.to_uppercase(),
                                    "Lowercase" => t.to_lowercase(),
                                    _ => format!("{}", i + 1),
                                })
                                .collect::<Vec<_>>();
                            b.replace_selections(&v);
                        }
                        _ => (),
                    }
                    self.focus();
                }
            }
        }
    }
    pub fn submit(&mut self, kind: &str, input: &str, subject: PathBuf, ctx: &Context) {
        let p = self.root().join(input);
        self.modal = Default::default();
        match kind {
            "Commands" => self.command(input, ctx),
            "Quick open" | "Open path" | "Open folder" if !input.is_empty() => {
                self.open(p, None, false, false)
            }
            "Save as" if !input.is_empty() => self.save(Some(p), false),
            "Export settings" if !input.is_empty() => {
                self.job(true, move || {
                    match config::export(&brand::home().join("settings.toml"), &p) {
                        Ok(()) => message(format!("Exported settings to {}", p.display())),
                        Err(e) => message(e),
                    }
                });
            }
            "Import settings" if !input.is_empty() => {
                self.ask("Confirm profile import");
                self.modal.subject = p;
            }
            "Confirm profile import" => {
                let profile = brand::home().join("settings.toml");
                let tabs: Vec<_> = self
                    .tabs
                    .iter()
                    .filter_map(|t| t.path.clone().map(|p| (p, t.buf.dirty() || t.saving)))
                    .collect();
                self.job(true, move || {
                    let path = profile.canonicalize().unwrap_or_else(|_| profile.clone());
                    let open = tabs.iter().find(|(p, _)| p == &path);
                    if matches!(open, Some((_, true))) {
                        return message(
                            "Save or close the modified user settings tab before importing.",
                        );
                    }
                    let refresh = open.is_some();
                    match config::import(&profile, &subject) {
                        Ok((settings, backup)) => Box::new(move |app| {
                            app.apply(settings);
                            if refresh
                                && app.tabs.iter().any(|t| {
                                    t.path.as_ref() == Some(&path) && !t.saving && !t.buf.dirty()
                                })
                            {
                                app.open(path, None, true, false);
                            }
                            app.notice(match backup {
                                Some(path) => format!(
                                    "Settings imported. Previous profile saved to {}",
                                    path.display()
                                ),
                                None => "Settings loaded".into(),
                            });
                        }),
                        Err(e) => message(e),
                    }
                });
            }
            "New file" | "New directory" | "Move" | "Copy" | "Trash" => {
                self.file_op(kind, subject, input)
            }
            "Workspace trust" => {
                self.trusted = !self.trusted;
                self.lang = Default::default();
                if !self.trusted {
                    self.disable_profile();
                    #[cfg(feature = "agents")]
                    self.agents.suspend();
                    self.notebook.cancel();
                    self.services.suspend();
                    self.cancel.store(true, Ordering::Release)
                }
            }
            "Quit" => {
                if !self.tabs.iter().any(|t| t.saving) {
                    self.quit = true
                }
            }
            "Discard" => {
                if let Some(i) = self
                    .tabs
                    .iter()
                    .position(|t| Some(t.id) == self.close && !t.saving)
                {
                    self.remove(i)
                }
            }
            "Reload" => {
                if let Some(p) = self.tabs.get(self.current).and_then(|t| t.path.clone()) {
                    self.open(p, None, true, false)
                }
            }
            "Overwrite" => self.save(None, true),
            "Edit large file" => self.page(0, None, true),
            "Ex" => match input.trim() {
                q if q.starts_with("s/") || q.starts_with("%s/")=> self.local_query("Substitute", q),
                "w" => self.save(None, false),
                "q" => self.close_tab(self.current),
                "u" | "undo" => {
                    if let Some(t) = self.tabs.get_mut(self.current) {
                        t.buf.undo();
                    }
                }
                "set number" => self.cfg.relative = false,
                "set relativenumber" => self.cfg.relative = true,
                _ if input.parse::<usize>().is_ok() => {
                    self.submit("Go to line", input, subject, ctx)
                }
                _ => self.notice(
                    "Supported ex commands · w, q, u, line number, set number, set relativenumber, s/old/new/, %s/old/new/g",
                ),
            },
            "Insert snippet"=>{
                if let Some(t)=self.tabs.get_mut(self.current).filter(|t|t.page.is_none()){
                    if let Err(e)=t.view.insert_snippet(&mut t.buf,input){self.notice(e);return}
                    if self.keys.mode!=keys::Mode::Standard{self.keys.mode=keys::Mode::Insert;}
                    t.focus()
                }else{self.notice("Open an editable document first.")}
            }
            "Pipe" => self.pipe(input),
            "Find" | "Go to line" | "Select regex" | "Filter selections" | "Split selections"
            | "Exclude selections" => {
                if let Some(t) = self.tabs.get_mut(self.current) {
                    if kind == "Find"
                        && let Some(page) = &t.page
                    {
                        let offset = page.offset + 1;
                        self.page(offset, Some(input.to_owned()), false);
                        return;
                    }
                    if kind=="Go to line" {
                        if let Ok(n)=input.trim().parse::<usize>(){
                            t.record_jump(t.buf.primary().head);
                            keys::go(&mut t.buf,n.saturating_sub(1),0)
                        }
                    }else{
                        if kind=="Find"{self.keys.search=input.to_owned();}
                        self.local_query(kind,input);
                    }
                }
            }
            _ => (),
        }
        if self.modal.kind.is_empty() && !self.settings && !self.help {
            self.focus()
        }
    }
}
#[test]
fn bindings() {
    for &(name, s) in COMMANDS {
        assert!(valid(s), "{name} · {s}")
    }
    assert!(fuzzy("src/main.rs", "smr").is_some());
}
