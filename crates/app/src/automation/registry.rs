//! Local SDK v1 packages. A scan reads metadata and checks the stored bytes.
//! It never instantiates a module. Only an explicit Apply may use selections.
use super::*;
use std::io::ErrorKind;

const HEADER: usize = 4096;
const COUNT: usize = 32;
const DIRECTORY: &str = "extensions-v1";

#[derive(Debug, Clone, Eq, PartialEq, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    manifest: Extension,
    digest: String,
    enabled: bool,
}

impl Entry {
    fn file(&self, dir: &Path) -> PathBuf {
        let key = blake3::hash(self.manifest.name.as_bytes());
        dir.join(format!("{key}.sge"))
    }
}

pub(super) fn validate(manifest: &Extension) -> Result<(), String> {
    if manifest.api != 1 || manifest.capabilities != ["selection"] {
        return Err("Only SDK v1 with the selection capability is allowed.".into());
    }
    if manifest.name.trim().is_empty()
        || manifest.name != manifest.name.trim()
        || manifest.name.len() > 96
        || manifest.description.len() > 512
        || manifest
            .name
            .chars()
            .chain(manifest.description.chars())
            .any(char::is_control)
    {
        return Err("Provide a name and a short single-line description.".into());
    }
    Ok(())
}

fn directory(home: &Path, create: bool) -> Result<PathBuf, String> {
    let dir = home.join(DIRECTORY);
    if !home.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err("Invalid profile directory.".into());
    }
    if create && !dir.try_exists().map_err(text)? {
        fs::create_dir(&dir).map_err(text)?;
    }
    match dir.symlink_metadata() {
        Ok(m) if m.is_dir() => Ok(dir),
        Err(e) if e.kind() == ErrorKind::NotFound && !create => Ok(dir),
        _ => Err("Expected a regular directory for installed extensions.".into()),
    }
}

fn package(file: &Path) -> Result<(Entry, Vec<u8>), String> {
    let info = file.symlink_metadata().map_err(text)?;
    if !info.is_file() || info.len() > (CAP + HEADER) as u64 {
        return Err("Invalid or oversized installed extension.".into());
    }
    let mut data = Vec::new();
    fs::File::open(file)
        .map_err(text)?
        .take((CAP + HEADER + 1) as u64)
        .read_to_end(&mut data)
        .map_err(text)?;
    let sep = data
        .iter()
        .take(HEADER)
        .position(|b| *b == b'\n')
        .ok_or("Invalid package header.")?;
    let entry: Entry = serde_json::from_slice(&data[..sep]).map_err(text)?;
    validate(&entry.manifest)?;
    let module = data.split_off(sep + 1);
    if entry.file(file.parent().ok_or("Invalid directory.")?) != file
        || module.len() > CAP
        || entry.digest != blake3::hash(&module).to_hex().as_str()
    {
        return Err("The installed extension is damaged or renamed.".into());
    }
    Ok((entry, module))
}

fn current(dir: &Path, expected: &Entry) -> Result<Vec<u8>, String> {
    let (actual, bytes) = package(&expected.file(dir))?;
    if actual != *expected {
        return Err("The installed copy changed. Refresh and review it.".into());
    }
    Ok(bytes)
}

pub(super) fn apply(
    home: &Path,
    expected: &Entry,
    input: &[String],
    stop: &AtomicBool,
) -> Result<Vec<String>, String> {
    if !expected.enabled {
        return Err("Extension disabled.".into());
    }
    let dir = directory(home, false)?;
    let output = wasm_transform(&current(&dir, expected)?, input, stop)?;
    // A different window may have revoked access during execution.
    current(&dir, expected)?;
    Ok(output)
}

#[derive(Default)]
struct Inventory {
    entries: Vec<Entry>,
    errors: Vec<String>,
}

