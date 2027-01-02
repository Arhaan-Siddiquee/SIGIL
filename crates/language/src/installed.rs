//! Native profile grammars. The UI process never links a user library.
//! Crash isolation does not deprive trusted code of the user's OS rights.
use crate::{
    document::{Doc, MAX_SOURCE},
    syntax::{Grammar, Kind, Syntax, render_spans},
};
use command_group::CommandGroup;
use serde::{Deserialize, Serialize};
use std::{
    env,
    ffi::OsString,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const MAX_LIBRARY: usize = 64 * 1024 * 1024;
const MAX_QUERY: usize = 512 * 1024;
const MAX_RESPONSE: u64 = 4 * 1024 * 1024;
const SCHEMA: u32 = 1;
type Captures = Vec<(usize, usize, Kind)>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    symbol: String,
    library_hash: String,
    query_hash: String,
}

fn valid_ext(ext: &str) -> bool {
    (1..=32).contains(&ext.len())
        && ext
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        && !matches!(ext, "con" | "aux" | "nul" | "prn")
        && !((ext.starts_with("com") || ext.starts_with("lpt"))
            && ext.len() == 4
            && ext.as_bytes()[3].is_ascii_digit())
}
fn valid_symbol(name: &str) -> bool {
    name.starts_with("tree_sitter_")
        && name.len() > 12
        && name.len() <= 96
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}
fn profile() -> Result<PathBuf, String> {
    env::var_os("SIGIL_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::config_dir().map(|p| p.join("sigil")))
        .filter(|p| p.is_absolute())
        .ok_or_else(|| "Native grammars require an absolute profile directory".into())
}
fn loader_name() -> String {
    format!("parser.{}", env::consts::DLL_EXTENSION)
}
fn checked(path: &Path, max: usize) -> Result<Vec<u8>, String> {
    let meta = path.symlink_metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > max as u64 {
        return Err("Invalid grammar file type or size".into());
    }
    let mut out = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take((max + 1) as u64).read_to_end(&mut out))
        .map_err(|e| e.to_string())?;
    if out.len() > max {
        return Err("Grammar file exceeded the size limit".into());
    }
    Ok(out)
}
fn digest(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}
fn load_manifest(dir: &Path) -> Result<Manifest, String> {
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir())
        || dir.parent().is_some_and(|p| p.is_symlink())
    {
        return Err("A real profile grammar directory is required".into());
    }
    let meta = checked(&dir.join("manifest.toml"), 4096)?;
    let manifest: Manifest =
        toml::from_str(std::str::from_utf8(&meta).map_err(|_| "Invalid manifest encoding")?)
            .map_err(|_| "Invalid grammar manifest")?;
    if manifest.version != SCHEMA || !valid_symbol(&manifest.symbol) {
        return Err("Invalid grammar version or symbol".into());
    }
    Ok(manifest)
}

fn install(
    home: &Path,
    ext: &str,
    symbol: &str,
    library: &Path,
    query: &Path,
) -> Result<(), String> {
    if !valid_ext(ext) || !valid_symbol(symbol) {
        return Err("Expected a lowercase extension and tree_sitter_NAME export".into());
    }
    let lib = checked(library, MAX_LIBRARY)?;
    let rules = checked(query, MAX_QUERY)?;
    let manifest = Manifest {
        version: SCHEMA,
        symbol: symbol.into(),
        library_hash: digest(&lib),
        query_hash: digest(&rules),
    };
    let root = home.join("grammars");
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    if root.is_symlink() || root.join(ext).try_exists().map_err(|e| e.to_string())? {
        return Err("Refusing linked directory or existing grammar. Remove the previous grammar explicitly.".into());
    }
    let stage = tempfile::tempdir_in(&root).map_err(|e| e.to_string())?;
    let dir = stage.path().join("grammars").join(ext);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for (file, bytes) in [
        (loader_name(), lib),
        ("highlights.scm".into(), rules),
        (
            "manifest.toml".into(),
            toml::to_string(&manifest)
                .map_err(|e| e.to_string())?
                .into_bytes(),
        ),
    ] {
        fs::write(dir.join(file), bytes).map_err(|e| e.to_string())?;
    }
    invoke(stage.path(), ext, String::new(), &|| false)?;
    fs::rename(&dir, root.join(ext)).map_err(|e| e.to_string())?;
    Ok(())
}

