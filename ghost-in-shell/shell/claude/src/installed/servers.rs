//! The MCP servers Claude Code runs: registered for the user, for this
//! project, or in the project's own `.mcp.json` once the person approved
//! it.

use super::records::json;
use ghost::installed::{Kind, Registration, Unit};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

/// Kept in place of an env value a registration holds as written: a
/// literal can be a secret, which the ghost never holds, so it is not read
/// past here, nor kept in the cache.
pub const NOT_KEPT: &str = "(a literal, not kept)";

/// One name at several scopes is the one Claude Code runs: local, then
/// project, then user.
pub fn of(global: &Value, settings: &[Value], project: Option<&Path>) -> Vec<Unit> {
    let mut by_name: BTreeMap<String, Unit> = BTreeMap::new();
    let mut put = |units: Vec<Unit>| by_name.extend(units.into_iter().map(|u| (u.name.clone(), u)));
    put(registered(&global["mcpServers"]));
    if let Some(p) = project {
        let local = &global["projects"][p.display().to_string()];
        // An unapproved project server is not what Claude Code runs, so it
        // leaves a user server of its name standing.
        put(shared(p, local, settings).into_iter().filter(|u| u.enabled).collect());
        put(registered(&local["mcpServers"]));
    }
    by_name.into_values().collect()
}

/// The project's `.mcp.json` servers, each on once approved. Approval is
/// the person's: the user's settings, the project's local ones and Claude's
/// own state, never the settings a repo commits for itself.
fn shared(p: &Path, local: &Value, settings: &[Value]) -> Vec<Unit> {
    let personal: Vec<&Value> = [settings.first(), settings.get(2)].into_iter().flatten().collect();
    let all = personal.iter().any(|s| s["enableAllProjectMcpServers"] == true);
    let on: Vec<String> = personal
        .iter()
        .flat_map(|s| strings(&s["enabledMcpjsonServers"]))
        .chain(strings(&local["enabledMcpjsonServers"]))
        .collect();
    let off = strings(&local["disabledMcpjsonServers"]);
    let mut units = registered(&json(&p.join(".mcp.json"))["mcpServers"]);
    units
        .iter_mut()
        .for_each(|u| u.enabled = (all || on.contains(&u.name)) && !off.contains(&u.name));
    units
}

fn registered(servers: &Value) -> Vec<Unit> {
    let unit = |(name, s): (&String, &Value)| {
        let mut u = Unit::new(Kind::Mcp, name.clone());
        let env = s["env"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k.clone(), kept(v.as_str()?))));
        u.registration = s["command"].as_str().map(|command| Registration {
            command: command.into(),
            args: strings(&s["args"]),
            env: env.collect(),
        });
        u
    };
    servers.as_object().into_iter().flatten().map(unit).collect()
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect()
}

fn kept(v: &str) -> String {
    match v.starts_with("${") && v.ends_with('}') {
        true => v.into(),
        false => NOT_KEPT.into(),
    }
}
