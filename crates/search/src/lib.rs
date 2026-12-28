//! Search results are views onto one Rope buffer per matching source. Every
//! edit (including an egui TextBuffer splice) projects directly into that rope.
//! Disk I/O and parsing are dispatched by the UI to a single bounded worker.
mod scan;
mod ui;
use editor_buffer::Buffer;
use regex::Regex;
pub use scan::{FILE_LIMIT, Mode, Options, Summary, mapped_sources, proposals, references, scan};
use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
pub use ui::Search;

#[derive(Debug, Clone)]
pub struct Hit {
    pub range: Range<usize>,
    original: Range<usize>,
    pub changed: bool,
}
#[derive(Debug, Clone)]
pub struct Source {
    original: Buffer,
    live: Buffer,
    hits: Vec<Hit>,
    regex: Option<Regex>,
}
#[derive(Clone, Debug)]
pub struct Excerpt {
    pub lines: Range<usize>,
    pub chars: Range<usize>,
    pub hits: Range<usize>,
}
impl Source {
    fn new(buffer: Buffer, ranges: Vec<Range<usize>>, regex: Option<Regex>) -> Self {
        let hits = ranges
            .into_iter()
            .map(|r| Hit {
                original: r.clone(),
                range: r,
                changed: false,
            })
            .collect();
        Self {
            original: buffer.clone(),
            live: buffer,
            hits,
            regex,
        }
    }
    pub fn path(&self) -> &Path {
        self.original.path().unwrap()
    }
    pub fn hits(&self) -> &[Hit] {
        &self.hits
    }
    pub fn live(&self) -> &Buffer {
        &self.live
    }
    pub fn original(&self) -> &Buffer {
        &self.original
    }
    pub fn dirty(&self) -> bool {
        self.live.dirty()
    }
    pub fn discard(&mut self) {
        self.live = self.original.clone();
        for h in &mut self.hits {
            h.range = h.original.clone();
            h.changed = false
        }
    }
    pub fn excerpts(&self, context: usize) -> Vec<Excerpt> {
        let text = self.live.rope();
        let mut merged: Vec<Excerpt> = Vec::new();
        for (i, h) in self.hits.iter().enumerate() {
            let start = text.char_to_line(h.range.start).saturating_sub(context);
            let end = text
                .char_to_line(h.range.end.saturating_sub(1).max(h.range.start))
                .saturating_add(context)
                .saturating_add(1)
                .min(text.len_lines());
            let chars = text.line_to_char(start)
                ..text.line_to_char(end) - usize::from(end < text.len_lines());
            if let Some(prev) = merged.last_mut()
                && start <= prev.lines.end
            {
                prev.lines.end = prev.lines.end.max(end);
                prev.chars.end = prev.chars.end.max(chars.end);
                prev.hits.end = i + 1;
            } else {
                merged.push(Excerpt {
                    lines: start..end,
                    chars,
                    hits: i..i + 1,
                });
            }
        }
        merged
    }
    pub fn edit(&mut self, range: Range<usize>, text: &str) -> Result<(), String> {
        self.splice(vec![(
            range,
            text.replace("\r\n", "\n").replace('\r', "\n"),
        )])
    }
    fn splice(&mut self, mut edits: Vec<(Range<usize>, String)>) -> Result<(), String> {
        edits.sort_by_key(|(r, _)| (r.start, r.end));
        let mut shifts = Vec::new();
        let mut removed = 0;
        let mut inserted = 0;
        let mut size = self.live.rope().len_bytes();
        for (r, s) in &edits {
            if r.start > r.end
                || r.end > self.live.rope().len_chars()
                || s.contains('\0')
                || shifts
                    .last()
                    .is_some_and(|&(start, end, _, _)| start == r.start || end > r.start)
            {
                return Err(
                    "Overlapping or invalid edits. Replace individual matches instead.".into(),
                );
            }
            let delta = s.chars().count();
            let from = r.start - removed + inserted;
            shifts.push((r.start, r.end, from, from + delta));
            removed += r.len();
            inserted += delta;
            size = size
                .saturating_sub(self.live.rope().slice(r.clone()).len_bytes())
                .saturating_add(s.len());
        }
        if size > FILE_LIMIT as usize * 2 {
            return Err("Result exceeds the 4 MiB editable excerpt budget".into());
        }
        if !self.live.apply_edits(edits) {
            return Ok(());
        }
        // Anchor start and end to opposite edges when an edit covers a hit.
        // Every untouched downstream match keeps its original source identity.
        for h in &mut self.hits {
            let a = h.range.start;
            let b = h.range.end;
            let before = shifts.partition_point(|&(_, end, _, _)| end <= a);
            let inside = shifts.partition_point(|&(start, _, _, _)| start < b);
            let project = |p: usize, right: bool| {
                let i =
                    shifts.partition_point(|&(start, _, _, _)| start < p || start == p && !right);
                if i == 0 {
                    return p;
                }
                let (start, end, left_edge, right_edge) = shifts[i - 1];
                if p >= end {
                    right_edge + p - end
                } else if right && p > start {
                    right_edge
                } else {
                    left_edge
                }
            };
            let mut x = project(a, false);
            let mut y = project(b, true);
            if before < inside {
                h.changed = true
            }
            if a == b {
                let k = shifts.partition_point(|&(start, _, _, _)| start < a);
                if let Some(&(start, _, l, r)) = shifts.get(k)
                    && start == a
                {
                    h.changed = true;
                    x = l;
                    y = r;
                } else {
                    y = x;
                }
            }
            h.range = x..y.max(x);
        }
        Ok(())
    }
    /// Replace one match or all untouched matches. Regex backreferences are
    /// expanded against the original source, before positional edits.
    pub fn replace(&mut self, which: Option<usize>, replacement: &str) -> Result<usize, String> {
        let raw = self
            .regex
            .as_ref()
            .map(|_| self.original.rope().to_string());
        let mut edits = Vec::new();
        let mut bytes = 0;
        for (i, h) in self.hits.iter().enumerate() {
            if h.changed || which.is_some_and(|which| which != i) {
                continue;
            }
            let text = if let (Some(regex), Some(raw)) = (&self.regex, &raw) {
                let at = self.original.rope().char_to_byte(h.original.start);
                let captures = regex
                    .captures_at(raw, at)
                    .ok_or("Match no longer available")?;
                let longest = captures
                    .iter()
                    .flatten()
                    .map(|m| m.len())
                    .max()
                    .unwrap_or_default();
                if replacement.matches('$').count().saturating_mul(longest) > 4 * 1024 * 1024 {
                    return Err("Expanded replacement may exceed the file budget".into());
                }
                let mut out = String::new();
                captures.expand(replacement, &mut out);
                out
            } else {
                replacement.to_owned()
            };
            bytes += text.len();
            if bytes > FILE_LIMIT as usize * 2 {
                return Err("Replacement budget exceeded".into());
            }
            edits.push((
                h.range.clone(),
                text.replace("\r\n", "\n").replace('\r', "\n"),
            ));
        }
        let n = edits.len();
        self.splice(edits)?;
        Ok(n)
    }
}

