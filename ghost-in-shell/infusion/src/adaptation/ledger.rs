//! The ledger: what each reflection saw and what the person decided, one
//! JSON line each in `<state>/ledger.jsonl`, so the ghost can tell
//! whether it is getting better: the same corrections no longer repeated,
//! fewer refusals, fewer bring-in changes needed, and per memory, how many
//! of the session's saves were kept and how many removed.

use crate::adaptation::{Correction, Outcome, Save};
use crate::experience::{Bundle, Struggle};
use anyhow::{Context, Result};
use ghost::config::Config;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "lowercase", tag = "is")]
pub enum Record {
    /// What one reflection on a session saw. A session reflected on again
    /// counts by its last.
    Seen {
        at: String,
        session: String,
        /// Per thing (`tool:<name>`, or `session`), per kind of struggle.
        friction: BTreeMap<String, BTreeMap<String, usize>>,
        /// One thing per correction the reflector found.
        corrections: Vec<String>,
        /// Each memory the session saved: `<memory> <path>`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        saves: Vec<String>,
    },
    /// A save the person removed.
    Removed {
        at: String,
        session: String,
        memory: String,
        path: String,
    },
    /// A session the person left out without reflecting on it.
    Dismissed { at: String, session: String },
    /// One decided item.
    Decided {
        at: String,
        session: String,
        thing: String,
        outcome: String,
        change: String,
        /// For a move into a bring-in's text: the keys of what it moved.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        moved: Vec<String>,
    },
}

fn append(config: &Config, records: &[Record]) -> Result<()> {
    if records.is_empty() {
        return Ok(());
    }
    let path = config.ledger();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut text = String::new();
    for r in records {
        text.push_str(&serde_json::to_string(r)?);
        text.push('\n');
    }
    // One write, appended: small enough to land whole.
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .with_context(|| format!("cannot write {}", path.display()))
}

fn kind(s: Struggle) -> &'static str {
    match s {
        Struggle::Interrupt => "interrupts",
        Struggle::Refusal => "refusals",
        Struggle::Error => "errors",
        Struggle::Retry => "retries",
    }
}

pub fn seen(
    config: &Config,
    bundle: &Bundle,
    corrections: &[Correction],
    saves: &[Save],
) -> Result<()> {
    let mut friction: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    for (s, tool) in bundle.struggles() {
        let thing = tool.map_or("session".into(), |t| format!("tool:{t}"));
        *friction
            .entry(thing)
            .or_default()
            .entry(kind(s).into())
            .or_default() += 1;
    }
    append(
        config,
        &[Record::Seen {
            at: ghost::time::now(),
            session: bundle.session.clone(),
            friction,
            corrections: corrections
                .iter()
                .map(|c| c.thing.clone().unwrap_or_else(|| "unplaced".into()))
                .collect(),
            saves: saves
                .iter()
                .map(|s| format!("{} {}", s.memory, s.path))
                .collect(),
        }],
    )
}

/// Record a save the person removed.
pub fn removed(config: &Config, session: &str, memory: &str, path: &str) -> Result<()> {
    append(
        config,
        &[Record::Removed {
            at: ghost::time::now(),
            session: session.into(),
            memory: memory.into(),
            path: path.into(),
        }],
    )
}

/// One record per decided item: its outcome, the change it named, and
/// what a move into a bring-in's text moved.
pub fn decided(
    config: &Config,
    session: &str,
    out: &[(Outcome, String, Vec<String>)],
) -> Result<()> {
    let at = ghost::time::now();
    let records: Vec<Record> = out
        .iter()
        .filter(|(o, ..)| matches!(o.outcome.as_str(), "accepted" | "declined" | "already"))
        .map(|(o, change, moved)| Record::Decided {
            at: at.clone(),
            session: session.into(),
            thing: o.thing.clone(),
            outcome: o.outcome.clone(),
            change: change.clone(),
            moved: moved.clone(),
        })
        .collect();
    append(config, &records)
}

/// Every key a decided move holds, accepted or declined: what is not
/// offered again.
pub fn moved(config: &Config) -> Result<std::collections::BTreeSet<String>> {
    Ok(read(config)?
        .into_iter()
        .flat_map(|r| match r {
            Record::Decided { moved, .. } => moved,
            _ => vec![],
        })
        .collect())
}

/// Record that the person left a session out.
pub fn dismissed(config: &Config, session: &str) -> Result<()> {
    append(
        config,
        &[Record::Dismissed {
            at: ghost::time::now(),
            session: session.into(),
        }],
    )
}

pub fn read(config: &Config) -> Result<Vec<Record>> {
    let path = config.ledger();
    let text = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
    };
    // A line that does not read (a write cut short) is left out.
    Ok(text
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect())
}

