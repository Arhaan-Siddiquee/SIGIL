use super::*;
use unicode_segmentation::{GraphemeCursor, GraphemeIncomplete, UnicodeSegmentation};
use unicode_width::UnicodeWidthStr;

fn step(text: &Rope, pos: usize, forward: bool) -> usize {
    let pos = pos.min(text.len_chars());
    if (forward && pos == text.len_chars()) || (!forward && pos == 0) {
        return pos;
    }
    let byte = text.char_to_byte(pos);
    let mut cursor = GraphemeCursor::new(byte, text.len_bytes(), true);
    let (mut chunk, mut start, ..) = text.chunk_at_byte(if forward { byte } else { byte - 1 });
    loop {
        let r = if forward {
            cursor.next_boundary(chunk, start)
        } else {
            cursor.prev_boundary(chunk, start)
        };
        match r {
            Ok(Some(end)) => return text.byte_to_char(end),
            Ok(None) => return if forward { text.len_chars() } else { 0 },
            Err(GraphemeIncomplete::PrevChunk) if start > 0 => {
                (chunk, start, ..) = text.chunk_at_byte(start - 1)
            }
            Err(GraphemeIncomplete::NextChunk) if start + chunk.len() < text.len_bytes() => {
                (chunk, start, ..) = text.chunk_at_byte(start + chunk.len())
            }
            Err(GraphemeIncomplete::PreContext(n)) if n > 0 => {
                let (pre, from, ..) = text.chunk_at_byte(n - 1);
                cursor.provide_context(&pre[..n - from], from);
            }
            // Never slice a code point if an upstream cursor rejects a chunk.
            Err(_) => return pos,
        }
    }
}

fn category(ch: char) -> u8 {
    if ch.is_whitespace() {
        0
    } else if ch == '_' || ch.is_alphanumeric() {
        1
    } else {
        2
    }
}

fn utf16(text: &Rope, pos: usize) -> (usize, usize) {
    let pos = pos.min(text.len_chars());
    let line = text.char_to_line(pos);
    (
        line,
        text.char_to_utf16_cu(pos) - text.char_to_utf16_cu(text.line_to_char(line)),
    )
}
fn offset(text: &Rope, line: usize, column: usize) -> Option<usize> {
    let row = text.get_line(line)?;
    let col = row.try_utf16_cu_to_char(column).ok()?;
    // Reject both halves of an invalid offset, including the position just
    // past a line ending (which must be expressed as next line, column 0).
    if row.char_to_utf16_cu(col) != column
        || (line + 1 < text.len_lines() && col == row.len_chars())
    {
        return None;
    }
    Some(text.line_to_char(line) + col)
}

fn width(g: &str, col: usize, tab: usize) -> usize {
    if g == "\t" {
        tab - col % tab
    } else {
        g.width()
    }
}

impl Snapshot {
    pub fn to_utf16(&self, pos: usize) -> (usize, usize) {
        utf16(self.rope(), pos)
    }
    pub fn from_utf16(&self, line: usize, column: usize) -> Option<usize> {
        offset(self.rope(), line, column)
    }
}

