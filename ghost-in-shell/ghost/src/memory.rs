//! A memory bring-in: one that declares a permanent tier, its store, and
//! optionally an index of one line per memory, read for candidates. A
//! memory with no index works and gives none. See project.md "The memory
//! index".

use crate::contract::read_small;
use crate::BringIn;
use std::path::{Component, Path, PathBuf};

/// The dir the memory's server serves, the index's, as every tool path
/// names it.
pub const ROOT: &str = "/memories";

pub struct Memory<'a> {
    pub bring_in: &'a BringIn,
    pub store: PathBuf,
    pub index: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub title: String,
    pub hook: String,
    pub file: PathBuf,
}

impl BringIn {
    pub fn is_memory(&self) -> bool {
        self.store_key().is_some()
    }

    pub fn store_key(&self) -> Option<&str> {
        self.declaration()?.state.as_ref()?.permanent.as_deref()
    }
}

impl<'a> Memory<'a> {
    /// `None` unless its store is bound; `Err` when its index would leave it.
    pub fn of(b: &'a BringIn) -> Option<Result<Memory<'a>, String>> {
        let store = PathBuf::from(b.value(b.store_key()?)?);
        let index = b.value("index").map(|rel| contained(&store, Path::new(rel)));
        let index = match index.transpose() {
            Ok(index) => index,
            Err(e) => return Some(Err(format!("index: {e}"))),
        };
        Some(Ok(Memory { bring_in: b, store, index }))
    }

    fn dir(&self) -> Option<&Path> {
        self.index.as_deref()?.parent()
    }

    /// `None` also when the index is not written yet.
    fn index_text(&self) -> Option<String> {
        read_small(self.index.as_deref()?).ok()
    }

    /// The index's lines, and why any is left out.
    pub fn entries(&self) -> (Vec<Entry>, Vec<String>) {
        let (Some(text), Some(dir)) = (self.index_text(), self.dir()) else {
            return (vec![], vec![]);
        };
        let Ok(rel) = dir.strip_prefix(&self.store) else {
            return (vec![], vec![]);
        };
        let (mut out, mut bad) = (vec![], vec![]);
        for (title, file, hook) in text.lines().filter_map(entry) {
            match contained(&self.store, &rel.join(file)) {
                Ok(file) => out.push(Entry { title: title.into(), hook: hook.into(), file }),
                Err(_) => bad.push(format!("memory {file} leaves its store")),
            }
        }
        (out, bad)
    }

    pub fn holds(&self, slug: &str) -> bool {
        self.index_text().is_some_and(|t| line_of(&t, &format!("{slug}.md")).is_some())
    }

    /// A `/memories/...` path as a file in the store, when it stays in the
    /// dir the server serves and is not the index.
    pub fn file_of(&self, path: &str) -> Option<PathBuf> {
        let rel = Path::new(path.strip_prefix(ROOT)?.strip_prefix('/')?);
        if !rel.components().all(|c| matches!(c, Component::Normal(_))) {
            return None;
        }
        let file =
            contained(&self.store, &self.dir()?.strip_prefix(&self.store).ok()?.join(rel)).ok()?;
        (Some(file.as_path()) != self.index.as_deref()).then_some(file)
    }
}

/// The line that names `file`, with its newline; a line that only mentions
/// it is another memory's.
pub fn line_of<'t>(text: &'t str, file: &str) -> Option<&'t str> {
    text.split_inclusive('\n').find(|l| entry(l).is_some_and(|(_, f, _)| f == file))
}

/// `- [Title](file.md) - hook`.
pub fn entry(line: &str) -> Option<(&str, &str, &str)> {
    let (title, rest) = line.trim().strip_prefix("- [")?.split_once("](")?;
    let (file, rest) = rest.split_once(')')?;
    Some((title, file, rest.trim().trim_start_matches(['-', '—', ':']).trim()))
}

/// `rel` must be relative, have no `..`, and still lie under the store once
/// links are followed.
pub fn contained(store: &Path, rel: &Path) -> Result<PathBuf, String> {
    if !store.is_absolute() {
        return Err(format!("store {} is not an absolute path", store.display()));
    }
    let plain = rel.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    let leaves = || format!("{} leaves its store", rel.display());
    if !plain || rel.as_os_str().is_empty() {
        return Err(leaves());
    }
    let joined = store.join(rel);
    // No store yet: nothing to read in it or through it.
    let Ok(root) = store.canonicalize() else {
        return Ok(joined);
    };
    // Links in the deepest part that exists could point out of the store.
    match joined.ancestors().find_map(|a| a.canonicalize().ok()) {
        Some(there) if there.starts_with(&root) => Ok(joined),
        _ => Err(leaves()),
    }
}
