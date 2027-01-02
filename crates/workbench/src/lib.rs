//! Project-scoped native tool panels. All child processes require a trusted root.
mod git;
mod packs;
mod preview;
mod process;
mod tasks;
mod terminal;
use std::path::{Path, PathBuf};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Panel {
    Terminal,
    Git,
    Tasks,
    Packs,
}

#[derive(Default)]
pub struct Workbench {
    root: PathBuf,
    trusted: bool,
    terminals: terminal::Terminals,
    git: git::Git,
    tools: tasks::Tools,
}

impl Workbench {
    pub fn terminal_focused(&self, ctx: &egui::Context) -> bool {
        self.terminals.focused(ctx)
    }
    /// Selected unmerged path, only while displaying its three Git index stages.
    pub fn merge_path(&self) -> Option<PathBuf> {
        self.git.merge_path()
    }
    pub fn sync(&mut self, root: &Path, trusted: bool) {
        if self.root != root || self.trusted != trusted {
            *self = Self {
                root: root.to_owned(),
                trusted,
                ..Default::default()
            };
        }
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        panel: Panel,
        root: &Path,
        trusted: bool,
    ) -> Option<PathBuf> {
        self.sync(root, trusted);
        if !trusted || root.as_os_str().is_empty() {
            ui.weak("Open and trust this workspace to use command-line tools.");
            return None;
        }
        if panel != Panel::Git {
            self.tools.inspect(ui.ctx(), root, false);
        }
        match panel {
            Panel::Terminal => self.terminals.show(
                ui,
                root,
                self.tools
                    .catalog
                    .as_ref()
                    .map(|c| &c.profiles)
                    .unwrap_or(&Default::default()),
            ),
            Panel::Git => self.git.show(ui, root),
            Panel::Tasks | Panel::Packs => self.tools.show(ui, root, panel == Panel::Packs),
        }
    }
}
