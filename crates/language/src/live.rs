//! External integration suites. Tests intentionally require real executable tools.
//! To run with all prerequisites, cargo test -p editor-language live:: -- --ignored
use crate::{
    Panel,
    document::Doc,
    profiles,
    session::{Command, Session, Start, View},
};
use ropey::Rope;
use serde_json::{Value, json};
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;

fn create(dir: &Path, name: &str, src: &str) -> Doc {
    let path = dir.join(name);
    std::fs::write(&path, src).unwrap();
    Doc {
        path,
        text: Rope::from_str(src),
        cursor: 0,
        anchor: 0,
        revision: 1,
    }
}
fn options(root: &Path, panel: Panel, doc: Doc) -> Start {
    let id = profiles::id(&doc.path);
    let (program, args, _) = profiles::defaults(id, panel);
    let mut start = Start {
        root: root.to_path_buf(),
        roots: vec![],
        panel,
        id: id.into(),
        program: program.into(),
        args: args.iter().map(|s| s.to_string()).collect(),
        options: Value::Null,
        settings: Value::Null,
        doc,
    };
    if id == "rust" {
        start.options = json!({"cargo":{"buildScripts":{"enable":false}},"procMacro":{"enable":false},"checkOnSave":false});
    }
    start
}
fn wait(s: &mut Session, why: &str, test: impl Fn(&View) -> bool) {
    let until = Instant::now() + Duration::from_secs(35);
    loop {
        s.refresh();
        let v = &s.view;
        if test(v) {
            return;
        }
        assert!(
            !v.closed && v.error.is_empty() && Instant::now() < until,
            "{why} • {} • {} • {} pending • {:?} • {:?}",
            v.status,
            v.error,
            v.waiting,
            v.messages,
            v.results
                .iter()
                .take(4)
                .map(|r| &r.label)
                .collect::<Vec<_>>()
        );
        thread::sleep(Duration::from_millis(15));
    }
}
fn launch(start: Start) -> Session {
    let mut s = Session::connect(egui::Context::default(), start);
    wait(&mut s, "initialization", |v| v.ready);
    s
}
fn send(s: &Session, d: &Doc, m: &'static str, args: Value) {
    s.send(Command::Request(m, args, d.clone())).unwrap();
}
fn stop(s: Session) {
    drop(s);
    thread::sleep(Duration::from_millis(1050));
}

fn symbol_and_edit(ext: &str, source: &str) {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    let mut d = create(root, &format!("demo.{ext}"), source);
    if ext == "rs" {
        std::fs::write(root.join("Cargo.toml"),"[package]\nname='live_edit_fixture'\nversion='0.1.0'\nedition='2021'\n[lib]\npath='demo.rs'\n").unwrap();
    }
    if matches!(ext, "ts" | "tsx" | "js" | "jsx") {
        std::fs::write(
            root.join("tsconfig.json"),
            r#"{"compilerOptions":{"jsx":"preserve","allowJs":true,"noEmit":true}}"#,
        )
        .unwrap();
    }
    let mut s = launch(options(root, Panel::Language, d.clone()));
    assert!(s.view.supports("documentSymbolProvider"));
    send(&s, &d, "textDocument/documentSymbol", Value::Null);
    wait(&mut s, "initial symbol", |v| {
        v.results.iter().any(|r| r.label.contains("sigil_demo"))
    });
    assert!(
        s.view
            .results
            .iter()
            .filter_map(|r| r.jump.as_ref())
            .any(|(p, _, _)| *p == d.path)
    );
    let index = d.text.byte_to_char(source.find("sigil_demo").unwrap());
    d.text.insert(index + 6, "live_");
    d.revision += 1;
    s.send(Command::Sync(d.clone())).unwrap();
    send(&s, &d, "textDocument/documentSymbol", Value::Null);
    wait(&mut s, "updated symbol", |v| {
        v.results
            .iter()
            .any(|r| r.label.contains("sigil_live_demo"))
    });
    if ext == "ts" {
        d.cursor = index + 4;
        d.anchor = d.cursor;
        send(&s, &d, "textDocument/rename", json!("adjusted"));
        wait(&mut s, "rename preview", |v| {
            v.results.iter().any(|r| {
                r.patch
                    .as_ref()
                    .is_some_and(|p| p.text.contains("adjusted"))
            })
        });
        assert_eq!(
            std::fs::read_to_string(&d.path).unwrap(),
            source,
            "preview changed disk"
        );
    }
    stop(s);
}

