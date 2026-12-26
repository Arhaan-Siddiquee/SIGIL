use crate::{
    document::{Doc, MAX_SOURCE, change, delta, uri},
    session::{Patch, Pending, Result, Row, Worker, clip},
    syntax::{Lines, Span, classify},
};
use serde_json::{Value, json};
use std::{path::Path, sync::Arc};

// Label, request and matching server capability. The panel never offers a request
// the server didn't advertise.
pub(crate) const FEATURES: &[(&str, &str, &str)] = &[
    ("Complete", "textDocument/completion", "completionProvider"),
    ("Hover", "textDocument/hover", "hoverProvider"),
    (
        "Signature",
        "textDocument/signatureHelp",
        "signatureHelpProvider",
    ),
    (
        "Definition",
        "textDocument/definition",
        "definitionProvider",
    ),
    (
        "Declaration",
        "textDocument/declaration",
        "declarationProvider",
    ),
    (
        "Implementation",
        "textDocument/implementation",
        "implementationProvider",
    ),
    (
        "References",
        "textDocument/references",
        "referencesProvider",
    ),
    ("Rename", "textDocument/rename", "renameProvider"),
    (
        "Code actions",
        "textDocument/codeAction",
        "codeActionProvider",
    ),
    (
        "Format",
        "textDocument/formatting",
        "documentFormattingProvider",
    ),
    (
        "Format range",
        "textDocument/rangeFormatting",
        "documentRangeFormattingProvider",
    ),
    ("Inlay hints", "textDocument/inlayHint", "inlayHintProvider"),
    (
        "Semantic colors",
        "textDocument/semanticTokens/full",
        "semanticTokensProvider",
    ),
    (
        "File symbols",
        "textDocument/documentSymbol",
        "documentSymbolProvider",
    ),
    (
        "Workspace symbols",
        "workspace/symbol",
        "workspaceSymbolProvider",
    ),
    (
        "Call tree",
        "textDocument/prepareCallHierarchy",
        "callHierarchyProvider",
    ),
    (
        "Type tree",
        "textDocument/prepareTypeHierarchy",
        "typeHierarchyProvider",
    ),
    (
        "Diagnostics",
        "textDocument/diagnostic",
        "diagnosticProvider",
    ),
];
const TOKENS: &[&str] = &[
    "namespace",
    "type",
    "class",
    "enum",
    "interface",
    "struct",
    "typeParameter",
    "parameter",
    "variable",
    "property",
    "enumMember",
    "event",
    "function",
    "method",
    "macro",
    "keyword",
    "modifier",
    "comment",
    "string",
    "number",
    "regexp",
    "operator",
    "decorator",
];

fn list(v: &Value) -> &[Value] {
    match v {
        Value::Array(a) => a,
        Value::Null => &[],
        _ => std::slice::from_ref(v),
    }
}
fn str_at<'a>(v: &'a Value, s: &str) -> &'a str {
    v[s].as_str().unwrap_or_default()
}
fn folder(path: &Path) -> Result<Value> {
    Ok(json!({"uri":uri(path)?,"name":path.file_name().unwrap_or_default().to_string_lossy()}))
}

fn snippet(src: &str) -> Result<String> {
    // Text, numeric tab stops, escaped metacharacters, and flat defaults. Reject
    // transforms and variables rather than silently inserting malformed source.
    let mut out = String::new();
    let mut s = src.chars().peekable();
    while let Some(c) = s.next() {
        match c {
            '\\' => out.push(s.next().ok_or("Incomplete snippet escape")?),
            '$' if s.peek() == Some(&'{') => {
                s.next();
                let mut expr = String::new();
                loop {
                    match s.next().ok_or("Unclosed snippet")? {
                        '}' => break,
                        '$' | '{' => return Err("Nested snippets are unsupported".into()),
                        c => expr.push(c),
                    }
                }
                let (index, value) = expr.split_once(':').unwrap_or((&expr, ""));
                if index.parse::<u32>().is_err() {
                    return Err("Unsupported snippet expression".into());
                }
                out.push_str(value);
            }
            '$' if s.peek().is_some_and(char::is_ascii_digit) => {
                while s.peek().is_some_and(char::is_ascii_digit) {
                    s.next();
                }
            }
            '$' => return Err("Unsupported snippet variable".into()),
            _ => out.push(c),
        }
    }
    Ok(out)
}

