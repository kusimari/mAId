//! Parts: each repo's persona and bring-ins, found in what the shell has
//! installed. See the initiative spec `harness-core`, "What the ghost reads"
//! and "The bring-in contract".

use crate::binding;
use crate::contract::{self, Slot, Standard};
use crate::ghost::{BringIn, Declared};
use crate::installed::{Installed, Kind, Origin, Registration, Unit};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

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

#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub part: String,
    pub persona: Option<String>,
    /// Without a declaring unit, the persona is not known and nothing of
    /// the part is read for a declaration.
    pub declared: bool,
    pub bring_ins: Vec<BringIn>,
}

/// For units installed with no declaration and no marketplace.
pub const LOCAL: &str = "local";

/// Parts that declare come first, each group in name order.
pub fn of(units: &[Unit], installed: &dyn Installed) -> Vec<Part> {
    let units: Vec<&Unit> = units.iter().filter(|u| u.enabled).collect();
    let shipped = Shipped::by(&units);
    let found = units.iter().flat_map(|u| bring_ins_of(u, &shipped));
    group(found, installed)
}

/// Before it is bound and grouped.
struct Found {
    bring_in: BringIn,
    /// A unit whose own manifest declares, readable or not, is its author's,
    /// not the plugin's it sits in.
    claims: bool,
    registration: Option<Registration>,
}

/// What plugins ship for units outside them: `servers/<name>/server.json`
/// and `overlays/<name>/<manifest>`, each with the plugin's source.
struct Shipped {
    servers: BTreeMap<String, (PathBuf, Option<Source>)>,
    overlays: BTreeMap<String, (Manifest, Option<Source>)>,
}

impl Shipped {
    fn by(units: &[&Unit]) -> Shipped {
        let (mut servers, mut overlays) = (BTreeMap::new(), BTreeMap::new());
        for u in units.iter().filter(|u| u.kind == Kind::Plugin) {
            let Some(dir) = &u.dir else { continue };
            let source = source_of(u);
            for (name, sub) in subdirs(&dir.join("servers")) {
                let file = sub.join("server.json");
                if file.is_file() {
                    servers.entry(name).or_insert((file, source.clone()));
                }
            }
            for (name, sub) in subdirs(&dir.join("overlays")) {
                let manifest = [
                    ("plugin.json", Standard::Plugin),
                    ("SKILL.md", Standard::Skill),
                    ("server.json", Standard::Mcp),
                ]
                .into_iter()
                .map(|(f, standard)| Manifest {
                    standard,
                    path: sub.join(f),
                })
                .find(|m| m.path.is_file());
                if let Some(m) = manifest {
                    overlays.entry(name).or_insert((m, source.clone()));
                }
            }
        }
        Shipped { servers, overlays }
    }
}

fn subdirs(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(n, p)| !n.starts_with('.') && p.is_dir())
        .collect();
    out.sort();
    out
}

/// A plugin's `version` is stamped when it is built, so it names the build
/// installed.
fn source_of(plugin: &Unit) -> Option<Source> {
    let text = contract::read_small(plugin.manifest.as_deref()?).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    Some(Source {
        repository: contract::repository(&v)?.to_string(),
        rev: v["version"].as_str().map(str::to_string),
        installed: plugin.from.as_ref().and_then(|o| o.since.clone()),
    })
}

fn standard_of(kind: Kind) -> Standard {
    match kind {
        Kind::Skill | Kind::Agent => Standard::Skill,
        Kind::Mcp => Standard::Mcp,
        Kind::Plugin => Standard::Plugin,
    }
}

