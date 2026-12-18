//! The ledger: what each reflection saw and what the person decided, one
//! JSON line each in `<state>/ledger.jsonl`, so the ghost can tell whether
//! it is getting better.

use super::batch::Pending;
use super::decide::Verdict;
use super::finding::Correction;
use super::saves::Save;
use crate::experience::{Bundle, Struggle};
use crate::files;
use anyhow::Result;
use ghost::config::Config;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "lowercase", tag = "is")]
pub enum Record {
    /// A session reflected on again counts by its last.
    Seen {
        at: String,
        session: String,
        /// Per thing (`tool:<name>`, or `session`), per kind of struggle.
        friction: BTreeMap<String, BTreeMap<Struggle, usize>>,
        /// One thing per correction the reflector found.
        corrections: Vec<String>,
        /// `<memory> <path>` per memory the session created and kept.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        saves: Vec<String>,
    },
    Removed {
        at: String,
        session: String,
        memory: String,
        path: String,
    },
    /// Left out without a reflection.
    Dismissed {
        at: String,
        session: String,
    },
    Decided {
        at: String,
        session: String,
        thing: String,
        outcome: Verdict,
        change: String,
        /// What a move into a bring-in's text moved.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        moved: Vec<String>,
    },
}

fn add(config: &Config, r: Record) -> Result<()> {
    files::append(&config.ledger(), &serde_json::to_string(&r)?)
}

pub fn seen(
    config: &Config,
    bundle: &Bundle,
    corrections: &[Correction],
    saves: &[Save],
) -> Result<()> {
    let mut friction: BTreeMap<String, BTreeMap<Struggle, usize>> = BTreeMap::new();
    for (s, tool) in bundle.struggles() {
        let thing = tool.map_or("session".into(), |t| format!("tool:{t}"));
        *friction.entry(thing).or_default().entry(s).or_default() += 1;
    }
    let corrections =
        corrections.iter().map(|c| c.thing.clone().unwrap_or_else(|| "unplaced".into())).collect();
    let made = saves.iter().filter(|s| {
        s.tool == super::saves::CREATE && s.kept_because.as_deref() != Some(super::saves::GONE)
    });
    let saves = made.map(|s| format!("{} {}", s.memory, s.path.as_deref().unwrap_or(""))).collect();
    add(
        config,
        Record::Seen {
            at: ghost::time::now(),
            session: bundle.session.clone(),
            friction,
            corrections,
            saves,
        },
    )
}

pub fn removed(config: &Config, session: &str, memory: &str, path: &str) -> Result<()> {
    let (session, memory, path) = (session.into(), memory.into(), path.into());
    add(config, Record::Removed { at: ghost::time::now(), session, memory, path })
}

pub fn decided(
    config: &Config,
    session: &str,
    thing: &str,
    outcome: Verdict,
    p: &Pending,
) -> Result<()> {
    let moved = p.moves.iter().map(|m| m.key.clone()).collect();
    let (session, thing, change) = (session.into(), thing.into(), p.finding.change.clone());
    add(config, Record::Decided { at: ghost::time::now(), session, thing, outcome, change, moved })
}

pub fn dismissed(config: &Config, session: &str) -> Result<()> {
    add(config, Record::Dismissed { at: ghost::time::now(), session: session.into() })
}

pub fn read(config: &Config) -> Result<Vec<Record>> {
    files::lines(&config.ledger())
}

/// Every key a decided move holds, accepted or declined: not offered again.
pub fn moved(config: &Config) -> Result<BTreeSet<String>> {
    let keys = |r: Record| match r {
        Record::Decided { moved, .. } => moved,
        _ => vec![],
    };
    Ok(read(config)?.into_iter().flat_map(keys).collect())
}

/// Each memory, path and time the person removed something from `session`.
pub fn removed_in(config: &Config, session: &str) -> Result<BTreeSet<(String, String, String)>> {
    let pair = |r: Record| match r {
        Record::Removed { session: s, memory, path, at } if s == session => {
            Some((memory, path, at))
        }
        _ => None,
    };
    Ok(read(config)?.into_iter().filter_map(pair).collect())
}

/// `<thing>: <outcome>: <change>` for each decision on `session`.
pub fn decided_in(config: &Config, session: &str) -> Result<Vec<String>> {
    let line = |r: Record| match r {
        Record::Decided { session: s, thing, outcome, change, .. } if s == session => {
            Some(format!("{thing}: {}: {change}", name(outcome)))
        }
        _ => None,
    };
    Ok(read(config)?.into_iter().filter_map(line).collect())
}

