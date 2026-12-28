//! Explicit, single-directory browsing. The editable path prompt always remains
//! available, including for symlinks, unlisted entries and other drives.
use super::*;
use egui::{Button, Key, Modal, Modifiers, ScrollArea, TextEdit};
use std::{fs, io};

const LIMIT: usize = 4096;

struct Item {
    path: PathBuf,
    label: String,
    lower: String,
    folder: bool,
}

#[derive(Default)]
struct Page {
    items: Vec<Item>,
    omitted: usize,
    truncated: bool,
}

fn scan(dir: &Path, folders: bool, cancel: &AtomicBool) -> io::Result<Page> {
    let mut page = Page::default();
    for (i, entry) in fs::read_dir(dir)?.enumerate() {
        if cancel.load(Ordering::Acquire) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if i == LIMIT {
            page.truncated = true;
            break;
        }
        let Ok((entry, kind)) = entry.and_then(|e| Ok((e.path(), e.file_type()?))) else {
            page.omitted += 1;
            continue;
        };
        if !kind.is_file() && !kind.is_dir() {
            page.omitted += 1;
            continue;
        }
        if folders && !kind.is_dir() {
            continue;
        }
        let name = entry.file_name().unwrap_or_default().to_string_lossy();
        let lower = name.to_lowercase();
        // Avoid drawing newlines or control characters as additional rows.
        let label = name
            .chars()
            .map(|c| if c.is_control() { '�' } else { c })
            .collect();
        page.items.push(Item {
            path: entry,
            label,
            lower,
            folder: kind.is_dir(),
        });
    }
    page.items.sort_unstable_by(|a, b| {
        b.folder
            .cmp(&a.folder)
            .then(a.lower.cmp(&b.lower))
            .then(a.path.cmp(&b.path))
    });
    Ok(page)
}
#[derive(Default)]
pub(crate) struct Browser {
    dir: PathBuf,
    filter: String,
    selected: usize,
    hidden: bool,
    home: Option<PathBuf>,
    fresh: bool,
    cancel: Arc<AtomicBool>,
    page: Option<Result<Page, String>>,
}
impl Drop for Browser {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
enum Action {
    Visit(PathBuf),
    Pick(PathBuf),
    Back,
}
impl App {
    pub(crate) fn browse(&mut self, dir: PathBuf) {
        let mut browser = Browser::default();
        browser.hidden = self.modal.browser.as_ref().is_some_and(|b| b.hidden);
        browser.dir = dir.clone();
        browser.fresh = true;
        let cancel = browser.cancel.clone();
        let folders = self.modal.kind == "Open folder";
        if !self.job(false, move || {
            let home = dirs::home_dir();
            let result = (|| -> io::Result<_> {
                let dir = if dir.as_os_str().is_empty() {
                    std::env::current_dir()?
                } else {
                    dir
                };
                let path = fs::canonicalize(dir)?;
                let page = scan(&path, folders, &cancel)?;
                Ok((path, page))
            })()
            .map_err(|e| e.to_string());
            Box::new(move |app| {
                let Some(b) = app
                    .modal
                    .browser
                    .as_mut()
                    .filter(|b| Arc::ptr_eq(&b.cancel, &cancel))
                else {
                    return;
                };
                b.home = home;
                b.page = Some(result.map(|(dir, page)| {
                    b.dir = dir;
                    page
                }));
            })
        }) {
            browser.page = Some(Err("Queue is busy. Choose Refresh to retry.".into()));
        }
        self.modal.browser = Some(browser);
    }

