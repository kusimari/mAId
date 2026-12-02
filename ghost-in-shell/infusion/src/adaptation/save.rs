//! Save: one memory the session saved to a persona's memory, through a
//! tool its declaration names in `writes`, or by the shell's own file
//! edit or write on a file the memory serves, that is in its store now. It
//! is shown as the call wrote it, and as it is now when that differs. The
//! agent saves freely during the session; at the batch each save is shown,
//! numbered before the decisions, with its origin and the person's words
//! that led to it, and kept per session so the person can remove it later.
//! See project.md "My harness", Adaptation, "Saved in memory".

use super::removal::Removal;
use super::save_origin::{self, SaveOrigin};
use super::{id, is_memory, resolve};
use crate::experience::{squash, Bundle};
use crate::expression::delivery::check_id;
use crate::files::write_atomic;
use anyhow::{Context, Result};
use ghost::config::Config;
use ghost::environment::{contained, index_of};
use ghost::{BringIn, Ghost};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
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
    /// The tool call that saved it, `<file>:<line>`.
    pub at: String,
    pub origin: SaveOrigin,
    /// The person's words that led to it.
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
    /// The reflector's proposal to remove it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removal: Option<Removal>,
    /// The person removed it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
}

impl Save {
    /// What the memory holds now, which a move into a skill carries.
    pub fn rule(&self) -> &str {
        self.now.as_deref().unwrap_or(&self.text)
    }
}

/// The memory a tool call changes, when it is a write or the delete its
/// declaration names, on its own server: `mcp__<name>__<tool>`, or a
/// plugin's `mcp__plugin_<p>_<name>__<tool>`; and whether it deletes.
fn written_by<'a>(ghost: &'a Ghost, tool: &str) -> Option<(&'a BringIn, bool)> {
    let (server, call) = tool.strip_prefix("mcp__")?.split_once("__")?;
    ghost.bring_ins.iter().find_map(|b| {
        let d = b
            .declaration()
            .filter(|_| is_memory(b) && on_server(server, &b.name))?;
        if d.delete.as_deref() == Some(call) {
            Some((b, true))
        } else {
            d.writes.iter().any(|w| w == call).then_some((b, false))
        }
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

/// One declared write or delete that did not fail: its memory, the memory
/// tool's command, its input, where the call is, and whether it deletes.
type Write<'a> = (&'a BringIn, &'a str, Value, &'a str, bool);

/// Each declared write or delete of `bundle` that did not fail, in order,
/// and each of the shell's own file edits and writes on a memory's file.
fn writes<'a>(ghost: &'a Ghost, bundle: &'a Bundle) -> Vec<Write<'a>> {
    bundle
        .did
        .iter()
        .filter(|d| !d.failed)
        .filter_map(|d| {
            let input = serde_json::from_str::<Value>(&d.input).ok()?;
            if let Some((m, deletes)) = written_by(ghost, &d.tool) {
                let call = d.tool.rsplit_once("__")?.1;
                return Some((m, call, input, d.at.as_str(), deletes));
            }
            let (m, input) = file_write(ghost, &d.tool, &input)?;
            Some((m, d.tool.as_str(), input, d.at.as_str(), false))
        })
        .collect()
}

/// Claude Code's own `Edit`, `MultiEdit` or `Write` on a file a memory
/// serves, as that memory's write: its `/memories/...` path and the text
/// it put there. It never counts as made by the session, since a write may
/// replace a file that was there.
fn file_write<'a>(ghost: &'a Ghost, tool: &str, input: &Value) -> Option<(&'a BringIn, Value)> {
    let text = match tool {
        "Write" => input["content"].as_str()?.to_string(),
        "Edit" => input["new_string"].as_str()?.to_string(),
        "MultiEdit" => input["edits"]
            .as_array()?
            .iter()
            .filter_map(|e| e["new_string"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return None,
    };
    let at = Path::new(input["file_path"].as_str()?);
    if !at.is_absolute() || at.components().any(|c| c == Component::ParentDir) {
        return None;
    }
    ghost
        .bring_ins
        .iter()
        .filter(|b| is_memory(b))
        .find_map(|m| {
            let (_, index) = index_of(m)?.ok()?;
            let dir = index.parent()?;
            let rel = at
                .strip_prefix(dir)
                .ok()
                .or_else(|| at.strip_prefix(dir.canonicalize().ok()?).ok())?;
            let path = format!("/memories/{}", rel.to_str()?);
            file_of(m, &path)?;
            let key = match tool {
                "Write" => "file_text",
                _ => "new_str",
            };
            Some((m, serde_json::json!({"path": path, key: text})))
        })
}

/// Whether `file` still holds an edit's new text: whole, or each of its
/// lines, since a `MultiEdit`'s edits need not be next to each other.
fn holds(file: &str, new: &str) -> bool {
    let file = squash(file);
    file.contains(&squash(new))
        || new
            .lines()
            .map(squash)
            .filter(|l| !l.is_empty())
            .all(|l| file.contains(&l))
}

/// What a memory text says in its line: a tagged rule's body and its
/// bring-in, else its description, name or first line.
fn said(ghost: &Ghost, text: &str) -> (Option<String>, String) {
    match tagged(text).and_then(|(t, r)| Some((resolve(ghost, &t)?, r))) {
        Some((b, rule)) => (Some(id(b)), rule),
        None => (None, summary(text)),
    }
}

type Paths = BTreeSet<(String, String)>;

/// The memories the session made (`made`): a `memory_create` that did not
/// fail (it fails on a file that is there), followed through its renames.
/// A path a delete names, or a rename from a path not made here, goes in
/// `unsure`, and is not counted made: so is any such path whose order
/// against a sub-session's calls cannot be told.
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
        // What the call wrote: a whole file, or an edit's new text.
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

/// A memory text's hash, as a save keeps it.
pub fn hash(text: &str) -> String {
    format!("{:016x}", crate::expression::delivery::fnv1a(text))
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

fn at(config: &Config, session: &str) -> Result<PathBuf> {
    check_id("session id", session)?;
    Ok(config.state.join("saves").join(format!("{session}.json")))
}

/// Keep a session's saves as the batch numbered them, replacing any.
pub fn keep(config: &Config, session: &str, saves: &[Save]) -> Result<()> {
    let at = at(config, session)?;
    if saves.is_empty() {
        return forget(config, session);
    }
    write_atomic(&at, serde_json::to_string_pretty(saves)?.as_bytes())
        .with_context(|| format!("cannot write {}", at.display()))
}

/// A session's saves, as its last batch numbered them.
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
