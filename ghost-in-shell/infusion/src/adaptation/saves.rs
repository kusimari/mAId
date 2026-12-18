//! What went to memory this session, as the save journal recorded it: each
//! save shown in the batch, and taken back on the person's "remove <n>".
//! See the initiative spec `harness-core`, "On Claude Code", "Close".

use super::finding::{Evidence, Finding};
use super::ledger;
use super::memory::{forget, run, ROOT};
use super::route::{delete_of, resolve};
use crate::experience::journal::Line;
use crate::experience::squash;
use crate::expression::clip;
use ghost::config::Config;
use ghost::memory::Memory;
use ghost::Ghost;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Component, Path};

/// The memory-tool command that makes a new memory, which the habit write
/// uses too: only what it made, the session may take back whole.
pub const CREATE: &str = "memory_create";
/// The reason a create no longer counts as kept, which the ledger leaves out.
pub const GONE: &str = "deleted or moved later in the session";

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Save {
    /// Its number in the batch; the decisions come after the saves.
    pub n: usize,
    /// `<part>/<name>`.
    pub memory: String,
    pub persona: Option<String>,
    pub tool: String,
    pub path: Option<String>,
    /// What the call wrote, in a line.
    pub text: String,
    /// When it was journaled.
    pub at: String,
    /// The bring-in a tagged rule is for, and the rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thing: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    /// Why "remove" cannot take it back, when it cannot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept_because: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removal: Option<Removal>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
}

impl Save {
    /// The same journaled call, whatever its number in a batch.
    pub fn same(&self, other: &Save) -> bool {
        (&self.memory, &self.path, &self.at, &self.tool)
            == (&other.memory, &other.path, &other.at, &other.tool)
    }
}

/// The reflector's case for removing a save; its evidence is checked as
/// any finding's.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Removal {
    pub change: String,
    pub evidence: Vec<Evidence>,
}

/// The session's saves, each made before the person removed its path
/// marked removed: the core's own delete is not journaled, so the ledger
/// says what it took and when.
pub fn of_session(
    config: &Config,
    ghost: &Ghost,
    session: &str,
    journal: &[Line],
) -> anyhow::Result<Vec<Save>> {
    let gone = ledger::removed_in(config, session)?;
    let mut saves = of(ghost, journal);
    for s in &mut saves {
        let path = s.path.clone().unwrap_or_default();
        s.removed = gone.iter().any(|(m, p, at)| *m == s.memory && *p == path && s.at < *at);
    }
    Ok(saves)
}

/// One save per journaled call, numbered from 1. A write to the memory's
/// own index is its bookkeeping, not something it remembers, so it is no
/// save: the brief shows it as context (`index_writes`).
pub fn of(ghost: &Ghost, journal: &[Line]) -> Vec<Save> {
    journal
        .iter()
        .enumerate()
        .filter(|(_, line)| !is_index(ghost, line))
        .enumerate()
        .map(|(n, (i, line))| {
            let (front, body) = written(&line.used.input);
            let thing = front["metadata"]["bring-in"]
                .as_str()
                .and_then(|t| resolve(ghost, t))
                .map(|b| b.id());
            Save {
                n: n + 1,
                memory: line.memory.clone(),
                persona: ghost
                    .bring_ins
                    .iter()
                    .find(|b| b.id() == line.memory)
                    .and_then(|b| b.persona.clone()),
                tool: line.used.tool.clone(),
                path: line.path().map(str::to_string),
                text: summary(&front, &body),
                at: line.at.clone(),
                rule: thing.is_some().then(|| body.trim().to_string()).filter(|r| !r.is_empty()),
                thing,
                kept_because: kept_because(ghost, journal, i),
                removal: None,
                removed: false,
            }
        })
        .collect()
}

/// Why "remove" may not take this save back, or `None` when the session
/// made it and still has it there.
fn kept_because(ghost: &Ghost, journal: &[Line], i: usize) -> Option<String> {
    let line = &journal[i];
    if line.used.tool != CREATE {
        return Some("not a memory this session made".into());
    }
    let Some(path) = line.path().and_then(plain) else {
        return Some("its call named no plain /memories path".into());
    };
    let m = ghost.bring_ins.iter().find(|b| b.id() == line.memory);
    let delete = match m.map(delete_of) {
        None => return Some(format!("{} is not in the harness now", line.memory)),
        Some(Err(why)) => return Some(why),
        Some(Ok(d)) => d,
    };
    // A rename onto or off the path means the file there may not be the one made.
    let at = |l: &Line, keys: &[&str]| {
        keys.iter().filter_map(|k| l.used.input[*k].as_str()).filter_map(plain).any(|p| p == path)
    };
    let gone =
        |l: &&Line| (l.used.tool == delete && at(l, &["path"])) || at(l, &["old_path", "new_path"]);
    let mut later = journal[i + 1..].iter().filter(|l| l.memory == line.memory);
    later.any(|l| gone(&l)).then(|| GONE.into())
}

