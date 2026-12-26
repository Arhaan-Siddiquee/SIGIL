use editor_buffer::*;
use std::{
    fs,
    io::{self, Seek, SeekFrom, Write},
    sync::atomic::AtomicBool,
};
use tempfile::tempdir;
#[test]
fn durable_branches_and_corruption_detection() {
    let tmp = tempdir().unwrap();
    let recovery = tmp.path().join("state");
    let mut b = Buffer::new("base\r\n");
    b.insert("initial");
    let fork = b.id();
    b.insert("-A");
    let a = b.id();
    b.undo();
    b.insert("-β");
    let beta = b.id();
    b.set_encoding(Encoding::Utf16Be);
    b.set_ending(Ending::Cr);
    b.checkpoint(&recovery, true).unwrap();
    let mut b = Buffer::restore(&recovery).unwrap();
    assert!(b.dirty());
    assert_eq!(b.history().len(), 6);
    assert_eq!(b.encoding(), Encoding::Utf16Be);
    assert_eq!(b.ending(), Ending::Cr);
    assert_eq!(b.rope().to_string(), "initial-βbase\n");
    assert!(b.jump_to(a));
    assert_eq!(b.rope().to_string(), "initial-Abase\n");
    assert!(b.jump_to(fork));
    assert!(b.jump_to(beta));
    assert_eq!(b.encoding(), Encoding::Utf8);
    assert_eq!(b.ending(), Ending::CrLf);
    b.checkpoint(&recovery, false).unwrap();
    assert_eq!(Buffer::restore(&recovery).unwrap().history().len(), 1);
    fs::write(&recovery, b"{").unwrap();
    assert!(Buffer::restore(&recovery).is_err());
}

#[test]
fn async_save_conflicts_and_atomicity() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("source");
    let mut b = Buffer::new("a\r\nb\nc\rd");
    let first = b.snapshot();
    b.insert("✓");
    b.mark_saved(first.save(&path, false).unwrap());
    assert!(b.dirty());
    assert!(!b.changed_on_disk().unwrap());
    assert_eq!(fs::read_to_string(&path).unwrap(), "a\r\nb\nc\rd");
    b.undo();
    assert!(!b.dirty());
    b.redo();
    fs::write(&path, "b\r\na\nc\rd").unwrap();
    assert!(b.changed_on_disk().unwrap());
    assert_eq!(
        b.snapshot().save(&path, false).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "b\r\na\nc\rd");
    b.mark_saved(b.snapshot().save(&path, true).unwrap());
    assert!(!b.dirty());
    assert_eq!(fs::read_to_string(&path).unwrap(), "✓a\r\nb\nc\rd");
    fs::remove_file(&path).unwrap();
    assert!(b.snapshot().save(&path, false).is_err());
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
}
#[test]
fn encoding_and_pagination_round_trip() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("source");
    let text = "東京\r\nhello🧑🏼‍🚀é\nδ\rx";
    for enc in [
        Encoding::Utf8,
        Encoding::Utf8Bom,
        Encoding::Utf16Le,
        Encoding::Utf16Be,
    ] {
        let mut b = Buffer::new(text);
        b.set_encoding(enc);
        b.snapshot().save(&path, true).unwrap();
        let loaded = Buffer::load(&path).unwrap();
        assert_eq!(loaded.encoding(), enc);
        assert_eq!(loaded.rope(), b.rope());
        let Opened::Large(file) = open(&path, 1).unwrap() else {
            panic!()
        };
        for n in 1..16 {
            let s = (0..file.len())
                .step_by(n)
                .map(|p| file.page(p, n).unwrap())
                .collect::<String>();
            assert_eq!(s, text, "{enc} width {n}");
        }
        assert!(
            file.find("hello🧑🏼", 0, &AtomicBool::new(false))
                .unwrap()
                .is_some()
        );
        assert!(file.edit(1).is_err());
        assert_eq!(file.edit(1024).unwrap().rope(), b.rope());
        while file.index_next(3).unwrap().0 < file.len() {}
        assert_eq!(file.index_next(0).unwrap(), (file.len(), 4));
        assert_eq!(
            file.page(file.line_offset(1).unwrap().unwrap(), 10)
                .unwrap()
                .chars()
                .take(5)
                .collect::<String>(),
            "hello"
        );
    }
}
#[test]
fn binary_map_and_truncation() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("binary");
    fs::write(&path, [255, 0, 45, 88]).unwrap();
    let Opened::Large(mut file) = open(&path, DEFAULT_LIMIT).unwrap() else {
        panic!()
    };
    assert!(file.binary());
    assert!(file.edit(DEFAULT_LIMIT).is_err());
    file.map_snapshot(4096, &AtomicBool::new(false)).unwrap();
    assert!(file.mapped());
    assert!(file.page(0, 4).unwrap().contains("ff 00 2d 58"));
    fs::write(&path, []).unwrap();
    assert!(file.page(0, 4).is_err());
}
#[test]
fn sparse_multigigabyte_and_search_boundary() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("large");
    let mut f = fs::File::create(&path).unwrap();
    f.write_all(&vec![b'x'; 256 * 1024 - 2]).unwrap();
    f.write_all(b"boundary\nrow two").unwrap();
    let pos = 3 * 1024 * 1024 * 1024;
    f.seek(SeekFrom::Start(pos)).unwrap();
    f.write_all(b"0123456789").unwrap();
    drop(f);
    let Opened::Large(file) = open(&path, DEFAULT_LIMIT).unwrap() else {
        panic!()
    };
    assert!(!file.binary());
    assert_eq!(file.page(pos, 10).unwrap(), "0123456789");
    assert_eq!(
        file.find("boundary", 0, &AtomicBool::new(false)).unwrap(),
        Some(256 * 1024 - 2)
    );
    assert_eq!(
        file.find("789", pos, &AtomicBool::new(false)).unwrap(),
        Some(pos + 7)
    );
    assert_eq!(
        file.find("789", 0, &AtomicBool::new(true))
            .unwrap_err()
            .kind(),
        io::ErrorKind::Interrupted
    );
    assert_eq!(file.index_next(300_000).unwrap(), (300_000, 2));
    assert_eq!(file.line_offset(1).unwrap(), Some(256 * 1024 + 7));
    assert_eq!(file.line_offset(2).unwrap(), None);
    fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(4)
        .unwrap();
    assert!(file.page(pos, 10).is_err());
}
#[cfg(unix)]
#[test]
fn refuses_symlink_replacement_and_hard_links() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("file");
    let other = tmp.path().join("other");
    fs::write(&path, "one").unwrap();
    let b = Buffer::load(&path).unwrap();
    fs::hard_link(&path, &other).unwrap();
    assert!(b.snapshot().save(&path, false).is_err());
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(&other, &path).unwrap();
    assert!(b.snapshot().save(&path, true).is_err());
    assert_eq!(fs::read_to_string(&other).unwrap(), "one");
}
