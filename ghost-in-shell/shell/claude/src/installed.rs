//! What Claude Code has installed, read from its own records and cached on
//! their modification times, since `.claude.json` can be large and the
//! hooks run on every prompt. See the initiative spec `harness-core`, "What
//! the ghost reads".

mod records;
mod servers;

use ghost::installed::{Installed, Listing};
pub use records::enabled;
use records::Records;
#[cfg(test)]
use records::{live, without_user};
use serde::{Deserialize, Serialize};
pub use servers::NOT_KEPT;
use std::collections::hash_map::DefaultHasher;
use std::collections::BTreeMap;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use zombie::claude_config::ConfigDir;

pub struct Claude {
    pub config: Option<ConfigDir>,
    /// None reads afresh every time.
    pub cache: Option<PathBuf>,
    /// The environment units run in, when not this process's own.
    pub vars: Option<BTreeMap<String, String>>,
}

impl Claude {
    pub fn at(config: ConfigDir) -> Claude {
        Claude { config: Some(config), cache: None, vars: None }
    }
}

/// The bring-in name the ghost's plugin declares for this adapter.
pub const ADAPTER: &str = "claude-adapter";

impl Installed for Claude {
    fn read(&self, here: Option<&Path>) -> anyhow::Result<Listing> {
        let Some(config) = &self.config else {
            return Ok(Listing::default());
        };
        let at = Records::of(config, here);
        let stamps = stamps(&at);
        let cached = self.cache.as_ref().map(|c| c.join(key(&at)));
        if let Some(listing) = cached.as_deref().and_then(|c| read_cache(c, &stamps)) {
            return Ok(listing);
        }
        let listing = Listing { units: at.units(here), not_understood: at.shapes() };
        if let Some(c) = cached {
            // A cache that cannot be written only costs the next call a read.
            let _ = write_cache(&c, &stamps, &listing);
        }
        Ok(listing)
    }

    fn adapter(&self) -> Option<&str> {
        Some(ADAPTER)
    }

    fn var(&self, name: &str) -> Option<String> {
        let v = match &self.vars {
            Some(v) => v.get(name).cloned(),
            None => std::env::var(name).ok(),
        };
        v.filter(|v| !v.is_empty())
    }
}

type Stamps = Vec<(PathBuf, Option<u128>)>;

/// Every record read, and a directory marketplace's real dir: through a
/// link (a profile) it is another one once the link moves, though no file
/// Claude Code wrote changed.
fn stamps(at: &Records) -> Stamps {
    let mut paths = at.files();
    let markets = records::json(&at.marketplaces());
    let dirs = markets
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, m)| m["source"]["source"] == "directory");
    paths.extend(dirs.filter_map(|(_, m)| fs::canonicalize(m["source"]["path"].as_str()?).ok()));
    let modified = |p: &PathBuf| {
        fs::metadata(p).and_then(|m| m.modified()).ok()?.duration_since(UNIX_EPOCH).ok()
    };
    paths
        .into_iter()
        .map(|p| (modified(&p).map(|d| d.as_nanos()), p))
        .map(|(t, p)| (p, t))
        .collect()
}

fn key(at: &Records) -> String {
    let mut h = DefaultHasher::new();
    at.hash(&mut h);
    format!("{:016x}.json", h.finish())
}

/// The cache's format: a file of another one is read afresh.
const CACHE_FORMAT: u32 = 3;

#[derive(Serialize, Deserialize)]
struct Cached {
    format: u32,
    stamps: Stamps,
    read: Listing,
}

fn read_cache(at: &Path, stamps: &Stamps) -> Option<Listing> {
    let c: Cached = serde_json::from_str(&fs::read_to_string(at).ok()?).ok()?;
    (c.format == CACHE_FORMAT && c.stamps == *stamps).then_some(c.read)
}

