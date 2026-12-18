//! The batch: one short list per session of what went to memory and what
//! the reflector proposes past the guards, kept until the person decides.
//! See the initiative spec `harness-core`, "Update: adaptation".

use super::finding::{Finding, Need, Op};
use super::moves::Move;
use super::route::Action;
use super::saves::Save;
use crate::experience::squash;
use crate::expression::delivery::check_id;
use crate::files;
use anyhow::Result;
use ghost::config::Config;
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Pending {
    pub n: usize,
    pub finding: Finding,
    /// `<part>/<name>`, or `harness`.
    pub target: Option<String>,
    pub persona: Option<String>,
    pub action: Action,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<Need>,
    /// Why applying it failed last time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// For a move into a bring-in's text: what it moves.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moves: Vec<Move>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Dropped {
    pub change: String,
    pub why: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Batch {
    pub session: String,
    pub saves: Vec<Save>,
    pub items: Vec<Pending>,
    #[serde(default)]
    pub dropped: Vec<Dropped>,
}

fn path(config: &Config, session: &str) -> Result<PathBuf> {
    check_id("session id", session)?;
    Ok(config.pending().join(format!("{session}.json")))
}

impl Batch {
    pub fn load(config: &Config, session: &str) -> Result<Batch> {
        let none = || Batch { session: session.into(), ..Batch::default() };
        Ok(files::read_json(&path(config, session)?)?.unwrap_or_else(none))
    }

    /// A batch with nothing left to decide or remove goes.
    pub fn keep(&self, config: &Config) -> Result<()> {
        let at = path(config, &self.session)?;
        let removable = self.saves.iter().any(|s| s.kept_because.is_none() && !s.removed);
        match self.items.is_empty() && !removable {
            true => files::remove(&at),
            false => files::write_atomic(&at, serde_json::to_string_pretty(self)?.as_bytes()),
        }
    }

    /// Every session's, in no order; one that does not read is left out.
    pub fn all(config: &Config) -> Result<Vec<Batch>> {
        let read = |p: PathBuf| files::read_json(&p).ok().flatten();
        Ok(files::list(&config.pending())?
            .into_iter()
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .filter_map(read)
            .collect())
    }
}

pub fn forget(config: &Config, session: &str) -> Result<()> {
    files::remove(&path(config, session)?)
}

/// The saves first, numbered, then one line per item, then what was dropped.
/// Every line is squashed, so no text can pass for another line.
pub fn text(b: &Batch) -> String {
    let removable = b.saves.iter().any(|s| s.kept_because.is_none() && !s.removed);
    let remove =
        if removable { " Answer \"remove <n>\" to delete a memory this session made." } else { "" };
    let first = b.items.first().map_or(1, |p| p.n);
    let example = if b.items.len() == 1 {
        format!("{first} yes")
    } else {
        format!("{first} yes, {} no", first + 1)
    };
    let mut s = match b.items.len() {
        0 => format!("Reflection on {}: nothing to decide.{remove}\n", b.session),
        n => format!(
            "Reflection on {}: {n} to decide. Answer \"ok\" for every item not marked \"answer it\", or per item (\"{example}\"), or \"none\", or \"skip\" to leave this session out.{remove}\n",
            b.session
        ),
    };
    if !b.saves.is_empty() {
        s.push_str(
            "  saved in memory this session (each stays unless you answer \"remove <n>\"):\n",
        );
    }
    for v in &b.saves {
        let _ = writeln!(s, "  {}. {}", v.n, squash(&save_line(v)));
    }
    for p in &b.items {
        let _ = writeln!(s, "  {}. {}", p.n, squash(&line(p)));
    }
    if !b.dropped.is_empty() {
        let _ = writeln!(s, "  dropped {}:", b.dropped.len());
    }
    for d in &b.dropped {
        let _ = writeln!(s, "    {}", squash(&format!("{}: {}", d.change, d.why)));
    }
    s
}

fn save_line(v: &Save) -> String {
    let thing = v.thing.as_deref().map(|t| format!("{t}, in ")).unwrap_or_default();
    let who = v.persona.as_deref().map(|p| format!(" [{p}]")).unwrap_or_default();
    let mut line = format!(
        "{thing}{}{who} {} {}: \"{}\"",
        v.memory,
        v.tool,
        v.path.as_deref().unwrap_or(""),
        v.text
    );
    if let Some(r) = &v.removal {
        let quote =
            r.evidence.first().map(|e| format!("; evidence \"{}\"", e.quote)).unwrap_or_default();
        let _ = write!(line, "; the reflector proposes removing it: {}{quote}", r.change);
    }
    if let Some(why) = &v.kept_because {
        let _ = write!(line, " ({why}: not removed here)");
    }
    if v.removed {
        line.push_str(" (removed)");
    }
    line
}

fn line(p: &Pending) -> String {
    let f = &p.finding;
    let thing = p.target.as_deref().unwrap_or("no thing named");
    let who = p.persona.as_deref().map(|x| format!(" [{x}]")).unwrap_or_default();
    let op = if f.op == Op::Add { "add" } else { "remove" };
    let what = f.entry.as_deref().unwrap_or(&f.change);
    let head = match &p.action {
        Action::Memory { .. } => format!(
            "habit, {thing} memory{who}: {op} {} \"{}\" ({}): \"{what}\"",
            f.memory_type.as_deref().unwrap_or("feedback"),
            f.title.as_deref().unwrap_or("memory"),
            f.change.trim()
        ),
        Action::Already { store } => {
            format!("habit, {thing}{who}: \"{what}\", already in {store}, no action")
        }
        Action::Proposal { source, worktree } => {
            let how = if *worktree { "worktree to a PR" } else { "backlog item" };
            format!(
                "{how}, {thing} (on {}): {}",
                super::apply::source_at(source.as_ref()),
                f.change
            )
        }
        Action::Note { to } => format!("note for {to}, {thing}: {}", f.change),
        Action::Unplaced => format!("habit, no persona placed{who}: {op} \"{what}\""),
    };
    let quote =
        f.evidence.first().map(|e| format!("; evidence \"{}\"", e.quote)).unwrap_or_default();
    let tags: Vec<&str> = p.needs.iter().map(|n| n.says()).chain(p.error.as_deref()).collect();
    let tags = if tags.is_empty() { String::new() } else { format!(" ({})", tags.join("; ")) };
    format!("{head}{quote}{tags}")
}