fn uninstall(home: &Path, ext: &str) -> Result<(), String> {
    if !valid_ext(ext) {
        return Err("Invalid file extension".into());
    }
    let dir = home.join("grammars").join(ext);
    load_manifest(&dir)?;
    let names = [
        loader_name(),
        "highlights.scm".into(),
        "manifest.toml".into(),
    ];
    for item in fs::read_dir(&dir).map_err(|e| e.to_string())? {
        let entry = item.map_err(|e| e.to_string())?;
        if !entry.file_type().is_ok_and(|m| m.is_file())
            || !names.iter().any(|f| entry.file_name() == f.as_str())
        {
            return Err(
                "Unexpected files in grammar directory. Inspect them before removal.".into(),
            );
        }
    }
    let removed = tempfile::tempdir_in(home.join("grammars")).map_err(|e| e.to_string())?;
    fs::rename(dir, removed.path().join("removed")).map_err(|e| e.to_string())?;
    removed.close().map_err(|e| e.to_string())
}
fn source() -> Result<String, String> {
    let mut src = String::new();
    std::io::stdin()
        .take((MAX_SOURCE + 1) as u64)
        .read_to_string(&mut src)
        .map_err(|_| "Invalid source input")?;
    if src.len() > MAX_SOURCE {
        return Err("Grammar input exceeds 2 MiB".into());
    }
    Ok(src)
}
fn worker(home: &Path, ext: &str) -> Result<Captures, String> {
    if !valid_ext(ext) {
        return Err("Invalid file extension".into());
    }
    #[cfg(target_os = "linux")]
    {
        // SAFETY: valid limits in this disposable process only. Disable core files.
        let limit = libc::rlimit {
            rlim_cur: 512 * 1024 * 1024,
            rlim_max: 512 * 1024 * 1024,
        };
        let zero = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        unsafe {
            if libc::setrlimit(libc::RLIMIT_CORE, &zero) != 0
                || libc::setrlimit(libc::RLIMIT_AS, &limit) != 0
            {
                return Err("Could not restrict grammar helper memory".into());
            }
        }
    }
    let dir = home.join("grammars").join(ext);
    let m = load_manifest(&dir)?;
    let path = dir.join(loader_name());
    let query = checked(&dir.join("highlights.scm"), MAX_QUERY)?;
    if digest(&query) != m.query_hash || digest(&checked(&path, MAX_LIBRARY)?) != m.library_hash {
        return Err("Installed grammar changed. Reinstall from a trusted source.".into());
    }
    let query = std::str::from_utf8(&query).map_err(|_| "Grammar query must be UTF-8")?;
    let src = source()?;
    // SAFETY: installation explicitly opts into trusted native Tree-sitter
    // exports. The library must outlive the language, query, parser and tree.
    // An incorrect ABI can terminate this child. The editor never links it.
    let lib = unsafe { libloading::Library::new(path) }
        .map_err(|_| "Cannot load native grammar on this platform")?;
    let lang = unsafe {
        let export = lib
            .get::<unsafe extern "C" fn() -> *const ()>(m.symbol.as_bytes())
            .map_err(|_| "Unknown Tree-sitter export")?;
        tree_sitter::Language::new(tree_sitter_language::LanguageFn::from_raw(*export))
    };
    let mut grammar = Grammar::from_language(lang, query, &m.symbol)
        .map_err(|_| "Incompatible parser or invalid highlight query")?;
    let deadline = Instant::now() + Duration::from_secs(2);
    let stop = || Instant::now() >= deadline;
    let tree = grammar
        .parse(&src, None, &stop)
        .ok_or("Native parser timed out")?;
    let mut captures = Vec::new();
    grammar.captures(&src, &tree, 0, &stop, &mut captures);
    if stop() {
        return Err("Native query timed out".into());
    }
    Ok(captures)
}