/// A plugin brings in each skill of it that declares itself, and itself
/// when it declares or is overlaid. A plugin that declares nothing and ships
/// nothing is one borrowed unit.
fn bring_ins_of(u: &Unit, shipped: &Shipped) -> Vec<Found> {
    let own = |standard: Standard, m: &Path| Manifest {
        standard,
        path: m.to_path_buf(),
    };
    if u.kind != Kind::Plugin {
        let manifest = match (u.kind, &u.manifest) {
            (Kind::Mcp, _) => shipped
                .servers
                .get(&u.name)
                .map(|(p, s)| (own(Standard::Mcp, p), s.clone())),
            (_, Some(m)) => Some((own(standard_of(u.kind), m), None)),
            (_, None) => None,
        };
        return vec![one(u, &u.name, manifest, None, shipped)];
    }
    let source = source_of(u);
    let mut out: Vec<Found> = u
        .contents
        .iter()
        .filter_map(|s| {
            let m = own(Standard::Skill, s.manifest.as_ref()?);
            let found = one(
                s,
                &s.name,
                Some((m, source.clone())),
                u.from.as_ref(),
                shipped,
            );
            found.claims.then_some(found)
        })
        .collect();
    let name = u.name.split('@').next().unwrap_or(&u.name);
    let manifest = u
        .manifest
        .as_deref()
        .map(|m| (own(Standard::Plugin, m), None));
    let me = one(u, name, manifest, None, shipped);
    let ships = u.dir.as_deref().is_some_and(|d| {
        !subdirs(&d.join("servers")).is_empty() || !subdirs(&d.join("overlays")).is_empty()
    });
    if me.claims || shipped.overlays.contains_key(name) || (out.is_empty() && !ships) {
        out.push(me);
    }
    out
}

/// Declared by its author it is own, in the part its repository names;
/// declared by an overlay or not at all, it is borrowed. `manifest` comes
/// with the source of the plugin the unit sits in.
fn one(
    u: &Unit,
    name: &str,
    manifest: Option<(Manifest, Option<Source>)>,
    origin_of_plugin: Option<&Origin>,
    shipped: &Shipped,
) -> Found {
    let origin = u.from.as_ref().or(origin_of_plugin);
    let (manifest, inherit) = manifest.unzip();
    let inherit = inherit.flatten();
    let slot = manifest
        .as_ref()
        .map(|m| contract::read(m.standard, &m.path));
    let found = |bring_in, claims| Found {
        bring_in,
        claims,
        registration: u.registration.clone(),
    };
    let borrowed = |part: String, unit: Option<Manifest>, declared: Declared| BringIn {
        part,
        persona: None,
        name: name.into(),
        unit,
        source: None,
        tenure: Tenure::Borrowed {
            from: origin.map_or(LOCAL.into(), |o| o.marketplace.clone()),
            since: origin.and_then(|o| o.since.clone()),
        },
        values: BTreeMap::new(),
        declared,
    };
    let part_of = |s: Option<&Source>| s.map_or(LOCAL.into(), |s| part_name(&s.repository));
    match slot {
        Some(Ok(Slot::Declared(d))) => {
            let since = origin.and_then(|o| o.since.clone());
            let source = match (&d.repository, inherit) {
                (Some(r), _) => Some(Source {
                    repository: r.clone(),
                    rev: None,
                    installed: since,
                }),
                (None, Some(s)) => Some(Source {
                    installed: s.installed.or(since),
                    ..s
                }),
                (None, None) => None,
            };
            let bring_in = BringIn {
                part: part_of(source.as_ref()),
                persona: None,
                name: d.name.clone().unwrap_or_else(|| name.into()),
                unit: manifest,
                source,
                tenure: Tenure::Own,
                values: BTreeMap::new(),
                declared: Declared::Declared(d),
            };
            found(bring_in, true)
        }
        // Unreadable: a unit that tried to declare is kept with its
        // manifest, so the ghost says why; one that did not is the shell's.
        Some(Err(why)) if names_the_contract(manifest.as_ref()) => found(
            borrowed(
                part_of(inherit.as_ref()),
                manifest,
                Declared::Unreadable { why },
            ),
            true,
        ),
        slot => {
            let bring_in = match shipped.overlays.get(name) {
                Some((overlay, source)) => borrowed(
                    part_of(source.as_ref()),
                    Some(overlay.clone()),
                    contract::read(overlay.standard, &overlay.path).into(),
                ),
                None => borrowed(
                    origin.map_or(LOCAL.into(), |o| o.marketplace.clone()),
                    manifest,
                    slot.unwrap_or(Ok(Slot::Undeclared { description: None }))
                        .into(),
                ),
            };
            found(bring_in, false)
        }
    }
}

fn names_the_contract(m: Option<&Manifest>) -> bool {
    let n = contract::NAMESPACE;
    m.and_then(|m| contract::read_small(&m.path).ok())
        .is_some_and(|t| t.contains(&format!("{n}.")) || t.contains(&format!("\"{n}\"")))
}

