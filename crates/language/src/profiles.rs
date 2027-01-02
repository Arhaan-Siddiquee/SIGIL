//! Program defaults are suggestions only. No command is started by file detection.
use crate::Panel;
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub(crate) fn id(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|p| p.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "rs" => "rust",
        "c" | "h" => "c",
        "cpp" | "cxx" | "cc" | "c++" | "hpp" | "hh" | "hxx" => "cpp",
        "go" => "go",
        "py" | "pyi" | "pyw" => "python",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "swift" => "swift",
        "js" | "mjs" | "cjs" => "javascript",
        "jsx" => "javascriptreact",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "typescriptreact",
        "html" | "htm" => "html",
        "css" => "css",
        "json" | "geojson" => "json",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "md" | "markdown" => "markdown",
        "sh" | "bash" => "shellscript",
        "sql" => "sql",
        _ => "plaintext",
    }
}

pub(crate) const TSC_NATIVE: (&str, &[&str], &str) = (
    "tsc",
    &["--lsp", "--stdio"],
    "Native server · install TypeScript 7 and put its tsc executable on PATH.",
);

pub(crate) fn defaults(
    id: &str,
    panel: Panel,
) -> (&'static str, &'static [&'static str], &'static str) {
    match (panel, id) {
        (Panel::Language, "rust") => ("rust-analyzer", &[], "rustup component add rust-analyzer"),
        (Panel::Language, "c" | "cpp") => ("clangd", &[], "Install clangd from LLVM."),
        (Panel::Language, "go") => ("gopls", &[], "go install golang.org/x/tools/gopls@latest"),
        (Panel::Language, "python") => {
            ("pyright-langserver", &["--stdio"], "npm install -g pyright")
        }
        (Panel::Language, "java") => (
            "jdtls",
            &[],
            "Install Eclipse JDT LS and configure your JDK.",
        ),
        (Panel::Language, "kotlin") => (
            "kotlin-language-server",
            &[],
            "Install a Kotlin language server with stdio support.",
        ),
        (Panel::Language, "swift") => (
            "sourcekit-lsp",
            &[],
            "Install Swift or Xcode and add its toolchain to PATH.",
        ),
        (Panel::Language, "javascript" | "javascriptreact" | "typescript" | "typescriptreact") => (
            "typescript-language-server",
            &["--stdio"],
            "Tested pair · npm install -g typescript@5.9.3 typescript-language-server@6.1.0",
        ),
        (Panel::Language, "html") => (
            "vscode-html-language-server",
            &["--stdio"],
            "npm install -g vscode-langservers-extracted",
        ),
        (Panel::Language, "css") => (
            "vscode-css-language-server",
            &["--stdio"],
            "npm install -g vscode-langservers-extracted",
        ),
        (Panel::Language, "json") => (
            "vscode-json-language-server",
            &["--stdio"],
            "npm install -g vscode-langservers-extracted",
        ),
        (Panel::Language, "yaml") => (
            "yaml-language-server",
            &["--stdio"],
            "npm install -g yaml-language-server",
        ),
        (Panel::Language, "toml") => (
            "taplo",
            &["lsp", "stdio"],
            "Install the Taplo CLI with language server support.",
        ),
        (Panel::Language, "markdown") => ("marksman", &["server"], "Install Marksman."),
        (Panel::Language, "shellscript") => (
            "bash-language-server",
            &["start"],
            "npm install -g bash-language-server",
        ),
        (Panel::Language, "sql") => (
            "sql-language-server",
            &["up", "--method", "stdio"],
            "Install sql-language-server 1.7.1 with vscode-languageserver-protocol 3.17.5 in the same npm prefix.",
        ),
        (Panel::Language, _) => ("", &[], "Choose a stdio language server."),
        (Panel::Debug, "python") => (
            if cfg!(windows) { "python" } else { "python3" },
            &["-m", "debugpy.adapter"],
            "Install debugpy into your selected Python environment.",
        ),
        (Panel::Debug, "go") => (
            "",
            &[],
            "Choose a stdio bridge for Delve if your release only supports TCP.",
        ),
        (Panel::Debug, "rust" | "c" | "cpp" | "swift") => (
            "lldb-dap",
            &[],
            "Install LLDB with the lldb-dap executable. Use a compiled program path.",
        ),
        (Panel::Debug, _) => (
            "",
            &[],
            "Specify a stdio DAP adapter, e.g. a compatible Java or Node adapter.",
        ),
        (Panel::Build, _) => (
            "sbt",
            &["-bsp"],
            "Choose the stdio BSP launcher from your build system, e.g. sbt with -bsp.",
        ),
    }
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Config {
    pub language: BTreeMap<String, Profile>,
    pub debug: BTreeMap<String, Profile>,
    pub build: BTreeMap<String, Profile>,
    /// Exact absolute root -> language id -> profile. Only read from the user's own file.
    pub workspace: BTreeMap<PathBuf, BTreeMap<String, Profile>>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Profile {
    pub program: String,
    pub args: Vec<String>,
    pub options: Value,
    pub settings: Value,
    pub roots: Vec<PathBuf>,
    pub launch: Value,
    pub server_id: Option<String>,
}

impl Config {
    pub fn get(&self, panel: Panel, root: &Path, id: &str) -> Option<&Profile> {
        match panel {
            Panel::Language => self
                .workspace
                .get(root)
                .and_then(|p| p.get(id))
                .or_else(|| self.language.get(id)),
            Panel::Debug => self.debug.get(id),
            Panel::Build => self.build.get(id),
        }
    }
    pub fn read() -> Result<Self, String> {
        let Some(home) = std::env::var_os("SIGIL_HOME")
            .map(PathBuf::from)
            .or_else(|| dirs::config_dir().map(|p| p.join("sigil")))
        else {
            return Ok(Self::default());
        };
        let path = home.join("servers.toml");
        match std::fs::metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Ok(m) if m.is_file() && m.len() <= 1_048_576 => (),
            _ => return Err("servers.toml must be a readable file under 1 MiB".into()),
        }
        let src = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        toml::from_str(&src).map_err(|e| format!("Invalid servers.toml: {}", e.message()))
    }
}

#[test]
fn exact_roots_select_an_independent_language_profile() {
    let config: Config = toml::from_str(
        r#"
[language.rust]
program="rust-analyzer"
[workspace."/work/one".rust]
program="project-analyzer"
roots=["/work/two"]
[workspace."/work/one".rust.settings]
checkOnSave=false
"#,
    )
    .unwrap();
    let profile = |name: &str| {
        config
            .get(Panel::Language, Path::new(name), "rust")
            .unwrap()
    };
    let first = profile("/work/one");
    assert_eq!(first.program, "project-analyzer");
    assert_eq!(first.settings["checkOnSave"], false);
    assert_eq!(first.roots, [PathBuf::from("/work/two")]);
    for name in ["/work/two", "/work/one-other", "/work/one/sub"] {
        assert_eq!(profile(name).program, "rust-analyzer");
        assert!(profile(name).settings.is_null());
    }
}
