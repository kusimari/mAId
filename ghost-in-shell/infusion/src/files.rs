//! The core's own files: written whole or not at all, owner-only, and read
//! as missing rather than failing when they are not there yet.

use anyhow::{Context, Result};
use serde::de::DeserializeOwned;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Write `bytes` to a temp file beside `at`, then rename it over `at`, so a
/// reader never sees half a file. A link at `at` is replaced, not followed.
/// A regular file there keeps its mode; anything else gets `0600`.
pub fn write_atomic(at: &Path, bytes: &[u8]) -> Result<()> {
    let whole = || -> io::Result<()> {
        let dir = at.parent().ok_or_else(|| io::Error::other("a file needs a parent dir"))?;
        fs::create_dir_all(dir)?;
        // A new file is the person's alone: these hold what sessions said.
        let mode = fs::symlink_metadata(at)
            .ok()
            .filter(fs::Metadata::is_file)
            .map_or(0o600, |m| m.permissions().mode());
        let mut f = tempfile::Builder::new()
            .prefix(".")
            .permissions(fs::Permissions::from_mode(mode))
            .tempfile_in(dir)?;
        f.write_all(bytes)?;
        f.as_file().sync_all()?;
        f.persist(at).map(drop).map_err(|e| e.error)
    };
    whole().with_context(|| format!("cannot write {}", at.display()))
}

/// One write per call, so lines two carriers append at once never mix.
pub fn append(at: &Path, line: &str) -> Result<()> {
    let add = || -> io::Result<()> {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(at.parent().unwrap_or(Path::new("/")))?;
        let mut f = fs::OpenOptions::new().create(true).append(true).mode(0o600).open(at)?;
        f.write_all(format!("{line}\n").as_bytes())
    };
    add().with_context(|| format!("cannot append to {}", at.display()))
}

/// `None` when there is no file.
pub fn read(at: &Path) -> Result<Option<String>> {
    match fs::read_to_string(at) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", at.display())),
    }
}

pub fn read_json<T: DeserializeOwned>(at: &Path) -> Result<Option<T>> {
    let parse = |t: String| {
        serde_json::from_str(&t)
            .with_context(|| format!("{} is not what it should hold", at.display()))
    };
    read(at)?.map(parse).transpose()
}

/// One JSON value a line. A line that does not read (a write cut short) is
/// left out, so one torn write cannot hide the rest.
pub fn lines<T: DeserializeOwned>(at: &Path) -> Result<Vec<T>> {
    let text = read(at)?.unwrap_or_default();
    Ok(text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect())
}

/// What a dir holds; nothing when there is no dir.
pub fn list(dir: &Path) -> Result<Vec<PathBuf>> {
    match fs::read_dir(dir) {
        Ok(rd) => Ok(rd.flatten().map(|e| e.path()).collect()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e).with_context(|| format!("cannot list {}", dir.display())),
    }
}

/// Gone already counts as removed.
pub fn remove(at: &Path) -> Result<()> {
    match fs::remove_file(at) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            Err(e).with_context(|| format!("cannot remove {}", at.display()))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_appended_files_new_dir_and_the_file_are_owner_only() {
        let dir = tempfile::TempDir::new().unwrap();
        let at = dir.path().join("journal/s.jsonl");
        append(&at, "a").unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(at.parent().unwrap()), mode(&at)), (0o700, 0o600));
    }

    #[test]
    fn replaces_the_file_whole_and_leaves_no_temp() {
        let dir = tempfile::TempDir::new().unwrap();
        let at = dir.path().join("sub/x.json");
        write_atomic(&at, b"one").unwrap();
        write_atomic(&at, b"two").unwrap();
        assert_eq!(fs::read_to_string(&at).unwrap(), "two");
        let names: Vec<_> =
            fs::read_dir(dir.path().join("sub")).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["x.json"]);
        assert_eq!(fs::metadata(&at).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn a_link_at_the_path_is_replaced_not_followed() {
        let dir = tempfile::TempDir::new().unwrap();
        let elsewhere = dir.path().join("elsewhere");
        fs::write(&elsewhere, "kept").unwrap();
        let at = dir.path().join("x.json");
        std::os::unix::fs::symlink(&elsewhere, &at).unwrap();
        write_atomic(&at, b"new").unwrap();
        assert_eq!(fs::read_to_string(&elsewhere).unwrap(), "kept");
        assert!(!fs::symlink_metadata(&at).unwrap().is_symlink());
    }
}
