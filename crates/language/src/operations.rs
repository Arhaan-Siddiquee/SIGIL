//! File operations are editor events, never a recursive OS watcher. Match each
//! server's registrations on its worker, including the old path after a move.
use crate::{
    document::uri,
    session::{Result, Worker},
};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Debug)]
pub enum FileChange {
    Created(PathBuf),
    Renamed { from: PathBuf, to: PathBuf },
    Deleted(PathBuf),
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Op {
    Create,
    Rename,
    Delete,
}

impl Op {
    const ALL: [Self; 3] = [Self::Create, Self::Rename, Self::Delete];
    fn method(self) -> &'static str {
        match self {
            Self::Create => "workspace/didCreateFiles",
            Self::Rename => "workspace/didRenameFiles",
            Self::Delete => "workspace/didDeleteFiles",
        }
    }
    fn option(self) -> &'static str {
        match self {
            Self::Create => "didCreate",
            Self::Rename => "didRename",
            Self::Delete => "didDelete",
        }
    }
}

struct Filter {
    directory: Option<bool>,
    glob: GlobSet,
}
struct Registration {
    op: Op,
    filters: Vec<Filter>,
}

impl Registration {
    fn parse(op: Op, config: &Value) -> Result<Self> {
        let raw = config["filters"].as_array().ok_or("Missing file filters")?;
        if raw.len() > 64 {
            return Err("Too many file filters".into());
        }
        let mut filters = Vec::new();
        for item in raw {
            if !item["scheme"].is_null() && item["scheme"] != "file" {
                continue;
            }
            let pattern = &item["pattern"];
            let directory = match &pattern["matches"] {
                Value::Null => None,
                v if v == "file" => Some(false),
                v if v == "folder" => Some(true),
                _ => return Err("Invalid file filter kind".into()),
            };
            let glob = pattern["glob"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 1024)
                .ok_or("Invalid file operation glob")?;
            let glob = GlobBuilder::new(glob)
                .literal_separator(true)
                .case_insensitive(pattern["options"]["ignoreCase"] == true)
                .build()
                .map_err(|e| e.to_string())?;
            let glob = GlobSetBuilder::new()
                .add(glob)
                .build()
                .map_err(|e| e.to_string())?;
            filters.push(Filter { directory, glob });
        }
        Ok(Self { op, filters })
    }
}

#[derive(Clone, Default)]
pub(crate) struct Subscriptions {
    initial: Vec<Arc<Registration>>,
    dynamic: BTreeMap<String, Arc<Registration>>,
}

impl Subscriptions {
    pub fn initialize(&mut self, options: &Value) -> Vec<String> {
        let mut issues = Vec::new();
        for op in Op::ALL {
            let config = &options[op.option()];
            if config.is_null() {
                continue;
            }
            match Registration::parse(op, config) {
                Ok(entry) => self.initial.push(Arc::new(entry)),
                Err(e) => issues.push(format!("{} · {e}", op.method())),
            }
        }
        issues
    }

    pub fn change(&mut self, params: &Value, register: bool) -> Result<()> {
        let entries = if register {
            &params["registrations"]
        } else {
            // LSP 3.17 misspells this field on the wire. Also accept the corrected form.
            params
                .get("unregisterations")
                .unwrap_or(&params["unregistrations"])
        };
        let entries = entries
            .as_array()
            .filter(|v| v.len() <= 32)
            .ok_or("Invalid registration list")?;
        let mut next = self.dynamic.clone();
        for item in entries {
            let id = item["id"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 256)
                .ok_or("Invalid registration id")?;
            let op = Op::ALL
                .into_iter()
                .find(|op| op.method() == item["method"])
                .ok_or("Unsupported registration method")?;
            if register {
                if next.len() >= 32 || next.contains_key(id) {
                    return Err("Duplicate or excessive registrations".into());
                }
                next.insert(
                    id.into(),
                    Arc::new(Registration::parse(op, &item["registerOptions"])?),
                );
            } else if next.remove(id).is_none_or(|r| r.op != op) {
                return Err("Unknown registration".into());
            }
        }
        self.dynamic = next;
        Ok(())
    }

