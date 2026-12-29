//! Review textual merge markers in the real working buffer. Keep ranges in
//! character coordinates and delete only unwanted spans, retaining mixed EOLs.
use super::*;
use editor_buffer::{Rope, Snapshot};
use std::ops::Range;

#[derive(Debug, Clone)]
struct Conflict {
    whole: Range<usize>,
    ours: Range<usize>,
    base: Option<Range<usize>>,
    theirs: Range<usize>,
}

#[derive(Clone, Copy)]
enum Choice {
    Ours,
    Base,
    Theirs,
    Both,
}

fn scan(text: &Rope, stop: &AtomicBool) -> Result<Vec<Conflict>, String> {
    let mut items = Vec::new();
    let mut open = None;
    let mut base = None;
    let mut separator = None;
    let mut at = 0;
    for (line_no, row) in text.lines().enumerate() {
        if stop.load(Ordering::Acquire) {
            return Err("Scan cancelled".into());
        }
        let start = at;
        at += row.len_chars();
        let Some(ch @ ('<' | '|' | '=' | '>')) = row.get_char(0) else {
            continue;
        };
        let width = row.chars().take(257).take_while(|c| *c == ch).count();
        if !(7..=256).contains(&width)
            || !matches!(row.get_char(width), None | Some(' ' | '\n' | '\t'))
        {
            continue;
        }
        if ch == '=' && row.len_chars() > width + usize::from(row.get_char(width) == Some('\n')) {
            continue;
        }
        let malformed = || {
            format!(
                "Ambiguous markers near line {}. Edit the markers manually and rescan.",
                line_no + 1
            )
        };
        if ch == '<' {
            if open.is_some() {
                return Err(malformed());
            }
            open = Some((start, at, width));
            continue;
        }
        let Some((first, content, length)) = open else {
            continue;
        };
        if length != width {
            continue;
        }
        match ch {
            '|' if base.is_none() && separator.is_none() => base = Some((start, at)),
            '=' if separator.is_none() => separator = Some((start, at)),
            '>' => {
                let (mid, after) = separator.take().ok_or_else(malformed)?;
                let end = base.map_or(mid, |(before, _)| before);
                items.push(Conflict {
                    whole: first..at,
                    ours: content..end,
                    base: base.take().map(|(_, from)| from..mid),
                    theirs: after..start,
                });
                open = None;
                if items.len() > 10000 {
                    return Err("Over 10,000 conflicts. Resolve smaller sections manually.".into());
                }
            }
            _ => return Err(malformed()),
        }
    }
    if open.is_some() {
        return Err("Incomplete conflict. Finish the marker block before resolving.".into());
    }
    Ok(items)
}
impl Conflict {
    fn resolve(&self, b: &mut Buffer, source: &Snapshot, pick: Choice) -> bool {
        if !source.rope().is_instance(b.rope()) {
            return false;
        }
        let keep = match pick {
            Choice::Ours => vec![&self.ours],
            Choice::Theirs => vec![&self.theirs],
            Choice::Both => vec![&self.ours, &self.theirs],
            Choice::Base => match &self.base {
                Some(v) => vec![v],
                None => return false,
            },
        };
        let mut from = self.whole.start;
        let mut deletes = Vec::new();
        for segment in keep {
            if !segment.is_empty() {
                deletes.push((from..segment.start, String::new()));
                from = segment.end;
            }
        }
        deletes.push((from..self.whole.end, String::new()));
        b.apply_edits(deletes)
    }
}

