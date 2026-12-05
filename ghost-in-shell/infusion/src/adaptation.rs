//! Adaptation: turning experience into changes, with the person's guards.
//! The reflector only proposes; only what the person accepts is applied.
//! See the initiative spec `harness-core`, "The five entry points".

mod apply;
mod batch;
mod finding;
pub mod ledger;
pub mod memory;
mod moves;
mod removal;
mod route;
mod save;
mod save_origin;

use crate::call::{Call, Infusion, Item};
use crate::experience::{locate, pack, squash, Bundle};
use crate::expression::delivery::deliver;
use crate::files::write_atomic;
use crate::sleep;
use anyhow::{bail, Context, Result};
use ghost::Ghost;
use serde::Deserialize;
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::Path;

pub use batch::{
    answers, applied, batch, check, decide, dismiss, done, pending, Answer, Checked, Dropped,
    Outcome, Pending,
};
pub use finding::{
    Correction, Evidence, Finding, Kind, Op, Reflection, CAP, MAX_ENTRY, MIN_QUOTE, TYPES,
};
pub use moves::Move;
pub use removal::Removal;
use route::{id, resolve};
pub use route::{slug, Action, Need, Placed, HARNESS};
pub use save::Save;
pub use save_origin::SaveOrigin;

pub fn targets(ghost: &Ghost) -> String {
    let mut s = String::new();
    for b in &ghost.bring_ins {
        let Some(d) = b.declaration() else {
            continue;
        };
        let tenure = match b.lender() {
            Some(from) => format!("borrowed from {from}"),
            None => "own".into(),
        };
        let route = match b.lender().is_none() && b.source.is_some() {
            true => "worktree",
            false => "report",
        };
        let _ = write!(
            s,
            "  {}: {}; {}, {}, route {route}",
            id(b),
            d.job,
            b.persona.as_deref().unwrap_or("no persona"),
            tenure
        );
        if let Some(key) = d.state.as_ref().and_then(|st| st.permanent.as_deref()) {
            let at = b.value(key).unwrap_or("not bound");
            let _ = write!(s, "; permanent memory {key} at {at}");
            if let Some(index) = b.value("index") {
                let _ = write!(s, ", index {}", Path::new(at).join(index).display());
            }
        }
        s.push('\n');
    }
    s.push_str("  harness: the core, the reflector and the reflect skill\n");
    s
}

pub fn brief(
    session: &str,
    experience: &Path,
    transcript: &str,
    ghost: &Ghost,
    decided: &[String],
    saved: &[Save],
) -> String {
    let mut s = format!(
        "Reflect on session {session}.\nExperience: {} (each entry's `at` is <file>:<line> in {transcript}, for the full text).\nTargets:\n{}",
        experience.display(),
        targets(ghost)
    );
    if !saved.is_empty() {
        let _ = writeln!(
            s,
            "Saved in memory this session (the batch lists each; judge each, and the pattern):"
        );
        for v in saved {
            let _ = writeln!(
                s,
                "  {}",
                squash(&format!(
                    "{} {} at {}: \"{}\"{} ({}{})",
                    v.memory,
                    v.path,
                    v.at,
                    v.text,
                    v.now
                        .as_deref()
                        .map(|n| format!(", edited since: now \"{n}\""))
                        .unwrap_or_default(),
                    v.origin.label(),
                    v.kept_because
                        .as_deref()
                        .map(|w| format!("; cannot be removed: {w}"))
                        .unwrap_or_default()
                ))
            );
        }
    }
    if !decided.is_empty() {
        let _ = writeln!(
            s,
            "Already decided for this session (do not propose again):"
        );
        for d in decided {
            let _ = writeln!(s, "  {d}");
        }
    }
    s.push_str(
        "Return one JSON object, nothing else: {\"findings\": [{\"thing\", \"kind\": \"habit\"|\"nature\", \"op\": \"add\"|\"remove\", \"persona\", \"guess\", \"title\", \"type\", \"change\", \"entry\", \"edit\", \"evidence\": [{\"quote\", \"at\"}], \"contradicts\", \"route\": \"backlog\"|\"worktree\", \"save\"}], \"corrections\": [{\"at\", \"thing\"}]}. At most 7 findings; quote the session word for word.\n",
    );
    s
}

/// The session in full as its brief showed it to the reflector.
fn briefed(ctx: &Infusion, call: &Call) -> Result<Bundle> {
    let at = locate(ctx, call)?;
    let path = ctx.config.briefed(&at.session);
    let text = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => anyhow::bail!(
            "no brief for session {}: findings are checked against the session the brief showed, so get the brief first",
            at.session
        ),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
    };
    serde_json::from_str(&text).with_context(|| format!("{} is not an experience", path.display()))
}

