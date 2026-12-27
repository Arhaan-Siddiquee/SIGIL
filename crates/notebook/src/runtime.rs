use command_group::CommandGroup;
use std::{
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const PER_STREAM: u64 = 65536;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runtime {
    pub program: String,
    pub args: Vec<String>,
    pub extension: String,
}
impl Runtime {
    pub fn for_language(language: &str) -> Self {
        let (program, args, ext): (&str, &[&str], &str) = match language {
            "python" | "python3" | "py" => (
                if cfg!(windows) { "python" } else { "python3" },
                &["-u"],
                "py",
            ),
            "javascript" | "node" | "js" => ("node", &[], "js"),
            "ts" | "typescript" => ("deno", &["run"], "ts"),
            "bash" => ("bash", &["--norc", "--noprofile"], "sh"),
            "shell" | "sh" => ("sh", &[], "sh"),
            "zsh" => ("zsh", &["-f"], "zsh"),
            "ruby" | "rb" => ("ruby", &[], "rb"),
            "powershell" | "pwsh" => ("pwsh", &["-NoProfile", "-NonInteractive", "-File"], "ps1"),
            "lua" => ("lua", &[], "lua"),
            "perl" => ("perl", &[], "pl"),
            "go" => ("go", &["run"], "go"),
            "swift" => ("swift", &[], "swift"),
            "r" => ("Rscript", &["--vanilla"], "R"),
            "java" => ("java", &[], "java"),
            _ => ("", &[], "txt"),
        };
        Self {
            program: program.into(),
            args: args.iter().map(|a| (*a).into()).collect(),
            extension: ext.into(),
        }
    }
}

fn drain(
    reader: impl Read + Send + 'static,
    overflow: Arc<AtomicBool>,
) -> thread::JoinHandle<std::io::Result<Vec<u8>>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        reader.take(PER_STREAM + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > PER_STREAM {
            overflow.store(true, Ordering::Release);
        }
        Ok(bytes)
    })
}

/// Called from the worker only after approval of the exact expanded script,
/// working directory, runtime and arguments. No implicit command shell.
pub fn execute(
    root: &Path,
    trusted: bool,
    runtime: &Runtime,
    source: &str,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<String, String> {
    if !trusted {
        return Err("Trust the workspace before running blocks".into());
    }
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled".into());
    }
    if runtime.program.is_empty() {
        return Err("Choose a runtime executable first".into());
    }
    if !runtime
        .extension
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric())
        || source.len() > super::MAX_SOURCE
    {
        return Err("Invalid extension or oversized script".into());
    }
    let mut script = tempfile::Builder::new()
        .prefix("block")
        .suffix(&format!(".{}", runtime.extension))
        .tempfile()
        .map_err(|e| e.to_string())?;
    script
        .write_all(source.as_bytes())
        .map_err(|e| e.to_string())?;
    script.flush().map_err(|e| e.to_string())?;
    let script = script.into_temp_path();
    let mut group = Command::new(&runtime.program)
        .args(&runtime.args)
        .arg(&script)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .group_spawn()
        .map_err(|e| format!("{} · {e}", runtime.program))?;
    let overflow = Arc::new(AtomicBool::new(false));
    let stdout = drain(group.inner().stdout.take().unwrap(), overflow.clone());
    let stderr = drain(group.inner().stderr.take().unwrap(), overflow.clone());
    let start = Instant::now();
    let status = loop {
        let reason = if cancel.load(Ordering::Acquire) {
            Some("Cancelled")
        } else if start.elapsed() >= timeout {
            Some("Block execution timed out")
        } else if overflow.load(Ordering::Acquire) {
            Some("Block output exceeded 64 KiB")
        } else {
            None
        };
        if let Some(reason) = reason {
            let _ = group.kill();
            let _ = group.wait();
            return Err(reason.into());
        }
        if stdout.is_finished() && stderr.is_finished() {
            match group.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {}
                Err(e) => {
                    let _ = group.kill();
                    let _ = group.wait();
                    return Err(e.to_string());
                }
            }
        }
        thread::sleep(Duration::from_millis(15))
    };
    let read = |handle: thread::JoinHandle<std::io::Result<Vec<u8>>>| {
        handle
            .join()
            .map_err(|_| "Output reader stopped".to_owned())?
            .map_err(|e| e.to_string())
    };
    let out = read(stdout)?;
    let err = read(stderr)?;
    if !status.success() {
        return Err(format!(
            "{status}\n{}{}",
            String::from_utf8_lossy(&out),
            String::from_utf8_lossy(&err)
        ));
    }
    let mut result = String::from_utf8_lossy(&out).into_owned();
    if !err.is_empty() {
        result.push_str(&format!("\n[stderr]\n{}", String::from_utf8_lossy(&err)))
    }
    if result.is_empty() {
        result.push_str("[exit 0]")
    }
    Ok(result.replace("\r\n", "\n"))
}

pub(super) fn safe_name(path: &Path) -> Result<(), String> {
    if path.as_os_str().is_empty()
        || path.components().any(|c| match c {
            Component::Normal(v) => {
                v.to_string_lossy().starts_with('.') || v.to_string_lossy().contains([':', '\\'])
            }
            _ => true,
        })
    {
        return Err(format!(
            "Choose a relative, non-hidden workspace path for {}",
            path.display()
        ));
    }
    Ok(())
}
/// Atomic create-only publication. Each file requires an explicit preview.
/// Existing files and symlinked parents are never overwritten.
pub fn write_new(
    root: &Path,
    trusted: bool,
    files: &std::collections::BTreeMap<PathBuf, String>,
) -> Result<Vec<PathBuf>, String> {
    if !trusted {
        return Err("Trust the workspace before writing generated files".into());
    }
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    for name in files.keys() {
        safe_name(name)?;
        let full = root.join(name);
        let parent = full.parent().ok_or("Missing output directory")?;
        let canonical = parent
            .canonicalize()
            .map_err(|e| format!("{} · {e}", parent.display()))?;
        if canonical != parent
            || !canonical.starts_with(&root)
            || fs::symlink_metadata(&full).is_ok()
        {
            return Err(format!(
                "Choose a new path under an existing workspace directory. Refusing {}",
                full.display()
            ));
        }
    }
    let mut written = Vec::new();
    for (name, text) in files {
        let path = root.join(name);
        let parent = path.parent().ok_or("Missing output directory")?;
        if parent.canonicalize().map_err(|e| e.to_string())? != parent {
            return Err("Output directory changed".into());
        }
        editor_buffer::Buffer::new(text)
            .snapshot()
            .save(&path, false)
            .map_err(|e| {
                format!(
                    "Wrote {} files before {} failed · {e}",
                    written.len(),
                    path.display()
                )
            })?;
        written.push(path);
    }
    Ok(written)
}