    pub(crate) fn browser_view(&mut self, ctx: &Context) {
        let Some(b) = self.modal.browser.as_mut() else {
            return;
        };
        let kind = &self.modal.kind;
        let save = kind == "Save as";
        let folders = kind == "Open folder";
        let mut action = None;
        let escape = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let here = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        let enter = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        // egui also matches Alt+Up against bare Up. Consume the chord first.
        let parent = ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowUp));
        let up = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp));
        let down = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown));
        Modal::new("file-browser".into()).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 72.).clamp(262., 635.));
            ui.horizontal_wrapped(|ui| {
                ui.heading(kind);
                if ui
                    .button("Enter path")
                    .on_hover_text("Return to path entry  ·  Esc")
                    .clicked()
                {
                    action = Some(Action::Back);
                }
            });
            ui.horizontal_wrapped(|ui| {
                let path = b.dir.parent();
                if (ui
                    .add_enabled(path.is_some(), Button::new("Parent"))
                    .on_hover_text("Alt+Up")
                    .clicked()
                    || parent)
                    && let Some(p) = path
                {
                    action = Some(Action::Visit(p.to_owned()));
                }
                if let Some(home) = &b.home
                    && ui.button("Home").clicked()
                {
                    action = Some(Action::Visit(home.clone()));
                }
                if ui.button("Refresh").clicked() {
                    action = Some(Action::Visit(b.dir.clone()));
                }
                if ui.checkbox(&mut b.hidden, "Dotfiles").changed() {
                    b.selected = 0;
                }
            });
            ui.add(egui::Label::new(b.dir.to_string_lossy()).truncate())
                .on_hover_text(b.dir.to_string_lossy());
            let filter = ui.add(
                TextEdit::singleline(&mut b.filter)
                    .hint_text("Filter by name")
                    .desired_width(f32::INFINITY),
            );
            if b.fresh {
                filter.request_focus();
                b.fresh = false;
            }
            if filter.changed() {
                b.selected = 0;
            }
            let page = match &b.page {
                Some(Ok(p)) => p,
                Some(Err(e)) => {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                    return;
                }
                None => {
                    ui.label("Reading folder…");
                    return;
                }
            };
            let needle = b.filter.to_lowercase();
            let items: Vec<_> = page
                .items
                .iter()
                .filter(|v| {
                    (b.hidden || needle.starts_with('.') || !v.label.starts_with('.'))
                        && v.lower.contains(&needle)
                })
                .collect();
            if up {
                b.selected = b.selected.saturating_sub(1);
            }
            if down {
                b.selected += 1;
            }
            b.selected = b.selected.min(items.len().saturating_sub(1));
            if items.is_empty() {
                ui.weak("No matching items.");
            }
            let height = (ctx.content_rect().height() * 0.44).min(355.);
            let mut scroll = ScrollArea::vertical().id_salt(&b.dir).max_height(height);
            if up || down || filter.changed() {
                let y = b.selected as f32 * (23. + ui.spacing().item_spacing.y);
                scroll = scroll.vertical_scroll_offset((y - height * 0.5).max(0.));
            }
            let mut chosen = enter.then_some(b.selected);
            scroll.show_rows(ui, 23., items.len(), |ui, range| {
                for i in range {
                    let item = items[i];
                    let selected = b.selected == i;
                    let name = if item.folder {
                        format!("{}/", item.label)
                    } else {
                        item.label.clone()
                    };
                    let row = ui
                        .add_sized(
                            [ui.available_width(), 23.],
                            Button::selectable(selected, name).truncate(),
                        )
                        .on_hover_text(item.path.to_string_lossy());
                    if row.clicked() {
                        chosen = Some(i);
                    }
                }
            });
            if let Some(item) = chosen.and_then(|index| items.get(index)) {
                action = Some(if item.folder {
                    Action::Visit(item.path.clone())
                } else {
                    Action::Pick(item.path.clone())
                });
            }
            if page.truncated {
                ui.weak("Showing the first 4096 entries. Enter a path for other items.");
            }
            if page.omitted > 0 {
                ui.weak(format!(
                    "{} linked, special or inaccessible entries skipped.",
                    page.omitted
                ));
            }
            if (folders || save)
                && (ui
                    .button(if save {
                        "Use this directory"
                    } else {
                        "Open this folder"
                    })
                    .on_hover_text("Ctrl+Enter or Command+Enter")
                    .clicked()
                    || here)
            {
                action = Some(Action::Pick(b.dir.clone()));
            }
        });
        if escape {
            action = Some(Action::Back);
        }
        match action {
            Some(Action::Back) => {
                self.modal.browser = None;
                self.modal.fresh = true;
            }
            Some(Action::Visit(dir)) => self.browse(dir),
            Some(Action::Pick(path)) if save => {
                if let Some(s) = path.to_str() {
                    self.modal.input = s.to_owned();
                    if path == b.dir && !self.modal.input.ends_with(std::path::MAIN_SEPARATOR) {
                        self.modal.input.push(std::path::MAIN_SEPARATOR);
                    }
                    self.modal.browser = None;
                    self.modal.fresh = true;
                } else {
                    self.notice("The selected name cannot be represented as UTF-8.");
                }
            }
            Some(Action::Pick(path)) => {
                self.modal = Default::default();
                self.open(path, None, false, false);
            }
            None => (),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browsing_is_shallow_ordered_and_cancellable() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        fs::create_dir(dir.join("zoo")).unwrap();
        for name in ["zoo/inner", ".dot", "alpha", "Beta"] {
            fs::write(dir.join(name), "").unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink("zoo", dir.join("link")).unwrap();
        let flag = AtomicBool::new(false);
        let result = scan(dir, false, &flag).unwrap();
        assert_eq!(
            result
                .items
                .iter()
                .map(|x| x.label.as_str())
                .collect::<Vec<_>>(),
            ["zoo", ".dot", "alpha", "Beta"]
        );
        assert_eq!(scan(dir, true, &flag).unwrap().items.len(), 1);
        flag.store(true, Ordering::Release);
        assert!(scan(dir, false, &flag).is_err());
    }
}
