//! Snippet mirrors use the buffer's ordinary multi-cursor edits. Rebase only
//! while all changes stay in the current field on the same undo branch.
use editor_buffer::{Buffer, Selection};
use editor_language::snippets::{Stops, expand};
use egui::{Event, Key};

pub(super) struct Fields {
    groups: Stops,
    active: usize,
    revision: u64,
}

impl Fields {
    fn select(&self, b: &mut Buffer) {
        b.set_selections(
            self.groups[self.active]
                .iter()
                .map(|r| Selection {
                    anchor: r.start,
                    head: r.end,
                })
                .collect(),
        )
    }
    fn contains(&self, b: &Buffer) -> bool {
        let current = &self.groups[self.active];
        current.len() == b.selections.len()
            && b.selections
                .iter()
                .zip(current)
                .all(|(s, r)| s.start() >= r.start && s.end() <= r.end)
    }

    fn rebase(&mut self, b: &Buffer) -> bool {
        if b.id() == self.revision {
            return self.contains(b);
        }
        let Some(changes) = b.changes_after(self.revision) else {
            return false;
        };
        let ranges = &self.groups[self.active];
        let mut shifts = vec![0isize];
        for (n, (change, width)) in changes.enumerate() {
            let Some(field) = ranges.get(n) else {
                return false;
            };
            if change.start < field.start || change.end > field.end {
                return false;
            }
            shifts.push(shifts[n] + width as isize - change.len() as isize);
        }
        if shifts.len() != ranges.len() + 1 {
            return false;
        }
        let ranges = ranges.clone();
        for (idx, group) in self.groups.iter_mut().enumerate() {
            for (n, r) in group.iter_mut().enumerate() {
                if idx == self.active {
                    r.start = r.start.saturating_add_signed(shifts[n]);
                    r.end = r.end.saturating_add_signed(shifts[n + 1]);
                } else {
                    let preceding = ranges.partition_point(|f| {
                        f.end < r.start
                            || (f.end == r.start
                                && (!f.is_empty() || r.start != r.end || idx > self.active))
                    });
                    r.start = r.start.saturating_add_signed(shifts[preceding]);
                    r.end = r.end.saturating_add_signed(shifts[preceding]);
                }
            }
        }
        self.revision = b.id();
        self.contains(b)
    }
}
impl super::View {
    pub fn insert_snippet(&mut self, b: &mut Buffer, src: &str) -> Result<(), String> {
        let expansion = expand(src)?;
        if expansion
            .stops
            .iter()
            .map(Vec::len)
            .sum::<usize>()
            .saturating_mul(b.selections.len())
            > 2048
            || expansion.text.len().saturating_mul(b.selections.len()) > 4 * 1024 * 1024
        {
            return Err("Too many snippet expansions".into());
        }
        let mut fields = vec![Vec::new(); expansion.stops.len()];
        let mut positions = b.selections.clone();
        positions.sort_by_key(|s| s.start());
        let count = expansion.text.chars().count();
        let mut shift = 0isize;
        for s in positions {
            let start = s.start().saturating_add_signed(shift);
            shift += count as isize - s.range().len() as isize;
            for (group, offsets) in fields.iter_mut().zip(&expansion.stops) {
                group.extend(offsets.iter().map(|r| start + r.start..start + r.end));
            }
        }
        b.insert(&expansion.text);
        self.start_fields(b, fields);
        Ok(())
    }
    pub fn start_fields(&mut self, b: &mut Buffer, groups: Stops) {
        self.fields = None;
        if groups.is_empty()
            || groups.iter().any(Vec::is_empty)
            || groups
                .iter()
                .flatten()
                .any(|r| r.end > b.rope().len_chars())
        {
            return;
        }
        let session = Fields {
            groups,
            active: 0,
            revision: b.id(),
        };
        session.select(b);
        if session.groups.len() > 1 && session.contains(b) {
            self.fields = Some(session)
        }
        self.follow = true;
    }
    pub fn field_status(&self, b: &Buffer) -> Option<String> {
        let s = self.fields.as_ref()?;
        (s.revision == b.id() && s.contains(b)).then(|| {
            format!(
                "Field {} / {}  ·  Tab  ⇧Tab  Esc",
                s.active + 1,
                s.groups.len() - 1
            )
        })
    }
    pub(super) fn field_key(&mut self, b: &mut Buffer, event: &Event) -> bool {
        let Some(s) = self.fields.as_mut() else {
            return false;
        };
        if s.revision != b.id() || !s.contains(b) {
            self.fields = None;
            return false;
        }
        let Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } = event
        else {
            return false;
        };
        if *key == Key::Escape {
            self.fields = None;
            b.set_selections(
                b.selections
                    .iter()
                    .map(|s| Selection::caret(s.head))
                    .collect(),
            );
            return false;
        }
        if *key != Key::Tab || modifiers.command || modifiers.ctrl || modifiers.alt {
            return false;
        }
        s.active = if modifiers.shift {
            s.active.saturating_sub(1)
        } else {
            s.active + 1
        };
        s.select(b);
        if s.active + 1 == s.groups.len() {
            self.fields = None
        }
        self.follow = true;
        true
    }
    pub(super) fn after_input(&mut self, b: &Buffer) {
        if let Some(s) = self.fields.as_mut()
            && !s.rebase(b)
        {
            self.fields = None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tab(shift: bool) -> Event {
        Event::Key {
            key: Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                shift,
                ..Default::default()
            },
        }
    }
    #[test]
    fn linked_fields_survive_forward_and_backward_movement() {
        let mut view = super::super::View::default();
        let mut b = Buffer::new("");
        view.insert_snippet(&mut b, "fn ${1:name}(${2:x}) { $1($2) }$0")
            .unwrap();
        assert_eq!(b.selection_texts(), ["name", "name"]);
        b.insert("計算");
        view.after_input(&b);
        assert!(view.field_key(&mut b, &tab(false)));
        assert_eq!(b.selection_texts(), ["x", "x"]);
        b.insert("item");
        view.after_input(&b);
        assert!(view.field_key(&mut b, &tab(true)));
        assert_eq!(b.selection_texts(), ["計算", "計算"]);
        assert!(view.field_key(&mut b, &tab(false)));
        assert!(view.field_key(&mut b, &tab(false)));
        assert_eq!(b.rope(), "fn 計算(item) { 計算(item) }");
        assert_eq!(b.primary(), Selection::caret(b.rope().len_chars()));
        assert!(!view.field_key(&mut b, &tab(false)));
    }
    #[test]
    fn multi_caret_undo_invalidates_session() {
        let mut view = super::super::View::default();
        let mut b = Buffer::new("a b");
        b.set_selections(vec![Selection::caret(1), Selection::caret(3)]);
        view.insert_snippet(&mut b, "($1, $2)$0").unwrap();
        b.insert("🦀");
        view.after_input(&b);
        assert!(view.field_key(&mut b, &tab(false)));
        b.insert("y");
        view.after_input(&b);
        assert_eq!(b.rope(), "a(🦀, y) b(🦀, y)");
        b.undo();
        assert!(!view.field_key(&mut b, &tab(false)));
        assert_eq!(b.rope(), "a(🦀, ) b(🦀, )");
    }
}