fn invoke(
    home: &Path,
    ext: &str,
    src: String,
    cancel: &dyn Fn() -> bool,
) -> Result<Captures, String> {
    if cancel() {
        return Err("Syntax request cancelled".into());
    }
    let deadline = Instant::now() + Duration::from_secs(4);
    let mut cmd = Command::new(env::current_exe().map_err(|e| e.to_string())?);
    cmd.args(["--grammar-worker", ext])
        .env("SIGIL_HOME", home)
        .current_dir(home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.group_spawn().map_err(|e| e.to_string())?;
    let mut input = child.inner().stdin.take().unwrap();
    let output = child.inner().stdout.take().unwrap();
    let writer = thread::spawn(move || input.write_all(src.as_bytes()));
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        output
            .take(MAX_RESPONSE + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    });
    let status = loop {
        match child.try_wait() {
            Ok(Some(exit)) => break Ok(exit),
            Ok(None) if !cancel() && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(8))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break Err("Grammar helper timed out or was cancelled");
            }
        }
    }?;
    if !status.success() {
        return Err(format!(
            "Grammar helper exited with {status}. Check the native parser and query."
        ));
    }
    while !reader.is_finished() || !writer.is_finished() {
        if cancel() || Instant::now() >= deadline {
            return Err("Grammar pipes did not close".into());
        }
        thread::sleep(Duration::from_millis(5));
    }
    writer
        .join()
        .map_err(|_| "Grammar input failed")?
        .map_err(|_| "Incomplete grammar input")?;
    let bytes = reader
        .join()
        .map_err(|_| "Grammar reader failed")?
        .map_err(|_| "Grammar output failed")?;
    if bytes.len() as u64 > MAX_RESPONSE {
        return Err("Grammar output exceeded 4 MiB".into());
    }
    let response: Result<Captures, String> =
        serde_json::from_slice(&bytes).map_err(|_| "Invalid grammar reply")?;
    let captures = response.map_err(|e| e.chars().take(256).collect::<String>())?;
    if captures.len() > 100_000 {
        return Err("Too many grammar captures".into());
    }
    Ok(captures)
}

pub(crate) fn highlight(doc: &Doc, cancel: &dyn Fn() -> bool) -> Result<Option<Syntax>, String> {
    let Some(ext) = doc
        .path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|s| valid_ext(s))
    else {
        return Ok(None);
    };
    let Ok(home) = profile() else {
        return Ok(None);
    };
    if !home.join("grammars").join(&ext).is_dir() {
        return Ok(None);
    }
    if doc.text.len_bytes() > MAX_SOURCE {
        return Err("Syntax disabled above 2 MiB".into());
    }
    for _ in 0..8 {
        if cancel() {
            return Err("Syntax request cancelled".into());
        }
        thread::sleep(Duration::from_millis(10));
    }
    let source = doc.text.to_string();
    let raw = invoke(&home, &ext, source.clone(), cancel)?;
    let lines = render_spans(doc, &source, raw, cancel)?;
    let mut out = Syntax::default();
    out.lines = lines;
    Ok(Some(out))
}

pub fn cli(mut args: impl Iterator<Item = OsString>) -> Option<Result<(), String>> {
    let flag = args.next()?;
    let cmd = flag.to_str()?;
    if !matches!(
        cmd,
        "--grammar-worker" | "--install-grammar" | "--remove-grammar" | "--check-grammar"
    ) {
        return None;
    }
    const USAGE: &str = "Use --install-grammar EXT tree_sitter_NAME LIBRARY QUERY --allow-native or --remove-grammar EXT --confirm";
    Some((|| {
        let args: Vec<_> = args.collect();
        let home = profile()?;
        let ext = args
            .first()
            .and_then(|x| x.to_str())
            .filter(|x| valid_ext(x))
            .ok_or("Expected a lowercase file extension")?;
        match cmd {
            "--grammar-worker" if args.len() == 1 => {
                serde_json::to_writer(std::io::stdout().lock(), &worker(&home, ext))
                    .map_err(|e| e.to_string())
            }
            "--check-grammar" if args.len() == 1 => {
                let captures = invoke(&home, ext, source()?, &|| false)?;
                serde_json::to_writer(std::io::stdout().lock(), &captures)
                    .map_err(|e| e.to_string())
            }
            "--install-grammar" if args.len() == 5 && args[4] == "--allow-native" => install(
                &home,
                ext,
                args[1].to_str().ok_or("Invalid symbol")?,
                Path::new(&args[2]),
                Path::new(&args[3]),
            ),
            "--remove-grammar" if args.len() == 2 && args[1] == "--confirm" => {
                uninstall(&home, ext)
            }
            _ => Err(USAGE.into()),
        }
    })())
}
#[test]
fn restricts_profile_paths_and_entry_points() {
    for bad in ["", "../rs", "a/b", "A", "con", "lpt1", "foo.bar", "é"] {
        assert!(!valid_ext(bad));
    }
    assert!(valid_ext("my_ext"));
    assert!(!valid_symbol("main"));
    assert!(!valid_symbol("tree_sitter_../foo"));
    assert!(valid_symbol("tree_sitter_json"));
}
