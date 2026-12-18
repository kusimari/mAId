//! Claude Code's records of what it has installed and where: its plugin
//! registry and marketplaces, its settings at each scope, its skill and
//! agent dirs. Each is read leniently, since its format is Claude Code's;
//! one of a shape not understood is named.

use super::servers;
use ghost::installed::{Kind, Origin, Unit};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use zombie::claude_config::ConfigDir;

#[derive(Hash)]
pub struct Records {
    dir: PathBuf,
    global: PathBuf,
    pub project: Option<PathBuf>,
}

impl Records {
    pub fn of(config: &ConfigDir, here: Option<&Path>) -> Records {
        let project = here.filter(|h| h.is_absolute()).map(Path::to_path_buf);
        Records { dir: config.dir(), global: config.global(), project }
    }

    fn registry(&self) -> PathBuf {
        self.dir.join("plugins/installed_plugins.json")
    }

    pub fn marketplaces(&self) -> PathBuf {
        self.dir.join("plugins/known_marketplaces.json")
    }

    fn mcp_json(&self) -> Option<PathBuf> {
        self.project.as_ref().map(|p| p.join(".mcp.json"))
    }

    /// Least specific first: user, then the project's, then its local ones.
    pub fn settings(&self) -> Vec<(&'static str, PathBuf)> {
        let project = self.project.iter().flat_map(|p| {
            [
                ("project", p.join(".claude/settings.json")),
                ("local", p.join(".claude/settings.local.json")),
            ]
        });
        [("user", self.dir.join("settings.json"))].into_iter().chain(project).collect()
    }

    fn dirs(&self) -> Vec<(Kind, PathBuf)> {
        let roots =
            [self.dir.clone()].into_iter().chain(self.project.iter().map(|p| p.join(".claude")));
        roots
            .flat_map(|r| [(Kind::Skill, r.join("skills")), (Kind::Agent, r.join("agents"))])
            .collect()
    }

    /// Every file and dir read, for the cache's stamps.
    pub fn files(&self) -> Vec<PathBuf> {
        let mut paths = vec![self.registry(), self.marketplaces(), self.global.clone()];
        paths.extend(self.settings().into_iter().map(|(_, p)| p).chain(self.mcp_json()));
        paths.extend(self.dirs().into_iter().map(|(_, d)| d));
        paths
    }

    /// Each record that is there and not of the shape this reader takes.
    pub fn shapes(&self) -> Vec<String> {
        let version = json(&self.global)["lastReleaseNotesSeen"]
            .as_str()
            .map_or("Claude Code, its version not known".into(), |v| format!("Claude Code {v}"));
        let object_of = |v: &Value, inner: fn(&Value) -> bool| {
            v.as_object().is_some_and(|m| m.values().all(inner))
        };
        let global = |v: &Value| {
            v.is_object()
                && [&v["mcpServers"], &v["projects"]].iter().all(|x| x.is_null() || x.is_object())
        };
        let checks: Vec<(PathBuf, bool)> = [
            (
                self.registry(),
                raw(&self.registry()).is_some_and(|v| {
                    v["version"] == 2 && object_of(&v["plugins"], Value::is_array)
                }),
            ),
            (
                self.marketplaces(),
                raw(&self.marketplaces())
                    .is_some_and(|v| object_of(&v, |m| m["source"].is_object())),
            ),
            (self.global.clone(), raw(&self.global).is_some_and(|v| global(&v))),
        ]
        .into_iter()
        .chain(
            self.mcp_json()
                .map(|p| (p.clone(), raw(&p).is_some_and(|v| v["mcpServers"].is_object()))),
        )
        .collect();
        let bad = checks.into_iter().filter(|(file, ok)| file.is_file() && !ok);
        bad.map(|(file, _)| format!("{}: shape not understood ({version})", file.display()))
            .collect()
    }

    pub fn units(&self, here: Option<&Path>) -> Vec<Unit> {
        let settings: Vec<Value> = self.settings().iter().map(|(_, p)| json(p)).collect();
        let mut units = self.plugins(&settings, here);
        units.extend(servers::of(&json(&self.global), &settings, self.project.as_deref()));
        for (kind, dir) in self.dirs() {
            units.extend(if kind == Kind::Skill { skills(&dir) } else { agents(&dir) });
        }
        units
    }

    /// Each plugin installed for the user, or for this project, enabled by
    /// the most specific setting that names it.
    fn plugins(&self, settings: &[Value], here: Option<&Path>) -> Vec<Unit> {
        let markets = json(&self.marketplaces());
        let registry = json(&self.registry());
        let installs = registry["plugins"].as_object().into_iter().flatten();
        installs
            .filter_map(|(id, all)| plugin(id, install_of(all, here)?, &markets, settings))
            .collect()
    }
}

