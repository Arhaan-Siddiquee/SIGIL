//! Explicit, independently cancellable checks. Opening this window reads
//! only the local publisher configuration. Imports cannot change the pin.
use crate::{
    App,
    brand::{VERSION, home},
    commands,
};
use editor_updates::{Feed, Offer};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Default)]
pub(crate) struct Updates {
    pub open: bool,
    busy: Option<Arc<AtomicBool>>,
    feed: Option<Feed>,
    checked: Option<Offer>,
    staged: Option<PathBuf>,
    message: String,
    #[cfg(target_os = "linux")]
    image: Option<PathBuf>,
    #[cfg(target_os = "linux")]
    confirm: Option<bool>,
}

enum Action {
    Inspect,
    Edit,
    Check(Feed),
    Stage(Offer),
    Reveal(PathBuf),
    #[cfg(target_os = "linux")]
    Replace(Option<Offer>),
}
enum Reply {
    Profile {
        feed: Result<Feed, String>,
        #[cfg(target_os = "linux")]
        image: Option<PathBuf>,
    },
    Edit(PathBuf),
    Checked(Offer),
    Staged(PathBuf),
    Message(String),
}

pub(crate) fn cli() -> Option<Result<(), String>> {
    let mut args = std::env::args_os().skip(1);
    let first = args.next()?;
    if first != "--check-update" && first != "--stage-update" {
        return None;
    }
    Some((|| {
        if args.next().is_some() {
            return Err("Use one update operation at a time".into());
        }
        let stop = AtomicBool::new(false);
        let offer = editor_updates::check(&home(), VERSION, &stop)?;
        println!(
            "Verified {} ({} bytes) SHA-256 {}",
            offer.file(),
            offer.bytes(),
            offer.sha256()
        );
        if first == "--stage-update" {
            let dest = offer.stage(&home(), &stop)?;
            println!("Verified package at {}", dest.display());
        }
        Ok(())
    })())
}

fn perform(action: Action, stop: &AtomicBool) -> Result<Reply, String> {
    let dir = home();
    match action {
        Action::Inspect => Ok(Reply::Profile {
            feed: Feed::read(&dir),
            #[cfg(target_os = "linux")]
            image: editor_updates::appimage::running(),
        }),
        Action::Edit => {
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let path = dir.join("updates.toml");
            match fs::File::create_new(&path) {
                Ok(mut f)=>f.write_all(b"# Obtain a trusted publisher key independently. Checks are manual.\n# Set source to a local folder, github:stable or github:vVERSION.\npublic_key = \"\"\nsource = \"\"\npreviews = false\n").and_then(|_|f.sync_all()).map_err(|e|e.to_string())?,
                Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists && path.symlink_metadata().is_ok_and(|m| m.is_file())=>(),
                Err(e)=>return Err(e.to_string()),
            }
            Ok(Reply::Edit(path))
        }
        Action::Check(feed) => feed.check(&dir, VERSION, stop).map(Reply::Checked),
        Action::Stage(offer) => offer.stage(&dir, stop).map(Reply::Staged),
        Action::Reveal(file) => {
            commands::reveal(file).map(|_| Reply::Message("Opened the package folder".into()))
        }
        #[cfg(target_os = "linux")]
        Action::Replace(offer) => {
            if let Some(offer) = offer {
                editor_updates::appimage::install(&dir, &offer, stop)?;
            } else {
                editor_updates::appimage::rollback(&dir, stop)?;
            }
            Ok(Reply::Message(
                "AppImage replaced. Save your work, quit and reopen the same file.".into(),
            ))
        }
    }
}

impl Updates {
    pub fn cancel(&self) {
        if let Some(stop) = &self.busy {
            stop.store(true, Ordering::Release);
        }
    }
}

