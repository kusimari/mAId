//! Adaptation: experience turned into changes, with the person's guards.
//! brief -> reflector -> guards -> batch -> decide -> apply -> ledger. The
//! reflector only proposes; only what the person accepts is applied. See
//! the initiative spec `harness-core`, "Update: adaptation".

mod apply;
pub mod batch;
pub mod decide;
pub mod finding;
pub mod guards;
pub mod ledger;
pub mod memory;
mod moves;
pub mod route;
pub mod saves;

use crate::call::{Call, Infusion, Item};
use crate::experience::journal;
use crate::experience::{pack, squash, Bundle};
use crate::expression::delivery::{check_id, deliver};
use crate::files;
use anyhow::{bail, Context, Result};
use batch::Batch;
use decide::{applied, decide, dismiss};
use finding::Reflection;
use ghost::Ghost;
use saves::Save;
use serde::Deserialize;
use serde_json::{json, Value};
use std::fmt::Write as _;

pub use finding::{Correction, Evidence, Finding, Kind, Op};
pub use route::Action;

/// What the person or the reflector sends; keys of the carrier's own are
/// left alone.
#[derive(Deserialize, Default)]
struct Input {
    /// `"ok"`, `"none"`, `"skip"`, or per item.
    decide: Option<Value>,
    /// Saves, by their numbers in the batch.
    remove: Option<Vec<usize>>,
    /// `"all"` waiting sessions, or a list of ids.
    dismiss: Option<Value>,
    findings: Option<Vec<Finding>>,
    corrections: Option<Vec<Correction>>,
}

/// With nothing in its input, the reflector's brief; with findings, the
/// batch; with decisions, what was applied.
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
    let session = || call.session.as_deref().context("name the session");
    let item = match input {
        Input { dismiss: Some(d), .. } => dismissed(ctx, d)?,
        _ if skip => {
            let s = session()?;
            dismiss(&ctx.config, &[s.to_string()])?;
            let text = format!("skipped: nothing from {s} is applied\n");
            Item { id: "dismissed".into(), text, data: json!({ "dismissed": [s] }) }
        }
        Input { decide: d, remove: r, .. } if d.is_some() || r.is_some() => {
            decided(ctx, &ghost, session()?, d, r.unwrap_or_default())?
        }
        Input { findings: f, corrections: c, .. } if f.is_some() || c.is_some() => {
            let r =
                Reflection { findings: f.unwrap_or_default(), corrections: c.unwrap_or_default() };
            reflected(ctx, call, &ghost, r)?
        }
        _ => briefing(ctx, call, &ghost)?,
    };
    deliver(ctx, call, vec![item])
}

fn dismissed(ctx: &Infusion, d: Value) -> Result<Item> {
    let sessions: Vec<String> = match d {
        Value::String(s) if s == "all" => {
            crate::sleep::waiting(&ctx.config)?.into_iter().map(|m| m.session).collect()
        }
        v => serde_json::from_value(v).context("dismiss is \"all\" or a list of session ids")?,
    };
    dismiss(&ctx.config, &sessions)?;
    let text = match sessions.len() {
        0 => "no sessions to dismiss\n".to_string(),
        n => format!("dismissed {n} sessions: {}\n", sessions.join(", ")),
    };
    Ok(Item { id: "dismissed".into(), text, data: json!({ "dismissed": sessions }) })
}

fn decided(
    ctx: &Infusion,
    ghost: &Ghost,
    session: &str,
    d: Option<Value>,
    remove: Vec<usize>,
) -> Result<Item> {
    let out = decide(&ctx.config, ghost, session, d.as_ref(), &remove)?;
    let left = Batch::load(&ctx.config, session)?.items.len();
    Ok(Item {
        id: "applied".into(),
        text: applied(session, &out, left),
        data: serde_json::to_value(&out)?,
    })
}

fn reflected(ctx: &Infusion, call: &Call, ghost: &Ghost, r: Reflection) -> Result<Item> {
    let corrections = r.corrections.clone();
    let bundle = briefed(ctx, call)?;
    let lines = journal::read(&ctx.config, &bundle.session)?;
    let b = guards::check(&ctx.config, ghost, &bundle, &lines, r)?;
    ledger::seen(&ctx.config, &bundle, &corrections, &b.saves)?;
    if b.items.is_empty() {
        decide::done(&ctx.config, &bundle.session)?;
    }
    let data = json!({ "items": b.items, "dropped": b.dropped, "saved": b.saves });
    Ok(Item { id: "batch".into(), text: batch::text(&b), data })
}