/// What this session already decided: `<thing>: <outcome>: <change>`.
pub fn decided_in(config: &Config, session: &str) -> Result<Vec<String>> {
    Ok(read(config)?
        .into_iter()
        .filter_map(|r| match r {
            Record::Decided {
                session: s,
                thing,
                outcome,
                change,
                ..
            } if s == session => Some(format!("{thing}: {outcome}: {change}")),
            _ => None,
        })
        .collect())
}

#[derive(Serialize, Debug, Default, Clone, PartialEq)]
pub struct Row {
    pub thing: String,
    pub sessions: usize,
    pub corrections: usize,
    pub refusals: usize,
    pub interrupts: usize,
    pub errors: usize,
    pub retries: usize,
    /// Findings the person decided: accepted, declined or already there.
    pub decided: usize,
    pub accepted: usize,
    /// On a memory: the sessions' saves kept, and those the person removed.
    pub saves_kept: usize,
    pub saves_removed: usize,
}

/// Counts by thing, across sessions: each session's last `Seen`, and
/// every decision. A save counts once per session: removed when the person
/// removed it, else kept when its session's last reflection saw it.
pub fn summary(records: &[Record]) -> Vec<Row> {
    use std::collections::BTreeSet;
    let mut last: BTreeMap<&str, &Record> = BTreeMap::new();
    let mut rows: BTreeMap<String, Row> = BTreeMap::new();
    let mut sessions: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    let mut removed: BTreeSet<(&str, &str, &str)> = BTreeSet::new();
    for r in records {
        match r {
            Record::Seen { session, .. } => {
                last.insert(session, r);
            }
            Record::Removed {
                session,
                memory,
                path,
                ..
            } => {
                removed.insert((session, memory, path));
            }
            Record::Dismissed { .. } => {}
            Record::Decided {
                session,
                thing,
                outcome,
                ..
            } => {
                let row = rows.entry(thing.clone()).or_default();
                row.decided += 1;
                row.accepted += usize::from(outcome == "accepted");
                sessions.entry(thing.clone()).or_default().insert(session);
            }
        }
    }
    for (session, memory, _) in &removed {
        rows.entry(memory.to_string()).or_default().saves_removed += 1;
        sessions
            .entry(memory.to_string())
            .or_default()
            .insert(session);
    }
    for r in last.values() {
        let Record::Seen {
            session,
            friction,
            corrections,
            saves,
            ..
        } = r
        else {
            continue;
        };
        for s in saves {
            let Some((memory, path)) = s.split_once(' ') else {
                continue;
            };
            if !removed.contains(&(session.as_str(), memory, path)) {
                rows.entry(memory.into()).or_default().saves_kept += 1;
                sessions.entry(memory.into()).or_default().insert(session);
            }
        }
        for (thing, kinds) in friction {
            let row = rows.entry(thing.clone()).or_default();
            sessions.entry(thing.clone()).or_default().insert(session);
            for (k, n) in kinds {
                match k.as_str() {
                    "refusals" => row.refusals += n,
                    "interrupts" => row.interrupts += n,
                    "errors" => row.errors += n,
                    "retries" => row.retries += n,
                    _ => {}
                }
            }
        }
        for thing in corrections {
            rows.entry(thing.clone()).or_default().corrections += 1;
            sessions.entry(thing.clone()).or_default().insert(session);
        }
    }
    rows.into_iter()
        .map(|(thing, mut row)| {
            row.sessions = sessions.get(&thing).map_or(0, |s| s.len());
            row.thing = thing;
            row
        })
        .collect()
}

/// Sessions the person dismissed, each once.
pub fn dismissed_count(records: &[Record]) -> usize {
    records
        .iter()
        .filter_map(|r| match r {
            Record::Dismissed { session, .. } => Some(session.as_str()),
            _ => None,
        })
        .collect::<std::collections::BTreeSet<_>>()
        .len()
}

