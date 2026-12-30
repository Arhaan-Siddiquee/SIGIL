//! Local queries run on an immutable snapshot in the bounded worker pool.
//! A late reply never changes a different tab, revision or selection.
use crate::App;
use editor_buffer::{Selection, Snapshot};
use std::{
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};

enum ResultSet {
    Matches(Vec<Selection>),
    Jump(Selection),
    Edits(Vec<(Range<usize>, String)>),
}
fn check(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Acquire) {
        Err("Search cancelled".into())
    } else {
        Ok(())
    }
}

fn find(
    doc: &Snapshot,
    sel: Selection,
    pat: &str,
    reverse: bool,
    stop: &AtomicBool,
) -> Result<Selection, String> {
    if pat.is_empty() {
        return Err("Enter search text".into());
    }
    let r = doc.rope();
    let cursor = r.char_to_byte(if reverse { sel.start() } else { sel.end() });
    // Include the overlap at chunk boundaries. Track the wrapped candidate
    // independently so even reverse searches need only a single forward pass.
    let mut tail = String::new();
    let mut at = 0;
    let mut wrapped = None;
    let mut hit = None;
    for chunk in r.chunks() {
        check(stop)?;
        let base = at - tail.len();
        tail.push_str(chunk);
        if reverse {
            let last = cursor.saturating_sub(base).min(tail.len());
            if let Some(i) = tail[..last].rfind(pat) {
                hit = Some(base + i);
            }
            if let Some(i) = tail.rfind(pat) {
                wrapped = Some(base + i);
            }
        } else {
            let first = cursor.saturating_sub(base).min(tail.len());
            if let Some(i) = tail[first..].find(pat) {
                hit = Some(base + first + i);
                break;
            }
            if wrapped.is_none() {
                wrapped = tail.find(pat).map(|i| base + i);
            }
        }
        at += chunk.len();
        let from = tail.ceil_char_boundary(tail.len().saturating_sub(pat.len() - 1));
        tail.drain(..from);
    }
    let a = hit.or(wrapped).ok_or("No match")?;
    Ok(Selection {
        anchor: r.byte_to_char(a),
        head: r.byte_to_char(a + pat.len()),
    })
}

fn fields(cmd: &str) -> Result<(String, String, &str), String> {
    let mut fields = [String::new(), String::new()];
    let mut it = cmd.chars();
    for field in &mut fields {
        loop {
            match it.next() {
                Some('/') => break,
                Some('\\') => match it.next() {
                    Some('/') => field.push('/'),
                    Some(c) => {
                        field.push('\\');
                        field.push(c);
                    }
                    None => return Err("Incomplete escape".into()),
                },
                Some(c) => field.push(c),
                None => return Err("Use s/pattern/replacement/ or %s/pattern/replacement/g".into()),
            }
        }
    }
    let flags = it.as_str();
    if !matches!(flags, "" | "i" | "g" | "ig" | "gi") || fields[0].is_empty() {
        return Err("Use a nonempty pattern and optional g or i flags".into());
    }
    let [pat, value] = fields;
    Ok((pat, value, flags))
}

fn substitute(
    doc: &Snapshot,
    sel: Selection,
    input: &str,
    stop: &AtomicBool,
) -> Result<ResultSet, String> {
    let full = input.starts_with('%');
    let (pattern, replacement, flags) = fields(
        input
            .trim_start_matches('%')
            .strip_prefix("s/")
            .ok_or("Expected s/")?,
    )?;
    let regex = regex::RegexBuilder::new(&pattern)
        .case_insensitive(flags.contains('i'))
        .build()
        .map_err(|e| e.to_string())?;
    let r = doc.rope();
    let line = r.char_to_line(sel.head);
    let lines = if full {
        0..r.len_lines()
    } else {
        line..line + 1
    };
    let mut edits = Vec::new();
    let mut budget = 8usize * 1024 * 1024;
    for i in lines {
        check(stop)?;
        let row = r.line(i);
        if row.len_bytes() > 8 * 1024 * 1024 {
            return Err("Line exceeds the 8 MiB substitution limit".into());
        }
        let body = row.to_string();
        let body = body.strip_suffix('\n').unwrap_or(&body);
        for caps in regex.captures_iter(body) {
            check(stop)?;
            if edits.len() >= 10000 {
                return Err("Narrow the substitution to 10,000 matches or fewer".into());
            }
            let m = caps.get(0).unwrap();
            let mut value = String::new();
            // A short pattern can expand the same large capture repeatedly.
            if replacement.len().saturating_mul(1 + m.as_str().len()) > 8 * 1024 * 1024
                && replacement.contains('$')
            {
                return Err("Capture expansion exceeds the substitution budget".into());
            }
            caps.expand(&replacement, &mut value);
            budget = budget
                .checked_sub(value.len())
                .ok_or("Replacement exceeds 8 MiB")?;
            let base = r.line_to_char(i);
            let range = base + row.byte_to_char(m.start())..base + row.byte_to_char(m.end());
            edits.push((range, value));
            if !flags.contains('g') {
                break;
            }
        }
    }
    if edits.is_empty() {
        return Err("No substitution match".into());
    }
    Ok(ResultSet::Edits(edits))
}

