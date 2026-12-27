use super::*;
use serde_json::json;
#[cfg(unix)]
use std::time::Instant;
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    time::Duration,
};

fn sample(root: &Path) -> Job {
    let mut request = Request::new(Provider::Ollama);
    request.model = "fixture".into();
    request.kind = "Propose edits".into();
    request.prompt = "Rename the variable".into();
    Job {
        root: root.into(),
        request,
        mode: 0,
        active: None,
        extra: String::new(),
    }
}
fn task() -> (Task, Receiver<Event>) {
    let (tx, rx) = bounded(64);
    (
        Task {
            tx,
            stop: Arc::new(AtomicBool::new(false)),
            ctx: Context::default(),
        },
        rx,
    )
}

#[test]
fn consent_starts_disabled_and_preview_is_local() {
    let mut agents = Agents::default();
    assert_eq!(agents.request.provider, Provider::Off);
    let dir = tempfile::tempdir().unwrap();
    let job = sample(dir.path());
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default()
            .show(ctx, |ui| {
                let _ = agents.show(ui, dir.path(), false, None);
                assert!(agents.flight.is_none());
            })
            .inner
    });
    let plan = context::prepare(job).unwrap();
    agents.prepared = Some(Arc::new(plan));
    assert!(agents.sent.is_none());
    assert!(agents.flight.is_none());
    agents.suspend();
    assert!(agents.prepared.is_none());
}
#[test]
fn file_guards() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join(".gitignore"), "ignored.py\n").unwrap();
    fs::write(root.join(".sigilignore"), "x.py\n").unwrap();
    for name in [
        "id_rsa",
        "db.key",
        "credentials.toml",
        "token.json",
        "app.env",
        ".env.local",
        ".hidden",
        "ignored.py",
        "x.py",
    ] {
        let path = root.join(name);
        fs::write(&path, "value").unwrap();
        assert!(
            context::validate(&path, root).is_err(),
            "{name} unexpectedly permitted"
        );
    }
    let file = root.join("code.py");
    fs::write(&file, "password = 'sensitive-value'\n").unwrap();
    let mut job = sample(root);
    job.extra = "code.py".into();
    assert!(context::prepare(job).is_err());
    #[cfg(unix)]
    {
        let alias = root.join("link.py");
        std::os::unix::fs::symlink(&file, &alias).unwrap();
        assert!(context::validate(&alias, root).is_err());
    }
    for text in [
        "-----BEGIN PRIVATE KEY-----",
        "api_key = 'abcdefghij'",
        "https://alice:example@example.com",
        "Bearer ghp_0000000000000000",
    ] {
        assert!(context::private(text));
    }
}
#[test]
fn context_and_proposal_are_bound_to_input() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let path = root.join("src.rs");
    let src = "🦀\nlet one = 1;\nlet two = 2;";
    fs::write(&path, src).unwrap();
    fs::write(root.join("lib.rs"), "fn one() {}\r\n").unwrap();
    let mut job = sample(root);
    job.extra = "lib.rs".into();
    job.mode = 1;
    job.active = Some((path.clone(), Rope::from_str(src), 2..14));
    let plan = context::prepare(job).unwrap();
    assert!(!plan.payload.contains("let two"));
    assert!(!plan.payload.contains(root.to_str().unwrap()));
    let proposal=json!({"answer":"rename","changes":[{"path":"src.rs","old":"one","new":"first"},{"path":"lib.rs","old":"one","new":"first"}]}).to_string();
    let (_, changes) = context::proposals(&plan, &proposal).unwrap();
    assert_eq!(changes.len(), 2);
    assert_eq!(
        changes[1],
        (path.clone(), src.into(), src.replace("one", "first"))
    );
    assert_eq!(fs::read_to_string(path).unwrap(), src);
    assert!(context::proposals(&plan, &proposal.replace("one", "two")).is_err());
    assert!(context::proposals(&plan, &proposal.replace("src.rs", "../src.rs")).is_err());
    assert!(context::proposals(&plan, "not structured data").is_err());
    let dup = json!({"answer":"bad","changes":[{"path":"src.rs","old":"one","new":"a"},{"path":"src.rs","old":"on","new":"b"}]});
    assert!(context::proposals(&plan, &dup.to_string()).is_err());
}
#[test]
fn rejects_cleartext_remote_and_embedded_credentials() {
    let mut request = sample(Path::new(".")).request;
    for url in [
        "http://example.com/api",
        "http://127.0.0.1.example.org",
        "file:///tmp/key",
        "https://username:p@example.org/path",
        "https://example.org/?token=x",
        "https://example.org/#abc",
    ] {
        request.endpoint = url.into();
        assert!(target(&request).is_err(), "{url}");
    }
    for url in [
        "http://localhost:8080/api/chat",
        "http://[::1]:8080",
        "https://example.org/path",
    ] {
        request.endpoint = url.into();
        assert!(target(&request).is_ok());
    }
}
#[test]
fn profiles_omit_prompts_and_history() {
    let mut r = sample(Path::new(".")).request;
    r.history = "local-history".into();
    let encoded = toml::to_string(&r).unwrap();
    assert!(!encoded.contains("local-history"));
    assert!(!encoded.contains(&r.prompt));
}
#[test]
fn context_limit() {
    let mut job = sample(Path::new("."));
    job.request.prompt = "x".repeat(1024);
    job.request.limit_kib = 1;
    assert!(context::prepare(job).is_err());
}