/// A plugin with no repository is no part's, and is not named.
pub fn disabled(units: &[Unit]) -> Vec<String> {
    units
        .iter()
        .filter(|u| u.kind == Kind::Plugin && !u.enabled)
        .filter_map(|u| {
            let text = contract::read_small(u.manifest.as_ref()?).ok()?;
            let v: Value = serde_json::from_str(&text).ok()?;
            let repo = contract::repository(&v)
                .or_else(|| v["extensions"][contract::NAMESPACE]["repository"].as_str())?;
            Some(format!(
                "{}'s plugin is disabled; its skills are off",
                part_name(repo)
            ))
        })
        .collect()
}

pub fn part_name(repository: &str) -> String {
    let path = repository.trim_end_matches('/');
    let last = path.rsplit(['/', ':']).next().unwrap_or(path);
    last.strip_suffix(".git").unwrap_or(last).to_string()
}

/// Shown in place of a secret held as a value.
pub const HIDDEN: &str = "(secret, not shown)";

/// A part's persona is the one its memory declares.
fn group(found: impl Iterator<Item = Found>, installed: &dyn Installed) -> Vec<Part> {
    let mut parts: BTreeMap<String, Part> = BTreeMap::new();
    for Found {
        mut bring_in,
        claims,
        registration,
    } in found
    {
        let part = parts.entry(bring_in.part.clone()).or_insert_with(|| Part {
            part: bring_in.part.clone(),
            persona: None,
            declared: false,
            bring_ins: vec![],
        });
        // A unit that declares, even unreadably, says the part is there.
        part.declared |= claims || bring_in.declaration().is_some();
        if let Some(d) = bring_in.declaration() {
            if part.persona.is_none() && bring_in.is_memory() {
                part.persona = d.persona.clone();
            }
            bring_in.values = binding::values(d, registration.as_ref(), installed);
            hide_secrets(&mut bring_in);
        }
        if !part.bring_ins.iter().any(|b| b.name == bring_in.name) {
            part.bring_ins.push(bring_in);
        }
    }
    let mut parts: Vec<Part> = parts
        .into_values()
        .map(|mut p| {
            p.bring_ins.sort_by(|a, b| a.name.cmp(&b.name));
            for b in &mut p.bring_ins {
                b.persona = p.persona.clone();
            }
            p
        })
        .collect();
    parts.sort_by_key(|p| !p.declared);
    parts
}

