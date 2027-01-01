//! Explorer mutations run on the disk writer. Never overwrite an unrelated entry
//! even if it appears between the dialog and a move or copy finishing.
use editor_language::FileChange;
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};
use tempfile::{NamedTempFile, TempDir};

fn deny() -> io::Error {
    io::Error::other("Choose a regular item inside the workspace without links or parent traversal")
}

fn checked(root: &Path, path: &Path, exists: bool) -> io::Result<()> {
    let relative = path.strip_prefix(root).map_err(|_| deny())?;
    let mut cursor = root.to_owned();
    let mut tail = relative.components().peekable();
    if tail.peek().is_none() {
        return Err(deny());
    }
    while let Some(part) = tail.next() {
        let Component::Normal(name) = part else {
            return Err(deny());
        };
        if name.to_string_lossy().eq_ignore_ascii_case(".git") {
            return Err(deny());
        }
        #[cfg(windows)]
        if name.to_string_lossy().contains(':') {
            return Err(deny());
        }
        cursor.push(name);
        if !exists && tail.peek().is_none() {
            return match cursor.symlink_metadata() {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e),
                Ok(_) => Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "Choose a new path. Destination already exists.",
                )),
            };
        }
        let m = cursor.symlink_metadata()?;
        if !regular(&m) || tail.peek().is_some() && !m.is_dir() {
            return Err(deny());
        }
    }
    Ok(())
}

