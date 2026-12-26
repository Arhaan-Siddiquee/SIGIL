use ropey::Rope;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use url::Url;

pub(crate) const MAX_SOURCE: usize = 2 * 1024 * 1024;

#[derive(Clone)]
pub(crate) struct Doc {
    pub path: PathBuf,
    pub revision: u64,
    pub text: Rope,
    pub cursor: usize,
    pub anchor: usize,
}

impl Doc {
    pub fn current(&self, other: &Self) -> bool {
        self.revision == other.revision
            && self.path == other.path
            && self.text.is_instance(&other.text)
    }
    pub fn position(&self, offset: usize) -> Value {
        let pos = offset.min(self.text.len_chars());
        let line = self.text.char_to_line(pos);
        let col = self.text.char_to_utf16_cu(pos)
            - self.text.char_to_utf16_cu(self.text.line_to_char(line));
        json!({"line":line,"character":col})
    }
    pub fn offset(&self, pos: &Value) -> Option<usize> {
        let line = pos.get("line")?.as_u64()? as usize;
        let col = pos.get("character")?.as_u64()? as usize;
        let start = self.text.try_line_to_char(line).ok()?;
        let index = self.text.char_to_utf16_cu(start).checked_add(col)?;
        let ch = self.text.try_utf16_cu_to_char(index).ok()?;
        if self.text.char_to_line(ch) != line || self.text.char_to_utf16_cu(ch) != index {
            return None;
        }
        Some(ch)
    }
    pub fn range(&self) -> Value {
        json!({"start":self.position(self.cursor.min(self.anchor)),"end":self.position(self.cursor.max(self.anchor))})
    }
    pub fn apply_edits(&self, edits: &[Value]) -> Result<String, String> {
        let mut changes = Vec::with_capacity(edits.len().min(8192));
        if edits.len() > 16384 {
            return Err("Too many edits in response".into());
        }
        for item in edits {
            let range = item
                .get("range")
                .or_else(|| item.get("replace"))
                .ok_or("Missing edit range")?;
            let a = self
                .offset(&range["start"])
                .ok_or("Invalid UTF-16 edit start")?;
            let b = self
                .offset(&range["end"])
                .ok_or("Invalid UTF-16 edit end")?;
            let new = item["newText"].as_str().ok_or("Missing edit text")?;
            if a > b {
                return Err("Reversed edit".into());
            }
            changes.push((a, b, new));
        }
        changes.sort_by_key(|&(a, b, _)| (a, b));
        let mut result = self.text.clone();
        let mut last = result.len_chars();
        for (a, b, new) in changes.into_iter().rev() {
            if b > last {
                return Err("Overlapping server edits".into());
            }
            result.remove(a..b);
            result.insert(a, new);
            last = a;
        }
        if result.len_bytes() > MAX_SOURCE * 2 {
            return Err("Proposed edit too large".into());
        }
        Ok(result.to_string())
    }
}

pub(crate) fn uri(path: &Path) -> Result<String, String> {
    Url::from_file_path(path)
        .map(|u| u.to_string())
        .map_err(|_| "An absolute local file is required".to_string())
}

pub(crate) fn file_uri(value: &Value) -> Option<PathBuf> {
    let url = Url::parse(value.as_str()?).ok()?;
    if url.scheme() != "file" || url.host().is_some() {
        return None;
    }
    url.to_file_path().ok()
}

/// A single contiguous difference is always valid, even when edits were coalesced.
/// Boundaries are Unicode scalar positions. Tree-sitter and LSP translate independently.
pub(crate) fn delta(old: &str, new: &str) -> (usize, usize, usize) {
    let mut start = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(x, y)| x == y)
        .count();
    while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
        start -= 1;
    }
    let mut tail = old[start..]
        .bytes()
        .rev()
        .zip(new[start..].bytes().rev())
        .take_while(|(x, y)| x == y)
        .count();
    while !old.is_char_boundary(old.len() - tail) || !new.is_char_boundary(new.len() - tail) {
        tail -= 1;
    }
    (start, old.len() - tail, new.len() - tail)
}

pub(crate) fn change(old: &Doc, new: &Doc, incremental: bool) -> Value {
    let next = new.text.to_string();
    if !incremental {
        return json!({"text":next});
    }
    let prev = old.text.to_string();
    let (a, b, c) = delta(&prev, &next);
    let p = |b| old.position(old.text.byte_to_char(b));
    json!({"range":{"start":p(a),"end":p(b)},"text":&next[a..c]})
}

#[cfg(test)]
pub(crate) fn fixture(src: &str) -> Doc {
    Doc {
        path: "src/main.rs".into(),
        revision: 1,
        text: Rope::from_str(src),
        cursor: 0,
        anchor: 0,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn surrogate_boundaries_and_overlap() {
        let d = fixture("💻abc\nétude");
        assert_eq!(d.position(2), json!({"line":0,"character":3}));
        assert_eq!(d.offset(&json!({"line":0,"character":1})), None);
        assert_eq!(d.offset(&json!({"line":0,"character":6})), None);
        let a = json!({"range":{"start":d.position(1),"end":d.position(2)},"newText":"💜"});
        assert_eq!(
            d.apply_edits(std::slice::from_ref(&a)).unwrap(),
            "💻💜bc\nétude"
        );
        assert!(d.apply_edits(&[a.clone(), a]).is_err());
    }
    #[test]
    fn edits_preserve_code_points() {
        for a in ["", "😀🫠", "💛", "\nx\n", "é", "҈"] {
            for b in ["", "🧑‍💻", "💜", "\nx\n\n", "è", "é\n"] {
                let d = fixture(a);
                let mut edit = change(&d, &fixture(b), true);
                edit["newText"] = edit["text"].take();
                assert_eq!(d.apply_edits(&[edit]).unwrap(), b);
            }
        }
    }
}
