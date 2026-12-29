//! Manifest-only detection, explicit activation and argv adapters for installed tools.
use crate::{
    process::{Cancel, Result, Step},
    tasks::{Definition, Plan},
};
use egui::Ui;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Rust,
    Go,
    Python,
    Maven,
    Gradle,
    CMake,
    Ninja,
    Make,
    Bazel,
    Shell,
    Web,
    Android,
    Swift,
    Apple,
}
use Kind::*;
const KINDS: [Kind; 14] = [
    Rust, Go, Python, Maven, Gradle, CMake, Ninja, Make, Bazel, Shell, Web, Android, Swift, Apple,
];
impl Kind {
    fn title(self) -> &'static str {
        match self {
            Rust => "Rust",
            Go => "Go",
            Python => "Python",
            Maven => "Maven",
            Gradle => "Gradle",
            CMake => "CMake",
            Ninja => "Ninja",
            Make => "Make",
            Bazel => "Bazel",
            Shell => "Shell",
            Web => "Web",
            Android => "Android",
            Swift => "SwiftPM",
            Apple => "Xcode",
        }
    }
    fn guidance(self) -> &'static str {
        match self {
            Rust => "Install a stable Rust toolchain with Cargo, rustfmt and Clippy.",
            Go => "Install Go and add its bin directory to PATH.",
            Python => "Install Python 3. A .venv in the module takes priority.",
            Maven | Gradle => {
                "Use a project-compatible JDK and its build wrapper or install the build tool on PATH."
            }
            CMake | Ninja | Make => {
                "Install the selected build tool and a compiler for your target."
            }
            Bazel => "Install Bazel or Bazelisk and make bazel available on PATH.",
            Shell => "Install Bash and ShellCheck to run shell workflows.",
            Web => {
                "Use the package manager matching your lockfile. Preview only accepts loopback HTTP URLs. Start the server first."
            }
            Android => {
                "Configure JAVA_HOME for a compatible JDK, commonly 17. Set ANDROID_HOME and install cmdline-tools/latest, platform-tools, build-tools and an emulator. Accept required licenses yourself in a terminal. Signing stays in local Gradle configuration."
            }
            Apple | Swift => {
                "For Apple platforms use Xcode on macOS or add a trusted remote Mac profile in your user tasks.toml. Provision host keys manually with OpenSSH and use an SSH agent. Signing, provisioning and SwiftUI previews stay in Xcode."
            }
        }
    }
}
fn kind(name: &str) -> Option<Kind> {
    Some(match name {
        "Cargo.toml" => Rust,
        "go.mod" => Go,
        "pyproject.toml" | "requirements.txt" | "setup.py" => Python,
        "pom.xml" => Maven,
        "build.gradle" | "build.gradle.kts" | "settings.gradle" | "settings.gradle.kts" => Gradle,
        "AndroidManifest.xml" => Android,
        "CMakeLists.txt" => CMake,
        "build.ninja" => Ninja,
        "Makefile" | "GNUmakefile" => Make,
        "BUILD" | "WORKSPACE" | "BUILD.bazel" | "MODULE.bazel" | "WORKSPACE.bazel" => Bazel,
        "Package.swift" => Swift,
        "package.json" | "tsconfig.json" | "index.html" | "angular.json" => Web,
        _ if name.starts_with("vite.config.")
            || name.starts_with("next.config.")
            || name.starts_with("svelte.config.")
            || name.starts_with("vue.config.") =>
        {
            Web
        }
        _ if name.ends_with(".xcodeproj") || name.ends_with(".xcworkspace") => Apple,
        _ if name.ends_with(".sh") => Shell,
        _ => return None,
    })
}

