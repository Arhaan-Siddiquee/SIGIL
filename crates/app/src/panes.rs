//! Stable document IDs keep pane positions independent of the active tab.
//! Disk sessions contain paths and ratios only. No document text is duplicated.
use egui::{CursorIcon, Rect, Sense, Ui, Vec2, vec2};
use serde::{Deserialize, Serialize};

const DIVIDER: f32 = 5.0;
pub const LIMIT: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Direction {
    Right,
    Down,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Pane<T> {
    Tab(T),
    Pair {
        direction: Direction,
        ratio: f32,
        first: Box<Pane<T>>,
        second: Box<Pane<T>>,
    },
}

impl<T> Pane<T> {
    pub fn collect<'a>(&'a self, out: &mut std::collections::HashSet<&'a T>)
    where
        T: Eq + std::hash::Hash,
    {
        match self {
            Self::Tab(id) => {
                out.insert(id);
            }
            Self::Pair { first, second, .. } => {
                first.collect(out);
                second.collect(out);
            }
        }
    }
    // Missing paths and closed tabs collapse just their own branch.
    fn map<U>(&self, f: &mut impl FnMut(&T) -> Option<U>) -> Option<Pane<U>> {
        match self {
            Self::Tab(value) => f(value).map(Pane::Tab),
            Self::Pair {
                direction,
                ratio,
                first,
                second,
            } => match (first.map(f), second.map(f)) {
                (Some(a), Some(b)) => Some(Pane::Pair {
                    direction: *direction,
                    ratio: if ratio.is_finite() {
                        ratio.clamp(0.05, 0.95)
                    } else {
                        0.5
                    },
                    first: Box::new(a),
                    second: Box::new(b),
                }),
                (one, other) => one.or(other),
            },
        }
    }
}
impl Pane<u64> {
    fn visit(&self, out: &mut Vec<u64>) {
        match self {
            Self::Tab(id) => out.push(*id),
            Self::Pair { first, second, .. } => {
                first.visit(out);
                second.visit(out)
            }
        }
    }
    fn find(&mut self, id: u64) -> Option<&mut Self> {
        match self {
            Self::Tab(current) if *current == id => Some(self),
            Self::Tab(_) => None,
            Self::Pair { first, second, .. } => first.find(id).or_else(|| second.find(id)),
        }
    }
    fn minimum(&self) -> Vec2 {
        match self {
            Self::Tab(_) => vec2(164., 88.),
            Self::Pair {
                direction,
                first,
                second,
                ..
            } => {
                let (a, b) = (first.minimum(), second.minimum());
                match direction {
                    Direction::Right => vec2(a.x + DIVIDER + b.x, a.y.max(b.y)),
                    Direction::Down => vec2(a.x.max(b.x), a.y + DIVIDER + b.y),
                }
            }
        }
    }
    fn arrange(&mut self, ui: &mut Ui, rect: Rect, key: u32, out: &mut Vec<(u64, Rect)>) -> bool {
        let Self::Pair {
            direction,
            ratio,
            first,
            second,
        } = self
        else {
            if let Self::Tab(id) = self {
                out.push((*id, rect))
            }
            return false;
        };
        let axis = usize::from(*direction == Direction::Down);
        let span = rect.size()[axis] - DIVIDER;
        let min = first.minimum()[axis];
        let max = (span - second.minimum()[axis]).max(min);
        let divide = |fraction: f32| {
            let position = rect.min[axis] + (span * fraction).round().clamp(min, max);
            let (mut a, mut line, mut b) = (rect, rect, rect);
            a.max[axis] = position;
            line.min[axis] = position;
            line.max[axis] = position + DIVIDER;
            b.min[axis] = line.max[axis];
            (a, line, b)
        };
        let response = ui
            .interact(
                divide(*ratio).1,
                ui.id().with(("divider", key)),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(if axis == 0 {
                CursorIcon::ResizeHorizontal
            } else {
                CursorIcon::ResizeVertical
            })
            .on_hover_text("Drag to resize · Double-click to balance");
        if response.double_clicked() {
            *ratio = 0.5;
        } else if response.dragged()
            && let Some(at) = response.interact_pointer_pos()
        {
            *ratio = ((at[axis] - rect.min[axis] - DIVIDER * 0.5).clamp(min, max) / span)
                .clamp(0.05, 0.95);
        }
        let (a, line, b) = divide(*ratio);
        ui.painter().rect_filled(
            line,
            0.,
            if response.hovered() || response.dragged() {
                ui.visuals().selection.stroke.color
            } else {
                ui.visuals().widgets.noninteractive.bg_stroke.color
            },
        );
        let changed_a = first.arrange(ui, a, key * 2, out);
        let changed_b = second.arrange(ui, b, key * 2 + 1, out);
        changed_a || changed_b || response.drag_stopped() || response.double_clicked()
    }
}

#[derive(Default)]
pub struct Groups {
    tree: Option<Pane<u64>>,
    active: Option<u64>,
    pub changed: bool,
}

impl Groups {
    pub fn restore<T>(saved: Option<&Pane<T>>, mut lookup: impl FnMut(&T) -> Option<u64>) -> Self {
        let mut seen = Vec::new();
        let tree = saved.and_then(|root| {
            root.map(&mut |path| {
                let id = lookup(path)?;
                if seen.len() >= LIMIT || seen.contains(&id) {
                    return None;
                }
                seen.push(id);
                Some(id)
            })
        });
        Self {
            tree,
            active: seen.first().copied(),
            changed: false,
        }
    }
    pub fn snapshot<T>(&self, mut lookup: impl FnMut(u64) -> Option<T>) -> Option<Pane<T>> {
        self.tree.as_ref()?.map(&mut |id| lookup(*id))
    }
    pub fn order(&self) -> Vec<u64> {
        let mut ids = Vec::new();
        if let Some(pane) = &self.tree {
            pane.visit(&mut ids)
        }
        ids
    }
    pub fn multiple(&self) -> bool {
        matches!(self.tree, Some(Pane::Pair { .. }))
    }
    pub fn show(&mut self, id: u64) {
        if self.active == Some(id) {
            return;
        }
        if let Some(tree) = &mut self.tree
            && tree.find(id).is_none()
        {
            if let Some(active) = self.active
                && let Some(leaf) = tree.find(active)
            {
                *leaf = Pane::Tab(id);
            } else {
                *tree = Pane::Tab(id);
            }
        } else if self.tree.is_none() {
            self.tree = Some(Pane::Tab(id));
        }
        self.active = Some(id);
        self.changed = true;
    }
    pub fn split(&mut self, next: u64, direction: Direction) -> bool {
        let Some(id) = self.active else { return false };
        let ids = self.order();
        if ids.len() >= LIMIT || ids.contains(&next) {
            return false;
        }
        let Some(leaf) = self.tree.as_mut().and_then(|tree| tree.find(id)) else {
            return false;
        };
        *leaf = Pane::Pair {
            direction,
            ratio: 0.5,
            first: Box::new(Pane::Tab(id)),
            second: Box::new(Pane::Tab(next)),
        };
        self.active = Some(next);
        self.changed = true;
        true
    }
    pub fn single(&mut self) {
        self.tree = self.active.map(Pane::Tab);
        self.changed = true;
    }
    pub fn step(&self, backwards: bool) -> Option<u64> {
        let order = self.order();
        let i = order.iter().position(|id| Some(*id) == self.active)?;
        Some(order[(i + if backwards { order.len() - 1 } else { 1 }) % order.len()])
    }
    pub fn remove(&mut self, id: u64) -> Option<u64> {
        let order = self.order();
        let at = order.iter().position(|v| *v == id)?;
        self.tree = self.snapshot(|v| (v != id).then_some(v));
        self.changed = true;
        if self.active == Some(id) {
            self.active = order
                .get(at + 1)
                .or_else(|| at.checked_sub(1).and_then(|n| order.get(n)))
                .copied();
            self.active
        } else {
            None
        }
    }
    // Narrow windows temporarily show the active pane. Keep the full tree for expansion.
    pub fn arrange(&mut self, ui: &mut Ui) -> Vec<(u64, Rect)> {
        let mut out = Vec::new();
        if let Some(tree) = &mut self.tree {
            let rect = ui.available_rect_before_wrap();
            let min = tree.minimum();
            if rect.width() >= min.x && rect.height() >= min.y {
                self.changed |= tree.arrange(ui, rect, 1, &mut out);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_focus_replacement_and_close() {
        let mut g = Groups::default();
        g.show(1);
        assert!(g.split(2, Direction::Right));
        assert!(g.split(3, Direction::Down));
        assert_eq!(g.order(), vec![1, 2, 3]);
        assert_eq!(g.step(false), Some(1));
        g.show(1);
        assert_eq!(g.step(true), Some(3));
        g.show(4);
        assert_eq!(g.order(), vec![4, 2, 3]);
        assert!(!g.split(2, Direction::Down));
        assert_eq!(g.remove(2), None);
        assert_eq!(g.order(), vec![4, 3]);
        assert_eq!(g.remove(4), Some(3));
        assert!(!g.multiple());
        assert_eq!(g.remove(3), None);
        assert!(g.order().is_empty());
    }
    #[test]
    fn round_trip_drops_duplicate_and_missing_files() {
        let mut g = Groups::default();
        g.show(1);
        g.split(2, Direction::Down);
        g.split(3, Direction::Right);
        let saved = g.snapshot(|n| Some(n.to_string()));
        let encoded = serde_json::to_string(&saved).unwrap();
        let decoded: Pane<String> = serde_json::from_str(&encoded).unwrap();
        let restored = Groups::restore(Some(&decoded), |name| name.parse().ok());
        assert_eq!(restored.tree, g.tree);
        let partial = Groups::restore(Some(&decoded), |name| (name != "2").then_some(15));
        assert_eq!(partial.order(), vec![15]);
        assert!(!partial.multiple());
        assert_eq!(g.snapshot(|_| None::<String>), None);
    }
    #[test]
    fn bounded_layout_cannot_overflow_divider_keys() {
        let mut g = Groups::default();
        g.show(0);
        for i in 1..LIMIT {
            assert!(g.split(i as u64, Direction::Down))
        }
        assert!(!g.split(42, Direction::Right));
        g.single();
        assert_eq!(g.order(), vec![LIMIT as u64 - 1]);
    }
}