fn name<T: Serialize>(v: T) -> String {
    serde_json::to_value(v).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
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
    /// Accepted, declined or already there.
    pub decided: usize,
    pub accepted: usize,
    pub saves_kept: usize,
    pub saves_removed: usize,
}

#[derive(Default)]
struct Rows<'r>(BTreeMap<String, (Row, BTreeSet<&'r str>)>);

impl<'r> Rows<'r> {
    fn of(&mut self, thing: &str, session: &'r str) -> &mut Row {
        let (row, sessions) = self.0.entry(thing.into()).or_default();
        sessions.insert(session);
        row
    }
}

/// Counts by thing, across sessions: each session's last `Seen`, and every
/// decision. A save counts once per session: removed when the person
/// removed it, else kept when its session's last reflection saw it.
pub fn summary(records: &[Record]) -> Vec<Row> {
    let mut rows = Rows::default();
    let mut last: BTreeMap<&str, &Record> = BTreeMap::new();
    let mut removed: BTreeSet<(&str, String)> = BTreeSet::new();
    for r in records {
        match r {
            Record::Seen { session, .. } => _ = last.insert(session, r),
            Record::Removed { session, memory, path, .. } => {
                if removed.insert((session, format!("{memory} {path}"))) {
                    rows.of(memory, session).saves_removed += 1;
                }
            }
            Record::Decided { session, thing, outcome, .. } => {
                let row = rows.of(thing, session);
                row.decided += 1;
                row.accepted += usize::from(*outcome == Verdict::Accepted);
            }
            Record::Dismissed { .. } => {}
        }
    }
    for r in last.into_values() {
        count_seen(&mut rows, r, &removed);
    }
    let row = |(thing, (row, sessions)): (String, (Row, BTreeSet<&str>))| Row {
        thing,
        sessions: sessions.len(),
        ..row
    };
    rows.0.into_iter().map(row).collect()
}

fn count_seen<'r>(rows: &mut Rows<'r>, r: &'r Record, removed: &BTreeSet<(&str, String)>) {
    let Record::Seen { session, friction, corrections, saves, .. } = r else {
        return;
    };
    for s in saves.iter().filter(|s| !removed.contains(&(session.as_str(), s.to_string()))) {
        let memory = s.split_once(' ').map_or(s.as_str(), |(m, _)| m);
        rows.of(memory, session).saves_kept += 1;
    }
    for (thing, kinds) in friction {
        let row = rows.of(thing, session);
        for (k, n) in kinds {
            *match k {
                Struggle::Refusal => &mut row.refusals,
                Struggle::Interrupt => &mut row.interrupts,
                Struggle::Error => &mut row.errors,
                Struggle::Retry => &mut row.retries,
            } += n;
        }
    }
    for thing in corrections {
        rows.of(thing, session).corrections += 1;
    }
}

/// Sessions the person dismissed, each once.
pub fn dismissed_count(records: &[Record]) -> usize {
    let sessions = records.iter().filter_map(|r| match r {
        Record::Dismissed { session, .. } => Some(session),
        _ => None,
    });
    sessions.collect::<BTreeSet<_>>().len()
}

