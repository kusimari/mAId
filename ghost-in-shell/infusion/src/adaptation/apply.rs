//! Applying an accepted item: a habit through its memory's server, a
//! proposal or a note as a file under the ghost's state.

use super::batch::Pending;
use super::finding::{Finding, Op};
use super::route::{slug, Action, HARNESS};
use super::{memory, moves, removal};
use crate::files::write_atomic;
use anyhow::{bail, Context, Result};
use ghost::config::Config;
use ghost::parts::Source;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub(super) fn apply(config: &Config, p: &Pending) -> Result<String> {
    let f = &p.finding;
    match &p.action {
        Action::Already { store } => Ok(format!("already in {store}")),
        Action::Unplaced => bail!("not placed on a persona"),
        Action::Memory {
            serve,
            index,
            delete,
        } => write_memory(serve, index.as_deref(), delete.as_deref(), f, &p.session),
        Action::Proposal { source, worktree } => {
            let at = propose(config, p, source.as_ref(), *worktree)?;
            Ok(format!("proposal at {}", at.display()))
        }
        Action::Note { to } => {
            let at = note(config, p, to)?;
            Ok(format!("note at {}", at.display()))
        }
    }
}

fn write_memory(
    serve: &str,
    index: Option<&Path>,
    delete: Option<&str>,
    f: &Finding,
    session: &str,
) -> Result<String> {
    let title = f.title.as_deref().unwrap_or("memory");
    let slug = slug(title);
    let file = format!("{}/{slug}.md", memory::ROOT);
    let calls = match f.op {
        Op::Add => memory::create(
            index,
            &slug,
            title,
            f.memory_type.as_deref().unwrap_or("feedback"),
            f.change.lines().next().unwrap_or_default().trim(),
            &format!(
                "{}\n\nLearned in session {session}, accepted by the person.",
                f.entry.as_deref().unwrap_or_default().trim()
            ),
        )?,
        Op::Remove => removal::calls(
            index,
            &file,
            delete.context("the memory declares no delete tool")?,
        )?,
    };
    memory::run(serve, &calls)?;
    Ok(format!("memory {file}"))
}

fn quotes(f: &Finding) -> String {
    f.evidence
        .iter()
        .map(|e| match &e.at {
            Some(at) => format!("> \"{}\" ({at})\n", e.quote),
            None => format!("> \"{}\"\n", e.quote),
        })
        .collect()
}

pub(super) fn source_at(source: Option<&Source>) -> String {
    match source {
        Some(s) => s.repository.clone(),
        None => "its source (not recorded)".into(),
    }
}

fn propose(
    config: &Config,
    p: &Pending,
    source: Option<&Source>,
    worktree: bool,
) -> Result<PathBuf> {
    let f = &p.finding;
    let thing = p.target.as_deref().unwrap_or(HARNESS);
    let name = slug(&f.change);
    let dir = config.proposals().join(slug(thing));
    let stem = format!("{}-{name}", ghost::time::today());
    let at = (1..)
        .map(|k| match k {
            1 => dir.join(format!("{stem}.md")),
            k => dir.join(format!("{stem}-{k}.md")),
        })
        .find(|p| !p.exists())
        .expect("a free name");
    let on = format!(
        "{}{}",
        source_at(source),
        source
            .and_then(|s| s.rev.as_deref())
            .map(|r| format!(" at {r}"))
            .unwrap_or_default()
            + &source
                .and_then(|s| s.installed.as_deref())
                .map(|d| format!(", installed {d}"))
                .unwrap_or_default()
    );
    let how = match worktree {
        true => "Work it in a worktree on the source, into a PR.",
        false => "File it as a backlog item on the source.",
    };
    let mut text = format!("# Backlog: {name}\n\n## What\n\n{} ({thing})\n", f.change);
    if let Some(e) = &f.edit {
        // A fence longer than any backtick run in the edit, so the edit
        // cannot close it and add text outside it.
        let longest = e.split(|c| c != '`').map(str::len).max().unwrap_or(0);
        let fence = "`".repeat(longest.max(2) + 1);
        let _ = write!(text, "\nProposed edit:\n\n{fence}\n{e}\n{fence}\n");
    }
    let _ = write!(
        text,
        "\n## Why\n\nSeen in session {}, accepted by the person:\n\n{}\n## Open questions\n\n- Source: {on}. {how}\n",
        p.session,
        quotes(f)
    );
    if let Some(line) = moves::remove_line(&p.moves) {
        let _ = write!(text, "\n{line}\n");
    }
    write_atomic(&at, text.as_bytes()).with_context(|| format!("cannot write {}", at.display()))?;
    Ok(at)
}

fn note(config: &Config, p: &Pending, to: &str) -> Result<PathBuf> {
    let f = &p.finding;
    let at = config.notes().join(format!("{}.md", slug(to)));
    let mut text = match fs::read_to_string(&at) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => format!("# Notes for {to}\n"),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", at.display())),
    };
    let _ = write!(
        text,
        "\n## {}, {}\n\n{}\n\n{}",
        p.target.as_deref().unwrap_or("?"),
        ghost::time::today(),
        f.change,
        quotes(f)
    );
    write_atomic(&at, text.as_bytes()).with_context(|| format!("cannot write {}", at.display()))?;
    Ok(at)
}
