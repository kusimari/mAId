//! The batch: the items a reflection keeps, one pending file each until
//! the person decides.
//! See the initiative spec `harness-core`, "Update: adaptation".

use super::apply::{apply, source_at};
use super::finding::{evidence, not_own_words, shape, Finding, Kind, Op, Reflection, CAP};
use super::route::{id, memory_of, place, resolve, slug, Action, Need, Placed};
use super::{ledger, memory, moves, removal, save, Move, Save};
use crate::experience::{squash, Bundle, Who};
use crate::expression::delivery::check_id;
use crate::files::write_atomic;
use anyhow::{bail, Context, Result};
use ghost::config::Config;
use ghost::Ghost;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Pending {
    pub session: String,
    pub n: usize,
    pub finding: Finding,
    /// The bring-in it changes (`<part>/<name>`), or `harness`.
    pub target: Option<String>,
    pub persona: Option<String>,
    pub action: Action,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<Need>,
    /// The last time applying it failed, and why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// For a move into a bring-in's text: what it moves.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moves: Vec<Move>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Dropped {
    pub change: String,
    pub why: String,
}

impl Dropped {
    fn of(f: &Finding, why: String) -> Dropped {
        Dropped {
            change: f.change.clone(),
            why,
        }
    }
}

pub struct Checked {
    pub kept: Vec<Pending>,
    pub dropped: Vec<Dropped>,
    pub saved: Vec<Save>,
}

/// What passes replaces the session's pending items.
pub fn check(
    config: &Config,
    ghost: &Ghost,
    bundle: &Bundle,
    reflection: Reflection,
) -> Result<Checked> {
    let session = &bundle.session;
    check_id("session id", session)?;
    let texts: Vec<(Who, String)> = bundle
        .texts()
        .into_iter()
        .map(|(w, t)| (w, squash(t)))
        .collect();
    let mut saved = save::found(ghost, bundle);
    let (mut items, mut dropped) = (vec![], vec![]);
    for (i, f) in reflection.findings.into_iter().enumerate() {
        let guarded = match i < CAP {
            true => item(ghost, &texts, &mut saved, &f),
            false => Err(format!("over the batch cap of {CAP}")),
        };
        match guarded {
            Ok(Some(placed)) => items.push((f, placed, vec![])),
            Ok(None) => {}
            Err(why) => dropped.push(Dropped::of(&f, why)),
        }
    }
    // What a decided move moved, or another session's move waits with,
    // is not offered here.
    let mut held = ledger::moved(config)?;
    held.extend(waiting_moves(config, session)?);
    for (f, moves) in moves::items(ghost, &saved, &held) {
        match place(ghost, &f) {
            Ok(placed) => items.push((f, placed, moves)),
            Err(why) => dropped.push(Dropped::of(&f, why)),
        }
    }
    // The decisions are numbered after the saves.
    let first = saved.len() + 1;
    let kept: Vec<Pending> = items
        .into_iter()
        .enumerate()
        .map(|(k, (finding, p, moves))| Pending {
            session: session.clone(),
            n: first + k,
            finding,
            target: p.target,
            persona: p.persona,
            action: p.action,
            needs: p.needs,
            error: None,
            moves,
        })
        .collect();
    clear(config, session)?;
    for p in &kept {
        keep(config, p)?;
    }
    save::keep(config, session, &saved)?;
    Ok(Checked {
        kept,
        dropped,
        saved,
    })
}

