//! Asynchronous syntax and explicitly started developer services.
mod bsp;
mod dap;
mod document;
pub mod installed;
mod lsp;
mod operations;
mod panel;
mod progress;
pub use operations::FileChange;
mod profiles;
mod rpc;
mod session;
pub mod snippets;
mod syntax;
mod workspace;
use document::Doc;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
pub use syntax::{Kind, Span};

/// Stable language key used by both the launcher and local formatting rules.
pub fn language_id(path: &Path) -> &'static str {
    profiles::id(path)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Panel {
    Language,
    Debug,
    Build,
}
#[derive(Debug)]
pub enum Action {
    Review(Arc<Vec<editor_search::Source>>),
    Navigate {
        path: PathBuf,
        line: usize,
        column: usize,
    },
    Replace {
        path: PathBuf,
        revision: u64,
        text: String,
        stops: snippets::Stops,
    },
    Select {
        start: usize,
        end: usize,
    },
}

#[derive(Default)]
pub struct Language {
    doc: Option<Doc>,
    parser: Option<syntax::Background>,
    grammar_trust: bool,
    syntax: Arc<syntax::Syntax>,
    action: Option<Action>,
    services: panel::Services,
}
impl Language {
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        ctx: &egui::Context,
        root: &Path,
        trusted: bool,
        path: &Path,
        revision: u64,
        text: &ropey::Rope,
        cursor: usize,
    ) {
        let cursor = cursor.min(text.len_chars());
        let d = Doc {
            path: path.to_owned(),
            revision,
            text: text.clone(),
            cursor,
            anchor: cursor,
        };
        if self.grammar_trust != trusted || !self.doc.as_ref().is_some_and(|old| old.current(&d)) {
            self.grammar_trust = trusted;
            self.syntax = Arc::default();
            let parser = self
                .parser
                .get_or_insert_with(|| syntax::Background::new(ctx.clone()));
            parser.send(d.clone(), trusted);
        }
        if let Some(s) = self.parser.as_ref().and_then(|p| p.take(&d)) {
            self.syntax = s;
        }
        self.services.update(ctx, root, trusted, &d);
        self.doc = Some(d);
    }
    /// Only use the current parse tree. A stale cursor or a switched tab must
    /// never apply offsets from a different rope.
    pub fn expand(
        &self,
        text: &ropey::Rope,
        anchor: usize,
        cursor: usize,
    ) -> Option<(usize, usize)> {
        let mut doc = self.doc.clone()?;
        if !doc.text.is_instance(text) || anchor.max(cursor) > text.len_chars() {
            return None;
        }
        doc.anchor = anchor;
        doc.cursor = cursor;
        self.syntax.expansion(&doc)
    }
    pub fn set_anchor(&mut self, anchor: usize) {
        if let Some(d) = &mut self.doc {
            d.anchor = anchor.min(d.text.len_chars());
        }
    }
    pub fn file_change(&mut self, change: FileChange, directory: bool) {
        self.services.file_change(change, directory);
    }
    pub fn saved(&mut self, path: &Path) {
        self.services.saved(path);
    }
    pub fn suspend(&mut self) {
        self.services = Default::default();
    }
    pub fn action(&mut self) -> Option<Action> {
        self.action.take()
    }
    pub fn spans(&self, line: usize) -> &[Span] {
        if let Some(v) = self.services.semantic(line) {
            return v;
        }
        self.syntax
            .lines
            .get(&line)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
    pub fn fold_end(&self, line: usize) -> Option<usize> {
        self.syntax.folds.get(&line).copied()
    }
    pub fn show(&mut self, ui: &mut egui::Ui, panel: Panel) {
        let Some(doc) = self.doc.as_ref() else {
            ui.label("Open a source file first.");
            return;
        };
        if panel == Panel::Language {
            if !self.syntax.error.is_empty() {
                ui.colored_label(ui.visuals().warn_fg_color, &self.syntax.error);
            }
            if ui.button("Expand selection").clicked()
                && let Some((start, end)) = self.syntax.expansion(doc)
            {
                self.action = Some(Action::Select { start, end });
            }
            ui.collapsing(format!("Outline · {}", self.syntax.outline.len()), |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("symbols")
                    .max_height(180.)
                    .show(ui, |ui| {
                        for (start, end, name) in &self.syntax.outline {
                            if ui.selectable_label(false, name).clicked() {
                                self.action = Some(Action::Select {
                                    start: *start,
                                    end: *end,
                                });
                            }
                        }
                    });
            });
        }
        ui.separator();
        self.services.show(ui, panel, doc, &mut self.action);
    }
}

#[cfg(test)]
mod live;

/// Highlight a notebook block synchronously on a background worker.
/// Ranges are UTF-8 byte offsets within this block. Unsupported or oversized
/// blocks have no spans. One incremental parser is reused per worker.
pub fn highlight_block(extension: &str, text: &str) -> Vec<(std::ops::Range<usize>, Kind)> {
    if text.len() > document::MAX_SOURCE {
        return vec![];
    }
    let lang = extension.trim_start_matches('.').to_ascii_lowercase();
    let ext = match lang.as_str() {
        "rust" => "rs",
        "python" => "py",
        "c++" => "cpp",
        "kotlin" => "kt",
        "javascript" => "js",
        "typescript" => "ts",
        "javascriptreact" => "jsx",
        "typescriptreact" => "tsx",
        "markdown" => "md",
        "shellscript" | "shell" => "sh",
        other => other,
    };
    let doc = Doc {
        path: format!("block.{ext}").into(),
        revision: 0,
        text: ropey::Rope::from_str(text),
        cursor: 0,
        anchor: 0,
    };
    std::thread_local! {static HL:std::cell::RefCell<syntax::Highlighter>=Default::default();}
    let Ok(syntax) = HL.with(|hl| hl.borrow_mut().run(&doc, &|| false)) else {
        return vec![];
    };
    let mut output = Vec::new();
    for (row, spans) in syntax.lines {
        let pos = doc.text.line_to_char(row);
        for s in spans {
            output.push((
                doc.text.char_to_byte(pos + s.start)..doc.text.char_to_byte(pos + s.end),
                s.kind,
            ));
        }
    }
    output
}
