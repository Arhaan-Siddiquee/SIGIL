//! Plain-text Org and fenced Markdown notebooks. Parsing is side-effect free.
//! Only explicitly approved invocations cross into the process or output layer.
mod runtime;
mod ui;
use editor_buffer::Selection;
pub use runtime::{Runtime, execute, write_new};
use std::{
    collections::{BTreeMap, HashMap},
    ops::Range,
    path::PathBuf,
};
pub use ui::Notebook;

const MAX_SOURCE: usize = 2 * 1024 * 1024;
const MAX_BLOCKS: usize = 512;
#[derive(Clone, Debug)]
pub struct Block {
    pub name: Option<String>,
    pub language: String,
    pub source: String,
    pub tangle: Option<PathBuf>,
    pub span: Range<usize>,
    pub results: Range<usize>,
    pub output: String,
    markdown: bool,
    newline: bool,
    noweb: bool,
}
impl Block {
    pub fn result_edit(&self, result: &str) -> (Range<usize>, String) {
        let mut text = if self.newline {
            String::new()
        } else {
            "\n".into()
        };
        let (marker, prefix) = if self.markdown {
            ("> **Results**\n", ">     ")
        } else {
            ("#+RESULTS:\n", ": ")
        };
        text.push_str(marker);
        for line in result.lines() {
            text.push_str(prefix);
            text.push_str(&line.replace(['\r', '\0'], ""));
            text.push('\n');
        }
        (self.results.clone(), text)
    }
}

#[derive(Clone, Debug)]
pub enum Kind {
    Heading {
        level: usize,
        title: String,
        todo: Option<(Range<usize>, bool)>,
    },
    Checkbox {
        mark: usize,
        checked: bool,
        label: String,
    },
    Link {
        target: String,
        label: String,
    },
    Metadata,
    Table,
    List,
    Text,
    Code(usize),
}
#[derive(Clone, Debug)]
pub struct Row {
    pub line: usize,
    pub pos: usize,
    pub text: String,
    pub kind: Kind,
}
#[derive(Clone, Debug, Default)]
pub struct Document {
    pub rows: Vec<Row>,
    pub blocks: Vec<Block>,
    names: HashMap<String, usize>,
}

fn prose(line: &str, pos: usize) -> Kind {
    let s = line.trim_start();
    let start = pos + line.chars().count() - s.chars().count();
    for marker in ['*', '#'] {
        let level = s.chars().take_while(|&c| c == marker).count();
        if level > 0
            && let Some(title) = s[level..].strip_prefix(' ')
        {
            let p = start + level + 1;
            let todo = if title.starts_with("TODO ") {
                Some((p..p + 4, false))
            } else if title.starts_with("DONE ") {
                Some((p..p + 4, true))
            } else {
                None
            };
            let title = if todo.is_some() { &title[5..] } else { title };
            return Kind::Heading {
                level,
                title: title.into(),
                todo,
            };
        }
    }
    for marker in ["- ", "+ ", "* "] {
        if let Some(value) = s.strip_prefix(marker) {
            if ["[ ]", "[X]", "[x]"]
                .iter()
                .any(|prefix| value.starts_with(prefix))
            {
                return Kind::Checkbox {
                    mark: start + 3,
                    checked: !value.starts_with("[ ]"),
                    label: value[3..].trim_start().into(),
                };
            }
            return Kind::List;
        }
    }
    if s.starts_with("#+") || s.starts_with(':') && s.ends_with(':') {
        return Kind::Metadata;
    }
    if s.starts_with('|') {
        return Kind::Table;
    }
    if let Some((_, tail)) = s.split_once("[[")
        && let Some((link, _)) = tail.split_once("]]")
    {
        let (target, label) = link.split_once("][").unwrap_or((link, link));
        return Kind::Link {
            target: target.to_owned(),
            label: label.to_owned(),
        };
    }
    if let Some((_, tail)) = s.split_once('[')
        && let Some((label, rest)) = tail.split_once("](")
        && let Some((target, _)) = rest.split_once(')')
    {
        return Kind::Link {
            target: target.to_owned(),
            label: label.to_owned(),
        };
    }
    Kind::Text
}

