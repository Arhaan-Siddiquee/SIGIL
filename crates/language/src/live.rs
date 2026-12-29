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
    if ext == "go" {
        std::fs::write(
            root.join("go.mod"),
            "module example.invalid/sigil\n\ngo 1.22\n",
        )
        .unwrap();
    }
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
    // Some servers finish asynchronous workspace/configuration and indexing
    // after initialize. Require the real symbol response and navigation target.
    let mut found = false;
    for attempt in 0..8 {
        let previous = s.view.results.clone();
        send(&s, &d, "textDocument/documentSymbol", Value::Null);
        wait(&mut s, "initial symbols reply", |v| {
            !std::sync::Arc::ptr_eq(&previous, &v.results) && !v.results.is_empty()
        });
        if s.view
            .results
            .iter()
            .any(|r| r.label.contains("sigil_demo"))
        {
            found = true;
            break;
        }
        thread::sleep(Duration::from_millis(80 * (attempt + 1)));
    }
    assert!(
        found,
        "{ext} symbol missing after indexing: {:?}",
        s.view.messages
    );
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
#[ignore = "requires gopls and Go"]
fn go_symbols() {
    symbol_and_edit("go", "package demo\nfunc sigil_demo() int { return 42 }\n");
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

#[test]
#[ignore = "requires cc, rustc, lldb-dap, and a host permitting native debugging"]
fn native_lldb() {
    exercise_native(true)
}
#[test]
#[ignore = "requires cc, rustc and lldb-dap"]
fn native_compile_and_handshake() {
    exercise_native(false)
}
fn exercise_native(debug: bool) {
    for (name, compiler, source) in [
        (
            "main.c",
            "cc",
            "int main(void) {\n    int counter = 40;\n    counter += 2;\n    return counter - 42;\n}\n",
        ),
        (
            "main.rs",
            "rustc",
            "fn main() {\n    let mut counter: i32 = 40;\n    counter += 2;\n    std::process::exit(counter - 42);\n}\n",
        ),
    ] {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();
        let doc = create(root, name, source);
        let binary = root.join(format!("demo{}", std::env::consts::EXE_SUFFIX));
        assert!(
            std::process::Command::new(compiler)
                .current_dir(root)
                .arg("-g")
                .arg(name)
                .arg("-o")
                .arg(&binary)
                .status()
                .unwrap()
                .success()
        );
        let mut session = launch(options(root, Panel::Debug, doc.clone()));
        if !debug {
            assert!(session.view.ready);
            assert!(
                std::process::Command::new(&binary)
                    .current_dir(root)
                    .status()
                    .unwrap()
                    .success()
            );
            stop(session);
            continue;
        }
        send(&session, &doc, "toggleBreakpoint", json!({"line":3}));
        send(
            &session,
            &doc,
            "launch",
            json!({
                "program":binary,"cwd":root,"disableASLR":false,
                "initCommands":["settings set target.disable-aslr false"]
            }),
        );
        wait(&mut session, "native breakpoint", |v| {
            v.paused && !v.results.is_empty()
        });
        assert!(session.view.stack.iter().any(|r| {
            r.jump
                .as_ref()
                .is_some_and(|(p, line, _)| *p == doc.path && *line == 2)
        }));
        assert!(
            session
                .view
                .results
                .iter()
                .any(|r| r.label.contains("counter") && r.label.contains("40"))
        );
        let thread = session.view.thread.unwrap();
        send(&session, &doc, "next", json!({"threadId":thread}));
        wait(&mut session, "step over", |v| {
            v.paused
                && v.results
                    .iter()
                    .any(|r| r.label.contains("counter") && r.label.contains("42"))
        });
        send(&session, &doc, "continue", json!({"threadId":thread}));
        wait(&mut session, "native exit", |v| {
            v.messages.iter().any(|m| &**m == "Exit 0")
        });
        stop(session);
    }
}

#[test]
#[ignore = "requires vscode-html-language-server, vscode-css-language-server and vscode-json-language-server"]
fn web_servers() {
    symbol_and_edit("html", r#"<div id="sigil_demo">Text</div>"#);
    symbol_and_edit("css", ".sigil_demo { color: red; }");
    symbol_and_edit("json", r#"{"sigil_demo": 42}"#);
}
#[test]
#[ignore = "requires yaml-language-server"]
fn yaml_server() {
    symbol_and_edit("yaml", "sigil_demo: 42\n");
}
#[test]
#[ignore = "requires bash-language-server"]
fn bash_server() {
    symbol_and_edit("sh", "sigil_demo() { echo 42; }\n");
}

#[test]
#[ignore = "requires marksman"]
fn marksman() {
    symbol_and_edit("md", "# sigil_demo\n\nProject notes\n");
}

#[test]
#[ignore = "requires taplo"]
fn taplo() {
    symbol_and_edit("toml", "[sigil_demo]\nanswer = 42\n");
}

// An initialized language server may still be indexing a new project. Wait
// for distinct responses rather than re-reading the same snapshot.
fn indexed_response(
    s: &mut Session,
    doc: &Doc,
    method: &'static str,
    matched: impl Fn(&View) -> bool,
) {
    for attempt in 1..=12 {
        let previous = s.view.results.clone();
        send(s, doc, method, Value::Null);
        wait(s, method, |v| {
            !std::sync::Arc::ptr_eq(&previous, &v.results) && !v.results.is_empty()
        });
        if matched(&s.view) {
            return;
        }
        thread::sleep(Duration::from_millis(attempt * 100));
    }
    panic!(
        "{method} did not return the expected response. First results {:?}",
        s.view
            .results
            .iter()
            .take(4)
            .map(|r| &r.label)
            .collect::<Vec<_>>()
    );
}

#[test]
#[ignore = "requires TypeScript, tsc and typescript-language-server"]
fn typescript_workspace() {
    check_typescript_workspace(false);
}

#[test]
#[ignore = "requires TypeScript 7 tsc on PATH"]
fn native_typescript_workspace() {
    check_typescript_workspace(true);
}

fn check_typescript_workspace(native: bool) {
    use std::fs::{read_to_string, write};
    let tmp = tempfile::Builder::new()
        .prefix("sigil-ts-")
        .tempdir()
        .unwrap();
    let root = tmp.path().canonicalize().unwrap();
    write(root.join("tsconfig.json"),r#"{"compilerOptions":{"strict":true,"noEmit":true,"types":[]},"files":["api.ts","use.ts"]}"#).unwrap();
    let api = "export function sigil_demo() { return 42; }\n";
    let consumer = "import { sigil_demo } from './api';\r\nconst icon = '🦀'; const result = sigil_demo();\r\n";
    let mut doc = create(&root, "api.ts", api);
    doc.cursor = 19;
    doc.anchor = 19;
    let other = root.join("use.ts");
    write(&other, consumer).unwrap();
    let mut start = options(&root, Panel::Language, doc.clone());
    if native {
        let (program, args, _) = profiles::TSC_NATIVE;
        start.program = program.into();
        start.args = args.iter().map(|v| v.to_string()).collect();
    }
    let mut s = launch(start);
    indexed_response(&mut s, &doc, "textDocument/references", |v| {
        v.results
            .iter()
            .any(|r| r.workspace.as_ref().is_some_and(|files| files.len() == 2))
    });
    let refs = s
        .view
        .results
        .iter()
        .find_map(|r| r.workspace.as_ref())
        .unwrap();
    assert_eq!(refs.iter().map(|f| f.hits().len()).sum::<usize>(), 3);
    for file in refs.iter() {
        assert!(!file.dirty());
        for hit in file.hits() {
            assert_eq!(file.live().rope().slice(hit.range.clone()), "sigil_demo");
        }
    }
    send(&s, &doc, "textDocument/rename", json!("renamed"));
    wait(&mut s, "two-file rename", |v| {
        v.results.iter().any(|r| {
            r.workspace
                .as_ref()
                .is_some_and(|files| files.len() == 2 && files.iter().all(|f| f.dirty()))
        })
    });
    let files = s
        .view
        .results
        .iter()
        .find_map(|r| r.workspace.clone())
        .unwrap();
    stop(s);
    assert!(editor_search::commit(&files, std::slice::from_ref(&other)).is_err());
    assert_eq!(read_to_string(&doc.path).unwrap(), api);
    assert_eq!(read_to_string(&other).unwrap(), consumer);
    let group = editor_search::commit(&files, &[]).unwrap();
    assert_eq!(
        read_to_string(&doc.path).unwrap(),
        api.replace("sigil_demo", "renamed")
    );
    assert_eq!(
        read_to_string(&other).unwrap(),
        consumer.replace("sigil_demo", "renamed")
    );
    let result = std::process::Command::new("tsc")
        .args(["--project", ".", "--noEmit"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{} {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(group.undo(&[]).unwrap().len(), 2);
    assert_eq!(read_to_string(&doc.path).unwrap(), api);
    assert_eq!(read_to_string(&other).unwrap(), consumer);
}

#[test]
#[ignore = "requires sql-language-server with its local JSON adapter"]
fn sql_completion() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let schema = root.join("schema.json");
    let data = json!({"tables":[{"tableName":"sigil_catalog","columns":[{"columnName":"project_id","dataType":"integer"}]}],"functions":[]});
    std::fs::write(&schema, data.to_string()).unwrap();
    let sql = "SELECT * FROM ";
    let mut doc = create(&root, "query.sql", sql);
    doc.cursor = doc.text.len_chars();
    doc.anchor = doc.cursor;
    let mut start = options(&root, Panel::Language, doc.clone());
    start.settings = json!({"sqlLanguageServer":{"connections":[{"name":"fixture","adapter":"json","filename":schema}]}});
    let mut s = launch(start);
    indexed_response(&mut s, &doc, "textDocument/completion", |v| {
        v.results
            .iter()
            .any(|r| r.label.starts_with("sigil_catalog"))
    });
    let row = s
        .view
        .results
        .iter()
        .find(|r| r.label.starts_with("sigil_catalog"))
        .unwrap();
    let (_, action, params) = row.links[0].clone();
    send(&s, &doc, action, params);
    wait(&mut s, "completion preview", |v| {
        v.results.iter().any(|r| r.patch.is_some())
    });
    let patch = s
        .view
        .results
        .iter()
        .find_map(|r| r.patch.as_ref())
        .unwrap();
    assert_eq!(patch.text, "SELECT * FROM sigil_catalog AS sig");
    assert_eq!(std::fs::read_to_string(&doc.path).unwrap(), sql);
    stop(s);
}
