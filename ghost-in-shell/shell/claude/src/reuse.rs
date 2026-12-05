//! The reuse check: whether Claude Code has mAId's plugin at this checkout's
//! version, read from what Claude Code has and never from an installer's record.
//! See the initiative spec `harness-core`, "Plain, then the ghost".

use ghost::installed::{Installed, Kind, Unit};
use std::fmt;

pub const PLAIN: &str = "maid@maid";
const MARKETPLACE: &str = "maid";

#[derive(Debug, PartialEq, Eq)]
pub enum Reuse {
    Reused(String),
    /// Reused as it is, never re-enabled: plain would only leave it off again.
    Disabled(String),
    Install(Why),
}

impl Reuse {
    /// `install` is what is done instead of reusing plain.
    pub fn said(&self, install: &str) -> String {
        match self {
            Reuse::Reused(v) => format!("reused: mAId's plugin is this checkout's ({v})"),
            Reuse::Disabled(v) => format!(
                "{}; reused as it is, not re-enabled ({v})",
                crate::install::DISABLED
            ),
            Reuse::Install(why) => format!("{why}; {install}"),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Why {
    NotInstalled,
    Other { found: String, want: String },
    NotUnderstood(Vec<String>),
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Why::NotInstalled => write!(f, "mAId's plugin is not installed"),
            Why::Other { found, want } => {
                write!(f, "mAId's plugin is at {found}, this checkout's is {want}")
            }
            Why::NotUnderstood(n) => {
                write!(
                    f,
                    "Claude Code's records are not understood: {}",
                    n.join("; ")
                )
            }
        }
    }
}

/// mAId's plugin in what the shell has at the user's scope.
pub fn plain_plugin(installed: &dyn Installed) -> anyhow::Result<Option<Unit>> {
    Ok(plain_in(installed.read(None)?.units))
}

fn plain_in(units: Vec<Unit>) -> Option<Unit> {
    units.into_iter().find(|u| {
        u.kind == Kind::Plugin
            && u.name == PLAIN
            && u.from
                .as_ref()
                .is_some_and(|o| o.marketplace == MARKETPLACE)
    })
}

pub fn version_of(unit: &Unit) -> Option<String> {
    let text = std::fs::read_to_string(unit.manifest.as_ref()?).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    v["version"].as_str().map(str::to_string)
}

/// `want` is this checkout's version.
pub fn check(installed: &dyn Installed, want: &str) -> anyhow::Result<Reuse> {
    let listing = installed.read(None)?;
    if !listing.not_understood.is_empty() {
        return Ok(Reuse::Install(Why::NotUnderstood(listing.not_understood)));
    }
    let Some(unit) = plain_in(listing.units) else {
        return Ok(Reuse::Install(Why::NotInstalled));
    };
    if !unit.enabled {
        return Ok(Reuse::Disabled(
            version_of(&unit).unwrap_or_else(|| "no version".into()),
        ));
    }
    match version_of(&unit) {
        Some(v) if v == want => Ok(Reuse::Reused(v)),
        found => Ok(Reuse::Install(Why::Other {
            found: found.unwrap_or_else(|| "no version".into()),
            want: want.into(),
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ghost::installed::Origin;
    use std::path::Path;
    use tempfile::TempDir;

    /// A shell with mAId's plugin at `version`, or with records it cannot
    /// read.
    struct Shell(Vec<Unit>, Vec<String>);

    impl Installed for Shell {
        fn read(&self, _: Option<&Path>) -> anyhow::Result<ghost::installed::Listing> {
            Ok(ghost::installed::Listing {
                units: self.0.clone(),
                not_understood: self.1.clone(),
            })
        }
    }

    fn maid(dir: &TempDir, version: &str, enabled: bool) -> Unit {
        let m = dir.path().join(format!("{version}.json"));
        std::fs::write(&m, format!(r#"{{"name":"maid","version":"{version}"}}"#)).unwrap();
        Unit {
            manifest: Some(m),
            enabled,
            from: Some(Origin {
                marketplace: "maid".into(),
                ..Origin::default()
            }),
            ..Unit::new(Kind::Plugin, "maid@maid")
        }
    }

    #[test]
    fn plain_is_reused_only_when_its_plugin_is_this_checkouts_and_on() {
        let dir = TempDir::new().unwrap();
        let at = |units, shapes| check(&Shell(units, shapes), "1.0.0-a").unwrap();
        assert_eq!(
            at(vec![maid(&dir, "1.0.0-a", true)], vec![]),
            Reuse::Reused("1.0.0-a".into())
        );
        assert_eq!(at(vec![], vec![]), Reuse::Install(Why::NotInstalled));
        assert_eq!(
            at(vec![maid(&dir, "1.0.0-a", false)], vec![]),
            Reuse::Disabled("1.0.0-a".into())
        );
        assert_eq!(
            at(vec![maid(&dir, "1.0.0-b", false)], vec![]),
            Reuse::Disabled("1.0.0-b".into()),
            "a plugin turned off is reused whatever its version, never reinstalled"
        );
        assert_eq!(
            at(vec![maid(&dir, "1.0.0-b", true)], vec![]),
            Reuse::Install(Why::Other {
                found: "1.0.0-b".into(),
                want: "1.0.0-a".into()
            })
        );
        assert!(matches!(
            at(
                vec![maid(&dir, "1.0.0-a", true)],
                vec!["x: shape not understood".into()]
            ),
            Reuse::Install(Why::NotUnderstood(_))
        ));
    }

    #[test]
    fn a_plugin_named_maid_from_another_marketplace_is_not_maids() {
        let dir = TempDir::new().unwrap();
        let mut other = maid(&dir, "1.0.0-a", true);
        other.from = Some(Origin {
            marketplace: "elsewhere".into(),
            ..Origin::default()
        });
        assert_eq!(
            check(&Shell(vec![other], vec![]), "1.0.0-a").unwrap(),
            Reuse::Install(Why::NotInstalled)
        );
    }
}
