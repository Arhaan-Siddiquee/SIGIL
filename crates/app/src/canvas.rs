//! Only visible rows are shaped. Texture keys include syntax, DPI and theme.
mod fields;
use crate::{
    config::{Colors, Settings, hex},
    keys::{self, Keys, Mode},
};
use cosmic_text as ct;
use editor_buffer::{Buffer, Selection};
use editor_language::{Kind, Language, Span};
use egui::{self, Color32 as C, *};
use std::{
    collections::{BTreeSet, HashMap},
    hash::{Hash, Hasher},
};

fn tint(k: Kind, c: Colors) -> C {
    let col = |dark, light| if c.light { hex(light) } else { hex(dark) };
    match k {
        Kind::Keyword => col(0xc7a9ff, 0x7642ac),
        Kind::Number | Kind::Constant => col(0xffb688, 0x9d4e22),
        Kind::Type | Kind::Tag => col(0x80d8fa, 0x005d86),
        Kind::Function => col(0x95baff, 0x2952ac),
        Kind::Comment => col(0x8593a4, 0x637363),
        Kind::String => c.accent,
        Kind::Property => col(0xf9d796, 0x99470e),
        _ => c.text,
    }
}
struct Row {
    tex: TextureHandle,
    x: Vec<f32>,
    size: Vec2,
}
impl Row {
    fn x(&self, n: usize) -> f32 {
        self.x[n.min(self.x.len() - 1)]
    }
    fn nearest(&self, x: f32) -> usize {
        self.x
            .iter()
            .enumerate()
            .min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs()))
            .map_or(0, |v| v.0)
    }
}
pub struct Renderer {
    fonts: ct::FontSystem,
    cache: ct::SwashCache,
    rows: HashMap<u64, Row>,
    pixels: usize,
}
impl Renderer {
    pub fn new(fonts: ct::FontSystem) -> Self {
        Self {
            fonts,
            cache: ct::SwashCache::new(),
            rows: HashMap::new(),
            pixels: 0,
        }
    }
    fn row(
        &mut self,
        ctx: &Context,
        text: &str,
        spans: &[Span],
        offset: usize,
        cfg: &Settings,
    ) -> &Row {
        let c = cfg.colors();
        let scale = ctx.pixels_per_point();
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        (
            text,
            &cfg.font,
            cfg.ligatures,
            cfg.tabs,
            cfg.size.to_bits(),
            cfg.line_height.to_bits(),
            scale.to_bits(),
            c.text,
            c.accent,
            offset,
        )
            .hash(&mut hash);
        for s in spans {
            (s.start, s.end, s.kind as u8).hash(&mut hash)
        }
        let k = hash.finish();
        if self.rows.len() > 512 || self.pixels > 4_000_000 {
            self.rows.clear();
            self.pixels = 0;
        }
        if self.cache.image_cache.len() > 8192 {
            self.cache = ct::SwashCache::new()
        }
        self.rows.entry(k).or_insert_with(|| {
            let height = (cfg.size * cfg.line_height * scale).round();
            let mut layout =
                ct::Buffer::new(&mut self.fonts, ct::Metrics::new(cfg.size * scale, height));
            layout.set_wrap(&mut self.fonts, ct::Wrap::None);
            layout.set_tab_width(&mut self.fonts, cfg.tabs as u16);
            let mut features = ct::FontFeatures::new();
            if !cfg.ligatures {
                features
                    .disable(ct::FeatureTag::STANDARD_LIGATURES)
                    .disable(ct::FeatureTag::CONTEXTUAL_ALTERNATES);
            }
            let attr = ct::Attrs::new()
                .family(if cfg.font.is_empty() {
                    ct::Family::Monospace
                } else {
                    ct::Family::Name(&cfg.font)
                })
                .font_features(features);
            let color = |s: C| ct::Color::rgb(s.r(), s.g(), s.b());
            let mut parts = Vec::new();
            let mut prev = 0;
            let mut indices: Vec<_> = text.char_indices().map(|v| v.0).collect();
            indices.push(text.len());
            let len = indices.len() - 1;
            for s in spans {
                let start = s.start.saturating_sub(offset).clamp(prev, len);
                let end = s.end.saturating_sub(offset).min(len);
                if start >= end {
                    continue;
                }
                if start > prev {
                    parts.push((&text[indices[prev]..indices[start]], attr.clone()))
                }
                parts.push((
                    &text[indices[start]..indices[end]],
                    attr.clone().color(color(tint(s.kind, c))),
                ));
                prev = end;
            }
            if prev < len || parts.is_empty() {
                parts.push((&text[indices[prev]..], attr.clone()))
            }
            layout.set_rich_text(&mut self.fonts, parts, &attr, ct::Shaping::Advanced, None);
            layout.shape_until_scroll(&mut self.fonts, false);
            let mut stops = vec![0.; len + 1];
            let mut w = 1;
            for run in layout.layout_runs() {
                w = w.max(run.line_w.ceil() as usize + 4);
                for g in run.glyphs {
                    let a = indices.partition_point(|i| *i < g.start).min(len);
                    let z = indices.partition_point(|i| *i < g.end).min(len);
                    if z <= a {
                        continue;
                    }
                    for (i, x) in stops[a..=z].iter_mut().enumerate() {
                        let f = i as f32 / (z - a) as f32;
                        *x = (g.x + g.w * if g.level.is_rtl() { 1. - f } else { f }) / scale;
                    }
                }
            }
            let h = height as usize + 2;
            w = w.min(ctx.input(|i| i.max_texture_side));
            self.pixels += w * h;
            let mut image = ColorImage::filled([w, h], C::TRANSPARENT);
            layout.draw(
                &mut self.fonts,
                &mut self.cache,
                color(c.text),
                |x, y, _, _, v| {
                    if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                        let [r, g, b, a] = v.as_rgba();
                        image.pixels[y as usize * w + x as usize] =
                            C::from_rgba_unmultiplied(r, g, b, a);
                    }
                },
            );
            Row {
                tex: ctx.load_texture("code", image, TextureOptions::NEAREST),
                x: stops,
                size: vec2(w as f32, h as f32) / scale,
            }
        })
    }
}
#[derive(Default)]
pub struct View {
    fields: Option<fields::Fields>,
    access: crate::accessible::Access,
    pub top: usize,
    pub horizontal: usize,
    scroll: f32,
    anchor: Option<usize>,
    drag_recorded: bool,
    pub follow: bool,
    pub folds: std::collections::BTreeMap<usize, usize>,
    pub marks: BTreeSet<usize>,
    pub focus: bool,
}
impl View {
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        b: &mut Buffer,
        renderer: &mut Renderer,
        lang: Option<&Language>,
        cfg: &Settings,
        keys: &mut Keys,
        editable: bool,
        interact: bool,
    ) -> bool {
        let c = cfg.colors();
        let ctx = ui.ctx().clone();
        let (area, response) = ui.allocate_exact_size(
            ui.available_size().max(vec2(1., 1.)),
            Sense::click_and_drag(),
        );
        let response = response.on_hover_cursor(CursorIcon::Text);
        response.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Source editor"));
        let before_access = b.primary();
        let accessible = self.access.begin(&ctx, response.id, b, interact);
        let selected = before_access != b.primary();
        self.follow |= selected;
        let mut geometry = Vec::new();
        if selected || response.clicked() || response.drag_started() {
            self.fields = None;
        }
        let active = selected || response.clicked() || response.drag_started();
        if active || (self.focus && interact) {
            response.request_focus();
            self.focus = false
        }
        let focus = response.has_focus() && interact;
        if focus {
            ctx.memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                )
            });
            let before = (b.id(), b.primary());
            let events = ctx.input(|i| i.events.clone());
            for e in events {
                if editable
                    || matches!(
                        e,
                        Event::Copy
                            | Event::Key {
                                key: Key::ArrowDown
                                    | Key::ArrowUp
                                    | Key::ArrowLeft
                                    | Key::ArrowRight
                                    | Key::Home
                                    | Key::End
                                    | Key::PageDown
                                    | Key::PageUp
                                    | Key::A,
                                ..
                            }
                    )
                {
                    if editable && self.field_key(b, &e) {
                        continue;
                    }
                    keys.input(b, e, cfg, &ctx);
                    self.after_input(b);
                }
            }
            if before.0 != b.id() {
                self.folds.clear()
            }
            self.follow |= before != (b.id(), b.primary());
        }
        let p = ui.painter_at(area);
        p.rect_filled(area, 0., c.bg);
        let scale = ctx.pixels_per_point();
        let h = (cfg.size * cfg.line_height * scale).round() / scale;
        let cw = cfg.size * 0.603;
        let total = b.rope().len_lines();
        let gutter = (total.to_string().len() as f32 * cw + 40.).max(67.);
        let w = if cfg.minimap { 66. } else { 12. };
        let available = (area.width() - gutter - w).max(10.);
        let columns = (available / cw).max(1.) as usize;
        let count = ((area.height() - 8.) / h).max(1.) as usize;
        let head = b.primary().head;
        let current = b.rope().char_to_line(head);
        let col = head - b.rope().line_to_char(current);
        if self.follow {
            self.folds.retain(|&a, z| !(a < current && current <= *z));
            if current < self.top {
                self.top = current
            }
            if current >= self.top + count {
                self.top = (current + 1).saturating_sub(count)
            }
            if col < self.horizontal {
                self.horizontal = col
            }
            if col >= self.horizontal + columns {
                self.horizontal = (col + 3).saturating_sub(columns)
            }
            self.follow = false;
        }
        if response.hovered() {
            let delta = ctx.input(|i| i.smooth_scroll_delta);
            self.scroll -= delta.y;
            let lines = (self.scroll / h).trunc() as isize;
            self.scroll -= lines as f32 * h;
            self.top = self.top.saturating_add_signed(lines);
            self.horizontal = self
                .horizontal
                .saturating_add_signed((-delta.x / cw) as isize);
        }
        if cfg.wrap {
            self.horizontal = 0
        }
        self.top = self.top.min(total - 1);
        let map = Rect::from_min_max(pos2(area.right() - w, area.top()), area.max);
        let pointer = response.interact_pointer_pos();
        if let Some(pos) = pointer.filter(|pos| map.contains(*pos)) {
            self.top = (((pos.y - map.top()) / map.height() * total as f32) as usize)
                .saturating_sub(count / 2)
                .min(total - 1);
        }
        if cfg.minimap {
            p.rect_filled(map, 0., c.pane);
            let steps = (map.height() as usize / 3).max(1).min(total);
            for i in 0..steps {
                let n = i * total / steps;
                let len = b.rope().line(n).len_chars().min(100);
                let at = pos2(
                    map.left() + 4.,
                    map.top() + i as f32 / steps as f32 * map.height(),
                );
                p.line_segment(
                    [at, at + vec2(len as f32 * 0.52, 0.)],
                    Stroke::new(1.0_f32, c.muted.gamma_multiply(0.35)),
                );
            }
        }
        let f = map.height() / total as f32;
        let thumb = Rect::from_min_size(
            pos2(map.left() + 2., map.top() + self.top as f32 * f),
            vec2(w - 4., (count as f32 * f).max(12.)),
        )
        .intersect(map);
        p.rect_filled(thumb, 3., c.muted.gamma_multiply(0.28));
        let x0 = area.left() + gutter;
        let mut y = area.top() + 5.;
        let mut n = self.top;
        let mut click = None;
        let mut selections = b.selections.clone();
        selections.sort_unstable_by_key(|s| s.start());
        while n < total && y < area.bottom() {
            if let Some((&start, &z)) = self.folds.range(..n).next_back()
                && start < n
                && z >= n
            {
                n = z + 1;
                continue;
            }
            let start = b.rope().line_to_char(n);
            let r = b.rope().line(n);
            let len =
                r.len_chars() - usize::from(r.len_chars() > 0 && r.char(r.len_chars() - 1) == '\n');
            let base = start + self.horizontal.min(len);
            let segments = if cfg.wrap && len < 16384 {
                b.wrap_line(n, columns, cfg.tabs)
            } else {
                std::iter::once(base..(base + columns.min(1000) + 80).min(start + len)).collect()
            };
            let segments = if segments.is_empty() {
                std::iter::once(start..start).collect()
            } else {
                segments
            };
            let cut = if cfg.wrap && n == current && n == self.top {
                segments
                    .partition_point(|r| r.end < head)
                    .saturating_sub(count - 1)
            } else {
                0
            };
            for (i, range) in segments.into_iter().enumerate().skip(cut) {
                if y >= area.bottom() {
                    break;
                }
                if n == current {
                    p.rect_filled(
                        Rect::from_min_size(pos2(area.left(), y), vec2(area.width() - w, h)),
                        0.,
                        c.soft,
                    );
                }
                if i == 0 {
                    let number = if cfg.relative && n != current {
                        n.abs_diff(current)
                    } else {
                        n + 1
                    };
                    p.text(
                        pos2(x0 - 26., y + h / 2.),
                        Align2::RIGHT_CENTER,
                        number,
                        FontId::monospace(cfg.size * 0.84),
                        if current == n { c.accent } else { c.muted },
                    );
                    if self.marks.contains(&n) {
                        p.circle_filled(pos2(area.left() + 7., y + h / 2.), 3.5, c.accent);
                    }
                    if lang.and_then(|l| l.fold_end(n)).is_some() {
                        p.text(
                            pos2(x0 - 12., y + h / 2.),
                            Align2::CENTER_CENTER,
                            if self.folds.contains_key(&n) {
                                "+"
                            } else {
                                "−"
                            },
                            FontId::monospace(14.),
                            c.muted,
                        );
                    }
                }
                let text = b.rope().slice(range.clone()).to_string();
                let row = renderer.row(
                    &ctx,
                    &text,
                    lang.map(|l| l.spans(n)).unwrap_or(&[]),
                    range.start - start,
                    cfg,
                );
                let at = pos2(x0, y);
                if accessible {
                    geometry.push(crate::accessible::Geometry::new(range.start, at, h, &row.x));
                }
                let tp = p.with_clip_rect(
                    Rect::from_min_max(at, pos2(map.left(), y + h)).intersect(area),
                );
                let left = selections.partition_point(|s| s.end() < range.start);
                for s in selections[left..]
                    .iter()
                    .take_while(|s| s.start() <= range.end)
                {
                    let x = |pos: usize| x0 + row.x(pos.saturating_sub(range.start));
                    if !s.is_empty() {
                        let a = x(s.start());
                        let z = x(s.end()) + if s.end() > range.end { cw / 2. } else { 0. };
                        tp.rect_filled(
                            Rect::from_two_pos(pos2(a, y), pos2(z, y + h)),
                            1.,
                            c.accent.gamma_multiply(0.26),
                        );
                    }
                    if focus && s.head >= range.start && s.head <= range.end {
                        let block =
                            cfg.block_cursor || matches!(keys.mode, Mode::Normal | Mode::Replace);
                        let caret = Rect::from_min_size(
                            pos2(x(s.head), y + 1.),
                            vec2(if block { cw } else { 1.7 }, h - 2.),
                        );
                        tp.rect_filled(
                            caret,
                            0.,
                            if block {
                                c.accent.gamma_multiply(0.5)
                            } else {
                                c.accent
                            },
                        );
                        if s.head == head {
                            ctx.output_mut(|o| {
                                o.ime = Some(egui::output::IMEOutput {
                                    rect: area,
                                    cursor_rect: caret,
                                })
                            });
                            if !keys.ime.is_empty() {
                                tp.text(
                                    caret.left_top(),
                                    Align2::LEFT_TOP,
                                    &keys.ime,
                                    FontId::monospace(cfg.size),
                                    c.accent,
                                );
                            }
                        }
                    }
                }
                tp.image(
                    row.tex.id(),
                    Rect::from_min_size(at, row.size),
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    C::WHITE,
                );
                if let Some(pos) = pointer
                    && pos.y >= y
                    && pos.y < y + h
                    && pos.x < map.left()
                {
                    let off = range.start + row.nearest(pos.x - x0);
                    let off = if off < b.rope().len_chars() {
                        b.prev_grapheme(b.next_grapheme(off))
                    } else {
                        off
                    };
                    if pos.x < x0 && response.clicked() {
                        if pos.x > x0 - 20.
                            && let Some(z) = lang.and_then(|l| l.fold_end(n))
                        {
                            if self.folds.remove(&n).is_none() {
                                self.folds.insert(n, z);
                            }
                        } else if !self.marks.remove(&n) {
                            self.marks.insert(n);
                        }
                    } else if pos.x >= x0 {
                        click = Some(off)
                    }
                }
                y += h;
            }
            n += 1;
        }
        if !response.dragged() || response.drag_started() {
            self.drag_recorded = false;
        }
        if let Some(pos) = click {
            let m = ctx.input(|i| i.modifiers);
            if self.anchor.is_none() {
                self.anchor = Some(if m.shift { b.primary().anchor } else { pos });
            }
            let a = self.anchor.unwrap_or(pos);
            if response.double_clicked() {
                b.set_selections(vec![keys::word(b, pos)]);
            } else if response.dragged() && m.alt {
                let (i, start) = b.visual_position(a, cfg.tabs);
                let (j, end) = b.visual_position(pos, cfg.tabs);
                let block = b.rectangle(i, start, j, end, cfg.tabs);
                self.drag_recorded = b.update_drag(block, self.drag_recorded);
            } else if response.clicked() || response.dragged() {
                let mut ss = if m.alt {
                    b.selections.clone()
                } else {
                    Vec::new()
                };
                ss.push(Selection {
                    anchor: a,
                    head: pos,
                });
                self.drag_recorded = b.update_drag(ss, self.drag_recorded);
            }
        }
        if !ctx.input(|i| i.pointer.primary_down()) {
            self.anchor = None
        }
        response.context_menu(|ui| {
            if ui.button("Copy").clicked() {
                ctx.copy_text(b.selection_texts().join("\n"));
                ui.close()
            }
            if ui.button("Select all").clicked() {
                b.select_all();
                ui.close()
            }
            if editable {
                if ui.button("Duplicate lines").clicked() {
                    b.duplicate_lines();
                    ui.close()
                }
                if ui.button("Undo").clicked() {
                    b.undo();
                    ui.close()
                }
            }
        });
        if accessible {
            self.access.publish(ui, response.id, b, editable, &geometry);
        }
        active
    }
}