impl Buffer {
    pub fn to_utf16(&self, pos: usize) -> (usize, usize) {
        utf16(self.rope(), pos)
    }
    pub fn from_utf16(&self, line: usize, column: usize) -> Option<usize> {
        offset(self.rope(), line, column)
    }
    pub fn prev_grapheme(&self, pos: usize) -> usize {
        step(self.rope(), pos, false)
    }
    pub fn next_grapheme(&self, pos: usize) -> usize {
        step(self.rope(), pos, true)
    }
    pub fn prev_word(&self, pos: usize) -> usize {
        let mut pos = pos.min(self.rope().len_chars());
        let mut group = 0;
        while pos > 0 {
            let p = self.prev_grapheme(pos);
            if p == pos {
                break;
            }
            let kind = category(self.rope().char(p));
            if group != 0 && kind != group {
                break;
            }
            group = kind;
            pos = p;
        }
        pos
    }
    pub fn next_word(&self, pos: usize) -> usize {
        let mut pos = pos.min(self.rope().len_chars());
        if pos == self.rope().len_chars() {
            return pos;
        }
        let mut group = category(self.rope().char(pos));
        while pos < self.rope().len_chars() {
            let kind = category(self.rope().char(pos));
            if kind != group && kind != 0 {
                break;
            }
            group = kind;
            let p = self.next_grapheme(pos);
            if pos == p {
                break;
            }
            pos = p;
        }
        pos
    }
    // Use one traversal in both directions. A tab or wide cluster that crosses
    // a rectangle boundary stays whole, even across a rope chunk boundary.
    fn scan_column(&self, line: usize, stop: usize, col: usize, tab: usize) -> (usize, usize) {
        let text = self.rope();
        let mut p = text.line_to_char(line);
        let mut x = 0;
        while p < stop && p < text.len_chars() && text.char(p) != '\n' && x < col {
            let end = self.next_grapheme(p);
            if p == end || end > stop {
                break;
            }
            let s = text.slice(p..end);
            let size = if let Some(g) = s.as_str() {
                width(g, x, tab)
            } else {
                width(&s.to_string(), x, tab)
            };
            if x + size > col {
                break;
            }
            x += size;
            p = end;
        }
        (p, x)
    }
    fn at_col(&self, line: usize, col: usize, tab: usize) -> usize {
        self.scan_column(line, usize::MAX, col, tab).0
    }
    /// Convert a rope character offset to a logical line and visual cell.
    pub fn visual_position(&self, pos: usize, tab_width: usize) -> (usize, usize) {
        let pos = pos.min(self.rope().len_chars());
        let line = self.rope().char_to_line(pos);
        let (_, col) = self.scan_column(line, pos, usize::MAX, tab_width.clamp(1, 256));
        (line, col)
    }
    /// Visual columns, tab stops and grapheme widths. Short lines clamp to EOL.
    pub fn select_rectangle(
        &mut self,
        line1: usize,
        col1: usize,
        line2: usize,
        col2: usize,
        tab_width: usize,
    ) {
        self.set_selections(self.rectangle(line1, col1, line2, col2, tab_width));
    }
    pub fn rectangle(
        &self,
        line1: usize,
        col1: usize,
        line2: usize,
        col2: usize,
        tab_width: usize,
    ) -> Vec<Selection> {
        let tab = tab_width.clamp(1, 256);
        let last = self.rope().len_lines() - 1;
        let mut selections = (line1.min(line2).min(last)..=line1.max(line2).min(last))
            .map(|l| Selection {
                anchor: self.at_col(l, col1, tab),
                head: self.at_col(l, col2, tab),
            })
            .collect::<Vec<_>>();
        if line2 >= line1 {
            selections.reverse()
        }
        selections
    }

    /// Greedy soft wrapping. Returned ranges exclude the line terminator, are
    /// in document coordinates and never split a grapheme cluster.
    pub fn wrap_line(&self, line: usize, columns: usize, tab_width: usize) -> Vec<Range<usize>> {
        let text = self.rope();
        let Some(row) = text.get_line(line) else {
            return Vec::new();
        };
        let s = row.to_string();
        let mut x = 0;
        let mut p = text.line_to_char(line);
        let mut from = p;
        let mut spans = Vec::new();
        let tab = tab_width.clamp(1, 256);
        for g in s.trim_end_matches('\n').graphemes(true) {
            if p > from && x + width(g, x, tab) > columns.max(1) {
                spans.push(from..p);
                from = p;
                x = 0;
            }
            x += width(g, x, tab);
            p += g.chars().count();
        }
        spans.push(from..p);
        spans
    }

