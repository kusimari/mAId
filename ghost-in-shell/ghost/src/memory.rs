//! A memory bring-in: one that declares a permanent tier, its store. A memory
//! with no index works and gives no candidates. See project.md "The memory index".

use crate::BringIn;
use std::path::{Component, Path, PathBuf};

/// The root the memory's server serves the index's dir under, which every
/// memory tool path names.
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
    /// `None` unless its store is bound; `Err` when its index would leave
    /// the store.
    pub fn of(b: &'a BringIn) -> Option<Result<Memory<'a>, String>> {
        let store = PathBuf::from(b.value(b.store_key()?)?);
        let index = match b.value("index") {
            None => None,
            Some(rel) => match contained(&store, Path::new(rel)) {
                Ok(index) => Some(index),
                Err(e) => return Some(Err(format!("index: {e}"))),
            },
        };
        Some(Ok(Memory {
            bring_in: b,
            store,
            index,
        }))
    }

    /// The server serves the index's dir as `/memories`.
    pub fn dir(&self) -> Option<&Path> {
        self.index.as_deref()?.parent()
    }

    /// `None` also when the index is not written yet.
    pub fn index_text(&self) -> Option<String> {
        crate::contract::read_small(self.index.as_deref()?).ok()
    }

    pub fn entries(&self) -> (Vec<Entry>, Vec<String>) {
        let (mut out, mut bad) = (vec![], vec![]);
        let (Some(text), Some(dir)) = (self.index_text(), self.dir()) else {
            return (out, bad);
        };
        for (title, file, hook) in text.lines().filter_map(entry) {
            let Ok(rel) = dir.strip_prefix(&self.store).map(|d| d.join(file)) else {
                continue;
            };
            match contained(&self.store, &rel) {
                Ok(file) => out.push(Entry {
                    title: title.into(),
                    hook: hook.into(),
                    file,
                }),
                Err(_) => bad.push(format!("memory {file} leaves its store")),
            }
        }
        (out, bad)
    }

    pub fn holds(&self, slug: &str) -> bool {
        self.index_text()
            .is_some_and(|t| line_of(&t, &format!("{slug}.md")).is_some())
    }

    /// Only when it stays in the dir the server serves and is not the index.
    pub fn file_of(&self, path: &str) -> Option<PathBuf> {
        let rel = path.strip_prefix(ROOT)?.strip_prefix('/')?;
        if !Path::new(rel)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
        {
            return None;
        }
        let dir = self.dir()?.strip_prefix(&self.store).ok()?;
        let file = contained(&self.store, &dir.join(rel)).ok()?;
        (Some(file.as_path()) != self.index.as_deref()).then_some(file)
    }

    pub fn path_of(&self, file: &Path) -> Option<String> {
        let dir = self.dir()?;
        let rel = file
            .strip_prefix(dir)
            .ok()
            .or_else(|| file.strip_prefix(dir.canonicalize().ok()?).ok())?;
        let path = format!("{ROOT}/{}", rel.to_str()?);
        self.file_of(&path).map(|_| path)
    }
}

/// With its newline when it has one. A line that only mentions `file` is
/// another memory's.
pub fn line_of<'t>(text: &'t str, file: &str) -> Option<&'t str> {
    text.split_inclusive('\n')
        .find(|l| entry(l).is_some_and(|(_, f, _)| f == file))
}

/// `- [Title](file.md) - hook`.
pub fn entry(line: &str) -> Option<(&str, &str, &str)> {
    let rest = line.trim().strip_prefix("- [")?;
    let (title, rest) = rest.split_once("](")?;
    let (file, rest) = rest.split_once(')')?;
    let hook = rest.trim().trim_start_matches(['-', '—', ':']).trim();
    Some((title, file, hook))
}

/// `rel` must be relative, have no `..`, and still lie under the store once
/// links are followed.
pub fn contained(store: &Path, rel: &Path) -> Result<PathBuf, String> {
    if !store.is_absolute() {
        return Err(format!("store {} is not an absolute path", store.display()));
    }
    let plain = rel
        .components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    if !plain || rel.as_os_str().is_empty() {
        return Err(format!("{} leaves its store", rel.display()));
    }
    let joined = store.join(rel);
    let Ok(root) = store.canonicalize() else {
        // No store yet: nothing to read in it or through it.
        return Ok(joined);
    };
    // Links in the deepest part that exists could point out of the store.
    match joined.ancestors().find_map(|a| a.canonicalize().ok()) {
        Some(there) if there.starts_with(&root) => Ok(joined),
        _ => Err(format!("{} leaves its store", rel.display())),
    }
}
