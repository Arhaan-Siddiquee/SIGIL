use crate::brand::home;
use egui::Color32;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, path::Path};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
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
    pub keys: BTreeMap<String, String>,
    pub mode: String,
    pub leader: char,
    pub mappings: BTreeMap<String, String>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "Graphite".into(),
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
        let raw = fs::read_to_string(p).map_err(|e| e.to_string())?;
        Self::parse(&raw)
    }
    fn parse(raw: &str) -> Result<Self, String> {
        let mut t = raw.parse::<toml::Table>().map_err(|e| e.to_string())?;
        if let Some(platform) = t
            .get("platform")
            .and_then(|v| v.get(std::env::consts::OS))
            .and_then(|v| v.as_table())
            .cloned()
        {
            t.extend(platform);
        }
        let s: Self = t.try_into().map_err(|e: toml::de::Error| e.to_string())?;
        if !(9.0..=48.).contains(&s.size)
            || !(1.0..=2.5).contains(&s.line_height)
            || !(1..=16).contains(&s.tabs)
            || !(1..=1024).contains(&s.large_mib)
            || Color32::from_hex(&s.accent).is_err()
            || !["Graphite", "Paper", "Contrast"].contains(&s.theme.as_str())
            || !["Standard", "Vim", "Select"].contains(&s.mode.as_str())
        {
            return Err("Check theme, mode, accent, font size, tab or file limits".into());
        }
        Ok(s)
    }
    pub fn save(&self) -> Result<(), String> {
        let p = home().join("settings.toml");
        let raw = match fs::read_to_string(&p) {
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
        let light = self.theme == "Paper";
        let high = self.theme == "Contrast";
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