#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Mac {
    host: String,
    directory: String,
    #[serde(default)]
    artifact: String,
}
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Config {
    tasks: BTreeMap<String, Definition>,
    shells: BTreeMap<String, Vec<String>>,
    macs: BTreeMap<String, Mac>,
    disabled_packs: BTreeSet<String>,
    modules: BTreeMap<String, ModuleSettings>,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct ModuleSettings {
    add_packs: BTreeSet<String>,
    disabled_packs: BTreeSet<String>,
}

fn module_dir(root: &Path, relative: &str) -> Result<PathBuf> {
    if relative == "." {
        return Ok(root.to_owned());
    }
    let mut dir = root.to_owned();
    for (depth, segment) in relative.split('/').enumerate() {
        if depth >= 16
            || segment.is_empty()
            || matches!(segment, "." | ".." | ".git")
            || segment.contains(['\\', ':'])
            || segment.chars().any(char::is_control)
        {
            return Err(format!("Invalid workspace module path {relative:?}"));
        }
        dir.push(segment);
        let info = fs::symlink_metadata(&dir).map_err(|e| format!("Module {relative:?} · {e}"))?;
        if !info.is_dir() || info.is_symlink() {
            return Err(format!(
                "Module {relative:?} must use regular directories without links"
            ));
        }
    }
    if !dir
        .canonicalize()
        .map_err(|e| e.to_string())?
        .starts_with(root.canonicalize().map_err(|e| e.to_string())?)
    {
        return Err("Configured module leaves the workspace".into());
    }
    Ok(dir)
}

fn pack_named(name: &str) -> Result<Kind> {
    KINDS
        .into_iter()
        .find(|k| k.title() == name)
        .ok_or_else(|| format!("Unknown pack {name:?}"))
}
fn read_small(path: &Path) -> Result<String> {
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > 512 * 1024 {
        return Err(format!(
            "{} must be a regular file under 512 KiB",
            path.display()
        ));
    }
    let mut data = String::new();
    fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(512 * 1024 + 1)
        .read_to_string(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() > 512 * 1024 {
        return Err("Manifest too large".into());
    }
    Ok(data)
}
fn config(path: &Path, boundary: &Path) -> Result<Config> {
    match path.try_exists() {
        Ok(false) => return Ok(Config::default()),
        Err(e) => return Err(e.to_string()),
        Ok(true) => (),
    }
    if !path
        .canonicalize()
        .map_err(|e| e.to_string())?
        .starts_with(boundary.canonicalize().map_err(|e| e.to_string())?)
    {
        return Err("Settings leave the configured root".into());
    }
    toml::from_str(&read_small(path)?).map_err(|e| {
        format!(
            "Invalid {} at byte {}. Check field names and values.",
            path.display(),
            e.span().map_or(0, |s| s.start)
        )
    })
}
#[derive(Clone)]
pub(crate) struct Module {
    root: PathBuf,
    kind: Kind,
    manifests: Vec<PathBuf>,
    manager: String,
    scripts: Vec<String>,
    wrapper: Option<PathBuf>,
}
impl Module {
    fn new(root: PathBuf, kind: Kind) -> Self {
        Self {
            root,
            kind,
            manifests: vec![],
            manager: "npm".into(),
            scripts: vec![],
            wrapper: None,
        }
    }
    fn discover(&mut self, workspace: &Path) {
        let wrapper = match self.kind {
            Gradle | Android => {
                if cfg!(windows) {
                    "gradlew.bat"
                } else {
                    "gradlew"
                }
            }
            Maven => {
                if cfg!(windows) {
                    "mvnw.cmd"
                } else {
                    "mvnw"
                }
            }
            Python => {
                if cfg!(windows) {
                    ".venv/Scripts/python.exe"
                } else {
                    ".venv/bin/python"
                }
            }
            _ => "",
        };
        if !wrapper.is_empty() {
            self.wrapper = self
                .root
                .ancestors()
                .take_while(|p| p.starts_with(workspace))
                .map(|p| p.join(wrapper))
                .find(|p| p.is_file());
        }
        if self.kind == Web {
            for (path, manager) in [
                ("pnpm-lock.yaml", "pnpm"),
                ("bun.lock", "bun"),
                ("bun.lockb", "bun"),
                ("yarn.lock", "yarn"),
            ] {
                if self.root.join(path).is_file() {
                    self.manager = manager.into();
                    break;
                }
            }
            if let Ok(text) = read_small(&self.root.join("package.json"))
                && let Ok(data) = serde_json::from_str::<serde_json::Value>(&text)
            {
                if let Some(manager) = data
                    .get("packageManager")
                    .and_then(|v| v.as_str())
                    .and_then(|v| v.split('@').next())
                    && matches!(manager, "npm" | "pnpm" | "yarn" | "bun")
                {
                    self.manager = manager.into();
                }
                if let Some(scripts) = data.get("scripts").and_then(|s| s.as_object()) {
                    self.scripts = scripts
                        .keys()
                        .filter(|s| !s.starts_with('-') && !s.contains(char::is_control))
                        .take(128)
                        .cloned()
                        .collect();
                }
            }
        }
    }
    fn label(&self, root: &Path) -> String {
        let relative = self.root.strip_prefix(root).unwrap_or(&self.root);
        format!(
            "{}  /  {}",
            self.kind.title(),
            if relative.as_os_str().is_empty() {
                ".".into()
            } else {
                relative.display().to_string()
            }
        )
    }
}

pub(crate) struct Catalog {
    pub defs: BTreeMap<String, Definition>,
    pub profiles: BTreeMap<String, Vec<String>>,
    pub modules: Vec<Module>,
    pub workspace_config: bool,
    pub limited: bool,
    tools: BTreeMap<String, PathBuf>,
    macs: BTreeMap<String, Mac>,
    disabled: BTreeSet<String>,
    inactive: BTreeSet<(PathBuf, Kind)>,
}
impl Catalog {
    fn initially_disabled(&self, module: &Module) -> bool {
        self.disabled.contains(module.kind.title())
            || self.inactive.contains(&(module.root.clone(), module.kind))
    }

    pub fn scan(root: &Path, stop: &Cancel) -> Result<Self> {
        let user = env::var_os("SIGIL_HOME")
            .map(PathBuf::from)
            .or_else(|| dirs::config_dir().map(|d| d.join("sigil")));
        let mut settings = match user {
            Some(p) => config(&p.join("tasks.toml"), &p)?,
            None => Config::default(),
        };
        if !settings.modules.is_empty() {
            return Err("Module paths belong in the workspace .sigil/tasks.toml".into());
        }
        let path = root.join(".sigil/tasks.toml");
        let local = config(&path, root)?;
        if !local.macs.is_empty() || !local.shells.is_empty() {
            return Err("Mac and terminal profiles belong in user settings only".into());
        }
        settings.tasks.extend(local.tasks);
        settings.disabled_packs.extend(local.disabled_packs);
        let mut found: BTreeMap<(PathBuf, Kind), Module> = BTreeMap::new();
        let mut inactive = BTreeSet::new();
        if local.modules.len() > 128 {
            return Err("At most 128 module settings are supported".into());
        }
        for (relative, config) in local.modules {
            stop.check()?;
            let dir = module_dir(root, &relative)?;
            for name in config.add_packs {
                let k = pack_named(&name)?;
                found.insert((dir.clone(), k), Module::new(dir.clone(), k));
                if found.len() > 512 {
                    return Err("At most 512 packs can be configured".into());
                }
            }
            for name in config.disabled_packs {
                inactive.insert((dir.clone(), pack_named(&name)?));
            }
        }
        let mut limited = false;
        let walk = ignore::WalkBuilder::new(root)
            .max_depth(Some(16))
            .follow_links(false)
            .require_git(false)
            .filter_entry(|e| {
                !matches!(
                    e.file_name().to_str(),
                    Some(
                        "node_modules"
                            | "target"
                            | "vendor"
                            | "dist"
                            | "build"
                            | "Pods"
                            | "DerivedData"
                    )
                )
            })
            .build();
        for (i, entry) in walk.enumerate() {
            stop.check()?;
            if i >= 60_000 || found.len() >= 512 {
                limited = true;
                break;
            }
            let Ok(e) = entry else {
                continue;
            };
            let Some(kind) = e.file_name().to_str().and_then(kind) else {
                continue;
            };
            if e.depth() == 0
                || e.file_type()
                    .is_none_or(|t| t.is_symlink() || (!t.is_file() && kind != Apple))
            {
                continue;
            }
            let mut dir = e.path().parent().unwrap_or(root);
            if kind == Android {
                dir = dir
                    .ancestors()
                    .take_while(|p| p.starts_with(root))
                    .find(|p| {
                        [
                            "gradlew",
                            "gradlew.bat",
                            "settings.gradle",
                            "settings.gradle.kts",
                        ]
                        .iter()
                        .any(|s| p.join(s).is_file())
                    })
                    .unwrap_or(dir);
            }
            let m = found
                .entry((dir.to_owned(), kind))
                .or_insert_with(|| Module::new(dir.to_owned(), kind));
            if m.manifests.len() < 128 {
                m.manifests.push(e.path().to_owned());
            }
        }
        let mut modules = vec![];
        for (_, mut m) in found {
            stop.check()?;
            m.discover(root);
            modules.push(m);
        }
        let tools = tools(stop)?;
        Ok(Self {
            defs: settings.tasks,
            profiles: settings.shells,
            modules,
            workspace_config: path.exists(),
            limited,
            tools,
            macs: settings.macs,
            disabled: settings.disabled_packs,
            inactive,
        })
    }
}

fn tools(stop: &Cancel) -> Result<BTreeMap<String, PathBuf>> {
    let mut dirs = vec![];
    if let Some(home) = env::var_os("JAVA_HOME") {
        dirs.push(PathBuf::from(home).join("bin"));
    }
    let sdk = env::var_os("ANDROID_HOME")
        .or_else(|| env::var_os("ANDROID_SDK_ROOT"))
        .map(PathBuf::from)
        .or_else(|| {
            if cfg!(windows) {
                dirs::data_local_dir().map(|p| p.join("Android/Sdk"))
            } else {
                dirs::home_dir().map(|p| {
                    p.join(if cfg!(target_os = "macos") {
                        "Library/Android/sdk"
                    } else {
                        "Android/Sdk"
                    })
                })
            }
        });
    if let Some(path) = sdk {
        for suffix in ["platform-tools", "emulator", "cmdline-tools/latest/bin"] {
            dirs.push(path.join(suffix));
        }
    }
    if let Some(path) = env::var_os("PATH") {
        dirs.extend(
            env::split_paths(&path)
                .filter(|p| p.is_absolute())
                .take(100),
        );
    }
    let mut result = BTreeMap::new();
    for name in [
        "cargo",
        "go",
        "python3",
        "python",
        "java",
        "javac",
        "gradle",
        "mvn",
        "cmake",
        "ctest",
        "make",
        "ninja",
        "bazel",
        "bash",
        "shellcheck",
        "node",
        "npm",
        "pnpm",
        "yarn",
        "bun",
        "adb",
        "sdkmanager",
        "avdmanager",
        "emulator",
        "xcrun",
        "xcodebuild",
        "swift",
        "sourcekit-lsp",
        "lldb-dap",
        "tuist",
        "ssh",
        "rsync",
    ] {
        stop.check()?;
        let suffixes: &[&str] = if cfg!(windows) {
            &[".exe", ".cmd", ".bat"]
        } else {
            &[""]
        };
        'outer: for folder in &dirs {
            for ext in suffixes {
                let path = folder.join(format!("{name}{ext}"));
                if path.is_file() {
                    result.insert(name.into(), path);
                    break 'outer;
                }
            }
        }
    }
    Ok(result)
}

#[derive(Default)]
pub(crate) struct Picker {
    selected: usize,
    extra: Vec<Module>,
    disabled: BTreeSet<usize>,
    configured: bool,
    pub url: String,
    module: String,
    variant: String,
    device: String,
    apk: String,
    activity: String,
    avd: String,
    sdk: String,
    jdk: String,
    scheme: String,
    bundle: String,
    app: String,
    configuration: String,
    mac: String,
    entry: String,
    size: usize,
    manager: String,
}
impl Picker {
    pub fn reset(&mut self) {
        *self = Self {
            url: "http://localhost:5173".into(),
            module: "app".into(),
            variant: "Debug".into(),
            configuration: "Debug".into(),
            ..Default::default()
        };
    }
    pub fn show(
        &mut self,
        ui: &mut Ui,
        root: &Path,
        catalog: &Catalog,
        open: &mut Option<PathBuf>,
    ) -> Result<Option<Plan>> {
        let mut result = None;
        if !self.configured {
            self.disabled = catalog
                .modules
                .iter()
                .enumerate()
                .filter_map(|(i, m)| catalog.initially_disabled(m).then_some(i))
                .collect();
            self.configured = true;
        }
        ui.horizontal_wrapped(|ui| {
            if let Some(module) = catalog.modules.iter().chain(&self.extra).nth(self.selected) {
                egui::ComboBox::from_id_salt("module")
                    .selected_text(module.label(root))
                    .show_ui(ui, |ui| {
                        for (i, m) in catalog.modules.iter().chain(&self.extra).enumerate() {
                            if ui
                                .selectable_value(&mut self.selected, i, m.label(root))
                                .clicked()
                            {
                                self.manager.clear();
                                self.entry.clear();
                            }
                        }
                    });
            }
            ui.menu_button("Add pack", |ui| {
                for k in KINDS {
                    if ui.button(k.title()).clicked() {
                        self.selected = catalog
                            .modules
                            .iter()
                            .chain(&self.extra)
                            .position(|m| m.kind == k && m.root == root)
                            .unwrap_or_else(|| {
                                self.extra.push(Module::new(root.to_owned(), k));
                                catalog.modules.len() + self.extra.len() - 1
                            });
                        self.manager.clear();
                        self.entry.clear();
                        self.disabled.remove(&self.selected);
                        ui.close();
                    }
                }
            });
            if catalog.modules.len() + self.extra.len() > 0 {
                if self.disabled.contains(&self.selected) {
                    if ui.button("Activate").clicked() {
                        self.disabled.remove(&self.selected);
                    }
                } else if ui.button("Deactivate").clicked() {
                    self.disabled.insert(self.selected);
                }
            }
        });
        let Some(m) = catalog
            .modules
            .iter()
            .chain(&self.extra)
            .nth(self.selected)
            .cloned()
        else {
            ui.weak("No recognized manifests. Add a pack for this project.");
            return Ok(None);
        };
        if self.disabled.contains(&self.selected) {
            ui.weak("This pack is inactive. Existing tasks can still be stopped below.");
            return Ok(None);
        }
        if !m.manifests.is_empty() {
            ui.menu_button("Open manifest or source", |ui| {
                for p in &m.manifests {
                    if ui
                        .button(p.strip_prefix(root).unwrap_or(p).display().to_string())
                        .clicked()
                    {
                        *open = Some(p.clone());
                        ui.close();
                    }
                }
            });
        }
        ui.weak(m.kind.guidance());
        let (actions, message) = self.actions(&m, catalog);
        if !message.is_empty() {
            ui.weak(message);
        }
        self.inputs(ui, &m, catalog);
        ui.horizontal_wrapped(|ui| {
            for plan in actions {
                let Some(first) = plan.steps.first() else {
                    continue;
                };
                let tip = first.display();
                if ui.button(&plan.name).on_hover_text(tip).clicked() {
                    result = Some(plan);
                }
            }
        });
        if m.kind == Web {
            ui.horizontal_wrapped(|ui| {
                field(ui, "Local URL", &mut self.url, 235.);
                for (size, label) in ["Desktop", "Tablet", "Phone"].iter().enumerate() {
                    ui.selectable_value(&mut self.size, size, *label);
                }
                if valid_url(&self.url) {
                    if ui.button("Browser").clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(&self.url));
                    }
                    if ui.button("Native preview").clicked() {
                        result = Some(crate::preview::plan(root, &self.url, self.size));
                    }
                } else {
                    ui.weak("Enter http://localhost:port/ or http://127.0.0.1:port/");
                }
            });
        }
        if let Some(plan) = result.as_mut()
            && matches!(m.kind, Apple | Swift)
            && !self.mac.is_empty()
        {
            let mac = catalog.macs.get(&self.mac).ok_or("Invalid Mac profile")?;
            *plan = remote(plan, &m.root, mac)?;
        }
        Ok(result)
    }
    fn inputs(&mut self, ui: &mut Ui, m: &Module, catalog: &Catalog) {
        ui.horizontal_wrapped(|ui| match m.kind {
            Android => {
                field(ui, "Module", &mut self.module, 75.);
                field(ui, "Variant", &mut self.variant, 75.);
                field(ui, "Serial", &mut self.device, 140.);
                field(ui, "APK path", &mut self.apk, 200.);
                field(ui, "Package/activity", &mut self.activity, 200.);
                field(ui, "AVD", &mut self.avd, 120.);
                field(ui, "SDK package or system image", &mut self.sdk, 235.);
                field(ui, "JAVA_HOME override", &mut self.jdk, 170.);
            }
            Swift | Apple => {
                egui::ComboBox::from_id_salt("mac")
                    .selected_text(if self.mac.is_empty() {
                        "Local"
                    } else {
                        &self.mac
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.mac, String::new(), "Local");
                        for name in catalog.macs.keys() {
                            ui.selectable_value(&mut self.mac, name.clone(), name);
                        }
                    });
                field(ui, "Scheme", &mut self.scheme, 96.);
                field(ui, "Configuration", &mut self.configuration, 80.);
                field(ui, "Simulator UDID", &mut self.device, 168.);
                field(ui, "Bundle ID", &mut self.bundle, 130.);
                field(ui, "App path", &mut self.app, 170.);
            }
            Web => {
                for name in ["npm", "pnpm", "yarn", "bun"] {
                    if ui
                        .selectable_label(
                            if self.manager.is_empty() {
                                m.manager == name
                            } else {
                                self.manager == name
                            },
                            name,
                        )
                        .clicked()
                    {
                        self.manager = name.into();
                    }
                }
                field(ui, "Node entry", &mut self.entry, 120.);
            }
            Python | Shell | Go => field(ui, "Program or module", &mut self.entry, 200.),
            _ => (),
        });
    }
    fn actions(&self, m: &Module, catalog: &Catalog) -> (Vec<Plan>, String) {
        let mut list = vec![];
        let mut missing = BTreeSet::new();
        let mut add = |name: &str, exe: &str, args: &[&str]| {
            let remote = matches!(m.kind, Swift | Apple) && !self.mac.is_empty();
            let wrapper = matches!(exe, "gradle" | "mvn" | "python3" | "python")
                .then_some(m.wrapper.as_deref())
                .flatten();
            let mut path = if remote {
                Path::new(exe)
            } else {
                wrapper
                    .or_else(|| catalog.tools.get(exe).map(PathBuf::as_path))
                    .unwrap_or(Path::new(exe))
            };
            let java = PathBuf::from(&self.jdk).join(if cfg!(windows) {
                "bin/java.exe"
            } else {
                "bin/java"
            });
            if exe == "java" && !self.jdk.is_empty() {
                path = &java;
            }
            if !remote && path == Path::new(exe) && exe != "open" {
                missing.insert(exe.to_owned());
            }
            let mut step = Step::new(&m.root, path, args);
            if m.kind == Android && !self.jdk.is_empty() {
                step.env.insert("JAVA_HOME".into(), self.jdk.clone());
            }
            list.push(Plan::new(name, vec![step]));
        };
        macro_rules! actions {($exe:expr; $($name:literal => [$($arg:expr),*]),+ $(,)?)=>{{$(add($name,$exe,&[$($arg),*]);)+}}}
        match m.kind {
            Rust => {
                actions!("cargo";"Version"=>["--version"],"Init"=>["init"],"Build"=>["build"],"Run"=>["run"],"Test"=>["test"],"Check"=>["check"],"Lint"=>["clippy"],"Format"=>["fmt"],"Docs"=>["doc","--open"],"Dependencies"=>["tree"],"Clean"=>["clean"])
            }
            Go => {
                actions!("go";"Version"=>["version"],"Build"=>["build","./..."],"Run"=>["run",if self.entry.is_empty(){"."}else{&self.entry}],"Test"=>["test","./..."],"Lint"=>["vet","./..."],"Format"=>["fmt","./..."],"Docs"=>["doc"],"Dependencies"=>["mod","tidy"],"Clean"=>["clean"]);
                if !self.entry.is_empty() {
                    add("Init", "go", &["mod", "init", &self.entry]);
                }
            }
            Python => {
                let py = if catalog.tools.contains_key("python3") {
                    "python3"
                } else {
                    "python"
                };
                actions!(py;"Version"=>["--version"],"New venv"=>["-m","venv",".venv"],"Test"=>["-m","unittest","discover"],"Pytest"=>["-m","pytest"],"Packages"=>["-m","pip","list"],"Requirements"=>["-m","pip","install","-r","requirements.txt"],"Format"=>["-m","ruff","format"],"Lint"=>["-m","ruff","check"],"Docs"=>["-m","pydoc","-p","0"]);
                if !self.entry.is_empty() {
                    add("Run", py, &["--", &self.entry]);
                }
            }
            Maven => {
                actions!("mvn";"Version"=>["--version"],"Build"=>["package"],"Test"=>["test"],"Run"=>["exec:java"],"Verify"=>["verify"],"Dependencies"=>["dependency:tree"],"Clean"=>["clean"])
            }
            Gradle => {
                actions!("gradle";"Version"=>["--version"],"Build"=>["build"],"Run"=>["run"],"Test"=>["test"],"Tasks"=>["tasks"],"Dependencies"=>["dependencies"],"Clean"=>["clean"])
            }
            CMake => {
                actions!("cmake";"Version"=>["--version"],"Configure"=>["-S",".","-B","build"],"Build"=>["--build","build"],"Clean"=>["--build","build","--target","clean"]);
                add(
                    "Test",
                    "ctest",
                    &["--test-dir", "build", "--output-on-failure"],
                );
            }
            Bazel => {
                actions!("bazel";"Version"=>["--version"],"Build"=>["build","//..."],"Test"=>["test","//..."],"Targets"=>["query","//..."],"Clean"=>["clean"])
            }
            Ninja => {
                actions!("ninja";"Version"=>["--version"],"Build"=>[],"Test"=>["test"],"Clean"=>["-t","clean"])
            }
            Make => {
                actions!("make";"Version"=>["--version"],"Build"=>[],"Test"=>["test"],"Run"=>["run"],"Clean"=>["clean"])
            }
            Shell => {
                let entry = if self.entry.is_empty() {
                    m.manifests
                        .first()
                        .and_then(|p| p.file_name())
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                } else {
                    &self.entry
                };
                if !entry.is_empty() {
                    actions!("bash";"Check"=>["-n","--",entry],"Run"=>["--",entry]);
                    add("Lint", "shellcheck", &["--", entry]);
                }
            }
            Web => {
                let tool = if self.manager.is_empty() {
                    &m.manager
                } else {
                    &self.manager
                };
                actions!(tool;"Version"=>["--version"],"Install"=>["install"]);
                for script in &m.scripts {
                    add(&format!("Run {script}"), tool, &["run", script]);
                }
                if !self.entry.is_empty() {
                    add("Node", "node", &["--", &self.entry]);
                }
                let py = if catalog.tools.contains_key("python3") {
                    "python3"
                } else {
                    "python"
                };
                add(
                    "Static server",
                    py,
                    &["-m", "http.server", "8000", "--bind", "127.0.0.1"],
                );
            }
            Android => self.android(&mut add),
            Apple | Swift => self.apple(m, &mut add),
        }
        let message = if missing.is_empty() {
            String::new()
        } else {
            format!(
                "Not found on PATH · {}",
                missing.into_iter().collect::<Vec<_>>().join(", ")
            )
        };
        (list, message)
    }

    fn android(&self, add: &mut impl FnMut(&str, &str, &[&str])) {
        add("JDK", "java", &["-version"]);
        for (label, target) in [
            ("Modules", "projects"),
            ("Configure build", "help"),
            ("Variants", "tasks"),
            ("Dependencies", "dependencies"),
            ("Clean", "clean"),
        ] {
            add(label, "gradle", &[target, "--console=plain"]);
        }
        let module = self.module.trim_matches(':');
        let variant = &self.variant;
        if !module.is_empty() && !variant.is_empty() {
            for (label, task) in [
                ("APK", format!("assemble{variant}")),
                ("AAB", format!("bundle{variant}")),
                ("Install variant", format!("install{variant}")),
                ("Unit tests", format!("test{variant}UnitTest")),
                ("Instrumentation", format!("connected{variant}AndroidTest")),
                ("Signing report", "signingReport".into()),
                ("Lint", format!("lint{variant}")),
            ] {
                add(
                    label,
                    "gradle",
                    &[&format!(":{module}:{task}"), "--console=plain"],
                );
            }
        }
        add("SDK packages", "sdkmanager", &["--list"]);
        if !self.sdk.is_empty() && !self.sdk.starts_with('-') {
            add(
                "Install SDK package",
                "sdkmanager",
                &["--install", &self.sdk],
            );
            add(
                "Remove SDK package",
                "sdkmanager",
                &["--uninstall", &self.sdk],
            );
            if !self.avd.is_empty() {
                add(
                    "Create AVD",
                    "avdmanager",
                    &["create", "avd", "--name", &self.avd, "--package", &self.sdk],
                );
            }
        }
        add("Devices", "adb", &["devices", "-l"]);
        add("AVDs", "emulator", &["-list-avds"]);
        if !self.avd.is_empty() {
            add("Launch AVD", "emulator", &["-avd", &self.avd]);
        }
        let mut adb = |name: &str, args: &[&str]| {
            if self.device.is_empty() {
                add(name, "adb", args);
            } else {
                let mut options = vec!["-s", &self.device];
                options.extend_from_slice(args);
                add(name, "adb", &options);
            }
        };
        adb("Logcat", &["logcat", "-v", "time"]);
        adb("Connected debuggers", &["jdwp"]);
        adb("Stop emulator", &["emu", "kill"]);
        if !self.apk.is_empty() && !self.apk.starts_with('-') {
            adb("Install APK", &["install", "-r", &self.apk]);
        }
        if !self.activity.is_empty()
            && self
                .activity
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._/".contains(c))
        {
            adb("Launch", &["shell", "am", "start", "-n", &self.activity]);
            adb(
                "Wait for debugger",
                &["shell", "am", "start", "-D", "-n", &self.activity],
            );
        }
    }
    fn apple(&self, m: &Module, add: &mut impl FnMut(&str, &str, &[&str])) {
        if !self.mac.is_empty() {
            for op in ["Check Mac", "Preview sync", "Sync to Mac", "Fetch artifact"] {
                add(op, "ssh", &[]);
            }
        }
        if m.kind == Swift {
            for (label, args) in [
                ("Swift version", &["--version"][..]),
                ("New package", &["package", "init", "--type", "executable"]),
                ("Build package", &["build"]),
                ("Test package", &["test"]),
                ("Run package", &["run"]),
                ("Dependencies", &["package", "resolve"]),
                ("Clean package", &["package", "clean"]),
            ] {
                add(label, "swift", args);
            }
        }
        if !cfg!(target_os = "macos") && self.mac.is_empty() {
            return;
        }
        add("Xcode version", "xcodebuild", &["-version"]);
        add("SourceKit", "xcrun", &["--find", "sourcekit-lsp"]);
        add("LLDB DAP", "xcrun", &["--find", "lldb-dap"]);
        add("Tuist generate", "tuist", &["generate", "--no-open"]);
        let project = m
            .manifests
            .iter()
            .min_by_key(|p| p.extension().is_none_or(|v| v != "xcworkspace"))
            .and_then(|p| p.file_name())
            .and_then(|p| p.to_str());
        let mut args = vec![];
        if m.kind == Apple
            && let Some(p) = project
        {
            args.extend([
                if p.ends_with(".xcworkspace") {
                    "-workspace"
                } else {
                    "-project"
                },
                p,
            ]);
        }
        let mut list = args.clone();
        list.push("-list");
        add("Schemes / targets", "xcodebuild", &list);
        if self.mac.is_empty() {
            add(
                "Open Xcode",
                "open",
                &["-a", "Xcode", project.unwrap_or(".")],
            );
        }
        if !self.scheme.is_empty() {
            args.extend([
                "-scheme",
                &self.scheme,
                "-configuration",
                &self.configuration,
            ]);
            for (name, action) in [
                ("Resolve packages", "-resolvePackageDependencies"),
                ("Archive", "archive"),
                ("Build", "build"),
                ("Test", "test"),
            ] {
                let mut command = args.clone();
                let destination = format!("platform=iOS Simulator,id={}", self.device);
                if !self.device.is_empty() && matches!(action, "test" | "build") {
                    command.extend(["-destination", &destination]);
                }
                command.push(action);
                add(name, "xcodebuild", &command);
            }
        }
        add(
            "Simulators",
            "xcrun",
            &["simctl", "list", "devices", "available"],
        );
        let id = if self.device.is_empty() {
            "booted"
        } else {
            &self.device
        };
        if !self.device.is_empty() {
            add("Start simulator", "xcrun", &["simctl", "boot", id]);
        }
        add("Stop simulator", "xcrun", &["simctl", "shutdown", id]);
        add("Logs", "xcrun", &["simctl", "spawn", id, "log", "stream"]);
        if !self.app.is_empty() {
            add(
                "Install app",
                "xcrun",
                &["simctl", "install", id, &self.app],
            );
        }
        if !self.bundle.is_empty() {
            add("Launch", "xcrun", &["simctl", "launch", id, &self.bundle]);
        }
    }
}
fn field(ui: &mut Ui, name: &str, v: &mut String, width: f32) {
    ui.add(
        egui::TextEdit::singleline(v)
            .desired_width(width)
            .hint_text(name),
    )
    .on_hover_text(name);
}
fn valid_url(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
    else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or_default();
    let Some((name, port)) = host.rsplit_once(':') else {
        return false;
    };
    matches!(name, "localhost" | "127.0.0.1" | "[::1]")
        && port.parse::<u16>().is_ok_and(|n| n != 0)
        && port.bytes().all(|b| b.is_ascii_digit())
        && !url.contains(['\\', '\r', '\n', '\0'])
}
const SSH: &[&str] = &[
    "-T",
    "-o",
    "BatchMode=yes",
    "-o",
    "StrictHostKeyChecking=yes",
    "-o",
    "ForwardAgent=no",
    "-o",
    "ConnectTimeout=15",
    "-o",
    "ServerAliveInterval=15",
    "-o",
    "ServerAliveCountMax=3",
];
fn remote(plan: &Plan, root: &Path, mac: &Mac) -> Result<Plan> {
    let safe = |value: &str, extra: &str| {
        !value.is_empty()
            && !value.starts_with('-')
            && value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c) || extra.contains(c))
    };
    let dir = mac.directory.trim_end_matches('/');
    if !safe(&mac.host, "@")
        || !safe(dir, "/")
        || !dir.starts_with('/')
        || dir.split('/').any(|c| matches!(c, "." | ".."))
    {
        return Err("Use an SSH alias or user@host and an absolute remote directory without spaces or parent segments".into());
    }
    let mut notice = String::new();
    let step = match plan.name.as_str() {
        "Sync to Mac" | "Preview sync" | "Fetch artifact" => {
            let mut s = Step::new(
                root,
                "rsync",
                &[
                    "-rtv",
                    "--partial",
                    "--safe-links",
                    "-e",
                    &format!("ssh {}", SSH.join(" ")),
                ],
            );
            if plan.name == "Fetch artifact" {
                let target = &mac.artifact;
                if !safe(target, "/")
                    || target.starts_with('/')
                    || target.split('/').any(|c| matches!(c, "" | "." | ".."))
                {
                    return Err("Specify a relative artifact in the user Mac profile".into());
                }
                let out = tempfile_name(target)?;
                s.args.extend([
                    "--ignore-existing".into(),
                    "--".into(),
                    format!("{}:{dir}/{target}", mac.host).into(),
                    format!("./{out}").into(),
                ]);
                notice = "Existing local files are skipped. Verify the artifact before opening it."
                    .into();
            } else {
                if plan.name == "Preview sync" {
                    s.args.push("--dry-run".into());
                } else {
                    notice = format!(
                        "Sends files from {} to {} and replaces matching remote files. Check Preview sync first. Review the file list for secrets.",
                        root.display(),
                        mac.host
                    );
                }
                for pattern in [
                    ".git/",
                    ".env*",
                    ".ssh/",
                    ".aws/",
                    ".sigil/",
                    "*.pem",
                    "*.key",
                    "*.p12",
                    "*.p8",
                    "*.jks",
                    "*.mobileprovision",
                    "*.keystore",
                    "local.properties",
                    "node_modules/",
                    "target/",
                    ".build/",
                    "build/",
                    "DerivedData/",
                ] {
                    s.args.push(format!("--exclude={pattern}").into());
                }
                s.args.extend([
                    "--filter=:- .gitignore".into(),
                    "--filter=:- .sigilignore".into(),
                    "--".into(),
                    "./".into(),
                    format!("{}:{dir}/", mac.host).into(),
                ]);
            }
            s
        }
        _ => {
            let remote_cmd = if plan.name == "Check Mac" {
                "test \"$(uname -s)\" = Darwin && xcodebuild -version && xcrun swift --version"
                    .into()
            } else {
                let s = &plan.steps[0];
                let quote = |v: &std::ffi::OsString| {
                    format!("'{}'", v.to_string_lossy().replace('\'', "'\\''"))
                };
                let args = std::iter::once(&s.exe)
                    .chain(&s.args)
                    .map(quote)
                    .collect::<Vec<_>>()
                    .join(" ");
                format!("cd '{dir}' && exec {args}")
            };
            let mut step = Step::new(root, "ssh", SSH);
            step.args
                .extend(["--".into(), mac.host.clone().into(), remote_cmd.into()]);
            if plan.name == "Check Mac" {
                step.timeout = Some(Duration::from_secs(45));
            }
            step
        }
    };
    Ok(Plan {
        name: format!("{} · {}", mac.host, plan.name),
        steps: vec![step],
        notice,
        mapping: Some(dir.into()),
    })
}
fn tempfile_name(target: &str) -> Result<&str> {
    target
        .rsplit('/')
        .next()
        .ok_or_else(|| "Empty artifact path".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn complete_manifest_matrix() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let cases = [
            ("package.json", Web),
            ("tsconfig.json", Web),
            ("vite.config.ts", Web),
            ("vite.config.mjs", Web),
            ("Cargo.toml", Rust),
            ("go.mod", Go),
            ("pyproject.toml", Python),
            ("requirements.txt", Python),
            ("pom.xml", Maven),
            ("build.gradle", Gradle),
            ("build.gradle.kts", Gradle),
            ("settings.gradle", Gradle),
            ("settings.gradle.kts", Gradle),
            ("AndroidManifest.xml", Android),
            ("CMakeLists.txt", CMake),
            ("BUILD", Bazel),
            ("WORKSPACE", Bazel),
            ("Package.swift", Swift),
            ("Project.xcodeproj", Apple),
            ("Project.xcworkspace", Apple),
        ];
        for (index, (name, k)) in cases.iter().enumerate() {
            let project = root.join(format!("project-{index}"));
            fs::create_dir(&project).unwrap();
            let file = project.join(name);
            if *k == Apple {
                fs::create_dir(file).unwrap();
            } else {
                fs::write(file, "touch should-not-execute").unwrap();
            }
        }
        fs::write(root.join("Cargo.toml.example"), "").unwrap();
        fs::create_dir(root.join("package.json")).unwrap();
        let catalog = Catalog::scan(root, &Cancel::default()).unwrap();
        assert!(!catalog.limited);
        assert_eq!(catalog.modules.len(), cases.len());
        for (index, (name, k)) in cases.into_iter().enumerate() {
            let p = root.join(format!("project-{index}"));
            assert!(
                catalog
                    .modules
                    .iter()
                    .any(|m| m.root == p && m.kind == k && m.manifests == [p.join(name)]),
                "{name}"
            );
            assert!(!p.join("should-not-execute").exists());
        }
        let stop = Cancel::default();
        stop.cancel();
        assert!(Catalog::scan(root, &stop).is_err());
    }

    #[test]
    fn module_settings_are_local_and_merge_with_discovery() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for name in ["apps/frontend", "apps/other", ".sigil"] {
            fs::create_dir_all(root.join(name)).unwrap();
        }
        for name in ["apps/frontend", "apps/other"] {
            fs::write(root.join(name).join("package.json"), "{}").unwrap();
        }
        let path = root.join(".sigil/tasks.toml");
        fs::write(
            &path,
            r#"[modules."apps/frontend"]
add_packs = ["Web","Python"]
disabled_packs = ["Web"]
"#,
        )
        .unwrap();
        let c = Catalog::scan(root, &Cancel::default()).unwrap();
        assert_eq!(c.modules.len(), 3);
        for m in &c.modules {
            assert_eq!(
                c.initially_disabled(m),
                m.root.ends_with("frontend") && m.kind == Web
            );
            assert_eq!(m.manifests.len(), usize::from(m.kind == Web));
        }
        for rel in [
            "..",
            "apps/../other",
            "/tmp",
            "apps//other",
            "C:/",
            "apps/frontend/package.json",
        ] {
            assert!(module_dir(root, rel).is_err(), "{rel}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("apps"), root.join("link")).unwrap();
            assert!(module_dir(root, "link/other").is_err());
        }
        fs::write(&path, "[modules.'.']\nadd_packs = ['Typo']").unwrap();
        assert!(Catalog::scan(root, &Cancel::default()).is_err());
    }

    #[test]
    fn nested_manifests_and_disabled_packs_do_not_execute() {
        let root = tempfile::tempdir().unwrap();
        let p = root.path();
        for dir in ["web", "service", "phone/app/src/main", "ignored", ".sigil"] {
            fs::create_dir_all(p.join(dir)).unwrap();
        }
        fs::write(p.join("web/package.json"),r#"{"scripts":{"preinstall":"touch executed","dev":"vite"},"packageManager":"pnpm@9.0.0"}"#).unwrap();
        fs::write(p.join("service/Cargo.toml"), "[package]").unwrap();
        fs::write(p.join("phone/settings.gradle.kts"), "").unwrap();
        fs::write(p.join("phone/app/src/main/AndroidManifest.xml"), "").unwrap();
        fs::write(p.join("ignored/pom.xml"), "").unwrap();
        fs::write(p.join(".gitignore"), "ignored/\n").unwrap();
        fs::write(
            p.join(".sigil/tasks.toml"),
            "disabled_packs = ['Web']\n[tasks.check]\ncommand='cargo'\nargs=['check']\n",
        )
        .unwrap();
        let catalog = Catalog::scan(p, &Cancel::default()).unwrap();
        assert!(catalog.defs.contains_key("check"));
        assert!(catalog.disabled.contains("Web"));
        assert!(
            catalog
                .modules
                .iter()
                .any(|m| m.kind == Android && m.root == p.join("phone"))
        );
        assert!(
            catalog
                .modules
                .iter()
                .any(|m| m.kind == Rust && m.root == p.join("service"))
        );
        assert!(!catalog.modules.iter().any(|m| m.kind == Maven));
        let web = catalog.modules.iter().find(|m| m.kind == Web).unwrap();
        assert_eq!(web.manager, "pnpm");
        assert!(web.scripts.iter().any(|s| s == "dev"));
        assert!(!p.join("web/executed").exists());
    }
    #[test]
    fn mac_options_and_quoting() {
        let root = Path::new(".");
        let cmd = Step::new(root, "swift", &["build", "O'Brien; echo nope"]);
        let mut plan = Plan::new("Build", vec![cmd]);
        let mut mac = Mac {
            host: "mac-profile".into(),
            directory: "/Users/developer/work".into(),
            artifact: "build/app.ipa".into(),
        };
        let selected = remote(&plan, root, &mac).unwrap();
        assert!(
            selected.steps[0]
                .args
                .contains(&"StrictHostKeyChecking=yes".into())
        );
        assert!(selected.steps[0].args.contains(&"ForwardAgent=no".into()));
        assert!(
            selected.steps[0]
                .args
                .last()
                .unwrap()
                .to_string_lossy()
                .contains("'O'\\''Brien; echo nope'")
        );
        plan.name = "Preview sync".into();
        let sync = remote(&plan, root, &mac).unwrap();
        assert!(sync.steps[0].args.contains(&"--dry-run".into()));
        assert!(sync.steps[0].args.contains(&"--exclude=.env*".into()));
        assert!(!sync.steps[0].args.contains(&"--delete".into()));
        plan.name = "Fetch artifact".into();
        mac.artifact = "../escape".into();
        assert!(remote(&plan, root, &mac).is_err());
        mac.host = "-oProxyCommand=command".into();
        assert!(remote(&plan, root, &mac).is_err());
    }
    #[test]
    fn preview_only_starts_on_loopback() {
        assert!(valid_url("http://localhost:5173/hello"));
        assert!(valid_url("http://[::1]:8080"));
        for invalid in [
            "file:///tmp/private",
            "http://localhost:1@example.org",
            "http://example.org:80/",
            "https://localhost:99999/",
        ] {
            assert!(!valid_url(invalid));
        }
    }
    #[test]
    fn cargo_runner_builds_real_package_offline() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join("src")).unwrap();
        fs::write(
            root.join("Cargo.toml"),
            "[package]\nname='sigil_task_fixture'\nversion='0.1.0'\nedition='2024'\n",
        )
        .unwrap();
        fs::write(
            root.join("src/main.rs"),
            r#"fn main(){println!("task-completed");}"#,
        )
        .unwrap();
        let catalog = Catalog::scan(root, &Cancel::default()).unwrap();
        let module = catalog.modules.iter().find(|m| m.kind == Rust).unwrap();
        let mut step = Picker::default()
            .actions(module, &catalog)
            .0
            .into_iter()
            .find(|p| p.name == "Run")
            .unwrap()
            .steps
            .remove(0);
        step.env.insert("CARGO_NET_OFFLINE".into(), "true".into());
        step.env.insert(
            "CARGO_TARGET_DIR".into(),
            root.join("target").display().to_string(),
        );
        let out = step.capture(&Cancel::default()).unwrap();
        assert_eq!(String::from_utf8(out).unwrap().trim(), "task-completed");
    }
}

#[cfg(test)]
mod integration;
