//! Shared task/Git runner. A job always owns its cancel flag, subprocess group and bounded output.
use command_group::CommandGroup;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

pub(crate) type Result<T> = std::result::Result<T, String>;

#[derive(Clone)]
pub(crate) struct Cancel(Arc<AtomicBool>);
impl Default for Cancel {
    fn default() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }
}
impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
    pub fn stopped(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
    pub fn check(&self) -> Result<()> {
        if self.stopped() {
            Err("Cancelled".into())
        } else {
            Ok(())
        }
    }
}

/// One result, delivered to the owning workspace only. Drop on root or trust change.
pub(crate) struct Job<T> {
    stop: Cancel,
    done: mpsc::Receiver<Result<T>>,
}
impl<T: Send + 'static> Job<T> {
    pub fn spawn(
        ctx: &egui::Context,
        f: impl FnOnce(Cancel) -> Result<T> + Send + 'static,
    ) -> Self {
        let (tx, done) = mpsc::sync_channel(1);
        let stop = Cancel::default();
        let signal = stop.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(f(signal));
            ctx.request_repaint();
        });
        Self { stop, done }
    }
    pub fn poll(&self) -> Option<Result<T>> {
        match self.done.try_recv() {
            Ok(x) => Some(x),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(Err("Worker stopped unexpectedly".into())),
        }
    }
    pub fn cancel(&self) {
        self.stop.cancel();
    }
}
impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Step {
    pub exe: OsString,
    pub args: Vec<OsString>,
    pub env: BTreeMap<String, String>,
    pub unset: &'static [&'static str],
    pub cwd: PathBuf,
    pub stdin: Vec<u8>,
    pub timeout: Option<Duration>,
}
impl Step {
    pub fn new(root: &Path, exe: impl Into<OsString>, args: &[&str]) -> Self {
        Self {
            exe: exe.into(),
            args: args.iter().map(OsString::from).collect(),
            cwd: root.to_owned(),
            ..Default::default()
        }
    }
    pub fn display(&self) -> String {
        std::iter::once(&self.exe)
            .chain(&self.args)
            .map(|s| {
                let a = s.to_string_lossy();
                if a.contains(char::is_whitespace) {
                    format!("{a:?}")
                } else {
                    a.into_owned()
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
    pub fn run(&self, cancel: &Cancel, mut receive: impl FnMut(bool, &[u8])) -> Result<()> {
        cancel.check()?;
        let mut cmd = Command::new(&self.exe);
        for name in self.unset {
            cmd.env_remove(name);
        }
        cmd.args(&self.args)
            .envs(&self.env)
            .current_dir(&self.cwd)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(if self.stdin.is_empty() {
                Stdio::null()
            } else {
                Stdio::piped()
            });
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let started = Instant::now();
        let mut group = cmd
            .group_spawn()
            .map_err(|e| format!("{:?} in {}: {e}", self.exe, self.cwd.display()))?;
        let (tx, rx) = mpsc::sync_channel::<Result<(bool, Vec<u8>)>>(16);
        let pipes: [Box<dyn Read + Send>; 2] = [
            Box::new(group.inner().stdout.take().expect("piped stdout")),
            Box::new(group.inner().stderr.take().expect("piped stderr")),
        ];
        for (i, mut pipe) in pipes.into_iter().enumerate() {
            let tx = tx.clone();
            thread::spawn(move || {
                let mut block = [0; 8192];
                loop {
                    let n = match pipe.read(&mut block) {
                        Ok(0) => break,
                        Ok(n) => n,
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(e) => {
                            let _ = tx.send(Err(e.to_string()));
                            break;
                        }
                    };
                    if tx.send(Ok((i == 1, block[..n].to_vec()))).is_err() {
                        break;
                    }
                }
            });
        }
        if let Some(mut sink) = group.inner().stdin.take() {
            let bytes = self.stdin.clone();
            let tx = tx.clone();
            thread::spawn(move || {
                if let Err(e) = sink.write_all(&bytes) {
                    let _ = tx.send(Err(e.to_string()));
                }
            });
        }
        drop(tx);
        let tick = Duration::from_millis(32);
        let mut exit = None;
        let mut disconnected = false;
        let result = loop {
            if cancel.stopped() {
                break Err("Cancelled".into());
            }
            if self.timeout.is_some_and(|d| started.elapsed() > d) {
                break Err("Timed out".into());
            }
            if disconnected {
                thread::sleep(tick);
            } else {
                match rx.recv_timeout(tick) {
                    Ok(Ok((err, bytes))) => receive(err, &bytes),
                    Ok(Err(e)) => break Err(e),
                    Err(mpsc::RecvTimeoutError::Disconnected) => disconnected = true,
                    Err(mpsc::RecvTimeoutError::Timeout) => (),
                }
            }
            if exit.is_none() {
                match group.try_wait() {
                    Ok(Some(status)) => exit = Some((status, Instant::now())),
                    Ok(None) => (),
                    Err(e) => break Err(e.to_string()),
                }
            }
            if let Some((status, when)) = exit
                && (disconnected || when.elapsed() > Duration::from_secs(2))
            {
                if !disconnected {
                    break Err("A child retained an output pipe after exit".into());
                }
                break if status.success() {
                    Ok(())
                } else {
                    Err(status.to_string())
                };
            }
        };
        if result.is_err() && exit.is_none() {
            let _ = group.kill();
            let _ = group.wait();
        }
        result
    }
    /// Only structured operations use complete captured output. Truncating a Git patch would be unsafe.
    pub fn capture(&self, cancel: &Cancel) -> Result<Vec<u8>> {
        let mut out = vec![];
        let mut err = vec![];
        let mut overflow = false;
        let result = self.run(cancel, |stderr, bytes| {
            let buf = if stderr { &mut err } else { &mut out };
            if buf.len() + bytes.len() > 8 * 1024 * 1024 {
                overflow = true;
            } else if !overflow {
                buf.extend_from_slice(bytes);
            }
        });
        result.map_err(|e| format!("{e}\n{}", String::from_utf8_lossy(&err)))?;
        if overflow {
            Err("Result exceeds 8 MiB. Narrow the query.".into())
        } else {
            Ok(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancelled_before_spawn() {
        let stop = Cancel::default();
        stop.cancel();
        assert!(
            Step::default()
                .capture(&stop)
                .unwrap_err()
                .contains("Cancelled")
        );
    }
    #[cfg(unix)]
    #[test]
    fn cancellation_stops_pipeline() {
        let stop = Cancel::default();
        let cancel = stop.clone();
        let start = Instant::now();
        let step = Step::new(
            Path::new("."),
            "/bin/sh",
            &["-c", "printf ready; sleep 30 | cat"],
        );
        let result = step.run(&stop, |_, _| cancel.cancel());
        assert_eq!(result.unwrap_err(), "Cancelled");
        assert!(start.elapsed() < Duration::from_secs(4));
    }
    #[cfg(unix)]
    #[test]
    fn stdin_and_stderr_and_timeout() {
        let mut step = Step::new(Path::new("."), "/bin/cat", &[]);
        step.stdin = vec![b'a'; 300_000];
        assert_eq!(step.capture(&Cancel::default()).unwrap(), step.stdin);
        let mut step = Step::new(
            Path::new("."),
            "/bin/sh",
            &["-c", "echo failure >&2; exit 7"],
        );
        assert!(
            step.capture(&Cancel::default())
                .unwrap_err()
                .contains("failure")
        );
        step.args = vec!["-c".into(), "sleep 10".into()];
        step.timeout = Some(Duration::from_millis(120));
        assert!(
            step.capture(&Cancel::default())
                .unwrap_err()
                .contains("Timed out")
        );
    }
}
