//! The save journal: each call the session made to a memory's declared
//! write or delete tool, as the shell's after-tool hook saw it. Reflection
//! learns what went to memory from here, never from the memory's files.
//! See the initiative spec `harness-core`, "On Claude Code", "Close".

use crate::call::{Call, Infusion, Item};
use crate::expression::{clip, delivery::check_id};
use crate::files::append;
use anyhow::Result;
use ghost::config::Config;
use ghost::{BringIn, Ghost};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A tool call the shell made and what it answered: the server by the name
/// it is registered under, the tool by the name the server gives it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Used {
    pub server: String,
    pub tool: String,
    pub input: Value,
    pub answer: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Line {
    pub at: String,
    /// `<part>/<name>`.
    pub memory: String,
    #[serde(flatten)]
    pub used: Used,
}

impl Line {
    pub fn path(&self) -> Option<&str> {
        self.used.input["path"].as_str()
    }
}

/// The memory a call wrote to, when its tool is one the memory declares.
/// A memory's name is the one the shell registered it under, which the
/// shell runs one server for.
pub fn memory_of<'g>(ghost: &'g Ghost, used: &Used) -> Option<&'g BringIn> {
    ghost.bring_ins.iter().find(|b| {
        let d = b.declaration().filter(|_| b.is_memory() && b.name == used.server);
        d.is_some_and(|d| d.writes.contains(&used.tool) || d.delete.as_ref() == Some(&used.tool))
    })
}

/// Appends a call to the session's journal when it saved to a memory;
/// answers nothing, so the shell's tool call is never held up.
pub fn journal(ctx: &Infusion, call: &Call) -> Result<Vec<Item>> {
    let (Some(session), Some(used)) = (call.session.as_deref(), &call.used) else {
        return Ok(vec![]);
    };
    check_id("session id", session)?;
    let ghost = ctx.ghost(call.at.cwd.as_deref())?;
    let Some(memory) = memory_of(&ghost, used) else {
        return Ok(vec![]);
    };
    let line = Line {
        at: ghost::time::now(),
        memory: memory.id(),
        used: Used { answer: clip(&used.answer, crate::experience::CAP), ..used.clone() },
    };
    append(&ctx.config.journal(session), &serde_json::to_string(&line)?)?;
    Ok(vec![])
}

/// In the order the calls were made.
pub fn read(config: &Config, session: &str) -> Result<Vec<Line>> {
    check_id("session id", session)?;
    crate::files::lines(&config.journal(session))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{ctx, memory};
    use ghost::testing::Fixture;
    use serde_json::json;
    use tempfile::TempDir;

    fn used(server: &str, tool: &str) -> Used {
        Used {
            server: server.into(),
            tool: tool.into(),
            input: json!({"path": "/memories/a.md", "file_text": "x"}),
            answer: "y".repeat(1_000),
        }
    }

    fn world() -> (TempDir, Infusion) {
        let d = TempDir::new().unwrap();
        let mut m = memory("personal", "/store");
        m["writes"] = json!(["memory_create"]);
        m["delete"] = json!("memory_delete");
        Fixture::new(d.path()).server("me", "personal-memory", m);
        let c = ctx(d.path());
        (d, c)
    }

    fn call(u: Used) -> Call {
        Call { session: Some("s1".into()), used: Some(u), ..Call::default() }
    }

    #[test]
    fn a_declared_write_or_delete_is_journaled_and_nothing_else() {
        let (_d, c) = world();
        for u in [
            used("personal-memory", "memory_create"),
            used("personal-memory", "memory_view"),
            used("other", "memory_create"),
            used("personal-memory", "memory_delete"),
        ] {
            assert!(journal(&c, &call(u)).unwrap().is_empty());
        }
        let lines = read(&c.config, "s1").unwrap();
        let tools: Vec<&str> = lines.iter().map(|l| l.used.tool.as_str()).collect();
        assert_eq!(tools, ["memory_create", "memory_delete"]);
        assert_eq!(lines[0].memory, "me/personal-memory");
        assert_eq!(lines[0].path(), Some("/memories/a.md"));
        assert!(lines[0].used.answer.len() <= crate::experience::CAP);
        assert_eq!(lines[0].used.input["file_text"], "x", "the input is kept whole");
    }

    #[test]
    fn no_journal_reads_as_none_and_a_torn_line_is_left_out() {
        let (_d, c) = world();
        assert!(read(&c.config, "s1").unwrap().is_empty());
        journal(&c, &call(used("personal-memory", "memory_create"))).unwrap();
        append(&c.config.journal("s1"), "{\"at\": \"torn").unwrap();
        journal(&c, &call(used("personal-memory", "memory_create"))).unwrap();
        assert_eq!(read(&c.config, "s1").unwrap().len(), 2);
        assert!(read(&c.config, "../x").is_err());
    }
}
