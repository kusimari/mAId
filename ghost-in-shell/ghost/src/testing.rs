//! Installed units for tests, in the shape a part ships them. The units list
//! is kept on disk, so a shell built on it sees each unit added later.

use crate::installed::{Installed, Kind, Listing, Origin, Unit};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub fn repository(part: &str) -> String {
    format!("https://example.org/me/{part}")
}

/// Each value bound as written (`value:<v>`).
pub fn bound(mut decl: Value, values: Value) -> Value {
    for (k, v) in values.as_object().into_iter().flatten() {
        let v = v.as_str().map_or_else(|| v.to_string(), str::to_string);
        let key = &mut decl["config"][k];
        if key.is_null() {
            *key = json!({ "about": k });
        }
        key["bind"] = json!(format!("value:{v}"));
    }
    decl
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[derive(Clone, Debug)]
pub struct Fixture {
    root: PathBuf,
}

impl Fixture {
    pub fn new(dir: &Path) -> Fixture {
        Fixture {
            root: dir.join("units"),
        }
    }

    fn list(&self) -> PathBuf {
        self.root.join("units.json")
    }

    pub fn units(&self) -> Vec<Unit> {
        fs::read_to_string(self.list())
            .map(|t| serde_json::from_str(&t).unwrap())
            .unwrap_or_default()
    }

    fn change(&self, f: impl FnOnce(&mut Vec<Unit>)) {
        let mut units = self.units();
        f(&mut units);
        write(&self.list(), &serde_json::to_string(&units).unwrap());
    }

    pub fn dir(&self, part: &str) -> PathBuf {
        self.root.join(part)
    }

    /// Made on first use.
    fn plugin(&self, part: &str, f: impl FnOnce(&mut Unit)) {
        let name = format!("{part}@{part}");
        let dir = self.dir(part);
        let manifest = dir.join(".claude-plugin/plugin.json");
        if !manifest.exists() {
            write(
                &manifest,
                &json!({"name": part, "repository": repository(part)}).to_string(),
            );
        }
        self.change(|units| {
            let i = match units.iter().position(|u| u.name == name) {
                Some(i) => i,
                None => {
                    let mut u = Unit::new(Kind::Plugin, name);
                    u.dir = Some(dir);
                    u.manifest = Some(manifest);
                    units.push(u);
                    units.len() - 1
                }
            };
            f(&mut units[i]);
        });
    }

    /// Declared in the `server.json` the part's plugin ships. Answers that
    /// manifest.
    pub fn server(&self, part: &str, name: &str, decl: Value) -> PathBuf {
        self.plugin(part, |_| {});
        let manifest = self.dir(part).join(format!("servers/{name}/server.json"));
        write(
            &manifest,
            &json!({"name": name, "_meta": {crate::NAME: decl}}).to_string(),
        );
        self.change(|units| {
            if !units.iter().any(|u| u.kind == Kind::Mcp && u.name == name) {
                units.push(Unit::new(Kind::Mcp, name));
            }
        });
        manifest
    }

    pub fn skill(&self, part: &str, name: &str, manifest: &Path) {
        let mut skill = Unit::new(Kind::Skill, name);
        skill.manifest = Some(manifest.to_path_buf());
        self.plugin(part, |p| {
            p.contents.retain(|s| s.name != name);
            p.contents.push(skill);
        });
    }

    /// `metadata` is frontmatter lines. Answers the `SKILL.md` written.
    pub fn skill_with(&self, part: &str, name: &str, metadata: &str) -> PathBuf {
        let manifest = self.dir(part).join(format!("skills/{name}/SKILL.md"));
        write(
            &manifest,
            &format!("---\nname: {name}\ndescription: about {name}\nmetadata:\n{metadata}---\n"),
        );
        self.skill(part, name, &manifest);
        manifest
    }

    /// A plugin that is a bring-in itself. Answers its manifest.
    pub fn plugin_bring_in(&self, part: &str, name: &str, decl: Value) -> PathBuf {
        let dir = self.root.join(format!("{part}-{name}"));
        let manifest = dir.join(".claude-plugin/plugin.json");
        write(
            &manifest,
            &json!({"name": name, "repository": repository(part), "extensions": {crate::NAME: decl}})
                .to_string(),
        );
        let mut u = Unit::new(Kind::Plugin, format!("{name}@{part}"));
        u.dir = Some(dir);
        u.manifest = Some(manifest.clone());
        self.change(|units| {
            units.retain(|x| x.name != u.name);
            units.push(u);
        });
        manifest
    }

    /// Declared by an overlay `part` ships when `overlay` is
    /// `Some((part, decl))`.
    pub fn borrowed(&self, lender: &str, name: &str, overlay: Option<(&str, Value)>) {
        if let Some((part, decl)) = overlay {
            self.plugin(part, |_| {});
            write(
                &self.dir(part).join(format!("overlays/{name}/plugin.json")),
                &json!({"name": name, "extensions": {crate::NAME: decl}}).to_string(),
            );
        }
        let mut u = Unit::new(Kind::Plugin, format!("{name}@{lender}"));
        u.from = Some(Origin {
            marketplace: lender.into(),
            ..Origin::default()
        });
        self.change(|units| {
            units.retain(|x| x.name != u.name);
            units.push(u);
        });
    }

    /// The declaration moves to an overlay the part ships, and the unit
    /// itself declares nothing.
    pub fn lend(&self, part: &str, name: &str, lender: &str) {
        let dir = self.dir(part);
        let from = Some(Origin {
            marketplace: lender.into(),
            ..Origin::default()
        });
        let server = dir.join(format!("servers/{name}/server.json"));
        if server.is_file() {
            let at = dir.join(format!("overlays/{name}/server.json"));
            fs::create_dir_all(at.parent().unwrap()).unwrap();
            fs::rename(&server, &at).unwrap();
            fs::remove_dir(server.parent().unwrap()).unwrap();
            return self.change(|units| {
                for u in units.iter_mut().filter(|u| u.name == name) {
                    u.from = from.clone();
                }
            });
        }
        let mut found = None;
        self.plugin(part, |p| {
            found = p
                .contents
                .iter()
                .position(|s| s.name == name)
                .map(|i| p.contents.remove(i));
        });
        let declared = found.and_then(|s| s.manifest).expect("a unit of the part");
        write(
            &dir.join(format!("overlays/{name}/SKILL.md")),
            &fs::read_to_string(&declared).unwrap(),
        );
        let manifest = self.root.join(format!("lent/{name}/SKILL.md"));
        write(
            &manifest,
            &format!("---\nname: {name}\ndescription: about {name}\n---\n"),
        );
        let mut u = Unit::new(Kind::Skill, name);
        u.manifest = Some(manifest);
        u.from = from;
        self.change(|units| units.push(u));
    }

    /// So a test can write the part again.
    pub fn remove(&self, part: &str) {
        let _ = fs::remove_dir_all(self.dir(part));
        let plugin = format!("{part}@{part}");
        self.change(|units| units.retain(|u| u.name != plugin));
    }
}

/// The fixture shell's adapter is the bring-in named `adapter`.
impl Installed for Fixture {
    fn read(&self, _: Option<&Path>) -> anyhow::Result<Listing> {
        Ok(Listing {
            units: self.units(),
            not_understood: vec![],
        })
    }

    fn adapter(&self) -> Option<&str> {
        Some("adapter")
    }
}
