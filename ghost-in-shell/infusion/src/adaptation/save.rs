//! A memory the session saved to a persona's memory, shown at the batch and
//! kept per session so the person can remove it later. See project.md
//! "My harness", Adaptation, "Saved in memory".

use super::removal::Removal;
use super::save_origin::{self, SaveOrigin};
use super::{id, resolve};
use crate::experience::{squash, Bundle, McpCall, Wrote};
use crate::expression::delivery::check_id;
use crate::files::write_atomic;
use anyhow::{Context, Result};
use ghost::config::Config;
use ghost::memory::Memory;
use ghost::{BringIn, Ghost};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Save {
    /// Its number in the batch; the decisions come after the saves.
    pub n: usize,
    /// The bring-in a tagged rule is for (`<part>/<name>`); none for a
    /// memory with no tag, or a tag no declared bring-in has.
    pub thing: Option<String>,
    /// `<part>/<name>`.
    pub memory: String,
    pub persona: Option<String>,
    /// `/memories/...`.
    pub path: String,
    /// What the call wrote: a tagged rule's body, else the memory's
    /// description, name or first line, or an edit's new text.
    pub text: String,
    /// What the memory says now, when it no longer holds what was written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now: Option<String>,
    /// Its name and body, which a habit proposed again is matched on.
    #[serde(skip)]
    pub name: Option<String>,
    #[serde(skip)]
    pub body: String,
    /// `<file>:<line>` of the call that saved it.
    pub at: String,
    pub origin: SaveOrigin,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    /// The session made the memory; else it edited one that was there,
    /// which a removal would take away whole, so none is offered.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub created: bool,
    /// Why "remove" cannot take it out, when it cannot: it was there
    /// before, or its memory is borrowed or declares no delete.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept_because: Option<String>,
    /// Its text's hash at the batch: a remove takes only what was shown.
    #[serde(default)]
    pub hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removal: Option<Removal>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
}

impl Save {
    /// What the memory holds now, which a move into a skill carries.
    pub fn rule(&self) -> &str {
        self.now.as_deref().unwrap_or(&self.text)
    }
}

/// Only a declared write or delete, on the memory's own server, counts.
fn written_by<'a>(ghost: &'a Ghost, call: &McpCall) -> Option<(&'a BringIn, bool)> {
    ghost.bring_ins.iter().find_map(|b| {
        let d = b
            .declaration()
            .filter(|_| b.is_memory() && b.name == call.server)?;
        if d.delete.as_deref() == Some(call.tool.as_str()) {
            Some((b, true))
        } else {
            d.writes.contains(&call.tool).then_some((b, false))
        }
    })
}

/// Only memories still in their store, once each, numbered from 1.
pub fn found(ghost: &Ghost, bundle: &Bundle) -> Vec<Save> {
    let (mut made, mut unsure) = (BTreeSet::new(), BTreeSet::new());
    created_in(ghost, bundle, &mut made, &mut unsure);
    let created = &made - &unsure;
    let mut out: Vec<Save> = vec![];
    found_into(ghost, bundle, &created, &mut out);
    for (i, s) in out.iter_mut().enumerate() {
        s.n = i + 1;
    }
    out
}

/// Memory, tool, input, call place, and whether it deletes.
type Write<'a> = (&'a BringIn, &'a str, Value, &'a str, bool);

fn writes<'a>(ghost: &'a Ghost, bundle: &'a Bundle) -> Vec<Write<'a>> {
    bundle
        .did
        .iter()
        .filter(|d| !d.failed)
        .filter_map(|d| {
            if let Some(call) = &d.mcp {
                let (m, deletes) = written_by(ghost, call)?;
                let input = serde_json::from_str::<Value>(&d.input).ok()?;
                return Some((m, call.tool.as_str(), input, d.at.as_str(), deletes));
            }
            let (m, input) = file_write(ghost, d.wrote.as_ref()?)?;
            Some((m, d.tool.as_str(), input, d.at.as_str(), false))
        })
        .collect()
}

/// The shell's own write of a memory's file never counts as made by the
/// session, since it may replace a file that was there.
fn file_write<'a>(ghost: &'a Ghost, wrote: &Wrote) -> Option<(&'a BringIn, Value)> {
    let at = Path::new(&wrote.path);
    if !at.is_absolute() || at.components().any(|c| c == Component::ParentDir) {
        return None;
    }
    let key = match wrote.whole {
        true => "file_text",
        false => "new_str",
    };
    ghost
        .bring_ins
        .iter()
        .filter(|b| b.is_memory())
        .find_map(|m| {
            let path = Memory::of(m)?.ok()?.path_of(at)?;
            Some((m, serde_json::json!({"path": path, key: wrote.text})))
        })
}

/// Line by line too, since one write's edits need not be next to each other.
fn holds(file: &str, new: &str) -> bool {
    let file = squash(file);
    file.contains(&squash(new))
        || new
            .lines()
            .map(squash)
            .filter(|l| !l.is_empty())
            .all(|l| file.contains(&l))
}

fn said(ghost: &Ghost, text: &str) -> (Option<String>, String) {
    match tagged(text).and_then(|(t, r)| Some((resolve(ghost, &t)?, r))) {
        Some((b, rule)) => (Some(id(b)), rule),
        None => (None, summary(text)),
    }
}

type Paths = BTreeSet<(String, String)>;

