use super::*;

fn run(text: &str, program: &str) -> (Buffer, Keys) {
    let mut b = Buffer::new(text);
    let mut k = Keys::default();
    k.reset("Vim");
    for c in program.chars() {
        if c == '⎋' {
            k.escape(&mut b);
        } else {
            k.text(&mut b, &c.to_string(), &Settings::default());
        }
    }
    (b, k)
}

#[test]
fn counted_objects_and_character_seeks() {
    for (src, keys, want) in [
        ("outer(a(b)c)", "fbdi(", "outer(a()c)"),
        ("outer(a(b)c)", "fb2da)", "outer"),
        ("run[\"x\\\"y\"]", "di\"", "run[\"\"]"),
        ("one-two three", "diW", " three"),
        ("one two", "wdaw", "one"),
        ("a b c d e", "2d2w", "e"),
        ("a\nb\nc\nd\ne", "2d2d", "e"),
        ("a b.c.d", "d2f.", "d"),
        ("xx←z", "dt←", "←z"),
        ("a🌿b🌿c", "f🌿;x", "a🌿bc"),
        ("azbzcd", "tz;x", "azzcd"),
        ("alpha", "dfZ", "alpha"),
        ("alpha", "di]", "alpha"),
        ("alpha", "dx", "alpha"),
        ("a\nb\nc", "dj", "c"),
        ("a\nb\nc", "3ggdd", "a\nb\n"),
    ] {
        let (b, k) = run(src, keys);
        assert_eq!(b.rope().to_string(), want, "{keys} on {src}");
        assert_eq!(k.mode, Mode::Normal);
    }
}
#[test]
fn visual_block_tracks_active_corner_and_transactions() {
    let (mut b, mut keys) = run("ab\ncd\nef\ngh", "");
    let cfg = Settings::default();
    keys.key(&mut b, Key::V, Modifiers::COMMAND, &cfg);
    keys.text(&mut b, "jjl", &cfg);
    assert_eq!(b.selection_texts(), ["ef", "cd", "ab"]);
    keys.text(&mut b, "hkd", &cfg);
    assert_eq!(b.rope().to_string(), "b\nd\nef\ngh");
    assert!(b.undo());
    assert_eq!(b.rope().to_string(), "ab\ncd\nef\ngh");
    let (mut b, mut keys) = run("\t猫x\na\n\t猫y", "l");
    keys.visual_mode(&mut b, Mode::Block, cfg.tabs);
    keys.text(&mut b, "2jd", &cfg);
    assert_eq!(b.rope().to_string(), "\tx\na\n\ty");
}
#[test]
fn visual_line_reversal_and_inclusive_graphemes() {
    for (src, keys, want) in [
        ("a\nb\nc\nd", "2ggVjkkd", "c\nd"),
        ("a👩‍💻z", "vld", "z"),
        ("a👩‍💻z", "lvhd", "z"),
        ("a {hi}", "fhvi}d", "a {}"),
        ("aa\nbb\ncc", "Vjd", "cc"),
    ] {
        let (b, _) = run(src, keys);
        assert_eq!(b.rope().to_string(), want, "{keys} on {src}");
    }
}
#[test]
fn multiple_cursors_succeed_together_or_cancel() {
    let (mut b, mut keys) = run("a(b)\nc(d)", "");
    let cfg = Settings::default();
    b.set_selections(vec![Sel::caret(2), Sel::caret(7)]);
    let initial = b.selections.clone();
    keys.text(&mut b, "dfb", &cfg);
    assert_eq!(b.selections, initial);
    assert_eq!(b.id(), 0);
    keys.text(&mut b, "di)", &cfg);
    assert_eq!(b.rope().to_string(), "a()\nc()");
    keys.text(&mut b, "\"1p", &cfg);
    assert_eq!(b.rope().to_string(), "a(b)\nc(d)");
    assert_eq!(b.selections.len(), 2);
}
#[test]
fn indexed_register_rotation_split_filter_and_history() {
    let mut b = Buffer::new("α,,bb,🌿");
    let cfg = Settings::default();
    let mut keys = Keys::default();
    keys.reset("Select");
    keys.text(&mut b, "%S", &cfg);
    assert_eq!(keys.command, "Split selections");
    select_regex(&mut b, ",", &keys.command).unwrap();
    assert_eq!(b.selection_texts(), ["α", "bb", "🌿"]);
    keys.text(&mut b, "2)", &cfg);
    assert_eq!(b.selection_texts(), ["🌿", "α", "bb"]);
    keys.text(&mut b, "J", &cfg);
    select_regex(&mut b, "bb", &keys.command).unwrap();
    assert_eq!(b.selection_texts(), ["🌿", "α"]);
    keys.text(&mut b, "\"#p", &cfg);
    assert_eq!(b.rope().to_string(), "2,,bb,1");
    assert!(b.undo());
    assert_eq!(b.rope().to_string(), "α,,bb,🌿");
    let before = b.selections.clone();
    assert!(select_regex(&mut b, "[", "Split selections").is_err());
    assert_eq!(before, b.selections);
}
#[test]
fn registers_macros_marks_and_repeat() {
    let (b, k) = run("abcdef", "\"ax\"Ax\"_x");
    assert_eq!(b.rope().to_string(), "def");
    assert_eq!(k.registers[&'a'], ["ab"]);
    assert_eq!(k.registers[&'1'], ["b"]);
    assert_eq!(k.registers[&'2'], ["a"]);
    let (b, _) = run("abcdef", "qaxq2@a@@.");
    assert_eq!(b.rope().to_string(), "f");
    let (b, k) = run("a\nb\nc", "ma3gg'a");
    assert_eq!(b.primary().head, 0);
    assert_eq!(k.jump_from, Some(4));
}
