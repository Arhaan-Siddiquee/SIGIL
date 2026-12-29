//! All Git mutations stay in temporary repositories. No external network is required.
use super::*;
fn repo() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    let p = temp.path();
    let stop = Cancel::default();
    for args in [
        &["init", "-b", "main"][..],
        &["config", "user.name", "Fixture"],
        &["config", "user.email", "fixture@example.invalid"],
        &["config", "commit.gpgsign", "false"],
        &["config", "core.autocrlf", "false"],
    ] {
        run(p, args, &stop).unwrap();
    }
    temp
}
fn execute(root: &Path, name: &str, a: &str, b: &str) -> Result<Update> {
    let op = *OPS.iter().find(|op| op.label == name).unwrap();
    work(root, operation(root, op, a, b)?, &Cancel::default())
}

fn record(root: &Path, contents: &str, message: &str) {
    let stop = Cancel::default();
    std::fs::write(root.join("README.md"), contents).unwrap();
    run(root, &["add", "--", "README.md"], &stop).unwrap();
    run(root, &["commit", "-m", message], &stop).unwrap();
}

#[test]
fn initialize_discover_and_reject_a_nested_root() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path();
    let stop = Cancel::default();
    execute(root, "Initialize repository", "", "").unwrap();
    let fresh = work(root, Action::Refresh, &stop).unwrap().status.unwrap();
    assert!(!fresh.tracked && fresh.files.is_empty());
    let sub = root.join("child project");
    std::fs::create_dir(&sub).unwrap();
    assert!(work(&sub, Action::Refresh, &stop).is_err());
    std::fs::write(sub.join("file name.txt"), "keep").unwrap();
    let file = scan(root, &stop).unwrap().files.remove(0);
    assert_eq!(file.path, "child project/file name.txt");
    work(root, Action::Run(file.stage(root, false, false)), &stop).unwrap();
    assert!(scan(root, &stop).unwrap().files[0].staged());
    work(root, Action::Run(file.stage(root, true, false)), &stop).unwrap();
    assert!(!scan(root, &stop).unwrap().files[0].staged());
    assert_eq!(
        std::fs::read_to_string(sub.join("file name.txt")).unwrap(),
        "keep"
    );
}

#[test]
fn amend_history_and_stash_restore_a_literal_path() {
    let tmp = repo();
    let root = tmp.path();
    let stop = Cancel::default();
    record(root, "before\n", "first");
    let file = root.join("README.md");
    std::fs::write(&file, "after\n").unwrap();
    let change = scan(root, &stop).unwrap().files.remove(0);
    work(root, Action::Run(change.stage(root, false, true)), &stop).unwrap();
    work(root, Action::Run(change.stage(root, true, true)), &stop).unwrap();
    assert_eq!(
        run(root, &["show", ":README.md"], &stop).unwrap(),
        "before\n"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "after\n");
    work(root, Action::Run(change.stage(root, false, true)), &stop).unwrap();
    work(
        root,
        Action::Run(command(root, &["commit", "--amend", "-m", "updated"])),
        &stop,
    )
    .unwrap();
    let history = run(
        root,
        &["log", "--oneline", "--follow", "--", "README.md"],
        &stop,
    )
    .unwrap();
    assert_eq!(history.lines().count(), 1);
    assert!(history.contains("updated"));
    assert!(
        run(root, &["blame", "--", "README.md"], &stop)
            .unwrap()
            .contains("after")
    );
    let changes = "unfinished\n";
    std::fs::write(&file, changes).unwrap();
    execute(root, "Stash tracked changes", "changes", "").unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "after\n");
    execute(root, "Apply stash", "stash@{0}", "").unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), changes);
    assert_eq!(
        run(root, &["show", "stash@{0}:README.md"], &stop).unwrap(),
        changes
    );
}