/// The session in full as its brief showed it, so nothing the session did
/// after (the reflector's own run, the findings handed back) backs a finding.
fn briefed(ctx: &Infusion, call: &Call) -> Result<Bundle> {
    let session = crate::experience::locate(ctx, call)?.session;
    check_id("session id", &session)?;
    let missing = || {
        anyhow::anyhow!("no brief for session {session}: findings are checked against the session the brief showed, so get the brief first")
    };
    files::read_json(&ctx.config.briefed(&session))?.ok_or_else(missing)
}

fn briefing(ctx: &Infusion, call: &Call, ghost: &Ghost) -> Result<Item> {
    let (at, bundle, path) = pack(ctx, call)?;
    check_id("session id", &at.session)?;
    let copy = ctx.config.briefed(&at.session);
    files::write_atomic(&copy, serde_json::to_string(&bundle)?.as_bytes())?;
    let decided = ledger::decided_in(&ctx.config, &at.session)?;
    let journal = journal::read(&ctx.config, &at.session)?;
    let saved = saves::of_session(&ctx.config, ghost, &at.session, &journal)?;
    let mut s = format!(
        "Reflect on session {}.\nExperience: {} (each entry's `at` is <file>:<line> in {}, for the full text).\nTargets:\n{}",
        at.session,
        path.display(),
        at.transcript.display(),
        targets(ghost)
    );
    brief_saves(&mut s, &saved);
    brief_index(&mut s, &saves::index_writes(ghost, &journal));
    if !decided.is_empty() {
        s.push_str("Already decided for this session (do not propose again):\n");
    }
    decided.iter().for_each(|d| _ = writeln!(s, "  {d}"));
    s.push_str(ANSWER);
    Ok(Item {
        id: "brief".into(),
        text: s,
        data: json!({ "session": at.session, "experience": path }),
    })
}

const ANSWER: &str = "Return one JSON object, nothing else: {\"findings\": [{\"thing\", \"kind\": \"habit\"|\"nature\", \"op\": \"add\"|\"remove\", \"persona\", \"guess\", \"title\", \"type\", \"change\", \"entry\", \"edit\", \"evidence\": [{\"quote\", \"at\"}], \"contradicts\", \"route\": \"backlog\"|\"worktree\", \"save\"}], \"corrections\": [{\"at\", \"thing\"}]}. At most 7 findings; quote the session word for word.\n";

/// The memory's own index writes: context for judging the saves, none a
/// save, nothing to remove.
fn brief_index(s: &mut String, writes: &[&journal::Line]) {
    if !writes.is_empty() {
        s.push_str("The memory's own index, written this session too (context, not saves):\n");
    }
    for l in writes {
        let path = l.path().unwrap_or("no path");
        let _ = writeln!(
            s,
            "  {}",
            squash(&format!("{} {} {path} at {}", l.memory, l.used.tool, l.at))
        );
    }
}

/// Every save, deletes and edits too, so the reflector sees the pattern
/// of what went to memory.
fn brief_saves(s: &mut String, saved: &[Save]) {
    if saved.is_empty() {
        return;
    }
    s.push_str("Saved in memory this session, as the save journal recorded each call (judge each, and the pattern):\n");
    for v in saved {
        let kept = v
            .kept_because
            .as_deref()
            .map(|w| format!("; cannot be removed: {w}"))
            .unwrap_or_default();
        let kept = if v.removed { "; removed by the person".to_string() } else { kept };
        let path = v.path.as_deref().unwrap_or("no path");
        let _ = writeln!(
            s,
            "  {}",
            squash(&format!("{} {} {path} at {}: \"{}\"{kept}", v.memory, v.tool, v.at, v.text))
        );
    }
}

/// Each declared bring-in the reflector may name, and the harness.
pub fn targets(ghost: &Ghost) -> String {
    let mut s = String::new();
    for b in ghost.bring_ins.iter().filter(|b| b.declaration().is_some()) {
        let tenure = b.lender().map_or("own".into(), |from| format!("borrowed from {from}"));
        let route = if b.lender().is_none() && b.source.is_some() { "worktree" } else { "report" };
        let persona = b.persona.as_deref().unwrap_or("no persona");
        let _ = write!(
            s,
            "  {}: {}; {persona}, {tenure}, route {route}",
            b.id(),
            b.job().unwrap_or_default()
        );
        if let Some(key) = b.store_key() {
            let store = b.value(key).unwrap_or("not bound");
            let _ = write!(s, "; {persona}'s memory, store {key} at {store}");
            if let Some(index) = b.value("index") {
                let _ = write!(s, ", index {}", std::path::Path::new(store).join(index).display());
            }
        }
        s.push('\n');
    }
    s + "  harness: the core, the reflector and the reflect skill\n"
}

#[cfg(test)]
mod tests;