impl App {
    pub(crate) fn local_query(&mut self, kind: &str, input: &str) {
        let Some(tab) = self.tabs.get(self.current) else {
            return;
        };
        if tab.page.is_some() {
            self.notice("Use Find to navigate a read-only page");
            return;
        }
        let doc = tab.buf.snapshot();
        let selections = tab.buf.selections.clone();
        let kind = kind.to_owned();
        let input = input.to_owned();
        let stop = self.cancellation();
        self.job(false, move || {
            let result = match kind.as_str() {
                "Find" | "Find previous" => {
                    find(&doc, selections[0], &input, kind == "Find previous", &stop)
                        .map(ResultSet::Jump)
                }
                "Substitute" => substitute(&doc, selections[0], &input, &stop),
                _ => crate::keys::regex_ranges(&doc, &selections, &input, &kind, &stop)
                    .map(ResultSet::Matches),
            };
            Box::new(move |app| {
                if stop.load(Ordering::Acquire) {
                    return;
                }
                let Some(t) = app.tabs.get_mut(app.current) else {
                    return;
                };
                if !doc.is_current(&t.buf) || t.buf.selections != selections {
                    app.notice("Document or selection changed. Search results discarded.");
                    return;
                }
                match result {
                    Ok(ResultSet::Matches(ss)) => t.buf.set_selections(ss),
                    Ok(ResultSet::Jump(s)) => {
                        t.record_jump(t.buf.primary().head);
                        t.buf.set_selections(vec![s]);
                    }
                    Ok(ResultSet::Edits(changes)) => {
                        let n = changes.len();
                        if !t.buf.apply_edits(changes) {
                            app.notice("Substitution was not applied.");
                            return;
                        }
                        t.view.follow = true;
                        app.notice(format!("{n} substitution(s)"));
                        return;
                    }
                    Err(e) => {
                        app.notice(e);
                        return;
                    }
                }
                t.view.follow = true;
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_buffer::Buffer;
    #[test]
    fn chunk_boundaries_unicode_wrap_reverse_and_cancel() {
        let b = Buffer::new(&format!("a🌻{}🌻終", "漢".repeat(2000)));
        let d = b.snapshot();
        let stop = AtomicBool::new(false);
        let end = d.rope().len_chars();
        let go = |at, text: &str, reverse| {
            find(&d, Selection::caret(at), text, reverse, &stop)
                .unwrap()
                .anchor
        };
        assert_eq!(go(0, "🌻", true), end - 2);
        assert_eq!(go(end, "🌻", false), 1);
        assert_eq!(go(end - 2, "🌻", true), 1);
        assert_eq!(go(2, &"漢".repeat(1000), false), 2);
        let boundary = d.rope().chunks().next().unwrap().chars().count();
        assert_eq!(go(boundary - 1, "漢漢", false), boundary - 1);
        assert_eq!(go(boundary + 1, "漢漢", true), boundary - 1);
        stop.store(true, Ordering::Release);
        assert!(find(&d, b.primary(), "漢", false, &stop).is_err());
    }
    #[test]
    fn substitutions_are_per_line_undoable_and_fail_closed() {
        let src = "α Cat cat\ncat/猫";
        for (query, want) in [
            ("s/cat/Dog/i", "α Dog cat\ncat/猫"),
            ("%s/(cat)/[$1]/ig", "α [Cat] [cat]\n[cat]/猫"),
            (r"%s/cat\/猫/owl/", "α Cat cat\nowl"),
        ] {
            let mut b = Buffer::new(src);
            let ResultSet::Edits(edits) =
                substitute(&b.snapshot(), b.primary(), query, &AtomicBool::new(false)).unwrap()
            else {
                panic!()
            };
            assert!(b.apply_edits(edits));
            assert_eq!(b.rope().to_string(), want);
            assert!(b.undo());
            assert_eq!(b.rope().to_string(), src);
        }
        for bad in ["s/x", "s//x/", "s/(/x/g", "s/foo/baz/e", "%s/nomatch/x/"] {
            let b = Buffer::new(src);
            assert!(substitute(&b.snapshot(), b.primary(), bad, &AtomicBool::new(false)).is_err());
        }
    }
}