#[test]
fn local_remote_clone_tag_fetch_pull_push_and_worktree() {
    let tmp = repo();
    let p = tmp.path();
    let stop = Cancel::default();
    let external = tempfile::tempdir().unwrap();
    let bare = external.path().join("remote.git");
    let url = bare.to_str().unwrap();
    run(
        external.path(),
        &["init", "--bare", "-b", "main", "remote.git"],
        &stop,
    )
    .unwrap();
    record(p, "initial\n", "first");
    execute(p, "Add remote", "origin", url).unwrap();
    execute(p, "Publish on origin", "", "").unwrap();
    execute(p, "Tag HEAD", "release-test", "").unwrap();
    assert_eq!(
        run(p, &["tag", "--list"], &stop).unwrap().trim(),
        "release-test"
    );
    execute(
        external.path(),
        "Clone into subfolder",
        url,
        "copy with spaces",
    )
    .unwrap();
    let copy = external.path().join("copy with spaces");
    assert!(
        work(&copy, Action::Refresh, &stop)
            .unwrap()
            .status
            .unwrap()
            .files
            .is_empty()
    );
    record(p, "second\n", "change");
    execute(p, "Push current branch", "", "").unwrap();
    execute(&copy, "Fetch", "", "").unwrap();
    assert_eq!(
        std::fs::read_to_string(copy.join("README.md")).unwrap(),
        "initial\n"
    );
    execute(&copy, "Pull fast-forward only", "", "").unwrap();
    assert_eq!(
        run(&copy, &["rev-parse", "HEAD"], &stop).unwrap(),
        run(p, &["rev-parse", "HEAD"], &stop).unwrap()
    );
    assert_eq!(
        std::fs::read_to_string(copy.join("README.md")).unwrap(),
        "second\n"
    );
    execute(p, "Create branch", "work", "").unwrap();
    execute(p, "Switch branch", "main", "").unwrap();
    execute(p, "Add worktree", "nested tree", "work").unwrap();
    let tree = p.join("nested tree");
    assert_eq!(
        run(&tree, &["branch", "--show-current"], &stop)
            .unwrap()
            .trim(),
        "work"
    );
    run(p, &["worktree", "remove", "nested tree"], &stop).unwrap();
    execute(p, "Delete merged branch", "work", "").unwrap();
    assert!(
        run(p, &["branch", "--list", "work"], &stop)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn refuse_non_fast_forward_and_preserve_local_tip() {
    let tmp = repo();
    let root = tmp.path();
    let stop = Cancel::default();
    let host = tempfile::tempdir().unwrap();
    let bare = host.path().join("origin.git");
    run(
        host.path(),
        &["init", "--bare", "-b", "main", "origin.git"],
        &stop,
    )
    .unwrap();
    record(root, "common", "base");
    execute(root, "Add remote", "origin", bare.to_str().unwrap()).unwrap();
    execute(root, "Publish on origin", "", "").unwrap();
    execute(
        host.path(),
        "Clone into subfolder",
        bare.to_str().unwrap(),
        "other",
    )
    .unwrap();
    let other = host.path().join("other");
    for args in [
        ["config", "user.email", "other@example.invalid"],
        ["config", "user.name", "Other"],
    ] {
        run(&other, &args, &stop).unwrap();
    }
    record(&other, "remote", "other tip");
    execute(&other, "Push current branch", "", "").unwrap();
    record(root, "local", "local tip");
    let head = run(root, &["rev-parse", "HEAD"], &stop).unwrap();
    assert!(execute(root, "Pull fast-forward only", "", "").is_err());
    assert!(execute(root, "Push current branch", "", "").is_err());
    assert_eq!(head, run(root, &["rev-parse", "HEAD"], &stop).unwrap());
    assert_eq!(
        std::fs::read_to_string(root.join("README.md")).unwrap(),
        "local"
    );
    assert_eq!(
        run(&bare, &["show", "HEAD:README.md"], &stop).unwrap(),
        "remote"
    );
}

#[test]
fn checkout_revalidates_destination_after_review() {
    let tmp = repo();
    let root = tmp.path();
    let clone = *OPS
        .iter()
        .find(|op| op.label == "Clone into subfolder")
        .unwrap();
    for path in ["--bad", "../outside", "sub/../other", ""] {
        assert!(operation(root, clone, "project", path).is_err());
    }
    let pending = operation(root, clone, "project", "later").unwrap();
    std::fs::create_dir(root.join("later")).unwrap();
    let err = work(root, pending, &Cancel::default()).err().unwrap();
    assert!(err.contains("already exists"));
    assert!(new_folder(root, Path::new(".git/config/new")).is_err());
    assert!(new_folder(root, Path::new("nested/new")).is_ok());
    #[cfg(unix)]
    {
        let elsewhere = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), root.join("linked")).unwrap();
        assert!(new_folder(root, Path::new("linked/sub")).is_err());
        assert!(!elsewhere.path().join("sub").exists());
    }
}