/// The journal's writes to a memory's own index, in order.
pub fn index_writes<'j>(ghost: &Ghost, journal: &'j [Line]) -> Vec<&'j Line> {
    journal.iter().filter(|l| is_index(ghost, l)).collect()
}

/// A call on its memory's declared index. The server serves the index's
/// dir, so the index is `/memories/<its file>`.
fn is_index(ghost: &Ghost, line: &Line) -> bool {
    let m = ghost.bring_ins.iter().find(|b| b.id() == line.memory);
    let index = m.and_then(|b| {
        Memory::of(b)?.ok()?.index?.file_name()?.to_str().map(|n| format!("{ROOT}/{n}"))
    });
    let path = line.path().and_then(plain);
    index.is_some() && path == index
}

/// A `/memories/...` path with only plain parts, written one way.
fn plain(path: &str) -> Option<String> {
    let rel = Path::new(path.strip_prefix(ROOT)?.strip_prefix('/')?);
    let mut parts = vec![];
    for c in rel.components() {
        match c {
            Component::Normal(p) => parts.push(p.to_str()?),
            Component::RootDir | Component::CurDir => {}
            Component::ParentDir | Component::Prefix(_) => return None,
        }
    }
    let parts = Some(parts);
    parts.filter(|p| !p.is_empty()).map(|p| format!("{ROOT}/{}", p.join("/")))
}

/// A whole file's frontmatter and body, or an edit's new text.
fn written(input: &Value) -> (Value, String) {
    let text = ["file_text", "new_str", "insert_text"]
        .iter()
        .find_map(|k| input[*k].as_str())
        .unwrap_or_default();
    gray_matter::Matter::<gray_matter::engine::YAML>::new()
        .parse::<Value>(text)
        .map(|p| (p.data.unwrap_or_default(), p.content))
        .unwrap_or_else(|_| (Value::Null, text.into()))
}

fn summary(front: &Value, body: &str) -> String {
    let first =
        ["description", "name"].iter().filter_map(|k| front[*k].as_str()).chain(body.lines());
    let line = first.map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    clip(&squash(line), 240)
}

/// A finding with `save` flags the save at that path for removal.
pub fn propose(ghost: &Ghost, saves: &mut [Save], f: &Finding) -> Result<(), String> {
    let path = f.save.as_deref().unwrap_or_default();
    let memory = match f.thing.as_deref().filter(|t| !t.is_empty()) {
        None => None,
        Some(t) => Some(
            resolve(ghost, t)
                .filter(|b| b.is_memory())
                .ok_or_else(|| format!("{t} is not a memory"))?
                .id(),
        ),
    };
    let mut hits = saves.iter_mut().filter(|s| {
        s.path.as_deref() == Some(path)
            && memory.as_ref().is_none_or(|m| *m == s.memory)
            && s.kept_because.is_none()
    });
    match (hits.next(), hits.next()) {
        (None, _) => Err(format!("{path} is not a memory this session made")),
        (Some(_), Some(_)) => {
            Err(format!("{path} was saved in more than one memory; name its memory"))
        }
        (Some(s), None) => {
            s.removal = Some(Removal { change: f.change.clone(), evidence: f.evidence.clone() });
            Ok(())
        }
    }
}

/// Through the memory's own delete, its index line first.
pub fn remove(ghost: &Ghost, s: &Save) -> Result<(), String> {
    if let Some(why) = &s.kept_because {
        return Err(why.clone());
    }
    let m = resolve(ghost, &s.memory)
        .filter(|b| b.is_memory())
        .ok_or_else(|| format!("{} is not a memory in the harness now", s.memory))?;
    let delete = delete_of(m)?;
    let serve = m.value("serve").ok_or_else(|| format!("{}'s serve is not bound", s.memory))?;
    let memory = Memory::of(m).ok_or_else(|| format!("{}'s store is not bound", s.memory))??;
    let path = s.path.as_deref().ok_or("its call named no path")?;
    let calls = forget(memory.index.as_deref(), path, &delete).map_err(|e| format!("{e:#}"))?;
    run(serve, &calls).map_err(|e| format!("{e:#}"))
}
