//! The ghost: every part's persona and bring-ins fused into one model, built
//! on every call and never stored. See the initiative spec `harness-core`,
//! "What forms the ghost".

use crate::contract::Standard;
use crate::contract::{Declaration, Slot};
use crate::installed::Installed;
use crate::parts::{self, Part};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Persona {
    pub part: String,
    pub persona: Option<String>,
    /// Without it, the persona is not known and none of the part's units is
    /// read for a declaration.
    pub declared: bool,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "lowercase", tag = "is")]
pub enum Declared {
    Declared(Box<Declaration>),
    /// No declaration: the standard's own description stands in for `job`.
    Undeclared {
        description: Option<String>,
    },
    /// Nothing else is known.
    Unreadable {
        why: String,
    },
}

impl From<Result<Slot, String>> for Declared {
    fn from(s: Result<Slot, String>) -> Declared {
        match s {
            Ok(Slot::Declared(d)) => Declared::Declared(d),
            Ok(Slot::Undeclared { description }) => Declared::Undeclared { description },
            Err(why) => Declared::Unreadable { why },
        }
    }
}

#[derive(Serialize, Clone, PartialEq, Eq, Debug)]
pub struct Manifest {
    pub standard: Standard,
    pub path: PathBuf,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Source {
    pub repository: String,
    /// A plugin's content-hash `version`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<String>,
    /// `YYYY-MM-DD`, when the shell says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase", tag = "kind")]
pub enum Tenure {
    #[default]
    Own,
    Borrowed {
        from: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        since: Option<String>,
    },
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct BringIn {
    pub part: String,
    pub persona: Option<String>,
    pub name: String,
    /// An overlay's for a borrowed unit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<Manifest>,
    /// Where a change to it is proposed. Only an own bring-in says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    pub tenure: Tenure,
    /// A secret's value is `env:<NAME>`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, String>,
    pub declared: Declared,
}

impl BringIn {
    pub fn declaration(&self) -> Option<&Declaration> {
        match &self.declared {
            Declared::Declared(d) => Some(d.as_ref()),
            _ => None,
        }
    }

    /// Its declared job, else its standard's description.
    pub fn job(&self) -> Option<&str> {
        match &self.declared {
            Declared::Declared(d) => Some(&d.job),
            Declared::Undeclared { description } => description.as_deref(),
            Declared::Unreadable { .. } => None,
        }
    }

    /// `<part>/<name>`, unique in a ghost.
    pub fn id(&self) -> String {
        format!("{}/{}", self.part, self.name)
    }

    pub fn value(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    pub fn lender(&self) -> Option<&str> {
        match &self.tenure {
            Tenure::Borrowed { from, .. } => Some(from),
            Tenure::Own => None,
        }
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Default)]
pub struct Ghost {
    pub personas: Vec<Persona>,
    /// In part order, then each part's in name order.
    pub bring_ins: Vec<BringIn>,
    /// Bring-in names more than one part brings in.
    pub clashes: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_understood: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub disabled: Vec<String>,
    /// The source of the shell's adapter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub harness: Option<Source>,
}

impl Ghost {
    pub fn from(installed: &dyn Installed, here: Option<&Path>) -> anyhow::Result<Ghost> {
        let listing = installed.read(here)?;
        let ghost = Ghost::of(parts::of(&listing.units, installed));
        let harness = installed.adapter().and_then(|name| {
            let adapter = ghost.bring_ins.iter().find(|b| b.name == name)?;
            adapter.source.clone()
        });
        Ok(Ghost {
            disabled: parts::disabled(&listing.units),
            not_understood: listing.not_understood,
            harness,
            ..ghost
        })
    }

    fn of(parts: Vec<Part>) -> Ghost {
        let personas = parts
            .iter()
            .map(|p| Persona {
                part: p.part.clone(),
                persona: p.persona.clone(),
                declared: p.declared,
            })
            .collect();
        let bring_ins: Vec<BringIn> = parts.into_iter().flat_map(|p| p.bring_ins).collect();
        let mut seen: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for b in &bring_ins {
            seen.entry(&b.name).or_default().insert(&b.part);
        }
        let clashes = seen
            .into_iter()
            .filter(|(_, parts)| parts.len() > 1)
            .map(|(n, _)| n.to_string())
            .collect();
        Ghost {
            personas,
            bring_ins,
            clashes,
            not_understood: vec![],
            disabled: vec![],
            harness: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installed::{Kind, Unit};
    use crate::testing::{bound, Fixture};
    use serde_json::json;
    use std::fs;
    use tempfile::TempDir;

    fn memory(persona: &str) -> serde_json::Value {
        json!({"contract": 1, "scope": "session", "job": format!("{persona} memory"), "persona": persona,
            "config": {"store": {"about": "s"}}, "state": {"permanent": "store"}})
    }

    fn skill(dir: &Path, name: &str, meta: &str) -> std::path::PathBuf {
        let p = dir.join(format!("{name}.md"));
        fs::write(
            &p,
            format!("---\nname: {name}\ndescription: about {name}\nmetadata:\n  ghost-in-shell.contract: \"1\"\n{meta}---\n"),
        )
        .unwrap();
        p
    }

    #[test]
    fn two_parts_keep_their_personas_and_bring_ins_apart() {
        let dir = TempDir::new().unwrap();
        let f = Fixture::new(dir.path());
        f.server("home", "home-memory", memory("personal"));
        let notes = skill(
            dir.path(),
            "notes",
            "  ghost-in-shell.scope: turn\n  ghost-in-shell.job: capture notes\n",
        );
        f.skill("home", "notes", &notes);
        f.server("job", "job-memory", memory("work"));
        f.borrowed("vendor", "triage", None);
        let g = Ghost::from(&f, None).unwrap();
        let personas: Vec<_> =
            g.personas.iter().map(|p| (p.part.as_str(), p.persona.as_deref())).collect();
        assert_eq!(personas, [("home", Some("personal")), ("job", Some("work")), ("vendor", None)]);
        let notes = g.bring_ins.iter().find(|b| b.name == "notes").unwrap();
        assert_eq!(
            (notes.persona.as_deref(), notes.job()),
            (Some("personal"), Some("capture notes"))
        );
        let triage = g.bring_ins.iter().find(|b| b.name == "triage").unwrap();
        assert_eq!(triage.declared, Declared::Undeclared { description: None });
        assert_eq!(triage.lender(), Some("vendor"));
        assert!(g.clashes.is_empty());
    }

    #[test]
    fn the_same_bring_in_from_two_parts_is_kept_twice_and_a_clash() {
        let dir = TempDir::new().unwrap();
        let f = Fixture::new(dir.path());
        f.server("a", "mem", memory("personal"));
        let decl = json!({"contract": 1, "scope": "turn", "job": "j"});
        f.plugin_bring_in("a", "kit", decl.clone());
        f.plugin_bring_in("b", "kit", decl.clone());
        f.plugin_bring_in("b", "other", decl);
        let g = Ghost::from(&f, None).unwrap();
        assert_eq!(g.bring_ins.iter().filter(|b| b.name == "kit").count(), 2);
        assert_eq!(g.clashes, ["kit"]);
    }

    #[test]
    fn a_secret_held_as_a_value_makes_that_bring_in_unreadable_and_is_never_echoed() {
        let dir = TempDir::new().unwrap();
        let f = Fixture::new(dir.path());
        let decl = json!({"contract": 1, "scope": "session", "job": "j",
            "config": {"token": {"about": "t", "secret": true}}});
        f.server("a", "leaky", bound(decl.clone(), json!({"token": "hunter2"})));
        f.server("a", "fine", bound(decl, json!({"token": "env:TOKEN"})));
        let g = Ghost::from(&f, None).unwrap();
        let get = |n: &str| g.bring_ins.iter().find(|b| b.name == n).unwrap();
        match &get("leaky").declared {
            Declared::Unreadable { why } => {
                assert!(why.contains("env:<NAME>") && !why.contains("hunter2"), "{why}")
            }
            other => panic!("{other:?}"),
        }
        assert!(get("fine").declaration().is_some());
        assert!(!serde_json::to_string(&g).unwrap().contains("hunter2"));
    }

    #[test]
    fn an_unreadable_unit_is_kept_with_why() {
        let mut loose = Unit::new(Kind::Skill, "loose");
        loose.manifest = Some("/nowhere/loose/SKILL.md".into());
        let g = Ghost::from(&vec![loose], None).unwrap();
        assert!(
            matches!(&g.bring_ins[0].declared, Declared::Unreadable { why } if why.contains("cannot read")),
            "{:?}",
            g.bring_ins
        );
    }

    #[test]
    fn a_unit_of_an_unknown_contract_is_refused_and_named() {
        let dir = TempDir::new().unwrap();
        let d = dir.path().join("garden");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("SKILL.md"), "---\nname: garden\ndescription: d\nmetadata:\n  ghost-in-shell.contract: \"2\"\n  ghost-in-shell.scope: turn\n  ghost-in-shell.job: j\n---\n").unwrap();
        let mut u = Unit::new(Kind::Skill, "garden");
        u.manifest = Some(d.join("SKILL.md"));
        let g = Ghost::from(&vec![u], None).unwrap();
        match &g.bring_ins[0].declared {
            Declared::Unreadable { why } => assert!(why.contains("contract 2"), "{why}"),
            other => panic!("an unknown contract is refused and named: {other:?}"),
        }
    }
}
