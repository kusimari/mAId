//! What the shell has installed, which each shell's adapter reads from its
//! own records. See the initiative spec `harness-core`, "What the ghost reads".

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Seen from a location: a project's own units and settings count there.
pub trait Installed: Send + Sync {
    /// Read once per call.
    fn read(&self, here: Option<&Path>) -> anyhow::Result<Listing>;

    /// The bring-in the harness (the core, its reflector and its reflect
    /// skill) ships with.
    fn adapter(&self) -> Option<&str> {
        None
    }

    /// From the environment the shell runs units in, for a declared path.
    fn var(&self, name: &str) -> Option<String> {
        std::env::var(name).ok().filter(|v| !v.is_empty())
    }
}

/// Every unit, enabled or not. Records the adapter does not understand are
/// named with why, so a shell that changed its formats is not taken to have
/// nothing installed.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
pub struct Listing {
    pub units: Vec<Unit>,
    pub not_understood: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Skill,
    Agent,
    Mcp,
    Plugin,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Unit {
    pub kind: Kind,
    /// A skill's dir, an agent's name, an MCP server's registered name.
    pub name: String,
    /// A skill's `SKILL.md`, an agent's file, a plugin's manifest. An MCP
    /// server has none of its own; a plugin may ship its `server.json`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<PathBuf>,
    /// Set only when it came through a marketplace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Origin>,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registration: Option<Registration>,
    /// A plugin's skills.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contents: Vec<Unit>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
pub struct Origin {
    pub marketplace: String,
    /// Set when the marketplace is a repo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<String>,
    /// `YYYY-MM-DD`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
pub struct Registration {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

impl Unit {
    pub fn new(kind: Kind, name: impl Into<String>) -> Unit {
        Unit {
            kind,
            name: name.into(),
            manifest: None,
            dir: None,
            from: None,
            enabled: true,
            registration: None,
            contents: vec![],
        }
    }
}

/// For a shell already read and for tests.
impl Installed for Vec<Unit> {
    fn read(&self, _: Option<&Path>) -> anyhow::Result<Listing> {
        Ok(Listing {
            units: self.clone(),
            not_understood: vec![],
        })
    }
}
