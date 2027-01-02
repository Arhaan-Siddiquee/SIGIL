//! Character offsets internally, UTF-16 for language servers, byte offsets on disk.
//! Blocking I/O in this crate belongs on a worker thread.
mod disk;
mod large;
mod motion;
pub use disk::{Encoding, Ending, Receipt};
pub use large::{DEFAULT_LIMIT, LargeFile, Opened, open};
pub use ropey::{Rope, RopeSlice};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, ops::Range, path::Path, sync::Arc};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    pub fn caret(pos: usize) -> Self {
        Self {
            anchor: pos,
            head: pos,
        }
    }
    pub fn start(self) -> usize {
        self.anchor.min(self.head)
    }
    pub fn end(self) -> usize {
        self.anchor.max(self.head)
    }
    pub fn is_empty(self) -> bool {
        self.head == self.anchor
    }
    pub fn range(self) -> Range<usize> {
        self.start()..self.end()
    }
    fn clamp(self, n: usize) -> Self {
        Self {
            anchor: self.anchor.min(n),
            head: self.head.min(n),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Revision {
    pub id: u64,
    pub parent: Option<u64>,
    pub label: String,
}

#[derive(Clone, Debug)]
struct Data {
    text: Rope,
    // One marker per normalized LF. Independent copy-on-write rope so mixed files
    // retain untouched lines' original terminators across every undo branch.
    breaks: Rope,
    ending: Ending,
    encoding: Encoding,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Patch {
    range: Range<usize>,
    text: String,
}

impl Data {
    fn from_raw(raw: &str, encoding: Encoding) -> Self {
        let (text, breaks, ending) = disk::normalize(raw);
        Self {
            text: Rope::from_str(&text),
            breaks: Rope::from_str(&breaks),
            encoding,
            ending,
        }
    }
    fn apply(&mut self, p: &Patch) {
        let lines = self.text.char_to_line(p.range.start)..self.text.char_to_line(p.range.end);
        if !lines.is_empty() {
            self.breaks.remove(lines.clone());
        }
        if !p.range.is_empty() {
            self.text.remove(p.range.clone());
        }
        if !p.text.is_empty() {
            let count = memchr::memchr_iter(b'\n', p.text.as_bytes()).count();
            if count > 0 {
                self.breaks
                    .insert(lines.start, &self.ending.marker().to_string().repeat(count));
            }
            self.text.insert(p.range.start, &p.text);
        }
        debug_assert_eq!(self.text.len_lines() - 1, self.breaks.len_chars());
    }
    fn all_endings(&mut self, ending: Ending) {
        self.ending = ending;
        self.breaks = Rope::from_str(
            &ending
                .marker()
                .to_string()
                .repeat(self.text.len_lines() - 1),
        );
    }
}

#[derive(Clone, Debug)]
struct Node {
    revision: Revision,
    data: Data,
    selections: Vec<Selection>,
    preferred: Option<u64>,
    // Sorted in original coordinates, replayed in reverse when restoring.
    delta: Vec<Patch>,
    reset_breaks: bool,
    weight: usize,
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    data: Data,
    id: u64,
    source: Option<disk::Source>,
    identity: Arc<()>,
}

#[derive(Debug, Clone)]
pub struct Buffer {
    /// Primary first. Use set_selections to clamp, merge and record history.
    pub selections: Vec<Selection>,
    nodes: Arc<VecDeque<Node>>,
    index: usize,
    next: u64,
    saved: Option<u64>,
    source: Option<disk::Source>,
    previous: VecDeque<Vec<Selection>>,
    capacity: usize,
    identity: Arc<()>,
}

impl Buffer {
    pub fn new(text: &str) -> Self {
        Self::initial(Data::from_raw(text, Encoding::Utf8), None)
    }
    fn initial(data: Data, source: Option<disk::Source>) -> Self {
        let selections = vec![Selection::caret(0)];
        let node = Node {
            revision: Revision {
                id: 0,
                parent: None,
                label: "Open".into(),
            },
            selections: selections.clone(),
            data,
            preferred: None,
            delta: Vec::new(),
            reset_breaks: false,
            weight: 0,
        };
        Self {
            selections,
            nodes: Arc::new(VecDeque::from([node])),
            index: 0,
            next: 1,
            saved: Some(0),
            source,
            previous: VecDeque::new(),
            capacity: 512,
            identity: Arc::new(()),
        }
    }
    fn data(&self) -> &Data {
        &self.nodes[self.index].data
    }
    pub fn rope(&self) -> &Rope {
        &self.data().text
    }
    pub fn id(&self) -> u64 {
        self.nodes[self.index].revision.id
    }
    /// Sorted pre-edit ranges and inserted scalar lengths for the direct parent.
    /// Other branches and undo invalidate tracked editor decorations.
    pub fn changes_after(
        &self,
        parent: u64,
    ) -> Option<impl Iterator<Item = (Range<usize>, usize)> + '_> {
        let node = &self.nodes[self.index];
        (node.revision.parent == Some(parent)).then(|| {
            node.delta
                .iter()
                .map(|patch| (patch.range.clone(), patch.text.chars().count()))
        })
    }
    pub fn path(&self) -> Option<&Path> {
        self.source.as_ref().map(|s| s.path.as_path())
    }
    pub fn dirty(&self) -> bool {
        self.saved != Some(self.id())
    }
    pub fn encoding(&self) -> Encoding {
        self.data().encoding
    }
    pub fn ending(&self) -> Ending {
        self.data().ending
    }
    pub fn set_ending(&mut self, ending: Ending) {
        let mut data = self.data().clone();
        data.all_endings(ending);
        self.record("Line endings", data, self.normalized(), Vec::new(), true, 0);
    }
    pub fn set_encoding(&mut self, encoding: Encoding) {
        if encoding != self.encoding() {
            let mut data = self.data().clone();
            data.encoding = encoding;
            self.record("Encoding", data, self.normalized(), Vec::new(), false, 0);
        }
    }
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            data: self.data().clone(),
            id: self.id(),
            source: self.source.clone(),
            identity: self.identity.clone(),
        }
    }
    pub fn primary(&self) -> Selection {
        self.selections
            .first()
            .copied()
            .unwrap_or_default()
            .clamp(self.rope().len_chars())
    }
    pub fn selection_texts(&self) -> Vec<String> {
        self.normalized()
            .iter()
            .map(|s| self.rope().slice(s.range()).to_string())
            .collect()
    }
    fn normalized(&self) -> Vec<Selection> {
        normalize(&self.selections, self.rope().len_chars())
    }
    pub fn set_selections(&mut self, selections: Vec<Selection>) {
        self.update_drag(selections, false);
    }
    /// Pass the return value back for subsequent moves of this pointer gesture.
    /// Only the first actual selection change creates a history entry.
    pub fn update_drag(&mut self, selections: Vec<Selection>, continued: bool) -> bool {
        let next = normalize(&selections, self.rope().len_chars());
        if continued {
            self.selections = next;
        } else if next != self.selections {
            if self.previous.len() == 64 {
                self.previous.pop_front();
            }
            self.previous
                .push_back(std::mem::replace(&mut self.selections, next));
            return true;
        }
        continued
    }
    pub fn select_all(&mut self) {
        self.set_selections(vec![Selection {
            anchor: 0,
            head: self.rope().len_chars(),
        }]);
    }
    pub fn undo_selection(&mut self) -> bool {
        if let Some(s) = self.previous.pop_back() {
            self.selections = normalize(&s, self.rope().len_chars());
            true
        } else {
            false
        }
    }
    pub fn insert(&mut self, text: &str) {
        let sels = self.normalized();
        let edits = sels.iter().map(|s| (s.range(), text.to_owned())).collect();
        self.edit("Insert", edits, true);
    }
    pub fn replace_selections(&mut self, texts: &[String]) -> bool {
        let sels = self.normalized();
        if texts.len() != sels.len() {
            return false;
        }
        let edits = sels
            .iter()
            .zip(texts)
            .map(|(s, t)| (s.range(), t.clone()))
            .collect();
        self.edit("Replace", edits, true)
    }
    /// One undo step. Reject overlapping, out-of-bounds or ambiguous edits before
    /// making any change. Ranges refer to pre-edit UTF-8 scalar indices.
    pub fn apply_edits(&mut self, edits: Vec<(Range<usize>, String)>) -> bool {
        self.edit("Edit", edits, false)
    }
    fn edit(&mut self, label: &str, edits: Vec<(Range<usize>, String)>, collapse: bool) -> bool {
        if edits.is_empty() {
            return false;
        }
        let mut indexed: Vec<_> = edits.into_iter().enumerate().collect();
        indexed.sort_by_key(|(_, (r, _))| (r.start, r.end));
        let mut delta = Vec::<Patch>::with_capacity(indexed.len());
        let mut after = vec![Selection::default(); indexed.len()];
        let mut shifts = Vec::with_capacity(indexed.len());
        let mut inserted = 0;
        let mut removed = 0;
        let mut weight = 0;
        for (i, (range, text)) in indexed {
            if range.start > range.end
                || range.end > self.rope().len_chars()
                || delta
                    .last()
                    .is_some_and(|p| p.range.end > range.start || p.range.start == range.start)
            {
                return false;
            }
            let text = if text.contains('\r') {
                disk::normalize(&text).0.into_owned()
            } else {
                text
            };
            weight += self.rope().char_to_byte(range.end) - self.rope().char_to_byte(range.start)
                + text.len();
            inserted += text.chars().count();
            let head = range.start - removed + inserted;
            after[i] = Selection::caret(head);
            removed += range.len();
            shifts.push((range.start, range.end, head));
            delta.push(Patch { range, text });
        }
        if weight == 0 {
            return false;
        }
        if !collapse {
            let project = |p: usize| {
                let i = shifts.partition_point(|s| s.0 <= p);
                if i == 0 {
                    p
                } else {
                    let (_, end, head) = shifts[i - 1];
                    head + p.saturating_sub(end)
                }
            };
            after = self
                .normalized()
                .into_iter()
                .map(|s| Selection {
                    anchor: project(s.anchor),
                    head: project(s.head),
                })
                .collect();
        }
        let mut data = self.data().clone();
        for p in delta.iter().rev() {
            data.apply(p)
        }
        let after = normalize(&after, data.text.len_chars());
        self.record(label, data, after, delta, false, weight);
        true
    }
    pub fn backspace(&mut self) {
        self.erase(true);
    }
    pub fn delete(&mut self) {
        self.erase(false);
    }
    fn erase(&mut self, back: bool) {
        let mut sels = self.normalized();
        for s in &mut sels {
            if s.is_empty() {
                s.anchor = if back {
                    self.prev_grapheme(s.head)
                } else {
                    self.next_grapheme(s.head)
                };
            }
        }
        let edits = normalize(&sels, self.rope().len_chars())
            .into_iter()
            .map(|s| (s.range(), String::new()))
            .collect();
        self.edit(if back { "Backspace" } else { "Delete" }, edits, true);
    }
    fn record(
        &mut self,
        label: &str,
        data: Data,
        after: Vec<Selection>,
        delta: Vec<Patch>,
        reset_breaks: bool,
        weight: usize,
    ) {
        let id = self.next;
        self.next += 1;
        let revision = Revision {
            id,
            parent: Some(self.id()),
            label: label.to_owned(),
        };
        let before = self.normalized();
        let nodes = Arc::make_mut(&mut self.nodes);
        nodes[self.index].preferred = Some(id);
        nodes[self.index].selections = before;
        nodes.push_back(Node {
            revision,
            data,
            selections: after.clone(),
            preferred: None,
            delta,
            reset_breaks,
            weight,
        });
        self.index = nodes.len() - 1;
        self.selections = after;
        self.previous.clear();
        self.prune();
    }
    /// The newest revision is always retained. Work to evict old branches is
    /// bounded independently of revision count by a 32 MiB changed-byte budget.
    pub fn set_history_limit(&mut self, limit: usize) {
        self.capacity = limit.clamp(1, 4096);
        self.prune();
    }
    fn prune(&mut self) {
        let nodes = Arc::make_mut(&mut self.nodes);
        let mut weight: usize = nodes.iter().map(|n| n.weight).sum();
        if nodes.len() <= self.capacity && weight <= 32 * 1024 * 1024 {
            return;
        }
        // Keep the current revision even when the history limit is reduced
        // halfway down a branch. Orphaned snapshots remain directly navigable.
        while nodes.len() > 1 && (nodes.len() > self.capacity || weight > 32 * 1024 * 1024) {
            if self.index == 0 {
                weight -= nodes.pop_back().unwrap().weight;
            } else {
                weight -= nodes.pop_front().unwrap().weight;
                self.index -= 1;
            }
        }
        let lo = nodes[0].revision.id;
        let hi = nodes.back().unwrap().revision.id;
        for n in nodes {
            if n.revision.parent.is_some_and(|id| id < lo) {
                n.revision.parent = None;
                n.delta.clear();
                n.weight = 0;
            }
            if n.preferred.is_some_and(|id| id > hi) {
                n.preferred = None;
            }
        }
    }
    pub fn history(&self) -> Vec<Revision> {
        self.nodes.iter().map(|n| n.revision.clone()).collect()
    }
    pub fn undo(&mut self) -> bool {
        self.nodes[self.index]
            .revision
            .parent
            .is_some_and(|id| self.jump_to(id))
    }
    pub fn redo(&mut self) -> bool {
        self.nodes[self.index]
            .preferred
            .is_some_and(|id| self.jump_to(id))
    }
    pub fn jump_to(&mut self, id: u64) -> bool {
        let Ok(index) = self.nodes.binary_search_by_key(&id, |n| n.revision.id) else {
            return false;
        };
        let selections = self.normalized();
        let nodes = Arc::make_mut(&mut self.nodes);
        nodes[self.index].selections = selections;
        if nodes[self.index].revision.parent == Some(id) {
            nodes[index].preferred = Some(nodes[self.index].revision.id);
        }
        self.selections = nodes[index].selections.clone();
        self.index = index;
        self.previous.clear();
        true
    }
}