    fn line_ranges(&self) -> Vec<Range<usize>> {
        let text = self.rope();
        let mut ranges = self
            .normalized()
            .iter()
            .map(|s| {
                let end = if s.is_empty() { s.end() } else { s.end() - 1 };
                text.char_to_line(s.start())..text.char_to_line(end) + 1
            })
            .collect::<Vec<_>>();
        ranges.sort_by_key(|r| r.start);
        let mut out: Vec<Range<usize>> = Vec::new();
        for range in ranges {
            if let Some(prior) = out.last_mut()
                && range.start <= prior.end
            {
                prior.end = prior.end.max(range.end)
            } else {
                out.push(range)
            }
        }
        out
    }
    pub fn indent(&mut self, tab_width: usize, use_spaces: bool) {
        let prefix = if use_spaces {
            " ".repeat(tab_width.clamp(1, 256))
        } else {
            "\t".into()
        };
        let edits = self
            .line_ranges()
            .into_iter()
            .flatten()
            .map(|line| {
                let at = self.rope().line_to_char(line);
                (at..at, prefix.clone())
            })
            .collect();
        self.edit("Indent", edits, false);
    }
    pub fn outdent(&mut self, tab_width: usize) {
        let edits = self
            .line_ranges()
            .into_iter()
            .flatten()
            .filter_map(|line| {
                let at = self.rope().line_to_char(line);
                let n = if self.rope().get_char(at) == Some('\t') {
                    1
                } else {
                    self.rope()
                        .line(line)
                        .chars()
                        .take(tab_width.clamp(1, 256))
                        .take_while(|&c| c == ' ')
                        .count()
                };
                (n != 0).then(|| (at..at + n, String::new()))
            })
            .collect();
        self.edit("Outdent", edits, false);
    }
    pub fn delete_lines(&mut self) {
        let t = self.rope();
        let edits = self
            .line_ranges()
            .into_iter()
            .map(|r| {
                let start = t.line_to_char(r.start);
                let end = t.line_to_char(r.end);
                let start = if r.end == t.len_lines() {
                    start.saturating_sub(1)
                } else {
                    start
                };
                (start..end, String::new())
            })
            .collect();
        self.edit("Delete lines", edits, true);
    }
    pub fn duplicate_lines(&mut self) {
        let t = self.rope();
        let edits = self
            .line_ranges()
            .into_iter()
            .map(|r| {
                let start = t.line_to_char(r.start);
                let end = t.line_to_char(r.end);
                let mut duplicate = t.slice(start..end).to_string();
                if r.end == t.len_lines() {
                    duplicate.push('\n')
                }
                (start..start, duplicate)
            })
            .collect();
        self.edit("Duplicate lines", edits, false);
    }
    pub fn move_lines(&mut self, up: bool) {
        let t = self.rope();
        let mut edits = Vec::new();
        let mut moves = Vec::new();
        for r in self.line_ranges() {
            if up && r.start == 0 || !up && r.end == t.len_lines() {
                continue;
            }
            let outer = if up {
                r.start - 1..r.end
            } else {
                r.start..r.end + 1
            };
            let from = t.line_to_char(outer.start);
            let split = t.line_to_char(if up { r.start } else { r.end });
            let end = t.line_to_char(outer.end);
            let last = outer.end == t.len_lines();
            let mut s = t.slice(split..end).to_string();
            if last {
                s.push('\n')
            }
            s.push_str(&t.slice(from..split - usize::from(last)).to_string());
            edits.push((from..end, s));
            moves.push((
                r,
                if up {
                    split - from
                } else {
                    end - split + usize::from(last)
                },
            ));
        }
        let mut selections = self.normalized();
        for s in &mut selections {
            let line = t.char_to_line(s.start());
            if let Some((_, offset)) = moves.iter().find(|(r, _)| r.contains(&line)) {
                let shift = |n: usize| {
                    if up {
                        n.saturating_sub(*offset)
                    } else {
                        (n + offset).min(t.len_chars())
                    }
                };
                s.anchor = shift(s.anchor);
                s.head = shift(s.head);
            }
        }
        if self.edit("Move lines", edits, false) {
            self.selections = selections;
        }
    }
}