fn list(home: &Path) -> Result<Inventory, String> {
    let dir = directory(home, false)?;
    let mut index = Inventory::default();
    if !dir.try_exists().map_err(text)? {
        return Ok(index);
    }
    for item in fs::read_dir(dir).map_err(text)?.take(COUNT + 3) {
        let path = item.map_err(text)?.path();
        if !path.extension().is_some_and(|x| x == "sge") {
            continue;
        }
        if index.entries.len() + index.errors.len() == COUNT {
            index
                .errors
                .push("Extension limit reached. Review your profile.".into());
            break;
        }
        match package(&path) {
            Ok((entry, _)) => index.entries.push(entry),
            Err(e) => index.errors.push(format!(
                "Skipped {}. {e}",
                path.file_name().unwrap_or_default().to_string_lossy()
            )),
        }
    }
    index
        .entries
        .sort_by(|a, b| a.manifest.name.cmp(&b.manifest.name));
    Ok(index)
}

pub(super) enum Action {
    Refresh,
    Install(Extension, Vec<u8>, Option<Entry>),
    Toggle(Entry),
    Remove(Entry),
    Apply(Entry),
}

fn modify(home: &Path, action: Action) -> Result<String, String> {
    let dir = directory(home, true)?;
    let path = dir.join("write.lock");
    let mut options = fs::OpenOptions::new();
    options.write(true);
    match path.symlink_metadata() {
        Ok(m) if m.is_file() => (),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            options.create_new(true);
        }
        _ => return Err("Invalid extension lock.".into()),
    }
    let _lock = config::ProfileLock::acquire(options.open(path).map_err(text)?).map_err(|e| {
        if e.kind() == ErrorKind::WouldBlock {
            "Another window is modifying installed extensions.".to_owned()
        } else {
            text(e)
        }
    })?;
    let (entry, bytes, new) = match action {
        Action::Remove(entry) => {
            current(&dir, &entry)?;
            fs::remove_file(entry.file(&dir)).map_err(text)?;
            return Ok(format!(
                "Removed {} from this profile.",
                entry.manifest.name
            ));
        }
        Action::Toggle(mut entry) => {
            let bytes = current(&dir, &entry)?;
            entry.enabled = !entry.enabled;
            (entry, bytes, false)
        }
        Action::Install(manifest, bytes, prior) => {
            validate(&manifest)?;
            if bytes.len() > CAP {
                return Err("Module too large.".into());
            }
            wasm_transform(&bytes, &[], &AtomicBool::new(false))?;
            if let Some(ref old) = prior {
                if old.manifest.name != manifest.name {
                    return Err("Name mismatch.".into());
                }
                current(&dir, old)?;
            } else {
                let inventory = list(home)?;
                if inventory.entries.len() + inventory.errors.len() >= COUNT {
                    return Err("Up to 32 extensions can be installed.".into());
                }
            }
            let digest = blake3::hash(&bytes).to_hex().to_string();
            (
                Entry {
                    manifest,
                    digest,
                    enabled: false,
                },
                bytes,
                prior.is_none(),
            )
        }
        _ => return Err("Expected an extension change.".into()),
    };
    let dest = entry.file(&dir);
    let mut encoded = serde_json::to_vec(&entry).map_err(text)?;
    if encoded.len() >= HEADER {
        return Err("Extension metadata too large.".into());
    }
    encoded.push(b'\n');
    encoded.extend_from_slice(&bytes);
    if new {
        let mut tmp = tempfile::NamedTempFile::new_in(&dir).map_err(text)?;
        tmp.write_all(&encoded).map_err(text)?;
        tmp.as_file().sync_all().map_err(text)?;
        tmp.persist_noclobber(&dest).map_err(text)?;
    } else {
        config::atomic(&dest, &encoded).map_err(text)?;
    }
    Ok(format!(
        "{} is {}.",
        entry.manifest.name,
        if entry.enabled {
            "enabled"
        } else {
            "installed and disabled"
        }
    ))
}

