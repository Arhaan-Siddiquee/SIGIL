//! The active end of a visual selection cannot be reconstructed from a
//! normalized, half-open selection (especially across short or tabbed lines).
use super::{Buffer, Mode, Sel, bounds, line};
use editor_buffer::Snapshot;

pub(super) struct Visual {
    source: Snapshot,
    corners: Vec<Sel>,
    shown: Vec<Sel>,
}

pub(super) fn is_visual(mode: Mode) -> bool {
    matches!(mode, Mode::Visual | Mode::Line | Mode::Block)
}

fn inclusive(b: &Buffer, s: Sel) -> Sel {
    let end = s.end();
    let after = if end == bounds(b, end).1 {
        end
    } else {
        b.next_grapheme(end)
    };
    if s.head < s.anchor {
        Sel {
            anchor: after,
            head: s.head,
        }
    } else {
        Sel {
            anchor: s.anchor,
            head: after,
        }
    }
}

impl Visual {
    pub fn corners(&self, b: &Buffer) -> Option<Vec<Sel>> {
        (self.source.is_current(b) && self.shown == b.selections).then(|| self.corners.clone())
    }
    pub fn show(b: &mut Buffer, mode: Mode, corners: Vec<Sel>, tabs: usize) -> Self {
        match mode {
            Mode::Line => b.set_selections(
                corners
                    .iter()
                    .map(|s| {
                        let mut out = line(b, *s);
                        if s.head < s.anchor {
                            std::mem::swap(&mut out.anchor, &mut out.head);
                        }
                        out
                    })
                    .collect(),
            ),
            Mode::Block => {
                let s = corners[0];
                let (a, x) = b.visual_position(s.anchor, tabs);
                let (z, y) = b.visual_position(s.head, tabs);
                let col = |pos| {
                    let (row, col) = b.visual_position(pos, tabs);
                    let (next, after) = b.visual_position(b.next_grapheme(pos), tabs);
                    if next == row {
                        after.max(col + 1)
                    } else {
                        col + 1
                    }
                };
                let (left, right) = if x <= y {
                    (x, col(s.head))
                } else {
                    (col(s.anchor), y)
                };
                b.select_rectangle(a, left, z, right, tabs)
            }
            _ => b.set_selections(corners.iter().map(|s| inclusive(b, *s)).collect()),
        }
        Self {
            source: b.snapshot(),
            corners,
            shown: b.selections.clone(),
        }
    }
}