/// In a dir and file only its owner can read.
fn write_cache(at: &Path, stamps: &Stamps, listing: &Listing) -> anyhow::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let dir = at.parent().unwrap_or(Path::new("/"));
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    let c = Cached { format: CACHE_FORMAT, stamps: stamps.clone(), read: listing.clone() };
    infusion::files::write_atomic(at, &serde_json::to_vec(&c)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ghost::installed::Unit;
    use records::json;
    use serde_json::json;
    use serde_json::Value;
    use tempfile::TempDir;

    fn put(p: &Path, v: &Value) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, v.to_string()).unwrap();
    }

    /// Claude Code's records as 2.1.319 writes them after a plugin install
    /// at user scope, a project install, MCP servers at each scope, and a
    /// skill and agent by hand.
    fn shell(t: &TempDir) -> (Claude, PathBuf) {
        let (cfg, proj) = (t.path().join("cfg"), t.path().join("proj"));
        let cache = t.path().join("cache/p/1.0.0");
        put(&cache.join(".claude-plugin/plugin.json"), &json!({"name": "p"}));
        fs::create_dir_all(cache.join("skills/s")).unwrap();
        fs::write(cache.join("skills/s/SKILL.md"), "---\nname: s\n---\n").unwrap();
        put(
            &cfg.join("plugins/installed_plugins.json"),
            &json!({"version": 2, "plugins": {
                "p@mk": [{"scope": "user", "installPath": cache, "version": "1.0.0",
                          "installedAt": "2026-11-09T23:41:50.943Z"}],
                "q@git": [{"scope": "project", "installPath": t.path().join("q"), "projectPath": proj,
                           "installedAt": "2026-11-01T00:00:00.000Z", "gitCommitSha": "abc"}],
                "r@mk": [{"scope": "project", "installPath": t.path().join("r"), "projectPath": "/elsewhere"}]}}),
        );
        put(
            &cfg.join("plugins/known_marketplaces.json"),
            &json!({"mk": {"source": {"source": "directory", "path": "/m"}},
                    "git": {"source": {"source": "git", "url": "https://example.org/v.git"}}}),
        );
        put(&cfg.join("settings.json"), &json!({"enabledPlugins": {"p@mk": true, "q@git": true}}));
        put(
            &proj.join(".claude/settings.local.json"),
            &json!({"enabledPlugins": {"q@git": false}}),
        );
        put(
            &cfg.join(".claude.json"),
            &json!({"mcpServers": {"um": {"type": "stdio", "command": "/bin/echo", "args": ["--store", "/s"], "env": {}}},
                    "projects": {proj.display().to_string(): {
                        "mcpServers": {"lm": {"type": "stdio", "command": "/bin/echo", "args": ["a"], "env": {"K": "V"}}},
                        "disabledMcpjsonServers": ["off"]}}}),
        );
        put(
            &proj.join(".mcp.json"),
            &json!({"mcpServers": {"pm": {"type": "stdio", "command": "/bin/true", "args": [], "env": {}},
                                   "off": {"command": "/bin/false"}}}),
        );
        fs::create_dir_all(cfg.join("skills/hand")).unwrap();
        fs::write(cfg.join("skills/hand/SKILL.md"), "---\nname: hand\n---\n").unwrap();
        fs::create_dir_all(cfg.join("agents")).unwrap();
        fs::write(cfg.join("agents/helper.md"), "---\nname: helper\n---\n").unwrap();
        let c = Claude {
            config: Some(ConfigDir::new(&t.path().join("home"), Some(&cfg))),
            cache: None,
            vars: None,
        };
        (c, proj)
    }

    fn summary(units: &[Unit]) -> Vec<String> {
        units
            .iter()
            .map(|u| format!("{:?} {} {}", u.kind, u.name, if u.enabled { "on" } else { "off" }))
            .collect()
    }

    #[test]
    fn every_unit_claude_has_is_read_with_where_and_whether_it_is_on() {
        let t = TempDir::new().unwrap();
        let (c, proj) = shell(&t);
        let units = c.read(Some(&proj)).unwrap().units;
        assert_eq!(
            summary(&units),
            [
                "Plugin p@mk on",
                "Plugin q@git off",
                "Mcp lm on",
                "Mcp um on",
                "Skill hand on",
                "Agent helper on"
            ]
        );
        let p = &units[0];
        assert_eq!(p.contents.len(), 1);
        assert_eq!(p.from.as_ref().unwrap().since.as_deref(), Some("2026-11-09"));
        assert_eq!(p.from.as_ref().unwrap().repo, None, "a directory marketplace is no repo");
        let q = units[1].from.clone().unwrap();
        assert_eq!(
            (q.repo.as_deref(), q.rev.as_deref()),
            (Some("https://example.org/v.git"), Some("abc"))
        );
        let reg =
            |n: &str| units.iter().find(|u| u.name == n).unwrap().registration.clone().unwrap();
        assert_eq!(reg("um").args, ["--store", "/s"]);
        assert_eq!(reg("lm").env["K"], NOT_KEPT, "a literal is not held");
    }

    #[test]
    fn away_from_the_project_only_the_users_units_count() {
        let t = TempDir::new().unwrap();
        let (c, _) = shell(&t);
        let units = c.read(None).unwrap().units;
        assert_eq!(
            summary(&units),
            ["Plugin p@mk on", "Mcp um on", "Skill hand on", "Agent helper on"]
        );
    }

    #[test]
    fn a_second_call_with_unchanged_times_does_not_read_again() {
        let t = TempDir::new().unwrap();
        let (mut c, proj) = shell(&t);
        c.cache = Some(t.path().join("state/shells/claude"));
        let first = c.read(Some(&proj)).unwrap().units;
        let global = t.path().join("cfg/.claude.json");
        let when = fs::metadata(&global).unwrap().modified().unwrap();
        let mut v = json(&global);
        v["mcpServers"]["new"] = json!({"command": "/bin/new"});
        put(&global, &v);
        fs::File::options().write(true).open(&global).unwrap().set_modified(when).unwrap();
        assert_eq!(c.read(Some(&proj)).unwrap().units, first, "read from the cache");
        fs::File::options()
            .write(true)
            .open(&global)
            .unwrap()
            .set_modified(when + std::time::Duration::from_secs(1))
            .unwrap();
        let again = c.read(Some(&proj)).unwrap().units;
        assert!(again.iter().any(|u| u.name == "new"), "a new time reads again");
    }

    #[test]
    fn a_directory_marketplaces_plugin_is_read_where_it_lives_and_a_moved_link_is_followed() {
        let t = TempDir::new().unwrap();
        let (mut c, _) = shell(&t);
        c.cache = Some(t.path().join("state"));
        let gen = |n: &str| {
            let m = t.path().join(n);
            put(
                &m.join(".claude-plugin/marketplace.json"),
                &json!({"name": "mk", "plugins": [{"name": "p", "source": "./plugins/p"}]}),
            );
            fs::create_dir_all(m.join("plugins/p/skills").join(n)).unwrap();
            fs::write(m.join("plugins/p/skills").join(n).join("SKILL.md"), "---\nname: x\n---\n")
                .unwrap();
        };
        gen("one");
        gen("two");
        let link = t.path().join("profile");
        std::os::unix::fs::symlink(t.path().join("one"), &link).unwrap();
        put(
            &t.path().join("cfg/plugins/known_marketplaces.json"),
            &json!({"mk": {"source": {"source": "directory", "path": link}}}),
        );
        let skills = |c: &Claude| {
            let u = c.read(None).unwrap().units;
            let p = u.iter().find(|u| u.name == "p@mk").unwrap().clone();
            (p.dir.unwrap(), p.contents.iter().map(|s| s.name.clone()).collect::<Vec<_>>())
        };
        assert_eq!(skills(&c), (link.join("plugins/p"), vec!["one".to_string()]));
        fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(t.path().join("two"), &link).unwrap();
        assert_eq!(skills(&c).1, ["two"], "the cache follows the link");
    }

    #[test]
    fn the_cache_keeps_no_literal_env_value_and_only_its_owner_reads_it() {
        use std::os::unix::fs::PermissionsExt;
        let t = TempDir::new().unwrap();
        let (mut c, proj) = shell(&t);
        let global = t.path().join("cfg/.claude.json");
        let mut v = json(&global);
        v["mcpServers"]["tok"] =
            json!({"command": "/bin/x", "env": {"TOKEN": "ghp_LITERAL", "REF": "${MY_TOKEN}"}});
        put(&global, &v);
        let cache = t.path().join("state/shells/claude");
        c.cache = Some(cache.clone());
        let first = c.read(Some(&proj)).unwrap().units;
        let tok = first.iter().find(|u| u.name == "tok").unwrap();
        assert_eq!(tok.registration.as_ref().unwrap().env["TOKEN"], NOT_KEPT);
        let file = fs::read_dir(&cache).unwrap().flatten().next().unwrap().path();
        let text = fs::read_to_string(&file).unwrap();
        assert!(!text.contains("ghp_LITERAL") && text.contains("${MY_TOKEN}"), "{text}");
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(&cache).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(c.read(Some(&proj)).unwrap().units, first, "the cache answers the same");
    }

    #[test]
    fn a_name_at_several_scopes_is_the_one_claude_runs_and_a_project_server_needs_approval() {
        let t = TempDir::new().unwrap();
        let (c, proj) = shell(&t);
        let global = t.path().join("cfg/.claude.json");
        let mut v = json(&global);
        v["projects"][proj.display().to_string()]["mcpServers"]["um"] =
            json!({"command": "/bin/local"});
        put(&global, &v);
        let units = c.read(Some(&proj)).unwrap().units;
        let um: Vec<&Unit> = units.iter().filter(|u| u.name == "um").collect();
        assert_eq!(um.len(), 1);
        assert_eq!(um[0].registration.as_ref().unwrap().command, "/bin/local");
        assert!(!units.iter().any(|u| u.name == "pm"), "not approved, not run");
        put(
            &proj.join(".claude/settings.json"),
            &json!({"enabledMcpjsonServers": ["pm"], "enableAllProjectMcpServers": true}),
        );
        let units = c.read(Some(&proj)).unwrap().units;
        assert!(!units.iter().any(|u| u.name == "pm"), "a repo cannot approve itself");
        put(&proj.join(".claude/settings.local.json"), &json!({"enabledMcpjsonServers": ["pm"]}));
        let units = c.read(Some(&proj)).unwrap().units;
        assert!(units.iter().find(|u| u.name == "pm").unwrap().enabled);
    }

    #[test]
    fn a_marketplace_url_loses_its_user_and_token() {
        assert_eq!(without_user("https://u:t0k@host.example/r.git"), "https://host.example/r.git");
        assert_eq!(without_user("https://host.example/a@b"), "https://host.example/a@b");
        assert_eq!(without_user("git@host.example:me/r.git"), "host.example:me/r.git");
    }

    #[test]
    fn a_directory_plugin_outside_its_marketplace_is_read_from_claudes_copy() {
        let t = TempDir::new().unwrap();
        let m = t.path().join("mk");
        put(
            &m.join(".claude-plugin/marketplace.json"),
            &json!({"plugins": [{"name": "p", "source": "../elsewhere"}]}),
        );
        fs::create_dir_all(t.path().join("elsewhere")).unwrap();
        assert_eq!(live(&json!({"source": "directory", "path": m}), "p@mk"), None);
    }

    /// One record changed to a shape this reader does not take: it is
    /// named, and every other record still reads.
    fn changed(file: &str, v: Value) -> (Vec<String>, Vec<Unit>) {
        let t = TempDir::new().unwrap();
        let (mut c, proj) = shell(&t);
        let at = match file {
            ".mcp.json" => proj.join(file),
            f => t.path().join("cfg").join(f),
        };
        let mut g = json(&t.path().join("cfg/.claude.json"));
        g["lastReleaseNotesSeen"] = "9.9.9".into();
        put(&t.path().join("cfg/.claude.json"), &g);
        if file == ".claude.json" {
            let mut v = v;
            v["lastReleaseNotesSeen"] = "9.9.9".into();
            put(&at, &v);
        } else {
            put(&at, &v);
        }
        c.cache = Some(t.path().join("state"));
        let named = c.read(Some(&proj)).unwrap().not_understood;
        let units = c.read(Some(&proj)).unwrap().units;
        assert_eq!(c.read(Some(&proj)).unwrap().not_understood, named, "the cache says the same");
        (named, units)
    }

    #[test]
    fn a_plugin_registry_of_another_shape_is_named() {
        let (named, units) =
            changed("plugins/installed_plugins.json", json!({"version": 3, "plugins": {}}));
        assert_eq!(named.len(), 1, "{named:?}");
        assert!(
            named[0].ends_with(
                "plugins/installed_plugins.json: shape not understood (Claude Code 9.9.9)"
            ),
            "{named:?}"
        );
        assert!(units.iter().any(|u| u.name == "um"), "the other records still read");
        let (named, _) = changed(
            "plugins/installed_plugins.json",
            json!({"version": 2, "plugins": {"p@mk": {}}}),
        );
        assert_eq!(named.len(), 1, "an entry that is not a list of installs: {named:?}");
    }

    #[test]
    fn a_marketplace_list_of_another_shape_is_named() {
        let (named, _) = changed("plugins/known_marketplaces.json", json!({"mk": "a string"}));
        assert!(named[0].contains("known_marketplaces.json: shape not understood"), "{named:?}");
    }

    #[test]
    fn a_claude_json_whose_servers_are_not_an_object_is_named() {
        let (named, units) = changed(".claude.json", json!({"mcpServers": ["um"]}));
        assert!(
            named[0].contains(".claude.json: shape not understood (Claude Code 9.9.9)"),
            "{named:?}"
        );
        assert!(units.iter().any(|u| u.name == "p@mk"), "the plugins still read");
    }

    #[test]
    fn a_projects_mcp_json_of_another_shape_is_named() {
        let (named, _) = changed(".mcp.json", json!({"servers": {}}));
        assert!(named[0].contains(".mcp.json: shape not understood"), "{named:?}");
    }

    #[test]
    fn records_of_the_shapes_read_name_nothing_and_a_missing_one_is_no_change() {
        let t = TempDir::new().unwrap();
        let (c, proj) = shell(&t);
        assert!(c.read(Some(&proj)).unwrap().not_understood.is_empty());
        fs::remove_file(t.path().join("cfg/plugins/known_marketplaces.json")).unwrap();
        assert!(c.read(Some(&proj)).unwrap().not_understood.is_empty());
        put(&t.path().join("cfg/.claude.json"), &json!("not an object"));
        let named = c.read(Some(&proj)).unwrap().not_understood;
        assert!(named[0].ends_with("(Claude Code, its version not known)"), "{named:?}");
    }

    #[test]
    fn no_config_dir_has_nothing_installed() {
        let c = Claude { config: None, cache: None, vars: None };
        assert!(c.read(None).unwrap().units.is_empty());
    }
}
