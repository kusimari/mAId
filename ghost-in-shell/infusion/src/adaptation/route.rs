//! Routing: where a finding goes on the ghost as it is, and how it is
//! applied there. See the initiative spec `harness-core`, "Update:
//! adaptation".

use super::finding::{Finding, Kind, Op};
use super::{memory, removal};
use ghost::memory::Memory;
use ghost::parts::Source;
use ghost::{BringIn, Ghost};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

/// What the reflector calls the core, its own agent and the reflect skill.
pub const HARNESS: &str = "harness";

/// How an accepted item is applied.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "lowercase", tag = "is")]
pub enum Action {
    /// A persona's memory, through its server.
    Memory {
        serve: String,
        /// The index's bound path, read to place the index line.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        index: Option<PathBuf>,
        /// Set only for a remove.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delete: Option<String>,
    },
    /// A backlog item or a worktree to a PR, on the source.
    Proposal {
        source: Option<Source>,
        worktree: bool,
    },
    /// A note for the lender, or for whoever owns a report-only source.
    Note { to: String },
    /// Already in the memory: nothing to do.
    Already { store: String },
    /// Not placed on a persona yet: the person names one.
    Unplaced,
}

/// Why an item is left out of "ok" and needs its own answer.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Need {
    /// Learned only from tool or web content.
    ToolContent,
    /// A quote is the agent's words, not the person's.
    NotOwnWords,
    Contradiction,
    /// A guess about which persona it is for.
    Persona,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub target: Option<String>,
    pub persona: Option<String>,
    pub action: Action,
    pub needs: Vec<Need>,
}

pub(super) fn id(b: &BringIn) -> String {
    format!("{}/{}", b.part, b.name)
}

/// The bring-in a finding names: `<part>/<name>`, or a name only one part
/// records.
pub(super) fn resolve<'a>(ghost: &'a Ghost, thing: &str) -> Option<&'a BringIn> {
    let declared = ghost.bring_ins.iter().filter(|b| b.declaration().is_some());
    match thing.split_once('/') {
        Some((part, name)) => declared
            .into_iter()
            .find(|b| b.part == part && b.name == name),
        None => {
            let hits: Vec<&BringIn> = declared.filter(|b| b.name == thing).collect();
            (hits.len() == 1).then(|| hits[0])
        }
    }
}

pub(super) fn place(ghost: &Ghost, f: &Finding) -> Result<Placed, String> {
    let thing = f.thing.as_deref().filter(|t| !t.is_empty());
    if thing == Some(HARNESS) {
        if f.kind == Kind::Habit {
            return Err("the harness has no memory; a change to it is nature".into());
        }
        let worktree = f.route.as_deref() == Some("worktree") && f.edit.is_some();
        return Ok(Placed {
            target: Some(HARNESS.into()),
            persona: None,
            action: Action::Proposal {
                source: ghost.harness.clone(),
                worktree,
            },
            needs: vec![],
        });
    }
    let b = match thing {
        Some(t) => {
            Some(resolve(ghost, t).ok_or_else(|| format!("{t} names nothing in the harness"))?)
        }
        None => None,
    };
    let Some(b) = b.or_else(|| memory_of(ghost, f.persona.as_deref())) else {
        return match f.kind {
            Kind::Habit => Ok(Placed {
                target: None,
                persona: f.persona.clone(),
                action: Action::Unplaced,
                needs: vec![Need::Persona],
            }),
            Kind::Nature => Err("names nothing in the harness".into()),
        };
    };
    let mut needs = vec![];
    if f.guess
        || f.persona
            .as_deref()
            .is_some_and(|p| Some(p) != b.persona.as_deref())
    {
        needs.push(Need::Persona);
    }
    let action = match (b.lender(), f.kind) {
        (Some(from), _) => Action::Note { to: from.into() },
        (None, Kind::Nature) => match &b.source {
            None => Action::Note {
                to: "the owner".into(),
            },
            Some(source) => Action::Proposal {
                source: Some(source.clone()),
                worktree: f.route.as_deref() == Some("worktree") && f.edit.is_some(),
            },
        },
        (None, Kind::Habit) => habit(b, f)?,
    };
    Ok(Placed {
        target: Some(id(b)),
        persona: b.persona.clone(),
        action,
        needs,
    })
}

/// The one memory of a persona, when exactly one part's memory is theirs.
pub(super) fn memory_of<'a>(ghost: &'a Ghost, persona: Option<&str>) -> Option<&'a BringIn> {
    let persona = persona?;
    let hits: Vec<&BringIn> = ghost
        .bring_ins
        .iter()
        .filter(|b| b.is_memory() && b.persona.as_deref() == Some(persona))
        .collect();
    (hits.len() == 1).then(|| hits[0])
}

fn habit(b: &BringIn, f: &Finding) -> Result<Action, String> {
    if f.entry.as_deref().is_none_or(|e| e.trim().is_empty()) {
        return Err("a habit with no entry to write".into());
    }
    if !b.is_memory() {
        return Err(format!(
            "{} is no memory: a habit goes to a persona's memory",
            id(b)
        ));
    }
    let m = Memory::of(b).ok_or_else(|| format!("{}'s store is not bound", id(b)))??;
    // The server serves one dir as `/memories`, and the index and every
    // memory sit directly in it, so a write needs the index there.
    if let Some(index) = b.value("index") {
        let parts: Vec<_> = Path::new(index).components().collect();
        if parts.len() != 2 || !parts.iter().all(|c| matches!(c, Component::Normal(_))) {
            return Err(format!("index {index} is not <dir>/<file> in its store"));
        }
    }
    let serve = b.value("serve").ok_or_else(|| {
        format!(
            "{}'s serve is not bound, so its memory cannot be written",
            id(b)
        )
    })?;
    memory::argv(serve).map_err(|e| e.to_string())?;
    let delete = match f.op {
        Op::Remove => Some(removal::delete_of(b)?),
        Op::Add => None,
    };
    let title = f
        .title
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .ok_or("a memory with no title")?;
    let slug = slug(title);
    if f.op == Op::Add && m.holds(&slug) {
        return Ok(Action::Already {
            store: b.store_key().unwrap_or_default().into(),
        });
    }
    // With no index neither check can look, and the server's own refusal
    // of `memory_create` on a file that is there is the guard left.
    let file = m.file_of(&format!("{}/{slug}.md", memory::ROOT));
    if f.op == Op::Add && file.is_some_and(|f| f.exists()) {
        return Err(format!(
            "a memory file {slug}.md is there but not in the index (remove it from the store, or answer no)"
        ));
    }
    Ok(Action::Memory {
        serve: serve.into(),
        index: m.index,
        delete,
    })
}

/// A file name from a title: lowercase letters and digits, `-` between.
pub fn slug(title: &str) -> String {
    let s: String = title
        .chars()
        .map(|c| match c.is_ascii_alphanumeric() {
            true => c.to_ascii_lowercase(),
            false => '-',
        })
        .collect();
    let s = s
        .split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    match s.is_empty() {
        true => "memory".into(),
        false => s.chars().take(60).collect(),
    }
}
