use crate::brand::home;
use egui::Color32;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, path::Path};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    #[serde(skip)]
    layers: std::sync::Arc<Layers>,
    pub theme: String,
    #[serde(skip)]
    pub profile_theme: Option<String>,
    pub accent: String,
    pub font: String,
    pub size: f32,
    pub line_height: f32,
    pub tabs: usize,
    pub wrap: bool,
    pub use_spaces: bool,
    pub ligatures: bool,
    pub relative: bool,
    pub minimap: bool,
    pub block_cursor: bool,
    pub autosave: bool,
    pub persistent_undo: bool,
    pub retain_saved_undo: bool,
    pub reduce_motion: bool,
    pub large_mib: u64,
    pub log_days: u8,
    pub keys: BTreeMap<String, String>,
    pub mode: String,
    pub leader: char,
    pub mappings: BTreeMap<String, String>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            layers: Default::default(),
            theme: "Graphite".into(),
            profile_theme: None,
            accent: "#8bf4c4".into(),
            font: String::new(),
            size: 15.,
            line_height: 1.55,
            tabs: 4,
            wrap: false,
            use_spaces: true,
            ligatures: true,
            relative: false,
            minimap: false,
            block_cursor: false,
            autosave: false,
            persistent_undo: false,
            retain_saved_undo: false,
            reduce_motion: false,
            large_mib: 128,
            log_days: 0,
            mode: "Standard".into(),
            leader: ' ',
            keys: BTreeMap::new(),
            mappings: BTreeMap::new(),
        }
    }
}
impl Settings {
    pub fn read() -> Result<Self, String> {
        let p = home().join("settings.toml");
        if !p.exists() {
            return Ok(Self::default());
        }
        let raw = read_profile(&p).map_err(|e| e.to_string())?;
        Self::parse(&raw)
    }
    fn parse(raw: &str) -> Result<Self, String> {
        if raw.len() as u64 > MAX_PROFILE {
            return Err("Settings exceed 1 MiB".into());
        }
        let mut t = raw.parse::<toml::Table>().map_err(|e| e.to_string())?;
        if let Some(platform) = t
            .get("platform")
            .and_then(|v| v.get(std::env::consts::OS))
            .and_then(|v| v.as_table())
            .cloned()
        {
            t.extend(platform);
        }
        let layers = Layers::parse(&mut t)?;
        let mut s: Self = t.try_into().map_err(|e: toml::de::Error| e.to_string())?;
        s.layers = std::sync::Arc::new(layers);
        if !(9.0..=48.).contains(&s.size)
            || !(1.0..=2.5).contains(&s.line_height)
            || !(1..=16).contains(&s.tabs)
            || s.log_days > 90
            || !(1..=1024).contains(&s.large_mib)
            || Color32::from_hex(&s.accent).is_err()
            || !["Graphite", "Paper", "Contrast"].contains(&s.theme.as_str())
            || !["Standard", "Vim", "Select"].contains(&s.mode.as_str())
        {
            return Err(
                "Check theme, mode, accent, font size, tab, log retention or file limits".into(),
            );
        }
        if s.keys
            .values()
            .any(|binding| !crate::commands::valid(binding))
        {
            return Err("Invalid shortcut in settings".into());
        }
        Ok(s)
    }
    pub fn save(&self) -> Result<(), String> {
        let p = home().join("settings.toml");
        let raw = match read_profile(&p) {
            Ok(s) => s,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e.to_string()),
        };
        let mut doc = raw
            .parse::<toml_edit::DocumentMut>()
            .map_err(|e| e.to_string())?;
        let update = toml::to_string(self)
            .map_err(|e| e.to_string())?
            .parse::<toml_edit::DocumentMut>()
            .map_err(|e| e.to_string())?;
        for (key, val) in update.iter() {
            let mut new = val.clone();
            if let (Some(old), Some(v)) =
                (doc.get(key).and_then(|x| x.as_value()), new.as_value_mut())
            {
                *v.decor_mut() = old.decor().clone();
            }
            doc[key] = new;
        }
        let raw = doc.to_string();
        Self::parse(&raw)?;
        atomic(&p, raw.as_bytes()).map_err(|e| e.to_string())
    }
    pub fn colors(&self) -> Colors {
        let theme = self.profile_theme.as_deref().unwrap_or(&self.theme);
        let light = theme == "Paper";
        let high = theme == "Contrast";
        let col = |dark, day, hc| {
            hex(if high {
                hc
            } else if light {
                day
            } else {
                dark
            })
        };
        Colors {
            light,
            bg: col(0x101318, 0xf8f9f6, 0),
            pane: col(0x14181e, 0xeff1ee, 0),
            line: col(0x272c34, 0xd6ddd7, 0xffffff),
            soft: col(0x1e252d, 0xe1e9e5, 0x152847),
            muted: col(0x97a1b2, 0x556572, 0xe4e4e4),
            text: col(0xdce5ef, 0x263240, 0xffffff),
            accent: if light && self.accent == "#8bf4c4" {
                hex(0x00664b)
            } else {
                Color32::from_hex(&self.accent).unwrap_or(hex(0x8bf4c4))
            },
        }
    }
}
/// Release the advisory lock before closing the handle. During a concurrent
/// subprocess launch, a transient duplicate can outlive the owner's close.
pub(crate) struct ProfileLock(fs::File);