    fn accepts(&self, op: Op, path: &Path, directory: bool) -> bool {
        self.initial.iter().chain(self.dynamic.values()).any(|reg| {
            reg.op == op
                && reg
                    .filters
                    .iter()
                    .any(|f| f.directory.is_none_or(|d| d == directory) && f.glob.is_match(path))
        })
    }

    fn event(
        &self,
        roots: &[PathBuf],
        change: &FileChange,
        directory: bool,
    ) -> Result<Option<(&'static str, Value)>> {
        let (op, first, last) = match change {
            FileChange::Created(p) => (Op::Create, p, None),
            FileChange::Deleted(p) => (Op::Delete, p, None),
            FileChange::Renamed { from, to } => (Op::Rename, from, Some(to)),
        };
        if !self.accepts(op, first, directory)
            && !last.is_some_and(|p| self.accepts(op, p, directory))
        {
            return Ok(None);
        }
        for path in std::iter::once(first).chain(last) {
            // A deleted entry no longer exists. Resolve only its parent. Reject
            // symlinked or non-canonical parents and paths from another session.
            let safe = path.parent().is_some_and(|p| {
                p.canonicalize()
                    .is_ok_and(|real| roots.iter().any(|root| real.starts_with(root)) && real == p)
            });
            if !safe || path.file_name().is_none() {
                return Ok(None);
            }
        }
        let entry = match last {
            Some(to) => json!({"oldUri":uri(first)?,"newUri":uri(to)?}),
            None => json!({"uri":uri(first)?}),
        };
        Ok(Some((op.method(), json!({"files":[entry]}))))
    }
}

impl Worker {
    pub fn file_change(&mut self, change: FileChange, directory: bool) -> Result<()> {
        if let Some((method, params)) = self.subscriptions.event(&self.roots, &change, directory)? {
            self.notify(method, params)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn respect_file_kinds_roots_and_capabilities() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let roots = std::slice::from_ref(&root);
        let path = root.join("a b.Ω.TS");
        let mut s = Subscriptions::default();
        let opts = json!({"filters":[{"scheme":"file","pattern":{"glob":"**/*.{ts,js}","matches":"file","options":{"ignoreCase":true}}},{"scheme":"untitled","pattern":{"glob":"**"}}]});
        assert!(
            s.initialize(&json!({"didCreate":opts,"didRename":opts}))
                .is_empty()
        );
        let create = FileChange::Created(path.clone());
        let (m, p) = s.event(roots, &create, false).unwrap().unwrap();
        assert_eq!(m, "workspace/didCreateFiles");
        assert!(
            p["files"][0]["uri"]
                .as_str()
                .unwrap()
                .ends_with("a%20b.%CE%A9.TS")
        );
        assert!(s.event(roots, &create, true).unwrap().is_none());
        let outside = root.parent().unwrap().join("private.ts");
        let moved = |to| FileChange::Renamed {
            from: path.clone(),
            to,
        };
        assert!(s.event(roots, &moved(outside), false).unwrap().is_none());
        assert!(
            s.event(roots, &moved(root.join("gone.txt")), false)
                .unwrap()
                .is_some()
        );
        assert!(
            s.event(roots, &FileChange::Created(root.join("gone.txt")), false)
                .unwrap()
                .is_none()
        );
        let remove = FileChange::Deleted(path);
        assert!(s.event(roots, &remove, false).unwrap().is_none());
        let reg = json!({"id":"one","method":"workspace/didDeleteFiles","registerOptions":opts});
        assert!(s.change(&json!({"registrations":[reg,reg]}), true).is_err());
        assert!(s.dynamic.is_empty());
        s.change(&json!({"registrations":[reg]}), true).unwrap();
        assert_eq!(
            s.event(roots, &remove, false).unwrap().unwrap().0,
            "workspace/didDeleteFiles"
        );
        s.change(&json!({"unregisterations":[reg]}), false).unwrap();
        assert!(s.event(roots, &remove, false).unwrap().is_none());
    }
}