#[test]
fn conflict_resume_and_stash_keep_working_changes() {
    for (start, finish) in [
        ("Merge", "Continue merge"),
        ("Cherry-pick", "Continue cherry-pick"),
    ] {
        let tmp = repo();
        let root = tmp.path();
        let stop = Cancel::default();
        record(root, "base\n", "base");
        execute(root, "Create branch", "incoming", "").unwrap();
        record(root, "remote\n", "incoming");
        execute(root, "Switch branch", "main", "").unwrap();
        record(root, "local\n", "local");
        std::fs::write(root.join("README.md"), "my work\n").unwrap();
        execute(root, "Stash tracked changes", "save work", "").unwrap();
        assert!(scan(root, &stop).unwrap().files.is_empty());
        assert!(execute(root, start, "incoming", "").is_err());
        let saved = scan(root, &stop).unwrap();
        assert!(saved.files[0].conflict());
        let update = work(root, Action::Merge("README.md".into()), &stop).unwrap();
        let Some(View::Merge(path, fields)) = update.view else {
            panic!("Missing stages")
        };
        assert_eq!(fields, ["base\n", "local\n", "remote\n"]);
        assert_eq!(path, root.join("README.md"));
        assert!(execute(root, finish, "", "").is_err());
        assert!(scan(root, &stop).unwrap().files[0].conflict());
        std::fs::write(&path, "local\nremote\n").unwrap();
        work(
            root,
            Action::Run(saved.files[0].stage(root, false, true)),
            &stop,
        )
        .unwrap();
        execute(root, finish, "", "").unwrap();
        assert!(scan(root, &stop).unwrap().files.is_empty());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "local\nremote\n");
        assert_eq!(
            run(root, &["show", "stash@{0}:README.md"], &stop).unwrap(),
            "my work\n"
        );
    }
}

#[test]
fn interrupted_rebase_is_recoverable() {
    let tmp = repo();
    let root = tmp.path();
    let stop = Cancel::default();
    for contents in ["base", "first", "second"] {
        record(root, contents, contents);
    }
    let head = run(root, &["rev-parse", "HEAD"], &stop).unwrap();
    let mut plan = Rebase::load(root, "HEAD~2", &stop).unwrap();
    plan.todo.swap(0, 1);
    assert!(plan.run(root, &stop).is_err());
    assert!(scan(root, &stop).unwrap().files[0].conflict());
    execute(root, "Abort rebase", "", "").unwrap();
    assert_eq!(head, run(root, &["rev-parse", "HEAD"], &stop).unwrap());
    assert_eq!(
        std::fs::read_to_string(root.join("README.md")).unwrap(),
        "second"
    );
    assert!(scan(root, &stop).unwrap().files.is_empty());
}

