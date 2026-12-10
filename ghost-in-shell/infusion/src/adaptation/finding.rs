//! Findings: what the reflector proposes, as data, and the guards each one
//! passes before it can be decided. See the initiative spec `harness-core`,
//! "Update: adaptation, with the person's guards".

use super::route::Need;
use crate::experience::{squash, Who};
use serde::{Deserialize, Serialize};

/// The most findings one batch carries. The reflector is asked for at
/// most 7, so a reflector that runs a little over loses nothing; past
/// this the batch is no longer short.
pub const CAP: usize = 10;

/// The longest habit entry: one line the person reads whole in the batch.
pub const MAX_ENTRY: usize = 200;

/// A persona memory's types (project.md "Memory").
pub const TYPES: [&str; 4] = ["user", "feedback", "project", "reference"];

pub const MIN_QUOTE: usize = 8;

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Habit,
    Nature,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Op {
    #[default]
    Add,
    Remove,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Evidence {
    pub quote: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Finding {
    /// A bring-in (`<part>/<name>`, or its name when only one part has
    /// it), or `harness`. A habit may leave it out and name a persona.
    #[serde(default)]
    pub thing: Option<String>,
    pub kind: Kind,
    #[serde(default)]
    pub op: Op,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persona: Option<String>,
    /// The reflector is not sure which persona this is for.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guess: bool,
    /// A memory's title and type (`user`, `feedback`, `project`,
    /// `reference`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub memory_type: Option<String>,
    /// One line: what changes.
    pub change: String,
    /// The text a habit writes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    /// A concrete edit, for a nature finding worked in a worktree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit: Option<String>,
    #[serde(default)]
    pub evidence: Vec<Evidence>,
    /// What it contradicts, quoted from the memory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contradicts: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
    /// The path of a memory this session saved, as the brief lists it:
    /// the finding proposes removing that save.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save: Option<String>,
}

#[derive(Deserialize, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct Reflection {
    #[serde(default)]
    pub findings: Vec<Finding>,
    /// Where the person corrected the agent, and about which thing.
    #[serde(default)]
    pub corrections: Vec<Correction>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Correction {
    #[serde(default)]
    pub at: Option<String>,
    #[serde(default)]
    pub thing: Option<String>,
}

/// Who said each quote: every text it is found in. `Err` when there is no
/// quote, or one is too short or not in the session.
pub fn evidence(texts: &[(Who, String)], f: &Finding) -> Result<Vec<Vec<Who>>, String> {
    if f.evidence.is_empty() {
        return Err("no evidence".into());
    }
    f.evidence
        .iter()
        .map(|e| {
            let q = squash(&e.quote);
            if q.chars().count() < MIN_QUOTE {
                return Err(format!("quote {:?} is too short", e.quote));
            }
            let whos: Vec<Who> = texts
                .iter()
                .filter(|(_, t)| t.contains(&q))
                .map(|(w, _)| *w)
                .collect();
            match whos.is_empty() {
                true => Err(format!("quote {:?} is not in the session", e.quote)),
                false => Ok(whos),
            }
        })
        .collect()
}

/// What the batch shows and a write puts in later context is one plain
/// line each, so the person sees all of it.
pub fn shape(f: &Finding) -> Result<(), String> {
    for (name, v) in [
        ("change", Some(f.change.as_str())),
        ("entry", f.entry.as_deref()),
        ("title", f.title.as_deref()),
        ("type", f.memory_type.as_deref()),
    ] {
        if v.is_some_and(|v| v.contains(['\n', '\r'])) {
            return Err(format!("its {name} spans more than one line"));
        }
    }
    if f.kind == Kind::Habit
        && f.entry
            .as_deref()
            .is_some_and(|e| e.chars().count() > MAX_ENTRY)
    {
        return Err(format!("its entry is longer than {MAX_ENTRY} characters"));
    }
    if f.title.as_deref().is_some_and(|t| t.contains(['[', ']'])) {
        return Err("its title holds [ or ], which an index line cannot carry".into());
    }
    if f.change.contains("](") {
        return Err("its change holds ](, which would read as an index link".into());
    }
    match f.memory_type.as_deref() {
        Some(t) if !TYPES.contains(&t) => {
            Err(format!("type {t} is not one of {}", TYPES.join(", ")))
        }
        _ => Ok(()),
    }
}

/// Why a habit's quotes are not all the person's: a quote also found in
/// tool or told text is tool content (the agent may only be repeating
/// it); one found only in the agent's words is not the person's.
pub fn not_own_words(sources: &[Vec<Who>]) -> Option<Need> {
    let others: Vec<&Vec<Who>> = sources
        .iter()
        .filter(|w| !w.contains(&Who::Person))
        .collect();
    if others.is_empty() {
        None
    } else if others
        .iter()
        .any(|w| w.iter().any(|x| matches!(x, Who::Tool | Who::Told)))
    {
        Some(Need::ToolContent)
    } else {
        Some(Need::NotOwnWords)
    }
}
