//! Resolve UTF-16 positions on the protocol worker. Only the active document
//! is synchronized per session, so other edits must be unversioned.
use crate::{
    document::{Doc, file_uri, uri},
    session::{Result, Row},
};
use editor_search::mapped_sources;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(crate) enum Preview<'a> {
    Single(&'a [Value]),
    Workspace(Row),
}

fn file(value: &Value) -> Result<PathBuf> {
    if value.as_str().is_some_and(|s| s.contains(['?', '#'])) {
        return Err("Ambiguous workspace URI".into());
    }
    file_uri(value).ok_or_else(|| "A local file URI is required".into())
}

pub(crate) fn edits<'a>(
    root: &Path,
    doc: &Doc,
    version: i32,
    edit: &'a Value,
) -> Result<Preview<'a>> {
    let here = uri(&doc.path)?;
    let mut files = BTreeMap::new();
    let mut add = |url: &Value, data: &'a Value, rev: &Value| -> Result<()> {
        let path = file(url)?;
        if !rev.is_null() && (url != &here || rev.as_i64() != Some(i64::from(version))) {
            return Err("Stale or unknown document version".into());
        }
        let edits = data.as_array().ok_or("Invalid workspace edits")?;
        if edits.iter().any(|item| item.get("annotationId").is_some()) {
            return Err("Annotated changes require separate confirmation".into());
        }
        if files.insert(path, edits).is_some() {
            return Err("Repeated document change. No edit applied.".into());
        }
        Ok(())
    };
    match (edit.get("documentChanges"), edit.get("changes")) {
        (Some(Value::Array(changes)), None) => {
            for change in changes {
                if change.get("kind").is_some() {
                    return Err(
                        "File operations are not supported. No partial edit applied.".into(),
                    );
                }
                let target = &change["textDocument"];
                add(&target["uri"], &change["edits"], &target["version"])?;
            }
        }
        (None, Some(Value::Object(changes))) => {
            for (url, edits) in changes {
                add(&Value::String(url.clone()), edits, &Value::Null)?;
            }
        }
        _ => return Err("Expected one unambiguous workspace edit".into()),
    }
    if files.len() == 1
        && let Some(items) = files.get(&file(&Value::String(here))?)
    {
        return Ok(Preview::Single(items));
    }
    let groups = files
        .into_iter()
        .map(|(p, edits)| (p, edits.iter().collect()))
        .collect();
    Ok(Preview::Workspace(prepare(root, doc, groups, true)?))
}

pub(crate) fn references(root: &Path, doc: &Doc, refs: &[Value]) -> Result<Row> {
    let mut groups = BTreeMap::new();
    for item in refs {
        groups
            .entry(file(&item["uri"])?)
            .or_insert_with(Vec::new)
            .push(item);
    }
    prepare(root, doc, groups, false)
}