/// `Ok(None)` when the finding only flags a save, `Err` with why it is dropped.
fn item(
    ghost: &Ghost,
    texts: &[(Who, String)],
    saved: &mut [Save],
    f: &Finding,
) -> Result<Option<Placed>, String> {
    let sources = evidence(texts, f)?;
    shape(f)?;
    if f.save.is_some() {
        return match (f.kind, f.op) {
            (Kind::Habit, Op::Remove) => removal::propose(ghost, saved, f).map(|()| None),
            _ => Err("save is only for a removal (kind habit, op remove)".into()),
        };
    }
    if let Some(s) = saved_already(ghost, saved, f) {
        return Err(format!(
            "saved in memory this session ({} {})",
            s.memory, s.path
        ));
    }
    let mut placed = place(ghost, f)?;
    // Only the person's own words make a habit without its own yes. Every
    // quote, so one harmless quote of the person cannot carry the rest.
    if f.kind == Kind::Habit {
        placed.needs.extend(not_own_words(&sources));
    }
    if f.contradicts.is_some() {
        placed.needs.push(Need::Contradiction);
    }
    Ok(Some(placed))
}

/// A match is on the memory the habit goes to (its persona's, when it names
/// none) and the same file, name or text.
fn saved_already<'a>(ghost: &Ghost, saved: &'a [Save], f: &Finding) -> Option<&'a Save> {
    if f.kind != Kind::Habit || f.op != Op::Add {
        return None;
    }
    let memory = match f.thing.as_deref().filter(|t| !t.is_empty()) {
        Some(t) => Some(id(resolve(ghost, t).filter(|b| b.is_memory())?)),
        None => memory_of(ghost, f.persona.as_deref()).map(id),
    };
    let file = f
        .title
        .as_deref()
        .map(|t| format!("{}/{}.md", memory::ROOT, slug(t)));
    let same = |a: &str, b: &str| {
        let a = squash(a).to_lowercase();
        !a.is_empty() && a == squash(b).to_lowercase()
    };
    let texts: Vec<&str> = [f.entry.as_deref(), Some(f.change.as_str())]
        .into_iter()
        .flatten()
        .collect();
    saved.iter().find(|s| {
        let on = match &memory {
            Some(m) => *m == s.memory,
            // With no persona either, the person places it, so it stays.
            None => f.persona.is_some() && s.persona == f.persona,
        };
        on && (file.as_deref() == Some(s.path.as_str())
            || f.title
                .as_deref()
                .zip(s.name.as_deref())
                .is_some_and(|(a, b)| same(a, b))
            || texts.iter().any(|t| same(t, &s.text) || same(t, &s.body)))
    })
}

fn pending_path(config: &Config, session: &str, n: usize) -> PathBuf {
    config.pending().join(format!("{session}-{n}.json"))
}

pub(super) fn keep(config: &Config, p: &Pending) -> Result<()> {
    let at = pending_path(config, &p.session, p.n);
    write_atomic(&at, serde_json::to_string_pretty(p)?.as_bytes())
        .with_context(|| format!("cannot write {}", at.display()))
}

pub fn pending(config: &Config, session: &str) -> Result<Vec<Pending>> {
    check_id("session id", session)?;
    let prefix = format!("{session}-");
    let mut out = vec![];
    for path in pending_files(config)? {
        let n = path.file_name().and_then(|n| n.to_str()).and_then(|n| {
            n.strip_prefix(&prefix)?
                .strip_suffix(".json")?
                .parse::<usize>()
                .ok()
        });
        let Some(n) = n else { continue };
        let p: Pending = serde_json::from_str(&fs::read_to_string(&path)?)
            .with_context(|| format!("{} is not a pending item", path.display()))?;
        if p.n == n && p.session == *session {
            out.push(p);
        }
    }
    out.sort_by_key(|p| p.n);
    Ok(out)
}

/// Only other sessions' batches.
fn waiting_moves(config: &Config, session: &str) -> Result<Vec<String>> {
    Ok(pending_files(config)?
        .into_iter()
        .filter_map(|path| serde_json::from_str::<Pending>(&fs::read_to_string(path).ok()?).ok())
        .filter(|p| p.session != session)
        .flat_map(|p| p.moves.into_iter().map(|m| m.key))
        .collect())
}

