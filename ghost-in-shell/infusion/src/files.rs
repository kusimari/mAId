//! Writing the core's own files: whole or not at all.

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// Write `bytes` to a temp file beside `at`, then rename it over `at`, so a
/// reader never sees half a file. A link at `at` is replaced, not followed.
/// A regular file there keeps its mode; anything else gets `0600`.
pub fn write_atomic(at: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = at
        .parent()
        .ok_or_else(|| io::Error::other("a file needs a parent dir"))?;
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_the_file_whole_and_leaves_no_temp() {
        let dir = tempfile::TempDir::new().unwrap();
        let at = dir.path().join("sub/x.json");
        write_atomic(&at, b"one").unwrap();
        write_atomic(&at, b"two").unwrap();
        assert_eq!(fs::read_to_string(&at).unwrap(), "two");
        let names: Vec<_> = fs::read_dir(dir.path().join("sub"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["x.json"]);
        assert_eq!(
            fs::metadata(&at).unwrap().permissions().mode() & 0o777,
            0o600
        );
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
