//! Findings: what the reflector proposes, as data; the guards each one
//! passes are in `guards.rs`. See the initiative spec `harness-core`,
//! "Update: adaptation, with the person's guards".

use serde::{Deserialize, Serialize};

/// The reflector is asked for at most 7, so one that runs a little over
/// loses nothing; past this the batch is no longer short.
pub const CAP: usize = 10;

/// One line the person reads whole in the batch.
pub const MAX_ENTRY: usize = 200;

/// A persona memory's types (project.md "Memory").
pub const TYPES: [&str; 4] = ["user", "feedback", "project", "reference"];

pub const MIN_QUOTE: usize = 8;

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Habit,
    #[default]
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

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct Finding {
    /// A bring-in (`<part>/<name>`, or a name one part has), or `harness`.
    /// A habit may leave it out and name a persona.
    #[serde(default)]
    pub thing: Option<String>,
    pub kind: Kind,
    #[serde(default)]
    pub op: Op,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persona: Option<String>,
    /// The reflector is not sure which persona it is for.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guess: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub memory_type: Option<String>,
    pub change: String,
    /// The text a habit writes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    /// A concrete edit, for nature worked in a worktree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit: Option<String>,
    #[serde(default)]
    pub evidence: Vec<Evidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contradicts: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
    /// A save's path, as the brief lists it: the finding proposes removing it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save: Option<String>,
}

impl Finding {
    pub fn worktree(&self) -> bool {
        self.route.as_deref() == Some("worktree") && self.edit.is_some()
    }
}

#[derive(Deserialize, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct Reflection {
    #[serde(default)]
    pub findings: Vec<Finding>,
    #[serde(default)]
    pub corrections: Vec<Correction>,
}

/// Where the person corrected the agent, and about which thing.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Correction {
    #[serde(default)]
    pub at: Option<String>,
    #[serde(default)]
    pub thing: Option<String>,
}

/// Why an item is left out of "ok" and needs its own answer.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Need {
    ToolContent,
    NotOwnWords,
    Contradiction,
    Persona,
}

impl Need {
    pub fn says(self) -> &'static str {
        match self {
            Need::ToolContent => "answer it: learned only from tool or web content",
            Need::NotOwnWords => "answer it: a quote is not your own words",
            Need::Contradiction => "answer it: contradicts what is there",
            Need::Persona => "answer it: which persona?",
        }
    }
}
