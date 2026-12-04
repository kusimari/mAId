//! The rules a bring-in keeps in a persona's memory, moved into its own
//! text. A bring-in that learns during a session (writing-style's "new
//! rule:") saves to the persona's memory through the memory's own server,
//! tagging the memory `metadata.bring-in: <name>` (a `Save` with its
//! `thing`). At the batch the core offers one item per bring-in with
//! tagged rules: move those rules, and any in its older rules files, into
//! its text, as a proposal on its source. See project.md "My harness",
//! Adaptation.

use super::save::Save;
use super::{id, Evidence, Finding, Kind, Op};
use crate::experience::squash;
use ghost::{BringIn, Ghost};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

/// What a move item carries, so a decided move is not offered again: its
/// key, and the memory to remove once it lands.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Move {
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<String>,
}

/// One older rules file: its path, its key, and its rules.
struct Older {
    path: String,
    key: String,
    rules: Vec<String>,
}

/// An own bring-in's older rules files: each bound config value that is
/// not a state tier and is a file in the tier shape, `- ` entries under a
/// `## ` heading. A rule is its entry line without the date lead, with the
/// indented lines under it. A borrowed bring-in's files are never moved.
fn older(b: &BringIn) -> Vec<Older> {
    let own = b
        .record
        .as_ref()
        .is_some_and(|r| r.tenure == ghost::parts::Tenure::Own);
    let Some(d) = b.declaration().filter(|_| own) else {
        return vec![];
    };
    let tiers: BTreeSet<&str> = d.state.iter().flat_map(|s| s.keys()).collect();
    let Some(values) = b.record.as_ref().map(|r| &r.values) else {
        return vec![];
    };
    let mut out = vec![];
    for key in d.config.keys().filter(|k| !tiers.contains(k.as_str())) {
        let Some(at) = values.get(key) else {
            continue;
        };
        if !Path::new(at).is_absolute() {
            continue;
        }
        let Ok(text) = ghost::contract::read_small(Path::new(at)) else {
            continue;
        };
        if !text.lines().any(|l| l.starts_with("## ")) {
            continue;
        }
        let (mut rules, mut open) = (Vec::<String>::new(), false);
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("- ") {
                let rest = match rest.split_once(" · ") {
                    Some((date, r)) if is_date(date) => r,
                    _ => rest,
                };
                rules.push(rest.trim().to_string());
                open = true;
            } else if open && line.starts_with("  ") && !line.trim().is_empty() {
                // Its example stays with it; where it came from does not
                // belong in the skill's text.
                if !line.trim().starts_with("· source:") {
                    if let Some(last) = rules.last_mut() {
                        let _ = write!(last, "\n{}", line.trim());
                    }
                }
            } else if !line.trim().is_empty() {
                open = false;
            }
        }
        if rules.is_empty() {
            continue;
        }
        out.push(Older {
            key: format!(
                "file:{at}#{:016x}",
                crate::expression::delivery::fnv1a(&text)
            ),
            path: at.clone(),
            rules,
        });
    }
    out
}

fn is_date(s: &str) -> bool {
    s.len() == 10 && s.as_bytes()[4] == b'-' && s.as_bytes()[7] == b'-'
}

fn rule_key(thing: &str, rule: &str) -> String {
    format!("rule:{thing}:{}", squash(rule).to_lowercase())
}

/// The move items: one per bring-in with rules to move that no decided or
/// waiting move already holds (`held`). Each is a nature finding on the
/// bring-in carrying the text to add, and the keys it moves. An older file
/// is read again only once it changed, and then gives only its new rules.
pub fn items(ghost: &Ghost, saved: &[Save], held: &BTreeSet<String>) -> Vec<(Finding, Vec<Move>)> {
    let mut out = vec![];
    for b in ghost.bring_ins.iter().filter(|b| b.declaration().is_some()) {
        let thing = id(b);
        let mine: Vec<&Save> = saved
            .iter()
            .filter(|s| {
                s.thing.as_deref() == Some(thing.as_str())
                    && !held.contains(&rule_key(&thing, s.rule()))
            })
            .collect();
        let files: Vec<Older> = older(b)
            .into_iter()
            .filter(|o| !held.contains(&o.key))
            .map(|mut o| {
                o.rules.retain(|r| !held.contains(&rule_key(&thing, r)));
                o
            })
            .filter(|o| !o.rules.is_empty())
            .collect();
        if mine.is_empty() && files.is_empty() {
            continue;
        }
        let (mut edit, mut evidence, mut moves, mut n) = (String::new(), vec![], vec![], 0);
        let _ = writeln!(
            edit,
            "Add each rule to {}'s text, under the section it names:\n",
            b.name
        );
        for s in &mine {
            n += 1;
            let _ = writeln!(edit, "- {}", indent(s.rule()));
            let _ = writeln!(edit, "  (saved in memory: {} {})", s.memory, s.path);
            evidence.push(Evidence {
                quote: first_line(s.rule()),
                at: Some(s.at.clone()),
            });
            moves.push(Move {
                key: rule_key(&thing, s.rule()),
                memory: Some(format!("{} {}", s.memory, s.path)),
            });
        }
        for o in &files {
            for r in &o.rules {
                n += 1;
                let _ = writeln!(edit, "- {}", indent(r));
                let _ = writeln!(edit, "  (older file: {})", o.path);
                evidence.push(Evidence {
                    quote: first_line(r),
                    at: Some(o.path.clone()),
                });
                moves.push(Move {
                    key: rule_key(&thing, r),
                    memory: None,
                });
            }
            moves.push(Move {
                key: o.key.clone(),
                memory: None,
            });
        }
        let what = match n {
            1 => "1 taught rule".to_string(),
            n => format!("{n} taught rules"),
        };
        out.push((
            Finding {
                thing: Some(thing),
                kind: Kind::Nature,
                tier: None,
                op: Op::Add,
                persona: None,
                guess: false,
                title: None,
                memory_type: None,
                change: format!("move {what} into {}'s text", b.name),
                entry: None,
                edit: Some(edit.trim_end().to_string()),
                evidence,
                contradicts: None,
                route: None,
                save: None,
            },
            moves,
        ));
    }
    out
}

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or_default().trim().to_string()
}

/// A rule's later lines, indented under its bullet.
fn indent(s: &str) -> String {
    s.lines().map(str::trim).collect::<Vec<_>>().join("\n  ")
}

/// The proposal's last line: the memories to remove once it lands.
pub fn remove_line(moves: &[Move]) -> Option<String> {
    let memories: Vec<&str> = moves.iter().filter_map(|m| m.memory.as_deref()).collect();
    (!memories.is_empty()).then(|| {
        format!(
            "Once this lands, remove these memories so the rules are not in two places: {}.",
            memories.join(", ")
        )
    })
}
