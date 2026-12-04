//! Removal: taking a memory out of a persona's store through the memory's
//! own server: its index line, then the tool its declaration names as
//! `delete`. The reflector may propose removing a save (a finding naming
//! it with `save`), shown on the save's line; only the person's "remove
//! <n>" removes it, and only a memory the session made: an edit of one
//! that was there would take away what was there before. A habit's remove
//! goes the same way. See project.md "My harness", Adaptation, "Saved in
//! memory".

use super::save::{self, Save};
use super::{id, is_memory, memory, resolve, Evidence, Finding, Outcome};
use anyhow::{bail, Context, Result};
use ghost::config::Config;
use ghost::parts::Tenure;
use ghost::{BringIn, Ghost};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::io;
use std::path::Path;

/// The reflector's proposal to remove a save: what it says and its quoted
/// evidence, checked as any finding's.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Removal {
    pub change: String,
    pub evidence: Vec<Evidence>,
}

/// Put a finding that names a save (`save`, its path) on that save. Its
/// `thing`, when given, names the memory; it must when two memories hold
/// the path. `Err` says why it names no save.
pub fn propose(ghost: &Ghost, saves: &mut [Save], f: &Finding) -> Result<(), String> {
    let path = f.save.as_deref().unwrap_or_default();
    let memory = match f.thing.as_deref().filter(|t| !t.is_empty()) {
        Some(t) => Some(id(resolve(ghost, t)
            .filter(|b| is_memory(b))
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

/// The memory's command, index and declared delete, or why nothing can be
/// removed from it.
fn tools(m: &BringIn) -> Result<(Vec<String>, std::path::PathBuf, String), String> {
    if let Some(Tenure::Borrowed { from, .. }) = m.record.as_ref().map(|r| &r.tenure) {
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
        .record
        .as_ref()
        .and_then(|r| r.values.get("serve"))
        .ok_or_else(|| format!("{}'s serve is not bound", id(m)))?;
    let argv = memory::argv(serve).map_err(|e| e.to_string())?;
    let (_, index) = ghost::environment::index_of(m)
        .ok_or_else(|| format!("{} has no index", id(m)))?
        .map_err(|e| e.to_string())?;
    Ok((argv, index, delete))
}

/// The memory's declared delete, or why a remove cannot go through it.
pub fn delete_of(m: &BringIn) -> Result<String, String> {
    tools(m).map(|(_, _, d)| d)
}

/// The calls that remove `file` (`/memories/...`): the index line that
/// links it, when there is one, then `delete`. The index goes first, so a
/// failed edit leaves the memory where it was.
pub fn calls(index: &Path, file: &str, delete: &str) -> Result<Vec<(String, Value)>> {
    let rel = file
        .strip_prefix(&format!("{}/", memory::ROOT))
        .unwrap_or(file);
    let name = index
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "MEMORY.md".into());
    let current = match fs::read_to_string(index) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", index.display())),
    };
    let mut out = vec![];
    // The line whose own link is the file, with its newline when it has
    // one; a line that only mentions it is another memory's.
    if let Some(line) = current
        .split_inclusive('\n')
        .find(|l| first_link(l) == Some(rel))
    {
        out.push((
            "memory_str_replace".to_string(),
            json!({"path": format!("{}/{name}", memory::ROOT), "old_str": line, "new_str": ""}),
        ));
    }
    out.push((delete.to_string(), json!({"path": file})));
    Ok(out)
}

/// An index line's first link target: `- [Title](<target>) - hook`.
fn first_link(line: &str) -> Option<&str> {
    let (_, rest) = line.split_once("](")?;
    rest.split_once(')').map(|(t, _)| t)
}

/// Remove the person's numbered saves of `session`, each through its
/// memory's server. Every number is checked before any is removed; one
/// that fails stays, with why.
pub fn remove(
    config: &Config,
    ghost: &Ghost,
    session: &str,
    numbers: &[usize],
) -> Result<Vec<Outcome>> {
    let mut saves = save::kept(config, session)?;
    for n in numbers {
        if !saves.iter().any(|s| s.n == *n) {
            bail!("no save {n} of session {session}: \"remove\" takes a save's number");
        }
    }
    let mut out = vec![];
    for n in numbers {
        let s = saves.iter_mut().find(|s| s.n == *n).expect("checked");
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
            n: *n,
            thing: memory,
            outcome: outcome.into(),
            text,
        });
    }
    Ok(out)
}

fn remove_one(ghost: &Ghost, s: &Save) -> Result<(), String> {
    let m = resolve(ghost, &s.memory)
        .filter(|b| is_memory(b))
        .ok_or_else(|| format!("{} is not a memory in the harness now", s.memory))?;
    let (argv, index, delete) = tools(m)?;
    let file = save::file_of(m, &s.path)
        .filter(|f| f.is_file())
        .ok_or_else(|| format!("{} is not in its store now", s.path))?;
    let now = ghost::contract::read_small(&file).map_err(|e| e.to_string())?;
    if save::hash(&now) != s.hash {
        return Err(format!("{} changed since the batch showed it", s.path));
    }
    let calls = calls(&index, &s.path, &delete).map_err(|e| format!("{e:#}"))?;
    let calls: Vec<(&str, Value)> = calls.iter().map(|(t, v)| (t.as_str(), v.clone())).collect();
    let answers = memory::call(&argv, &calls).map_err(|e| format!("{e:#}"))?;
    let errors: Vec<String> = answers.into_iter().filter_map(Result::err).collect();
    match errors.is_empty() {
        true => Ok(()),
        false => Err(format!("the memory server said: {}", errors.join("; "))),
    }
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
        let got = calls(&index, "/memories/b.md", "forget").unwrap();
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
        let last = calls(&index, "/memories/b.md", "forget").unwrap();
        assert_eq!(
            last[0].1["old_str"], "- [B](b.md) - b",
            "its own line, not one that links it later; a last line with no newline"
        );
        let none = calls(&index, "/memories/c.md", "forget").unwrap();
        assert_eq!(none.len(), 1, "no index line, only the delete");
        let gone = calls(&d.path().join("NONE.md"), "/memories/c.md", "forget").unwrap();
        assert_eq!(gone.len(), 1);
    }
}
