use super::*;
use command_group::CommandGroup;
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

pub struct Captured {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}
const MAX: u64 = 2 * 1024 * 1024;
pub fn capture(
    mut command: Command,
    input: &[u8],
    stop: &AtomicBool,
    timeout: u64,
) -> Result<Captured, String> {
    let mut group = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .group_spawn()
        .map_err(|e| format!("{:?} · {e}", command.get_program()))?;
    let mut pipe = group.inner().stdin.take().unwrap();
    let bytes = input.to_vec();
    let writer = thread::spawn(move || pipe.write_all(&bytes));
    let overflow = Arc::new(AtomicBool::new(false));
    let read = |pipe: Box<dyn Read + Send>| {
        let flag = overflow.clone();
        thread::spawn(move || {
            let mut bytes = vec![];
            pipe.take(MAX + 1).read_to_end(&mut bytes)?;
            if bytes.len() as u64 > MAX {
                flag.store(true, Ordering::Release)
            }
            Ok::<String, std::io::Error>(String::from_utf8_lossy(&bytes).into_owned())
        })
    };
    let stdout = read(Box::new(group.inner().stdout.take().unwrap()));
    let stderr = read(Box::new(group.inner().stderr.take().unwrap()));
    let start = Instant::now();
    let status = loop {
        if stop.load(Ordering::Acquire)
            || overflow.load(Ordering::Acquire)
            || start.elapsed() > Duration::from_secs(timeout)
        {
            let _ = group.kill();
            let _ = group.wait();
            return Err("Cancelled, timed out, or output exceeded 2 MiB".into());
        }
        if stdout.is_finished() && stderr.is_finished() {
            match group.try_wait() {
                Ok(Some(s)) => break s,
                Ok(None) => {}
                Err(e) => {
                    let _ = group.kill();
                    let _ = group.wait();
                    return Err(e.to_string());
                }
            }
        }
        thread::sleep(Duration::from_millis(15));
    };
    let join = |h: thread::JoinHandle<std::io::Result<String>>| {
        h.join().map_err(|_| "Reader exited")?.map_err(stringify)
    };
    let stderr = join(stderr)?;
    if status.success() {
        writer
            .join()
            .map_err(|_| "Writer exited")?
            .map_err(stringify)?;
    }
    Ok(Captured {
        success: status.success(),
        stdout: join(stdout)?,
        stderr,
    })
}
pub fn expand(req: &Request, key: &str) -> Result<String, String> {
    let mut variables = BTreeMap::new();
    for line in req
        .get("variables")
        .lines()
        .filter(|s| !s.trim().is_empty())
    {
        let (name, value) = line.split_once('=').ok_or("Expected NAME=value")?;
        variables.insert(name.trim(), value);
    }
    let mut rest = req.get(key);
    let mut out = String::new();
    while let Some((left, next)) = rest.split_once("{{") {
        let (k, right) = next.split_once("}}").ok_or("Unclosed variable")?;
        out.push_str(left);
        out.push_str(
            variables
                .get(k.trim())
                .ok_or("Missing environment variable")?,
        );
        rest = right;
        if out.len() > 262144 {
            return Err("Field exceeds 256 KiB".into());
        }
    }
    out.push_str(rest);
    if out.len() > 262144 || out.contains('\0') {
        return Err("Invalid or oversized field".into());
    }
    Ok(out)
}
fn quote(s: &str) -> String {
    format!(
        "\"{}\"",
        s.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
            .replace('\t', "\\t")
    )
}
pub fn send(req: &Request, code: u32, stop: &AtomicBool) -> Result<Output, String> {
    let url = url::Url::parse(&expand(req, "url")?).map_err(stringify)?;
    if !matches!(url.scheme(), "http" | "https")
        || url.password().is_some()
        || !url.username().is_empty()
    {
        return Err("Expect an HTTP(S) URL without credentials".into());
    }
    let method =
        ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"][(code - 201) as usize];
    let mut config = format!("url = {}\n", quote(url.as_str()));
    if method == "HEAD" {
        config.push_str("head\n")
    } else {
        config.push_str(&format!("request = {method}\n"))
    }
    for line in expand(req, "headers")?
        .lines()
        .filter(|s| !s.trim().is_empty())
    {
        let (name, _) = line.split_once(':').ok_or("Use Header: value")?;
        if name.is_empty()
            || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
            || line.contains('\r')
        {
            return Err("Invalid header".into());
        }
        config.push_str(&format!("header = {}\n", quote(line)));
    }
    let body = expand(req, "body")?;
    if !body.is_empty() {
        config.push_str(&format!("data-raw = {}\n", quote(&body)))
    }
    let mut cmd = Command::new("curl");
    cmd.args([
        "--disable",
        "--silent",
        "--show-error",
        "--include",
        "--globoff",
        "--max-time",
        "20",
        "--max-filesize",
        "2097152",
        "--proto",
        "=http,https",
        "--config",
        "-",
    ]);
    let result = capture(cmd, config.as_bytes(), stop, 22)?;
    if !result.success {
        return Err(result.stderr);
    }
    Ok(Output {
        text: result.stdout,
        ..Default::default()
    })
}
pub fn tests(req: &Request, code: u32, stop: &AtomicBool) -> Result<Output, String> {
    let cwd = checked(&req.root, Path::new(req.get("directory")))?;
    let target = req.get("test").trim();
    if code % 10 == 3
        && (target.is_empty() || target.starts_with('-') || target.contains(['\n', '\r']))
    {
        return Err("Choose a test name".into());
    }
    let mut cmd = Command::new(match code / 10 {
        30 => "cargo",
        31 if cfg!(windows) => "python",
        31 => "python3",
        _ => "go",
    });
    match code{
        301=>cmd.args(["test","--","--list"]),
        302=>cmd.arg("test"),
        303=>cmd.args(["test","--",target,"--exact"]),
        311=>cmd.args(["-c","import unittest\ndef walk(s):\n for t in s:\n  if isinstance(t,unittest.TestSuite): walk(t)\n  else: print(t.id())\nwalk(unittest.defaultTestLoader.discover('.'))"]),
        312=>cmd.args(["-m","unittest","discover","-v"]),
        313=>cmd.args(["-m","unittest","-v",target]),
        321=>cmd.args(["test","-list",".","."]),
        322=>cmd.args(["test","-v","."]),
        323=>cmd.args(["test","-v","-run",&format!("^{}$",regex::escape(target)),"."]),
        _=>return Err("Unknown runner".into()),
    };
    cmd.current_dir(&cwd);
    let result = capture(cmd, &[], stop, 180)?;
    let mut out = Output::default();
    if code % 10 == 1 && result.success {
        for line in result.stdout.lines().take(4096) {
            if let Some(test) = match code {
                301 => line.strip_suffix(": test"),
                311 if !line.trim().is_empty() => Some(line),
                321 if line.starts_with("Test") || line.starts_with("Example") => Some(line),
                _ => None,
            } {
                out.tests.push(test.to_owned())
            }
        }
    }
    out.text = format!(
        "{}\n{}\n{}",
        if result.success {
            "Process exited successfully"
        } else {
            "Process failed"
        },
        result.stdout,
        result.stderr
    );
    let locations =
        regex::Regex::new(r#"File "([^"]+)", line (\d+)|([A-Za-z0-9_./\\-]+\.(?:go|rs|py)):(\d+)"#)
            .map_err(stringify)?;
    for m in locations.captures_iter(&out.text).take(128) {
        let (p, n) = if m.get(1).is_some() {
            (&m[1], &m[2])
        } else {
            (&m[3], &m[4])
        };
        if let Ok(path) = cwd.join(p).canonicalize()
            && path.starts_with(&cwd)
            && path.is_file()
        {
            out.links
                .push((path, n.parse::<usize>().unwrap_or(1).saturating_sub(1)))
        }
    }
    Ok(out)
}
