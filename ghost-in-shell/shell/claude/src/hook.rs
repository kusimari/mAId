//! Claude Code's own input, turned into the call `infusion` takes. This file is
//! the only place that knows Claude's field names: everything behind it reads a
//! call, not a shell.

use anyhow::{bail, Result};
use infusion::call::{sub_session, Close, Where};
use infusion::experience::journal::Used;
use serde_json::Value;
use std::path::PathBuf;

#[derive(Debug, Default, PartialEq)]
pub struct Input {
    pub session: Option<String>,
    pub at: Where,
    pub prompt: Option<String>,
    pub close: Option<Close>,
    /// The input whole, for the entry point to read its own keys from:
    /// the reflector's findings and the person's decisions.
    pub own: Value,
    pub used: Option<Used>,
}

/// A value of another type than a string is refused rather than dropped,
/// since dropping it would answer for a call the carrier did not make.
const WHERE: [&str; 2] = ["transcript_path", "cwd"];

/// What Claude's JSON does not say is left unset; what it says in a shape
/// this shell cannot take is an error.
pub fn read(input: &Value) -> Result<Input> {
    let text = |k: &str| input.get(k).and_then(Value::as_str);
    let path = |k: &str| text(k).map(PathBuf::from);
    for k in WHERE {
        if !input[k].is_null() && text(k).is_none() {
            bail!("{k} must be a string (got {})", input[k]);
        }
    }
    let used = (text("hook_event_name") == Some("PostToolUse")).then(|| used(input)).flatten();
    Ok(Input {
        // A sub-agent's save is its session's, so it goes in that journal.
        session: match used {
            Some(_) => text("session_id").map(str::to_string),
            None => session(input),
        },
        at: Where { transcript: path("transcript_path"), cwd: path("cwd") },
        prompt: text("prompt").map(str::to_string),
        // Claude's end event carries its own reason (`other`, `clear`,
        // ...); that the session ended is what the mark keeps.
        close: match (text("hook_event_name"), text("reason")) {
            (Some("SessionEnd"), _) => Some(Close::End),
            (_, Some(r)) => Some(Close::Named(r.to_string())),
            (_, None) => None,
        },
        own: input.clone(),
        used,
    })
}

/// An MCP call as its server names it: `mcp__<server>__<tool>`, with
/// Claude's own `mcp_server.name` for the server when it gives one. A
/// plugin's server stays `plugin:<plugin>:<server>` there, so it never
/// passes for a server registered under `<server>`. A call answered with
/// an error made no save: Claude Code sends those to `PostToolUseFailure`
/// today, and this guard holds if it ever sends them here.
fn used(input: &Value) -> Option<Used> {
    let name = input["tool_name"].as_str()?.strip_prefix("mcp__")?;
    let (prefix, tool) = name.rsplit_once("__")?;
    if input["tool_response"]["isError"] == true {
        return None;
    }
    let server = input["mcp_server"]["name"].as_str().unwrap_or(prefix);
    let answer = match &input["tool_response"] {
        Value::String(s) => s.clone(),
        Value::Array(parts) => {
            parts.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n")
        }
        other => other.to_string(),
    };
    Some(Used {
        server: server.into(),
        tool: tool.into(),
        input: input["tool_input"].clone(),
        answer,
    })
}

