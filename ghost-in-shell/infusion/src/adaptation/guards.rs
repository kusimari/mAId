//! The guards, set by the person: every finding passes them, in code,
//! before the batch shows it. See the initiative spec `harness-core`,
//! "Update: adaptation, with the person's guards".

use super::batch::{Batch, Dropped, Pending};
use super::finding::{
    Evidence, Finding, Kind, Need, Op, Reflection, CAP, MAX_ENTRY, MIN_QUOTE, TYPES,
};
use super::moves;
use super::route::{memory_of, place, resolve, slug, Placed};
use super::saves::{self, Save};
use super::{ledger, memory::ROOT};
use crate::experience::journal::Line;
use crate::experience::{squash, Bundle, Who};
use anyhow::Result;
use ghost::config::Config;
use ghost::Ghost;

/// The reflection past the guards, replacing the session's batch.
pub fn check(
    config: &Config,
    ghost: &Ghost,
    bundle: &Bundle,
    journal: &[Line],
    r: Reflection,
) -> Result<Batch> {
    let session = &bundle.session;
    let texts: Vec<(Who, String)> =
        bundle.texts().into_iter().map(|(w, t)| (w, squash(t))).collect();
    let saves = saves::of_session(config, ghost, session, journal)?;
    let mut b = Batch { session: session.clone(), saves, ..Batch::default() };
    let mut items = vec![];
    for (i, f) in r.findings.into_iter().enumerate() {
        let guarded = match i < CAP {
            true => guard(ghost, &texts, &mut b.saves, &f),
            false => Err(format!("over the batch cap of {CAP}")),
        };
        match guarded {
            Ok(Some(placed)) => items.push((f, placed, vec![])),
            Ok(None) => {}
            Err(why) => b.dropped.push(Dropped { change: f.change, why }),
        }
    }
    for (f, moved) in moves::items(ghost, &b.saves, &held(config, session)?) {
        match place(ghost, &f) {
            Ok(placed) => items.push((f, placed, moved)),
            Err(why) => b.dropped.push(Dropped { change: f.change, why }),
        }
    }
    let first = b.saves.len() + 1;
    b.items = items
        .into_iter()
        .enumerate()
        .map(|(k, (finding, p, moves))| Pending {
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
    b.keep(config)?;
    Ok(b)
}

/// Rules a decided move moved, or another session's batch moves.
fn held(config: &Config, session: &str) -> Result<std::collections::BTreeSet<String>> {
    let others = Batch::all(config)?.into_iter().filter(|o| o.session != session);
    let waiting = others.flat_map(|o| o.items).flat_map(|p| p.moves).map(|m| m.key);
    Ok(ledger::moved(config)?.into_iter().chain(waiting).collect())
}

/// `Ok(None)` when the finding only flags a save.
fn guard(
    ghost: &Ghost,
    texts: &[(Who, String)],
    saves: &mut [Save],
    f: &Finding,
) -> Result<Option<Placed>, String> {
    let sources = evidence(texts, f)?;
    shape(f)?;
    if f.save.is_some() {
        return match (f.kind, f.op) {
            (Kind::Habit, Op::Remove) => saves::propose(ghost, saves, f).map(|()| None),
            _ => Err("save is only for a removal (kind habit, op remove)".into()),
        };
    }
    if let Some(s) = saved_already(ghost, saves, f) {
        return Err(format!(
            "saved in memory this session ({} {})",
            s.memory,
            s.path.as_deref().unwrap_or("")
        ));
    }
    let mut placed = place(ghost, f)?;
    if f.kind == Kind::Habit {
        placed.needs.extend(not_own_words(&sources));
    }
    if f.contradicts.is_some() {
        placed.needs.push(Need::Contradiction);
    }
    Ok(Some(placed))
}

/// The habit's memory (its persona's, when it names none), and the same
/// file or text.
fn saved_already<'a>(ghost: &Ghost, saves: &'a [Save], f: &Finding) -> Option<&'a Save> {
    if f.kind != Kind::Habit || f.op != Op::Add {
        return None;
    }
    let memory = match f.thing.as_deref().filter(|t| !t.is_empty()) {
        Some(t) => Some(resolve(ghost, t).filter(|b| b.is_memory())?.id()),
        None => memory_of(ghost, f.persona.as_deref()).map(|b| b.id()),
    };
    let file = f.title.as_deref().map(|t| format!("{ROOT}/{}.md", slug(t)));
    let same = |a: &str, b: &str| {
        !a.trim().is_empty() && squash(a).to_lowercase() == squash(b).to_lowercase()
    };
    let texts = [f.entry.as_deref(), Some(f.change.as_str()), f.title.as_deref()];
    saves.iter().find(|s| {
        let on = match &memory {
            Some(m) => *m == s.memory,
            None => f.persona.is_some() && s.persona == f.persona,
        };
        let text = |t: &&str| same(t, &s.text) || s.rule.as_deref().is_some_and(|r| same(t, r));
        on && (file.is_some() && file == s.path || texts.iter().flatten().any(text))
    })
}