/// This project's own install first, else the user's.
fn install_of<'v>(installs: &'v Value, here: Option<&Path>) -> Option<&'v Value> {
    let all: Vec<&Value> = installs.as_array().into_iter().flatten().collect();
    let mine = |i: &&&Value| matches!((i["projectPath"].as_str(), here), (Some(p), Some(h)) if Path::new(p) == h);
    all.iter().find(mine).or_else(|| all.iter().find(|i| i["scope"] == "user")).copied()
}

fn plugin(id: &str, install: &Value, markets: &Value, settings: &[Value]) -> Option<Unit> {
    let installed = PathBuf::from(install["installPath"].as_str()?);
    let marketplace = id.split_once('@').map(|(_, m)| m.to_string());
    // A directory marketplace's plugin runs from that directory, so a
    // profile link that moves is followed; others from Claude's copy.
    let path =
        marketplace.as_deref().and_then(|m| live(&markets[m]["source"], id)).unwrap_or(installed);
    let mut u = Unit::new(Kind::Plugin, id);
    // A plugin a marketplace describes may have no manifest of its own.
    u.manifest = Some(path.join(".claude-plugin/plugin.json")).filter(|m| m.is_file());
    u.from = marketplace.map(|m| Origin {
        repo: repo_of(&markets[&m]["source"]),
        rev: install["gitCommitSha"].as_str().map(str::to_string),
        since: install["installedAt"].as_str().and_then(|t| t.get(..10)).map(str::to_string),
        marketplace: m,
    });
    u.contents = skills(&path.join("skills"));
    u.dir = Some(path);
    u.enabled = enabled_in(settings, id).unwrap_or(false);
    Some(u)
}

/// `settings` are least specific first, so the most specific that names
/// `id` decides.
fn enabled_in(settings: &[Value], id: &str) -> Option<bool> {
    settings.iter().rev().find_map(|s| s["enabledPlugins"][id].as_bool())
}

/// None names it: off.
pub fn enabled(config: &ConfigDir, project: &Path, id: &str) -> (bool, Option<&'static str>) {
    let settings = Records::of(config, Some(project)).settings();
    let named = settings
        .iter()
        .rev()
        .find_map(|(scope, p)| Some((enabled_in(&[json(p)], id)?, Some(*scope))));
    named.unwrap_or((false, None))
}

/// Where a directory marketplace keeps the plugin `id`: the source its
/// `marketplace.json` names, and only inside it.
pub fn live(source: &Value, id: &str) -> Option<PathBuf> {
    if source["source"].as_str()? != "directory" {
        return None;
    }
    let dir = PathBuf::from(source["path"].as_str()?);
    let name = id.split('@').next()?;
    let market = json(&dir.join(".claude-plugin/marketplace.json"));
    let rel = market["plugins"].as_array()?.iter().find(|p| p["name"] == name)?["source"]
        .as_str()?
        .to_string();
    let (root, at) = (fs::canonicalize(&dir).ok()?, dir.join(&rel));
    fs::canonicalize(&at).ok().filter(|real| real.starts_with(&root) && real.is_dir()).map(|_| at)
}

/// A URL with any user or token taken out, so it never travels on.
pub fn without_user(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.rsplit_once('@').map_or(url, |(_, h)| h).to_string();
    };
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    format!("{scheme}://{}{path}", host.rsplit_once('@').map_or(host, |(_, h)| h))
}

fn repo_of(source: &Value) -> Option<String> {
    match source["source"].as_str()? {
        "git" | "url" => source["url"].as_str().map(without_user),
        "github" => source["repo"].as_str().map(|r| format!("https://github.com/{r}")),
        _ => None,
    }
}

pub fn skills(dir: &Path) -> Vec<Unit> {
    let skill = |p: PathBuf| {
        let mut u = Unit::new(Kind::Skill, p.file_name()?.to_string_lossy());
        u.manifest = Some(p.join("SKILL.md")).filter(|m| m.is_file());
        u.manifest.is_some().then_some(u)
    };
    entries(dir).into_iter().filter_map(skill).collect()
}

pub fn agents(dir: &Path) -> Vec<Unit> {
    let agent = |p: PathBuf| {
        let mut u = Unit::new(Kind::Agent, p.file_stem()?.to_string_lossy());
        u.manifest = Some(p).filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "md"));
        u.manifest.is_some().then_some(u)
    };
    entries(dir).into_iter().filter_map(agent).collect()
}

/// In name order, hidden ones left out.
fn entries(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> =
        fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    out.retain(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')));
    out.sort();
    out
}

fn raw(p: &Path) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(p).ok()?).ok()
}

/// Null when absent or not JSON.
pub fn json(p: &Path) -> Value {
    raw(p).unwrap_or(Value::Null)
}