#[test]
fn parse_paths_and_conflicts() {
    let parsed =
        parse_status("## main\0R  new name\0old name\0UU conflicted\0?? with\nnewline\0").unwrap();
    assert_eq!(parsed.files[0].old.as_deref(), Some("old name"));
    assert!(parsed.files[1].conflict());
    assert_eq!(parsed.files[2].path, "with\nnewline");
    assert!(parse_status("## main\0R  broken\0").is_err());
}
#[test]
fn interactive_staging_and_commit() {
    let temp = repo();
    let p = temp.path();
    let stop = Cancel::default();
    let name = "-a [file].txt";
    let path = p.join(name);
    std::fs::write(&path, "one\ntwo\nthree\n").unwrap();
    let status = scan(p, &stop).unwrap();
    assert!(!status.tracked);
    status.files[0]
        .stage(p, false, false)
        .capture(&stop)
        .unwrap();
    assert!(scan(p, &stop).unwrap().files[0].staged());
    run(p, &["commit", "-m", "Initial"], &stop).unwrap();
    let modified = "one\nnew\ntwo\nnewer\nthree\n";
    std::fs::write(&path, modified).unwrap();
    let mut d = diff(p, name, false, &stop).unwrap();
    let line = d.hunks[0].lines().position(|s| s == "+new").unwrap();
    d.selected.insert((0, line));
    d.patch(p, 0).unwrap().capture(&stop).unwrap();
    let show = || run(p, &["show", &format!(":{name}")], &stop).unwrap();
    assert_eq!(show(), "one\nnew\ntwo\nthree\n");
    diff(p, name, true, &stop)
        .unwrap()
        .patch(p, 0)
        .unwrap()
        .capture(&stop)
        .unwrap();
    assert_eq!(show(), "one\ntwo\nthree\n");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), modified);
    diff(p, name, false, &stop)
        .unwrap()
        .patch(p, 0)
        .unwrap()
        .capture(&stop)
        .unwrap();
    assert_eq!(show(), modified);
    run(p, &["commit", "-m", "Second"], &stop).unwrap();
    assert!(scan(p, &stop).unwrap().files.is_empty());
}
#[test]
fn separated_hunks_and_partial_reverse_leave_disk_intact() {
    let tmp = repo();
    let root = tmp.path();
    let stop = Cancel::default();
    let base = (0..36).map(|i| format!("item {i}\n")).collect::<String>();
    record(root, &base, "source");
    let extra = base.replace("item 32\n", "item 32\nadded one\nadded two\n");
    let modified = extra.replace("item 2\n", "change\n");
    let path = root.join("README.md");
    std::fs::write(&path, &modified).unwrap();
    let d = diff(root, "README.md", false, &stop).unwrap();
    assert_eq!(d.hunks.len(), 2);
    let patch = d.patch(root, 1).unwrap();
    patch.capture(&stop).unwrap();
    let indexed = || run(root, &["show", ":README.md"], &stop).unwrap();
    assert_eq!(indexed(), extra);
    assert!(patch.capture(&stop).is_err());
    assert_eq!(indexed(), extra);
    let mut staged = diff(root, "README.md", true, &stop).unwrap();
    let added = staged.hunks[0]
        .lines()
        .position(|s| s == "+added one")
        .unwrap();
    staged.selected.insert((0, added));
    staged.patch(root, 0).unwrap().capture(&stop).unwrap();
    assert_eq!(indexed(), extra.replace("added one\n", ""));
    assert_eq!(std::fs::read_to_string(path).unwrap(), modified);
}

#[test]
fn reordered_plan_handles_dirty_or_changed_head_without_losing_files() {
    let tmp = repo();
    let root = tmp.path();
    let stop = Cancel::default();
    record(root, "base", "base");
    for name in ["first", "second"] {
        std::fs::write(root.join(name), name).unwrap();
        run(root, &["add", "--", name], &stop).unwrap();
        run(root, &["commit", "-m", name], &stop).unwrap();
    }
    let mut plan = Rebase::load(root, "HEAD~2", &stop).unwrap();
    plan.todo.swap(0, 1);
    let path = root.join("new work");
    std::fs::write(&path, "draft").unwrap();
    assert!(plan.run(root, &stop).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "draft");
    std::fs::remove_file(&path).unwrap();
    plan.run(root, &stop).unwrap();
    assert!(plan.run(root, &stop).is_err());
    let subjects = run(root, &["log", "--format=%s", "-3"], &stop).unwrap();
    assert_eq!(
        subjects.lines().collect::<Vec<_>>(),
        ["first", "second", "base"]
    );
    for name in ["first", "second"] {
        assert_eq!(std::fs::read_to_string(root.join(name)).unwrap(), name);
    }
}

#[test]
fn rewrites_only_reviewed_clean_history() {
    let temp = repo();
    let p = temp.path();
    let stop = Cancel::default();
    for name in ["Initial", "A", "B"] {
        std::fs::write(p.join(name), name).unwrap();
        run(p, &["add", "--", name], &stop).unwrap();
        run(p, &["commit", "-m", name], &stop).unwrap();
    }
    let mut plan = Rebase::load(p, "HEAD~2", &stop).unwrap();
    plan.todo[1].0 = "fixup".into();
    plan.run(p, &stop).unwrap();
    assert_eq!(
        run(p, &["rev-list", "--count", "HEAD"], &stop)
            .unwrap()
            .trim(),
        "2"
    );
    assert!(plan.run(p, &stop).is_err());
    assert!(p.join("A").exists() && p.join("B").exists());
}