/// Keys of the carrier's own are left alone.
#[derive(Deserialize, Default)]
struct Input {
    /// The person's decisions: `"ok"`, `"none"`, `"skip"`, or per item.
    #[serde(default)]
    decide: Option<Value>,
    /// By their numbers in the batch.
    #[serde(default)]
    remove: Option<Vec<usize>>,
    #[serde(default)]
    dismiss: Option<Dismiss>,
    #[serde(default)]
    findings: Option<Vec<Finding>>,
    #[serde(default)]
    corrections: Option<Vec<Correction>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Dismiss {
    All(AllWaiting),
    Sessions(Vec<String>),
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum AllWaiting {
    All,
}

/// With no findings or decisions in its input: the reflector's brief. With the
/// reflector's findings: the decision batch. With the person's
/// decisions: what was applied.
pub fn adaptation(ctx: &Infusion, call: &Call) -> Result<Vec<Item>> {
    let input = match &call.input {
        Value::Null => Input::default(),
        v => Input::deserialize(v).context("adaptation's input is not of its stated shape")?,
    };
    let ghost = ctx.ghost(None)?;
    let skip = input.decide.as_ref().is_some_and(|d| d == "skip");
    if input.remove.is_some() && (input.dismiss.is_some() || skip) {
        bail!("remove goes with a decision, not with skip or dismiss: send it on its own first");
    }
    let item = match input {
        Input {
            dismiss: Some(d), ..
        } => dismissed(ctx, d)?,
        _ if skip => skipped(ctx, call)?,
        Input { decide, remove, .. } if decide.is_some() || remove.is_some() => {
            decided(ctx, call, &ghost, decide, remove.unwrap_or_default())?
        }
        Input {
            findings,
            corrections,
            ..
        } if findings.is_some() || corrections.is_some() => {
            let reflection = Reflection {
                findings: findings.unwrap_or_default(),
                corrections: corrections.unwrap_or_default(),
            };
            reflected(ctx, call, &ghost, reflection)?
        }
        _ => briefing(ctx, call, &ghost)?,
    };
    deliver(ctx, call, vec![item])
}

fn dismissed(ctx: &Infusion, d: Dismiss) -> Result<Item> {
    let sessions: Vec<String> = match d {
        Dismiss::All(AllWaiting::All) => sleep::waiting(&ctx.config)?
            .into_iter()
            .map(|m| m.session)
            .collect(),
        Dismiss::Sessions(ids) => ids,
    };
    dismiss(&ctx.config, &sessions)?;
    Ok(Item {
        id: "dismissed".into(),
        text: match sessions.len() {
            0 => "no sessions to dismiss\n".to_string(),
            n => format!("dismissed {n} sessions: {}\n", sessions.join(", ")),
        },
        data: json!({ "dismissed": sessions }),
    })
}

fn skipped(ctx: &Infusion, call: &Call) -> Result<Item> {
    let session = call
        .session
        .as_deref()
        .context("name the session to skip")?;
    dismiss(&ctx.config, &[session.to_string()])?;
    Ok(Item {
        id: "dismissed".into(),
        text: format!("skipped: nothing from {session} is applied\n"),
        data: json!({ "dismissed": [session] }),
    })
}

fn decided(
    ctx: &Infusion,
    call: &Call,
    ghost: &Ghost,
    answer: Option<Value>,
    numbers: Vec<usize>,
) -> Result<Item> {
    let session = call
        .session
        .as_deref()
        .context("name the session the decisions are for")?;
    // Every number is checked before anything is applied, so a bad one
    // changes nothing.
    let removals = removal::removals(&ctx.config, session, numbers)?;
    let before = pending(&ctx.config, session)?;
    let mut out = match &answer {
        None => vec![],
        Some(a) => decide(&ctx.config, ghost, session, a)?,
    };
    let changes: Vec<(Outcome, String, Vec<String>)> = out
        .iter()
        .map(|o| {
            let p = before.iter().find(|p| p.n == o.n);
            (
                o.clone(),
                p.map(|p| p.finding.change.clone()).unwrap_or_default(),
                p.map(|p| p.moves.iter().map(|m| m.key.clone()).collect())
                    .unwrap_or_default(),
            )
        })
        .collect();
    ledger::decided(&ctx.config, session, &changes)?;
    out.extend(removal::remove(&ctx.config, ghost, session, removals)?);
    out.sort_by_key(|o| o.n);
    let left = pending(&ctx.config, session)?.len();
    Ok(Item {
        id: "applied".into(),
        text: applied(session, &out, left),
        data: serde_json::to_value(&out)?,
    })
}

fn reflected(ctx: &Infusion, call: &Call, ghost: &Ghost, reflection: Reflection) -> Result<Item> {
    let corrections = reflection.corrections.clone();
    let bundle = briefed(ctx, call)?;
    let c = check(&ctx.config, ghost, &bundle, reflection)?;
    ledger::seen(&ctx.config, &bundle, &corrections, &c.saved)?;
    if c.kept.is_empty() {
        done(&ctx.config, &bundle.session)?;
    }
    Ok(Item {
        id: "batch".into(),
        text: batch(&bundle.session, &c.saved, &c.kept, &c.dropped),
        data: json!({ "items": c.kept, "dropped": c.dropped, "saved": c.saved }),
    })
}

fn briefing(ctx: &Infusion, call: &Call, ghost: &Ghost) -> Result<Item> {
    let (at, bundle, path) = pack(ctx, call)?;
    // The evidence is checked against the session as the reflector was
    // shown it: what the session does after this (the reflector's own run,
    // the findings handed back) cannot back a finding.
    let briefed = ctx.config.briefed(&at.session);
    write_atomic(&briefed, serde_json::to_string(&bundle)?.as_bytes())
        .with_context(|| format!("cannot write {}", briefed.display()))?;
    let decided = ledger::decided_in(&ctx.config, &at.session)?;
    let saved = save::found(ghost, &bundle);
    Ok(Item {
        id: "brief".into(),
        text: brief(
            &at.session,
            &path,
            &at.transcript.display().to_string(),
            ghost,
            &decided,
            &saved,
        ),
        data: json!({ "session": at.session, "experience": path }),
    })
}

#[cfg(test)]
mod tests;