/// With an `agent_id`, the sub-session's own id.
fn session(input: &Value) -> Option<String> {
    let session = input.get("session_id")?.as_str()?;
    match input.get("agent_id").and_then(Value::as_str) {
        None => Some(session.to_string()),
        Some(agent) => Some(sub_session(session, agent)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::Path;

    #[test]
    fn the_session_comes_from_the_input_and_a_sub_agent_gets_its_own() {
        let from = |v: Value| read(&v).unwrap().session;
        assert_eq!(from(json!({"session_id": "s1"})).as_deref(), Some("s1"));
        assert_eq!(from(json!({"session_id": "s1", "agent_id": "a7"})).as_deref(), Some("s1.a7"));
        let long = from(json!({"session_id": "s1", "agent_id": "x/".repeat(80)})).unwrap();
        assert!(long.starts_with("s1.a-"), "{long}");
        assert_eq!(from(json!({"agent_id": "a7"})), None);
        assert_eq!(from(json!({"session_id": 3})), None);
        assert_eq!(from(Value::Null), None);
    }

    #[test]
    fn a_start_a_prompt_and_an_end_event_each_read_as_the_call_they_are() {
        let start = read(&json!({"session_id": "s", "hook_event_name": "SessionStart",
            "source": "startup", "cwd": "/work"}))
        .unwrap();
        assert_eq!(start.at.cwd.as_deref(), Some(Path::new("/work")));
        assert_eq!((start.prompt, start.close), (None, None));
        let turn = read(&json!({"session_id": "s", "prompt": "deploy", "cwd": "/work"})).unwrap();
        assert_eq!(turn.prompt.as_deref(), Some("deploy"));
        let end = read(&json!({"session_id": "s", "hook_event_name": "SessionEnd",
            "reason": "other", "transcript_path": "/t/s.jsonl"}))
        .unwrap();
        assert_eq!(end.close, Some(Close::End));
        assert_eq!(end.at.transcript.as_deref(), Some(Path::new("/t/s.jsonl")));
        let close = read(&json!({"reason": "reflect"})).unwrap();
        assert_eq!(close.close, Some(Close::Named("reflect".into())));
    }

    #[test]
    fn an_after_tool_call_reads_as_what_was_used_in_the_root_session() {
        let got = read(&json!({"session_id": "s", "agent_id": "a7",
            "hook_event_name": "PostToolUse", "tool_name": "mcp__personal-memory__memory_create",
            "tool_input": {"path": "/memories/a.md"},
            "tool_response": [{"type": "text", "text": "done"}, {"type": "text", "text": "ok"}],
            "mcp_server": {"name": "personal-memory", "source": "user"}}))
        .unwrap();
        assert_eq!(got.session.as_deref(), Some("s"));
        let u = got.used.unwrap();
        assert_eq!((u.server.as_str(), u.tool.as_str()), ("personal-memory", "memory_create"));
        assert_eq!(
            (u.input["path"].as_str(), u.answer.as_str()),
            (Some("/memories/a.md"), "done\nok")
        );
        let plugin = read(&json!({"hook_event_name": "PostToolUse",
            "tool_name": "mcp__plugin_kit_notes__note_add", "tool_response": "fine",
            "mcp_server": {"name": "plugin:kit:notes"}}))
        .unwrap()
        .used
        .unwrap();
        assert_eq!(
            (plugin.server.as_str(), plugin.tool.as_str()),
            ("plugin:kit:notes", "note_add")
        );
        let failed = json!({"hook_event_name": "PostToolUse", "tool_name": "mcp__mem__x",
            "tool_response": {"isError": true, "content": []}});
        assert!(read(&failed).unwrap().used.is_none(), "an error made no save");
        let bare = json!({"hook_event_name": "PostToolUse", "tool_name": "mcp__mem__x"});
        assert_eq!(read(&bare).unwrap().used.unwrap().server, "mem");
        let own = json!({"hook_event_name": "PostToolUse", "tool_name": "Write"});
        assert!(read(&own).unwrap().used.is_none());
    }

    #[test]
    fn the_input_is_passed_through_whole_for_the_entry_point_to_read() {
        let input = json!({"session_id": "s", "cwd": "/w", "decide": "ok", "remove": [2]});
        assert_eq!(read(&input).unwrap().own, input);
    }

    /// A location of another type is refused, so a call that named one
    /// badly is never answered as a call that named none.
    #[test]
    fn a_location_that_is_not_a_string_is_refused() {
        for k in WHERE {
            let e = read(&json!({ k: 5 })).unwrap_err();
            assert!(e.to_string() == format!("{k} must be a string (got 5)"), "{e}");
        }
        assert!(read(&json!({"cwd": Value::Null})).unwrap().at.cwd.is_none());
        assert!(
            read(&json!({"session_id": 3})).is_ok(),
            "an id that is not a string names no session"
        );
    }

    /// infusion knows no shell: it never names one of Claude's own fields
    /// and takes no CLI crate. This shell is where both belong.
    #[test]
    fn infusion_names_no_field_of_this_shell_and_no_cli_crate() {
        let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../infusion");
        // Each as it would be written to read the field, so a test's
        // own name is not a hit.
        let claude = [
            "\"session_id\"",
            "\"agent_id\"",
            "\"transcript_path\"",
            "\"hook_event_name\"",
            "\"SessionEnd\"",
            "[\"cwd\"]",
            "[\"prompt\"]",
            "[\"source\"]",
        ];
        let mut seen = 0;
        for file in rust_files(&crate_dir.join("src")) {
            let text = std::fs::read_to_string(&file).unwrap();
            seen += 1;
            for name in claude {
                assert!(
                    !text.contains(name),
                    "{} names {name}, which is this shell's",
                    file.display()
                );
            }
        }
        assert!(seen > 10, "only {seen} files read under infusion/src");
        let manifest = std::fs::read_to_string(crate_dir.join("Cargo.toml")).unwrap();
        assert!(!manifest.contains("clap"), "infusion depends on clap");
    }

    fn rust_files(dir: &Path) -> Vec<PathBuf> {
        let mut out = vec![];
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            match p.is_dir() {
                true => out.extend(rust_files(&p)),
                false if p.extension().is_some_and(|x| x == "rs") => out.push(p),
                false => {}
            }
        }
        out
    }
}
