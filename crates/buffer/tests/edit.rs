use editor_buffer::*;
use unicode_segmentation::UnicodeSegmentation;

#[test]
fn every_unicode_boundary_across_chunks() {
    let part = "a🇺🇳👨‍👩‍👧‍👧क्‍षé💻z\u{0308}🖐🏿✯\n";
    let text = part.repeat(150);
    let b = Buffer::new(&text);
    let mut pos = 0;
    for g in text.graphemes(true) {
        let next = pos + g.chars().count();
        assert_eq!(b.next_grapheme(pos), next, "{pos}, {g}");
        assert_eq!(b.prev_grapheme(next), pos, "{pos}, {g}");
        pos = next;
    }
    assert_eq!(b.prev_grapheme(0), 0);
    assert_eq!(b.next_grapheme(pos), pos);
    for i in 0..=pos {
        let (row, col) = b.to_utf16(i);
        assert_eq!(b.from_utf16(row, col), Some(i));
    }
    assert_eq!(b.from_utf16(0, 2), None);
    assert_eq!(b.from_utf16(0, usize::MAX), None);
    assert_eq!(b.from_utf16(usize::MAX, 0), None);
}
#[test]
fn generated_differential_edits() {
    let mut b = Buffer::new("");
    let mut oracle = String::new();
    // Stable deterministic corpus, including multi-byte and multi-scalar text.
    let mut seed = 103355709u64;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (seed >> 32) as usize % n
    };
    let pieces = [
        "",
        "hello",
        "a\nb\n",
        "🧡",
        "東京",
        "\n",
        "‍👨",
        "👩🏿‍🚀",
        "δ",
        "é",
    ];
    for i in 0..4000 {
        let n = oracle.chars().count();
        let x = next(n + 1);
        let y = (x + next(5)).min(n);
        let code = pieces[next(pieces.len())];
        let before = b.snapshot();
        let range = oracle.char_indices().nth(x).map_or(oracle.len(), |a| a.0)
            ..oracle.char_indices().nth(y).map_or(oracle.len(), |a| a.0);
        b.set_selections(vec![Selection { anchor: x, head: y }]);
        b.insert(code);
        if i % 17 == 0 && (x != y || !code.is_empty()) {
            assert!(b.undo());
            assert_eq!(b.rope().to_string(), oracle);
            assert!(b.redo());
        }
        assert_eq!(before.rope().to_string(), oracle);
        oracle.replace_range(range, code);
        assert_eq!(b.rope().to_string(), oracle, "step {i}");
        assert!(b.history().len() <= 512);
    }
}
#[test]
fn selection_history_records_one_step_per_drag() {
    let mut b = Buffer::new(&"a".repeat(256));
    let mut continued = b.update_drag(vec![Selection::caret(0)], false);
    assert!(!continued);
    for head in 1..256 {
        continued = b.update_drag(vec![Selection { anchor: 0, head }], continued);
    }
    assert!(b.undo_selection());
    assert_eq!(b.primary(), Selection::caret(0));
    assert!(!b.undo_selection());
}
#[test]
fn rectangle_uses_visual_columns_in_both_directions() {
    let mut b = Buffer::new("a\t12\n界e\u{301} 34\n    56\n");
    let (top, left) = b.visual_position(2, 4);
    let (bottom, right) = b.visual_position(b.rope().line_to_char(2) + 6, 4);
    assert_eq!((top, left, bottom, right), (0, 4, 2, 6));
    assert_eq!(b.visual_position(2, 8), (0, 8));
    assert_eq!(b.visual_position(7, 4), (1, 2));
    assert_eq!(b.visual_position(8, 4), (1, 3));
    assert_eq!(b.visual_position(usize::MAX, 0), (3, 0));
    b.select_rectangle(top, left, bottom, right, 4);
    assert_eq!(b.selection_texts(), ["56", "34", "12"]);
    b.select_rectangle(bottom, right, top, left, 4);
    assert_eq!(b.selection_texts(), ["12", "34", "56"]);
    b.insert("Z");
    assert_eq!(b.rope().to_string(), "a\tZ\n界e\u{301} Z\n    Z\n");
    assert!(b.undo());
    assert_eq!(b.selection_texts(), ["12", "34", "56"]);
}
#[test]
fn multicursor_merge_rectangle_and_transactions() {
    let mut b = Buffer::new("a\tbc\nb\tde\nc\tfg");
    b.select_rectangle(0, 4, 2, 6, 4);
    assert_eq!(b.selection_texts(), ["fg", "de", "bc"]);
    assert!(b.replace_selections(&["3".into(), "2".into(), "1".into()]));
    assert_eq!(b.rope().to_string(), "a\t1\nb\t2\nc\t3");
    assert_eq!(b.primary().head, 11);
    assert!(b.undo());
    let id = b.id();
    assert!(!b.apply_edits(vec![(0..4, "u".into()), (3..5, "y".into())]));
    assert!(!b.apply_edits(vec![(0..50, "u".into())]));
    assert_eq!(b.id(), id);
    b.set_selections(vec![
        Selection { anchor: 3, head: 1 },
        Selection { anchor: 2, head: 4 },
        Selection::caret(3),
    ]);
    assert_eq!(b.selections, [Selection { anchor: 4, head: 1 }]);
    b.insert("xxx");
    assert_eq!(b.rope().to_string(), "axxx\nb\tde\nc\tfg");
    b.select_all();
    assert!(b.undo_selection());
    assert_eq!(b.primary(), Selection::caret(4));
}
#[test]
fn lines_words_and_graphemes() {
    let mut b = Buffer::new("one\ntwo three\nfour");
    b.set_selections(vec![Selection::caret(4)]);
    b.move_lines(false);
    assert_eq!(b.rope().to_string(), "one\nfour\ntwo three");
    assert_eq!(b.primary().head, 9);
    b.move_lines(true);
    assert_eq!(b.rope().to_string(), "one\ntwo three\nfour");
    assert_eq!(b.primary().head, 4);
    assert_eq!(b.prev_word(8), 4);
    assert_eq!(b.next_word(4), 8);
    b.duplicate_lines();
    assert_eq!(b.rope().to_string(), "one\ntwo three\ntwo three\nfour");
    b.delete_lines();
    assert_eq!(b.rope().to_string(), "one\ntwo three\nfour");
    b.select_all();
    b.indent(2, true);
    assert_eq!(b.rope().to_string(), "  one\n  two three\n  four");
    b.outdent(2);
    assert_eq!(b.rope().to_string(), "one\ntwo three\nfour");
    let mut t = Buffer::new("é💻abc");
    assert_eq!(t.wrap_line(0, 3, 4), [0..3, 3..6]);
    t.delete();
    assert_eq!(t.rope().to_string(), "💻abc");
    t.set_selections(vec![Selection::caret(1)]);
    t.backspace();
    assert_eq!(t.rope().to_string(), "abc");
}
