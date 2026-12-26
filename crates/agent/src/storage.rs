//! Only explicitly saved non-secret configuration and opt-in history live on disk.
use crate::{Request, Result, context, target};
use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

const MAX: usize = 262144;
fn home() -> Result<PathBuf> {
    std::env::var_os("SIGIL_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::config_dir().map(|p| p.join("sigil")))
        .ok_or("Cannot locate SIGIL's configuration directory".into())
}

pub(crate) fn executable(name: &str) -> Result<PathBuf> {
    let path = Path::new(name);
    if name.trim().is_empty() {
        return Err("Choose an executable".into());
    }
    let mut candidates = Vec::new();
    if path.is_absolute() {
        candidates.push(path.to_path_buf());
    } else if path.file_name() == Some(path.as_os_str()) {
        for dir in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .filter(|p| p.is_absolute())
        {
            let file = dir.join(path);
            #[cfg(windows)]
            if file.extension().is_none() {
                candidates.push(file.with_extension("exe"));
            }
            candidates.push(file);
        }
    } else {
        return Err("Use an absolute executable or a name on PATH".into());
    }
    for p in candidates {
        if !p.is_file() {
            continue;
        }
        #[cfg(windows)]
        if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if p.metadata()
                .map(|m| m.permissions().mode() & 0o111 == 0)
                .unwrap_or(true)
            {
                continue;
            }
        }
        return Ok(p);
    }
    Err(format!("Required program unavailable: {name}"))
}
pub(crate) fn discover() -> String {
    let found = [
        "claude",
        "codex",
        "ollama",
        "curl",
        "claude-agent-acp",
        "codex-acp",
        "gemini",
        "opencode",
        "goose",
        "copilot",
    ]
    .iter()
    .filter_map(|n| executable(n).ok())
    .map(|p| p.display().to_string())
    .collect::<Vec<_>>();
    if found.is_empty() {
        "No known agents or HTTP transport on PATH".into()
    } else {
        found.join("\n")
    }
}

fn read(path: &Path) -> Result<String> {
    if !fs::symlink_metadata(path)
        .map_err(|e| e.to_string())?
        .is_file()
    {
        return Err("Expected a regular file".into());
    }
    let mut s = String::new();
    fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(MAX as u64 * 3 + 1)
        .read_to_string(&mut s)
        .map_err(|e| e.to_string())?;
    if s.len() > MAX * 3 {
        return Err("Configuration exceeds size limit".into());
    }
    Ok(s)
}
fn write(path: &Path, data: &str) -> Result<()> {
    let dir = path.parent().ok_or("Missing configuration directory")?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    file.write_all(data.as_bytes())
        .and_then(|_| file.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    file.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}
pub(crate) fn load() -> Result<Request> {
    let mut r: Request = toml::from_str(&read(&home()?.join("agent.toml"))?)
        .map_err(|_| "Check agent.toml syntax and fields")?;
    r.kind = "Ask".into();
    r.mcp_method = "tools/list".into();
    if r.provider == crate::Provider::Mcp {
        r.prompt = "{}".into();
    }
    Ok(r)
}
pub(crate) fn save(r: &Request) -> Result<()> {
    target(r)?;
    if context::private(&r.args) || context::private(&r.endpoint) || context::private(&r.model) {
        return Err("Credentials must stay out of profiles".into());
    }
    write(
        &home()?.join("agent.toml"),
        &toml::to_string_pretty(r).map_err(|e| e.to_string())?,
    )
}

fn history_path(root: &Path) -> Result<PathBuf> {
    let mut hash = DefaultHasher::new();
    root.hash(&mut hash);
    Ok(home()?
        .join("conversations")
        .join(format!("{:016x}.json", hash.finish())))
}
pub(crate) fn read_history(root: &Path) -> Result<String> {
    let (stored, text): (PathBuf, String) = serde_json::from_str(&read(&history_path(root)?)?)
        .map_err(|_| "Invalid local conversation")?;
    if stored != root || text.len() > MAX {
        return Err("Conversation does not match the current workspace".into());
    }
    Ok(text)
}
pub(crate) fn append(root: &Path, prior: &str, prompt: &str, answer: &str) -> Result<()> {
    if context::private(answer) {
        return Err("Reply may contain credentials. History was not saved.".into());
    }
    let mut history = format!("{prior}\nYou\n{prompt}\nAssistant\n{answer}\n");
    if history.len() > MAX {
        history.drain(..history.ceil_char_boundary(history.len() - MAX));
    }
    let data = serde_json::to_string(&(root, history)).map_err(|e| e.to_string())?;
    write(&history_path(root)?, &data)
}

fn entry(endpoint: &str) -> Result<keyring::Entry> {
    keyring::Entry::new("SIGIL AI", endpoint).map_err(|_| "OS credential store unavailable".into())
}
pub(crate) fn store(request: &Request, key: &str) -> Result<()> {
    let endpoint = target(request)?;
    validate_key(key)?;
    entry(&endpoint)?
        .set_password(key)
        .map_err(|_| "Could not save to OS credential store. No disk fallback.".into())
}
fn validate_key(key: &str) -> Result<()> {
    if key.is_empty()
        || key.len() > 8192
        || !key
            .bytes()
            .all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\')
    {
        return Err("Invalid bearer key".into());
    }
    Ok(())
}
pub(crate) fn credential(endpoint: &str) -> Result<Zeroizing<String>> {
    let secret = Zeroizing::new(
        entry(endpoint)?
            .get_password()
            .map_err(|_| "OS key missing or unavailable for this endpoint")?,
    );
    validate_key(&secret)?;
    Ok(secret)
}