#[derive(Debug)]
pub struct Group {
    members: Vec<Buffer>,
}
#[derive(Debug)]
pub struct Failure {
    pub message: String,
    pub recovery: Option<Group>,
}
impl Group {
    pub fn paths(&self) -> Vec<PathBuf> {
        self.members
            .iter()
            .map(|b| b.path().unwrap().to_owned())
            .collect()
    }
    /// All-or-refuse preflight. After writes begin, retain failed restorations
    /// with their post-write checksums so concurrent external edits are safe.
    pub fn undo(self, dirty: &[PathBuf]) -> Result<Vec<PathBuf>, Failure> {
        let paths = self.paths();
        for b in &self.members {
            if let Err(message) = check(b, dirty) {
                return Err(Failure {
                    message,
                    recovery: Some(self),
                });
            }
        }
        match self.restore() {
            Ok(()) => Ok(paths),
            Err((message, recovery)) => Err(Failure {
                message,
                recovery: Some(recovery),
            }),
        }
    }
    fn restore(self) -> Result<(), (String, Self)> {
        let mut pending = Vec::new();
        let mut errors = Vec::new();
        for old in self.members.into_iter().rev() {
            let p = old.path().unwrap();
            if let Err(e) = check(&old, &[]).and_then(|()| {
                old.snapshot()
                    .save(p, false)
                    .map(|_| ())
                    .map_err(|e| format!("{} · {e}", p.display()))
            }) {
                errors.push(e);
                pending.push(old);
            }
        }
        if pending.is_empty() {
            Ok(())
        } else {
            Err((errors.join("\n"), Self { members: pending }))
        }
    }
}
fn check(b: &Buffer, dirty: &[PathBuf]) -> Result<(), String> {
    let path = b.path().ok_or("Unsaved source")?;
    if dirty
        .iter()
        .any(|p| p == path || p.canonicalize().is_ok_and(|p| p == path))
    {
        return Err(format!(
            "Save or close the dirty tab for {} first",
            path.display()
        ));
    }
    if !path.canonicalize().is_ok_and(|p| p == path)
        || b.changed_on_disk().map_err(|e| e.to_string())?
    {
        return Err(format!(
            "Stale file {}. Search again after reviewing it.",
            path.display()
        ));
    }
    Ok(())
}
/// Preflight every target, recheck at publication, and roll back earlier
/// writes if a later one fails. Recovery remains retryable on a second failure.
pub fn commit(files: &[Source], dirty: &[PathBuf]) -> Result<Group, Failure> {
    let mut done = Group {
        members: Vec::new(),
    };
    let mut unique = std::collections::HashSet::new();
    for file in files.iter().filter(|s| s.dirty()) {
        if !unique.insert(file.path()) {
            return Err(Failure {
                message: "Duplicate source file".into(),
                recovery: None,
            });
        }
        check(file.live(), dirty).map_err(|message| Failure {
            message,
            recovery: None,
        })?;
    }
    for file in files.iter().filter(|s| s.dirty()) {
        match file.live.snapshot().save(file.path(), false) {
            Ok(receipt) => {
                let mut restore = file.original.clone();
                restore.mark_saved(receipt);
                done.members.push(restore);
            }
            Err(e) => {
                let mut message = format!("{} · {e}", file.path().display());
                let recovery = done.restore().err().map(|(e, group)| {
                    message.push_str(&format!("\nRecovery pending · {e}"));
                    group
                });
                return Err(Failure { message, recovery });
            }
        }
    }
    Ok(done)
}
