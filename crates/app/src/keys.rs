mod objects;
mod visual;
use crate::config::Settings;
use editor_buffer::{Buffer, Selection as Sel};
use egui::{Event, Key, Modifiers};
use objects::Seek;
use std::collections::HashMap;
use visual::{Visual, is_visual};

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum Mode {
    #[default]
    Standard,
    Normal,
    Insert,
    Visual,
    Line,
    Block,
    Replace,
    Select,
}
#[derive(Default)]
pub struct Keys {
    pub mode: Mode,
    pub ime: String,
    pub command: String,
    count: usize,
    operator: char,
    op_count: usize,
    seek: Option<Seek>,
    visual: Option<Visual>,
    pub jump_from: Option<usize>,
    last_macro: Option<char>,
    prefix: char,
    register: char,
    registers: HashMap<char, Vec<String>>,
    marks: HashMap<char, usize>,
    macros: HashMap<char, String>,
    record: Option<char>,
    last: String,
    sequence: String,
    pub search: String,
    select_insert: bool,
    pub mapping: String,
}
fn bounds(b: &Buffer, p: usize) -> (usize, usize) {
    let r = b.rope();
    let n = r.char_to_line(p);
    let start = r.line_to_char(n);
    let end = if n + 1 < r.len_lines() {
        r.line_to_char(n + 1) - 1
    } else {
        r.len_chars()
    };
    (start, end)
}
fn vertical(b: &Buffer, p: usize, n: isize) -> usize {
    let r = b.rope();
    let i = r.char_to_line(p);
    let target = i.saturating_add_signed(n).min(r.len_lines() - 1);
    let (start, end) = bounds(b, r.line_to_char(target));
    let q = (start + (p - r.line_to_char(i))).min(end);
    if q == end {
        q
    } else {
        b.prev_grapheme(b.next_grapheme(q))
    }
}
fn line(b: &Buffer, s: Sel) -> Sel {
    Sel {
        anchor: bounds(b, s.start()).0,
        head: (bounds(b, s.end()).1 + 1).min(b.rope().len_chars()),
    }
}
pub fn go(b: &mut Buffer, n: usize, col: usize) {
    let n = n.min(b.rope().len_lines() - 1);
    let (a, z) = bounds(b, b.rope().line_to_char(n));
    b.set_selections(vec![Sel::caret(a.saturating_add(col).min(z))]);
}
fn motion(b: &Buffer, p: usize, key: char, count: usize) -> usize {
    let mut q = p;
    let total = b.rope().len_chars();
    match key {
        'j' => return vertical(b, p, count as isize),
        'k' => return vertical(b, p, -(count as isize)),
        'G' => return total,
        'g' => return 0,
        '0' => return bounds(b, p).0,
        '$' => return bounds(b, p).1,
        _ => (),
    }
    for _ in 0..count {
        let old = q;
        q = match key {
            'h' => b.prev_grapheme(q),
            'l' => b.next_grapheme(q),
            'w' => b.next_word(q),
            'b' => b.prev_word(q),
            'e' => {
                let r = b.rope();
                while q < total && r.char(q).is_whitespace() {
                    q = b.next_grapheme(q)
                }
                while q < total && !r.char(q).is_whitespace() {
                    q = b.next_grapheme(q)
                }
                q
            }
            _ => q,
        };
        if q == old {
            break;
        }
    }
    q
}
pub fn word(b: &Buffer, p: usize) -> Sel {
    let r = b.rope();
    let mut a = p;
    let mut z = p;
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    while a > 0 && ident(r.char(a - 1)) {
        a -= 1
    }
    while z < r.len_chars() && ident(r.char(z)) {
        z += 1
    }
    Sel { anchor: a, head: z }
}
pub fn next_occurrence(b: &mut Buffer) {
    let s = b.primary();
    if s.is_empty() {
        b.set_selections(vec![word(b, s.head)]);
        return;
    }
    let needle = b.rope().slice(s.range()).to_string();
    let end = b
        .selections
        .iter()
        .map(|s| s.end())
        .max()
        .unwrap_or_default();
    if let Some(found) = b.rope().slice(end..).to_string().find(&needle) {
        let pos = b.rope().byte_to_char(b.rope().char_to_byte(end) + found);
        let mut ss = b.selections.clone();
        ss.push(Sel {
            anchor: pos,
            head: pos + s.end() - s.start(),
        });
        b.set_selections(ss);
    }
}
#[cfg(test)]
fn select_regex(b: &mut Buffer, pat: &str, action: &str) -> Result<(), String> {
    let selections = regex_ranges(
        &b.snapshot(),
        &b.selections,
        pat,
        action,
        &std::sync::atomic::AtomicBool::new(false),
    )?;
    b.set_selections(selections);
    Ok(())
}
pub fn regex_ranges(
    b: &editor_buffer::Snapshot,
    current: &[Sel],
    pat: &str,
    action: &str,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<Vec<Sel>, String> {
    let check = || {
        if cancel.load(std::sync::atomic::Ordering::Acquire) {
            Err("Search cancelled")
        } else {
            Ok(())
        }
    };
    let regex = regex::Regex::new(pat).map_err(|e| e.to_string())?;
    let mut selections = Vec::new();
    for s in current {
        check()?;
        let v = b.rope().slice(s.range()).to_string();
        match action {
            "Filter selections" | "Exclude selections" => {
                if regex.is_match(&v) == (action == "Filter selections") {
                    selections.push(*s);
                }
            }
            "Select regex" | "Split selections" => {
                let split = action == "Split selections";
                let base = b.rope().char_to_byte(s.start());
                let mut add = |a, z| -> Result<(), String> {
                    if a == z && split {
                        return Ok(());
                    }
                    if selections.len() >= 10_000 {
                        return Err("Select at most 10,000 matches".into());
                    }
                    let mut part = Sel {
                        anchor: b.rope().byte_to_char(base + a),
                        head: b.rope().byte_to_char(base + z),
                    };
                    if s.anchor > s.head {
                        std::mem::swap(&mut part.anchor, &mut part.head);
                    }
                    selections.push(part);
                    Ok(())
                };
                let mut last = 0;
                for m in regex.find_iter(&v) {
                    check()?;
                    if split {
                        add(last, m.start())?;
                    } else {
                        add(m.start(), m.end())?;
                    }
                    last = m.end();
                }
                if split {
                    add(last, v.len())?;
                }
            }
            _ => return Err("Unknown selection command".into()),
        }
    }
    if selections.is_empty() {
        return Err("No matching selection".into());
    }
    Ok(selections)
}
pub fn comment(b: &mut Buffer, leader: &str) {
    let mut lines = std::collections::BTreeSet::new();
    let r = b.rope();
    for s in &b.selections {
        lines.extend(
            r.char_to_line(s.start())..=r.char_to_line(if s.is_empty() {
                s.head
            } else {
                s.end() - 1
            }),
        )
    }
    let mut edits = vec![];
    for n in lines {
        let t = r.line(n).to_string();
        let trim = t.trim_start();
        if trim.is_empty() {
            continue;
        }
        let p = r.line_to_char(n) + t.chars().take_while(|c| c.is_whitespace()).count();
        if let Some(after) = trim.strip_prefix(leader) {
            edits.push((
                p..p + leader.len() + usize::from(after.starts_with(' ')),
                String::new(),
            ))
        } else {
            edits.push((p..p, format!("{leader} ")))
        }
    }
    b.apply_edits(edits);
}
impl Keys {
    pub fn reset(&mut self, mode: &str) {
        self.mode = match mode {
            "Vim" => Mode::Normal,
            "Select" => Mode::Select,
            _ => Mode::Standard,
        };
        self.select_insert = mode == "Select";
        self.visual = None;
        self.record = None;
        self.register = '"';
        self.seek = None;
        self.clear();
        self.ime.clear();
    }
    fn clear(&mut self) {
        self.operator = '\0';
        self.prefix = '\0';
        self.count = 0;
        self.op_count = 0;
        self.sequence.clear();
        self.mapping.clear()
    }
    pub fn label(&self) -> String {
        format!("{:?} {}{}", self.mode, self.sequence, self.mapping)
    }
    fn corners(&self, b: &Buffer) -> Vec<Sel> {
        self.visual
            .as_ref()
            .filter(|_| is_visual(self.mode))
            .and_then(|v| v.corners(b))
            .unwrap_or_else(|| b.selections.iter().map(|s| Sel::caret(s.head)).collect())
    }
    fn visual_mode(&mut self, b: &mut Buffer, mode: Mode, tabs: usize) {
        let mut corners = self.corners(b);
        if self.mode == mode {
            self.mode = Mode::Normal;
            self.visual = None;
            b.set_selections(corners.iter().map(|s| Sel::caret(s.head)).collect());
        } else {
            if mode == Mode::Block {
                corners.truncate(1);
            }
            self.mode = mode;
            self.visual = Some(Visual::show(b, mode, corners, tabs));
        }
    }
    fn apply_motion(&mut self, b: &mut Buffer, targets: Vec<Sel>, cfg: &Settings) {
        if is_visual(self.mode) {
            self.visual = Some(Visual::show(b, self.mode, targets, cfg.tabs));
        } else if self.operator != '\0' {
            b.set_selections(targets);
            self.operate(b, self.operator);
        } else if self.mode == Mode::Select {
            b.set_selections(
                targets
                    .into_iter()
                    .map(|mut s| {
                        if s.is_empty() {
                            s.head = b.next_grapheme(s.head);
                        }
                        s
                    })
                    .collect(),
            );
        } else {
            b.set_selections(targets.iter().map(|s| Sel::caret(s.head)).collect());
        }
        self.clear();
    }
    fn seek_char(
        &mut self,
        b: &mut Buffer,
        seek: Seek,
        count: usize,
        repeat: bool,
        cfg: &Settings,
    ) {
        let mut targets = self.corners(b);
        for s in &mut targets {
            let Some(pos) = seek.destination(b, s.head, count, repeat) else {
                self.clear();
                return;
            };
            s.head = if seek.forward && (self.operator != '\0' || self.mode == Mode::Select) {
                b.next_grapheme(pos)
            } else {
                pos
            };
        }
        self.apply_motion(b, targets, cfg);
    }
    fn operate(&mut self, b: &mut Buffer, op: char) {
        if matches!(op, 'y' | 'd' | 'c') {
            let text = b.selection_texts();
            if self.register != '_' {
                if op == 'y' {
                    self.registers.insert('0', text.clone());
                } else {
                    for i in (2..=9).rev() {
                        if let Some(previous) = self.registers.remove(&char::from(b'0' + i - 1)) {
                            self.registers.insert(char::from(b'0' + i), previous);
                        }
                    }
                    self.registers.insert('1', text.clone());
                }
                if self.register.is_ascii_uppercase() {
                    let slot = self
                        .registers
                        .entry(self.register.to_ascii_lowercase())
                        .or_default();
                    if slot.len() == text.len() {
                        for (x, y) in slot.iter_mut().zip(&text) {
                            x.push_str(y);
                        }
                    } else {
                        slot.extend(text.iter().cloned());
                    }
                } else if self.register != '\0' && self.register != '"' {
                    self.registers.insert(self.register, text.clone());
                }
                self.registers.insert('"', text);
            }
            self.register = '"';
        }
        match op {
            'd' | 'c' => {
                b.insert("");
                if op == 'c' {
                    self.mode = Mode::Insert
                }
            }
            'y' => {
                if self.mode != Mode::Select {
                    b.set_selections(b.selections.iter().map(|s| Sel::caret(s.start())).collect())
                }
            }
            'p' => {
                let name = match std::mem::replace(&mut self.register, '"') {
                    '\0' => '"',
                    c => c.to_ascii_lowercase(),
                };
                let index = (self.mode == Mode::Select && name == '#').then(|| {
                    (1..=b.selections.len())
                        .map(|n| n.to_string())
                        .collect::<Vec<_>>()
                });
                if let Some(v) = index.as_ref().or_else(|| self.registers.get(&name)) {
                    if v.len() == b.selections.len() {
                        b.replace_selections(v);
                    } else {
                        b.insert(&v.join("\n"));
                    }
                    self.register = '"';
                }
            }
            _ => (),
        }
        self.visual = None;
        if is_visual(self.mode) {
            self.mode = Mode::Normal
        }
        if op != 'y' {
            self.last = self.sequence.clone()
        }
        self.clear()
    }
    fn replay(&mut self, b: &mut Buffer, seq: &str, cfg: &Settings) {
        self.clear();
        for c in seq.chars().take(2048) {
            if c == '\u{1b}' {
                self.escape(b)
            } else if self.mode == Mode::Insert {
                b.insert(&c.to_string())
            } else {
                self.modal(b, c, cfg, true)
            }
        }
    }
    fn escape(&mut self, b: &mut Buffer) {
        if self.record.is_some()
            && let Some(mac) = self.record.and_then(|k| self.macros.get_mut(&k))
        {
            mac.push('\u{1b}')
        }
        if self.mode != Mode::Standard {
            self.mode = if self.select_insert {
                Mode::Select
            } else {
                Mode::Normal
            }
        }
        self.register = '"';
        self.visual = None;
        self.clear();
        b.set_selections(b.selections.iter().map(|s| Sel::caret(s.head)).collect());
    }
    fn modal(&mut self, b: &mut Buffer, c: char, cfg: &Settings, replay: bool) {
        if !replay {
            if let Some(reg) = self.record {
                if c == 'q' {
                    self.record = None;
                    return;
                }
                let mac = self.macros.entry(reg).or_default();
                if mac.len() < 2048 {
                    mac.push(c)
                }
            }
            self.mapping.push(c);
            let key = self.mapping.replace(cfg.leader, "<leader>");
            if let Some(seq) = cfg.mappings.get(&key) {
                self.replay(b, seq, cfg);
                return;
            }
            if cfg.mappings.keys().any(|k| k.starts_with(&key)) {
                return;
            }
            self.mapping.clear();
        }
        self.sequence.push(c);
        let prefix = std::mem::take(&mut self.prefix);
        let n = (self.op_count.max(1) * self.count.max(1)).min(10_000);
        if matches!(prefix, 'f' | 'F' | 't' | 'T') {
            let seek = Seek::new(prefix, c);
            self.seek = Some(seek);
            self.seek_char(b, seek, n, false, cfg);
            return;
        }
        if prefix != '\0' && prefix != 'g' && prefix != 'i' && prefix != 'a' {
            match prefix {
                '"' => self.register = c,
                'm' => {
                    self.marks.insert(c, b.primary().head);
                }
                '\'' => {
                    if let Some(&p) = self.marks.get(&c) {
                        self.jump_from = Some(b.primary().head);
                        b.set_selections(vec![Sel::caret(p)])
                    }
                }
                'q' if !replay => {
                    self.record = Some(c);
                    self.macros.insert(c, String::new());
                }
                '@' if !replay => {
                    let name = if c == '@' { self.last_macro } else { Some(c) };
                    if let Some(reg) = name
                        && let Some(seq) = self.macros.get(&reg).cloned()
                    {
                        self.last_macro = Some(reg);
                        if seq.len().saturating_mul(n) <= 16384 {
                            for _ in 0..n {
                                self.replay(b, &seq, cfg);
                            }
                        }
                    }
                }
                'r' => {
                    let ss = b
                        .selections
                        .iter()
                        .map(|s| {
                            if s.is_empty() {
                                Sel {
                                    anchor: s.head,
                                    head: b.next_grapheme(s.head),
                                }
                            } else {
                                *s
                            }
                        })
                        .collect();
                    b.set_selections(ss);
                    b.insert(&c.to_string());
                }
                _ => (),
            }
            self.clear();
            return;
        }
        if c.is_ascii_digit() && (c != '0' || self.count > 0) {
            self.count = (self.count * 10 + c as usize - 48).min(10000);
            return;
        }
        let select = self.mode == Mode::Select;
        if (self.operator != '\0' || self.mode == Mode::Visual)
            && matches!(c, 'i' | 'a')
            && prefix == '\0'
        {
            self.prefix = c;
            return;
        }
        if matches!(prefix, 'i' | 'a') {
            let mut budget = 1_048_576;
            let selections = self
                .corners(b)
                .iter()
                .map(|s| objects::object(b, s.head, c, prefix == 'a', n, &mut budget))
                .collect::<Option<Vec<_>>>();
            if let Some(ss) = selections {
                b.set_selections(ss);
                if self.operator != '\0' {
                    self.operate(b, self.operator);
                }
            }
            self.clear();
            return;
        }
        // An invalid operator suffix must not fall through and execute a different edit.
        if self.operator != '\0' && c != self.operator && !"hjklweb0$GgfFtT;,".contains(c) {
            self.clear();
            return;
        }
        if prefix == 'g' && c != 'g' {
            self.clear();
            return;
        }
        match c {
            'i' => self.mode = Mode::Insert,
            'a' | 'I' | 'A' => {
                let ss = b
                    .selections
                    .iter()
                    .map(|s| {
                        Sel::caret(match c {
                            'I' => bounds(b, s.head).0,
                            'A' => bounds(b, s.head).1,
                            _ => b.next_grapheme(s.head),
                        })
                    })
                    .collect();
                b.set_selections(ss);
                self.mode = Mode::Insert
            }
            'o' | 'O' => {
                let (a, z) = bounds(b, b.primary().head);
                b.set_selections(vec![Sel::caret(if c == 'o' { z } else { a })]);
                b.insert("\n");
                if c == 'O' {
                    b.set_selections(vec![Sel::caret(a)])
                }
                self.mode = Mode::Insert
            }
            'v' | 'V' if !select => self.visual_mode(
                b,
                if c == 'v' { Mode::Visual } else { Mode::Line },
                cfg.tabs,
            ),
            'v' if select => b.set_selections(
                b.selections
                    .iter()
                    .map(|s| Sel {
                        anchor: s.head,
                        head: s.anchor,
                    })
                    .collect(),
            ),
            'f' | 'F' | 't' | 'T' => {
                self.prefix = c;
                return;
            }
            ';' | ',' if !select => {
                if let Some(q) = self.seek {
                    self.seek_char(b, if c == ',' { q.reverse() } else { q }, n, true, cfg);
                }
            }
            'R' => self.mode = Mode::Replace,
            'q' | '@' | '"' | '\'' | 'm' | 'r' => {
                self.prefix = c;
                return;
            }
            'g' if prefix != 'g' => {
                self.prefix = c;
                return;
            }
            'd' | 'c' | 'y' if self.mode == Mode::Normal && self.operator == '\0' => {
                self.operator = c;
                self.op_count = self.count;
                self.count = 0;
                return;
            }
            'd' | 'c' | 'y' | 'p' => {
                if self.operator == c {
                    let ss = b
                        .selections
                        .iter()
                        .map(|s| {
                            let mut last = *s;
                            last.head = vertical(b, s.head, n as isize - 1);
                            line(b, last)
                        })
                        .collect();
                    b.set_selections(ss)
                }
                self.operate(b, c);
            }
            'u' => {
                b.undo();
            }
            'U' => {
                b.redo();
            }
            'x' if select => {
                let ss = b.selections.iter().map(|s| line(b, *s)).collect();
                b.set_selections(ss)
            }
            'x' if is_visual(self.mode) => self.operate(b, 'd'),
            'x' => {
                let ss = b
                    .selections
                    .iter()
                    .map(|s| Sel {
                        anchor: s.head,
                        head: motion(b, s.head, 'l', n),
                    })
                    .collect();
                b.set_selections(ss);
                self.operate(b, 'd')
            }
            'S' if select => self.command = "Split selections".into(),
            'J' if select => self.command = "Exclude selections".into(),
            'E' if select => self.command = "Expand syntax selection".into(),
            's' if select => self.command = "Select regex".into(),
            'K' if select => self.command = "Filter selections".into(),
            '%' if select => b.select_all(),
            ',' if select => b.set_selections(vec![b.primary()]),
            ')' | '(' if select => {
                let mut ss = b.selections.clone();
                let steps = n % ss.len();
                if c == ')' {
                    ss.rotate_left(steps);
                } else {
                    ss.rotate_right(steps);
                }
                b.set_selections(ss)
            }
            '|' => self.command = "Pipe".into(),
            '/' => self.command = "Find".into(),
            ':' => self.command = "Ex".into(),
            '.' if !replay => self.replay(b, &self.last.clone(), cfg),
            'n' | 'N' if !self.search.is_empty() => {
                self.command = if c == 'n' {
                    "Find next"
                } else {
                    "Find previous"
                }
                .into();
            }
            'h' | 'j' | 'k' | 'l' | 'e' | 'w' | 'b' | '0' | '$' | 'G' | 'g' => {
                let mut ss = self.corners(b);
                let large = matches!(c, 'g' | 'G');
                if large {
                    self.jump_from = Some(b.primary().head);
                }
                for s in &mut ss {
                    s.head = if large && self.count > 0 {
                        b.rope().line_to_char((n - 1).min(b.rope().len_lines() - 1))
                    } else {
                        motion(b, s.head, c, n)
                    };
                    if self.operator != '\0' && matches!(c, 'j' | 'k' | 'g' | 'G') {
                        *s = line(b, *s);
                    }
                }
                self.apply_motion(b, ss, cfg);
            }
            _ => (),
        }
        self.clear()
    }
    fn text(&mut self, b: &mut Buffer, text: &str, cfg: &Settings) {
        if !matches!(self.mode, Mode::Insert | Mode::Standard | Mode::Replace) {
            for c in text.chars() {
                self.modal(b, c, cfg, false)
            }
            return;
        }
        if let Some(mac) = self.record.and_then(|k| self.macros.get_mut(&k))
            && mac.len() < 2048
        {
            mac.push_str(text)
        }
        if self.mode == Mode::Replace {
            b.delete();
            b.insert(text);
            return;
        }
        let pair = match text {
            "(" => ")",
            "[" => "]",
            "{" => "}",
            "\"" => "\"",
            "'" => "'",
            "`" => "`",
            _ => "",
        };
        if b.selections.len() == 1
            && b.primary().is_empty()
            && matches!(text, ")" | "]" | "}" | "\"" | "'")
            && b.rope().get_char(b.primary().head) == text.chars().next()
        {
            b.set_selections(vec![Sel::caret(b.primary().head + 1)]);
            return;
        }
        if !pair.is_empty() {
            let v = b
                .selection_texts()
                .iter()
                .map(|v| format!("{text}{v}{pair}"))
                .collect::<Vec<_>>();
            b.replace_selections(&v);
            b.set_selections(
                b.selections
                    .iter()
                    .map(|s| Sel::caret(s.head.saturating_sub(1)))
                    .collect(),
            )
        } else {
            b.insert(text)
        }
    }
    pub fn input(&mut self, b: &mut Buffer, e: Event, cfg: &Settings, ctx: &egui::Context) {
        match e {
            Event::Text(t) => self.text(b, &t, cfg),
            Event::Paste(_) if self.mode == Mode::Normal => {
                self.visual_mode(b, Mode::Block, cfg.tabs)
            }
            Event::Paste(_) if self.mode == Mode::Block => (),
            Event::Paste(t) => b.insert(&t),
            Event::Copy | Event::Cut => {
                if b.selections.iter().all(|s| s.is_empty()) {
                    b.set_selections(b.selections.iter().map(|s| line(b, *s)).collect())
                }
                ctx.copy_text(b.selection_texts().join("\n"));
                if matches!(e, Event::Cut) {
                    b.insert("")
                }
            }
            Event::Ime(egui::ImeEvent::Commit(t)) => {
                self.ime.clear();
                b.insert(&t)
            }
            Event::Ime(egui::ImeEvent::Preedit(t)) => self.ime = t,
            Event::Ime(egui::ImeEvent::Disabled) => self.ime.clear(),
            Event::Key {
                key,
                modifiers,
                pressed: true,
                ..
            } => self.key(b, key, modifiers, cfg),
            _ => (),
        }
    }
    fn key(&mut self, b: &mut Buffer, k: Key, m: Modifiers, cfg: &Settings) {
        use Key::*;
        if k == Q && m.ctrl && !m.alt && !m.shift && matches!(self.mode, Mode::Normal | Mode::Block)
        {
            self.visual_mode(b, Mode::Block, cfg.tabs);
            self.clear();
            return;
        }
        if m.command {
            match k {
                A => b.select_all(),
                Z if !m.shift => {
                    b.undo();
                }
                Z | Y | R => {
                    b.redo();
                }
                D => next_occurrence(b),
                L => b.set_selections(b.selections.iter().map(|s| line(b, *s)).collect()),
                Slash => {
                    let leader = match b
                        .path()
                        .and_then(|p| p.extension())
                        .and_then(|x| x.to_str())
                    {
                        Some("py" | "sh" | "toml" | "yaml" | "yml") => "#",
                        _ => "//",
                    };
                    comment(b, leader)
                }
                V if self.mode == Mode::Normal => self.visual_mode(b, Mode::Block, cfg.tabs),
                O if self.mode == Mode::Normal => self.command = "Back".into(),
                I if self.mode == Mode::Normal => self.command = "Forward".into(),
                _ => (),
            }
        }
        let before = b.primary();
        match k {
            Escape => self.escape(b),
            Backspace => b.backspace(),
            Delete => b.delete(),
            Enter if !m.command => {
                let v = b
                    .selections
                    .iter()
                    .map(|s| {
                        let a = b.rope().line_to_char(b.rope().char_to_line(s.start()));
                        let slice = b.rope().slice(a..s.start());
                        let indent: String = slice
                            .chars()
                            .take_while(|c| matches!(*c, ' ' | '\t'))
                            .collect();
                        let extra = if slice.len_chars() > 0
                            && matches!(slice.char(slice.len_chars() - 1), '{' | '[' | '(' | ':')
                        {
                            if cfg.use_spaces {
                                " ".repeat(cfg.tabs)
                            } else {
                                "\t".into()
                            }
                        } else {
                            String::new()
                        };
                        format!("\n{indent}{extra}")
                    })
                    .collect::<Vec<_>>();
                b.replace_selections(&v);
            }
            Tab if m.shift => b.outdent(cfg.tabs),
            Tab if b.selections.iter().any(|s| !s.is_empty()) => b.indent(cfg.tabs, cfg.use_spaces),
            Tab => {
                if cfg.use_spaces {
                    b.insert(
                        &" ".repeat(cfg.tabs - (before.head - bounds(b, before.head).0) % cfg.tabs),
                    )
                } else {
                    b.insert("\t")
                }
            }
            ArrowUp | ArrowDown if m.alt && m.shift => {
                let mut v = b.selections.clone();
                v.push(Sel::caret(vertical(
                    b,
                    before.head,
                    if k == ArrowUp { -1 } else { 1 },
                )));
                b.set_selections(v)
            }
            ArrowUp | ArrowDown if m.alt => b.move_lines(k == ArrowUp),
            ArrowLeft | ArrowRight | ArrowUp | ArrowDown | PageUp | PageDown | Home | End => {
                let ss = b
                    .selections
                    .iter()
                    .map(|s| {
                        let p = s.head;
                        let head = match k {
                            ArrowLeft if m.command || m.alt => b.prev_word(p),
                            ArrowRight if m.command || m.alt => b.next_word(p),
                            ArrowLeft if !m.shift && !s.is_empty() => s.start(),
                            ArrowRight if !m.shift && !s.is_empty() => s.end(),
                            ArrowLeft => b.prev_grapheme(p),
                            ArrowRight => b.next_grapheme(p),
                            ArrowUp => vertical(b, p, -1),
                            ArrowDown => vertical(b, p, 1),
                            PageUp => vertical(b, p, -24),
                            PageDown => vertical(b, p, 24),
                            Home if m.command => 0,
                            End if m.command => b.rope().len_chars(),
                            Home => bounds(b, p).0,
                            _ => bounds(b, p).1,
                        };
                        Sel {
                            head,
                            anchor: if m.shift { s.anchor } else { head },
                        }
                    })
                    .collect();
                b.set_selections(ss)
            }
            _ => (),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vim() {
        let mut b = Buffer::new("alpha beta\nnext\nend");
        let mut keys = Keys::default();
        keys.reset("Vim");
        let cfg = Settings::default();
        keys.text(&mut b, "diw", &cfg);
        assert_eq!(b.rope().to_string(), " beta\nnext\nend");
        keys.text(&mut b, "u2dd", &cfg);
        assert_eq!(b.rope().to_string(), "end");
    }
    #[test]
    fn multi() {
        let mut b = Buffer::new("one one");
        next_occurrence(&mut b);
        next_occurrence(&mut b);
        b.insert("🐱");
        assert_eq!(b.rope().to_string(), "🐱 🐱");
        b.undo();
        assert_eq!(b.rope().to_string(), "one one");
    }
    #[test]
    fn select() {
        let mut b = Buffer::new("a3 b4");
        b.select_all();
        select_regex(&mut b, r"\d", "Select regex").unwrap();
        b.insert("x");
        assert_eq!(b.rope().to_string(), "ax bx");
    }
}

#[cfg(test)]
mod compat;
