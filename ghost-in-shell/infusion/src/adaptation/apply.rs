//! Applying an accepted item: a habit through its memory's server, a
//! proposal or a note as a file under the ghost's state.

use super::batch::Pending;
use super::finding::{Finding, Op};
use super::memory::{create, forget, run, ROOT};
use super::moves;
use super::route::{slug, Action, HARNESS};
use crate::files::{self, write_atomic};
use anyhow::{bail, Context, Result};
use ghost::config::Config;
use ghost::Source;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

pub fn apply(config: &Config, session: &str, p: &Pending) -> Result<String> {
    let f = &p.finding;
    let wrote = |at: PathBuf, what: &str| format!("{what} at {}", at.display());
    match &p.action {
        Action::Already { store } => Ok(format!("already in {store}")),
        Action::Unplaced => bail!("not placed on a persona"),
        Action::Memory { serve, index, delete } => {
            habit(serve, index.as_deref(), delete.as_deref(), f, session)
        }
        Action::Proposal { source, worktree } => {
            Ok(wrote(propose(config, session, p, source.as_ref(), *worktree)?, "proposal"))
        }
        Action::Note { to } => Ok(wrote(note(config, p, to)?, "note")),
    }
}

fn habit(
    serve: &str,
    index: Option<&Path>,
    delete: Option<&str>,
    f: &Finding,
    session: &str,
) -> Result<String> {
    let title = f.title.as_deref().unwrap_or("memory");
    let slug = slug(title);
    let file = format!("{ROOT}/{slug}.md");
    let body = format!(
        "{}\n\nLearned in session {session}, accepted by the person.",
        f.entry.as_deref().unwrap_or_default().trim()
    );
    let calls = match f.op {
        Op::Add => create(
            index,
            &slug,
            title,
            f.memory_type.as_deref().unwrap_or("feedback"),
            f.change.trim(),
            &body,
        )?,
        Op::Remove => forget(index, &file, delete.context("the memory declares no delete tool")?)?,
    };
    run(serve, &calls)?;
    Ok(format!("memory {file}"))
}

fn quotes(f: &Finding) -> String {
    let quote = |e: &super::finding::Evidence| match &e.at {
        Some(at) => format!("> \"{}\" ({at})\n", e.quote),
        None => format!("> \"{}\"\n", e.quote),
    };
    f.evidence.iter().map(quote).collect()
}

pub fn source_at(source: Option<&Source>) -> String {
    source.map_or("its source (not recorded)".into(), |s| s.repository.clone())
}

/// The source with the revision and install date the proposal was made on.
fn on(source: Option<&Source>) -> String {
    let rev = source.and_then(|s| s.rev.as_deref()).map(|r| format!(" at {r}")).unwrap_or_default();
    let date = source
        .and_then(|s| s.installed.as_deref())
        .map(|d| format!(", installed {d}"))
        .unwrap_or_default();
    format!("{}{rev}{date}", source_at(source))
}

fn propose(
    config: &Config,
    session: &str,
    p: &Pending,
    source: Option<&Source>,
    worktree: bool,
) -> Result<PathBuf> {
    let f = &p.finding;
    let thing = p.target.as_deref().unwrap_or(HARNESS);
    let name = slug(&f.change);
    let dir = config.proposals().join(slug(thing));
    let stem = format!("{}-{name}", ghost::time::today());
    let free =
        |k: usize| dir.join(if k == 1 { format!("{stem}.md") } else { format!("{stem}-{k}.md") });
    let at = (1..).map(free).find(|p| !p.exists()).expect("a free name");
    let how = if worktree {
        "Work it in a worktree on the source, into a PR."
    } else {
        "File it as a backlog item on the source."
    };
    let mut text = format!("# Backlog: {name}\n\n## What\n\n{} ({thing})\n", f.change);
    if let Some(e) = &f.edit {
        // Longer than any backtick run in the edit, so the edit cannot close it.
        let fence = "`".repeat(e.split(|c| c != '`').map(str::len).max().unwrap_or(0).max(2) + 1);
        let _ = write!(text, "\nProposed edit:\n\n{fence}\n{e}\n{fence}\n");
    }
    let _ = write!(
        text,
        "\n## Why\n\nSeen in session {session}, accepted by the person:\n\n{}\n## Open questions\n\n- Source: {}. {how}\n",
        quotes(f),
        on(source)
    );
    if let Some(line) = moves::remove_line(&p.moves) {
        let _ = write!(text, "\n{line}\n");
    }
    write_atomic(&at, text.as_bytes())?;
    Ok(at)
}

fn note(config: &Config, p: &Pending, to: &str) -> Result<PathBuf> {
    let f = &p.finding;
    let at = config.notes().join(format!("{}.md", slug(to)));
    let mut text = files::read(&at)?.unwrap_or_else(|| {
        format!(
            "# Notes for {to}
"
        )
    });
    let thing = p.target.as_deref().unwrap_or("?");
    let _ = write!(text, "\n## {thing}, {}\n\n{}\n\n{}", ghost::time::today(), f.change, quotes(f));
    write_atomic(&at, text.as_bytes())?;
    Ok(at)
}
