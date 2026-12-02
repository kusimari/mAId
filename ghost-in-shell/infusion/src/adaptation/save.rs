//! Save: one memory the session saved to a persona's memory, through a
//! tool its declaration names in `writes`, that is in its store now. The
//! agent saves freely during the session; at the batch each save is shown,
//! numbered before the decisions, with its origin and the person's words
//! that led to it, and kept per session so the person can remove it later.
//! See specs/feature/reflect-on-saves.md, Design "Save", and project.md
//! "My harness", Adaptation.

use super::removal::Removal;
use super::save_origin::{self, SaveOrigin};
use super::{id, is_memory, resolve};
use crate::experience::Bundle;
use crate::files::write_atomic;
use anyhow::{Context, Result};
use ghost::config::Config;
use ghost::environment::{contained, index_of};
use ghost::{BringIn, Ghost};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

/// One memory this session saved.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Save {
    /// Its number in the batch; the decisions come after the saves.
    pub n: usize,
    /// The bring-in a tagged rule is for (`<part>/<name>`); none for a
    /// memory with no tag, or a tag no declared bring-in has.
    pub thing: Option<String>,
    /// The memory it is in (`<part>/<name>`), and its persona.
    pub memory: String,
    pub persona: Option<String>,
    /// The memory tool's path, `/memories/...`.
    pub path: String,
    /// A tagged rule's body; else the memory's description, name or first
    /// line.
    pub text: String,
    /// Its name and body, which a habit proposed again is matched on.
    #[serde(skip)]
    pub name: Option<String>,
    #[serde(skip)]
    pub body: String,
    /// The tool call that saved it, `<file>:<line>`.
    pub at: String,
    pub origin: SaveOrigin,
    /// The person's words that led to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    /// The reflector's proposal to remove it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removal: Option<Removal>,
    /// The person removed it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
}

/// The memory a tool call writes on, when it is a write its declaration
/// names, on its own server: `mcp__<name>__<tool>`, or a plugin's
/// `mcp__plugin_<p>_<name>__<tool>`.
fn written_by<'a>(ghost: &'a Ghost, tool: &str) -> Option<&'a BringIn> {
    let (server, call) = tool.strip_prefix("mcp__")?.split_once("__")?;
    ghost.bring_ins.iter().find(|b| {
        is_memory(b)
            && on_server(server, &b.name)
            && b.declaration()
                .is_some_and(|d| d.writes.iter().any(|w| w == call))
    })
}

/// A plugin's server is `plugin_<plugin>_<name>`: the name must follow a
/// plugin name and its `_`, so `plugin_x_otherpersonal-memory` is not
/// `personal-memory`.
fn on_server(server: &str, memory: &str) -> bool {
    server == memory
        || server
            .strip_prefix("plugin_")
            .and_then(|p| p.strip_suffix(memory))
            .is_some_and(|p| p.len() > 1 && p.ends_with('_'))
}

/// Every memory a declared write in the session or its sub-sessions saved,
/// that is in its store now, once each, numbered from 1.
pub fn found(ghost: &Ghost, bundle: &Bundle) -> Vec<Save> {
    let mut out: Vec<Save> = vec![];
    found_into(ghost, bundle, &mut out);
    for (i, s) in out.iter_mut().enumerate() {
        s.n = i + 1;
    }
    out
}

fn found_into(ghost: &Ghost, bundle: &Bundle, out: &mut Vec<Save>) {
    for d in bundle.did.iter().filter(|d| !d.failed) {
        let Some(m) = written_by(ghost, &d.tool) else {
            continue;
        };
        let Ok(input) = serde_json::from_str::<Value>(&d.input) else {
            continue;
        };
        let Some(path) = input["path"].as_str() else {
            continue;
        };
        let Some(file) = in_store(m, path) else {
            continue;
        };
        if out.iter().any(|s| s.path == path && s.memory == id(m)) {
            continue;
        }
        let (name, body) = parts(&file);
        let (thing, text) = match tagged(&file).and_then(|(t, r)| Some((resolve(ghost, &t)?, r))) {
            Some((b, rule)) => (Some(id(b)), rule),
            None => (None, summary(&file)),
        };
        let (origin, words) = save_origin::of(bundle, &d.at, &format!("{text} {body}"));
        out.push(Save {
            n: 0,
            thing,
            memory: id(m),
            persona: m.persona.clone(),
            path: path.into(),
            text,
            name,
            body,
            at: d.at.clone(),
            origin,
            words,
            removal: None,
            removed: false,
        });
    }
    for sub in &bundle.sub_sessions {
        found_into(ghost, sub, out);
    }
}