/// Made means a `memory_create` that did not fail (it fails on a file that is
/// there), followed through its renames. A deleted path, or a rename from a
/// path not made here, goes in `unsure`, since its order against a
/// sub-session's calls cannot be told.
fn created_in(ghost: &Ghost, bundle: &Bundle, made: &mut Paths, unsure: &mut Paths) {
    for (m, call, input, _, deletes) in writes(ghost, bundle) {
        let key = |k: &str| input[k].as_str().map(|p| (id(m), p.to_string()));
        if deletes {
            if let Some(p) = key("path") {
                made.remove(&p);
                unsure.insert(p);
            }
        } else if call == "memory_create" {
            made.extend(key("path"));
        } else if let (Some(old), Some(new)) = (key("old_path"), key("new_path")) {
            if made.remove(&old) {
                made.insert(new);
            } else {
                unsure.insert(new);
            }
        }
    }
    for sub in &bundle.sub_sessions {
        created_in(ghost, sub, made, unsure);
    }
}

fn found_into(
    ghost: &Ghost,
    bundle: &Bundle,
    created: &BTreeSet<(String, String)>,
    out: &mut Vec<Save>,
) {
    for (m, _, input, at, deletes) in writes(ghost, bundle) {
        if deletes {
            continue;
        }
        // A rename's memory is where it went.
        let Some(path) = input["path"].as_str().or(input["new_path"].as_str()) else {
            continue;
        };
        let Some(file) = in_store(m, path) else {
            continue;
        };
        if out.iter().any(|s| s.path == path && s.memory == id(m)) {
            continue;
        }
        let (name, body) = parts(&file);
        let (thing, current) = said(ghost, &file);
        let (text, origin_text, still) = match (
            input["file_text"].as_str(),
            input["new_str"].as_str().or(input["insert_text"].as_str()),
        ) {
            (Some(whole), _) => {
                let (_, t) = said(ghost, whole);
                let o = format!("{t} {}", parts(whole).1);
                (t, o, whole.trim() == file.trim())
            }
            (None, Some(new)) => (squash(new), new.to_string(), holds(&file, new)),
            (None, None) => (current.clone(), format!("{current} {body}"), true),
        };
        let now = (!still).then(|| match current == text {
            true => body
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or_default()
                .to_string(),
            false => current.clone(),
        });
        let (origin, words) = save_origin::of(bundle, at, &origin_text);
        out.push(Save {
            n: 0,
            thing,
            memory: id(m),
            persona: m.persona.clone(),
            path: path.into(),
            text,
            now,
            name,
            body,
            at: at.into(),
            origin,
            words,
            created: created.contains(&(id(m), path.to_string())),
            kept_because: match created.contains(&(id(m), path.to_string())) {
                false => Some("a memory that was there before this session".into()),
                true => super::removal::delete_of(m).err(),
            },
            hash: hash(&file),
            removal: None,
            removed: false,
        });
    }
    for sub in &bundle.sub_sessions {
        found_into(ghost, sub, created, out);
    }
}

pub fn hash(text: &str) -> String {
    format!("{:016x}", crate::expression::delivery::fnv1a(text))
}

fn in_store(m: &BringIn, path: &str) -> Option<String> {
    ghost::contract::read_small(&Memory::of(m)?.ok()?.file_of(path)?).ok()
}

fn tagged(text: &str) -> Option<(String, String)> {
    let parsed = gray_matter::Matter::<gray_matter::engine::YAML>::new()
        .parse::<Value>(text)
        .ok()?;
    let tag = parsed.data?["metadata"]["bring-in"].as_str()?.to_string();
    let body = parsed.content.trim().to_string();
    (!body.is_empty()).then_some((tag, body))
}

fn split(text: &str) -> (Value, String) {
    match gray_matter::Matter::<gray_matter::engine::YAML>::new().parse::<Value>(text) {
        Ok(p) => (p.data.unwrap_or_default(), p.content),
        Err(_) => (Value::Null, text.to_string()),
    }
}

fn parts(text: &str) -> (Option<String>, String) {
    let (data, body) = split(text);
    (
        data["name"].as_str().map(str::to_string),
        body.trim().to_string(),
    )
}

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

fn at(config: &Config, session: &str) -> Result<PathBuf> {
    check_id("session id", session)?;
    Ok(config.state.join("saves").join(format!("{session}.json")))
}

/// Replaces any kept before.
pub fn keep(config: &Config, session: &str, saves: &[Save]) -> Result<()> {
    let at = at(config, session)?;
    if saves.is_empty() {
        return forget(config, session);
    }
    write_atomic(&at, serde_json::to_string_pretty(saves)?.as_bytes())
        .with_context(|| format!("cannot write {}", at.display()))
}

pub fn kept(config: &Config, session: &str) -> Result<Vec<Save>> {
    let at = at(config, session)?;
    match fs::read_to_string(&at) {
        Ok(t) => serde_json::from_str(&t)
            .with_context(|| format!("{} is not a session's saves", at.display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", at.display())),
    }
}

/// A dismissed session keeps no saves to remove.
pub fn forget(config: &Config, session: &str) -> Result<()> {
    let at = at(config, session)?;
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
        };
        let s = Save {
            n: 2,
            thing: None,
            memory: "p/m".into(),
            persona: None,
            path: "/memories/a.md".into(),
            text: "a".into(),
            now: None,
            name: Some("dropped".into()),
            body: "dropped".into(),
            at: "t:1".into(),
            origin: SaveOrigin::Agent,
            words: None,
            created: true,
            kept_because: None,
            hash: String::new(),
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
        assert!(!at(&config, "s1").unwrap().exists(), "no saves, no file");
        assert!(kept(&config, "../x").is_err(), "a session id is checked");
    }
}
