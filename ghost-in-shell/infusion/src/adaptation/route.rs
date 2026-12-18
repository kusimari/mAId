//! Routing: where a finding goes on the ghost as it is now. A habit is
//! written to its persona's memory; nature on an own bring-in with a source
//! is a proposal; anything else is a note. See the initiative spec
//! `harness-core`, "What forms the ghost" (route).

use super::finding::{Finding, Kind, Need, Op};
use super::memory::{argv, ROOT};
use ghost::memory::Memory;
use ghost::Source;
use ghost::{BringIn, Ghost};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

/// What the reflector calls the core, its own agent and the reflect skill.
pub const HARNESS: &str = "harness";

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "lowercase", tag = "is")]
pub enum Action {
    /// Through the memory's own server.
    Memory {
        serve: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        index: Option<PathBuf>,
        /// Set only for a remove.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delete: Option<String>,
    },
    /// A backlog item, or a worktree to a PR, on the source.
    Proposal {
        source: Option<Source>,
        worktree: bool,
    },
    Note {
        to: String,
    },
    Already {
        store: String,
    },
    /// The person names the persona first.
    Unplaced,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub target: Option<String>,
    pub persona: Option<String>,
    pub action: Action,
    pub needs: Vec<Need>,
}

/// `<part>/<name>`, or a name only one part has.
pub fn resolve<'a>(ghost: &'a Ghost, thing: &str) -> Option<&'a BringIn> {
    let mut declared = ghost.bring_ins.iter().filter(|b| b.declaration().is_some());
    match thing.split_once('/') {
        Some((part, name)) => declared.find(|b| b.part == part && b.name == name),
        None => {
            let hits: Vec<&BringIn> = declared.filter(|b| b.name == thing).collect();
            (hits.len() == 1).then(|| hits[0])
        }
    }
}

/// The one memory of a persona, when exactly one part's memory is theirs.
pub fn memory_of<'a>(ghost: &'a Ghost, persona: Option<&str>) -> Option<&'a BringIn> {
    let persona = persona?;
    let hits: Vec<&BringIn> = ghost
        .bring_ins
        .iter()
        .filter(|b| b.is_memory() && b.persona.as_deref() == Some(persona))
        .collect();
    (hits.len() == 1).then(|| hits[0])
}

pub fn place(ghost: &Ghost, f: &Finding) -> Result<Placed, String> {
    let thing = f.thing.as_deref().filter(|t| !t.is_empty());
    if thing == Some(HARNESS) {
        if f.kind == Kind::Habit {
            return Err("the harness has no memory; a change to it is nature".into());
        }
        let action = Action::Proposal { source: ghost.harness.clone(), worktree: f.worktree() };
        return Ok(Placed { target: Some(HARNESS.into()), persona: None, action, needs: vec![] });
    }
    let named = match thing {
        Some(t) => {
            Some(resolve(ghost, t).ok_or_else(|| format!("{t} names nothing in the harness"))?)
        }
        None => None,
    };
    let Some(b) = named.or_else(|| memory_of(ghost, f.persona.as_deref())) else {
        return match f.kind {
            Kind::Nature => Err("names nothing in the harness".into()),
            Kind::Habit => Ok(Placed {
                target: None,
                persona: f.persona.clone(),
                action: Action::Unplaced,
                needs: vec![Need::Persona],
            }),
        };
    };
    let other_persona = f.persona.as_deref().is_some_and(|p| Some(p) != b.persona.as_deref());
    let action = match (b.lender(), f.kind, &b.source) {
        (Some(from), ..) => Action::Note { to: from.into() },
        (None, Kind::Nature, None) => Action::Note { to: "the owner".into() },
        (None, Kind::Nature, Some(s)) => {
            Action::Proposal { source: Some(s.clone()), worktree: f.worktree() }
        }
        (None, Kind::Habit, _) => habit(b, f)?,
    };
    Ok(Placed {
        target: Some(b.id()),
        persona: b.persona.clone(),
        action,
        needs: (f.guess || other_persona).then_some(Need::Persona).into_iter().collect(),
    })
}

fn habit(b: &BringIn, f: &Finding) -> Result<Action, String> {
    let id = b.id();
    if f.entry.as_deref().is_none_or(|e| e.trim().is_empty()) {
        return Err("a habit with no entry to write".into());
    }
    if !b.is_memory() {
        return Err(format!("{id} is no memory: a habit goes to a persona's memory"));
    }
    let m = Memory::of(b).ok_or_else(|| format!("{id}'s store is not bound"))??;
    if let Some(index) = b.value("index").filter(|i| !one_dir_deep(i)) {
        // The server serves one dir, and the index and every memory sit in it.
        return Err(format!("index {index} is not <dir>/<file> in its store"));
    }
    let serve = b
        .value("serve")
        .ok_or_else(|| format!("{id}'s serve is not bound, so its memory cannot be written"))?;
    argv(serve).map_err(|e| e.to_string())?;
    let delete = match f.op {
        Op::Add => None,
        Op::Remove => Some(delete_of(b)?),
    };
    let title =
        f.title.as_deref().filter(|t| !t.trim().is_empty()).ok_or("a memory with no title")?;
    let slug = slug(title);
    if f.op == Op::Add && m.holds(&slug) {
        return Ok(Action::Already { store: b.store_key().unwrap_or_default().into() });
    }
    // With no index to look in, the server's refusal to create over a file
    // is the guard left.
    let there = m.file_of(&format!("{ROOT}/{slug}.md")).is_some_and(|f| f.exists());
    if f.op == Op::Add && there {
        return Err(format!(
            "a memory file {slug}.md is there but not in the index (remove it from the store, or answer no)"
        ));
    }
    Ok(Action::Memory { serve: serve.into(), index: m.index, delete })
}

fn one_dir_deep(index: &str) -> bool {
    let parts: Vec<Component> = Path::new(index).components().collect();
    parts.len() == 2 && parts.iter().all(|c| matches!(c, Component::Normal(_)))
}

/// The memory's declared delete, when the ghost may use it.
pub fn delete_of(m: &BringIn) -> Result<String, String> {
    if let Some(from) = m.lender() {
        return Err(format!(
            "{} is borrowed from {from}, so the ghost changes nothing in it",
            m.id()
        ));
    }
    m.declaration()
        .and_then(|d| d.delete.clone())
        .ok_or_else(|| format!("{} declares no delete tool", m.id()))
}

/// A file name from a title: lowercase letters and digits, `-` between.
pub fn slug(title: &str) -> String {
    let s: String = title
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { ' ' })
        .collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join("-");
    match s.is_empty() {
        true => "memory".into(),
        false => s.chars().take(60).collect(),
    }
}
