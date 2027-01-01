//! Portable AppImage replacement. The original remains launchable until the
//! final same-directory rename. Backups are indexed by the new image digest.
use super::*;
use std::os::unix::fs::{MetadataExt, PermissionsExt};

fn portable(path: &Path) -> Result<File> {
    if !path.is_absolute() || path.extension().is_none_or(|x| x != "AppImage") {
        return Err("Expected an absolute AppImage path".into());
    }
    let mut file = regular(path, MAX_SIZE)?;
    let metadata = file.metadata().map_err(text)?;
    let mut header = [0; 11];
    file.read_exact(&mut header).map_err(text)?;
    if &header[..4] != b"\x7fELF"
        || &header[8..11] != b"AI\x02"
        || metadata.nlink() != 1
        || metadata.mode() & 0o7000 != 0
    {
        return Err("Expected a single regular Type 2 AppImage".into());
    }
    Ok(file)
}

fn directory(home: &Path) -> Result<PathBuf> {
    let dir = home.join("rollback");
    fs::create_dir_all(&dir).map_err(text)?;
    if !dir.is_absolute() || !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err("Expected a real rollback directory in the profile".into());
    }
    Ok(dir)
}

fn sync(dir: &Path) -> Result<()> {
    File::open(dir).and_then(|f| f.sync_all()).map_err(text)
}

fn backup(dir: &Path, path: &Path, current: &str, next: &str, stop: &AtomicBool) -> Result<()> {
    let saved = dir.join(format!("{current}.AppImage"));
    if !saved.try_exists().map_err(text)? {
        let mut tmp = NamedTempFile::new_in(dir).map_err(text)?;
        let (_, hash) = copy(&mut regular(path, MAX_SIZE)?, &mut tmp, stop)?;
        if hash != current {
            return Err("Original AppImage changed during backup".into());
        }
        tmp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o700))
            .map_err(text)?;
        tmp.as_file().sync_all().map_err(text)?;
        tmp.persist_noclobber(&saved).map_err(text)?;
    }
    if identity(&saved, stop)?.1 != current {
        return Err("Existing rollback file was modified".into());
    }
    let mut receipt = NamedTempFile::new_in(dir).map_err(text)?;
    receipt.write_all(current.as_bytes()).map_err(text)?;
    receipt.as_file().sync_all().map_err(text)?;
    receipt
        .persist(dir.join(format!("{next}.previous")))
        .map_err(text)?;
    sync(dir)
}

fn swap(home: &Path, path: &Path, update: Option<&Offer>, stop: &AtomicBool) -> Result<()> {
    let lock = portable(path)?;
    lock.try_lock()
        .map_err(|_| "Another installation is active")?;
    let parent = path.parent().ok_or("Missing AppImage folder")?;
    let dir = directory(home)?;
    let current = identity(path, stop)?.1;
    let (candidate, hash) = if let Some(offer) = update {
        offer.validate(home)?;
        if !offer.newer {
            return Err("The current version is already installed".into());
        }
        let file = home.join("downloads").join(&offer.file);
        offer.matches(&file, stop)?;
        (file, offer.sha256.clone())
    } else {
        let receipt = dir.join(format!("{current}.previous"));
        let hash = String::from_utf8(
            read(&receipt, 64).map_err(|_| "No rollback recorded for this AppImage")?,
        )
        .map_err(text)?;
        decode::<32>(hash.as_bytes())?;
        (dir.join(format!("{hash}.AppImage")), hash)
    };
    if hash == current {
        return Err("Already running this AppImage".into());
    }
    let mut tmp = NamedTempFile::new_in(parent).map_err(text)?;
    let (_, digest) = copy(&mut regular(&candidate, MAX_SIZE)?, &mut tmp, stop)?;
    if digest != hash {
        return Err("Replacement changed. Keeping the installed AppImage.".into());
    }
    portable(&candidate)?;
    let metadata = lock.metadata().map_err(text)?;
    let mode = (metadata.mode() & 0o755) | 0o700;
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(mode))
        .map_err(text)?;
    tmp.as_file().sync_all().map_err(text)?;
    if let Some(offer) = update {
        backup(&dir, path, &current, &hash, stop)?;
        offer.validate(home)?;
    }
    let live = path.symlink_metadata().map_err(text)?;
    if !live.is_file()
        || live.dev() != metadata.dev()
        || live.ino() != metadata.ino()
        || identity(path, stop)?.1 != current
        || stop.load(Memory::Acquire)
    {
        return Err("AppImage changed or update cancelled. Nothing replaced.".into());
    }
    tmp.persist(path).map_err(text)?;
    sync(parent).map_err(|e| format!("AppImage replaced but folder sync failed · {e}"))
}

pub fn running() -> Option<PathBuf> {
    let image = PathBuf::from(std::env::var_os("APPIMAGE")?);
    let mounted = PathBuf::from(std::env::var_os("APPDIR")?);
    if !mounted.is_absolute() || !image.is_absolute() {
        return None;
    }
    let expected = mounted.join("usr/bin/sigil-editor").canonicalize().ok()?;
    (std::env::current_exe().ok()? == expected).then_some(image)
}

pub fn install(home: &Path, offer: &Offer, stop: &AtomicBool) -> Result<()> {
    let path = running().ok_or("Start SIGIL from its AppImage to replace it")?;
    swap(home, &path, Some(offer), stop)
}

pub fn rollback(home: &Path, stop: &AtomicBool) -> Result<()> {
    let path = running().ok_or("Start SIGIL from its AppImage to roll back")?;
    swap(home, &path, None, stop)
}

#[cfg(test)]
pub(super) fn exercise(home: &Path, offer: &Offer, stop: &AtomicBool) {
    let path = home.join("running.AppImage");
    let original = b"\x7fELF0000AI\x02version one";
    fs::write(&path, original).unwrap();
    let artifact = home.join("downloads").join(&offer.file);
    let updated = fs::read(&artifact).unwrap();
    fs::write(&artifact, b"changed").unwrap();
    assert!(swap(home, &path, Some(offer), stop).is_err());
    assert_eq!(fs::read(&path).unwrap(), original);
    fs::write(&artifact, &updated).unwrap();
    swap(home, &path, Some(offer), stop).unwrap();
    assert_eq!(fs::read(&path).unwrap(), updated);
    let backup = directory(home)
        .unwrap()
        .join(format!("{}.AppImage", hex(&Sha256::digest(original))));
    fs::write(&backup, b"damaged").unwrap();
    assert!(swap(home, &path, None, stop).is_err());
    assert_eq!(fs::read(&path).unwrap(), updated);
    fs::write(&backup, original).unwrap();
    swap(home, &path, None, stop).unwrap();
    assert_eq!(fs::read(&path).unwrap(), original);
    assert!(swap(home, &path, None, stop).is_err());
}
