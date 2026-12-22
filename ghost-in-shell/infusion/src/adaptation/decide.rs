//! The person's decisions on a batch: each answer checked before any is
//! applied, each accepted item placed again on the ghost as it is now.
//! See the initiative spec `harness-core`, "Update: adaptation".

use super::apply::apply;
use super::batch::{self, Batch, Pending};
use super::ledger;
use super::route::{memory_of, place, Action, Placed};
use super::saves;
use anyhow::{bail, Context, Result};
use ghost::config::Config;
use ghost::Ghost;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt::Write as _;

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Yes,
    No,
    Persona(String),
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Accepted,
    Declined,
    Already,
    Waiting,
    Failed,
    Removed,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Outcome {
    pub n: usize,
    pub thing: String,
    pub outcome: Verdict,
    pub text: String,
}

/// `"ok"`, `"none"`, or `{"<n>": "yes"|"no"|{"persona": "<name>"}}`.
pub fn answers(b: &Batch, decide: &Value) -> Result<Vec<(usize, Answer)>> {
    let all = |a: Answer, ok: bool| {
        let take =
            |p: &&batch::Pending| !ok || (p.needs.is_empty() && p.action != Action::Unplaced);
        b.items.iter().filter(take).map(|p| (p.n, a.clone())).collect()
    };
    let one = |(k, v): (&String, &Value)| -> Result<(usize, Answer)> {
        let n: usize = k.parse().with_context(|| format!("{k} is not an item number"))?;
        let a = match v {
            Value::String(s) if s == "yes" => Answer::Yes,
            Value::String(s) if s == "no" => Answer::No,
            Value::Object(o) => Answer::Persona(
                o["persona"].as_str().with_context(|| format!("item {n}: name a persona"))?.into(),
            ),
            other => bail!("item {n}: {other} is not yes, no or a persona"),
        };
        Ok((n, a))
    };
    match decide {
        Value::String(s) if s == "ok" => Ok(all(Answer::Yes, true)),
        Value::String(s) if s == "none" => Ok(all(Answer::No, false)),
        Value::String(s) if s == "skip" => {
            bail!("skip dismisses the session; it is not a decision")
        }
        Value::Object(m) => {
            let mut out = m.iter().map(one).collect::<Result<Vec<_>>>()?;
            out.sort_by_key(|(n, _)| *n);
            Ok(out)
        }
        other => bail!("decide is \"ok\", \"none\", \"skip\" or per item, not {other}"),
    }
}

/// The decisions, then the removals, on one batch. Every number is checked
/// before anything is applied, so a bad one changes nothing.
pub fn decide(
    config: &Config,
    ghost: &Ghost,
    session: &str,
    decide: Option<&Value>,
    remove: &[usize],
) -> Result<Vec<Outcome>> {
    let mut b = Batch::load(config, session)?;
    let answered = decide.map(|d| answers(&b, d)).transpose()?.unwrap_or_default();
    for (n, a) in &answered {
        if !b.items.iter().any(|p| p.n == *n) {
            bail!("no item {n} waits for session {session}");
        }
        if let Answer::Persona(name) = a {
            memory_of(ghost, Some(name)).with_context(|| {
                format!("item {n}: persona {name} has no one memory to write to")
            })?;
        }
    }
    if let Some(n) = remove.iter().find(|n| !b.saves.iter().any(|s| s.n == **n)) {
        bail!("no save {n} of session {session}: \"remove\" takes a save's number");
    }
    let bulk = decide.and_then(Value::as_str) == Some("ok");
    let mut out: Vec<Outcome> = answered
        .into_iter()
        .map(|(n, a)| one(config, ghost, &mut b, n, a, bulk))
        .collect::<Result<_>>()?;
    for &n in remove {
        out.push(take_back(config, ghost, &mut b, n)?);
    }
    out.sort_by_key(|o| o.n);
    if b.items.is_empty() {
        done(config, session)?;
    }
    b.keep(config)?;
    Ok(out)
}

