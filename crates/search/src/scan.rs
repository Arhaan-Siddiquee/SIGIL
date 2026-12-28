use super::*;
use globset::{Glob, GlobSet, GlobSetBuilder};
use ignore::WalkBuilder;
use regex::RegexBuilder;
use std::collections::BTreeMap;
use tree_sitter::{Language, Parser, Query, QueryCursor, StreamingIterator};

pub const FILE_LIMIT: u64 = 2 * 1024 * 1024;
const TOTAL_LIMIT: usize = 32 * 1024 * 1024;
const HIT_LIMIT: usize = 4096;
const FILE_COUNT: usize = 512;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Mode {
    #[default]
    Literal,
    Regex,
    Rust,
    Python,
    JavaScript,
    TypeScript,
}
impl Mode {
    fn grammar(self) -> Option<(Language, &'static [&'static str])> {
        Some(match self {
            Self::Rust => (tree_sitter_rust::LANGUAGE.into(), &["rs"]),
            Self::Python => (tree_sitter_python::LANGUAGE.into(), &["py", "pyi"]),
            Self::JavaScript => (
                tree_sitter_javascript::LANGUAGE.into(),
                &["js", "cjs", "mjs", "jsx"],
            ),
            Self::TypeScript => (
                tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
                &["ts", "cts", "mts"],
            ),
            _ => return None,
        })
    }
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Options {
    pub query: String,
    pub mode: Mode,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub include: String,
    pub exclude: String,
}

#[derive(Clone, Default, Debug)]
pub struct Summary {
    pub files: usize,
    pub hits: usize,
    pub skipped: usize,
    pub truncated: bool,
}
struct Structural {
    extensions: &'static [&'static str],
    parser: Parser,
    query: Query,
    capture: u32,
}
impl Structural {
    fn ranges(&mut self, raw: &str, cancel: &AtomicBool, n: usize) -> Vec<Range<usize>> {
        self.parser.reset();
        let Some(tree) = self.parser.parse_with_options(
            &mut |offset, _| raw.as_bytes().get(offset..).unwrap_or_default(),
            None,
            Some(
                tree_sitter::ParseOptions::new()
                    .progress_callback(&mut |_| cancel.load(Ordering::Relaxed)),
            ),
        ) else {
            return Vec::new();
        };
        let mut cur = QueryCursor::new();
        cur.set_match_limit(1024);
        let mut stop = |_: &tree_sitter::QueryCursorState| cancel.load(Ordering::Relaxed);
        let mut matches = cur.captures_with_options(
            &self.query,
            tree.root_node(),
            raw.as_bytes(),
            tree_sitter::QueryCursorOptions::new().progress_callback(&mut stop),
        );
        let mut out = Vec::new();
        while out.len() < n {
            let Some((m, i)) = matches.next() else { break };
            let c = m.captures[*i];
            if c.index == self.capture && !c.node.is_missing() {
                out.push(c.node.byte_range());
            }
        }
        out
    }
}
fn globs(patterns: &str) -> Result<GlobSet, String> {
    let mut set = GlobSetBuilder::new();
    for pat in patterns.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        set.add(Glob::new(pat).map_err(|e| e.to_string())?);
    }
    set.build().map_err(|e| e.to_string())
}

fn checked_path(original: &Path, root: &Path, path: &Path) -> Result<PathBuf, String> {
    // Alias only the user-selected root (e.g. macOS /var -> /private/var).
    // Symlink traversal below that boundary still fails the exact path check.
    let joined = if let Ok(relative) = path.strip_prefix(original) {
        root.join(relative)
    } else if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    };
    let resolved = joined.canonicalize().map_err(|e| e.to_string())?;
    let rel = resolved
        .strip_prefix(root)
        .map_err(|_| "Path leaves the workspace")?;
    if resolved != joined
        || rel
            .components()
            .any(|c| c.as_os_str().eq_ignore_ascii_case(".git"))
    {
        return Err("Refusing a linked, unnormalized or Git-internal path".into());
    }
    Ok(resolved)
}

