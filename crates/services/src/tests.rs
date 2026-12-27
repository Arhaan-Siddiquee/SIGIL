use super::*;
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::Arc,
};
use tempfile::tempdir;
fn auth() -> Authorization {
    Authorization {
        trusted: true,
        confirmed: true,
        write: true,
    }
}
fn make(root: &Path, plugin: usize, action: usize, fields: &[(&str, &str)]) -> Request {
    Request {
        root: root.to_owned(),
        plugin,
        action,
        page: 0,
        values: fields
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}
fn invoke(r: &Request) -> Result<Output, String> {
    run(r, auth(), &Arc::new(AtomicBool::new(false)))
}
#[test]
fn guests_enforce_approval() {
    let root = Path::new(".");
    for (i, expected) in [(0, 101), (1, 201), (2, 301)] {
        let r = make(root, i, 1, &[("driver", "Cargo")]);
        assert!(
            r.route(Authorization {
                trusted: false,
                ..auth()
            })
            .is_err()
        );
        assert!(
            r.route(Authorization {
                confirmed: false,
                ..auth()
            })
            .is_err()
        );
        assert_eq!(r.route(auth()).unwrap(), expected);
    }
    assert!(
        make(root, 0, 3, &[])
            .route(Authorization {
                write: false,
                ..auth()
            })
            .is_err()
    );
    assert!(
        make(root, 1, 1, &[("body", "rejected")])
            .route(auth())
            .is_err()
    );
    assert!(make(root, 2, 3, &[("driver", "Go")]).route(auth()).is_err());
}

#[test]
fn sqlite_schema_pagination_writes_and_permissions() {
    let tmp = tempdir().unwrap();
    let mut r = make(
        tmp.path(),
        0,
        3,
        &[
            ("driver", "SQLite"),
            ("path", "store.db"),
            ("sql", "CREATE TABLE items(id INTEGER)"),
        ],
    );
    invoke(&r).unwrap();
    r.values.insert(
        "sql".into(),
        "INSERT INTO items VALUES ".to_owned()
            + &(0..32)
                .map(|i| format!("({i})"))
                .collect::<Vec<_>>()
                .join(","),
    );
    invoke(&r).unwrap();
    r.action = 1;
    assert_eq!(invoke(&r).unwrap().rows[0][1], "items");
    r.action = 2;
    assert!(invoke(&r).is_err());
    r.values
        .insert("sql".into(), "SELECT id FROM items ORDER BY id".into());
    let first = invoke(&r).unwrap();
    assert_eq!(first.rows.len(), 25);
    assert!(first.more);
    r.page = 1;
    assert_eq!(invoke(&r).unwrap().rows.len(), 7);
    r.values.insert("path".into(), "../outer.db".into());
    assert!(invoke(&r).is_err());
}

#[test]
fn rest_loopback_resolves_variables_and_preserves_body() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let listener_thread = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut body = vec![];
        let mut bytes = [0; 512];
        while !body.ends_with(b"payload") {
            let n = socket.read(&mut bytes).unwrap();
            assert_ne!(n, 0);
            body.extend_from_slice(&bytes[..n]);
        }
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\ndone")
            .unwrap();
        String::from_utf8(body).unwrap()
    });
    let r = make(
        Path::new("."),
        1,
        2,
        &[
            ("url", "http://127.0.0.1:{{PORT}}/echo"),
            ("variables", &format!("PORT={port}")),
            ("body", "payload"),
            ("headers", "X-Check: 1"),
        ],
    );
    let output = invoke(&r).unwrap();
    assert!(output.text.contains("200 OK") && output.text.ends_with("done"));
    let sent = listener_thread.join().unwrap();
    assert!(sent.contains("POST /echo") && sent.contains("X-Check: 1"));
    assert!(
        invoke(&make(
            Path::new("."),
            1,
            1,
            &[("url", "file:///etc/passwd")]
        ))
        .is_err()
    );
}

#[test]
fn python_discovery_individual_suite_and_navigation() {
    let tmp = tempdir().unwrap();
    std::fs::write(tmp.path().join("test_calc.py"),"import unittest\nclass TestCalc(unittest.TestCase):\n def test_add(self): self.assertEqual(3+4,7)\n def test_failure(self): self.fail('fixture')\n").unwrap();
    let mut r = make(
        tmp.path(),
        2,
        1,
        &[("driver", "Python unittest"), ("directory", ".")],
    );
    let list = invoke(&r).unwrap().tests;
    assert_eq!(list.len(), 2);
    r.action = 3;
    r.values.insert("test".into(), list[0].clone());
    assert!(invoke(&r).unwrap().text.contains("Ran 1 test"));
    r.action = 2;
    let result = invoke(&r).unwrap();
    assert!(result.text.contains("FAILED"));
    assert_eq!(result.links[0].1, 3);
}

#[cfg(feature = "postgres-fixture")]
#[test]
fn postgres_live_read_and_schema() {
    let port = std::env::var("EDITOR_PG_TEST_PORT").unwrap();
    let user = std::env::var("EDITOR_PG_TEST_USER").unwrap();
    let mut r = make(
        Path::new("."),
        0,
        2,
        &[
            ("driver", "PostgreSQL"),
            ("host", "127.0.0.1"),
            ("port", &port),
            ("database", "postgres"),
            ("user", &user),
            ("sql", "SELECT generate_series(1,29) AS item"),
        ],
    );
    let page = invoke(&r).unwrap();
    assert_eq!(page.rows.len(), 25);
    assert!(page.more);
    r.page = 1;
    assert_eq!(invoke(&r).unwrap().rows.len(), 4);
    r.page = 0;
    r.action = 1;
    invoke(&r).unwrap();
}