fn prepare(
    root: &Path,
    doc: &Doc,
    groups: BTreeMap<PathBuf, Vec<&Value>>,
    editing: bool,
) -> Result<Row> {
    let current = doc.path.canonicalize().map_err(|e| e.to_string())?;
    let sources = mapped_sources(root, groups, |path, rope, item| {
        if current == path && rope != &doc.text {
            return Err("Save or reload the active document and repeat this request".into());
        }
        let d = Doc {
            text: rope.clone(),
            path: PathBuf::new(),
            revision: 0,
            cursor: 0,
            anchor: 0,
        };
        let range = &item["range"];
        let a = d
            .offset(&range["start"])
            .ok_or("Invalid UTF-16 range start")?;
        let b = d.offset(&range["end"]).ok_or("Invalid UTF-16 range end")?;
        let text = if editing {
            Some(
                item["newText"]
                    .as_str()
                    .ok_or("Missing replacement text")?
                    .to_owned(),
            )
        } else {
            None
        };
        Ok((a..b, text))
    })?;
    if sources.is_empty() {
        return Ok(Row::text("No changes"));
    }
    let count: usize = sources.iter().map(|s| s.hits().len()).sum();
    let kind = match (editing, count) {
        (true, 1) => "edit",
        (true, _) => "edits",
        (false, 1) => "reference",
        (false, _) => "references",
    };
    let units = if sources.len() == 1 { "file" } else { "files" };
    let mut row = Row::text(format!("{count} {kind} across {} {units}", sources.len()));
    row.workspace = Some(Arc::new(sources));
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::fixture;
    use serde_json::json;
    use std::fs;

    fn setup() -> (tempfile::TempDir, Doc, Value) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let mut d = fixture("🦀 one\n");
        d.path = root.join("one.ts");
        let other = root.join("two.ts");
        for path in [&d.path, &other] {
            fs::write(path, "🦀 one\r\n").unwrap();
        }
        let item = json!({"range":{"start":d.position(2),"end":d.position(5)}, "newText":"two"});
        let edit = json!({"documentChanges":[
            {"textDocument":{"uri":uri(&d.path).unwrap(),"version":2},"edits":[item]},
            {"textDocument":{"uri":uri(&other).unwrap(),"version":null},"edits":[item]}
        ]});
        (temp, d, edit)
    }
    #[test]
    fn review_maps_ranges_and_refuses_stale_writes() {
        let (tmp, doc, edit) = setup();
        let Preview::Workspace(row) = edits(tmp.path(), &doc, 2, &edit).unwrap() else {
            panic!()
        };
        let sources = row.workspace.unwrap();
        assert_eq!(sources.len(), 2);
        for src in sources.iter() {
            assert_eq!(src.original().rope().to_string(), "🦀 one\n");
            assert_eq!(src.live().rope().to_string(), "🦀 two\n");
            assert_eq!(src.hits()[0].range, 2..5);
        }
        fs::write(tmp.path().join("two.ts"), "external edit").unwrap();
        assert!(editor_search::commit(&sources, &[]).is_err());
        assert_eq!(fs::read_to_string(&doc.path).unwrap(), "🦀 one\r\n");
        assert_eq!(
            fs::read_to_string(tmp.path().join("two.ts")).unwrap(),
            "external edit"
        );
    }
    #[test]
    fn reject_entire_edit_on_unsafe_or_stale_member() {
        let (tmp, mut doc, edit) = setup();
        let outside = tempfile::NamedTempFile::new().unwrap();
        assert!(edits(tmp.path(), &doc, 3, &edit).is_err());
        for (field, value) in [
            (
                "/documentChanges/1/textDocument/uri",
                json!(uri(outside.path()).unwrap()),
            ),
            (
                "/documentChanges/1/textDocument/uri",
                json!(uri(&doc.path).unwrap()),
            ),
            (
                "/documentChanges/1/textDocument/uri",
                json!("https://example.invalid/remote"),
            ),
            ("/documentChanges/1/textDocument/version", json!(2)),
            ("/documentChanges/1/edits/0/range/start/character", json!(1)),
            (
                "/documentChanges/1",
                json!({"kind":"delete","uri":uri(&doc.path).unwrap()}),
            ),
        ] {
            let mut bad = edit.clone();
            *bad.pointer_mut(field).unwrap() = value;
            assert!(edits(tmp.path(), &doc, 2, &bad).is_err(), "{field}");
        }
        let mut overlap = edit.clone();
        overlap["documentChanges"][1]["edits"]
            .as_array_mut()
            .unwrap()
            .push(edit["documentChanges"][1]["edits"][0].clone());
        assert!(edits(tmp.path(), &doc, 2, &overlap).is_err());
        doc.text.insert(0, "changed");
        assert!(edits(tmp.path(), &doc, 2, &edit).is_err());
        assert_eq!(fs::read_to_string(&doc.path).unwrap(), "🦀 one\r\n");
    }
    #[cfg(unix)]
    #[test]
    fn decline_link_even_when_endpoint_is_inside_root() {
        let (tmp, doc, mut edit) = setup();
        let alias = doc.path.with_file_name("alias.ts");
        std::os::unix::fs::symlink(tmp.path().join("two.ts"), &alias).unwrap();
        edit["documentChanges"][1]["textDocument"]["uri"] = json!(uri(&alias).unwrap());
        assert!(edits(tmp.path(), &doc, 2, &edit).is_err());
    }
}
