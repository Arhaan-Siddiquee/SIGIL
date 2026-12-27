use editor_search::*;
use std::{fs, sync::atomic::AtomicBool};
use tempfile::tempdir;
#[test]
fn regex_replace_across_forty_files_and_undo() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let text = "一 cat-1 and cat-23\r\nother\r\n";
    for i in 0..40 {
        fs::write(root.join(format!("doc{i}.rs")), text).unwrap()
    }
    for file in ["ignored.rs", "skip.rs", "case.rs", "wrong.txt"] {
        fs::write(
            root.join(file),
            if file == "case.rs" {
                "CAT-1 bobcat-2"
            } else {
                text
            },
        )
        .unwrap()
    }
    fs::write(root.join(".gitignore"), "ignored.rs\n").unwrap();
    let opts = Options {
        query: r"cat-(\d+)".into(),
        mode: Mode::Regex,
        include: "**/*.rs".into(),
        exclude: "skip.rs".into(),
        case_sensitive: true,
        whole_word: true,
    };
    let mut sources = vec![];
    let summary = scan(root, &opts, &AtomicBool::new(false), |s| {
        sources.push(s);
        true
    })
    .unwrap();
    assert_eq!(summary.files, 40);
    assert_eq!(summary.hits, 80);
    for s in &mut sources {
        assert_eq!(s.excerpts(0).len(), 1);
        assert_eq!(s.replace(None, "dog$1").unwrap(), 2);
        assert_eq!(s.live().rope().to_string(), "一 dog1 and dog23\nother\n");
        assert_eq!(fs::read_to_string(s.path()).unwrap(), text);
    }
    assert!(commit(&sources, &[sources[17].path().to_owned()]).is_err());
    let group = commit(&sources, &[]).unwrap();
    for s in &sources {
        assert_eq!(
            fs::read_to_string(s.path()).unwrap(),
            "一 dog1 and dog23\r\nother\r\n"
        )
    }
    assert_eq!(group.undo(&[]).unwrap().len(), 40);
    for s in &sources {
        assert_eq!(fs::read_to_string(s.path()).unwrap(), text)
    }
}

#[test]
fn stale_detection_overlap_and_recovery() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let a = root.join("a");
    let b = root.join("b");
    for p in [&a, &b] {
        fs::write(p, "1 2\nthree\nfour").unwrap()
    }
    let mut docs = references(
        root,
        vec![
            (a.clone(), 0..3),
            (a.clone(), 2..3),
            (a.clone(), 10..14),
            (b.clone(), 2..3),
        ],
    )
    .unwrap();
    assert_eq!(docs[0].excerpts(0).len(), 2);
    assert_eq!(docs[0].excerpts(1).len(), 1);
    assert!(docs[0].replace(None, "x").is_err());
    docs[0].edit(0..3, "hello").unwrap();
    assert_eq!(docs[0].hits()[2].range, 12..16);
    docs[1].replace(Some(0), "new").unwrap();
    fs::write(&b, "external").unwrap();
    assert!(commit(&docs, &[]).is_err());
    assert_eq!(fs::read_to_string(&a).unwrap(), "1 2\nthree\nfour");
    fs::write(&b, "1 2\nthree\nfour").unwrap();
    let group = commit(&docs, &[]).unwrap();
    fs::write(&a, "external").unwrap();
    let recovery = group.undo(&[]).unwrap_err().recovery.unwrap();
    assert_eq!(recovery.paths().len(), 2);
    assert_eq!(fs::read_to_string(&a).unwrap(), "external");
    assert_eq!(fs::read_to_string(&b).unwrap(), "1 new\nthree\nfour");
}

#[cfg(unix)]
#[test]
fn partial_write_rolls_back_prior_files() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let a = root.join("a");
    let b = root.join("b");
    for p in [&a, &b] {
        fs::write(p, "before").unwrap()
    }
    fs::hard_link(&b, root.join("linked")).unwrap();
    let docs = proposals(
        root,
        vec![
            (a.clone(), "before".into(), "after".into()),
            (b.clone(), "before".into(), "after".into()),
        ],
    )
    .unwrap();
    let failed = commit(&docs, &[]).unwrap_err();
    assert!(failed.message.contains("hard link"));
    assert!(failed.recovery.is_none());
    for p in [&a, &b] {
        assert_eq!(fs::read_to_string(p).unwrap(), "before")
    }
}

#[test]
fn proposals_validate_baselines_and_anchors() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let file = root.join("source.rs");
    let original = "first\nunchanged\nlast\n";
    let proposed = "✦ new\nunchanged\n";
    fs::write(&file, original).unwrap();
    assert!(proposals(root, vec![(file.clone(), "stale".into(), proposed.into())]).is_err());
    let mut docs = proposals(root, vec![(file.clone(), original.into(), proposed.into())]).unwrap();
    assert_eq!(docs[0].hits().len(), 2);
    assert_eq!(docs[0].live().rope().to_string(), proposed);
    assert_eq!(fs::read_to_string(&file).unwrap(), original);
    docs[0].edit(2..5, "edited").unwrap();
    commit(&docs, &[]).unwrap();
    assert_eq!(fs::read_to_string(file).unwrap(), "✦ edited\nunchanged\n");
}

#[test]
fn structural_match_and_cancellation() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("test.rs"), "fn foo() { foo(); /* fn foo() */ }").unwrap();
    let opts = Options {
        query: "(function_item name: (identifier) @match)".into(),
        mode: Mode::Rust,
        ..Options::default()
    };
    let result = scan(root, &opts, &AtomicBool::new(false), |s| {
        assert_eq!(s.hits()[0].range, 3..6);
        true
    })
    .unwrap();
    assert_eq!(result.hits, 1);
    assert!(scan(root, &opts, &AtomicBool::new(true), |_| true).is_err())
}

#[cfg(unix)]
#[test]
fn workspace_root_alias_does_not_grant_child_symlink_access() {
    let tmp = tempdir().unwrap();
    let actual = tmp.path().join("actual");
    let alias = tmp.path().join("alias");
    fs::create_dir(&actual).unwrap();
    std::os::unix::fs::symlink(&actual, &alias).unwrap();
    fs::write(actual.join("source"), "ok").unwrap();
    std::os::unix::fs::symlink(actual.join("source"), actual.join("shadow")).unwrap();
    let load = |name: &str| references(&alias, vec![(alias.join(name), 0..2)]);
    assert!(load("source").is_ok());
    assert!(load("shadow").is_err());
}