impl Document {
    /// All spans are Unicode scalar offsets into the original LF-normalized buffer.
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.len() > MAX_SOURCE {
            return Err("Notebook view is limited to 2 MiB".into());
        }
        let mut lines = Vec::new();
        let mut pos = 0;
        for line in text.split_inclusive('\n') {
            if lines.len() >= 65536 {
                return Err("Notebook exceeds 65,536 lines".into());
            }
            lines.push((pos, line.trim_end_matches('\n')));
            pos += line.chars().count();
        }
        let mut doc = Self::default();
        let mut i = 0;
        let mut pending = None;
        while i < lines.len() {
            let (start, line) = lines[i];
            let trim = line.trim();
            let lower = trim.to_ascii_lowercase();
            if lower.starts_with("#+name:") {
                pending = Some(trim[7..].trim().to_owned());
            }
            let fence = trim.starts_with("\x60\x60\x60");
            if !fence && !lower.starts_with("#+begin_src ") {
                doc.rows.push(Row {
                    line: i,
                    pos: start,
                    text: line.into(),
                    kind: prose(line, start),
                });
                i += 1;
                continue;
            }
            if doc.blocks.len() >= MAX_BLOCKS {
                return Err("Too many source blocks".into());
            }
            let mut args = trim[if fence { 3 } else { 11 }..].split_whitespace();
            let language = args.next().unwrap_or("text").to_ascii_lowercase();
            let mut name = pending.take().filter(|s| !s.is_empty());
            let mut tangle = None;
            let mut noweb = false;
            while let Some(key) = args.next() {
                let (key, val) = if let Some(kv) = key.split_once('=') {
                    kv
                } else if let Some(key) = key.strip_prefix(':') {
                    (key, args.next().unwrap_or_default())
                } else {
                    continue;
                };
                match key {
                    "name" => name = Some(val.to_owned()),
                    "tangle" if !matches!(val, "" | "no" | "yes") => {
                        tangle = Some(PathBuf::from(val))
                    }
                    "noweb" => noweb = matches!(val, "yes" | "true"),
                    _ => {}
                }
            }
            if let Some(n) = &name
                && doc.names.insert(n.clone(), doc.blocks.len()).is_some()
            {
                return Err(format!("Duplicate block name {n}"));
            }
            let line_number = i;
            let mut source = String::new();
            i += 1;
            while i < lines.len() {
                let row = lines[i].1;
                if if fence {
                    row.trim() == "\x60\x60\x60"
                } else {
                    row.trim().eq_ignore_ascii_case("#+end_src")
                } {
                    break;
                }
                source.push_str(row);
                source.push('\n');
                i += 1;
            }
            if i == lines.len() {
                return Err(format!("Unclosed source block on line {}", line_number + 1));
            }
            i += 1;
            let end = lines.get(i).map_or(pos, |r| r.0);
            let mut output = String::new();
            let (marker, prefix) = if fence {
                ("> **Results**", ">     ")
            } else {
                ("#+RESULTS:", ": ")
            };
            if i < lines.len() && lines[i].1.trim().eq_ignore_ascii_case(marker) {
                i += 1;
                while i < lines.len() {
                    let Some(value) = lines[i].1.strip_prefix(prefix) else {
                        break;
                    };
                    output.push_str(value);
                    output.push('\n');
                    i += 1;
                }
            }
            let results = end..lines.get(i).map_or(pos, |r| r.0);
            doc.rows.push(Row {
                line: line_number,
                pos: start,
                text: String::new(),
                kind: Kind::Code(doc.blocks.len()),
            });
            doc.blocks.push(Block {
                language,
                name,
                source,
                tangle,
                span: start..end,
                results,
                output,
                markdown: fence,
                newline: end < pos || text.ends_with('\n'),
                noweb,
            });
        }
        Ok(doc)
    }
    pub fn selected(&self, selections: &[Selection]) -> Vec<usize> {
        self.blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| {
                selections.iter().any(|s| {
                    if s.is_empty() {
                        b.span.contains(&s.head)
                    } else {
                        s.start() < b.span.end && s.end() > b.span.start
                    }
                })
            })
            .map(|(i, _)| i)
            .collect()
    }
    pub fn expanded(&self, index: usize) -> Result<String, String> {
        let mut text = String::new();
        self.expand(index, &mut vec![], &mut text, "", false, &mut 4096)?;
        Ok(text)
    }
    fn expand(
        &self,
        i: usize,
        stack: &mut Vec<usize>,
        text: &mut String,
        indent: &str,
        referenced: bool,
        budget: &mut usize,
    ) -> Result<(), String> {
        if stack.contains(&i) || stack.len() >= 32 {
            return Err("Cyclic or too-deep noweb expansion".into());
        }
        if *budget == 0 {
            return Err("Too many source references".into());
        }
        *budget -= 1;
        let block = self.blocks.get(i).ok_or("Invalid block index")?;
        stack.push(i);
        for line in block.source.lines() {
            if text.len() + indent.len() + line.len() + 1 > MAX_SOURCE {
                return Err("Expanded code exceeds 2 MiB".into());
            }
            if (block.noweb || referenced)
                && let Some(name) = line
                    .trim()
                    .strip_prefix("<<")
                    .and_then(|s| s.strip_suffix(">>"))
            {
                let idx = *self
                    .names
                    .get(name)
                    .ok_or_else(|| format!("Missing block {name}"))?;
                let prefix = &line[..line.len() - line.trim_start().len()];
                self.expand(idx, stack, text, &format!("{indent}{prefix}"), true, budget)?;
            } else {
                text.push_str(indent);
                text.push_str(line);
                text.push('\n');
            }
        }
        stack.pop();
        Ok(())
    }
    pub fn tangle(&self) -> Result<BTreeMap<PathBuf, String>, String> {
        let mut files = BTreeMap::<PathBuf, String>::new();
        let mut total = 0;
        for (i, b) in self.blocks.iter().enumerate() {
            if let Some(path) = &b.tangle {
                runtime::safe_name(path)?;
                let source = self.expanded(i)?;
                total += source.len();
                if total > MAX_SOURCE {
                    return Err("Tangled code exceeds 2 MiB".into());
                }
                files.entry(path.clone()).or_default().push_str(&source);
            }
        }
        if files.is_empty() {
            return Err("Use :tangle relative/path.ext on a source block".into());
        }
        Ok(files)
    }
    pub fn markdown(&self) -> String {
        let mut out = String::new();
        let mut table = false;
        for row in &self.rows {
            let next = matches!(row.kind, Kind::Table);
            if table != next {
                out.push('\n')
            }
            table = next;
            let text = match &row.kind {
                Kind::Heading { level, title, todo } => format!(
                    "{} {}{}",
                    "#".repeat((*level).min(6)),
                    todo.as_ref()
                        .map_or("", |(_, done)| if *done { "DONE " } else { "TODO " }),
                    title
                ),
                Kind::Code(i) => {
                    let b = &self.blocks[*i];
                    let fence = "\x60".repeat(
                        (b.source
                            .lines()
                            .map(|l| l.trim_start().chars().take_while(|&c| c == '\x60').count())
                            .max()
                            .unwrap_or(0)
                            + 1)
                        .max(3),
                    );
                    let mut result = format!("\n{fence}{}\n{}{fence}\n", b.language, b.source);
                    for line in b.output.lines() {
                        result.push_str(&format!("    {line}\n"))
                    }
                    result
                }
                Kind::Link { target, label } => row
                    .text
                    .replace(
                        &format!("[[{target}][{label}]]"),
                        &format!("[{label}]({target})"),
                    )
                    .replace(&format!("[[{target}]]"), &format!("[{label}]({target})")),
                Kind::Table if row.text.contains("-+-") => row.text.replace("-+-", "-|-"),
                Kind::Metadata => format!("> {}", row.text),
                _ => row.text.clone(),
            };
            out.push_str(&text);
            out.push('\n')
        }
        out
    }
    pub fn html(&self) -> String {
        use pulldown_cmark::{Event, Options, Parser, html};
        let mut out="<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; base-uri 'none'; form-action 'none'\"><title>Notebook</title></head><body>".to_string();
        let md = self.markdown();
        let events = Parser::new_ext(&md, Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS).map(
            |e| match e {
                Event::Html(t) | Event::InlineHtml(t) => Event::Text(t),
                other => other,
            },
        );
        html::push_html(&mut out, events);
        out.push_str("</body></html>\n");
        out
    }
}
