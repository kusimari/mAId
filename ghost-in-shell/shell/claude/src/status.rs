//! Ghost status: the ghost's view of what Claude Code has installed; plain's
//! view is `just status`. See the initiative spec `harness-core`, "Plain and
//! ghost on Claude Code".

use crate::installed::Claude;
use anyhow::{Context, Result};
use ghost::environment::{self, Host, Readiness};
use plain::claude_config::ConfigDir;
use std::collections::BTreeSet;
use std::fmt;

#[derive(Debug)]
pub struct BringInLine {
    pub part: String,
    pub persona: Option<String>,
    pub name: String,
    pub readiness: Readiness,
}

#[derive(Debug, Default)]
pub struct BringIns {
    pub lines: Vec<BringInLine>,
    pub not_understood: Vec<String>,
}

/// Only parts that declare themselves: a part that declares nothing is
/// plain's business, reported by `just status`.
pub fn bring_ins(claude: &ConfigDir, host: &Host) -> Result<BringIns> {
    let ghost = ghost::Ghost::from(&Claude::at(claude.clone()), None)
        .context("cannot read what Claude Code has")?;
    let declared: BTreeSet<&str> = ghost
        .personas
        .iter()
        .filter(|p| p.declared)
        .map(|p| p.part.as_str())
        .collect();
    let lines = ghost
        .bring_ins
        .iter()
        .filter(|b| declared.contains(b.part.as_str()))
        .map(|b| BringInLine {
            part: b.part.clone(),
            persona: b.persona.clone(),
            name: b.name.clone(),
            readiness: environment::readiness(b, host),
        })
        .collect();
    Ok(BringIns {
        lines,
        not_understood: ghost.not_understood.clone(),
    })
}

impl fmt::Display for BringIns {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut part = None;
        for b in &self.lines {
            if part.is_none() {
                writeln!(f, "bring-ins")?;
            }
            if part != Some(&b.part) {
                match &b.persona {
                    Some(p) => writeln!(f, "  {} ({p})", b.part)?,
                    None => writeln!(f, "  {}", b.part)?,
                }
                part = Some(&b.part);
            }
            write!(f, "    {:<14} {}", b.readiness.label(), b.name)?;
            match b.readiness.why() {
                Some(why) => writeln!(f, " ({why})")?,
                None => writeln!(f)?,
            }
        }
        for n in &self.not_understood {
            writeln!(f, "not understood  {n}")?;
        }
        Ok(())
    }
}

pub fn status(s: &crate::install::Setup, here: &std::path::Path) -> Result<u8> {
    use crate::package::{version_in, PLUGIN_ID};
    println!("{}", s.profile().status());
    match version_in(&s.profile) {
        Some(v) => {
            let (on, scope) = crate::switch::state(&s.claude, here);
            let at = scope.map_or("no scope names it".into(), |sc| format!("at {sc}"));
            let on = if on { "on" } else { "off" };
            println!("plugin   {PLUGIN_ID} {v}: {on} here ({at})");
        }
        None => println!("plugin   {PLUGIN_ID} not installed (run: just ghost install)"),
    }
    let plain = crate::reuse::plain_plugin(&s.installed())?;
    match plain.as_ref().map(|u| (u, crate::reuse::version_of(u))) {
        Some((u, v)) => {
            let v = v.unwrap_or_else(|| "no version".into());
            match u.enabled {
                true => println!("plain    mAId's plugin {v}"),
                false => println!("plain    {} ({v})", crate::install::DISABLED),
            }
        }
        None => println!("plain    mAId's plugin not installed"),
    }
    if let Some(w) = crate::install::revision_warning(s)? {
        println!("{w}");
    }
    print!("{}", bring_ins(&s.claude, &Host::from_env())?);
    let pending = infusion::genome::pending(&s.config)?;
    let waiting = infusion::sleep::waiting(&s.config)?.len();
    println!("pending  {} decision(s) at {}", pending.count, pending.at);
    println!("sleeping {waiting} session(s) waiting to be reflected on");
    Ok(0)
}
