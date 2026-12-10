//! Claude Code's own plugin commands as the ghost's install runs them, every
//! `claude` given the config dir exactly as resolved. See the initiative spec
//! `harness-core`, "Installing and wiring".

use anyhow::{anyhow, bail, Context, Result};
use plain::claude_config::ConfigDir;
use plain::shared::{claude_env, find_on};
use serde_json::Value;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Cli {
    pub config: ConfigDir,
    pub path: Option<OsString>,
}

/// What `claude plugin list` says of one plugin at the user's scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub version: String,
    pub enabled: bool,
}

impl Cli {
    pub fn from_env(config: ConfigDir) -> Cli {
        Cli {
            config,
            path: std::env::var_os("PATH"),
        }
    }

    pub fn run(&self, args: &[&str]) -> Result<String> {
        self.run_in(None, args)
    }

    /// From the dir `here`, for a project's scopes.
    pub fn run_in(&self, here: Option<&Path>, args: &[&str]) -> Result<String> {
        let claude = find_on(self.path.as_deref(), "claude")
            .ok_or_else(|| anyhow!("claude is not on PATH"))?;
        let mut cmd = Command::new(claude);
        cmd.args(args)
            .env("PATH", self.path.clone().unwrap_or_default());
        if let Some(dir) = here {
            cmd.current_dir(dir);
        }
        claude_env(&mut cmd, &self.config);
        let out = cmd.output().context("cannot run claude")?;
        if !out.status.success() {
            bail!(
                "claude {}: {}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    pub fn marketplace(&self, name: &str) -> Result<Option<PathBuf>> {
        let v: Value =
            serde_json::from_str(&self.run(&["plugin", "marketplace", "list", "--json"])?)
                .context("claude plugin marketplace list --json: not JSON")?;
        let entries = v
            .as_array()
            .ok_or_else(|| anyhow!("claude plugin marketplace list --json: unexpected shape"))?;
        Ok(entries
            .iter()
            .find(|e| e["name"] == name)
            .and_then(|e| e["path"].as_str())
            .map(PathBuf::from))
    }

    pub fn listed(&self, id: &str) -> Result<Option<Listed>> {
        let v: Value = serde_json::from_str(&self.run(&["plugin", "list", "--json"])?)
            .context("claude plugin list --json: not JSON")?;
        let entries = v
            .as_array()
            .ok_or_else(|| anyhow!("claude plugin list --json: unexpected shape"))?;
        Ok(entries
            .iter()
            .find(|e| e["id"] == id && e["scope"] == "user")
            .map(|e| Listed {
                version: e["version"].as_str().unwrap_or_default().to_string(),
                enabled: e["enabled"].as_bool().unwrap_or(false),
            }))
    }
}

/// The marketplace is added where it is elsewhere or missing, since Claude
/// Code repoints on add.
pub fn place_steps(
    market: &str,
    id: &str,
    dir: &Path,
    registered: Option<&Path>,
    listed: Option<&Listed>,
    want: &str,
) -> Vec<Vec<String>> {
    let s = |a: &[&str]| a.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let dir = dir.display().to_string();
    let mut steps = vec![];
    if registered != Some(Path::new(&dir)) {
        steps.push(s(&["plugin", "marketplace", "add", &dir]));
    }
    match listed {
        None => steps.push(s(&["plugin", "install", id, "--scope", "user"])),
        Some(l) if l.version != want => {
            steps.push(s(&["plugin", "marketplace", "update", market]));
            steps.push(s(&["plugin", "update", id, "--scope", "user"]));
        }
        Some(_) => {}
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placing_does_only_what_is_missing() {
        let dir = Path::new("/p/share/ghost/marketplace");
        let listed = |v: &str| Listed {
            version: v.into(),
            enabled: true,
        };
        let steps = |r: Option<&Path>, l: Option<&Listed>| place_steps("m", "g@m", dir, r, l, "v2");
        assert_eq!(steps(None, None).len(), 2);
        assert!(steps(Some(dir), Some(&listed("v2"))).is_empty());
        let s = steps(Some(dir), Some(&listed("v1")));
        assert_eq!(s[1], ["plugin", "update", "g@m", "--scope", "user"]);
        let s = steps(Some(Path::new("/elsewhere")), Some(&listed("v2")));
        assert_eq!(
            s,
            [["plugin", "marketplace", "add", "/p/share/ghost/marketplace"]]
        );
    }
}