pub fn scan(
    root: &Path,
    options: &Options,
    cancel: &AtomicBool,
    mut emit: impl FnMut(Source) -> bool,
) -> Result<Summary, String> {
    if options.query.is_empty() || options.query.len() > 8192 {
        return Err("Enter 1 to 8192 query bytes".into());
    }
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    if !root.is_dir() {
        return Err("Open a workspace directory first".into());
    }
    let include = globs(&options.include)?;
    let exclude = globs(&options.exclude)?;
    let mut structural = None;
    let mut pattern = None;
    if let Some((lang, extensions)) = options.mode.grammar() {
        let mut parser = Parser::new();
        parser.set_language(&lang).map_err(|e| e.to_string())?;
        let query = Query::new(&lang, &options.query).map_err(|e| e.to_string())?;
        let capture = query
            .capture_index_for_name("match")
            .ok_or("Capture the desired node as @match")?;
        structural = Some(Structural {
            extensions,
            parser,
            query,
            capture,
        });
    } else {
        let mut expression = if options.mode == Mode::Regex {
            options.query.clone()
        } else {
            regex::escape(&options.query)
        };
        if options.whole_word {
            expression = format!(r"\b(?:{expression})\b")
        }
        pattern = Some(
            RegexBuilder::new(&expression)
                .case_insensitive(!options.case_sensitive)
                .multi_line(true)
                .size_limit(4 * 1024 * 1024)
                .build()
                .map_err(|e| e.to_string())?,
        );
    }
    let mut summary = Summary::default();
    let mut total = 0;
    for entry in WalkBuilder::new(&root)
        .require_git(false)
        .follow_links(false)
        .build()
    {
        if cancel.load(Ordering::Relaxed) {
            return Err("Search cancelled".into());
        }
        let Ok(entry) = entry else {
            summary.skipped += 1;
            continue;
        };
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        let path = entry.path();
        let relative = path.strip_prefix(&root).map_err(|e| e.to_string())?;
        if !include.is_empty() && !include.is_match(relative) || exclude.is_match(relative) {
            continue;
        }
        if let Some(s) = &structural
            && !path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| s.extensions.contains(&e))
        {
            continue;
        }
        let Ok(buffer) = Buffer::load_limited(path, FILE_LIMIT) else {
            summary.skipped += 1;
            continue;
        };
        if buffer.path() != Some(path) {
            summary.skipped += 1;
            continue;
        }
        let raw = buffer.rope().to_string();
        let budget = HIT_LIMIT - summary.hits;
        let mut ranges: Vec<_> = if let Some(p) = &pattern {
            p.find_iter(&raw)
                .take_while(|_| !cancel.load(Ordering::Relaxed))
                .take(budget)
                .map(|m| m.range())
                .collect()
        } else {
            structural.as_mut().unwrap().ranges(&raw, cancel, budget)
        };
        if ranges.is_empty() {
            continue;
        }
        ranges.sort_by_key(|r| (r.start, r.end));
        ranges.dedup();
        total += raw.len();
        if total > TOTAL_LIMIT || summary.files == FILE_COUNT {
            summary.truncated = true;
            break;
        }
        let hits = ranges
            .into_iter()
            .map(|r| buffer.rope().byte_to_char(r.start)..buffer.rope().byte_to_char(r.end))
            .collect::<Vec<_>>();
        summary.hits += hits.len();
        summary.files += 1;
        let capture = pattern.clone().filter(|_| options.mode == Mode::Regex);
        if !emit(Source::new(buffer, hits, capture)) {
            return Err("Search closed".into());
        }
        if summary.hits >= HIT_LIMIT {
            summary.truncated = true;
            break;
        }
    }
    Ok(summary)
}

/// References are scalar ranges in the same normalized text as the editor.
pub fn references(root: &Path, refs: Vec<(PathBuf, Range<usize>)>) -> Result<Vec<Source>, String> {
    let original_root = root;
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    if refs.len() > HIT_LIMIT {
        return Err("Too many references".into());
    }
    let mut groups = BTreeMap::<PathBuf, Vec<Range<usize>>>::new();
    for (path, r) in refs {
        groups
            .entry(checked_path(original_root, &root, &path)?)
            .or_default()
            .push(r)
    }
    let mut total = 0;
    let mut out = Vec::new();
    for (path, mut ranges) in groups {
        let buffer = Buffer::load_limited(&path, FILE_LIMIT).map_err(|e| e.to_string())?;
        total += buffer.rope().len_bytes();
        if total > TOTAL_LIMIT || out.len() >= FILE_COUNT {
            return Err("Reference budget exceeded".into());
        }
        if ranges
            .iter()
            .any(|r| r.start > r.end || r.end > buffer.rope().len_chars())
        {
            return Err("Reference range outside source".into());
        }
        ranges.sort_by_key(|r| (r.start, r.end));
        ranges.dedup();
        out.push(Source::new(buffer, ranges, None));
    }
    Ok(out)
}