/// Who said each quote: every text it is found in.
pub fn evidence(texts: &[(Who, String)], f: &Finding) -> Result<Vec<Vec<Who>>, String> {
    if f.evidence.is_empty() {
        return Err("no evidence".into());
    }
    let whos = |e: &Evidence| {
        let q = squash(&e.quote);
        if q.chars().count() < MIN_QUOTE {
            return Err(format!("quote {:?} is too short", e.quote));
        }
        let found: Vec<Who> =
            texts.iter().filter(|(_, t)| t.contains(&q)).map(|(w, _)| *w).collect();
        match found.is_empty() {
            true => Err(format!("quote {:?} is not in the session", e.quote)),
            false => Ok(found),
        }
    };
    f.evidence.iter().map(whos).collect()
}

/// What the batch shows and a write puts in later context is one plain
/// line each, so the person sees all of it.
pub fn shape(f: &Finding) -> Result<(), String> {
    let fields = [
        ("change", Some(f.change.as_str())),
        ("entry", f.entry.as_deref()),
        ("title", f.title.as_deref()),
        ("type", f.memory_type.as_deref()),
    ];
    if let Some((name, _)) =
        fields.iter().find(|(_, v)| v.is_some_and(|v| v.contains(['\n', '\r'])))
    {
        return Err(format!("its {name} spans more than one line"));
    }
    let long = f.entry.as_deref().is_some_and(|e| e.chars().count() > MAX_ENTRY);
    if f.kind == Kind::Habit && long {
        return Err(format!("its entry is longer than {MAX_ENTRY} characters"));
    }
    if f.title.as_deref().is_some_and(|t| t.contains(['[', ']'])) {
        return Err("its title holds [ or ], which an index line cannot carry".into());
    }
    if f.change.contains("](") {
        return Err("its change holds ](, which would read as an index link".into());
    }
    match f.memory_type.as_deref() {
        Some(t) if !TYPES.contains(&t) => {
            Err(format!("type {t} is not one of {}", TYPES.join(", ")))
        }
        _ => Ok(()),
    }
}

/// A habit's quotes must all be the person's: one also in tool or told
/// text may only be the agent repeating it.
pub fn not_own_words(sources: &[Vec<Who>]) -> Option<Need> {
    let others: Vec<&Vec<Who>> = sources.iter().filter(|w| !w.contains(&Who::Person)).collect();
    let tool = |w: &&Vec<Who>| w.iter().any(|x| matches!(x, Who::Tool | Who::Told));
    match (others.is_empty(), others.iter().any(tool)) {
        (true, _) => None,
        (false, true) => Some(Need::ToolContent),
        (false, false) => Some(Need::NotOwnWords),
    }
}