impl Snapshot {
    pub fn rope(&self) -> &Rope {
        &self.data.text
    }
    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn path(&self) -> Option<&Path> {
        self.source.as_ref().map(|s| s.path.as_path())
    }
}

fn normalize(input: &[Selection], len: usize) -> Vec<Selection> {
    if input.is_empty() {
        return vec![Selection::caret(0)];
    }
    let mut sorted: Vec<_> = input.iter().map(|s| s.clamp(len)).enumerate().collect();
    sorted.sort_by_key(|(_, s)| (s.start(), s.end()));
    let mut result: Vec<(usize, Selection)> = Vec::with_capacity(sorted.len());
    for (i, s) in sorted {
        if let Some((j, p)) = result.last_mut()
            && (p.end() > s.start() || p.end() == s.start() && (p.is_empty() || s.is_empty()))
        {
            let reversed = if i < *j {
                s.head < s.anchor
            } else {
                p.head < p.anchor
            };
            let mut merged = Selection {
                anchor: p.start(),
                head: p.end().max(s.end()),
            };
            if reversed {
                std::mem::swap(&mut merged.anchor, &mut merged.head);
            }
            *p = merged;
            *j = (*j).min(i);
            continue;
        }
        result.push((i, s));
    }
    result.sort_by_key(|(i, _)| *i);
    result.into_iter().map(|(_, s)| s).collect()
}

impl Snapshot {
    /// Guard asynchronous responses against tab switches and intervening edits.
    pub fn is_current(&self, buffer: &Buffer) -> bool {
        Arc::ptr_eq(&self.identity, &buffer.identity) && self.id == buffer.id()
    }
}
