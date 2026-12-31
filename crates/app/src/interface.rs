use super::*;
use crate::{
    commands::*,
    config::{Colors, hex},
};
use editor_language::Panel as L;
use editor_workbench::Panel as W;
use egui::{Color32 as C, *};

fn mark(ui: &mut Ui, size: f32, c: C) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter();
    for pts in [
        [
            (0., 0.4),
            (0.4, 0.),
            (1., 0.),
            (0.8, 0.2),
            (0.48, 0.2),
            (0.28, 0.4),
        ],
        [
            (0., 0.4),
            (0.28, 0.4),
            (1., 0.6),
            (0.72, 0.6),
            (0.5, 0.54),
            (0.25, 0.47),
        ],
        [
            (0., 1.),
            (0.2, 0.8),
            (0.52, 0.8),
            (0.72, 0.6),
            (1., 0.6),
            (0.6, 1.),
        ],
    ] {
        p.add(Shape::convex_polygon(
            pts.iter()
                .map(|&(x, y)| r.min + vec2(x, y) * size)
                .collect(),
            c,
            Stroke::NONE,
        ));
    }
}
pub fn icon() -> IconData {
    let mut rgba = vec![];
    for y in 0..64 {
        for x in 0..64 {
            let a = x - 8;
            let b = y - 8;
            let band = |x: i32, y: i32| {
                ((0..10).contains(&y) && x + y >= 19 && x + y <= 48)
                    || ((0..20).contains(&y) && x + y >= 19 && x + y <= 32)
            };
            let hit = (0..48).contains(&a)
                && (0..48).contains(&b)
                && (band(a, b)
                    || band(47 - a, 47 - b)
                    || (0..440).contains(&(b * 48 - a * 10 - 668)));
            rgba.extend(if hit {
                [139, 244, 196, 255]
            } else {
                [16, 19, 24, 255]
            });
        }
    }
    IconData {
        rgba,
        width: 64,
        height: 64,
    }
}
fn quiet(ui: &mut Ui, title: &str, help: &str) -> bool {
    ui.add(Button::new(title).frame(false))
        .on_hover_text(help)
        .clicked()
}
fn label(ui: &mut Ui, s: &str, c: Colors) {
    ui.label(RichText::new(s).monospace().size(11.).color(c.muted));
}
fn short(p: &Path) -> String {
    p.file_name()
        .unwrap_or(p.as_os_str())
        .to_string_lossy()
        .into_owned()
}
impl App {
    pub fn layout(&mut self, ctx: &Context) {
        let c = self.cfg.colors();
        let root = self.root();
        self.search.poll();
        for path in self.search.changed() {
            if let Some(t) = self
                .tabs
                .iter_mut()
                .find(|t| t.path.as_ref() == Some(&path))
            {
                if t.buf.dirty() || t.saving {
                    t.conflict = true
                } else {
                    self.open(path, None, true, false)
                }
            }
        }
        if !self.zen {
            TopBottomPanel::top("header")
                .exact_height(41.)
                .show(ctx, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.add_space(5.);
                        mark(ui, 19., c.accent);
                        ui.add_space(4.);
                        ui.label(RichText::new("S I G I L").size(13.).strong().color(c.text));
                        ui.add_space(8.);
                        for (title, items) in [
                            (
                                "File",
                                &[
                                    "New",
                                    "Open path",
                                    "Open folder",
                                    "Save",
                                    "Save as",
                                    "Close",
                                    "New window",
                                    "Restore",
                                    "Workspace trust",
                                ][..],
                            ),
                            (
                                "Edit",
                                &[
                                    "Find",
                                    "Search",
                                    "Go to line",
                                    "Duplicate lines",
                                    "Delete lines",
                                    "Select regex",
                                    "Split selections",
                                    "Filter selections",
                                    "Exclude selections",
                                    "Expand syntax selection",
                                    "Pipe",
                                    "Bookmark",
                                    "Next bookmark",
                                    "Undo selection",
                                    "Resolve conflicts",
                                ],
                            ),
                            (
                                "View",
                                &[
                                    "Quick open",
                                    "Toggle sidebar",
                                    "Split",
                                    "Split right",
                                    "Split down",
                                    "Next pane",
                                    "Previous pane",
                                    "Close pane",
                                    "Focus mode",
                                    "Wrap",
                                    "Relative numbers",
                                    "Minimap",
                                    "Zen",
                                    "Fullscreen",
                                    "Settings",
                                    "Help",
                                ],
                            ),
                            ("Tools", TOOLS),
                        ] {
                            ui.menu_button(title, |ui| {
                                for &name in items {
                                    if ui.button(name).clicked() {
                                        ui.close();
                                        self.command(name, ctx)
                                    }
                                }
                            });
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if quiet(ui, "Settings", "Preferences  ·  Ctrl+,") {
                                self.settings = true
                            }
                            if !root.as_os_str().is_empty()
                                && quiet(
                                    ui,
                                    if self.trusted {
                                        "Trusted"
                                    } else {
                                        "Restricted"
                                    },
                                    "Session workspace permissions",
                                )
                            {
                                self.ask("Workspace trust")
                            }
                            let room = (ui.available_width() - 16.).clamp(45., 370.);
                            if ui
                                .add_sized(
                                    [room, 26.],
                                    Button::new(
                                        RichText::new(if room > 240. {
                                            "Commands                             Ctrl Shift P"
                                        } else {
                                            "Commands"
                                        })
                                        .color(c.muted),
                                    ),
                                )
                                .clicked()
                            {
                                self.ask("Commands")
                            }
                        });
                    });
                });
            TopBottomPanel::bottom("status")
                .exact_height(30.)
                .show(ctx, |ui| {
                    ui.horizontal_centered(|ui| {
                        if ui
                            .add(Button::new(
                                RichText::new(self.keys.label().to_uppercase())
                                    .monospace()
                                    .color(c.accent)
                                    .size(11.),
                            ))
                            .on_hover_text("Change editing mode")
                            .clicked()
                        {
                            self.command("Mode", ctx)
                        }
                        if self.focus_only && quiet(ui, "Exit focus", "Restore pane layout") {
                            self.command("Focus mode", ctx)
                        }
                        if quiet(ui, "Files", "Toggle sidebar") {
                            self.command("Toggle sidebar", ctx)
                        }
                        if self.pending > 0 {
                            ui.spinner();
                            if quiet(
                                ui,
                                "Cancel",
                                "Cancel selection pipeline or large-file search",
                            ) {
                                self.cancel.store(true, Ordering::Release)
                            }
                        }
                        if !self.recovery.is_empty()
                            && quiet(ui, "Recover", "Restore local snapshots")
                        {
                            self.ask("Restore")
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if let Some(t) = self.tabs.get(self.current) {
                                let (line, col) = t.buf.to_utf16(t.buf.primary().head);
                                let text = format!(
                                    "Ln {}   Col {}    ·    {} cursor{}    ·    {}    {}   ",
                                    line + 1,
                                    col + 1,
                                    t.buf.selections.len(),
                                    if t.buf.selections.len() == 1 { "" } else { "s" },
                                    t.buf.encoding(),
                                    t.buf.ending()
                                );
                                if ui
                                    .add(
                                        Button::new(
                                            RichText::new(text)
                                                .size(12.)
                                                .monospace()
                                                .color(c.muted),
                                        )
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    self.ask("Go to line")
                                }
                            }
                            if self.trusted {
                                ui.label(RichText::new("●").color(c.accent));
                            }
                        });
                    });
                });
        }
        if !self.zen && !self.focus_only {
            TopBottomPanel::bottom(if self.bottom.is_empty() {
                "dock_closed"
            } else {
                "dock"
            })
            .resizable(!self.bottom.is_empty())
            .default_height(250.)
            .height_range(if self.bottom.is_empty() {
                29.0..=29.0
            } else {
                115.0..=ctx.content_rect().height() * 0.7
            })
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ScrollArea::horizontal()
                        .id_salt("dock_tabs")
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for &name in TOOLS {
                                    if ui
                                        .selectable_label(
                                            self.bottom == name,
                                            RichText::new(name).size(12.),
                                        )
                                        .clicked()
                                    {
                                        self.command(name, ctx)
                                    }
                                }
                            });
                        });
                });
                if !self.bottom.is_empty() {
                    ui.separator();
                    self.dock(ui, &root);
                }
            });
            if self.side {
                SidePanel::left("sidebar")
                    .default_width(232.)
                    .width_range(150.0..=480.)
                    .resizable(true)
                    .show(ctx, |ui| self.explorer(ui, &root, c));
            }
        }
        CentralPanel::default()
            .frame(Frame::NONE.fill(c.bg))
            .show(ctx, |ui| {
                if self.tabs.is_empty() {
                    self.welcome(ui, c);
                    return;
                }
                if !self.zen {
                    self.tabbar(ui, c, &root)
                }
                if self.tabs.is_empty() {
                    return;
                }
                self.draw_groups(ui, c);
            });
        if self.settings {
            self.preferences(ctx);
            self.diagnostics_view(ctx);
        }
        if self.help {
            self.help_view(ctx)
        }
        if !self.modal.kind.is_empty() {
            self.prompt(ctx)
        }
        if Instant::now() < self.until && !self.toast.is_empty() {
            ctx.request_repaint_after(self.until.saturating_duration_since(Instant::now()));
            Area::new(Id::new("notification"))
                .order(Order::Foreground)
                .anchor(Align2::RIGHT_BOTTOM, [-14., -42.])
                .show(ctx, |ui| {
                    Frame::popup(ui.style()).inner_margin(10).show(ui, |ui| {
                        ui.set_max_width(450.);
                        ui.horizontal_wrapped(|ui| {
                            if ui.small_button("×").clicked() {
                                self.toast.clear()
                            }
                            ui.label(&self.toast);
                        });
                    });
                });
        }
    }
    fn draw_groups(&mut self, ui: &mut Ui, c: Colors) {
        let active = self.tabs[self.current].id;
        self.groups.show(active);
        let panels = if self.groups.multiple() && !self.focus_only && !self.zen {
            self.groups.arrange(ui)
        } else {
            Vec::new()
        };
        if panels.is_empty() {
            if self.groups.multiple() && !self.focus_only && !self.zen {
                ui.weak("Active pane only · Enlarge the window or use F6");
            }
            // A change of layout changes the canvas widget ID. Give the active
            // editor focus again, but leave the terminal and tool inputs alone.
            if ui
                .data_mut(|m| m.remove_temp::<bool>(Id::new("multiview")))
                .is_some()
            {
                self.focus()
            }
            self.draw(ui, self.current);
            return;
        }
        if !ui.data_mut(|m| m.get_temp::<bool>(Id::new("multiview")).unwrap_or_default()) {
            ui.data_mut(|m| m.insert_temp(Id::new("multiview"), true));
            self.focus()
        }
        let mut select = None;
        let mut close = None;
        let clip = ui.clip_rect();
        for (id, rect) in panels {
            let Some(i) = self.tabs.iter().position(|t| t.id == id) else {
                continue;
            };
            let tab = &self.tabs[i];
            let title = format!(
                "{}{}",
                tab.name(),
                if tab.buf.dirty() { "   ●" } else { "" }
            );
            let mut panel = ui.new_child(
                UiBuilder::new()
                    .id_salt(("pane", id))
                    .max_rect(rect)
                    .layout(Layout::top_down(Align::Min)),
            );
            panel.set_clip_rect(clip.intersect(rect));
            panel.spacing_mut().item_spacing = vec2(3., 0.);
            let header = rect.with_max_y(rect.min.y + 25.);
            panel.painter().rect_filled(header, 0., c.pane);
            if id == active {
                panel
                    .painter()
                    .rect_filled(header.with_max_y(header.min.y + 2.), 0., c.accent);
            }
            panel.allocate_ui_with_layout(
                vec2(header.width(), 25.),
                Layout::right_to_left(Align::Center),
                |ui| {
                    ui.add_space(4.);
                    if ui
                        .small_button("×")
                        .on_hover_text("Close pane and keep tab open")
                        .clicked()
                    {
                        close = Some(id);
                    }
                    let label = RichText::new(title).size(12.).color(if id == active {
                        c.accent
                    } else {
                        c.muted
                    });
                    let button = Button::new(label).frame(false).truncate();
                    if ui
                        .add_sized([ui.available_width(), 22.], button)
                        .on_hover_text(
                            tab.path
                                .as_ref()
                                .map_or_else(|| tab.name(), |p| p.display().to_string()),
                        )
                        .clicked()
                    {
                        select = Some(i);
                    }
                },
            );
            if self.draw(&mut panel, i) && id != active {
                select = Some(i)
            }
        }
        if let Some(id) = close {
            select = self
                .groups
                .remove(id)
                .and_then(|next| self.tabs.iter().position(|t| t.id == next))
                .or(Some(self.current));
        }
        if let Some(i) = select {
            self.current = i;
            self.focus();
        }
    }
    fn draw(&mut self, ui: &mut Ui, i: usize) -> bool {
        self.conflict_bar(ui, i);
        let Some(r) = &mut self.renderer else {
            ui.spinner();
            return false;
        };
        let t = &mut self.tabs[i];
        let normal = t.page.is_none();
        let lang = (normal && i == self.current).then_some(&self.lang);
        let focus = i == self.current && self.modal.kind.is_empty() && !self.settings && !self.help;
        let options = self.cfg.for_file(t.path.as_deref());
        let active = t.view.draw(
            ui,
            &mut t.buf,
            r,
            lang,
            &options,
            &mut self.keys,
            normal,
            focus,
        );
        if focus && let Some(old) = self.keys.jump_from.take() {
            t.record_jump(old);
        }
        active
    }
    fn dock(&mut self, ui: &mut Ui, root: &Path) {
        let tool = match self.bottom.as_str() {
            "Terminal" => Some(W::Terminal),
            "Git" => Some(W::Git),
            "Tasks" => Some(W::Tasks),
            "Packs" => Some(W::Packs),
            _ => None,
        };
        if let Some(panel) = tool {
            if let Some(p) = self.tools.show(ui, panel, root, self.trusted) {
                self.open(p, None, false, false)
            }
            return;
        }
        match self.bottom.as_str() {
            "Search" => {
                let dirty = self
                    .tabs
                    .iter()
                    .filter(|t| t.buf.dirty() || t.saving)
                    .filter_map(|t| t.path.clone())
                    .collect::<Vec<_>>();
                if let Some((path, line)) = self.search.show(ui, root, &dirty) {
                    self.open(path, Some((line, 0)), false, false)
                }
            }
            "Services" => {
                if let Some((path, line)) = self.services.show(ui, root, self.trusted) {
                    self.open(path, Some((line, 0)), false, false)
                }
            }
            "Automation" => self.automation_panel(ui),
            "Notebook" => {
                if let Some(t) = self.tabs.get_mut(self.current).filter(|t| t.page.is_none()) {
                    self.notebook.show(
                        ui,
                        root,
                        self.trusted && t.path.as_ref().is_some_and(|p| p.starts_with(root)),
                        t.path.as_deref(),
                        &mut t.buf,
                    );
                } else {
                    ui.weak("Open a text document to use notebook blocks.");
                }
            }
            #[cfg(feature = "agents")]
            "Agents" => {
                let selection = self
                    .tabs
                    .get(self.current)
                    .filter(|t| t.page.is_none())
                    .and_then(|t| {
                        t.path
                            .as_deref()
                            .map(|p| (p, t.buf.rope(), t.buf.primary().range()))
                    });
                if let Some(edits) = self.agents.show(ui, root, self.trusted, selection) {
                    match self.search.propose(ui.ctx(), root, edits) {
                        Ok(()) => self.bottom = "Search".into(),
                        Err(e) => self.notice(e),
                    }
                }
            }
            "Language" | "Debug" | "Build" => {
                if self.tabs.get(self.current).is_none_or(|t| t.page.is_some()) {
                    ui.weak("Open a source file first.");
                    return;
                }
                self.lang.show(
                    ui,
                    match self.bottom.as_str() {
                        "Language" => L::Language,
                        "Debug" => L::Debug,
                        _ => L::Build,
                    },
                );
            }
            "History" => {
                if let Some(t) = self.tabs.get_mut(self.current) {
                    ui.weak("Select a revision to move between undo branches.");
                    ScrollArea::vertical().show(ui, |ui| {
                        let mut depths = std::collections::BTreeMap::new();
                        for rev in t.buf.history() {
                            let d: usize = rev
                                .parent
                                .and_then(|p| depths.get(&p).copied())
                                .unwrap_or(0);
                            depths.insert(rev.id, d + 1);
                            ui.horizontal(|ui| {
                                ui.add_space((d % 20) as f32 * 8.);
                                if ui
                                    .selectable_label(
                                        t.buf.id() == rev.id,
                                        format!(
                                            "{}  └  {}   {}",
                                            rev.parent.map_or_else(String::new, |v| v.to_string()),
                                            rev.id,
                                            rev.label
                                        ),
                                    )
                                    .clicked()
                                {
                                    t.buf.jump_to(rev.id);
                                    t.focus()
                                }
                            });
                        }
                    });
                }
            }
            _ => (),
        }
    }
    fn tabbar(&mut self, ui: &mut Ui, c: Colors, root: &Path) {
        let mut close = None;
        Frame::NONE
            .fill(c.pane)
            .inner_margin(Margin::symmetric(6, 3))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ScrollArea::horizontal()
                    .id_salt("open_tabs")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for pin in [true, false] {
                                for (i, t) in self
                                    .tabs
                                    .iter_mut()
                                    .enumerate()
                                    .filter(|(_, t)| t.pinned == pin)
                                {
                                    let active = self.current == i;
                                    if t.pinned {
                                        let (badge, response) =
                                            ui.allocate_exact_size(vec2(10., 14.), Sense::hover());
                                        let pos = badge.center();
                                        let paint = ui.painter();
                                        let tint = if active { c.accent } else { c.muted };
                                        paint.rect_filled(
                                            Rect::from_center_size(
                                                pos - vec2(0., 3.),
                                                vec2(6., 5.),
                                            ),
                                            1.,
                                            tint,
                                        );
                                        paint.line_segment(
                                            [pos - vec2(4., 0.), pos + vec2(4., 0.)],
                                            Stroke::new(1.5_f32, tint),
                                        );
                                        paint.line_segment(
                                            [pos, pos + vec2(0., 5.)],
                                            Stroke::new(1.5_f32, tint),
                                        );
                                        response.on_hover_text("Pinned tab");
                                    }
                                    let name = format!(
                                        "{}{}",
                                        t.name(),
                                        if t.buf.dirty() { "  ●" } else { "" }
                                    );
                                    let mut text = RichText::new(name)
                                        .color(if active { c.accent } else { c.muted })
                                        .size(13.);
                                    if t.preview {
                                        text = text.italics()
                                    }
                                    let r = ui
                                        .add(Button::new(text).fill(if active {
                                            c.bg
                                        } else {
                                            C::TRANSPARENT
                                        }))
                                        .on_hover_text(t.path.as_ref().map_or_else(
                                            || "New buffer".into(),
                                            |p| p.display().to_string(),
                                        ));
                                    if r.clicked() {
                                        self.current = i;
                                        t.focus()
                                    }
                                    if r.double_clicked() {
                                        t.preview = false
                                    }
                                    if r.middle_clicked() {
                                        close = Some(i)
                                    }
                                    r.context_menu(|ui| {
                                        if ui
                                            .button(if t.pinned { "Unpin" } else { "Pin tab" })
                                            .clicked()
                                        {
                                            t.pinned = !t.pinned;
                                            self.groups.changed = true;
                                            t.preview = false;
                                            ui.close()
                                        }
                                        if ui.button("Close").clicked() {
                                            close = Some(i);
                                            ui.close()
                                        }
                                    });
                                    if !t.pinned
                                        && ui.small_button("×").on_hover_text("Close tab").clicked()
                                    {
                                        close = Some(i)
                                    }
                                    ui.separator();
                                }
                            }
                            if quiet(ui, "+", "New file") {
                                self.command("New", ui.ctx())
                            }
                            if quiet(
                                ui,
                                if self.groups.multiple() {
                                    "One pane"
                                } else {
                                    "Split"
                                },
                                if self.groups.multiple() {
                                    "Return to one pane"
                                } else {
                                    "Split editor"
                                },
                            ) {
                                self.command("Split", ui.ctx())
                            }
                        });
                    });
            });
        if let Some(i) = close {
            self.close_tab(i)
        }
        let Some(t) = self.tabs.get(self.current) else {
            return;
        };
        if let Some(path) = &t.path {
            let crumbs = path
                .strip_prefix(root)
                .unwrap_or(path)
                .components()
                .map(|x| x.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("   /   ");
            ui.horizontal(|ui| {
                ui.add_space(14.);
                ui.add(Label::new(RichText::new(crumbs).color(c.muted).size(12.)).truncate());
            });
        }
        let conflict = t.conflict;
        if let Some(page) = &t.page {
            let offset = page.offset;
            let len = page.file.len();
            let edit = !page.file.binary() && len <= 256 * 1024 * 1024;
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Read-only   ·   byte {offset} / {len}"));
                if ui
                    .add_enabled(offset > 0, Button::new("Previous"))
                    .clicked()
                {
                    self.page(offset.saturating_sub(65536), None, false)
                }
                if ui
                    .add_enabled(offset + 65536 < len, Button::new("Next"))
                    .clicked()
                {
                    self.page(offset + 65536, None, false)
                }
                if edit && ui.button("Load for editing").clicked() {
                    self.ask("Edit large file")
                }
            });
        }
        if conflict {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(hex(0xffac84), "Disk contents changed or save failed");
                if ui.button("Reload").clicked() {
                    self.ask("Reload")
                }
                if ui.button("Save a copy").clicked() {
                    self.ask("Save as")
                }
                if ui.button("Overwrite").clicked() {
                    self.ask("Overwrite")
                }
            });
        }
    }
    fn welcome(&mut self, ui: &mut Ui, c: Colors) {
        ui.add_space((ui.available_height() * 0.18).min(140.));
        ui.vertical_centered(|ui| {
            mark(ui, 53., c.accent);
            ui.add_space(11.);
            ui.label(RichText::new("S I G I L").size(28.).color(c.text).strong());
            ui.add_space(3.);
            ui.label(
                RichText::new(format!("Native editor    /    {VERSION}"))
                    .monospace()
                    .size(12.)
                    .color(c.muted),
            );
            ui.add_space(24.);
            if !self.ready {
                ui.spinner();
                return;
            }
            for (name, shortcut) in [
                ("New", "Ctrl N"),
                ("Open path", "Ctrl O"),
                ("Open folder", "Ctrl K"),
                ("Commands", "Ctrl Shift P"),
            ] {
                let text = format!("{name:<19}{shortcut:>13}");
                if ui
                    .add_sized([310., 35.], Button::new(RichText::new(text).monospace()))
                    .clicked()
                {
                    self.command(name, ui.ctx())
                }
            }
            if !self.recovery.is_empty() && ui.button("Restore unsaved documents").clicked() {
                self.ask("Restore")
            }
            ui.add_space(13.);
            if quiet(ui, "Keyboard guide", "Help") {
                self.help = true
            }
        });
    }
    fn explorer(&mut self, ui: &mut Ui, root: &Path, c: Colors) {
        ui.horizontal(|ui| {
            label(ui, "EXPLORER", c);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if quiet(ui, "+", "New file") {
                    if root.as_os_str().is_empty() {
                        self.command("New", ui.ctx())
                    } else {
                        self.ask("New file")
                    }
                }
                if quiet(ui, "↻", "Rescan workspace") {
                    self.scan()
                }
                if quiet(ui, "…", "Open folder") {
                    self.ask("Open folder")
                }
            });
        });
        let mut activate = None;
        if root.as_os_str().is_empty() {
            ui.add_space(12.);
            if ui.button("Open workspace").clicked() {
                self.ask("Open folder")
            }
            label(ui, "RECENT", c);
            for p in &self.recent {
                if ui
                    .button(short(p))
                    .on_hover_text(p.display().to_string())
                    .clicked()
                {
                    activate = Some(p.clone())
                }
            }
            if let Some(p) = activate {
                self.open(p, None, false, false)
            }
            return;
        }
        ui.horizontal(|ui| {
            ComboBox::from_id_salt("roots")
                .width((ui.available_width() - 40.).max(70.))
                .selected_text(short(root))
                .show_ui(ui, |ui| {
                    for p in self
                        .roots
                        .iter()
                        .chain(&self.recent)
                        .collect::<std::collections::BTreeSet<_>>()
                    {
                        if ui
                            .selectable_label(p == root, short(p))
                            .on_hover_text(p.display().to_string())
                            .clicked()
                        {
                            activate = Some(p.clone())
                        }
                    }
                });
            if quiet(ui, "+", "New directory") {
                self.ask("New directory")
            }
        });
        if let Some(p) = activate {
            self.activate(p);
            return;
        }
        ui.separator();
        let mut picked = None;
        let mut action = None;
        let mut drop = None;
        let mut visible = Vec::new();
        let mut skip: Option<&Path> = None;
        for (path, dir) in &self.files {
            if skip.is_some_and(|s| path.starts_with(s)) {
                continue;
            }
            skip = None;
            if *dir && self.collapsed.contains(path) {
                skip = Some(path)
            }
            visible.push((path, *dir));
        }
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, 18., visible.len(), |ui, range| {
                for i in range {
                    let (p, dir) = visible[i];
                    let indent = p
                        .strip_prefix(root)
                        .unwrap_or(p)
                        .components()
                        .count()
                        .saturating_sub(1)
                        .min(12);
                    let active =
                        self.tabs.get(self.current).and_then(|t| t.path.as_ref()) == Some(p);
                    let mut text = RichText::new(short(p))
                        .color(if dir {
                            c.text
                        } else if active {
                            c.accent
                        } else {
                            c.muted
                        })
                        .size(13.);
                    if dir {
                        text = text.strong()
                    }
                    ui.horizontal(|ui| {
                        ui.add_space(5. + indent as f32 * 13.);
                        let (icon, _) = ui.allocate_exact_size(vec2(10., 17.), Sense::hover());
                        let m = icon.center();
                        if dir {
                            let offsets = if self.collapsed.contains(p) {
                                [vec2(-2., -4.), vec2(2., 0.), vec2(-2., 4.)]
                            } else {
                                [vec2(-4., -2.), vec2(0., 2.), vec2(4., -2.)]
                            };
                            ui.painter().add(Shape::line(
                                offsets.map(|v| m + v).to_vec(),
                                Stroke::new(1.35_f32, c.accent),
                            ));
                        } else {
                            ui.painter().circle_filled(m, 1.6, c.muted);
                        }
                        let row = ui
                            .add(
                                Button::new(text)
                                    .selected(active)
                                    .frame(false)
                                    .truncate()
                                    .sense(Sense::click_and_drag()),
                            )
                            .on_hover_text(p.display().to_string());
                        if row.drag_started() {
                            self.drag = Some(p.clone())
                        }
                        if row.contains_pointer()
                            && dir
                            && ui.input(|i| i.pointer.any_released())
                            && let Some(from) = self.drag.take()
                        {
                            drop = Some((from, p.clone()))
                        }
                        if row.clicked() {
                            picked = Some((p.clone(), dir, !row.double_clicked()))
                        }
                        row.context_menu(|ui| {
                            for cmd in ["Move", "Copy", "Trash", "Reveal"] {
                                if cmd == "Copy" && dir {
                                    continue;
                                }
                                if ui
                                    .button(if cmd == "Move" { "Rename / move" } else { cmd })
                                    .clicked()
                                {
                                    action = Some((cmd, p.clone()));
                                    ui.close();
                                }
                            }
                        });
                    });
                }
            });
        if let Some((path, dir, preview)) = picked {
            if dir {
                if !self.collapsed.remove(&path) {
                    self.collapsed.insert(path);
                }
            } else {
                self.open(path, None, false, preview)
            }
        }
        if let Some((cmd, path)) = action {
            if cmd == "Reveal" {
                self.job(false, move || match reveal(path) {
                    Ok(()) => Box::new(|_| {}),
                    Err(e) => message(e),
                });
            } else {
                self.ask(cmd);
                self.modal.subject = path;
            }
        }
        if let Some((source, dest)) = drop {
            self.ask("Move");
            self.modal.input = dest.join(short(&source)).display().to_string();
            self.modal.subject = source;
        }
        if ui.input(|i| i.pointer.any_released()) {
            self.drag = None
        }
    }
}