/// A secret's value only names where it lives (`env:<NAME>`). A secret held
/// as written makes the bring-in unreadable, and the value is never kept.
fn hide_secrets(b: &mut BringIn) {
    let Declared::Declared(d) = &b.declared else {
        return;
    };
    let mut literal = None;
    for (key, _) in d.config.iter().filter(|(_, k)| k.secret) {
        if let Some(v) = b.values.get_mut(key).filter(|v| !v.starts_with("env:")) {
            *v = HIDDEN.into();
            literal.get_or_insert_with(|| key.clone());
        }
    }
    if let Some(key) = literal {
        b.declared = Declared::Unreadable {
            why: format!("config {key} is secret, so its value must be env:<NAME>"),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installed::Registration;
    use serde_json::json;
    use tempfile::TempDir;

    fn skill(dir: &Path, name: &str, meta: &str) -> PathBuf {
        let d = dir.join(name);
        fs::create_dir_all(&d).unwrap();
        let p = d.join("SKILL.md");
        fs::write(
            &p,
            format!("---\nname: {name}\ndescription: about {name}\nmetadata:\n{meta}---\n"),
        )
        .unwrap();
        p
    }

    const TURN: &str =
        "  ghost-in-shell.contract: \"1\"\n  ghost-in-shell.scope: turn\n  ghost-in-shell.job: j\n";

    fn json_file(p: &Path, v: Value) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, v.to_string()).unwrap();
    }

    /// A plugin dir with a manifest naming `repo`, these skills, a memory
    /// server's declaration and an overlay for `docs`.
    fn plugin(dir: &Path, repo: &str) -> Unit {
        let at = dir.join("plugin");
        json_file(
            &at.join(".claude-plugin/plugin.json"),
            json!({"name": "kit", "repository": repo}),
        );
        let s = skill(&at.join("skills"), "notes", TURN);
        skill(&at.join("skills"), "plain", "");
        json_file(
            &at.join("servers/mem/server.json"),
            json!({"name": "mem", "_meta": {"ghost-in-shell": {"contract": 1, "scope": "session",
                "job": "memory", "persona": "personal",
                "config": {"store": {"about": "s", "bind": "arg:--store"}, "serve": {"about": "c", "bind": "command"}},
                "state": {"permanent": "store"}}}}),
        );
        json_file(
            &at.join("overlays/docs/plugin.json"),
            json!({"name": "docs", "extensions": {"ghost-in-shell": {"contract": 1, "scope": "turn", "job": "docs"}}}),
        );
        let mut p = Unit::new(Kind::Plugin, "kit@home");
        p.dir = Some(at.clone());
        p.manifest = Some(at.join(".claude-plugin/plugin.json"));
        let mut notes = Unit::new(Kind::Skill, "notes");
        notes.manifest = Some(s);
        let mut plain = Unit::new(Kind::Skill, "plain");
        plain.manifest = Some(at.join("skills/plain/SKILL.md"));
        p.contents = vec![notes, plain];
        p
    }

    fn vendor() -> Unit {
        let mut docs = Unit::new(Kind::Plugin, "docs@vendor");
        docs.from = Some(Origin {
            marketplace: "vendor".into(),
            repo: Some("https://example.org/vendor.git".into()),
            rev: Some("v1".into()),
            since: Some("2026-10-31".into()),
        });
        docs.contents = vec![Unit::new(Kind::Skill, "pdf")];
        docs
    }

    fn memory() -> Unit {
        let mut m = Unit::new(Kind::Mcp, "mem");
        m.registration = Some(Registration {
            command: "/bin/pensieve".into(),
            args: vec!["--store".into(), "/s".into()],
            env: BTreeMap::new(),
        });
        m
    }

    fn of_units(units: Vec<Unit>) -> Vec<Part> {
        of(&units, &units)
    }

    fn names(p: &Part) -> Vec<&str> {
        p.bring_ins.iter().map(|b| b.name.as_str()).collect()
    }

    fn get<'a>(p: &'a Part, name: &str) -> &'a BringIn {
        p.bring_ins.iter().find(|b| b.name == name).unwrap()
    }

    #[test]
    fn a_plugins_declared_skills_and_its_shipped_server_make_its_repos_part_with_the_memorys_persona(
    ) {
        let dir = TempDir::new().unwrap();
        let units = vec![
            plugin(dir.path(), "https://example.org/me/kit.git"),
            memory(),
        ];
        let parts = of_units(units.clone());
        assert_eq!(parts.len(), 1);
        let p = &parts[0];
        assert_eq!(
            (p.part.as_str(), p.persona.as_deref()),
            ("kit", Some("personal"))
        );
        assert_eq!(
            names(p),
            ["mem", "notes"],
            "an undeclared skill inside a plugin is the plugin's"
        );
        let notes = get(p, "notes");
        assert_eq!(notes.tenure, Tenure::Own);
        assert_eq!(
            notes.source.as_ref().unwrap().repository,
            "https://example.org/me/kit.git"
        );
        let mem = get(p, "mem");
        assert_eq!(mem.persona.as_deref(), Some("personal"));
        assert_eq!(mem.values["store"], "/s");
        assert_eq!(mem.values["serve"], r#"["/bin/pensieve","--store","/s"]"#);
    }

    #[test]
    fn an_overlaid_vendor_plugin_is_borrowed_from_its_marketplace_in_the_overlays_part() {
        let dir = TempDir::new().unwrap();
        let units = vec![plugin(dir.path(), "https://example.org/me/kit"), vendor()];
        let parts = of_units(units.clone());
        let docs = get(&parts[0], "docs");
        assert_eq!(
            docs.tenure,
            Tenure::Borrowed {
                from: "vendor".into(),
                since: Some("2026-10-31".into())
            }
        );
        assert_eq!(
            docs.unit.as_ref().unwrap().path,
            dir.path().join("plugin/overlays/docs/plugin.json")
        );
        assert_eq!(docs.source, None, "a borrowed unit is never proposed on");
        assert_eq!(docs.job(), Some("docs"));
        assert!(!names(&parts[0]).contains(&"pdf"));
    }

    #[test]
    fn a_unit_installed_by_hand_joins_its_own_part_when_it_declares_itself() {
        let dir = TempDir::new().unwrap();
        let mut hand = Unit::new(Kind::Skill, "garden");
        hand.manifest = Some(skill(
            dir.path(),
            "garden",
            &format!("{TURN}  ghost-in-shell.repository: https://example.org/me/garden\n"),
        ));
        let mut loose = Unit::new(Kind::Skill, "loose");
        loose.manifest = Some(skill(dir.path(), "loose", ""));
        let parts = of_units(vec![hand, loose]);
        let got: Vec<(&str, Vec<&str>, bool)> = parts
            .iter()
            .map(|p| (p.part.as_str(), names(p), p.declared))
            .collect();
        assert_eq!(
            got,
            [
                ("garden", vec!["garden"], true),
                ("local", vec!["loose"], false)
            ]
        );
        assert_eq!(get(&parts[0], "garden").tenure, Tenure::Own);
        assert!(matches!(
            get(&parts[1], "loose").tenure,
            Tenure::Borrowed { .. }
        ));
    }

    #[test]
    fn only_a_memory_says_whose_the_part_is_and_an_unreadable_part_still_shows() {
        let dir = TempDir::new().unwrap();
        let mut early = Unit::new(Kind::Skill, "aaa");
        early.manifest = Some(skill(
            dir.path(),
            "aaa",
            &format!("{TURN}  ghost-in-shell.persona: someone\n  ghost-in-shell.repository: https://example.org/me/kit\n"),
        ));
        let units = vec![
            early,
            plugin(dir.path(), "https://example.org/me/kit"),
            memory(),
        ];
        let parts = of_units(units.clone());
        assert_eq!(parts[0].persona.as_deref(), Some("personal"));
        let mut next = Unit::new(Kind::Skill, "next");
        next.manifest = Some(skill(
            dir.path(),
            "next",
            "  ghost-in-shell.contract: \"2\"\n  ghost-in-shell.scope: turn\n  ghost-in-shell.job: j\n",
        ));
        let parts = of_units(vec![next]);
        assert!(
            parts[0].declared,
            "a part whose only declaration is unreadable is still reported"
        );
    }

    #[test]
    fn a_disabled_unit_and_its_plugins_declarations_are_not_read() {
        let dir = TempDir::new().unwrap();
        let mut p = plugin(dir.path(), "https://example.org/me/kit");
        p.enabled = false;
        let parts = of_units(vec![p, memory()]);
        assert_eq!(parts[0].part, LOCAL);
        assert_eq!(names(&parts[0]), ["mem"]);
        assert!(get(&parts[0], "mem").unit.is_none());
    }

    #[test]
    fn a_plugin_names_its_own_bring_in_by_its_declaration() {
        let dir = TempDir::new().unwrap();
        let at = dir.path().join("p");
        json_file(
            &at.join(".claude-plugin/plugin.json"),
            json!({"name": "maid", "repository": "https://example.org/me/maid",
                "extensions": {"ghost-in-shell": {"contract": 1, "name": "claude-adapter", "scope": "session", "job": "adapter"}}}),
        );
        let mut u = Unit::new(Kind::Plugin, "maid@maid");
        u.dir = Some(at.clone());
        u.manifest = Some(at.join(".claude-plugin/plugin.json"));
        let parts = of_units(vec![u]);
        assert_eq!(names(&parts[0]), ["claude-adapter"]);
    }

    #[test]
    fn a_plugin_with_nothing_declared_is_one_borrowed_unit() {
        let parts = of_units(vec![vendor()]);
        assert_eq!(
            (parts[0].part.as_str(), names(&parts[0])),
            ("vendor", vec!["docs"])
        );
        assert!(!parts[0].declared);
    }

    #[test]
    fn a_part_is_named_by_its_repositorys_last_segment() {
        for (repo, name) in [
            ("https://github.com/me/mAId", "mAId"),
            ("https://example.org/x/kit.git/", "kit"),
            ("github.com:me/notes.git", "notes"),
        ] {
            assert_eq!(part_name(repo), name);
        }
    }

    #[test]
    fn a_parts_plugin_turned_off_is_said_and_its_skills_join_nothing() {
        let dir = TempDir::new().unwrap();
        let mut p = plugin(dir.path(), "https://example.org/me/mAId");
        p.enabled = false;
        let units = vec![p.clone()];
        assert_eq!(
            disabled(&units),
            ["mAId's plugin is disabled; its skills are off"]
        );
        assert!(of_units(units.clone()).is_empty());
        p.enabled = true;
        assert!(disabled(&[p]).is_empty());
    }
}
