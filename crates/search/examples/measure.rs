use editor_buffer::{Buffer, DEFAULT_LIMIT, Opened, Selection};
use editor_search::{Options, scan};
use std::{
    fs::{self, File},
    io::{Seek, SeekFrom, Write},
    sync::atomic::AtomicBool,
    time::Instant,
};
fn main() {
    let temp = tempfile::tempdir().unwrap();
    let large = temp.path().join("sparse.log");
    let mut f = File::create(&large).unwrap();
    f.write_all(&vec![b'x'; 65_536]).unwrap();
    let offset = 3 * 1024 * 1024 * 1024;
    f.seek(SeekFrom::Start(offset)).unwrap();
    f.write_all(b"SIGIL end").unwrap();
    drop(f);
    let now = Instant::now();
    let Opened::Large(file) = editor_buffer::open(&large, DEFAULT_LIMIT).unwrap() else {
        panic!()
    };
    assert!(file.page(0, 65536).unwrap().starts_with("xxx"));
    assert!(file.page(offset, 65536).unwrap().contains("SIGIL end"));
    println!(
        "Sparse 3 GiB + 9, two page reads {:?}, mapped {}",
        now.elapsed(),
        file.mapped()
    );
    let folder = temp.path().join("project");
    fs::create_dir(&folder).unwrap();
    let source = "pub fn edit(s: &str) -> String { s.to_string() }\n".repeat(1500);
    for i in 0..100 {
        fs::write(
            folder.join(format!("part{i}.rs")),
            format!("{source}// pending migration\n"),
        )
        .unwrap()
    }
    let start = Instant::now();
    let summary = scan(
        &folder,
        &Options {
            query: "pending migration".into(),
            ..Default::default()
        },
        &AtomicBool::new(false),
        |_| true,
    )
    .unwrap();
    assert_eq!(summary.hits, 100);
    println!(
        "Search {} bytes, 100 files, {} matches {:?}",
        100 * (source.len() + 21),
        summary.hits,
        start.elapsed()
    );
    let mut b = Buffer::new(&source.repeat(16));
    let mut times = Vec::new();
    for i in 0..1000 {
        let p = i * 993 % b.rope().len_chars();
        b.set_selections(vec![Selection::caret(p)]);
        let start = Instant::now();
        b.insert("λ");
        times.push(start.elapsed());
    }
    times.sort();
    println!(
        "1000 insertions on {} bytes p50 {:?} p95 {:?} p99 {:?}",
        source.len() * 16,
        times[499],
        times[949],
        times[989]
    );
}