impl App {
    pub fn show_updates(&mut self) {
        self.updates.open = true;
        if self.updates.busy.is_none() {
            self.update_job(Action::Inspect);
        }
    }
    fn update_job(&mut self, action: Action) {
        if matches!(action, Action::Inspect | Action::Check(_)) {
            self.updates.checked = None;
            self.updates.staged = None;
        }
        if matches!(action, Action::Inspect) {
            self.updates.feed = None;
        }
        #[cfg(target_os = "linux")]
        {
            self.updates.confirm = None;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.updates.busy = Some(stop.clone());
        self.updates.message.clear();
        if !self.job(false, move || {
            let reply = perform(action, &stop);
            Box::new(move |app| {
                let panel = &mut app.updates;
                panel.busy = None;
                match reply {
                    Err(err) => panel.message = err,
                    Ok(Reply::Profile {
                        feed,
                        #[cfg(target_os = "linux")]
                        image,
                    }) => {
                        #[cfg(target_os = "linux")]
                        {
                            panel.image = image;
                        }
                        match feed {
                            Ok(feed) => panel.feed = Some(feed),
                            Err(err) => panel.message = format!("Checks disabled · {err}"),
                        }
                    }
                    Ok(Reply::Checked(offer)) => panel.checked = Some(offer),
                    Ok(Reply::Staged(file)) => panel.staged = Some(file),
                    Ok(Reply::Edit(path)) => {
                        panel.open = false;
                        app.open(path, None, false, false);
                    }
                    Ok(Reply::Message(msg)) => panel.message = msg,
                }
            })
        }) {
            self.updates.busy = None;
        }
    }
    pub fn updates_view(&mut self, ctx: &egui::Context) {
        let mut open = true;
        let mut action = None;
        let panel = &mut self.updates;
        let window = egui::Window::new("Updates")
            .open(&mut open)
            .collapsible(false)
            .default_width(536.)
            .default_height(425.)
            .vscroll(true);
        window.show(ctx, |ui| {
            ui.strong(format!("{}  /  {VERSION}",crate::brand::NAME));
            ui.label("Checks run only on request. Pin a publisher key you obtained independently in your local updates.toml.");
            if panel.busy.is_some() {
                ui.horizontal(|ui|{
                    ui.spinner();
                    ui.label("Processing update…");
                    if ui.button("Cancel").clicked(){panel.cancel();}
                });
                return;
            }
            ui.horizontal_wrapped(|ui|{
                if ui.button("Edit updates.toml").clicked(){action=Some(Action::Edit);}
                if ui.button("Reload profile").clicked(){action=Some(Action::Inspect);}
            });
            if let Some(feed)=&panel.feed{
                ui.separator();
                ui.monospace(feed.source());
                ui.weak(if feed.previews(){"Previews permitted on explicit sources"}else{"Stable releases only"});
                ui.weak("Publisher key · Ed25519");
                ui.add(egui::Label::new(egui::RichText::new(feed.public_key()).monospace()).wrap().selectable(true));
                if feed.source().starts_with("github:") {ui.weak("Check contacts GitHub over HTTPS. It sends no source files.");}
                if ui.button("Check now").clicked(){action=Some(Action::Check(feed.clone()));}
            }
            if let Some(o)=&panel.checked{
                ui.separator();
                ui.strong(if o.newer(){format!("Version {} available",o.version())}else{"Already on this version".into()});
                ui.label(format!("{}  ·  {:.1} MiB",o.file(),o.bytes() as f64/(1024.*1024.)));
                ui.weak("Package checksum · SHA-256");
                ui.add(egui::Label::new(egui::RichText::new(o.sha256()).monospace()).wrap().selectable(true));
                if let Some(path)=&panel.staged{
                    ui.label(format!("Verified at {}",path.display()));
                    if ui.button("Reveal package").clicked(){action=Some(Action::Reveal(path.clone()));}
                }else if ui.button(if o.network(){"Download and verify"}else{"Copy and verify"}).clicked(){
                    action=Some(Action::Stage(o.clone()));
                }
            }
            #[cfg(target_os="linux")]
            if let Some(image)=&panel.image{
                ui.separator();
                ui.label(format!("Running from {}",image.display()));
                if let Some(install)=panel.confirm{
                    ui.label(if install {"Replace this AppImage and retain a backup in your profile?"}else{"Restore the previous image from your local backup? This can restore an older version with known issues."});
                    ui.horizontal(|ui|{
                        if ui.button("Confirm replacement").clicked(){
                            action=Some(Action::Replace(if install{panel.checked.clone()}else{None}));
                        }
                        if ui.button("Keep current version").clicked(){panel.confirm=None;}
                    });
                }else{
                    if panel.checked.as_ref().is_some_and(Offer::newer) && panel.staged.is_some()
                        && ui.button("Replace running AppImage…").clicked() {panel.confirm=Some(true);}
                    if ui.button("Roll back AppImage…").clicked(){panel.confirm=Some(false);}
                }
            }
            if !panel.message.is_empty(){ui.separator();ui.label(&panel.message);}
        });
        if !open {
            panel.cancel();
            panel.open = false;
        } else if let Some(action) = action {
            self.update_job(action);
        }
    }
}
