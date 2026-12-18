//! `ghost install --dry-run`: what the install would do and where, from
//! Claude Code's records, with nothing written and `claude` never run. It
//! builds the packages as install does, to learn their versions.

use crate::install::{
    not_foreign, this_checkouts_ghost, this_checkouts_zombie, validate, zombie_env, Setup, RECORD,
};
use crate::package::{self, MARKETPLACE, MARKETPLACE_DIR, PLUGIN_ID};
use crate::reuse;
use anyhow::{bail, Result};
use ghost::installed::{Installed, Kind};
use std::path::PathBuf;
use zombie::shared::Agent;

pub fn dry_run(s: &Setup) -> Result<u8> {
    validate(s)?;
    zombie_env()?;
    not_foreign(recorded_marketplace(s))?;
    let nix = zombie::shared::find_on(s.path.as_deref(), "nix");
    if nix.is_none() && std::fs::symlink_metadata(&s.profile).is_ok_and(|m| m.is_symlink()) {
        bail!(
            "{} is a nix profile and nix is not on PATH; put nix on PATH, or remove the profile",
            s.profile.display()
        );
    }
    let ghost = this_checkouts_ghost(s)?;
    let say = |what: &str, text: String| println!("(dry-run) {what:<8} {text}");
    say("profile", profile(s, &ghost));
    say("zombie", zombie(s)?);
    say("claude", claude(s, &ghost)?);
    say("record", s.records.join(format!("{RECORD}.json")).display().to_string());
    println!("nothing written");
    Ok(0)
}

fn profile(s: &Setup, ghost: &str) -> String {
    let what = match package::version_in(&s.profile) {
        Some(v) if v == ghost => format!("unchanged, ghost {v} is live"),
        Some(v) => format!("a new generation with ghost {ghost} (now {v})"),
        None => format!("a new generation with ghost {ghost} (now none)"),
    };
    format!("{}: {what}", s.profile.display())
}

fn zombie(s: &Setup) -> Result<String> {
    let every: Vec<&str> = Agent::ALL.iter().map(|a| a.name()).collect();
    let install = format!(
        "would install zombie mode from this checkout for every agent ({}): its profile, each agent where the zombie install puts it, and the browser server",
        every.join(", ")
    );
    Ok(reuse::check(&s.installed(), &this_checkouts_zombie(s)?)?.said(&install))
}

fn claude(s: &Setup, ghost: &str) -> Result<String> {
    let units = s.installed().read(None)?.units;
    let live = units.into_iter().find(|u| u.kind == Kind::Plugin && u.name == PLUGIN_ID);
    let now = live.map_or("not installed".into(), |u| {
        format!("now {}", reuse::version_of(&u).unwrap_or("no version".into()))
    });
    let at = s.profile.join(MARKETPLACE_DIR);
    Ok(format!(
        "plugin {PLUGIN_ID} {ghost} from marketplace {MARKETPLACE} at {} ({now})",
        at.display()
    ))
}

/// Read from Claude Code's own file, since a dry run must not run `claude`.
fn recorded_marketplace(s: &Setup) -> Option<PathBuf> {
    let file = s.claude.dir().join("plugins/known_marketplaces.json");
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    let m = &v[MARKETPLACE];
    m["source"]["path"].as_str().or(m["installLocation"].as_str()).map(PathBuf::from)
}