pub fn render(rows: &[Row], dismissed: usize) -> String {
    let tail = match dismissed {
        0 => String::new(),
        n => format!("dismissed without reflection: {n} sessions\n"),
    };
    if rows.is_empty() {
        return format!("the ledger is empty: no reflection yet\n{tail}");
    }
    let mut s = String::from(
        "thing: sessions, corrections, refusals, interrupts, errors, retries, findings decided/accepted, saves kept/removed\n",
    );
    for r in rows {
        s.push_str(&format!(
            "  {}: {}, {}, {}, {}, {}, {}, {}/{}, {}/{}\n",
            r.thing,
            r.sessions,
            r.corrections,
            r.refusals,
            r.interrupts,
            r.errors,
            r.retries,
            r.decided,
            r.accepted,
            r.saves_kept,
            r.saves_removed
        ));
    }
    s + &tail
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::experience::Friction;
    use tempfile::TempDir;

    fn config(dir: &std::path::Path) -> Config {
        Config {
            state: dir.join("state"),
            candidates: true,
            old_names: vec![],
        }
    }

    fn bundle(session: &str, refusals: usize) -> Bundle {
        Bundle {
            session: session.into(),
            friction: (0..refusals)
                .map(|_| Friction {
                    at: "t:1".into(),
                    kind: Struggle::Refusal,
                    tool: Some("Edit".into()),
                    text: "no".into(),
                    truncated: false,
                })
                .collect(),
            ..Default::default()
        }
    }

    fn outcome(thing: &str, outcome: &str) -> (Outcome, String, Vec<String>) {
        (
            Outcome {
                n: 1,
                thing: thing.into(),
                outcome: outcome.into(),
                text: String::new(),
            },
            format!("change to {thing}"),
            vec![],
        )
    }

    #[test]
    fn a_session_reflected_twice_counts_its_last_reflection_and_every_decision() {
        let d = TempDir::new().unwrap();
        let c = config(d.path());
        let fix = |t: &str| Correction {
            at: None,
            thing: Some(t.into()),
        };
        seen(&c, &bundle("s1", 1), &[fix("a/style")], &[]).unwrap();
        decided(&c, "s1", &[outcome("a/style", "accepted")]).unwrap();
        seen(&c, &bundle("s1", 2), &[fix("a/style")], &[]).unwrap();
        decided(
            &c,
            "s1",
            &[outcome("a/mem", "declined"), outcome("a/x", "failed")],
        )
        .unwrap();
        seen(&c, &bundle("s2", 1), &[fix("a/style")], &[]).unwrap();
        let rows = summary(&read(&c).unwrap());
        let by = |t: &str| rows.iter().find(|r| r.thing == t).unwrap().clone();
        assert_eq!(by("tool:Edit").refusals, 3, "s1's last (2) and s2's (1)");
        assert_eq!(by("a/style").corrections, 2);
        assert_eq!(by("a/style").sessions, 2);
        assert_eq!((by("a/style").decided, by("a/style").accepted), (1, 1));
        assert_eq!((by("a/mem").decided, by("a/mem").accepted), (1, 0));
        assert!(
            rows.iter().all(|r| r.thing != "a/x"),
            "a failure is not decided"
        );
        assert_eq!(
            decided_in(&c, "s1").unwrap(),
            [
                "a/style: accepted: change to a/style",
                "a/mem: declined: change to a/mem"
            ]
        );
    }

    fn save(memory: &str, path: &str) -> Save {
        Save {
            n: 1,
            thing: None,
            memory: memory.into(),
            persona: None,
            path: path.into(),
            text: String::new(),
            now: None,
            name: None,
            body: String::new(),
            at: "t:1".into(),
            origin: crate::adaptation::SaveOrigin::Agent,
            words: None,
            created: true,
            kept_because: None,
            hash: String::new(),
            removal: None,
            removed: false,
        }
    }

    #[test]
    fn saves_count_kept_or_removed_per_memory_by_each_sessions_last_reflection() {
        let d = TempDir::new().unwrap();
        let c = config(d.path());
        let (a, b) = (
            save("p/mem", "/memories/a.md"),
            save("p/mem", "/memories/b.md"),
        );
        seen(&c, &bundle("s1", 0), &[], std::slice::from_ref(&a)).unwrap();
        // Reflected again: its last reflection saw two.
        seen(&c, &bundle("s1", 0), &[], &[a.clone(), b.clone()]).unwrap();
        removed(&c, "s1", "p/mem", "/memories/b.md").unwrap();
        // Another session's same path is its own save; reflected again after
        // the removal, the removed one is not seen and still counts once.
        seen(
            &c,
            &bundle("s2", 0),
            &[],
            &[b.clone(), save("w/mem", "/memories/c.md")],
        )
        .unwrap();
        removed(&c, "s2", "p/mem", "/memories/b.md").unwrap();
        seen(
            &c,
            &bundle("s2", 0),
            &[],
            &[save("w/mem", "/memories/c.md")],
        )
        .unwrap();
        let rows = summary(&read(&c).unwrap());
        let by = |t: &str| rows.iter().find(|r| r.thing == t).unwrap().clone();
        assert_eq!((by("p/mem").saves_kept, by("p/mem").saves_removed), (1, 2));
        assert_eq!(by("p/mem").sessions, 2);
        assert_eq!((by("w/mem").saves_kept, by("w/mem").saves_removed), (1, 0));
        let shown = render(&rows, 0);
        assert!(shown.contains(", saves kept/removed\n"), "{shown}");
        assert!(
            shown.contains("  p/mem: 2, 0, 0, 0, 0, 0, 0/0, 1/2\n"),
            "{shown}"
        );
    }

    #[test]
    fn an_empty_ledger_says_so_and_a_cut_line_is_left_out() {
        let d = TempDir::new().unwrap();
        let c = config(d.path());
        assert!(render(&summary(&read(&c).unwrap()), 0).contains("no reflection yet"));
        fs::create_dir_all(c.state.clone()).unwrap();
        fs::write(c.ledger(), "{\"is\":\"seen\",\"at\n").unwrap();
        assert!(read(&c).unwrap().is_empty());
    }
}
