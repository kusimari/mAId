//! Moving the rules a bring-in saved to memory, and those in its older rules
//! files, into its own text as one proposal on its source. See project.md
//! "My harness", Adaptation.

use super::finding::{Evidence, Finding, Kind};
use super::saves::Save;
use crate::experience::squash;
use crate::expression::delivery::fnv1a;
use ghost::{BringIn, Ghost};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

/// Its key, so a decided move is not offered again, and the memory to
/// remove once it lands.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Move {
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<String>,
}

/// One rule to move: its text, where it is, and what decides it.
struct Rule {
    text: String,
    at: String,
    from: String,
    moved: Move,
}

/// An older rules file is a bound config value holding `- ` entries under
/// a `## ` heading. A borrowed bring-in's files are never read.
fn older(b: &BringIn) -> Vec<(String, String)> {
    let Some(d) = b.declaration().filter(|_| b.lender().is_none()) else {
        return vec![];
    };
    let state: BTreeSet<&str> = d.state.iter().flat_map(|s| s.keys()).collect();
    let files =
        d.config.keys().filter(|k| !state.contains(k.as_str())).filter_map(|k| b.values.get(k));
    let read = |at: &String| Some((at.clone(), ghost::contract::read_small(Path::new(at)).ok()?));
    files
        .filter(|at| Path::new(at).is_absolute())
        .filter_map(read)
        .filter(|(_, t)| t.lines().any(|l| l.starts_with("## ")))
        .collect()
}

/// A rule drops its date lead and keeps its indented lines, but not where
/// it came from.
fn rules_in(text: &str) -> Vec<String> {
    let (mut rules, mut open) = (Vec::<String>::new(), false);
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("- ") {
            let dated =
                rest.split_once(" · ").filter(|(d, _)| d.len() == 10 && d.as_bytes()[4] == b'-');
            rules.push(dated.map_or(rest, |(_, r)| r).trim().to_string());
            open = true;
        } else if open && line.starts_with("  ") && !line.trim().is_empty() {
            if let Some(last) = rules.last_mut().filter(|_| !line.trim().starts_with("· source:"))
            {
                let _ = write!(last, "\n{}", line.trim());
            }
        } else if !line.trim().is_empty() {
            open = false;
        }
    }
    rules
}

fn key(thing: &str, rule: &str) -> String {
    format!("rule:{thing}:{}", squash(rule).to_lowercase())
}

/// Every rule of `b` not held already. An older file is read again only
/// once it changed, and then gives only its new rules.
fn rules_of(b: &BringIn, saves: &[Save], held: &BTreeSet<String>) -> (Vec<Rule>, Vec<Move>) {
    let thing = b.id();
    let saved = saves.iter().filter(|s| s.thing.as_deref() == Some(&thing) && !s.removed);
    let mut rules: Vec<Rule> = saved
        .filter_map(|s| {
            let text = s.rule.clone()?;
            let path = s.path.as_deref().unwrap_or_default();
            let from = format!("saved in memory: {} {path}", s.memory);
            Some(Rule {
                moved: Move {
                    key: key(&thing, &text),
                    memory: Some(format!("{} {path}", s.memory)),
                },
                at: s.at.clone(),
                from,
                text,
            })
        })
        .filter(|r| !held.contains(&r.moved.key))
        .collect();
    let mut files = vec![];
    for (at, text) in older(b) {
        let file_key = format!("file:{at}#{:016x}", fnv1a(&text));
        let new: Vec<String> =
            rules_in(&text).into_iter().filter(|r| !held.contains(&key(&thing, r))).collect();
        if held.contains(&file_key) || new.is_empty() {
            continue;
        }
        let rule = |r: String| Rule {
            moved: Move { key: key(&thing, &r), memory: None },
            at: at.clone(),
            from: format!("older file: {at}"),
            text: r,
        };
        rules.extend(new.into_iter().map(rule));
        files.push(Move { key: file_key, memory: None });
    }
    (rules, files)
}

/// One move per bring-in with rules to move: a nature finding and what it
/// moves.
pub fn items(ghost: &Ghost, saves: &[Save], held: &BTreeSet<String>) -> Vec<(Finding, Vec<Move>)> {
    let declared = ghost.bring_ins.iter().filter(|b| b.declaration().is_some());
    declared.filter_map(|b| item(b, rules_of(b, saves, held))).collect()
}

fn item(b: &BringIn, (rules, files): (Vec<Rule>, Vec<Move>)) -> Option<(Finding, Vec<Move>)> {
    if rules.is_empty() {
        return None;
    }
    let mut edit = format!("Add each rule to {}'s text, under the section it names:\n\n", b.name);
    for r in &rules {
        let _ = writeln!(
            edit,
            "- {}\n  ({})",
            r.text.lines().map(str::trim).collect::<Vec<_>>().join("\n  "),
            r.from
        );
    }
    let first = |t: &str| t.lines().next().unwrap_or_default().trim().to_string();
    let what = if rules.len() == 1 {
        "1 taught rule".to_string()
    } else {
        format!("{} taught rules", rules.len())
    };
    let finding = Finding {
        thing: Some(b.id()),
        kind: Kind::Nature,
        change: format!("move {what} into {}'s text", b.name),
        edit: Some(edit.trim_end().to_string()),
        evidence: rules
            .iter()
            .map(|r| Evidence { quote: first(&r.text), at: Some(r.at.clone()) })
            .collect(),
        ..Finding::default()
    };
    let moves = rules.into_iter().map(|r| r.moved).chain(files).collect();
    Some((finding, moves))
}

pub fn remove_line(moves: &[Move]) -> Option<String> {
    let memories: Vec<&str> = moves.iter().filter_map(|m| m.memory.as_deref()).collect();
    let line = format!(
        "Once this lands, remove these memories so the rules are not in two places: {}.",
        memories.join(", ")
    );
    (!memories.is_empty()).then_some(line)
}
