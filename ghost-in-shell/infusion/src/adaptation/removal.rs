//! Removing a saved memory through the memory's own server, only on the
//! person's "remove <n>" and only for a memory the session made. See
//! project.md "My harness", Adaptation, "Saved in memory".

use super::memory::{self, ToolCall};
use super::save::{self, Save};
use super::{id, resolve, Evidence, Finding, Outcome};
use anyhow::{bail, Context, Result};
use ghost::config::Config;
use ghost::memory::Memory;
use ghost::{BringIn, Ghost};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs;
use std::io;
use std::path::Path;

/// Its evidence is checked as any finding's.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Removal {
    pub change: String,
    pub evidence: Vec<Evidence>,
}

/// The finding's `thing` names the memory; it must when two memories hold
/// the path.
pub fn propose(ghost: &Ghost, saves: &mut [Save], f: &Finding) -> Result<(), String> {
    let path = f.save.as_deref().unwrap_or_default();
    let memory = match f.thing.as_deref().filter(|t| !t.is_empty()) {
        Some(t) => Some(id(resolve(ghost, t)
            .filter(|b| b.is_memory())
            .ok_or_else(|| format!("{t} is not a memory"))?)),
        None => None,
    };
    let mut hits = saves
        .iter_mut()
        .filter(|s| s.path == path && memory.as_ref().is_none_or(|m| *m == s.memory));
    match (hits.next(), hits.next()) {
        (None, _) => Err(format!("{path} is not a memory this session saved")),
        (Some(_), Some(_)) => Err(format!(
            "{path} was saved in more than one memory; name its memory"
        )),
        (Some(s), None) => {
            s.removal = Some(Removal {
                change: f.change.clone(),
                evidence: f.evidence.clone(),
            });
            Ok(())
        }
    }
}

fn tools(m: &BringIn) -> Result<(Memory<'_>, &str, String), String> {
    if let Some(from) = m.lender() {
        return Err(format!(
            "{} is borrowed from {from}, so the ghost changes nothing in it",
            id(m)
        ));
    }
    let delete = m
        .declaration()
        .and_then(|d| d.delete.clone())
        .ok_or_else(|| format!("{} declares no delete tool", id(m)))?;
    let serve = m
        .value("serve")
        .ok_or_else(|| format!("{}'s serve is not bound", id(m)))?;
    memory::argv(serve).map_err(|e| e.to_string())?;
    match Memory::of(m) {
        Some(Ok(memory)) if memory.index.is_some() => Ok((memory, serve, delete)),
        Some(Err(why)) => Err(why),
        _ => Err(format!("{} has no index", id(m))),
    }
}

pub fn delete_of(m: &BringIn) -> Result<String, String> {
    tools(m).map(|(_, _, d)| d)
}

/// `file` is a `/memories/...` path. The index line goes first, so a failed
/// edit leaves the memory where it was.
pub fn calls(index: Option<&Path>, file: &str, delete: &str) -> Result<Vec<ToolCall>> {
    let mut out = vec![];
    if let Some(index) = index {
        let current = match fs::read_to_string(index) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e).with_context(|| format!("cannot read {}", index.display())),
        };
        let rel = file
            .strip_prefix(&format!("{}/", memory::ROOT))
            .unwrap_or(file);
        if let Some(line) = ghost::memory::line_of(&current, rel) {
            let name = index
                .file_name()
                .map_or("MEMORY.md".into(), |n| n.to_string_lossy());
            out.push((
                "memory_str_replace".to_string(),
                json!({"path": format!("{}/{name}", memory::ROOT), "old_str": line, "new_str": ""}),
            ));
        }
    }
    out.push((delete.to_string(), json!({"path": file})));
    Ok(out)
}

/// Each number is checked to name a save.
pub struct Removals {
    saves: Vec<Save>,
    numbers: Vec<usize>,
}

pub fn removals(config: &Config, session: &str, numbers: Vec<usize>) -> Result<Removals> {
    let saves = save::kept(config, session)?;
    if let Some(n) = numbers.iter().find(|n| !saves.iter().any(|s| s.n == **n)) {
        bail!("no save {n} of session {session}: \"remove\" takes a save's number");
    }
    Ok(Removals { saves, numbers })
}

/// A save that fails to go stays, with why.
pub fn remove(config: &Config, ghost: &Ghost, session: &str, r: Removals) -> Result<Vec<Outcome>> {
    let Removals { mut saves, numbers } = r;
    let mut out = vec![];
    for n in numbers {
        let s = saves.iter_mut().find(|s| s.n == n).expect("checked");
        let result = match (s.removed, s.created) {
            (true, _) => Ok("already"),
            (false, false) => Err(format!(
                "{} was there before this session, which only edited it; remove would delete it whole",
                s.path
            )),
            (false, true) => remove_one(ghost, s).map(|()| "removed"),
        };
        let (outcome, text) = match result {
            Ok(o) => (o, s.path.clone()),
            Err(why) => ("failed", why),
        };
        let (memory, path) = (s.memory.clone(), s.path.clone());
        if outcome == "removed" {
            // Kept before the ledger, so a removal that happened is never
            // tried again.
            s.removed = true;
            save::keep(config, session, &saves)?;
            super::ledger::removed(config, session, &memory, &path)?;
        }
        out.push(Outcome {
            n,
            thing: memory,
            outcome: outcome.into(),
            text,
        });
    }
    Ok(out)
}

fn remove_one(ghost: &Ghost, s: &Save) -> Result<(), String> {
    let m = resolve(ghost, &s.memory)
        .filter(|b| b.is_memory())
        .ok_or_else(|| format!("{} is not a memory in the harness now", s.memory))?;
    let (memory, serve, delete) = tools(m)?;
    let file = memory
        .file_of(&s.path)
        .filter(|f| f.is_file())
        .ok_or_else(|| format!("{} is not in its store now", s.path))?;
    let now = ghost::contract::read_small(&file).map_err(|e| e.to_string())?;
    if save::hash(&now) != s.hash {
        return Err(format!("{} changed since the batch showed it", s.path));
    }
    let calls = calls(memory.index.as_deref(), &s.path, &delete).map_err(|e| format!("{e:#}"))?;
    memory::run(serve, &calls).map_err(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn the_index_line_goes_first_then_the_declared_delete() {
        let d = TempDir::new().unwrap();
        let index = d.path().join("MEMORY.md");
        fs::write(&index, "- [A](a.md) - a\n- [B](b.md) - b\n").unwrap();
        let got = calls(Some(&index), "/memories/b.md", "forget").unwrap();
        assert_eq!(
            got,
            [
                (
                    "memory_str_replace".to_string(),
                    json!({"path": "/memories/MEMORY.md", "old_str": "- [B](b.md) - b\n", "new_str": ""})
                ),
                ("forget".to_string(), json!({"path": "/memories/b.md"})),
            ]
        );
        fs::write(&index, "- [A](a.md) - see [B](b.md)\n- [B](b.md) - b").unwrap();
        let last = calls(Some(&index), "/memories/b.md", "forget").unwrap();
        assert_eq!(
            last[0].1["old_str"], "- [B](b.md) - b",
            "its own line, not one that links it later; a last line with no newline"
        );
        let none = calls(Some(&index), "/memories/c.md", "forget").unwrap();
        assert_eq!(none.len(), 1, "no index line, only the delete");
        let gone = calls(Some(&d.path().join("NONE.md")), "/memories/c.md", "forget").unwrap();
        assert_eq!(gone.len(), 1);
    }
}