#[derive(Default)]
pub(super) struct Library {
    inventory: Inventory,
    commands: Vec<String>,
    scanned: bool,
    busy: bool,
    confirm: Option<(Entry, bool)>,
}
impl Library {
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        loaded: Option<&Extension>,
        module: &[u8],
    ) -> Option<Action> {
        let mut op = None;
        ui.horizontal_wrapped(|ui| {
            ui.strong("Installed in this profile");
            if self.busy {
                ui.label("Reading packages…");
            } else if ui.button("Refresh").clicked() || !self.scanned {
                op = Some(Action::Refresh);
            }
        });
        if self.busy || !self.scanned {
            return op;
        }
        let existing = loaded.and_then(|m| {
            self.inventory
                .entries
                .iter()
                .find(|e| e.manifest.name == m.name)
        });
        if let Some(m) = loaded {
            ui.horizontal_wrapped(|ui| {
                if let Some(e) = existing {
                    if ui.button("Update installed copy").clicked() {
                        self.confirm = Some((e.clone(), true));
                    }
                } else if ui.button("Install").clicked() {
                    op = Some(Action::Install(m.clone(), module.to_vec(), None));
                }
                ui.weak("Installs the reviewed copy disabled. Source files stay unchanged.");
            });
        }
        if self.inventory.entries.is_empty() && self.inventory.errors.is_empty() {
            ui.weak("No installed extensions.");
        }
        for err in &self.inventory.errors {
            ui.colored_label(ui.visuals().warn_fg_color, err);
        }
        for e in &self.inventory.entries {
            ui.push_id(&e.manifest.name, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(&e.manifest.name)
                        .on_hover_text(&e.manifest.description);
                    ui.monospace(&e.digest[..10]).on_hover_text(&e.digest);
                    ui.weak("Selection only");
                    if ui
                        .button(if e.enabled { "Disable" } else { "Enable" })
                        .clicked()
                    {
                        op = Some(Action::Toggle(e.clone()));
                    }
                    if ui
                        .add_enabled(e.enabled, egui::Button::new("Run installed"))
                        .clicked()
                    {
                        op = Some(Action::Apply(e.clone()));
                    }
                    if ui.button("Remove").clicked() {
                        self.confirm = Some((e.clone(), false));
                    }
                });
            });
        }
        if let Some((entry, update)) = self.confirm.clone() {
            ui.horizontal_wrapped(|ui| {
                ui.label(if update {
                    format!("Replace {} and revoke its grant?", entry.manifest.name)
                } else {
                    format!("Remove {} from this profile?", entry.manifest.name)
                });
                if ui.button("Confirm").clicked() {
                    if update {
                        if let Some(m) = loaded.filter(|m| m.name == entry.manifest.name) {
                            op = Some(Action::Install(m.clone(), module.to_vec(), Some(entry)));
                        }
                    } else {
                        op = Some(Action::Remove(entry));
                    }
                    self.confirm = None;
                }
                if ui.button("Cancel").clicked() {
                    self.confirm = None;
                }
            });
        }
        op
    }
    pub(super) fn clear_confirmation(&mut self) {
        self.confirm = None;
    }
}
impl App {
    pub(crate) fn ensure_extensions(&mut self) {
        if !self.automation.installed.scanned {
            self.registry_action(Action::Refresh);
        }
    }
    pub(crate) fn run_installed(&mut self, name: &str) {
        let library = &self.automation.installed;
        if library.busy {
            self.notice("Extension changes pending. Try again once they finish.");
            return;
        }
        if let Some(e) = library
            .inventory
            .entries
            .iter()
            .find(|e| e.enabled && e.manifest.name == name)
        {
            self.registry_action(Action::Apply(e.clone()));
        } else {
            self.notice("Extension unavailable. Review and enable it in Automation.");
        }
    }
    pub(super) fn registry_action(&mut self, action: Action) {
        if let Action::Apply(entry) = action {
            self.transform(Transform::Installed(entry));
            return;
        }
        let writing = !matches!(action, Action::Refresh);
        self.automation.installed.confirm = None;
        let queued = self.job(writing, move || {
            let home = brand::home();
            let result = writing.then(|| modify(&home, action));
            let inventory = list(&home);
            Box::new(move |app| {
                let a = &mut app.automation;
                a.installed.busy = false;
                if let Some(result) = result {
                    a.log = result.unwrap_or_else(|e| format!("Extension change failed. {e}"));
                }
                a.installed.inventory = inventory.unwrap_or_else(|e| Inventory {
                    entries: vec![],
                    errors: vec![e],
                });
                a.installed.commands = a
                    .installed
                    .inventory
                    .entries
                    .iter()
                    .filter(|e| e.enabled)
                    .map(|e| format!("Extension / {}", e.manifest.name))
                    .collect();
            })
        });
        self.automation.installed.busy = queued;
        self.automation.installed.scanned = queued;
    }
}
impl Automation {
    pub(crate) fn commands(&self) -> impl Iterator<Item = (&str, &str)> {
        crate::commands::COMMANDS
            .iter()
            .copied()
            .chain(self.installed.commands.iter().map(|s| (s.as_str(), "")))
            .chain(
                self.profile
                    .commands
                    .iter()
                    .map(|(name, key)| (name.as_str(), key.as_str())),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> (Extension, Vec<u8>) {
        load_extension(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions/upper"))
            .unwrap()
    }
    fn one(home: &Path) -> Entry {
        let mut index = list(home).unwrap();
        assert!(index.errors.is_empty());
        assert_eq!(index.entries.len(), 1);
        index.entries.pop().unwrap()
    }
    #[test]
    fn releases_writer_even_if_a_handle_was_duplicated() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let owner = file.reopen().unwrap();
        let _duplicate = owner.try_clone().unwrap();
        let guard = config::ProfileLock::acquire(owner).unwrap();
        let independent = file.reopen().unwrap();
        assert!(independent.try_lock().is_err());
        drop(guard);
        independent.try_lock().unwrap();
    }
    #[test]
    fn install_review_update_revoke_and_remove() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let (ext, bytes) = sample();
        let input = ["aβ".to_owned()];
        let stop = AtomicBool::new(false);
        assert!(list(home).unwrap().entries.is_empty());
        assert!(!home.join(DIRECTORY).exists());
        modify(home, Action::Install(ext.clone(), bytes.clone(), None)).unwrap();
        let disabled = one(home);
        assert!(!disabled.enabled);
        assert!(apply(home, &disabled, &input, &stop).is_err());
        assert!(modify(home, Action::Install(ext.clone(), bytes, None)).is_err());
        modify(home, Action::Toggle(disabled.clone())).unwrap();
        let enabled = one(home);
        assert!(modify(home, Action::Remove(disabled)).is_err());
        assert_eq!(apply(home, &enabled, &input, &stop).unwrap(), ["Aβ"]);
        let next = wat::parse_str(
            r#"(module(func(export "map_scalar")(param i32)(result i32)local.get 0))"#,
        )
        .unwrap();
        modify(home, Action::Install(ext, next, Some(enabled.clone()))).unwrap();
        assert!(apply(home, &enabled, &input, &stop).is_err());
        let updated = one(home);
        assert_ne!(updated.digest, enabled.digest);
        assert!(!updated.enabled);
        modify(home, Action::Toggle(updated)).unwrap();
        assert_eq!(apply(home, &one(home), &input, &stop).unwrap(), input);
        modify(home, Action::Toggle(one(home))).unwrap();
        assert!(!one(home).enabled);
        modify(home, Action::Remove(one(home))).unwrap();
        assert!(list(home).unwrap().entries.is_empty());
    }

    #[test]
    fn bad_package_isolated_and_stale_grant_denied() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let (mut ext, bytes) = sample();
        ext.capabilities.push("network".into());
        assert!(modify(home, Action::Install(ext.clone(), bytes.clone(), None)).is_err());
        ext.capabilities.pop();
        modify(home, Action::Install(ext.clone(), bytes.clone(), None)).unwrap();
        let old = one(home);
        modify(home, Action::Toggle(old)).unwrap();
        let grant = one(home);
        let file = grant.file(&home.join(DIRECTORY));
        let mut broken = fs::read(&file).unwrap();
        *broken.last_mut().unwrap() ^= 1;
        fs::write(file, broken).unwrap();
        assert!(apply(home, &grant, &[], &AtomicBool::new(false)).is_err());
        ext.name = "../another".into();
        modify(home, Action::Install(ext, bytes, None)).unwrap();
        assert!(!home.join("another").exists());
        let inventory = list(home).unwrap();
        assert_eq!(inventory.entries.len(), 1);
        assert_eq!(inventory.errors.len(), 1);
    }
    #[cfg(unix)]
    #[test]
    fn refuses_linked_install_location() {
        let tmp = tempfile::tempdir().unwrap();
        let external = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(external.path(), tmp.path().join(DIRECTORY)).unwrap();
        let (ext, bytes) = sample();
        assert!(modify(tmp.path(), Action::Install(ext, bytes, None)).is_err());
        assert_eq!(external.path().read_dir().unwrap().count(), 0);
    }
}
