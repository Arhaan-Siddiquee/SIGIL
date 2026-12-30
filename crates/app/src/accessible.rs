//! Text exposed only when an accessibility client requests the tree.
//! Selection actions use the exact run map and rope snapshot the client read.
use editor_buffer::{Buffer, Selection, Snapshot};
use egui::{Id, Pos2, Ui, UiBuilder, accesskit as ak};
use unicode_segmentation::UnicodeSegmentation;

const MAX_CHARS: usize = 32_768;
const MAX_LINES: usize = 512;

#[derive(Default)]
pub struct Access {
    published: Option<Published>,
}
struct Published {
    id: Id,
    source: Snapshot,
    runs: Vec<Run>,
}
struct Run {
    id: ak::NodeId,
    // Absolute rope scalar offsets. Includes the end boundary.
    stops: Vec<usize>,
}
impl Published {
    fn point(&self, p: ak::TextPosition) -> Option<usize> {
        self.runs
            .iter()
            .find(|r| r.id == p.node)?
            .stops
            .get(p.character_index)
            .copied()
    }
    fn position(&self, offset: usize) -> ak::TextPosition {
        let i = self
            .runs
            .partition_point(|r| r.stops[0] <= offset)
            .saturating_sub(1);
        let r = &self.runs[i];
        ak::TextPosition {
            node: r.id,
            character_index: r.stops.partition_point(|p| *p <= offset).saturating_sub(1),
        }
    }
    fn selection(&self, id: Id, b: &Buffer, sel: ak::TextSelection) -> Option<Selection> {
        if self.id != id || !self.source.is_current(b) {
            return None;
        }
        Some(Selection {
            anchor: self.point(sel.anchor)?,
            head: self.point(sel.focus)?,
        })
    }
}

fn window(b: &Buffer) -> std::ops::Range<usize> {
    let rope = b.rope();
    let head = b.primary().head;
    let line = rope.char_to_line(head);
    let first = line
        .saturating_sub(MAX_LINES / 2)
        .min(rope.len_lines().saturating_sub(MAX_LINES));
    let last = (first + MAX_LINES).min(rope.len_lines());
    let end = rope.line_to_char(last);
    let begin = rope.line_to_char(first);
    let start = head
        .saturating_sub(MAX_CHARS / 2)
        .min(end.saturating_sub(MAX_CHARS))
        .max(begin);
    start..end.min(start + MAX_CHARS)
}

struct Metrics {
    stops: Vec<usize>,
    bytes: Vec<u8>,
    words: Vec<u8>,
}
fn metrics(text: &str, start: usize) -> Metrics {
    let mut m = Metrics {
        stops: vec![start],
        bytes: vec![],
        words: vec![],
    };
    let mut last = 0;
    let mut word = 0u8;
    for g in text.graphemes(true) {
        // A length in AccessKit is one byte. A pathological combining sequence
        // longer than 255 bytes must be split at a Unicode scalar boundary.
        let mut rest = g;
        while !rest.is_empty() {
            let i = rest.floor_char_boundary(u8::MAX as usize);
            let part = &rest[..i];
            let ch = part.chars().next().unwrap();
            let class = if ch.is_whitespace() {
                0
            } else if ch == '_' || ch.is_alphanumeric() {
                1
            } else {
                2
            };
            if word == u8::MAX || (class != 0 && class != last && word > 0) {
                m.words.push(word);
                word = 0;
            }
            word += 1;
            last = class;
            m.bytes.push(part.len() as u8);
            m.stops.push(m.stops.last().unwrap() + part.chars().count());
            rest = &rest[i..];
        }
    }
    if word != 0 {
        m.words.push(word);
    }
    m
}

pub struct Geometry {
    start: usize,
    at: Pos2,
    h: f32,
    x: Vec<f32>,
}