fn regular(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    m.is_file() || m.is_dir()
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)?;
    Ok(())
}
#[cfg(windows)]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileW(existing: *const u16, new: *const u16) -> i32;
    }
    let wide = |p: &Path| -> io::Result<Vec<u16>> {
        let mut bytes: Vec<u16> = p.as_os_str().encode_wide().collect();
        if bytes.contains(&0) {
            return Err(deny());
        }
        bytes.push(0);
        Ok(bytes)
    };
    let from = wide(from)?;
    let to = wide(to)?;
    // SAFETY: Both buffers remain live and are nul terminated. MoveFileW
    // fails on existing destinations, including directories.
    if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn move_new(_from: &Path, _to: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

fn copy_file(source: &Path, dest: &Path) -> io::Result<()> {
    let mut input = fs::OpenOptions::new();
    input.read(true);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use rustix::fs::OFlags;
        use std::os::unix::fs::OpenOptionsExt;
        input.custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        input.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let mut input = input.open(source)?;
    let before = input.metadata()?;
    if !before.is_file() || !regular(&before) {
        return Err(deny());
    }
    let mut stage = NamedTempFile::new_in(dest.parent().ok_or_else(deny)?)?;
    let n = io::copy(&mut input, &mut stage)?;
    let after = source.symlink_metadata()?;
    if !regular(&after)
        || n != before.len()
        || after.len() != n
        || before.modified().ok() != after.modified().ok()
    {
        return Err(io::Error::other(
            "Copy cancelled because the source changed",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        if before.dev() != after.dev() || before.ino() != after.ino() {
            return Err(deny());
        }
        stage
            .as_file()
            .set_permissions(fs::Permissions::from_mode(before.mode() & 0o777))?;
    }
    stage.as_file().sync_all()?;
    stage.persist_noclobber(dest).map_err(|e| e.error)?;
    Ok(())
}

fn copy_directory(source: &Path, dest: &Path) -> io::Result<()> {
    if dest.starts_with(source) {
        return Err(io::Error::other("Cannot copy a directory into itself"));
    }
    let stage = TempDir::new_in(dest.parent().ok_or_else(deny)?)?;
    let mut pending = vec![(source.to_owned(), stage.path().to_owned())];
    let mut count = 0;
    while let Some((dir, out)) = pending.pop() {
        let meta = dir.symlink_metadata()?;
        if !regular(&meta) || !meta.is_dir() || dir.canonicalize()? != dir {
            return Err(deny());
        }
        for entry in dir.read_dir()? {
            let entry = entry?;
            count += 1;
            if count > 50_000 {
                return Err(io::Error::other("Copy limit of 50,000 entries exceeded"));
            }
            let name = entry.file_name();
            let m = entry.path().symlink_metadata()?;
            if !regular(&m) || name.to_string_lossy().eq_ignore_ascii_case(".git") {
                return Err(io::Error::other(
                    "Cannot copy links, special files or nested repositories",
                ));
            }
            let next = out.join(&name);
            if m.is_dir() {
                fs::create_dir(&next)?;
                pending.push((entry.path(), next));
            } else {
                copy_file(&entry.path(), &next)?
            }
        }
    }
    move_new(stage.path(), dest)?;
    // Do not try to delete a new entry that reuses the original temporary name.
    let _ = stage.keep();
    Ok(())
}

pub(crate) struct Changed {
    pub path: PathBuf,
    pub event: FileChange,
    pub directory: bool,
}

pub(crate) fn execute(root: &Path, op: &str, source: &Path, dest: PathBuf) -> io::Result<Changed> {
    if !root.is_absolute() || root.canonicalize()? != root || !root.is_dir() {
        return Err(deny());
    }
    let directory = if matches!(op, "Move" | "Trash" | "Copy") {
        checked(root, source, true)?;
        source.is_dir()
    } else {
        op == "New directory"
    };
    let path = if op == "Trash" {
        let trash = root.join(".sigil-trash");
        match fs::create_dir(&trash) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => (),
        }
        trash.join(format!(
            "{}-{}",
            crate::stamp(),
            source.file_name().ok_or_else(deny)?.to_string_lossy()
        ))
    } else {
        dest
    };
    checked(root, &path, false)?;
    let event = match op {
        "Move" | "Trash" => {
            move_new(source, &path)?;
            if op == "Trash" {
                FileChange::Deleted(source.to_owned())
            } else {
                FileChange::Renamed {
                    from: source.to_owned(),
                    to: path.clone(),
                }
            }
        }
        "Copy" | "New directory" | "New file" => {
            match op {
                "New file" => {
                    fs::File::create_new(&path)?;
                }
                "New directory" => fs::create_dir(&path)?,
                _ if directory => copy_directory(source, &path)?,
                _ => copy_file(source, &path)?,
            }
            FileChange::Created(path.clone())
        }
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    };
    Ok(Changed {
        path,
        event,
        directory,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copy_tree_move_and_recover_trash_without_overwriting() {
        let t = TempDir::new().unwrap();
        let r = t.path().canonicalize().unwrap();
        let src = r.join("src");
        execute(&r, "New directory", Path::new(""), src.clone()).unwrap();
        let file = src.join("x.rs");
        execute(&r, "New file", Path::new(""), file.clone()).unwrap();
        fs::write(&file, "// Hello Δ").unwrap();
        let to = r.join("second");
        assert!(execute(&r, "Copy", &src, src.join("loop")).is_err());
        assert!(execute(&r, "Copy", &src, to.clone()).unwrap().directory);
        assert_eq!(fs::read(to.join("x.rs")).unwrap(), fs::read(&file).unwrap());
        assert!(move_new(&file, &to.join("x.rs")).is_err());
        assert!(move_new(&src, &to).is_err());
        assert!(execute(&r, "Move", &file, r.join("../out.rs")).is_err());
        let dest = to.join("moved.rs");
        execute(&r, "Move", &file, dest.clone()).unwrap();
        assert!(!file.exists());
        let trashed = execute(&r, "Trash", &dest, r.clone()).unwrap();
        assert!(matches!(trashed.event, FileChange::Deleted(_)));
        assert_eq!(fs::read_to_string(trashed.path).unwrap(), "// Hello Δ");
    }
    #[test]
    fn refuse_stale_drop_or_partial_copy() {
        let t = TempDir::new().unwrap();
        let r = t.path().canonicalize().unwrap();
        let src = r.join("src");
        fs::create_dir(&src).unwrap();
        fs::create_dir(src.join(".git")).unwrap();
        let out = r.join("out");
        assert!(execute(&r, "Copy", &src, out.clone()).is_err());
        assert!(!out.exists());
        assert_eq!(r.read_dir().unwrap().count(), 1);
        assert!(execute(&r, "Move", &src, out.join("gone")).is_err());
        assert!(src.is_dir());
    }
    #[cfg(unix)]
    #[test]
    fn reject_link_in_tree_source_or_destination() {
        use std::os::unix::fs::symlink;
        let t = TempDir::new().unwrap();
        let r = t.path().canonicalize().unwrap();
        let d = r.join("d");
        fs::create_dir(&d).unwrap();
        let file = r.join("secret");
        fs::write(&file, "private").unwrap();
        symlink(&file, d.join("link")).unwrap();
        symlink(&d, r.join("alias")).unwrap();
        let out = r.join("out");
        assert!(execute(&r, "Copy", &d, out.clone()).is_err());
        assert!(execute(&r, "Move", &d.join("link"), out.clone()).is_err());
        assert!(execute(&r, "Move", &file, r.join("alias/x")).is_err());
        assert!(!out.exists());
        assert!(file.exists());
    }
}