impl ProfileLock {
    pub(crate) fn acquire(file: fs::File) -> io::Result<Self> {
        file.try_lock().map_err(io::Error::from)?;
        Ok(Self(file))
    }
}
impl Drop for ProfileLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub fn atomic(p: &Path, data: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let dir = p.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(data)?;
    file.as_file().sync_all()?;
    file.persist(p)?;
    Ok(())
}
pub fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
#[derive(Copy, Clone)]
pub struct Colors {
    pub light: bool,
    pub bg: Color32,
    pub pane: Color32,
    pub soft: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub line: Color32,
    pub accent: Color32,
}
impl Colors {
    pub fn apply(self, ctx: &egui::Context, reduce: bool) {
        let mut v = if self.light {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        v.panel_fill = self.pane;
        v.window_fill = self.pane;
        v.extreme_bg_color = self.bg;
        v.faint_bg_color = self.soft;
        v.widgets.noninteractive.fg_stroke.color = self.text;
        v.widgets.noninteractive.bg_stroke.color = self.line;
        v.widgets.inactive.weak_bg_fill = self.soft;
        v.widgets.inactive.fg_stroke.color = self.text;
        v.widgets.hovered.bg_stroke.color = self.accent;
        v.widgets.active.bg_stroke.color = self.accent;
        v.selection.bg_fill = self.accent.gamma_multiply(0.28);
        v.selection.stroke.color = self.accent;
        v.hyperlink_color = self.accent;
        ctx.set_visuals(v);
        ctx.style_mut(|s| {
            s.animation_time = if reduce { 0. } else { 0.09 };
            s.spacing.item_spacing = egui::vec2(6., 5.);
            s.spacing.button_padding = egui::vec2(8., 5.);
        });
    }
}
#[test]
fn validation() {
    assert!(Settings::parse("tabs=0").is_err());
    assert!(Settings::parse("size=nan").is_err());
    assert_eq!(Settings::parse("tabs=2").unwrap().tabs, 2);
}

// Per-language and per-directory rules come only from the user's own profile.
// In particular, opening a folder never loads a repository's scripts or keys.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct EditorRule {
    tabs: Option<usize>,
    use_spaces: Option<bool>,
    wrap: Option<bool>,
    relative: Option<bool>,
    ligatures: Option<bool>,
    minimap: Option<bool>,
    size: Option<f32>,
    line_height: Option<f32>,
    font: Option<String>,
}

impl EditorRule {
    fn valid(&self) -> bool {
        self.tabs.is_none_or(|v| (1..=16).contains(&v))
            && self.size.is_none_or(|v| (9.0..=48.0).contains(&v))
            && self.line_height.is_none_or(|v| (1.0..=2.5).contains(&v))
            && self.font.as_ref().is_none_or(|f| f.len() <= 256)
    }
    fn apply(&self, s: &mut Settings) {
        macro_rules! apply {
            ($($field:ident),+) => {
                $(if let Some(value)=&self.$field {s.$field=value.clone();})+
            };
        }
        apply!(
            tabs,
            use_spaces,
            wrap,
            relative,
            ligatures,
            minimap,
            size,
            line_height,
            font
        );
    }
}

