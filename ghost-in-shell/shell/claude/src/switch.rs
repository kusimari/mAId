//! On and off: the ghost's plugin enabled or disabled at a scope with Claude
//! Code's own command, nothing reinstalled. See the initiative spec
//! `harness-core`, "Plain and ghost on Claude Code".

use crate::package::PLUGIN_ID;
use crate::plugins::Cli;
use anyhow::{bail, Result};
use infusion::expression::here::Here;
use plain::claude_config::ConfigDir;
use std::path::{Path, PathBuf};

/// The scopes Claude Code's settings have, most specific first.
pub const SCOPES: &[&str] = &["local", "project", "user"];

pub fn switch(cli: &Cli, on: bool, scope: &str, here: &Path) -> Result<()> {
    if !SCOPES.contains(&scope) {
        bail!("scope {scope:?}: want user, project or local");
    }
    let verb = if on { "enable" } else { "disable" };
    // Claude Code takes a project's scopes from where it runs: the root.
    cli.run_in(
        Some(&project_root(here)),
        &["plugin", verb, PLUGIN_ID, "--scope", scope],
    )?;
    println!("ghost    {verb}d at {scope}");
    Ok(())
}

/// Both on/off and `state` work at the repo root, so they agree from a subdir.
pub fn project_root(here: &Path) -> PathBuf {
    Here::at(Some(here))
        .root
        .unwrap_or_else(|| here.to_path_buf())
}

/// The deciding scope is the most specific settings file that names the
/// plugin. None names it: off.
pub fn state(config: &ConfigDir, here: &Path) -> (bool, Option<&'static str>) {
    crate::installed::enabled(config, &project_root(here), PLUGIN_ID)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write(p: &Path, s: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, s).unwrap();
    }

    #[test]
    fn the_most_specific_scope_that_names_the_ghost_decides() {
        let dir = TempDir::new().unwrap();
        let home = dir.path().join("home");
        let here = dir.path().join("work");
        let config = ConfigDir::new(&home, None);
        let on = |v: bool| format!(r#"{{"enabledPlugins":{{"{PLUGIN_ID}":{v}}}}}"#);
        assert_eq!(state(&config, &here), (false, None));
        write(&home.join(".claude/settings.json"), &on(true));
        assert_eq!(state(&config, &here), (true, Some("user")));
        write(&here.join(".claude/settings.json"), &on(false));
        assert_eq!(state(&config, &here), (false, Some("project")));
        write(&here.join(".claude/settings.local.json"), &on(true));
        assert_eq!(state(&config, &here), (true, Some("local")));
        std::fs::create_dir_all(here.join(".git")).unwrap();
        let sub = here.join("src/deep");
        std::fs::create_dir_all(&sub).unwrap();
        assert_eq!(
            state(&config, &sub),
            (true, Some("local")),
            "from a subdir, the project's own settings"
        );
    }
}