#[test]
#[ignore = "requires rust-analyzer"]
fn rust_analyzer() {
    symbol_and_edit("rs", "pub fn sigil_demo(x: u32) -> u32 { x + 1 }\n");
}
#[test]
#[ignore = "requires pyright-langserver"]
fn python_pyright() {
    symbol_and_edit("py", "def sigil_demo():\n    return 42\n");
}
#[test]
#[ignore = "requires clangd"]
fn clangd() {
    for ext in ["c", "cpp"] {
        symbol_and_edit(ext, "int sigil_demo(void) { return 42; }\n");
    }
}
#[test]
#[ignore = "requires typescript-language-server and TypeScript"]
fn tsserver() {
    for ext in ["ts", "tsx", "js", "jsx"] {
        symbol_and_edit(ext, "export function sigil_demo() { return 42; }\n");
    }
}

#[test]
#[ignore = "requires python3 with debugpy.adapter"]
fn python_debugpy() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    let doc = create(root, "main.py", "value = 41\nvalue += 1\nprint(value)\n");
    let mut s = launch(options(root, Panel::Debug, doc.clone()));
    send(&s, &doc, "toggleBreakpoint", json!({"line":2}));
    send(&s, &doc, "watch", json!("value"));
    send(
        &s,
        &doc,
        "launch",
        json!({"name":"Python live","type":"python","request":"launch","program":doc.path,"cwd":root,"console":"internalConsole","redirectOutput":true,"justMyCode":true}),
    );
    wait(&mut s, "breakpoint", |v| {
        v.paused && v.watches.get("value").is_some_and(|x| x == "41") && !v.results.is_empty()
    });
    assert!(!s.view.threads.is_empty());
    assert!(s.view.stack.iter().any(|r| {
        r.jump
            .as_ref()
            .is_some_and(|(p, line, _)| *p == doc.path && *line == 1)
    }));
    let thread = s.view.thread.unwrap();
    send(&s, &doc, "next", json!({"threadId":thread}));
    wait(&mut s, "step over", |v| {
        v.paused && v.watches.get("value").is_some_and(|x| x == "42")
    });
    send(
        &s,
        &doc,
        "evaluate",
        json!({"frameId":s.view.frame,"expression":"value * 10","context":"repl"}),
    );
    wait(&mut s, "debug console", |v| {
        v.messages.iter().any(|m| m.contains("420"))
    });
    send(&s, &doc, "continue", json!({"threadId":thread}));
    wait(&mut s, "normal exit", |v| {
        v.messages.iter().any(|m| &**m == "Exit 0")
    });
    stop(s);
}

#[test]
#[ignore = "requires python3 and rustc"]
fn bsp_with_rustc() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    let d = create(root, "main.rs", "fn main() {}\n");
    let mut options = options(root, Panel::Build, d.clone());
    options.program = if cfg!(windows) {
        "python".into()
    } else {
        "python3".into()
    };
    options.args = vec![format!(
        "{}/tests/bsp_fixture.py",
        env!("CARGO_MANIFEST_DIR")
    )];
    let mut s = launch(options);
    wait(&mut s, "build target", |v| {
        v.results.iter().any(|r| r.label == "demo")
    });
    let (_, method, params) = s.view.results[0]
        .links
        .iter()
        .find(|link| link.0 == "Compile")
        .unwrap();
    send(&s, &d, method, params.clone());
    wait(&mut s, "rustc metadata", |v| {
        v.status == "buildTarget/compile · OK"
    });
    assert!(root.join("libmain.rmeta").exists());
    stop(s);
}