/// Every file in the pending dir; none when there is no dir.
fn pending_files(config: &Config) -> Result<Vec<PathBuf>> {
    let dir = config.pending();
    match fs::read_dir(&dir) {
        Ok(rd) => Ok(rd.flatten().map(|e| e.path()).collect()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e).with_context(|| format!("cannot list {}", dir.display())),
    }
}

fn clear(config: &Config, session: &str) -> Result<()> {
    for p in pending(config, session)? {
        remove_file(&pending_path(config, session, p.n))?;
    }
    Ok(())
}

fn remove_file(p: &Path) -> io::Result<()> {
    match fs::remove_file(p) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The saves come first, numbered, then one line per item, then what was
/// dropped.
pub fn batch(session: &str, saved: &[Save], items: &[Pending], dropped: &[Dropped]) -> String {
    let mut s = String::new();
    let remove = match saved.iter().any(|s| s.kept_because.is_none() && !s.removed) {
        false => "",
        true => " Answer \"remove <n>\" to delete a memory this session made.",
    };
    let first = items.first().map_or(1, |p| p.n);
    match items.len() {
        0 => {
            let _ = writeln!(s, "Reflection on {session}: nothing to decide.{remove}");
        }
        n => {
            let _ = writeln!(
                s,
                "Reflection on {session}: {n} to decide. Answer \"ok\" for every item not marked \"answer it\", or per item (\"{}\"), or \"none\", or \"skip\" to leave this session out.{remove}",
                match n {
                    1 => format!("{first} yes"),
                    _ => format!("{first} yes, {} no", first + 1),
                }
            );
        }
    }
    // Each item and each drop is one line, whatever its texts hold, so no
    // text can pass for another item.
    if !saved.is_empty() {
        let _ = writeln!(
            s,
            "  saved in memory this session (each stays unless you answer \"remove <n>\"):"
        );
        for v in saved {
            let _ = writeln!(s, "  {}. {}", v.n, squash(&save_line(v)));
        }
    }
    for p in items {
        let _ = writeln!(s, "  {}. {}", p.n, squash(&line(p)));
    }
    if !dropped.is_empty() {
        let _ = writeln!(s, "  dropped {}:", dropped.len());
        for d in dropped {
            let _ = writeln!(s, "    {}", squash(&format!("{}: {}", d.change, d.why)));
        }
    }
    s
}

fn save_line(v: &Save) -> String {
    let who = v
        .persona
        .as_deref()
        .map(|x| format!(" [{x}]"))
        .unwrap_or_default();
    let thing = v
        .thing
        .as_deref()
        .map(|t| format!("{t}, in "))
        .unwrap_or_default();
    let words = v
        .words
        .as_deref()
        .map(|w| format!(", after you said \"{w}\""))
        .unwrap_or_default();
    let now = v
        .now
        .as_deref()
        .map(|n| format!(", edited since: now \"{n}\""))
        .unwrap_or_default();
    let mut line = format!(
        "{thing}{}{who} {}: \"{}\" ({}{words}{now})",
        v.memory,
        v.path,
        v.text,
        v.origin.label()
    );
    if let Some(r) = &v.removal {
        let quote = r
            .evidence
            .first()
            .map(|e| format!("; evidence \"{}\"", e.quote))
            .unwrap_or_default();
        let _ = write!(
            line,
            "; the reflector proposes removing it: {}{quote}",
            r.change
        );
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
    let who = p
        .persona
        .as_deref()
        .map(|x| format!(" [{x}]"))
        .unwrap_or_default();
    let op = match f.op {
        Op::Add => "add",
        Op::Remove => "remove",
    };
    let what = f.entry.as_deref().unwrap_or(&f.change);
    let head = match &p.action {
        Action::Memory { .. } => format!(
            "habit, {thing} memory{who}: {op} {} \"{}\" ({}): \"{what}\"",
            f.memory_type.as_deref().unwrap_or("feedback"),
            f.title.as_deref().unwrap_or("memory"),
            f.change.lines().next().unwrap_or_default().trim()
        ),
        Action::Already { store } => {
            format!("habit, {thing}{who}: \"{what}\", already in {store}, no action")
        }
        Action::Proposal { source, worktree } => {
            let how = match worktree {
                true => "worktree to a PR",
                false => "backlog item",
            };
            let on = source_at(source.as_ref());
            format!("{how}, {thing} (on {on}): {}", f.change)
        }
        Action::Note { to } => format!("note for {to}, {thing}: {}", f.change),
        Action::Unplaced => format!("habit, no persona placed{who}: {op} \"{what}\""),
    };
    let quote = f
        .evidence
        .first()
        .map(|e| format!("; evidence \"{}\"", e.quote))
        .unwrap_or_default();
    let mut tags: Vec<&str> = p
        .needs
        .iter()
        .map(|n| match n {
            Need::ToolContent => "answer it: learned only from tool or web content",
            Need::NotOwnWords => "answer it: a quote is not your own words",
            Need::Contradiction => "answer it: contradicts what is there",
            Need::Persona => "answer it: which persona?",
        })
        .collect();
    if let Some(e) = &p.error {
        tags.push(e);
    }
    let tags = match tags.is_empty() {
        true => String::new(),
        false => format!(" ({})", tags.join("; ")),
    };
    format!("{head}{quote}{tags}")
}

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Yes,
    No,
    Persona(String),
}

/// The person's decisions: `"ok"`, `"none"`, or `{"<n>": "yes"|"no"|
/// {"persona": "<name>"}}`.
pub fn answers(items: &[Pending], decide: &Value) -> Result<Vec<(usize, Answer)>> {
    match decide {
        Value::String(s) if s == "ok" => Ok(items
            .iter()
            .filter(|p| p.needs.is_empty() && p.action != Action::Unplaced)
            .map(|p| (p.n, Answer::Yes))
            .collect()),
        Value::String(s) if s == "none" => Ok(items.iter().map(|p| (p.n, Answer::No)).collect()),
        Value::String(s) if s == "skip" => {
            bail!("skip dismisses the session; it is not a decision")
        }
        Value::Object(m) => {
            let mut out = m
                .iter()
                .map(|(k, v)| {
                    let n: usize = k
                        .parse()
                        .with_context(|| format!("{k} is not an item number"))?;
                    let a = match v {
                        Value::String(s) if s == "yes" => Answer::Yes,
                        Value::String(s) if s == "no" => Answer::No,
                        Value::Object(o) => match o.get("persona").and_then(Value::as_str) {
                            Some(p) => Answer::Persona(p.into()),
                            None => bail!("item {n}: name a persona"),
                        },
                        other => bail!("item {n}: {other} is not yes, no or a persona"),
                    };
                    Ok((n, a))
                })
                .collect::<Result<Vec<_>>>()?;
            out.sort_by_key(|(n, _)| *n);
            Ok(out)
        }
        other => bail!("decide is \"ok\", \"none\", \"skip\" or per item, not {other}"),
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Outcome {
    pub n: usize,
    pub thing: String,
    /// `accepted`, `declined`, `already`, or `failed`.
    pub outcome: String,
    pub text: String,
}

/// Decided items leave pending; one that fails to apply stays, with why.
pub fn decide(
    config: &Config,
    ghost: &Ghost,
    session: &str,
    decide: &Value,
) -> Result<Vec<Outcome>> {
    let items = pending(config, session)?;
    let answered = answers(&items, decide)?;
    let bulk = decide.as_str() == Some("ok");
    // Every answer is checked before any is applied, so a bad one changes
    // nothing.
    for (n, answer) in &answered {
        if !items.iter().any(|p| p.n == *n) {
            bail!("no item {n} waits for session {session}");
        }
        if let Answer::Persona(name) = answer {
            if memory_of(ghost, Some(name)).is_none() {
                bail!("item {n}: persona {name} has no one memory to write to");
            }
        }
    }
    let mut out = vec![];
    for (n, answer) in answered {
        let mut p = items.iter().find(|p| p.n == n).cloned().expect("checked");
        let thing = p.target.clone().unwrap_or_else(|| "unplaced".into());
        let result = match &answer {
            Answer::No => Ok(("declined", "declined".to_string())),
            Answer::Yes | Answer::Persona(_) => {
                if let Answer::Persona(name) = &answer {
                    let b = memory_of(ghost, Some(name)).expect("checked");
                    p.finding.thing = Some(id(b));
                    p.finding.persona = Some(name.clone());
                }
                // Placed again on the ghost as it is now: a pending file
                // only records what was shown, and the ghost may have
                // changed since.
                match place(ghost, &p.finding) {
                    Ok(Placed {
                        action: Action::Unplaced,
                        ..
                    }) => {
                        out.push(Outcome {
                            n,
                            thing,
                            outcome: "waiting".into(),
                            text: "needs a persona: answer {\"persona\": \"<name>\"}".into(),
                        });
                        continue;
                    }
                    // An item "ok" took that needs its own answer now
                    // (the ghost changed since the batch) waits for it.
                    Ok(placed) if bulk && !placed.needs.is_empty() => {
                        out.push(Outcome {
                            n,
                            thing,
                            outcome: "waiting".into(),
                            text: "the harness changed since the batch: answer it on its own"
                                .into(),
                        });
                        continue;
                    }
                    Ok(placed) => {
                        p.target = placed.target;
                        p.persona = placed.persona;
                        p.action = placed.action;
                        apply(config, &p).map(|t| match p.action {
                            Action::Already { .. } => ("already", t),
                            _ => ("accepted", t),
                        })
                    }
                    Err(why) => Err(anyhow::anyhow!("{why}")),
                }
            }
        };
        match result {
            Ok((outcome, text)) => {
                remove_file(&pending_path(config, session, n))?;
                out.push(Outcome {
                    n,
                    thing: p.target.clone().unwrap_or(thing),
                    outcome: outcome.into(),
                    text,
                });
            }
            Err(e) => {
                p.error = Some(format!("{e:#}"));
                keep(config, &p)?;
                out.push(Outcome {
                    n,
                    thing,
                    outcome: "failed".into(),
                    text: format!("{e:#}"),
                });
            }
        }
    }
    if pending(config, session)?.is_empty() {
        done(config, session)?;
    }
    Ok(out)
}

/// A session's batch is settled: its mark is decided and the full copy
/// of the session taken for the brief goes; the capped experience stays.
pub fn done(config: &Config, session: &str) -> Result<()> {
    crate::sleep::set_decided(config, session)?;
    remove_file(&config.briefed(session))?;
    Ok(())
}

/// Leave sessions out without applying anything: their undecided items
/// and full copies go, their marks stop waiting, and the ledger says so.
pub fn dismiss(config: &Config, sessions: &[String]) -> Result<()> {
    for s in sessions {
        check_id("session id", s)?;
        if crate::sleep::read(config, s)?.is_none() && pending(config, s)?.is_empty() {
            bail!("no session {s} is marked or waits for a decision");
        }
    }
    for s in sessions {
        clear(config, s)?;
        save::forget(config, s)?;
        crate::sleep::set_decided(config, s)?;
        remove_file(&config.briefed(s))?;
        ledger::dismissed(config, s)?;
    }
    Ok(())
}

pub fn applied(session: &str, out: &[Outcome], left: usize) -> String {
    let mut s = format!("Applied for {session}:\n");
    for o in out {
        let _ = writeln!(s, "  {}. {} ({}): {}", o.n, o.outcome, o.thing, o.text);
    }
    if left > 0 {
        let _ = writeln!(s, "  {left} still to decide");
    }
    s
}
