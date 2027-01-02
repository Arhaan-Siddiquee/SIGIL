//! Parse the supported subset explicitly. Never interpret a server-provided
//! string as code, a file name to load, or an environment-variable lookup.
use crate::{document::Doc, session::Result};
use serde_json::Value;
use std::{collections::BTreeMap, ops::Range};

pub type Stops = Vec<Vec<Range<usize>>>;

pub struct Expansion {
    pub text: String,
    pub stops: Stops,
}

pub fn expand(src: &str) -> Result<Expansion> {
    if src.len() > 64 * 1024 {
        return Err("Snippet exceeds 64 KiB".into());
    }
    let src = src.replace("\r\n", "\n").replace('\r', "\n");
    let mut chars = src.chars().peekable();
    let mut literals = Vec::new();
    let mut literal = String::new();
    let mut defaults = BTreeMap::<u32, String>::new();
    while let Some(c) = chars.next() {
        match c {
            '\\' => literal.push(chars.next().ok_or("Incomplete snippet escape")?),
            '$' => {
                let braced = chars.next_if_eq(&'{').is_some();
                let mut index = String::new();
                while let Some(ch) = chars.next_if(char::is_ascii_digit) {
                    index.push(ch)
                }
                let n = index
                    .parse::<u32>()
                    .map_err(|_| "Expected a numeric tab stop")?;
                if braced {
                    if chars.next_if_eq(&':').is_some() {
                        let mut text = String::new();
                        loop {
                            match chars.next().ok_or("Unclosed snippet")? {
                                '}' => break,
                                '\\' => text.push(chars.next().ok_or("Incomplete snippet escape")?),
                                '$' | '{' => return Err("Nested snippets are unsupported".into()),
                                c => text.push(c),
                            }
                        }
                        if defaults
                            .insert(n, text.clone())
                            .is_some_and(|previous| previous != text)
                        {
                            return Err("Inconsistent defaults for a repeated field".into());
                        }
                    } else if chars.next() != Some('}') {
                        return Err("Unsupported snippet expression".into());
                    }
                }
                if literals.len() >= 256 {
                    return Err("Too many snippet fields".into());
                }
                literals.push((std::mem::take(&mut literal), n));
            }
            _ => literal.push(c),
        }
    }
    let mut groups = BTreeMap::<u32, Vec<Range<usize>>>::new();
    let mut text = String::new();
    let mut cursor = 0;
    for (part, n) in literals {
        cursor += part.chars().count();
        text.push_str(&part);
        let start = cursor;
        if let Some(default) = defaults.get(&n) {
            text.push_str(default);
            cursor += default.chars().count();
        }
        if text.len() > 256 * 1024 {
            return Err("Expanded snippet exceeds 256 KiB".into());
        }
        groups.entry(n).or_default().push(start..cursor);
    }
    cursor += literal.chars().count();
    text.push_str(&literal);
    let end = groups
        .remove(&0)
        .unwrap_or_else(|| std::iter::once(cursor..cursor).collect());
    let stops = groups.into_values().chain([end]).collect();
    Ok(Expansion { text, stops })
}

// The primary edit is appended last, after all additionalTextEdits. Account
// for imports before it, using the same stable order as Doc::apply_edits.
pub(crate) fn position(doc: &Doc, edits: &[Value], stops: &mut Stops) -> Result<()> {
    let range = |edit: &Value| -> Result<Range<usize>> {
        let r = edit.get("range").unwrap_or(&edit["replace"]);
        let a = doc.offset(&r["start"]).ok_or("Invalid completion start")?;
        let b = doc.offset(&r["end"]).ok_or("Invalid completion end")?;
        if b < a {
            return Err("Reversed completion range".into());
        }
        Ok(a..b)
    };
    let (primary, other) = edits.split_last().ok_or("Missing completion edit")?;
    let start = range(primary)?.start;
    let mut offset = start;
    for edit in other {
        let r = range(edit)?;
        if r.end <= start {
            let text = edit["newText"].as_str().ok_or("Missing edit text")?;
            offset = offset
                .checked_sub(r.len())
                .ok_or("Overlapping completion edits")?
                + text.replace("\r\n", "\n").chars().count();
        }
    }
    for r in stops.iter_mut().flatten() {
        r.start += offset;
        r.end += offset;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn defaults_order_mirrors_unicode_and_final_caret() {
        let e = expand(r"($2, ${1:λ}, $1, ${2:🦀})$0").unwrap();
        assert_eq!(e.text, "(🦀, λ, λ, 🦀)");
        assert_eq!(
            e.stops,
            [
                vec![4..5, 7..8],
                vec![1..2, 10..11],
                std::iter::once(12..12).collect()
            ]
        );
        assert_eq!(expand(r"\$100\}").unwrap().text, "$100}");
        for bad in ["$HOME", "${1:${2:x}}", "${1:foo", "${1/old/new/}"] {
            assert!(expand(bad).is_err())
        }
    }
    #[test]
    fn position_after_import_and_surrogate_pair() {
        let doc = Doc {
            path: "demo.ts".into(),
            revision: 1,
            text: ropey::Rope::from_str("🦀 f"),
            cursor: 3,
            anchor: 3,
        };
        let edits = [
            json!({"range":{"start":doc.position(0),"end":doc.position(0)},"newText":"use x;\r\n"}),
            json!({"replace":{"start":doc.position(2),"end":doc.position(3)},"newText":"f(x)"}),
        ];
        let mut e = expand("f(${1:x})$0").unwrap();
        position(&doc, &edits, &mut e.stops).unwrap();
        assert_eq!(e.stops[0][0], 11..12);
        assert_eq!(e.stops[1][0], 13..13);
    }
}