fn one(
    config: &Config,
    ghost: &Ghost,
    b: &mut Batch,
    n: usize,
    a: Answer,
    bulk: bool,
) -> Result<Outcome> {
    let i = b.items.iter().position(|p| p.n == n).expect("checked");
    let mut p = b.items[i].clone();
    let thing = p.target.clone().unwrap_or_else(|| "unplaced".into());
    let waiting = |text: &str| {
        Ok(Outcome { n, thing: thing.clone(), outcome: Verdict::Waiting, text: text.into() })
    };
    if let Answer::Persona(name) = &a {
        p.finding.thing = memory_of(ghost, Some(name)).map(|m| m.id());
        p.finding.persona = Some(name.clone());
    }
    let applied = match a {
        Answer::No => Ok((Verdict::Declined, "declined".to_string())),
        Answer::Yes | Answer::Persona(_) => match place(ghost, &p.finding) {
            Ok(placed) if placed.action == Action::Unplaced => {
                return waiting("needs a persona: answer {\"persona\": \"<name>\"}")
            }
            Ok(placed) if bulk && !placed.needs.is_empty() => {
                return waiting("the harness changed since the batch: answer it on its own")
            }
            Ok(placed) => accept(config, &b.session, &mut p, placed),
            Err(why) => Err(anyhow::anyhow!("{why}")),
        },
    };
    let outcome = match applied {
        Ok((outcome, text)) => {
            b.items.remove(i);
            let thing = p.target.clone().unwrap_or(thing);
            ledger::decided(config, &b.session, &thing, outcome, &p)?;
            Outcome { n, thing, outcome, text }
        }
        Err(e) => {
            b.items[i].error = Some(format!("{e:#}"));
            Outcome { n, thing, outcome: Verdict::Failed, text: format!("{e:#}") }
        }
    };
    Ok(outcome)
}

/// Applied as placed on the ghost now: the batch only records what was shown.
fn accept(
    config: &Config,
    session: &str,
    p: &mut Pending,
    placed: Placed,
) -> Result<(Verdict, String)> {
    (p.target, p.persona, p.action) = (placed.target, placed.persona, placed.action);
    let kind = if matches!(p.action, Action::Already { .. }) {
        Verdict::Already
    } else {
        Verdict::Accepted
    };
    apply(config, session, p).map(|t| (kind, t))
}

fn take_back(config: &Config, ghost: &Ghost, b: &mut Batch, n: usize) -> Result<Outcome> {
    let i = b.saves.iter().position(|s| s.n == n).expect("checked");
    let s = &b.saves[i];
    let (memory, path) = (s.memory.clone(), s.path.clone().unwrap_or_default());
    // Checked again on the journal as it is now: the session may have
    // deleted or moved it since the batch.
    let now = match crate::experience::journal::read(config, &b.session) {
        Err(e) => Some(format!("the journal does not read: {e:#}")),
        Ok(journal) => saves::of(ghost, &journal)
            .into_iter()
            .find(|v| v.same(s))
            .map_or(Some("no longer in the journal".into()), |v| v.kept_because),
    };
    let removed = match (s.removed, now) {
        (true, _) => Err(None),
        (false, Some(why)) => Err(Some(why)),
        (false, None) => saves::remove(ghost, s).map_err(Some),
    };
    let (outcome, text) = match removed {
        Err(None) => (Verdict::Already, path.clone()),
        Ok(()) => (Verdict::Removed, path.clone()),
        Err(Some(why)) => (Verdict::Failed, why),
    };
    if outcome == Verdict::Removed {
        b.saves[i].removed = true;
        // Kept before the ledger, so a removal that happened is never tried again.
        b.keep(config)?;
        ledger::removed(config, &b.session, &memory, &path)?;
    }
    Ok(Outcome { n, thing: memory, outcome, text })
}

/// Settled: the mark is decided and the full copy taken for the brief goes.
pub fn done(config: &Config, session: &str) -> Result<()> {
    crate::sleep::set_decided(config, session)?;
    crate::files::remove(&config.briefed(session))?;
    Ok(())
}

/// Sessions left out with nothing applied: their batches and full copies
/// go, their marks stop waiting, and the ledger says so.
pub fn dismiss(config: &Config, sessions: &[String]) -> Result<()> {
    for s in sessions {
        let b = Batch::load(config, s)?;
        if crate::sleep::read(config, s)?.is_none() && b.items.is_empty() && b.saves.is_empty() {
            bail!("no session {s} is marked or waits for a decision");
        }
    }
    for s in sessions {
        batch::forget(config, s)?;
        crate::files::remove(&config.journal(s))?;
        done(config, s)?;
        ledger::dismissed(config, s)?;
    }
    Ok(())
}

pub fn applied(session: &str, out: &[Outcome], left: usize) -> String {
    let mut s = format!("Applied for {session}:\n");
    for o in out {
        let outcome = serde_json::to_value(o.outcome)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default();
        let _ = writeln!(s, "  {}. {outcome} ({}): {}", o.n, o.thing, o.text);
    }
    if left > 0 {
        let _ = writeln!(s, "  {left} still to decide");
    }
    s
}