impl Geometry {
    pub fn new(start: usize, at: Pos2, h: f32, stops: &[f32]) -> Self {
        Self {
            start,
            at,
            h,
            x: stops.to_vec(),
        }
    }
    fn apply(&self, node: &mut ak::Node, stops: &[usize]) {
        let origin = self.at;
        let offset = |pos: usize| self.x[pos.saturating_sub(self.start).min(self.x.len() - 1)];
        let pairs = stops.windows(2).map(|w| (offset(w[0]), offset(w[1])));
        let (positions, widths): (Vec<_>, Vec<_>) =
            pairs.map(|(a, b)| (a.min(b), (a - b).abs())).unzip();
        let width = self.x.iter().copied().fold(1.0, f32::max);
        node.set_bounds(ak::Rect {
            x0: origin.x as f64,
            y0: origin.y as f64,
            x1: (origin.x + width) as f64,
            y1: (origin.y + self.h) as f64,
        });
        node.set_character_positions(positions);
        node.set_character_widths(widths);
        node.set_text_direction(if self.x.first() > self.x.last() {
            ak::TextDirection::RightToLeft
        } else {
            ak::TextDirection::LeftToRight
        });
    }
}
impl Access {
    pub fn begin(&mut self, ctx: &egui::Context, id: Id, b: &mut Buffer, interact: bool) -> bool {
        if ctx.accesskit_node_builder(id, |_| ()).is_none() {
            self.published = None;
            return false;
        }
        if interact && let Some(map) = &self.published {
            ctx.input_mut(|input| {
                input.consume_accesskit_action_requests(id, |req| {
                    if let (
                        ak::Action::SetTextSelection,
                        Some(ak::ActionData::SetTextSelection(sel)),
                    ) = (req.action, &req.data)
                    {
                        if let Some(selection) = map.selection(id, b, *sel) {
                            b.set_selections(vec![selection]);
                        }
                        return true;
                    }
                    false
                })
            });
        }
        true
    }
    pub fn publish(
        &mut self,
        ui: &mut Ui,
        id: Id,
        b: &Buffer,
        editable: bool,
        visible: &[Geometry],
    ) {
        let span = window(b);
        let rope = b.rope();
        let first = rope.char_to_line(span.start);
        let last = rope.char_to_line(span.end);
        let clipped = span.start != 0 || span.end != rope.len_chars();
        let mut map = Published {
            id,
            source: b.snapshot(),
            runs: Vec::with_capacity(last - first + 1),
        };
        let mut label = String::from("Source editor");
        if let Some(name) = b.path().and_then(|p| p.file_name()) {
            label.push_str(" · ");
            label.push_str(&name.to_string_lossy());
        }
        if clipped {
            label.push_str(&format!(" · excerpt, lines {}–{}", first + 1, last + 1));
        }
        ui.ctx().accesskit_node_builder(id, |n| {
            n.set_role(ak::Role::MultilineTextInput);
            n.set_label(label);
            if !editable {
                n.set_read_only();
            }
            n.add_action(ak::Action::SetTextSelection);
            n.set_clips_children();
        });
        // An unpainted child UI supplies egui's parent relation. Hover-only
        // registrations with empty geometry leave pointer and keyboard focus alone.
        let container = ui.new_child(
            UiBuilder::new()
                .id_salt(("text-runs", id))
                .accessibility_parent(id),
        );
        for line in first..=last {
            let start = rope.line_to_char(line).max(span.start);
            let end = rope.line_to_char(line + 1).min(span.end);
            let text = rope.slice(start..end).to_string();
            let m = metrics(&text, start);
            let child = id.with(("line", line, start));
            let _ = container.interact(egui::Rect::NOTHING, child, egui::Sense::hover());
            let row = visible.iter().find(|row| {
                row.start >= start && row.start <= end && (row.start < end || start == end)
            });
            ui.ctx().accesskit_node_builder(child, |n| {
                n.set_role(ak::Role::TextRun);
                n.set_value(text);
                n.set_character_lengths(m.bytes);
                n.set_word_lengths(m.words);
                if let Some(row) = row {
                    row.apply(n, &m.stops);
                }
            });
            map.runs.push(Run {
                id: child.value().into(),
                stops: m.stops,
            });
        }
        let sel = b.primary();
        ui.ctx().accesskit_node_builder(id, |n| {
            n.set_text_selection(ak::TextSelection {
                anchor: map.position(sel.anchor),
                focus: map.position(sel.head),
            })
        });
        self.published = Some(map);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(
        ctx: &egui::Context,
        a: &mut Access,
        b: &mut Buffer,
        action: Option<ak::TextSelection>,
    ) -> Option<ak::TreeUpdate> {
        let mut input = egui::RawInput::default();
        if let Some(s) = action {
            input
                .events
                .push(egui::Event::AccessKitActionRequest(ak::ActionRequest {
                    target: a.published.as_ref().unwrap().id.value().into(),
                    action: ak::Action::SetTextSelection,
                    data: Some(ak::ActionData::SetTextSelection(s)),
                }));
        }
        ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let (_, r) =
                    ui.allocate_exact_size(egui::vec2(320., 180.), egui::Sense::click_and_drag());
                r.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Source editor")
                });
                if a.begin(ctx, r.id, b, true) {
                    a.publish(
                        ui,
                        r.id,
                        b,
                        true,
                        &[Geometry::new(0, r.rect.min, 18., &[0., 8., 16., 16., 24.])],
                    );
                }
            });
        })
        .platform_output
        .accesskit_update
    }

    #[test]
    fn tree_exposes_real_lines_and_grapheme_actions_in_both_directions() {
        let ctx = egui::Context::default();
        let mut a = Access::default();
        let text = "αe\u{301}🌿\nfoo\n";
        let mut b = Buffer::new(text);
        assert!(frame(&ctx, &mut a, &mut b, None).is_none());
        assert!(a.published.is_none());
        ctx.enable_accesskit();
        b.set_selections(vec![Selection { anchor: 7, head: 3 }]);
        let tree = frame(&ctx, &mut a, &mut b, None).unwrap();
        let map = a.published.as_ref().unwrap();
        let get = |id| &tree.nodes.iter().find(|(i, _)| *i == id).unwrap().1;
        let input = get(map.id.value().into());
        assert_eq!(input.role(), ak::Role::MultilineTextInput);
        let reader = accesskit_consumer::Tree::new(tree.clone(), true);
        let doc = reader.state().node_by_id(map.id.value().into()).unwrap();
        assert!(doc.supports_text_ranges());
        assert_eq!(doc.document_range().text(), text);
        assert_eq!(doc.text_selection().unwrap().text(), "🌿\nfo");
        let first = get(map.runs[0].id);
        assert_eq!(first.character_lengths(), &[2, 3, 4, 1]);
        assert_eq!(first.character_widths().unwrap(), &[8., 8., 8., 0.]);
        let s = input.text_selection().unwrap();
        assert_eq!(map.point(s.focus), Some(3));
        assert_eq!(s.focus.character_index, 2);
        assert_eq!(map.point(s.anchor), Some(7));
        let reversed = ak::TextSelection {
            anchor: s.focus,
            focus: s.anchor,
        };
        frame(&ctx, &mut a, &mut b, Some(reversed));
        assert_eq!(b.primary(), Selection { anchor: 3, head: 7 });
    }

    #[test]
    fn rejects_invalid_positions_replaced_tabs_and_stale_edits() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut a = Access::default();
        let mut b = Buffer::new("abcd");
        frame(&ctx, &mut a, &mut b, None);
        let map = a.published.as_ref().unwrap();
        let s = ak::TextSelection {
            anchor: map.position(1),
            focus: map.position(3),
        };
        let mut bad = s;
        bad.focus.character_index = usize::MAX;
        assert!(map.selection(map.id, &b, bad).is_none());
        bad.focus.node = 0.into();
        assert!(map.selection(map.id, &b, bad).is_none());
        let mut next = Buffer::new("abcd");
        let initial = next.primary();
        frame(&ctx, &mut a, &mut next, Some(s));
        assert_eq!(next.primary(), initial);
        next.insert("x");
        let at = next.primary();
        frame(&ctx, &mut a, &mut next, Some(s));
        assert_eq!(next.primary(), at);
    }

    #[test]
    fn bounds_excerpts_and_handles_empty_lines_and_long_combining_sequences() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut a = Access::default();
        let mut b = Buffer::new("");
        frame(&ctx, &mut a, &mut b, None);
        let map = a.published.as_ref().unwrap();
        assert_eq!(map.point(map.position(0)), Some(0));
        let text = "a".repeat(500) + &"\u{301}".repeat(512);
        let m = metrics(&text, 11);
        assert_eq!(
            m.bytes.iter().map(|&n| usize::from(n)).sum::<usize>(),
            text.len()
        );
        assert_eq!(
            m.words.iter().map(|&n| usize::from(n)).sum::<usize>(),
            m.bytes.len()
        );
        assert_eq!(*m.stops.last().unwrap(), 11 + text.chars().count());
        for text in ["x\n".repeat(50000), "x".repeat(100000)] {
            let mut b = Buffer::new(&text);
            for at in [0, 50000, 100000] {
                b.set_selections(vec![Selection {
                    anchor: at,
                    head: at,
                }]);
                assert!(window(&b).len() <= MAX_CHARS);
                frame(&ctx, &mut a, &mut b, None);
                let map = a.published.as_ref().unwrap();
                assert!(map.runs.len() <= MAX_LINES + 1);
                assert_eq!(map.point(map.position(at)), Some(at));
            }
        }
    }
}
