use editor_buffer::{Buffer, Selection};
use editor_notebook::{Document, Kind, Runtime, execute, write_new};
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};
use tempfile::tempdir;

const ORG: &str = "#+TITLE: Lab 🧪\n* TODO Compute\n- [ ] trial\n|a|b|\n|---+---|\n|1|2|\n#+name: part\n#+begin_src python\nx = 42\n#+end_src\n** Child\n[[#part][Source]]\n#+begin_src python :tangle main.py :noweb yes\n<<part>>\nprint(x)\n#+end_src";

#[test]
fn org_unicode_spans_names_results_and_history() {
    let mut b = Buffer::new(ORG);
    let parsed = Document::parse(ORG).unwrap();
    assert_eq!(parsed.blocks.len(), 2);
    assert!(matches!(parsed.rows[0].kind, Kind::Metadata));
    let Kind::Heading { ref todo, .. } = parsed.rows[1].kind else {
        panic!()
    };
    let Kind::Checkbox { mark, .. } = parsed.rows[2].kind else {
        panic!()
    };
    assert!(matches!(parsed.rows[3].kind, Kind::Table));
    assert!(
        parsed
            .rows
            .iter()
            .any(|row| matches!(&row.kind,Kind::Link{target,..} if target=="#part"))
    );
    assert_eq!(parsed.expanded(1).unwrap(), "x = 42\nprint(x)\n");
    assert_eq!(
        parsed.selected(&[Selection::caret(parsed.blocks[1].span.start)]),
        [1]
    );
    assert_eq!(
        parsed.selected(&[Selection {
            anchor: 0,
            head: ORG.chars().count()
        }]),
        [0, 1]
    );
    assert!(b.apply_edits(vec![
        (todo.as_ref().unwrap().0.clone(), "DONE".into()),
        (mark..mark + 1, "X".into()),
        parsed.blocks[0].result_edit("✓"),
        parsed.blocks[1].result_edit("42\n"),
    ]));
    let after = b.rope().to_string();
    assert!(after.contains("* DONE Compute\n- [X] trial"));
    let p = Document::parse(&after).unwrap();
    assert_eq!(p.blocks[0].output, "✓\n");
    assert_eq!(p.blocks[1].output, "42\n");
    assert!(b.apply_edits(vec![p.blocks[1].result_edit("new")]));
    assert_eq!(b.rope().to_string().matches("#+RESULTS:").count(), 2);
    assert!(b.rope().to_string().ends_with("#+RESULTS:\n: new\n"));
    assert!(b.undo() && b.undo());
    assert_eq!(b.rope().to_string(), ORG);
}
#[test]
fn fenced_blocks_and_safe_exports() {
    let md = "# Working\n\x60\x60\x60javascript name=greet\nconsole.log(1);\n\x60\x60\x60\n<script>alert(1)</script>\n";
    let mut b = Buffer::new(md);
    let doc = Document::parse(md).unwrap();
    assert_eq!(doc.blocks[0].name.as_deref(), Some("greet"));
    assert!(b.apply_edits(vec![doc.blocks[0].result_edit("1")]));
    let parsed = Document::parse(&b.rope().to_string()).unwrap();
    assert_eq!(parsed.blocks[0].output, "1\n");
    let html = parsed.html();
    assert!(!html.contains("<script>"));
    assert!(html.contains("&lt;script&gt;"));
    assert!(html.contains("Content-Security-Policy"));
    let org = Document::parse(ORG).unwrap();
    assert!(org.markdown().contains("## Child"));
    assert!(org.markdown().contains("[Source](#part)"));
    assert!(org.html().contains("<table>"));
}
#[test]
fn tangle_preflight_and_file_safety() {
    let dir = tempdir().unwrap();
    let doc = Document::parse(ORG).unwrap();
    let files = doc.tangle().unwrap();
    assert!(write_new(dir.path(), false, &files).is_err());
    write_new(dir.path(), true, &files).unwrap();
    assert_eq!(
        fs::read_to_string(dir.path().join("main.py")).unwrap(),
        "x = 42\nprint(x)\n"
    );
    assert!(write_new(dir.path(), true, &files).is_err());
    for path in [
        "../escape",
        "/absolute",
        ".git/config",
        "C:\\escape",
        "sub/../file",
    ] {
        assert!(
            write_new(
                dir.path(),
                true,
                &BTreeMap::from([(PathBuf::from(path), String::new())])
            )
            .is_err()
        );
    }
    #[cfg(unix)]
    {
        let elsewhere = tempdir().unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), dir.path().join("link")).unwrap();
        assert!(
            write_new(
                dir.path(),
                true,
                &BTreeMap::from([("link/bad".into(), String::new())])
            )
            .is_err()
        );
        assert!(!elsewhere.path().join("bad").exists());
    }
}
#[test]
fn cycles_and_malformed_blocks_rejected() {
    assert!(Document::parse("#+begin_src bash\nexit\n").is_err());
    let doc =
        Document::parse("#+name: a\n#+begin_src python :noweb yes\n<<a>>\n#+end_src").unwrap();
    assert!(doc.expanded(0).is_err());
    let doc = Document::parse("#+begin_src python :noweb yes\n<<missing>>\n#+end_src").unwrap();
    assert!(doc.expanded(0).is_err());
}
#[cfg(unix)]
#[test]
fn real_shell_trust_exit_timeout_and_cancel() {
    let tmp = tempdir().unwrap();
    let r = Runtime::for_language("sh");
    let cancel = Arc::new(AtomicBool::new(false));
    let run = |trusted: bool, source: &str, t: f32| {
        execute(
            tmp.path(),
            trusted,
            &r,
            source,
            Duration::from_secs_f32(t),
            &cancel,
        )
    };
    assert!(run(false, "touch untrusted", 1.).is_err());
    assert!(!tmp.path().join("untrusted").exists());
    assert_eq!(run(true, "printf '✓'", 2.).unwrap(), "✓");
    assert!(
        run(true, "echo test >&2; exit 8", 2.)
            .unwrap_err()
            .contains("test")
    );
    assert!(run(true, "sleep 5", 0.1).unwrap_err().contains("timed out"));
    let stop = cancel.clone();
    let start = Instant::now();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        stop.store(true, std::sync::atomic::Ordering::Release)
    });
    assert!(run(true, "sleep 5", 4.).unwrap_err().contains("Cancelled"));
    assert!(start.elapsed() < Duration::from_secs(2));
}
#[test]
fn python_workflow() {
    let tmp = tempdir().unwrap();
    let doc = Document::parse(ORG).unwrap();
    let runtime = Runtime::for_language("python");
    let text = execute(
        tmp.path(),
        true,
        &runtime,
        &doc.expanded(1).unwrap(),
        Duration::from_secs(10),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(text, "42\n");
    let mut b = Buffer::new(ORG);
    assert!(b.apply_edits(vec![doc.blocks[1].result_edit(&text)]));
    let path = tmp.path().join("test.org");
    b.snapshot().save(&path, false).unwrap();
    let reload = Buffer::load(&path).unwrap();
    let doc = Document::parse(&reload.rope().to_string()).unwrap();
    assert_eq!(doc.blocks[1].output, "42\n");
}