type Rules = BTreeMap<String, EditorRule>;
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
struct Folder {
    #[serde(default)]
    language: Rules,
    #[serde(flatten)]
    options: EditorRule,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Layers {
    language: Rules,
    workspace: BTreeMap<std::path::PathBuf, Folder>,
}

impl Layers {
    fn parse(t: &mut toml::Table) -> Result<Self, String> {
        let mut layers = Self::default();
        if let Some(v) = t.remove("language") {
            layers.language = v.try_into().map_err(|e: toml::de::Error| e.to_string())?;
        }
        if let Some(v) = t.remove("workspace") {
            let folders: BTreeMap<String, Folder> =
                v.try_into().map_err(|e: toml::de::Error| e.to_string())?;
            if folders.len() > 256 {
                return Err("Use at most 256 folder profiles".into());
            }
            for (name, folder) in folders {
                let path = Path::new(&name);
                if !path.is_absolute()
                    || path
                        .components()
                        .any(|p| matches!(p, std::path::Component::ParentDir))
                {
                    return Err("Use absolute workspace paths without parent references".into());
                }
                if !folder.options.valid() || folder.language.values().any(|r| !r.valid()) {
                    return Err("Out of range workspace editor option".into());
                }
                if layers.workspace.insert(path.to_owned(), folder).is_some() {
                    return Err("Duplicate workspace path".into());
                }
            }
        }
        if layers.language.values().any(|r| !r.valid()) {
            return Err("Out of range language editor option".into());
        }
        Ok(layers)
    }
}

impl Settings {
    pub fn for_file(&self, path: Option<&Path>) -> std::borrow::Cow<'_, Self> {
        let mut settings = std::borrow::Cow::Borrowed(self);
        if let Some(path) = path
            && !(self.layers.language.is_empty() && self.layers.workspace.is_empty())
        {
            let language = editor_language::language_id(path);
            if let Some(rule) = self.layers.language.get(language) {
                rule.apply(settings.to_mut());
            }
            // Canonical Windows buffers use verbatim drive paths. User TOML
            // normally spells them with an ordinary drive prefix.
            #[cfg(windows)]
            let path = path
                .to_str()
                .and_then(|s| s.strip_prefix(r"\\?\"))
                .map(Path::new)
                .unwrap_or(path);
            if !self.layers.workspace.is_empty()
                && let Some(folder) = path
                    .parent()
                    .into_iter()
                    .flat_map(Path::ancestors)
                    .find_map(|p| self.layers.workspace.get(p))
            {
                folder.options.apply(settings.to_mut());
                if let Some(rule) = folder.language.get(language) {
                    rule.apply(settings.to_mut());
                }
            }
        }
        settings
    }
}

#[cfg(test)]
mod profiles {
    use super::*;
    #[test]
    fn language_and_nearest_workspace_are_isolated() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let nested = root.join("nested");
        let r = toml::Value::String(root.to_string_lossy().to_string());
        let n = toml::Value::String(nested.to_string_lossy().to_string());
        let source = format!(
            r#"tabs=3
[language.rust]
tabs=4
wrap=true
[workspace.{r}]
tabs=5
[workspace.{r}.language.rust]
tabs=6
[workspace.{n}]
use_spaces=false
"#
        );
        let cfg = Settings::parse(&source).unwrap();
        let root_rs = cfg.for_file(Some(&root.join("lib.rs")));
        assert_eq!(root_rs.tabs, 6);
        assert!(root_rs.wrap);
        let sub = cfg.for_file(Some(&nested.join("lib.rs")));
        assert_eq!(sub.tabs, 4);
        assert!(!sub.use_spaces);
        assert_eq!(cfg.for_file(Some(&root.join("test.py"))).tabs, 5);
        assert_eq!(cfg.for_file(None).tabs, 3);
        assert_eq!(cfg.for_file(Some(Path::new("other/lib.rs"))).tabs, 4);
        assert!(cfg.use_spaces);
    }
    #[test]
    fn no_privileged_or_invalid_overrides() {
        for raw in [
            "log_days=91",
            "[language.rust]\nlog_days=1",
            "[language.rust]\ntabs=0",
            "[language.rust]\nsize=nan",
            "[workspace.relative]\nwrap=true",
        ] {
            assert!(Settings::parse(raw).is_err(), "{raw}");
        }
    }
}

const MAX_PROFILE: u64 = 1024 * 1024;

fn read_profile(path: &Path) -> io::Result<String> {
    use std::io::Read;
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() > MAX_PROFILE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Choose a regular settings file up to 1 MiB",
        ));
    }
    let mut raw = String::new();
    fs::File::open(path)?
        .take(MAX_PROFILE + 1)
        .read_to_string(&mut raw)?;
    if raw.len() as u64 > MAX_PROFILE {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(raw)
}