pub fn render(rows: &[Row], dismissed: usize) -> String {
    let tail = match dismissed {
        0 => String::new(),
        n => format!("dismissed without reflection: {n} sessions\n"),
    };
    if rows.is_empty() {
        return format!("the ledger is empty: no reflection yet\n{tail}");
    }
    let head = "thing: sessions, corrections, refusals, interrupts, errors, retries, findings decided/accepted, saves kept/removed\n";
    let line = |r: &Row| {
        format!(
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
        )
    };
    format!("{head}{}{tail}", rows.iter().map(line).collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::experience::Friction;
    use std::fs;
    use tempfile::TempDir;

    fn config(dir: &std::path::Path) -> Config {
        Config { state: dir.join("state"), candidates: true }
    }

    fn bundle(session: &str, refusals: usize) -> Bundle {
        let refusal = || Friction {
            at: "t:1".into(),
            kind: Struggle::Refusal,
            tool: Some("Edit".into()),
            text: "no".into(),
            truncated: false,
        };
        Bundle {
            session: session.into(),
            friction: (0..refusals).map(|_| refusal()).collect(),
            ..Default::default()
        }
    }

    fn item(thing: &str) -> Pending {
        let finding =
            super::super::Finding { change: format!("change to {thing}"), ..Default::default() };
        Pending {
            n: 1,
            finding,
            target: None,
            persona: None,
            action: super::super::Action::Unplaced,
            needs: vec![],
            error: None,
            moves: vec![],
        }
    }

    #[test]
    fn a_session_reflected_twice_counts_its_last_reflection_and_every_decision() {
        let d = TempDir::new().unwrap();
        let c = config(d.path());
        let fix = |t: &str| Correction { at: None, thing: Some(t.into()) };
        seen(&c, &bundle("s1", 1), &[fix("a/style")], &[]).unwrap();
        decided(&c, "s1", "a/style", Verdict::Accepted, &item("a/style")).unwrap();
        seen(&c, &bundle("s1", 2), &[fix("a/style")], &[]).unwrap();
        decided(&c, "s1", "a/mem", Verdict::Declined, &item("a/mem")).unwrap();
        seen(&c, &bundle("s2", 1), &[fix("a/style")], &[]).unwrap();
        let rows = summary(&read(&c).unwrap());
        let by = |t: &str| rows.iter().find(|r| r.thing == t).unwrap().clone();
        assert_eq!(by("tool:Edit").refusals, 3, "s1's last (2) and s2's (1)");
        assert_eq!((by("a/style").corrections, by("a/style").sessions), (2, 2));
        assert_eq!((by("a/style").decided, by("a/style").accepted), (1, 1));
        assert_eq!((by("a/mem").decided, by("a/mem").accepted), (1, 0));
        assert_eq!(
            decided_in(&c, "s1").unwrap(),
            ["a/style: accepted: change to a/style", "a/mem: declined: change to a/mem"]
        );
    }

    fn save(memory: &str, path: &str) -> Save {
        serde_json::from_value(
            serde_json::json!({"n": 1, "memory": memory, "persona": null, "tool": "memory_create",
            "path": path, "text": "", "at": "t"}),
        )
        .unwrap()
    }

    #[test]
    fn saves_count_kept_or_removed_per_memory_by_each_sessions_last_reflection() {
        let d = TempDir::new().unwrap();
        let c = config(d.path());
        let (a, b) = (save("p/mem", "/memories/a.md"), save("p/mem", "/memories/b.md"));
        seen(&c, &bundle("s1", 0), &[], std::slice::from_ref(&a)).unwrap();
        seen(&c, &bundle("s1", 0), &[], &[a.clone(), b.clone()]).unwrap();
        removed(&c, "s1", "p/mem", "/memories/b.md").unwrap();
        // Another session's same path is its own save.
        seen(&c, &bundle("s2", 0), &[], &[b.clone(), save("w/mem", "/memories/c.md")]).unwrap();
        removed(&c, "s2", "p/mem", "/memories/b.md").unwrap();
        seen(&c, &bundle("s2", 0), &[], &[save("w/mem", "/memories/c.md")]).unwrap();
        let rows = summary(&read(&c).unwrap());
        let by = |t: &str| rows.iter().find(|r| r.thing == t).unwrap().clone();
        assert_eq!(
            (by("p/mem").saves_kept, by("p/mem").saves_removed, by("p/mem").sessions),
            (1, 2, 2)
        );
        assert_eq!((by("w/mem").saves_kept, by("w/mem").saves_removed), (1, 0));
        let shown = render(&rows, 0);
        assert!(shown.contains("  p/mem: 2, 0, 0, 0, 0, 0, 0/0, 1/2\n"), "{shown}");
    }

    #[test]
    fn an_empty_ledger_says_so_and_a_cut_line_is_left_out() {
        let d = TempDir::new().unwrap();
        let c = config(d.path());
        assert!(render(&summary(&read(&c).unwrap()), 0).contains("no reflection yet"));
        fs::create_dir_all(&c.state).unwrap();
        fs::write(c.ledger(), "{\"is\":\"seen\",\"at\n").unwrap();
        assert!(read(&c).unwrap().is_empty());
        dismissed(&c, "s").unwrap();
        dismissed(&c, "s").unwrap();
        assert_eq!(dismissed_count(&read(&c).unwrap()), 1);
        assert!(render(&[], 1).contains("dismissed without reflection: 1 sessions"));
    }
}
