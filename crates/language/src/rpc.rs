//! Bounded stdio transport for LSP, DAP and BSP. No shell and no TCP listener.
//! A slow or malfunctioning server must never block the UI or its supervisor.
use crossbeam_channel::{Receiver, Sender, bounded};
use serde_json::Value;
use std::{
    io::{self, BufRead, BufReader, ErrorKind, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const HEADER_LIMIT: usize = 8192;
const MESSAGE_LIMIT: usize = 8 * 1024 * 1024;
fn invalid(s: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, s)
}

pub(crate) fn read(reader: &mut impl BufRead) -> io::Result<Value> {
    let mut size = None;
    let mut remaining = HEADER_LIMIT;
    let mut header = String::new();
    loop {
        header.clear();
        let count = Read::by_ref(reader)
            .take(remaining as u64)
            .read_line(&mut header)?;
        if count == 0 {
            return Err(io::Error::new(
                ErrorKind::UnexpectedEof,
                "Server closed stdout",
            ));
        }
        remaining -= count;
        if remaining == 0 || !header.ends_with('\n') {
            return Err(invalid("Invalid header length"));
        }
        if header == "\r\n" || header == "\n" {
            break;
        }
        let Some((key, val)) = header.split_once(':') else {
            return Err(invalid("Malformed protocol header"));
        };
        if key.eq_ignore_ascii_case("content-length") {
            if size.is_some() {
                return Err(invalid("Duplicate Content-Length"));
            }
            size = Some(
                val.trim()
                    .parse::<usize>()
                    .map_err(|_| invalid("Malformed Content-Length"))?,
            );
        }
    }
    let size = size
        .filter(|&n| n > 0 && n <= MESSAGE_LIMIT)
        .ok_or_else(|| invalid("Missing or out-of-bounds message length"))?;
    let mut data = vec![0; size];
    reader.read_exact(&mut data)?;
    serde_json::from_slice(&data).map_err(|_| invalid("Invalid JSON protocol payload"))
}

pub(crate) fn write(w: &mut impl Write, value: &Value) -> io::Result<()> {
    let bytes = serde_json::to_vec(value)?;
    if bytes.len() > MESSAGE_LIMIT {
        return Err(invalid("Outgoing message exceeds 8 MiB"));
    }
    write!(w, "Content-Length: {}\r\n\r\n", bytes.len())?;
    w.write_all(&bytes)?;
    w.flush()
}

fn executable(program: &str) -> Result<PathBuf, String> {
    let p = Path::new(program);
    if p.is_absolute() && p.is_file() {
        return Ok(p.to_owned());
    }
    // In particular, never implicitly use a similarly named program supplied by the project.
    if p.file_name() != Some(p.as_os_str()) || program.is_empty() {
        return Err("Specify the absolute executable path or a name on PATH".into());
    }
    for dir in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
        if !dir.is_absolute() {
            continue;
        }
        let path = dir.join(program);
        #[cfg(windows)]
        if path.extension().is_none() {
            let exe = path.with_extension("exe");
            if exe.is_file() {
                return Ok(exe);
            }
        }
        if path.is_file() {
            return Ok(path);
        }
    }
    Err(format!("Could not find {program} on PATH"))
}

pub(crate) struct Transport {
    pub incoming: Receiver<Result<Value, String>>,
    outgoing: Option<Sender<Value>>,
    child: Child,
}

impl Transport {
    pub fn start(program: &str, args: &[String], root: &Path) -> Result<Self, String> {
        let path = executable(program)?;
        #[cfg(windows)]
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
        {
            return Err("Choose a native executable or Node with the full script path".into());
        }
        let mut cmd = Command::new(path);
        cmd.current_dir(root)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Cannot start {program}: {e}"))?;
        let mut stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let (reports, incoming) = bounded(4);
        let (outgoing, requests) = bounded(16);
        let failures = reports.clone();
        thread::spawn(move || {
            loop {
                let result = read(&mut stdout).map_err(|e| e.to_string());
                let failed = result.is_err();
                if reports.send(result).is_err() || failed {
                    break;
                }
            }
        });
        thread::spawn(move || {
            while let Ok(next) = requests.recv() {
                if let Err(e) = write(&mut stdin, &next) {
                    let _ = failures.send(Err(format!("Server input failed: {e}")));
                    break;
                }
            }
        });
        Ok(Self {
            child,
            incoming,
            outgoing: Some(outgoing),
        })
    }
    pub fn send(&self, payload: Value) -> Result<(), String> {
        self.outgoing
            .as_ref()
            .ok_or("Session already stopped")?
            .try_send(payload)
            .map_err(|_| "Server input queue full or disconnected".to_owned())
    }
    pub fn finish(&mut self, timeout: Duration) {
        self.outgoing.take();
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        self.kill();
    }
    fn kill(&mut self) {
        if !matches!(self.child.try_wait(), Ok(None)) {
            return;
        }
        #[cfg(unix)]
        // SAFETY: the still-unreaped child owns this isolated group, never the editor's group.
        unsafe {
            libc::kill(-(self.child.id() as i32), libc::SIGKILL);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Drop for Transport {
    fn drop(&mut self) {
        self.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn fragments_and_utf8() {
        let mut data = Vec::new();
        let values = [
            json!({"jsonrpc":"2.0","method":"😄"}),
            json!({"type":"event","seq":42}),
        ];
        for v in &values {
            write(&mut data, v).unwrap();
        }
        let mut input = BufReader::with_capacity(1, data.as_slice());
        for v in values {
            assert_eq!(read(&mut input).unwrap(), v);
        }
    }
    #[test]
    fn reject_invalid_headers_and_payloads() {
        for packet in [
            "\r\n",
            "Content-Length: 88888888\r\n\r\n",
            "Content-Length: 3\r\n\r\n{}",
            "Content-Length: 2\r\nContent-Length: 2\r\n\r\n{}",
            "Content-Length: 3\r\n\r\nbad",
            &"x".repeat(HEADER_LIMIT),
        ] {
            assert!(read(&mut packet.as_bytes()).is_err());
        }
    }
}