fn write_new(path: &Path, raw: &str) -> io::Result<()> {
    use std::io::Write;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(raw.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist_noclobber(path).map_err(|e| e.error)?;
    Ok(())
}

pub fn export(profile: &Path, dest: &Path) -> Result<(), String> {
    let raw = read_profile(profile).map_err(|e| e.to_string())?;
    Settings::parse(&raw)?;
    write_new(dest, &raw)
        .map_err(|e| format!("Export failed. Choose a new filename in an existing folder. {e}"))
}

pub fn import(
    profile: &Path,
    from: &Path,
) -> Result<(Settings, Option<std::path::PathBuf>), String> {
    let raw = read_profile(from).map_err(|e| e.to_string())?;
    let settings = Settings::parse(&raw)?;
    let previous = match read_profile(profile) {
        Ok(s) if s == raw => return Ok((settings, None)),
        Ok(s) => Some(s),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.to_string()),
    };
    let backup = if let Some(old) = previous {
        use std::io::Write;
        let mut copy = tempfile::Builder::new()
            .prefix("settings-before-import-")
            .suffix(".toml")
            .tempfile_in(profile.parent().ok_or("Invalid profile location")?)
            .map_err(|e| e.to_string())?;
        copy.write_all(old.as_bytes())
            .and_then(|_| copy.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        let (_, path) = copy.keep().map_err(|e| e.error.to_string())?;
        if read_profile(profile).map_err(|e| e.to_string())? != old {
            return Err("Settings changed during import. Check the profile and try again.".into());
        }
        atomic(profile, raw.as_bytes()).map_err(|e| e.to_string())?;
        Some(path)
    } else {
        write_new(profile, &raw).map_err(|e| e.to_string())?;
        None
    };
    Ok((settings, backup))
}

#[test]
fn import_export_roundtrip_and_failure_paths() {
    let d = tempfile::tempdir().unwrap();
    let target = d.path().join("settings.toml");
    let fresh = d.path().join("export.toml");
    let input = d.path().join("import.toml");
    let original = "# retain this\nwrap=true\n";
    let new = "# project defaults\n[language.rust]\ntabs=3\n";
    fs::write(&target, original).unwrap();
    export(&target, &fresh).unwrap();
    assert_eq!(fs::read_to_string(&fresh).unwrap(), original);
    assert!(export(&target, &fresh).is_err());
    for bad in [
        "tabs = 0",
        "[language.rust]\nuse_spaces = 8",
        "log_days = 95",
        "[keys]\nSave = 'invalid-binding'",
    ] {
        fs::write(&input, bad).unwrap();
        assert!(import(&target, &input).is_err(), "{bad}");
        assert_eq!(fs::read_to_string(&target).unwrap(), original);
    }
    fs::write(&input, new).unwrap();
    let (cfg, path) = import(&target, &input).unwrap();
    assert_eq!(cfg.for_file(Some(Path::new("a.rs"))).tabs, 3);
    assert_eq!(fs::read_to_string(path.unwrap()).unwrap(), original);
    assert_eq!(fs::read_to_string(&target).unwrap(), new);
    assert!(import(&target, &input).unwrap().1.is_none());
}