pub(crate) struct Review {
    pub(crate) tab: u64,
    source: Snapshot,
    stop: Arc<AtomicBool>,
    result: Option<Result<Vec<Conflict>, String>>,
    index: usize,
}
impl Drop for Review {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

impl App {
    pub(crate) fn review_conflicts(&mut self) {
        let Some(t) = self.tabs.get(self.current).filter(|t| t.page.is_none()) else {
            self.notice("Open an editable text file to review conflicts.");
            return;
        };
        let source = t.buf.snapshot();
        let tab = t.id;
        let stop = Arc::new(AtomicBool::new(false));
        let task = source.clone();
        let token = stop.clone();
        let caret = t.buf.primary().head;
        if self.job(false, move || {
            let result = scan(task.rope(), &token);
            Box::new(move |app| {
                if let Some(r) = app.review.as_mut().filter(|r| Arc::ptr_eq(&r.stop, &token)) {
                    if let Ok(items) = &result
                        && !items.is_empty()
                    {
                        r.index = items.iter().position(|c| c.whole.end > caret).unwrap_or(0);
                        if let Some(t) = app.tabs.get_mut(app.current).filter(|t| {
                            t.id == tab
                                && task.rope().is_instance(t.buf.rope())
                                && t.buf.primary().head == caret
                        }) {
                            t.jump(items[r.index].whole.start);
                        }
                    }
                    r.result = Some(result);
                }
            })
        }) {
            self.review = Some(Review {
                tab,
                source,
                stop,
                result: None,
                index: 0,
            });
        }
    }
    pub(crate) fn conflict_bar(&mut self, ui: &mut egui::Ui, i: usize) {
        if i != self.current {
            return;
        }
        let t = &mut self.tabs[i];
        let Some(r) = self.review.as_mut().filter(|r| r.tab == t.id) else {
            if self.bottom == "Git"
                && t.page.is_none()
                && t.path.is_some()
                && self.tools.merge_path() == t.path
                && ui.button("Resolve conflicts in this buffer").clicked()
            {
                self.review_conflicts();
            }
            return;
        };
        let mut close = false;
        let mut rescan = false;
        let mut choice = None;
        ui.horizontal_wrapped(|ui|{
            if !r.source.rope().is_instance(t.buf.rope()){
                ui.label("Buffer changed");
                rescan=ui.button("Rescan conflicts").clicked();
            }else{
                match &r.result {
                    None=>{ui.label("Scanning for conflict markers…");}
                    Some(Err(e))=>{ui.label(e);}
                    Some(Ok(items)) if items.is_empty()=>{ui.label("No standard conflict blocks found. Review your work before saving and staging.");}
                    Some(Ok(items))=>{
                        ui.strong(format!("Conflict {} of {}",r.index+1,items.len()));
                        if items.len()>1 {
                            let prev=ui.button("Previous").clicked();
                            if ui.button("Next").clicked()||prev {
                                r.index=(r.index+if prev{items.len()-1}else{1})%items.len();
                                t.jump(items[r.index].whole.start);
                            }
                        }
                        let item=&items[r.index];
                        let line=t.buf.rope().char_to_line(item.whole.start)+1;
                        if ui.button(format!("Line {line}")).clicked(){t.jump(item.whole.start);}
                        for (label,pick) in [("Take ours",Choice::Ours),("Take theirs",Choice::Theirs),("Keep both",Choice::Both),("Take base",Choice::Base)]{
                            if matches!(pick,Choice::Base)&&item.base.is_none(){continue;}
                            if ui.button(label).on_hover_text("Edit this block only. Undo with Ctrl+Z. Save and stage separately.").clicked(){choice=Some(pick);}
                        }
                    }
                }
            }
            close=ui.button("Close review").clicked();
        });
        if let Some(pick) = choice
            && let Some(Ok(items)) = &r.result
        {
            let item = &items[r.index];
            if item.resolve(&mut t.buf, &r.source, pick) {
                t.jump(item.whole.start);
                rescan = true;
            } else {
                self.notice("Source changed. Rescan before choosing a side.");
            }
        }
        if close {
            self.review = None;
            self.focus();
        } else if rescan {
            self.review_conflicts();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocks(b: &Buffer) -> Vec<Conflict> {
        scan(b.rope(), &AtomicBool::new(false)).unwrap()
    }
    fn bytes(b: &Buffer) -> String {
        let mut raw = Vec::new();
        b.snapshot().write_to(&mut raw).unwrap();
        String::from_utf8(raw).unwrap()
    }

    #[test]
    fn diff3_preserves_line_endings_and_is_one_transaction() {
        let raw = "前\r\n<<<<<<< HEAD\n🦀\r\n||||||| 123\nold\n=======\r\nβ\n>>>>>>> other\n尾";
        for (pick, expected) in [
            (Choice::Ours, "🦀\r\n"),
            (Choice::Base, "old\n"),
            (Choice::Both, "🦀\r\nβ\n"),
            (Choice::Theirs, "β\n"),
        ] {
            let mut b = Buffer::new(raw);
            let source = b.snapshot();
            assert!(blocks(&b)[0].resolve(&mut b, &source, pick));
            assert_eq!(bytes(&b), format!("前\r\n{expected}尾"));
            assert!(blocks(&b).is_empty());
            assert!(b.dirty());
            assert!(b.undo());
            assert_eq!(bytes(&b), raw);
            assert!(!b.dirty());
            assert!(!b.undo());
            assert!(b.redo());
            assert_eq!(bytes(&b), format!("前\r\n{expected}尾"));
        }
    }

    #[test]
    fn independent_blocks_empty_side_and_custom_marker_width() {
        let a = "<<<<<<< local\n=======\nadded\n>>>>>>> remote\n";
        let z = "<<<<<<<<< local\nx\n=========\ny\n>>>>>>>>> remote";
        let mut b = Buffer::new(&format!("{a}middle\n{z}"));
        let source = b.snapshot();
        let items = blocks(&b);
        assert_eq!(items.len(), 2);
        assert!(!items[1].resolve(&mut b, &source, Choice::Base));
        assert!(items[1].resolve(&mut b, &source, Choice::Both));
        assert_eq!(bytes(&b), format!("{a}middle\nx\ny\n"));
        assert!(!items[0].resolve(&mut b, &source, Choice::Ours));
        let source = b.snapshot();
        assert!(blocks(&b)[0].resolve(&mut b, &source, Choice::Ours));
        assert_eq!(bytes(&b), "middle\nx\ny\n");
    }

    #[test]
    fn never_apply_a_stale_decision() {
        let mut b = Buffer::new("<<<<<<<\na\n=======\nb\n>>>>>>>\n");
        let source = b.snapshot();
        let decision = blocks(&b).remove(0);
        b.insert("edited\n");
        let before = bytes(&b);
        assert!(!decision.resolve(&mut b, &source, Choice::Theirs));
        assert_eq!(bytes(&b), before);
    }

    #[test]
    fn ambiguous_or_cancelled_scans_have_no_partial_results() {
        for tail in [
            "<<<<<<< a\n=======\n>>>>>>> b\n",
            "=======\n=======\n>>>>>>> b",
            ">>>>>>> b\n",
            "||||||| old\n||||||| old\n=======\n>>>>>>> b",
            "=======\nunfinished",
        ] {
            let b = Buffer::new(&format!("<<<<<<<\n=======\n>>>>>>>\n<<<<<<< a\n{tail}"));
            assert!(scan(b.rope(), &AtomicBool::new(false)).is_err());
        }
        let b = Buffer::new("header\n=======\n<<<<<<<word\n");
        assert!(blocks(&b).is_empty());
        assert!(scan(b.rope(), &AtomicBool::new(true)).is_err());
    }
}
