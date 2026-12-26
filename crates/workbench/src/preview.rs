//! Each preview has its own process. Embedding the helper sources keeps the editor
//! independent of WebKit, WebView2, Python and Swift during ordinary launches.
use crate::{process::Step, tasks::Plan};
use std::path::Path;
pub fn plan(root: &Path, url: &str, size: usize) -> Plan {
    #[cfg(target_os = "linux")]
    let mut step = {
        let mut s = Step::new(root, "/usr/bin/python3", &["-I", "-"]);
        s.stdin = include_bytes!("preview_linux.py").to_vec();
        s
    };
    #[cfg(target_os = "macos")]
    let mut step = {
        let mut s = Step::new(root, "/usr/bin/xcrun", &["swift", "-"]);
        s.stdin = include_bytes!("preview_mac.swift").to_vec();
        s
    };
    #[cfg(target_os = "windows")]
    let mut step = Step::new(
        root,
        "powershell.exe",
        &[
            "-NoProfile",
            "-NonInteractive",
            "-STA",
            "-Command",
            include_str!("preview_windows.ps1"),
        ],
    );
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    let mut step = Step::new(root, "xdg-open", &[url]);
    let (width, height) = match size {
        1 => (768, 900),
        2 => (390, 844),
        _ => (1280, 800),
    };
    for (k, v) in [
        ("SIGIL_PREVIEW_URL", url.to_owned()),
        ("SIGIL_PREVIEW_WIDTH", width.to_string()),
        ("SIGIL_PREVIEW_HEIGHT", height.to_string()),
    ] {
        step.env.insert(k.into(), v);
    }
    let mut plan = Plan::new("Preview", vec![step]);
    plan.notice =
        format!("Load {url} in an isolated preview process. Pages may contact external services.");
    plan
}