fn completion_edits(doc: &Doc, item: &Value) -> Result<Vec<Value>> {
    let mut edits = item["additionalTextEdits"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut primary = item["textEdit"].clone();
    if primary.is_null() {
        let mut start = doc.cursor;
        while start > 0 && matches!(doc.text.char(start-1),c if c=='_' || c.is_alphanumeric()) {
            start -= 1;
        }
        let text = item["insertText"]
            .as_str()
            .or(item["label"].as_str())
            .ok_or("Invalid completion item")?;
        primary = json!({"range":{"start":doc.position(start),"end":doc.position(doc.cursor)},"newText":text});
    }
    if item["insertTextFormat"] == 2 {
        primary["newText"] = Value::String(snippet(
            primary["newText"].as_str().ok_or("Missing snippet text")?,
        )?);
    }
    edits.push(primary);
    Ok(edits)
}

fn edits_for(doc: &Doc, version: i32, edit: &Value) -> Result<Vec<Value>> {
    let here = uri(&doc.path)?;
    let refused =
        "This workspace change affects other files or operations. No partial edit applied.";
    if let Some(changes) = edit["documentChanges"].as_array() {
        if changes.len() != 1 || changes[0]["textDocument"]["uri"] != here {
            return Err(refused.into());
        }
        if changes[0]["textDocument"]["version"]
            .as_i64()
            .is_some_and(|v| v != i64::from(version))
        {
            return Err("Stale server edit".into());
        }
        return changes[0]["edits"]
            .as_array()
            .cloned()
            .ok_or("Missing edits".into());
    }
    if let Some(changes) = edit["changes"].as_object() {
        if changes.len() != 1 {
            return Err(refused.into());
        }
        return changes
            .get(&here)
            .and_then(Value::as_array)
            .cloned()
            .ok_or(refused.into());
    }
    Err("No applicable text edits".into())
}

fn semantics(doc: &Doc, legend: &Value, tokens: &Value) -> Result<Lines> {
    let mut map = Lines::new();
    let data = tokens["data"].as_array().ok_or("Missing semantic tokens")?;
    if data.len() > 500000 || data.len() % 5 != 0 {
        return Err("Invalid token group count".into());
    }
    let mut row = 0usize;
    let mut col = 0usize;
    for group in data.as_chunks::<5>().0 {
        let n = |i: usize| {
            group[i]
                .as_u64()
                .and_then(|v| usize::try_from(v).ok())
                .filter(|v| *v <= MAX_SOURCE)
                .ok_or("Malformed semantic token")
        };
        let lines = n(0)?;
        row += lines;
        col = if lines == 0 { col + n(1)? } else { n(1)? };
        let kind = classify(legend[n(3)?].as_str().ok_or("Invalid token legend index")?);
        let offset = |c| {
            doc.offset(&json!({"line":row,"character":c}))
                .ok_or("Token outside document")
        };
        let a = offset(col)?;
        let b = offset(col + n(2)?)?;
        let start = doc.text.line_to_char(row);
        map.entry(row).or_default().push(Span {
            start: a - start,
            end: b - start,
            kind,
        });
    }
    Ok(map)
}

impl Worker {
    fn folders(&self) -> Result<Vec<Value>> {
        std::iter::once(&self.start.root)
            .chain(self.start.roots.iter())
            .map(|p| folder(p))
            .collect()
    }
    pub fn lsp_init(&self) -> Result<Value> {
        Ok(json!({
            "processId": std::process::id(),"rootUri":uri(&self.start.root)?,"workspaceFolders":self.folders()?,
            "clientInfo":{"name":"SIGIL","version":env!("CARGO_PKG_VERSION")},
            "initializationOptions":self.start.options,
            "capabilities":{
                "general":{"positionEncodings":["utf-16"]},
                "window":{"workDoneProgress":true},
                "workspace":{"configuration":true,"workspaceFolders":true,"applyEdit":false,
                    "workspaceEdit":{"documentChanges":true}},
                "textDocument":{
                    "synchronization":{"didSave":true},"publishDiagnostics":{"versionSupport":true},
                    "completion":{"completionItem":{"snippetSupport":true,"insertReplaceSupport":true}},
                    "codeAction":{"codeActionLiteralSupport":{"codeActionKind":{"valueSet":["","quickfix","refactor","source.organizeImports"]}}},
                    "hover":{"contentFormat":["plaintext","markdown"]},
                    "documentSymbol":{"hierarchicalDocumentSymbolSupport":true},
                    "callHierarchy":{},"typeHierarchy":{},"inlayHint":{},"diagnostic":{},
                    "semanticTokens":{"requests":{"full":true},"tokenTypes":TOKENS,"tokenModifiers":[],"formats":["relative"]}
                }
            }
        }))
    }

    pub fn lsp_sync(&mut self, doc: Doc) -> Result<()> {
        if self.opened && self.doc.current(&doc) {
            self.doc = doc;
            return Ok(());
        }
        if !crate::session::allowed(&self.roots, &doc.path) {
            return Err("File not in approved roots".into());
        }
        if doc.text.len_bytes() > MAX_SOURCE {
            return Err("Language sync disabled above 2 MiB".into());
        }
        let url = uri(&doc.path)?;
        let switched = !self.opened || self.doc.path != doc.path;
        if self.opened && switched {
            self.notify(
                "textDocument/didClose",
                json!({"textDocument":{"uri":uri(&self.doc.path)?}}),
            )?;
        }
        let version = self
            .version
            .checked_add(1)
            .ok_or("Restart to reset document version")?;
        if switched {
            self.notify("textDocument/didOpen",json!({"textDocument":{"uri":url,"languageId":self.start.id,"version":version,"text":doc.text.to_string()}}))?;
        } else {
            let sync = &self.view.caps["textDocumentSync"];
            let kind = sync
                .as_u64()
                .or_else(|| sync["change"].as_u64())
                .unwrap_or(1);
            if kind == 0 {
                return Err("This server does not accept live changes".into());
            }
            self.notify("textDocument/didChange",json!({"textDocument":{"uri":url,"version":version},"contentChanges":[change(&self.doc,&doc,kind==2)]}))?;
        }
        self.doc = doc;
        self.opened = true;
        self.version = version;
        self.view.results = Arc::default();
        self.view.shown = None;
        self.view.sem = None;
        self.diagnostics.clear();
        self.view.diagnostic = Arc::default();
        Ok(())
    }

    fn preview(&mut self, edits: &[Value]) -> Result<()> {
        let text = self.doc.apply_edits(edits)?;
        let old = self.doc.text.to_string();
        if text == old {
            self.view.results = Arc::new(vec![Row::text("No change")]);
            return Ok(());
        }
        let (a, b, c) = delta(&old, &text);
        let preview = format!(
            "Line {}\n− {}\n+ {}",
            self.doc.text.byte_to_line(a) + 1,
            clip(&old[a..b], 8192),
            clip(&text[a..c], 8192)
        );
        let doc = self.doc.clone();
        self.view.results = Arc::new(vec![Row {
            label: format!("{} proposed edits · review before applying", edits.len()),
            patch: Some(Arc::new(Patch { doc, text, preview })),
            ..Default::default()
        }]);
        Ok(())
    }

    pub fn lsp_request(&mut self, name: &'static str, input: Value) -> Result<()> {
        let file = json!({"uri":uri(&self.doc.path)?});
        let fmt = json!({"insertSpaces":true,"tabSize":4});
        let mut pos = json!({"textDocument":file,"position":self.doc.position(self.doc.cursor)});
        let params = match name {
            "workspace/symbol" => json!({"query":input}),
            "textDocument/codeAction" => {
                json!({"textDocument":file,"range":self.doc.range(),"context":{"diagnostics":self.diagnostics}})
            }
            "textDocument/formatting" => json!({"textDocument":file,"options":fmt}),
            "textDocument/rangeFormatting" => {
                json!({"textDocument":file,"range":self.doc.range(),"options":fmt})
            }
            "textDocument/inlayHint" => {
                json!({"textDocument":file,"range":{"start":self.doc.position(0),"end":self.doc.position(self.doc.text.len_chars())}})
            }
            "textDocument/documentSymbol"
            | "textDocument/semanticTokens/full"
            | "textDocument/diagnostic" => json!({"textDocument":file}),
            "textDocument/references" => {
                pos["context"] = json!({"includeDeclaration":true});
                pos
            }
            "textDocument/rename" => {
                if input.as_str().is_none_or(|s| s.trim().is_empty()) {
                    return Err("Enter a new symbol name".into());
                }
                pos["newName"] = input;
                pos
            }
            "callHierarchy/incomingCalls"
            | "callHierarchy/outgoingCalls"
            | "typeHierarchy/supertypes"
            | "typeHierarchy/subtypes" => json!({"item":input}),
            "textDocument/didSave" => {
                let mut data = json!({"textDocument":file});
                if self.view.caps["textDocumentSync"]["save"]["includeText"] == true {
                    data["text"] = Value::String(self.doc.text.to_string());
                }
                return self.notify(name, data);
            }
            "previewCompletion" => return self.preview(&completion_edits(&self.doc, &input)?),
            "previewAction" => return self.preview(&edits_for(&self.doc, self.version, &input)?),
            _ => pos,
        };
        self.request(name, params)
    }

    fn nav(&self, item: &Value, label: &str) -> Row {
        let start = item
            .pointer("/range/start")
            .or_else(|| item.pointer("/targetSelectionRange/start"))
            .or_else(|| item.get("position"))
            .unwrap_or(&Value::Null);
        let Some(row) = start["line"].as_u64().map(|n| n as usize) else {
            return Row::text(label);
        };
        let col = start["character"].as_u64().unwrap_or(0) as usize;
        let remote = item.get("uri").or_else(|| item.get("targetUri"));
        let path = if let Some(u) = remote {
            self.local(u)
        } else {
            Some(self.doc.path.clone())
        };
        let file = path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|p| p.to_str())
            .unwrap_or("Outside workspace");
        Row::text(format!("{}  {} · {}", label, file, row.saturating_add(1)))
            .location(path, row, col)
    }

    fn diagnostics(&mut self, url: &Value, data: &Value) {
        let Some(path) = self.local(url) else {
            return;
        };
        self.diagnostics = if self.doc.path == path {
            list(data).iter().take(256).cloned().collect()
        } else {
            Vec::new()
        };
        let mut rows: Vec<Row> = self
            .view
            .diagnostic
            .iter()
            .filter(|r| r.jump.as_ref().is_some_and(|(p, _, _)| *p != path))
            .cloned()
            .collect();
        for d in list(data).iter().take(512) {
            let p = &d["range"]["start"];
            let row = p["line"].as_u64().unwrap_or(0) as usize;
            let col = p["character"].as_u64().unwrap_or(0) as usize;
            let kind = match d["severity"].as_u64() {
                Some(1) => "Error",
                Some(2) => "Warning",
                Some(3) => "Info",
                _ => "Hint",
            };
            let msg = format!(
                "{kind} · {}:{}  {}",
                path.file_name().unwrap_or_default().to_string_lossy(),
                row.saturating_add(1),
                str_at(d, "message")
            );
            rows.push(Row::text(msg).location(Some(path.clone()), row, col));
        }
        if rows.len() > 512 {
            rows.drain(..rows.len() - 512);
        }
        self.view.diagnostic = Arc::new(rows);
    }

    pub fn server_message(
        &mut self,
        method: &str,
        params: &Value,
        id: Option<&Value>,
    ) -> Result<()> {
        if let Some(id) = id {
            let reply=match method {
                "workspace/configuration"=>{
                    let data=&self.start.settings;
                    Value::Array(list(&params["items"]).iter().take(64).map(|v|{
                        let key=str_at(v,"section");
                        if key.is_empty(){return data.clone();}
                        data.get(key).or_else(||key.split('.').try_fold(data,|d,k|d.get(k))).cloned().unwrap_or_default()
                    }).collect())
                }
                "workspace/workspaceFolders"=>Value::Array(self.folders()?),
                "window/workDoneProgress/create"|"window/showMessageRequest"|"workspace/semanticTokens/refresh"|"workspace/inlayHint/refresh"|"workspace/diagnostic/refresh"=>Value::Null,
                "workspace/applyEdit"=>json!({"applied":false,"failureReason":"Interactive review required"}),
                _=>return self.raw(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Unsupported client method"}})),
            };
            return self.raw(json!({"jsonrpc":"2.0","id":id,"result":reply}));
        }
        match method {
            "textDocument/publishDiagnostics" => {
                if params["version"]
                    .as_i64()
                    .is_none_or(|v| v == i64::from(self.version))
                {
                    self.diagnostics(&params["uri"], &params["diagnostics"]);
                }
            }
            "build/publishDiagnostics" => {
                self.diagnostics(&params["textDocument"]["uri"], &params["diagnostics"])
            }
            "$/progress" => {
                let value = &params["value"];
                let message = format!("{} {}", str_at(value, "title"), str_at(value, "message"));
                self.view.status = if value["kind"] == "end" || message.trim().is_empty() {
                    "Ready".into()
                } else {
                    clip(message.trim(), 256)
                };
            }
            "build/taskStart" | "build/taskProgress" | "build/taskFinish" | "build/logMessage"
            | "build/showMessage" | "window/showMessage" | "window/logMessage" => {
                self.view.log(str_at(params, "message"))
            }
            _ => (),
        }
        Ok(())
    }

    pub fn lsp_response(&mut self, p: Pending, res: &Value) -> Result<()> {
        if p.method == "initialize" {
            if res["capabilities"]["positionEncoding"]
                .as_str()
                .is_some_and(|s| s != "utf-16")
            {
                return Err("The server requires a position encoding other than UTF-16".into());
            }
            self.view.caps = Arc::new(res["capabilities"].clone());
            self.notify("initialized", json!({}))?;
            if !self.start.settings.is_null() {
                self.notify(
                    "workspace/didChangeConfiguration",
                    json!({"settings":self.start.settings}),
                )?;
            }
            self.lsp_sync(self.doc.clone())?;
            self.view.status = "Ready".into();
            self.view.ready = true;
            return Ok(());
        }
        if !self.doc.current(&p.doc) {
            return Ok(());
        }
        self.view.shown = Some(p.doc.clone());
        let mut rows = Vec::new();
        match p.method {
            "textDocument/formatting" | "textDocument/rangeFormatting" => {
                return self.preview(list(res));
            }
            "textDocument/rename" => return self.preview(&edits_for(&p.doc, self.version, res)?),
            "textDocument/diagnostic" => {
                if res["kind"] == "full" {
                    self.diagnostics(&json!(uri(&p.doc.path)?), &res["items"]);
                }
                return Ok(());
            }
            "textDocument/semanticTokens/full" => {
                let legend = &self.view.caps["semanticTokensProvider"]["legend"]["tokenTypes"];
                let lines = semantics(&p.doc, legend, res)?;
                rows.push(Row::text(format!(
                    "Semantic tokens on {} lines",
                    lines.len()
                )));
                self.view.sem = Some((p.doc, Arc::new(lines)));
            }
            "textDocument/completion" => {
                for item in list(res.get("items").unwrap_or(res)).iter().take(128) {
                    let label = format!("{}  {}", str_at(item, "label"), str_at(item, "detail"));
                    rows.push(Row::text(label).link("Preview", "previewCompletion", item.clone()));
                }
            }
            "textDocument/hover" => {
                for content in list(&res["contents"]) {
                    rows.push(Row::text(
                        content.as_str().unwrap_or_else(|| str_at(content, "value")),
                    ));
                }
            }
            "textDocument/signatureHelp" => {
                for sig in list(&res["signatures"]).iter().take(80) {
                    rows.push(Row::text(str_at(sig, "label")));
                }
            }
            "textDocument/codeAction" => {
                for action in list(res).iter().take(64) {
                    let mut row = Row::text(str_at(action, "title"));
                    if !action["edit"].is_null()
                        && action["command"].is_null()
                        && action["disabled"].is_null()
                    {
                        row = row.link("Preview", "previewAction", action["edit"].clone());
                    } else {
                        row.label
                            .push_str(" · Requires a server command, disabled or unresolved");
                    }
                    rows.push(row);
                }
            }
            "textDocument/inlayHint" => {
                for hint in list(res).iter().take(512) {
                    let label: String = list(&hint["label"])
                        .iter()
                        .map(|v| v.as_str().unwrap_or_else(|| str_at(v, "value")))
                        .collect();
                    rows.push(self.nav(hint, &label));
                }
            }
            "textDocument/documentSymbol" | "workspace/symbol" => {
                let mut stack: Vec<_> = list(res).iter().take(512).rev().collect();
                while let Some(item) = stack.pop() {
                    if rows.len() >= 512 {
                        break;
                    }
                    rows.push(self.nav(item.get("location").unwrap_or(item), str_at(item, "name")));
                    stack.extend(list(&item["children"]).iter().take(512).rev());
                }
            }
            "textDocument/prepareCallHierarchy"
            | "callHierarchy/incomingCalls"
            | "callHierarchy/outgoingCalls" => {
                for call in list(res).iter().take(128) {
                    let item = call.get("from").or_else(|| call.get("to")).unwrap_or(call);
                    rows.push(
                        self.nav(item, str_at(item, "name"))
                            .link("Callers", "callHierarchy/incomingCalls", item.clone())
                            .link("Calls", "callHierarchy/outgoingCalls", item.clone()),
                    );
                }
            }
            "textDocument/prepareTypeHierarchy"
            | "typeHierarchy/supertypes"
            | "typeHierarchy/subtypes" => {
                for item in list(res).iter().take(128) {
                    rows.push(
                        self.nav(item, str_at(item, "name"))
                            .link("Parents", "typeHierarchy/supertypes", item.clone())
                            .link("Children", "typeHierarchy/subtypes", item.clone()),
                    );
                }
            }
            _ => {
                for item in list(res).iter().take(512) {
                    rows.push(self.nav(item, ""));
                }
            }
        }
        if rows.is_empty() {
            rows.push(Row::text("No results"));
        }
        self.view.results = Arc::new(rows);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::fixture;
    #[test]
    fn semantic_unicode_and_bounds() {
        let doc = fixture("💻 sum\nabc");
        let tokens = json!({"data":[0,3,3,0,0,1,0,2,1,0]});
        let lines = semantics(&doc, &json!(["function", "property"]), &tokens).unwrap();
        assert_eq!(
            lines[&0][0],
            Span {
                start: 2,
                end: 5,
                kind: crate::Kind::Function
            }
        );
        assert!(semantics(&doc, &json!([]), &tokens).is_err());
    }
    #[test]
    fn reject_partial_workspace_edit() {
        let mut doc = fixture("abc");
        doc.path = std::env::current_dir().unwrap().join("abc.rs");
        let work = json!({"changes":{(uri(&doc.path).unwrap()):[],"file:///elsewhere":[] }});
        assert!(edits_for(&doc, 1, &work).is_err());
    }
}