impl App {
    fn prompt(&mut self, ctx: &Context) {
        if self.modal.browser.is_some() {
            self.browser_view(ctx);
            return;
        }
        let mut browse = false;
        let kind = self.modal.kind.clone();
        let confirm = match kind.as_str() {
            "Workspace trust" => Some(if self.trusted {
                "Revoke trust and disconnect running workspace tools?"
            } else {
                "Allow commands, build scripts, servers and terminal programs in this folder for this session? Only approve code you trust."
            }),
            "Confirm profile import" => Some(
                "Replace local settings with this TOML file? Review it first. It can enable autosave, local history, logging and custom key bindings. Existing settings are backed up in your profile.",
            ),
            "Discard" => {
                Some("Discard unsaved changes in this tab and remove its recovery snapshot?")
            }
            "Quit" => Some(
                "Quit with unsaved changes or pending search edits? Unwritten edits may be lost.",
            ),
            "Trash" => Some("Move this item to .sigil-trash in the current project?"),
            "Overwrite" => Some(
                "Replace the existing file on disk with this buffer? External changes will be lost.",
            ),
            "Reload" => Some("Discard changes in this buffer and reload from disk?"),
            "Edit large file" => Some(
                "Load the entire file into an editable buffer? This can use several times its size in RAM.",
            ),
            _ => None,
        };
        let mut result = None;
        let mut dismiss = false;
        let mut restore = None;
        let escape = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let enter = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        let root = self.root();
        let list = matches!(kind.as_str(), "Commands" | "Quick open" | "Restore");
        let down = list && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown));
        let up = list && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp));
        Modal::new(Id::new("modal")).show(ctx,|ui|{
            ui.set_width((ctx.content_rect().width()-75.).clamp(270.,535.));
            ui.horizontal(|ui|{ui.heading(&kind);ui.with_layout(Layout::right_to_left(Align::Center),|ui|{if ui.button("Esc").clicked(){dismiss=true}})});
            if !self.modal.subject.as_os_str().is_empty(){ui.label(self.modal.subject.display().to_string());}
            if kind=="Restore"{
                if self.recovery.is_empty() {
                    ui.weak("No recovery snapshots.");
                    return
                }
                let last = self.recovery.len() - 1;
                let selected = &mut self.modal.selected;
                if down { *selected = (*selected + 1).min(last); }
                if up { *selected = selected.saturating_sub(1); }
                *selected = (*selected).min(last);
                ScrollArea::vertical().max_height(300.).show(ui, |ui| {
                    for (i, (p, source)) in self.recovery.iter().enumerate() {
                        let label = source.as_deref().map(short).unwrap_or_else(|| "Untitled".into());
                        let entry = ui.selectable_label(i == *selected, format!("{label}  ·  {}", short(p)));
                        if entry.clicked() || (i == *selected && enter && !escape) {
                            restore = Some(p.clone());
                        }
                        if i == *selected && (up || down) { entry.scroll_to_me(None); }
                        if let Some(source) = source { entry.on_hover_text(source.display().to_string()); }
                    }
                });
                return
            }
            if let Some(text)=confirm{
                ui.label(text);
                if kind=="Workspace trust"{ui.monospace(root.display().to_string());}
                ui.separator();
                if ui.add_enabled(kind!="Workspace trust"||!root.as_os_str().is_empty(),Button::new("Confirm")).clicked(){result=Some(String::new())}
                return
            }
            if matches!(kind.as_str(),"Open folder"|"Open path"|"New file"|"Move"|"Copy"|"New directory"|"Save as"|"Import settings"|"Export settings"){ui.weak(format!("Absolute path or relative to {}",if root.as_os_str().is_empty(){"launch directory".into()}else{root.display().to_string()}));}
            if matches!(kind.as_str(),"Open path"|"Open folder"|"Save as"){
                browse=ui.button("Browse…  Alt+B").clicked()||ctx.input_mut(|i|i.consume_key(Modifiers::ALT,Key::B));
            }
            if kind=="Export settings"{ui.label("Copy the saved settings TOML, including comments and folder paths, to a new file. Keep it private.");}
            if kind=="Pipe"{ui.label("Run this shell command once per selection. Review it before execution. Timeout 15 seconds.");}
            let input=ui.add(TextEdit::singleline(&mut self.modal.input).desired_width(f32::INFINITY).hint_text(if list{"Type to filter"}else{"Enter a value"}));
            if self.modal.fresh{input.request_focus();self.modal.fresh=false}
            if input.changed(){self.modal.selected=0}
            if list{
                let q=&self.modal.input;
                let mut matches:Vec<(usize,String,String)>=if kind=="Commands"{
                    self.automation.commands().filter_map(|(name,key)|fuzzy(name,q).map(|cost|(cost,name.to_string(),self.cfg.keys.get(name).map_or_else(||key.to_string(),String::clone)))).collect()
                }else{
                    self.files.iter().filter(|(_,dir)|!*dir).filter_map(|(p,_)|{let path=p.strip_prefix(&root).unwrap_or(p).to_string_lossy();fuzzy(&path,q).map(|score|(score,path.to_string(),String::new()))}).collect()
                };
                if !q.is_empty(){matches.sort_by_key(|v|v.0)}
                if down{self.modal.selected+=1}
                if up{self.modal.selected=self.modal.selected.saturating_sub(1)}
                self.modal.selected=self.modal.selected.min(matches.len().saturating_sub(1));
                if matches.is_empty(){ui.weak("No matches");}
                ScrollArea::vertical().max_height((ctx.content_rect().height()*0.52).min(340.)).show_rows(ui,24.,matches.len(),|ui,range|{
                    for i in range{
                        let (_,title,key)=&matches[i];
                        let selected=i==self.modal.selected;
                        ui.horizontal(|ui|{
                            let row=ui.add_sized([(ui.available_width()-130.).max(120.),24.],Button::selectable(selected,title).truncate());
                            if row.clicked(){result=Some(title.clone())}
                            if selected&&(down||up||input.changed()){row.scroll_to_me(None)}
                            ui.weak(key);
                        });
                    }
                });
                if down||up{let y=self.modal.selected as f32*29.;if y>300.{ctx.request_repaint()}}
                if enter&&let Some(v)=matches.get(self.modal.selected){result=Some(v.1.clone())}
            }else if ui.button(if kind=="Pipe"{"Run command"}else{"Apply"}).clicked()||enter{result=Some(self.modal.input.clone())}
        });
        if escape || dismiss {
            self.modal = Default::default();
            self.focus()
        } else if browse {
            self.browse(root)
        } else if let Some(path) = restore {
            self.modal = Default::default();
            self.recover(path)
        } else if let Some(input) = result {
            let subject = self.modal.subject.clone();
            self.submit(&kind, &input, subject, ctx)
        }
    }
    fn preferences(&mut self, ctx: &Context) {
        self.ensure_extensions();
        let mut edit = false;
        let mut view_log = false;
        let mut transfer = None;
        let mut open = true;
        let mut save = false;
        Window::new("Preferences")
            .open(&mut open)
            .collapsible(false)
            .default_width(480.)
            .default_height(570.)
            .vscroll(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Edit TOML").clicked() {
                        edit = true
                    }
                    for (label,action) in [("Import…","Import settings"),("Export…","Export settings")] {
                        if ui.button(label).clicked(){transfer=Some(action);}
                    }
                    if ui.button("Reload").clicked() {
                        self.reload_config()
                    }
                    if ui.button("Reset form").clicked() {
                        self.cfg = Settings::default();
                        self.style_dirty = true
                    }
                });
                ui.separator();
                let cfg = &mut self.cfg;
                if let Some(theme)=&cfg.profile_theme {
                    ui.weak(format!("config.lua sets {theme} for this session. Set your default below."));
                }
                ui.horizontal(|ui| {
                    for name in ["Graphite", "Paper", "Contrast"] {
                        if ui
                            .selectable_value(&mut cfg.theme, name.to_owned(), name)
                            .changed()
                        {
                            self.style_dirty = true
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Accent");
                    ui.text_edit_singleline(&mut cfg.accent);
                });
                ui.horizontal(|ui| {
                    ui.label("Typeface");
                    ui.add(TextEdit::singleline(&mut cfg.font).hint_text("System monospace"));
                });
                ui.add(Slider::new(&mut cfg.size, 9.0..=38.0).text("Size"));
                ui.add(Slider::new(&mut cfg.line_height, 1.0..=2.5).text("Line height"));
                ui.add(Slider::new(&mut cfg.tabs, 1..=16).text("Tab width"));
                ui.add(
                    Slider::new(&mut cfg.large_mib, 1..=1024).text("Read-only threshold in MiB"),
                );
                ui.horizontal(|ui| {
                    for mode in ["Standard", "Vim", "Select"] {
                        if ui
                            .selectable_value(&mut cfg.mode, mode.to_string(), mode)
                            .changed()
                        {
                            self.keys.reset(mode)
                        }
                    }
                });
                Grid::new("options").num_columns(2).show(ui, |ui| {
                    ui.checkbox(&mut cfg.wrap, "Soft wrap");
                    ui.checkbox(&mut cfg.relative, "Relative numbers");
                    ui.end_row();
                    ui.checkbox(&mut cfg.minimap, "Minimap");
                    ui.checkbox(&mut cfg.block_cursor, "Block cursor");
                    ui.end_row();
                    ui.checkbox(&mut cfg.ligatures, "Ligatures");
                    ui.checkbox(&mut cfg.use_spaces, "Indent with spaces");
                    ui.end_row();
                    ui.checkbox(&mut cfg.autosave, "Autosave active file");
                    ui.checkbox(&mut cfg.persistent_undo, "Save undo in recovery");
                    ui.end_row();
                    ui.checkbox(&mut cfg.reduce_motion, "Reduce motion");
                    ui.checkbox(&mut cfg.retain_saved_undo, "Keep undo after saving")
                        .on_hover_text("Keep previous source text locally in the undo folder. Turning this off preserves existing files.");
                    ui.end_row();
                });
                ui.collapsing("Local diagnostics", |ui|{
                    ui.add(egui::Slider::new(&mut cfg.log_days,0..=90).text("Days to keep"));
                    ui.weak("Zero turns logging off and keeps the existing log. Save preferences to apply. Only event names and timestamps are recorded. Nothing is uploaded.");
                    if self.diagnostics.error{ui.colored_label(C::RED,"Local log unavailable. Check profile permissions and log format.");}
                    view_log=ui.button("View or clear log").clicked();
                });
                ui.collapsing("Keyboard shortcuts", |ui| {
                    ui.weak("Ctrl uses Command on macOS. Empty shortcuts disable the default.");
                    for (name, default) in self.automation.commands() {
                        ui.horizontal(|ui| {
                            let mut binding = cfg
                                .keys
                                .get(name)
                                .map_or_else(|| default.to_string(), String::clone);
                            if ui
                                .add(TextEdit::singleline(&mut binding).desired_width(145.))
                                .changed()
                            {
                                cfg.keys.insert(name.to_owned(), binding.clone());
                            }
                            if valid(&binding) {
                                ui.label(name);
                            } else {
                                ui.colored_label(C::RED, "Invalid binding");
                            }
                        });
                    }
                });
                ui.separator();
                save = ui
                    .add_enabled(
                        C::from_hex(&cfg.accent).is_ok() && cfg.keys.values().all(|s| valid(s)),
                        Button::new("Save preferences"),
                    )
                    .clicked();
            });
        if let Some(action) = transfer {
            self.ask(action);
            open = false;
        }
        if view_log {
            self.view_log();
        }
        if save {
            self.persist();
            self.keys.reset(&self.cfg.mode);
            open = false
        }
        if edit {
            self.command("Edit settings TOML", ctx);
            open = false
        }
        if !open || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.diagnostics.view = None;
            self.diagnostics.confirming = false;
            self.settings = false;
            self.focus()
        }
    }
    fn help_view(&mut self, ctx: &Context) {
        self.ensure_extensions();
        Window::new("SIGIL  /  Keyboard guide").open(&mut self.help).default_height(450.).vscroll(true).show(ctx,|ui|{
            ui.label("Drop a file or directory, or enter its path. Click a gutter number to bookmark. Alt-click adds cursors. Alt-drag selects a rectangle. Ctrl+D adds the next match.");
            ui.label("Vim supports i, Esc, hjkl, v, V, dd, diw, p, u, / and :w. Select mode uses % then s for regex selections. Switch modes from the status bar.");
            ui.separator();Grid::new("bindings").striped(true).show(ui,|ui|for (name,key)in self.automation.commands(){ui.label(name);ui.monospace(self.cfg.keys.get(name).map_or(key,String::as_str));ui.end_row();});
        });
    }
}