#[test]
fn loopback_chat_streams() {
    for provider in [Provider::Ollama, Provider::OpenAi] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut job = sample(Path::new("."));
        job.request.provider = provider;
        job.request.endpoint = format!("http://{}/chat", listener.local_addr().unwrap());
        job.request.prompt = "Look at \"this\"\n\n  \\ file".into();
        let plan = context::prepare(job).unwrap();
        let expected = plan.payload.clone();
        let child = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            sock.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
            let mut read = BufReader::new(sock.try_clone().unwrap());
            let mut length = None;
            loop {
                let mut line = String::new();
                read.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
                if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = Some(n.trim().parse().unwrap());
                }
                assert!(!line.to_ascii_lowercase().starts_with("authorization"));
            }
            let mut body = vec![0; length.unwrap()];
            read.read_exact(&mut body).unwrap();
            let input: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(input["messages"][0]["content"], expected);
            let output = if provider == Provider::Ollama {
                "{\"message\":{\"content\":\"α\"}}\n{\"message\":{\"content\":\"β\"},\"done\":true,\"eval_count\":2}\n"
            } else {
                "data: {\"choices\":[{\"delta\":{\"content\":\"α\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"β\"}}]}\n\ndata: [DONE]\n\n"
            };
            write!(
                sock,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                output.len(),
                output
            )
            .unwrap();
        });
        let (t, rx) = task();
        assert_eq!(transport::run(&t, &plan).unwrap(), "αβ");
        assert_eq!(
            rx.try_iter()
                .filter(|e| matches!(e, Event::Text(_)))
                .count(),
            2
        );
        child.join().unwrap();
    }
}
#[cfg(unix)]
#[test]
fn stdin_agent_and_cancellation() {
    let mut job = sample(Path::new("."));
    job.request.provider = Provider::Filter;
    job.request.executable = "cat".into();
    let mut plan = context::prepare(job).unwrap();
    let (t, _rx) = task();
    assert_eq!(transport::run(&t, &plan).unwrap().trim(), plan.payload);
    plan.target = storage::executable("sleep").unwrap().display().to_string();
    plan.request.args = r#"["10"]"#.into();
    let stop = t.stop.clone();
    let begin = Instant::now();
    let wait = std::thread::spawn(move || transport::run(&t, &plan));
    std::thread::sleep(Duration::from_millis(100));
    stop.store(true, Ordering::Relaxed);
    assert!(wait.join().unwrap().is_err());
    assert!(begin.elapsed() < Duration::from_secs(4));
}

#[cfg(unix)]
#[test]
fn hidden_panel_never_stalls_chat() {
    let mut job = sample(Path::new("."));
    job.request.provider = Provider::Filter;
    job.request.executable = "seq".into();
    job.request.args = r#"["1","1500"]"#.into();
    let plan = context::prepare(job).unwrap();
    let (t, rx) = task();
    let join = std::thread::spawn(move || transport::run(&t, &plan));
    let until = Instant::now() + Duration::from_secs(5);
    while !join.is_finished() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(join.is_finished());
    let answer = join.join().unwrap().unwrap();
    let parts = rx
        .try_iter()
        .filter_map(|e| {
            if let Event::Text(v) = e {
                Some(v)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert!(parts.len() <= 33);
    assert_eq!(parts.concat(), answer);
}

#[test]
#[ignore = "requires the external @modelcontextprotocol/server-filesystem binary on PATH"]
fn mcp_filesystem() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("allowed.txt");
    fs::write(&file, "bounded MCP test").unwrap();
    let mut job = sample(dir.path());
    job.request = Request::new(Provider::Mcp);
    job.request.executable = "mcp-server-filesystem".into();
    job.request.args = json!([dir.path()]).to_string();
    let mut plan = context::prepare(job).unwrap();
    let (t, _rx) = task();
    let list = transport::run(&t, &plan).unwrap();
    assert!(list.contains("read_text_file"));
    plan.request.mcp_method = "tools/call".into();
    plan.payload =
        json!({"method":"tools/call","params":{"name":"read_text_file","arguments":{"path":file}}})
            .to_string();
    let value = transport::run(&t, &plan).unwrap();
    assert!(value.contains("bounded MCP test"));
}