/// A memory file's path in the store the server serves as `/memories`
/// (the index's dir), when the path stays in it and is not the index.
pub fn file_of(m: &BringIn, path: &str) -> Option<PathBuf> {
    let rel = path.strip_prefix("/memories/")?;
    if !Path::new(rel)
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
    {
        return None;
    }
    let (store, index) = index_of(m)?.ok()?;
    let dir = index.parent()?.strip_prefix(&store).ok()?.to_path_buf();
    let file = contained(&store, &dir.join(rel)).ok()?;
    // The index lists memories; it is not one.
    if Some(Path::new(rel).as_os_str()) == index.file_name() {
        return None;
    }
    Some(file)
}

fn in_store(m: &BringIn, path: &str) -> Option<String> {
    ghost::contract::read_small(&file_of(m, path)?).ok()
}

/// A memory's `metadata.bring-in` tag and its body.
fn tagged(text: &str) -> Option<(String, String)> {
    let parsed = gray_matter::Matter::<gray_matter::engine::YAML>::new()
        .parse::<Value>(text)
        .ok()?;
    let tag = parsed.data?["metadata"]["bring-in"].as_str()?.to_string();
    let body = parsed.content.trim().to_string();
    (!body.is_empty()).then_some((tag, body))
}

/// A memory's frontmatter and body.
fn split(text: &str) -> (Value, String) {
    match gray_matter::Matter::<gray_matter::engine::YAML>::new().parse::<Value>(text) {
        Ok(p) => (p.data.unwrap_or_default(), p.content),
        Err(_) => (Value::Null, text.to_string()),
    }
}

/// A memory's name and trimmed body.
fn parts(text: &str) -> (Option<String>, String) {
    let (data, body) = split(text);
    (
        data["name"].as_str().map(str::to_string),
        body.trim().to_string(),
    )
}

/// What an untagged memory says in one line: its description, its name,
/// or its body's first line.
fn summary(text: &str) -> String {
    let (data, body) = split(text);
    ["description", "name"]
        .iter()
        .filter_map(|k| data[*k].as_str())
        .chain(body.lines())
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default()
        .to_string()
}

fn at(config: &Config, session: &str) -> PathBuf {
    config.state.join("saves").join(format!("{session}.json"))
}

/// Keep a session's saves as the batch numbered them, replacing any.
pub fn keep(config: &Config, session: &str, saves: &[Save]) -> Result<()> {
    let at = at(config, session);
    if saves.is_empty() {
        return forget(config, session);
    }
    write_atomic(&at, serde_json::to_string_pretty(saves)?.as_bytes())
        .with_context(|| format!("cannot write {}", at.display()))
}

/// A session's saves, as its last batch numbered them.
pub fn kept(config: &Config, session: &str) -> Result<Vec<Save>> {
    let at = at(config, session);
    match fs::read_to_string(&at) {
        Ok(t) => serde_json::from_str(&t)
            .with_context(|| format!("{} is not a session's saves", at.display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", at.display())),
    }
}

/// A dismissed session keeps no saves to remove.
pub fn forget(config: &Config, session: &str) -> Result<()> {
    let at = at(config, session);
    match fs::remove_file(&at) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            Err(e).with_context(|| format!("cannot remove {}", at.display()))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugins_server_name_must_end_in_the_memorys_whole_name() {
        assert!(on_server("personal-memory", "personal-memory"));
        assert!(on_server("plugin_maid_personal-memory", "personal-memory"));
        assert!(!on_server(
            "plugin_x_otherpersonal-memory",
            "personal-memory"
        ));
        assert!(!on_server("plugin__personal-memory", "personal-memory"));
    }

    #[test]
    fn an_untagged_memory_says_its_description_then_name_then_first_line() {
        assert_eq!(summary("---\nname: n\ndescription: d\n---\nbody\n"), "d");
        assert_eq!(summary("---\nname: n\n---\nbody\n"), "n");
        assert_eq!(summary("\n  first\nsecond\n"), "first");
    }

    #[test]
    fn kept_saves_read_back_as_numbered_and_forget_clears_them() {
        let d = tempfile::TempDir::new().unwrap();
        let config = Config {
            state: d.path().join("state"),
            candidates: true,
            old_names: vec![],
        };
        let s = Save {
            n: 2,
            thing: None,
            memory: "p/m".into(),
            persona: None,
            path: "/memories/a.md".into(),
            text: "a".into(),
            name: Some("dropped".into()),
            body: "dropped".into(),
            at: "t:1".into(),
            origin: SaveOrigin::Agent,
            words: None,
            removal: None,
            removed: false,
        };
        keep(&config, "s1", std::slice::from_ref(&s)).unwrap();
        let back = kept(&config, "s1").unwrap();
        assert_eq!(back[0].n, 2);
        assert_eq!(back[0].body, "", "what a habit is matched on is not kept");
        forget(&config, "s1").unwrap();
        assert!(kept(&config, "s1").unwrap().is_empty());
        keep(&config, "s1", &[]).unwrap();
        assert!(!at(&config, "s1").exists(), "no saves, no file");
    }
}
