//! The bring-in contract: what a bring-in declares about itself, carried in
//! its standard's own extension slot so the unit stays a plain unit of its
//! standard. See project.md "My harness".

use crate::markdown;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub const NAMESPACE: &str = crate::NAME;

/// A declaration of any other version, or of none, is refused.
pub const CONTRACT: u64 = 1;

/// Says where a unit's slot is.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Standard {
    Skill,
    Plugin,
    Mcp,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Session,
    Turn,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
pub struct Signals {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outcomes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jobs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locations: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
pub struct Key {
    #[serde(default)]
    pub about: String,
    /// Its value is never held, only where it comes from (`env:<NAME>`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secret: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub optional: bool,
    /// `arg:<flag>` (the registered argument after the flag), `command`
    /// (the registered command and arguments), `env:<NAME>`, `value:<text>`
    /// or `path:<template>` (`$NAME`, `${NAME:-default}`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bind: Option<String>,
}

/// Names config keys, not paths.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
pub struct State {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permanent: Option<String>,
}

impl State {
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.permanent.iter().map(String::as_str)
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Declaration {
    pub contract: u64,
    /// Set where its standard's name is not the bring-in's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub scope: Scope,
    pub job: String,
    #[serde(default)]
    pub signals: Signals,
    /// A `<file>#<anchor>` pointer to the few lines that come first while
    /// it applies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub config: BTreeMap<String, Key>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<State>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<String>,
    /// `<file glob>#<heading slug>`, relative to the session's location.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub record: Vec<String>,
    /// On a memory bring-in only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persona: Option<String>,
    /// On a memory bring-in only: how a save the agent makes is found.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub writes: Vec<String>,
    /// On a memory bring-in only: a save the person removes goes through it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete: Option<String>,
    /// On a plugin, its standard `repository` field when the slot names none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
}

#[derive(Serialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "lowercase", tag = "is")]
pub enum Slot {
    Declared(Box<Declaration>),
    /// No declaration: the standard's own description stands in for `job`.
    Undeclared {
        description: Option<String>,
    },
}

/// `Err` says why the unit or its declaration could not be read.
pub fn read(standard: Standard, path: &Path) -> Result<Slot, String> {
    if !path.is_absolute() {
        return Err(format!("{} is not an absolute path", path.display()));
    }
    let text = read_small(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    match standard {
        Standard::Skill => from_skill(&text),
        Standard::Plugin => from_manifest(&text, "extensions"),
        Standard::Mcp => from_manifest(&text, "_meta"),
    }
}

/// `file` is relative to the unit's dir, never absolute or through `..`;
/// `anchor` is a heading's slug as GitHub makes it.
pub fn rules(unit: &Path, pointer: &str) -> Result<String, String> {
    let (file, anchor) = pointer
        .split_once('#')
        .filter(|(f, a)| !f.is_empty() && !a.is_empty())
        .ok_or_else(|| format!("rules {pointer:?} is not <file>#<anchor>"))?;
    let rel = Path::new(file);
    if rel.is_absolute() || rel.components().any(|c| c == std::path::Component::ParentDir) {
        return Err(format!("rules {pointer:?} must stay in the unit's dir"));
    }
    let path = unit.parent().unwrap_or(Path::new("/")).join(rel);
    section(&path, anchor)
}

pub fn section(path: &Path, anchor: &str) -> Result<String, String> {
    let text = read_small(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    markdown::section(&text, anchor)
        .ok_or_else(|| format!("no heading #{anchor} in {}", path.display()))
}

/// A manifest is a small regular file. Anything else (a FIFO, a device, a
/// huge file) would stall or swell the hook that reads it.
const MAX_MANIFEST: u64 = 1 << 20;

pub fn read_small(path: &Path) -> std::io::Result<String> {
    use std::io::{Error, Read};
    if !fs::metadata(path)?.is_file() {
        return Err(Error::other("not a regular file"));
    }
    let mut text = String::new();
    fs::File::open(path)?.take(MAX_MANIFEST + 1).read_to_string(&mut text)?;
    if text.len() as u64 > MAX_MANIFEST {
        return Err(Error::other("larger than 1 MiB"));
    }
    Ok(text)
}

/// A URL or `{ "url" }`.
pub fn repository(manifest: &Value) -> Option<&str> {
    let r = &manifest["repository"];
    r.as_str().or_else(|| r["url"].as_str())
}

fn from_manifest(text: &str, slot_name: &str) -> Result<Slot, String> {
    let mut v: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let description = v["description"].as_str().map(str::to_string);
    let decl = v.get_mut(slot_name).and_then(|s| s.get_mut(NAMESPACE));
    let slot = match decl.map(Value::take).unwrap_or_default() {
        Value::Null => return Ok(Slot::Undeclared { description }),
        decl => parse(decl)?,
    };
    if slot_name != "extensions" {
        return Ok(slot);
    }
    Ok(match (slot, repository(&v)) {
        (Slot::Declared(mut d), Some(r)) if d.repository.is_none() => {
            d.repository = Some(r.into());
            Slot::Declared(d)
        }
        (slot, _) => slot,
    })
}

fn from_skill(text: &str) -> Result<Slot, String> {
    #[derive(Deserialize)]
    struct Front {
        description: Option<String>,
        #[serde(default)]
        metadata: Option<BTreeMap<String, Value>>,
    }
    let front = gray_matter::Matter::<gray_matter::engine::YAML>::new()
        .parse::<Front>(text)
        .map_err(|e| format!("frontmatter: {e}"))?
        .data
        .ok_or("no frontmatter")?;
    let prefix = format!("{NAMESPACE}.");
    let flat = front
        .metadata
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(k, v)| Some((k.strip_prefix(&prefix)?.to_string(), v)))
        .map(|(field, v)| match v {
            Value::String(s) => Ok((field, s)),
            _ => Err(format!("metadata {prefix}{field} is not a string")),
        })
        .collect::<Result<BTreeMap<_, _>, _>>()?;
    if flat.is_empty() {
        return Ok(Slot::Undeclared { description: front.description });
    }
    parse(unflatten(&flat))
}

/// `a.b` keys as a field of `a`, split at the first dot only; a list is
/// comma-separated. Keys of no field, `contract.` among them, are dropped,
/// as the object form ignores unknown fields.
fn unflatten(flat: &BTreeMap<String, String>) -> Value {
    let list =
        |s: &str| json!(s.split(',').map(str::trim).filter(|x| !x.is_empty()).collect::<Vec<_>>());
    let mut obj = json!({});
    for (field, value) in flat {
        let (head, k) = match field.split_once('.') {
            Some((_, "")) => continue,
            split => split.unwrap_or((field, "")),
        };
        let v = match (head, k) {
            ("contract", "") => value.parse::<u64>().map_or(json!(value), |n| json!(n)),
            ("requires" | "record" | "writes", "") => list(value),
            ("signals", k) if !k.is_empty() => list(value),
            ("config", k) if !k.is_empty() => {
                let mut key = key_of(value);
                if let Some(b) = flat.get(&format!("bind.{k}")) {
                    key["bind"] = json!(b);
                }
                key
            }
            ("state", k) if !k.is_empty() => json!(value),
            (
                "scope" | "job" | "rules" | "package" | "persona" | "repository" | "name"
                | "delete",
                "",
            ) => json!(value),
            _ => continue,
        };
        // Only the object fields take a dotted key, so `obj[head]` is never a scalar.
        match k.is_empty() {
            true => obj[head] = v,
            false => obj[head][k] = v,
        }
    }
    obj
}

/// `"[secret] [optional] about"`: leading bracketed markers, then the text.
fn key_of(value: &str) -> Value {
    let (mut secret, mut optional, mut rest) = (false, false, value.trim_start());
    loop {
        if let Some(r) = rest.strip_prefix("[secret]") {
            (secret, rest) = (true, r.trim_start());
        } else if let Some(r) = rest.strip_prefix("[optional]") {
            (optional, rest) = (true, r.trim_start());
        } else {
            break;
        }
    }
    json!({ "about": rest.trim_end(), "secret": secret, "optional": optional })
}

fn parse(decl: Value) -> Result<Slot, String> {
    if !decl.is_object() {
        return Err(format!("the {NAMESPACE} declaration is not an object"));
    }
    match &decl["contract"] {
        Value::Null => return Err(format!("the {NAMESPACE} declaration names no contract")),
        Value::Number(n) if n.as_u64() == Some(CONTRACT) => {}
        other => {
            let why = format!("follows contract {other}, which this ghost does not know");
            return Err(format!("the {NAMESPACE} declaration {why}"));
        }
    }
    let d: Declaration =
        serde_json::from_value(decl).map_err(|e| format!("the {NAMESPACE} declaration: {e}"))?;
    if let Some(state) = &d.state {
        if let Some(k) = state.keys().find(|k| !d.config.contains_key(*k)) {
            return Err(format!("state names {k:?}, which is not a config key"));
        }
    }
    Ok(Slot::Declared(Box::new(d)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn colliding_dotted_keys_read_without_a_panic_and_stay_flat() {
        let flat: BTreeMap<String, String> = [
            ("contract", "1"),
            ("contract.", "2"),
            ("writes", "a"),
            ("writes.", "b"),
            ("scope.x", "y"),
            ("scope", "turn"),
            ("job", "j"),
            ("state.permanent", "store"),
            ("state.permanent.x", "y"),
            ("signals.jobs", "a"),
            ("signals.jobs.b", "c"),
            ("config.store", "the store"),
            ("config.a.b", "x"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let v = unflatten(&flat);
        assert_eq!(
            (&v["contract"], &v["writes"]),
            (&json!(1), &json!(["a"])),
            "a trailing dot is dropped"
        );
        assert_eq!(v["state"]["permanent"], "store");
        assert_eq!(v["state"]["permanent.x"], "y");
        assert_eq!(v["signals"]["jobs"], json!(["a"]));
        assert!(v["config"]["a.b"].is_object(), "{v}");
    }

    fn write(dir: &TempDir, name: &str, text: &str) -> std::path::PathBuf {
        let p = dir.path().join(name);
        fs::write(&p, text).unwrap();
        p
    }

    fn declared(slot: Result<Slot, String>) -> Declaration {
        match slot {
            Ok(Slot::Declared(d)) => *d,
            other => panic!("{other:?}"),
        }
    }

    /// One declaration, written in each slot's own form, reads the same.
    fn full() -> Declaration {
        Declaration {
            contract: 1,
            name: None,
            scope: Scope::Session,
            job: "memory for the personal persona".into(),
            signals: Signals { jobs: vec!["recall".into(), "save".into()], ..Signals::default() },
            rules: Some("SKILL.md#rules".into()),
            package: Some("pensieve".into()),
            config: BTreeMap::from([
                (
                    "store".into(),
                    Key {
                        about: "the persona's store".into(),
                        bind: Some("arg:--store".into()),
                        ..Key::default()
                    },
                ),
                (
                    "token".into(),
                    Key { about: "a sync token".into(), secret: true, optional: true, bind: None },
                ),
            ]),
            state: Some(State { permanent: Some("store".into()) }),
            requires: vec!["git".into(), "python".into()],
            record: vec!["specs/*.md#handoff".into(), "docs/*.md#handoff".into()],
            persona: Some("personal".into()),
            writes: vec!["memory_create".into(), "memory_insert".into()],
            delete: Some("memory_delete".into()),
            repository: Some("https://example.org/me/kit".into()),
        }
    }

    #[test]
    fn a_skill_declares_in_flat_metadata_keys() {
        let dir = TempDir::new().unwrap();
        let p = write(
            &dir,
            "SKILL.md",
            "---\nname: s\ndescription: d\nmetadata:\n  other.key: kept out\n  ghost-in-shell.contract: \"1\"\n  ghost-in-shell.persona: personal\n  ghost-in-shell.repository: https://example.org/me/kit\n  ghost-in-shell.bind.store: arg:--store\n  ghost-in-shell.scope: session\n  ghost-in-shell.job: memory for the personal persona\n  ghost-in-shell.signals.jobs: recall, save\n  ghost-in-shell.rules: SKILL.md#rules\n  ghost-in-shell.package: pensieve\n  ghost-in-shell.config.store: the persona's store\n  ghost-in-shell.config.token: \"[secret] [optional] a sync token\"\n  ghost-in-shell.state.permanent: store\n  ghost-in-shell.requires: git, python\n  ghost-in-shell.record: specs/*.md#handoff, docs/*.md#handoff\n  ghost-in-shell.writes: memory_create, memory_insert\n  ghost-in-shell.delete: memory_delete\n  ghost-in-shell.future: ignored\n---\nbody\n",
        );
        assert_eq!(declared(read(Standard::Skill, &p)), full());
    }

    #[test]
    fn a_plugin_and_a_server_declare_in_their_manifest_slot() {
        let dir = TempDir::new().unwrap();
        let decl = serde_json::to_value(full()).unwrap();
        let plugin = write(
            &dir,
            "plugin.json",
            &json!({"name": "p", "extensions": {"ghost-in-shell": decl}}).to_string(),
        );
        let server = write(
            &dir,
            "server.json",
            &json!({"name": "s", "_meta": {"ghost-in-shell": decl, "other": 1}}).to_string(),
        );
        assert_eq!(declared(read(Standard::Plugin, &plugin)), full());
        assert_eq!(declared(read(Standard::Mcp, &server)), full());
    }

    #[test]
    fn a_plugins_standard_repository_stands_when_its_slot_names_none() {
        let dir = TempDir::new().unwrap();
        let mut decl = serde_json::to_value(full()).unwrap();
        decl.as_object_mut().unwrap().remove("repository");
        let plugin = write(
            &dir,
            "plugin.json",
            &json!({"name": "p", "repository": "https://example.org/p", "extensions": {"ghost-in-shell": decl}}).to_string(),
        );
        assert_eq!(
            declared(read(Standard::Plugin, &plugin)).repository.as_deref(),
            Some("https://example.org/p")
        );
        // A server's standard repository is its code's, not where its
        // declaration changes.
        let server = write(
            &dir,
            "server.json",
            &json!({"name": "s", "repository": {"url": "https://example.org/code"}, "_meta": {"ghost-in-shell": decl}}).to_string(),
        );
        assert_eq!(declared(read(Standard::Mcp, &server)).repository, None);
    }

    #[test]
    fn a_declaration_of_no_contract_or_another_is_refused() {
        let dir = TempDir::new().unwrap();
        for (file, contract, why) in [
            ("a.md", "", "names no contract"),
            ("b.md", "  ghost-in-shell.contract: \"2\"\n", "contract 2"),
            ("c.md", "  ghost-in-shell.contract: one\n", "contract \"one\""),
        ] {
            let text = format!("---\nname: s\nmetadata:\n{contract}  ghost-in-shell.scope: turn\n  ghost-in-shell.job: j\n---\n");
            let err = read(Standard::Skill, &write(&dir, file, &text)).unwrap_err();
            assert!(err.contains(why), "{file}: {err}");
        }
    }

    #[test]
    fn a_unit_without_a_declaration_is_undeclared_with_its_description() {
        let dir = TempDir::new().unwrap();
        let skill = write(&dir, "SKILL.md", "---\nname: s\ndescription: writes\n---\n");
        let plugin = write(&dir, "plugin.json", r#"{"name":"p","description":"tools"}"#);
        let undeclared = |d: &str| Ok(Slot::Undeclared { description: Some(d.into()) });
        assert_eq!(read(Standard::Skill, &skill), undeclared("writes"));
        assert_eq!(read(Standard::Plugin, &plugin), undeclared("tools"));
    }

    #[test]
    fn a_malformed_declaration_says_why() {
        let dir = TempDir::new().unwrap();
        let cases = [
            ("a.md", "---\nname: s\nmetadata:\n  ghost-in-shell.scope: 3\n---\n", "not a string"),
            ("b.md", "---\nname: s\nmetadata:\n  ghost-in-shell.contract: \"1\"\n  ghost-in-shell.scope: always\n  ghost-in-shell.job: j\n---\n", "declaration"),
            ("c.md", "---\nname: s\nmetadata:\n  ghost-in-shell.contract: \"1\"\n  ghost-in-shell.job: j\n---\n", "scope"),
            ("d.md", "---\nname: s\nmetadata:\n  ghost-in-shell.contract: \"1\"\n  ghost-in-shell.scope: turn\n  ghost-in-shell.job: j\n  ghost-in-shell.state.permanent: nowhere\n---\n", "not a config key"),
        ];
        for (file, text, why) in cases {
            let err = read(Standard::Skill, &write(&dir, file, text)).unwrap_err();
            assert!(err.contains(why), "{file}: {err}");
        }
        let p = write(&dir, "p.json", r#"{"extensions":{"ghost-in-shell":"turn"}}"#);
        assert!(read(Standard::Plugin, &p).unwrap_err().contains("not an object"));
        let p = write(&dir, "q.json", "not json");
        assert!(read(Standard::Mcp, &p).unwrap_err().contains("not JSON"));
    }

    #[test]
    fn a_rules_pointer_names_one_section_of_a_file_beside_the_unit() {
        let dir = TempDir::new().unwrap();
        let unit = write(
            &dir,
            "SKILL.md",
            "# s\n\n## Output rule 0 — announce, always\n\nfirst\n\n````\n```\n## not a heading\n````\n\n### inner\n\nkept\n\n  ## Next ##\n\nlater\n",
        );
        assert_eq!(
            markdown::slug("Output rule 0 — announce, always"),
            "output-rule-0--announce-always"
        );
        assert_eq!(
            rules(&unit, "SKILL.md#output-rule-0--announce-always").unwrap(),
            "## Output rule 0 — announce, always\n\nfirst\n\n````\n```\n## not a heading\n````\n\n### inner\n\nkept"
        );
        assert_eq!(rules(&unit, "SKILL.md#next").unwrap(), "  ## Next ##\n\nlater");
        assert_eq!(rules(&unit, "SKILL.md#inner").unwrap(), "### inner\n\nkept");
        for (pointer, why) in [
            ("SKILL.md#not-a-heading", "no heading"),
            ("SKILL.md#nowhere", "no heading"),
            ("gone.md#next", "cannot read"),
            ("../SKILL.md#next", "unit's dir"),
            ("/etc/passwd#x", "unit's dir"),
            ("SKILL.md", "<file>#<anchor>"),
            ("#next", "<file>#<anchor>"),
        ] {
            let err = rules(&unit, pointer).unwrap_err();
            assert!(err.contains(why), "{pointer}: {err}");
        }
    }

    #[test]
    fn an_unreadable_or_relative_unit_says_why() {
        let dir = TempDir::new().unwrap();
        let gone = dir.path().join("gone.md");
        assert!(read(Standard::Skill, &gone).unwrap_err().contains("cannot read"));
        assert!(read(Standard::Skill, dir.path()).unwrap_err().contains("not a regular file"));
        let big = write(&dir, "big.json", &" ".repeat(MAX_MANIFEST as usize + 1));
        assert!(read(Standard::Plugin, &big).unwrap_err().contains("larger than"));
        let relative = Path::new("SKILL.md");
        assert!(read(Standard::Skill, relative).unwrap_err().contains("not an absolute path"));
    }
}