/// Proposals must declare the exact original. Whole-file substitutions never
/// create paths or execute commands. They open in review with no writes.
pub fn proposals(
    root: &Path,
    edits: Vec<(PathBuf, String, String)>,
) -> Result<Vec<Source>, String> {
    let original_root = root;
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    if edits.len() > FILE_COUNT {
        return Err("Too many proposed files".into());
    }
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut total = 0;
    for (path, expected, proposed) in edits {
        let path = checked_path(original_root, &root, &path)?;
        if !seen.insert(path.clone()) {
            return Err("Duplicate file proposal".into());
        }
        let b = Buffer::load_limited(&path, FILE_LIMIT).map_err(|e| e.to_string())?;
        total += expected.len() + proposed.len();
        if total > TOTAL_LIMIT || proposed.len() as u64 > FILE_LIMIT || proposed.contains('\0') {
            return Err("Invalid or oversized proposal".into());
        }
        if *b.rope() != expected {
            return Err(format!("Stale proposal for {}", path.display()));
        }
        if proposed == expected {
            continue;
        }
        let proposed = proposed.replace("\r\n", "\n").replace('\r', "\n");
        let after = editor_buffer::Rope::from_str(&proposed);
        let diff = similar::TextDiff::configure()
            .timeout(std::time::Duration::from_millis(100))
            .diff_lines(&expected, &proposed);
        let mut changes = Vec::new();
        for op in diff
            .ops()
            .iter()
            .filter(|op| op.tag() != similar::DiffTag::Equal)
        {
            let prev = op.old_range();
            let next = op.new_range();
            let range = b.rope().line_to_char(prev.start)..b.rope().line_to_char(prev.end);
            let new = after.slice(after.line_to_char(next.start)..after.line_to_char(next.end));
            changes.push((range, new.to_string()));
            if changes.len() > HIT_LIMIT {
                return Err("Too many proposal hunks".into());
            }
        }
        if changes.is_empty() {
            continue;
        }
        let mut src = Source::new(b, changes.iter().map(|(r, _)| r.clone()).collect(), None);
        src.splice(changes)?;
        if src.live().rope() != &after {
            return Err("Could not safely map proposal hunks".into());
        }
        out.push(src)
    }
    Ok(out)
}

/// Bind protocol results on a worker to the very same source ropes used for
/// review, saving and undo. Refuse the full result on any invalid target.
pub fn mapped_sources<T>(
    root: &Path,
    groups: BTreeMap<PathBuf, Vec<T>>,
    resolve: impl Fn(&Path, &editor_buffer::Rope, &T) -> Result<(Range<usize>, Option<String>), String>,
) -> Result<Vec<Source>, String> {
    if groups.is_empty()
        || groups.len() > FILE_COUNT
        || groups.values().map(Vec::len).sum::<usize>() > HIT_LIMIT
    {
        return Err("Empty or oversized workspace result".into());
    }
    let canonical = root.canonicalize().map_err(|e| e.to_string())?;
    let mut seen = std::collections::HashSet::new();
    let mut total = 0;
    let mut out = Vec::new();
    for (path, items) in groups {
        // File URIs omit the Windows verbatim drive prefix. Only translate the
        // exact workspace root. Never resolve a remote or off-root URI first.
        #[cfg(windows)]
        let path = if let Some(disk) = canonical.to_str().and_then(|s| s.strip_prefix(r"\\?\"))
            && let Ok(relative) = path.strip_prefix(disk)
        {
            canonical.join(relative)
        } else {
            path
        };
        if !path.is_absolute()
            || !(path.starts_with(root) || path.starts_with(&canonical))
            || path
                .components()
                .any(|part| matches!(part, std::path::Component::ParentDir))
        {
            return Err("Expected a local path within the selected workspace".into());
        }
        let file = checked_path(root, &canonical, &path)?;
        if !seen.insert(file.clone()) {
            return Err("Duplicate file in workspace result".into());
        }
        let b = Buffer::load_limited(&file, FILE_LIMIT).map_err(|e| e.to_string())?;
        if b.path() != Some(&file) {
            return Err("The target changed while opening it".into());
        }
        total += b.rope().len_bytes();
        let mut ranges = Vec::new();
        let mut edits = Vec::new();
        for item in items {
            let (range, change) = resolve(&file, b.rope(), &item)?;
            if range.start > range.end || range.end > b.rope().len_chars() {
                return Err("Range outside workspace source".into());
            }
            if let Some(change) = change {
                total += change.len();
                edits.push((
                    range.clone(),
                    change.replace("\r\n", "\n").replace('\r', "\n"),
                ));
            }
            if total > TOTAL_LIMIT {
                return Err("Workspace result exceeds the review budget".into());
            }
            ranges.push(range);
        }
        if ranges.is_empty() {
            continue;
        }
        ranges.sort_by_key(|r| (r.start, r.end));
        ranges.dedup();
        let mut source = Source::new(b, ranges, None);
        if !edits.is_empty() {
            source.splice(edits)?;
        }
        out.push(source)
    }
    Ok(out)
}
