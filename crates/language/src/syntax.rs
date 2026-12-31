use crate::{
    document::{Doc, MAX_SOURCE, delta},
    profiles,
};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tree_sitter::{
    InputEdit, Language, Parser, Point, Query, QueryCursor, StreamingIterator, Tree,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum Kind {
    Keyword,
    Comment,
    String,
    Number,
    Type,
    Function,
    Variable,
    Operator,
    Constant,
    Property,
    Tag,
    Other,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
}

pub(crate) type Lines = BTreeMap<usize, Vec<Span>>;
#[derive(Default)]
pub(crate) struct Syntax {
    pub lines: Lines,
    pub outline: Vec<(usize, usize, String)>,
    pub folds: BTreeMap<usize, usize>,
    pub error: String,
    tree: Option<Tree>,
}
impl Syntax {
    pub fn expansion(&self, doc: &Doc) -> Option<(usize, usize)> {
        let start = doc.text.char_to_byte(doc.cursor.min(doc.anchor));
        let end = doc.text.char_to_byte(doc.cursor.max(doc.anchor));
        let mut node = self
            .tree
            .as_ref()?
            .root_node()
            .named_descendant_for_byte_range(start, end)?;
        while node.start_byte() == start && node.end_byte() == end {
            node = node.parent()?
        }
        Some((
            doc.text.byte_to_char(node.start_byte()),
            doc.text.byte_to_char(node.end_byte()),
        ))
    }
}

pub(crate) fn classify(name: &str) -> Kind {
    match name.split('.').next().unwrap_or("") {
        "keyword" | "conditional" | "repeat" | "exception" | "include" | "preproc" | "modifier"
        | "storageclass" | "directive" => Kind::Keyword,
        "comment" | "documentation" => Kind::Comment,
        "escape" | "string" | "character" | "text" | "markup" => Kind::String,
        "number" | "float" | "integer" => Kind::Number,
        "class" | "enum" | "struct" | "interface" | "type" | "typeParameter" | "namespace"
        | "constructor" | "module" => Kind::Type,
        "function" | "method" | "macro" | "decorator" => Kind::Function,
        "variable" | "parameter" | "label" => Kind::Variable,
        "operator" | "punctuation" => Kind::Operator,
        "constant" | "boolean" | "enumMember" => Kind::Constant,
        "property" | "field" | "attribute" | "key" => Kind::Property,
        "tag" | "title" => Kind::Tag,
        _ => Kind::Other,
    }
}

fn grammar(id: &str) -> Option<(Language, String)> {
    let js = tree_sitter_javascript::HIGHLIGHT_QUERY;
    let jsx = tree_sitter_javascript::JSX_HIGHLIGHT_QUERY;
    let ts = tree_sitter_typescript::HIGHLIGHTS_QUERY;
    let (language,query)=match id {
        "rust"=>(tree_sitter_rust::LANGUAGE,tree_sitter_rust::HIGHLIGHTS_QUERY.to_owned()),
        "python"=>(tree_sitter_python::LANGUAGE,tree_sitter_python::HIGHLIGHTS_QUERY.to_owned()),
        "java"=>(tree_sitter_java::LANGUAGE,tree_sitter_java::HIGHLIGHTS_QUERY.to_owned()),
        "c"=>(tree_sitter_c::LANGUAGE,tree_sitter_c::HIGHLIGHT_QUERY.to_owned()),
        "cpp"=>(tree_sitter_cpp::LANGUAGE,format!("{}\n{}",tree_sitter_c::HIGHLIGHT_QUERY,tree_sitter_cpp::HIGHLIGHT_QUERY)),
        "swift"=>(tree_sitter_swift::LANGUAGE,tree_sitter_swift::HIGHLIGHTS_QUERY.to_owned()),
        "go"=>(tree_sitter_go::LANGUAGE,tree_sitter_go::HIGHLIGHTS_QUERY.to_owned()),
        "kotlin"=>(tree_sitter_kotlin_ng::LANGUAGE,r#"
          [(line_comment) (block_comment)] @comment
          [(character_literal) (string_literal) (multiline_string_literal)] @string
          [(float_literal) (number_literal)] @number
          ["fun" "class" "val" "var" "if" "else" "return" "when" "object" "package" "import" "for" "while"] @keyword
          (function_declaration (identifier) @function)
          (class_declaration (identifier) @type)
          (user_type (identifier) @type)
        "#.to_owned()),
        "javascript"|"javascriptreact"=>(tree_sitter_javascript::LANGUAGE,format!("{js}\n{jsx}")),
        "typescript"=>(tree_sitter_typescript::LANGUAGE_TYPESCRIPT,format!("{js}\n{ts}")),
        "typescriptreact"=>(tree_sitter_typescript::LANGUAGE_TSX,format!("{js}\n{ts}\n{jsx}")),
        "css"=>(tree_sitter_css::LANGUAGE,tree_sitter_css::HIGHLIGHTS_QUERY.to_owned()),
        "html"=>(tree_sitter_html::LANGUAGE,tree_sitter_html::HIGHLIGHTS_QUERY.to_owned()),
        "json"=>(tree_sitter_json::LANGUAGE,tree_sitter_json::HIGHLIGHTS_QUERY.to_owned()),
        "markdown"=>(tree_sitter_md::LANGUAGE,tree_sitter_md::HIGHLIGHT_QUERY_BLOCK.to_owned()),
        "yaml"=>(tree_sitter_yaml::LANGUAGE,tree_sitter_yaml::HIGHLIGHTS_QUERY.to_owned()),
        "toml"=>(tree_sitter_toml_ng::LANGUAGE,tree_sitter_toml_ng::HIGHLIGHTS_QUERY.to_owned()),
        "shellscript"=>(tree_sitter_bash::LANGUAGE,tree_sitter_bash::HIGHLIGHT_QUERY.to_owned()),
        "sql"=>(tree_sitter_sequel::LANGUAGE,tree_sitter_sequel::HIGHLIGHTS_QUERY.to_owned()),
        _=>return None,
    };
    Some((language.into(), query))
}

fn point(src: &str, b: usize) -> Point {
    let prev = &src.as_bytes()[..b];
    Point::new(
        prev.iter().filter(|&&c| c == b'\n').count(),
        prev.len() - prev.iter().rposition(|&c| c == b'\n').map_or(0, |p| p + 1),
    )
}

pub(crate) struct Grammar {
    parser: Parser,
    query: Query,
}
impl Grammar {
    fn new(id: &str) -> Result<Self, String> {
        let (lang, query) = grammar(id).ok_or("No grammar configured")?;
        Self::from_language(lang, &query, id)
    }
    pub(crate) fn from_language(lang: Language, query: &str, id: &str) -> Result<Self, String> {
        let mut parser = Parser::new();
        parser.set_language(&lang).map_err(|e| e.to_string())?;
        let query = Query::new(&lang, query).map_err(|e| format!("{id} grammar: {e}"))?;
        Ok(Self { parser, query })
    }
    pub(crate) fn parse(
        &mut self,
        src: &str,
        previous: Option<&Tree>,
        stop: &dyn Fn() -> bool,
    ) -> Option<Tree> {
        self.parser.reset();
        self.parser.parse_with_options(
            &mut |offset, _| src.as_bytes().get(offset..).unwrap_or_default(),
            previous,
            Some(tree_sitter::ParseOptions::new().progress_callback(&mut |_| stop())),
        )
    }

    pub(crate) fn captures(
        &self,
        src: &str,
        tree: &Tree,
        base: usize,
        stop: &dyn Fn() -> bool,
        raw: &mut Vec<(usize, usize, Kind)>,
    ) {
        let mut cur = QueryCursor::new();
        cur.set_match_limit(1024);
        let mut cancelled = |_: &tree_sitter::QueryCursorState| stop();
        let options = tree_sitter::QueryCursorOptions::new().progress_callback(&mut cancelled);
        let mut captures =
            cur.captures_with_options(&self.query, tree.root_node(), src.as_bytes(), options);
        while raw.len() < 100_000 {
            let Some((m, i)) = captures.next() else {
                break;
            };
            let c = m.captures[*i];
            let kind = classify(self.query.capture_names()[c.index as usize]);
            if kind != Kind::Other
                && !c.node.is_missing()
                && c.node.start_byte() < c.node.end_byte()
            {
                raw.push((base + c.node.start_byte(), base + c.node.end_byte(), kind));
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Highlighter {
    parser: Option<(&'static str, Grammar)>,
    previous: Option<(PathBuf, String, Tree)>,
}

fn injection<'a>(
    node: tree_sitter::Node<'a>,
    src: &str,
) -> Option<(&'static str, tree_sitter::Node<'a>)> {
    match node.kind() {
        "raw_text" => match node.parent()?.kind() {
            "script_element" => Some(("javascript", node)),
            "style_element" => Some(("css", node)),
            _ => None,
        },
        "code_fence_content" => {
            let mut prev = node.prev_named_sibling()?;
            for _ in 0..3 {
                if prev.kind() == "info_string" {
                    break;
                }
                prev = prev.prev_named_sibling()?;
            }
            let tag = src.get(prev.byte_range())?.split_whitespace().next()?;
            let id = match tag {
                "rust" => "rust",
                "python" => "python",
                "javascript" => "javascript",
                "typescript" => "typescript",
                "bash" => "shellscript",
                _ => profiles::id(std::path::Path::new(&format!("file.{tag}"))),
            };
            Some((id, node))
        }
        _ => None,
    }
}

impl Highlighter {
    pub fn run(&mut self, doc: &Doc, cancel: &dyn Fn() -> bool) -> Result<Syntax, String> {
        if doc.text.len_bytes() > MAX_SOURCE {
            return Err("Syntax disabled above 2 MiB".into());
        }
        let id = profiles::id(&doc.path);
        if id == "plaintext" {
            self.previous = None;
            return Ok(Syntax::default());
        }
        if self.parser.as_ref().map(|p| p.0) != Some(id) {
            self.previous = None;
            self.parser = Some((id, Grammar::new(id)?));
        }
        let g = &mut self.parser.as_mut().unwrap().1;
        let src = doc.text.to_string();
        let deadline = Instant::now() + Duration::from_secs(2);
        let stop = || cancel() || Instant::now() >= deadline;
        let prev = self.previous.take().and_then(|(path, old, mut tree)| {
            if path != doc.path {
                return None;
            }
            let (a, b, c) = delta(&old, &src);
            tree.edit(&InputEdit {
                start_byte: a,
                old_end_byte: b,
                new_end_byte: c,
                start_position: point(&old, a),
                old_end_position: point(&old, b),
                new_end_position: point(&src, c),
            });
            Some(tree)
        });
        let tree = g
            .parse(&src, prev.as_ref(), &stop)
            .ok_or("Parsing cancelled or exceeded budget")?;
        let mut raw = Vec::new();
        g.captures(&src, &tree, 0, &stop, &mut raw);
        let mut output = Syntax::default();
        let mut cur = tree.walk();
        let mut embedded: BTreeMap<&'static str, Grammar> = BTreeMap::new();
        let mut remaining_injections = 64;
        'walk: loop {
            let n = cur.node();
            if stop() {
                return Err("Syntax budget exceeded".into());
            }
            if n.is_named() {
                let name = n.kind();
                let a = n.start_position().row;
                let b = n.end_position().row;
                if a + 1 < b && n.parent().is_some() && output.folds.len() < 32_768 {
                    output.folds.entry(a).or_insert(b);
                }
                if output.outline.len() < 2048
                    && (name.ends_with("_definition")
                        || name.ends_with("_declaration")
                        || name.ends_with("_item")
                        || matches!(name, "method" | "class" | "function"))
                    && let Some(label) = n.child_by_field_name("name")
                    && let Some(text) = src.get(label.byte_range())
                    && text.len() < 256
                {
                    output.outline.push((
                        doc.text.byte_to_char(label.start_byte()),
                        doc.text.byte_to_char(label.end_byte()),
                        text.to_string(),
                    ));
                }
                if remaining_injections > 0
                    && let Some((sub, node)) = injection(n, &src)
                    && sub != "plaintext"
                    && let Some(code) = src.get(node.byte_range())
                {
                    remaining_injections -= 1;
                    if let std::collections::btree_map::Entry::Vacant(e) = embedded.entry(sub) {
                        e.insert(Grammar::new(sub)?);
                    }
                    let child = embedded.get_mut(sub).unwrap();
                    if let Some(subtree) = child.parse(code, None, &stop) {
                        raw.retain(|(s, e, _)| *e <= node.start_byte() || *s >= node.end_byte());
                        child.captures(code, &subtree, node.start_byte(), &stop, &mut raw);
                    }
                }
            }
            if cur.goto_first_child() {
                continue;
            }
            while !cur.goto_next_sibling() {
                if !cur.goto_parent() {
                    break 'walk;
                }
            }
        }
        drop(cur);
        output.lines = render_spans(doc, &src, raw, &stop)?;
        self.previous = Some((doc.path.clone(), src, tree.clone()));
        output.tree = Some(tree);
        Ok(output)
    }
}

pub(crate) fn render_spans(
    doc: &Doc,
    src: &str,
    mut raw: Vec<(usize, usize, Kind)>,
    stop: &dyn Fn() -> bool,
) -> Result<Lines, String> {
    let mut lines = Lines::default();
    // Prefer specific classifications over generic identifiers and keep spans disjoint.
    raw.sort_by_key(|&(a, b, k)| (a, k == Kind::Variable, b));
    let mut end = 0;
    let mut budget = 120_000;
    for (a, b, kind) in raw {
        if a < end
            || a >= b
            || b > src.len()
            || !src.is_char_boundary(a)
            || !src.is_char_boundary(b)
        {
            continue;
        }
        if stop() {
            return Err("Syntax budget exceeded".into());
        }
        end = b;
        let start_char = doc.text.byte_to_char(a);
        let end_char = doc.text.byte_to_char(b);
        for row in doc.text.byte_to_line(a)..=doc.text.byte_to_line(b) {
            if budget == 0 {
                break;
            }
            let offset = doc.text.line_to_char(row);
            let start = start_char.saturating_sub(offset);
            let mut last = doc.text.line_to_char(row + 1);
            if row + 1 < doc.text.len_lines() {
                last -= 1;
            }
            let last = last.min(end_char).saturating_sub(offset);
            if start < last {
                lines.entry(row).or_default().push(Span {
                    start,
                    end: last,
                    kind,
                });
                budget -= 1;
            }
        }
    }
    Ok(lines)
}

pub(crate) struct Background {
    input: crossbeam_channel::Sender<(Doc, bool, u64)>,
    pending: crossbeam_channel::Receiver<(Doc, bool, u64)>,
    results: crossbeam_channel::Receiver<(Doc, Arc<Syntax>)>,
    generation: Arc<std::sync::atomic::AtomicU64>,
}
impl Background {
    pub fn new(ctx: egui::Context) -> Self {
        let (tx, rx) = crossbeam_channel::bounded::<(Doc, bool, u64)>(1);
        let (done, results) = crossbeam_channel::bounded(1);
        let pending = rx.clone();
        let stale = results.clone();
        let generation = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let key = generation.clone();
        std::thread::spawn(move || {
            let mut h = Highlighter::default();
            while let Ok((doc, trusted, started)) = rx.recv() {
                let cancelled = || started != key.load(std::sync::atomic::Ordering::Acquire);
                if cancelled() {
                    continue;
                }
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if trusted && let Some(result) = crate::installed::highlight(&doc, &cancelled)?
                    {
                        return Ok(result);
                    }
                    h.run(&doc, &cancelled)
                }));
                if cancelled() {
                    continue;
                }
                let syntax = match outcome {
                    Ok(Ok(v)) => v,
                    Ok(Err(error)) => Syntax {
                        error,
                        ..Default::default()
                    },
                    Err(_) => {
                        h = Highlighter::default();
                        Syntax {
                            error: "Syntax worker recovered from a parser panic".into(),
                            ..Default::default()
                        }
                    }
                };
                let _ = stale.try_recv();
                if done.try_send((doc, Arc::new(syntax))).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self {
            input: tx,
            pending,
            results,
            generation,
        }
    }
    pub fn send(&self, doc: Doc, trusted: bool) {
        // Stamp work before enqueue. Revoking trust drops this worker and
        // invalidates its queued document even if the receiver starts late.
        let started = self
            .generation
            .fetch_add(1, std::sync::atomic::Ordering::Release)
            .wrapping_add(1);
        let _ = self.pending.try_recv();
        let _ = self.input.try_send((doc, trusted, started));
    }
    pub fn take(&self, current: &Doc) -> Option<Arc<Syntax>> {
        let (old, value) = self.results.try_recv().ok()?;
        old.current(current).then_some(value)
    }
}
impl Drop for Background {
    fn drop(&mut self) {
        self.generation
            .fetch_add(1, std::sync::atomic::Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::fixture;
    #[test]
    fn grammar_fixtures() {
        let mut issues = Vec::new();
        for (ext, src) in [
            ("rs", "fn main() {}"),
            ("go", "package main\nfunc main() {}\n"),
            ("py", "def square(x): return x*x\n"),
            ("c", "int main(void){return 0;}"),
            ("cpp", "class Widget { public: int count; };"),
            ("java", "class A { int answer = 42; }"),
            ("kt", "fun main() { println(42) }"),
            ("swift", "let value = 42\n"),
            ("js", "function sum(a,b) { return a+b; }"),
            ("ts", "let x: number = 3;"),
            ("jsx", "const root = <p>Hello</p>;"),
            ("tsx", "const root: JSX.Element = <p>Hello</p>;"),
            ("css", "body { color: red; }"),
            ("html", "<script>let x = 123;</script>"),
            ("json", "{\"ok\": true}"),
            ("toml", "[main]\nok = true\n"),
            ("yaml", "ok: true\n"),
            ("md", "# Heading\n"),
            ("sh", "echo 'hello'\n"),
            ("sql", "SELECT id FROM users;"),
        ] {
            let mut d = fixture(src);
            d.path = format!("test.{ext}").into();
            match Highlighter::default().run(&d, &|| false) {
                Err(e) => issues.push(format!("{ext}: {e}")),
                Ok(s) if s.lines.is_empty() => issues.push(format!("{ext}: no spans")),
                Ok(s) if s.tree.as_ref().unwrap().root_node().has_error() => {
                    issues.push(format!("{ext}: parse error"))
                }
                Ok(s) if ext == "html" && !s.lines[&0].iter().any(|s| s.kind == Kind::Number) => {
                    issues.push("Missing injection".into())
                }
                _ => (),
            }
        }
        assert!(issues.is_empty(), "{issues:#?}");
    }
    #[test]
    fn incremental_matches_fresh_and_multiline_chars() {
        let mut h = Highlighter::default();
        let mut d = fixture("fn demo() { /* ①\n🌈 */ }\n");
        let old = h.run(&d, &|| false).unwrap();
        assert_eq!(old.lines[&1][0].end, 4);
        d.text.insert(3, "new_");
        let edited = h.run(&d, &|| false).unwrap();
        let fresh = Highlighter::default().run(&d, &|| false).unwrap();
        assert_eq!(edited.lines, fresh.lines);
        assert_eq!(edited.outline[0].2, "new_demo");
        assert!(edited.expansion(&d).is_some());
    }
}
