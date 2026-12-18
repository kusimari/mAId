//! Claude Code's transcript lines packed as an experience: what was said,
//! told, done, touched and struggled with. A line of a shape not known is
//! skipped.

use infusion::experience::{Bundle, Did, Entry, Friction, Struggle, Who};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};

const INTERRUPT: &str = "[Request interrupted by user";
const REJECTED: [&str; 2] = ["doesn't want to proceed with this tool use", "tool use was rejected"];
pub const SKILL_BODY: &str = "Base directory for this skill";
/// Text Claude Code puts in the person's turn that the person did not
/// write: a command's output, a background task's result, a reminder.
const COMMAND_OUTPUT: [&str; 6] = [
    "<local-command-stdout>",
    "<local-command-stderr>",
    "<bash-stdout>",
    "<bash-stderr>",
    "<task-notification>",
    "<system-reminder>",
];

struct Packer<'a> {
    file: &'a str,
    /// The person in a session; in a sub-agent, the agent that dispatched
    /// it, whose prompt may carry anything it read.
    user: Who,
    b: Bundle,
    touched: BTreeSet<String>,
    /// Each call by id: its place in `did`, and its tool and input.
    calls: HashMap<String, (usize, String)>,
    failed: HashSet<String>,
}

pub fn pack_lines(session: &str, file: &str, lines: Vec<(usize, Value)>, user: Who) -> Bundle {
    let b = Bundle {
        session: session.into(),
        source: crate::transcript::DEFAULT.into(),
        transcript: file.into(),
        ..Default::default()
    };
    let mut p = Packer {
        file,
        user,
        b,
        touched: BTreeSet::new(),
        calls: HashMap::new(),
        failed: HashSet::new(),
    };
    lines.iter().for_each(|(n, v)| p.line(*n, v));
    p.b.touched = p.touched.into_iter().collect();
    p.b
}

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(items) => {
            items.iter().filter_map(|i| i["text"].as_str()).collect::<Vec<_>>().join("\n")
        }
        _ => String::new(),
    }
}

impl Packer<'_> {
    fn entry(&self, n: usize, who: Who, kind: Option<&str>, text: String) -> Entry {
        Entry {
            at: format!("{}:{n}", self.file),
            who,
            kind: kind.map(str::to_string),
            text,
            truncated: false,
        }
    }

    /// Claude Code repeats some standing text on every turn; the first copy
    /// is what the agent was told.
    fn told(&mut self, n: usize, kind: &str, text: String) {
        if !self.b.told.iter().any(|e| e.kind.as_deref() == Some(kind) && e.text == text) {
            self.b.told.push(self.entry(n, Who::Told, Some(kind), text));
        }
    }

    fn struggle(&mut self, n: usize, kind: Struggle, tool: Option<String>, text: String) {
        let at = format!("{}:{n}", self.file);
        self.b.friction.push(Friction { at, kind, tool, text, truncated: false });
    }

    /// Only `user` and `assistant` lines are said or done, which is what
    /// drift counts: Claude Code's own entries pack as told or not at all.
    fn line(&mut self, n: usize, v: &Value) {
        match (v["type"].as_str(), v["subtype"].as_str()) {
            (Some("user"), _) => self.user(n, v),
            (Some("assistant"), _) => self.assistant(n, &v["message"]["content"]),
            (Some("system"), Some("compact_boundary")) => {
                self.told(n, "compaction", "compacted".into())
            }
            (Some("system"), _) => Some(text_of(&v["content"]))
                .filter(|t| !t.is_empty())
                .into_iter()
                .for_each(|t| self.told(n, "system", t)),
            (Some("attachment"), _) => {
                let a = &v["attachment"];
                let texts = [&a["content"], &a["text"], &a["stdout"]].map(text_of);
                let t = texts.into_iter().find(|t| !t.is_empty()).unwrap_or_else(|| a.to_string());
                self.told(n, a["type"].as_str().unwrap_or("attachment"), t);
            }
            _ => {}
        }
    }

    fn user(&mut self, n: usize, v: &Value) {
        let content = &v["message"]["content"];
        if v["isCompactSummary"] == true {
            return self.told(n, "compaction", text_of(content));
        }
        let blocks = match content {
            Value::String(s) => vec![json!({"type": "text", "text": s})],
            Value::Array(a) => a.clone(),
            _ => vec![],
        };
        for block in blocks {
            match block["type"].as_str() {
                Some("text") => self.user_text(
                    n,
                    v["isMeta"] == true,
                    block["text"].as_str().unwrap_or_default(),
                ),
                Some("tool_result") => self.result(n, &block),
                _ => {}
            }
        }
    }

    fn user_text(&mut self, n: usize, meta: bool, t: &str) {
        let t = t.to_string();
        if meta {
            let kind = if t.starts_with(SKILL_BODY) { "skill" } else { "meta" };
            self.told(n, kind, t);
        } else if t.starts_with(INTERRUPT) {
            self.struggle(n, Struggle::Interrupt, None, t);
        } else if COMMAND_OUTPUT.iter().any(|m| t.starts_with(m)) {
            // In the person's turn, but tool content, not their words.
            let e = self.entry(n, Who::Tool, Some("command output"), t);
            self.b.told.push(e);
        } else {
            let e = self.entry(n, self.user, None, t);
            self.b.said.push(e);
        }
    }

    fn result(&mut self, n: usize, block: &Value) {
        let text = text_of(&block["content"]);
        let call = block["tool_use_id"].as_str().and_then(|id| self.calls.get(id)).cloned();
        if block["is_error"] == true {
            let kind = if REJECTED.iter().any(|r| text.contains(r)) {
                Struggle::Refusal
            } else {
                Struggle::Error
            };
            let tool = call.as_ref().map(|(i, _)| self.b.did[*i].tool.clone());
            if let Some((i, key)) = &call {
                self.failed.insert(key.clone());
                self.b.did[*i].failed = true;
            }
            self.struggle(n, kind, tool, text.clone());
        }
        match call {
            Some((i, _)) => self.b.did[i].result = Some(self.entry(n, Who::Tool, None, text)),
            // A result whose call is not in this file still counts as tool content.
            None => self.b.told.push(self.entry(n, Who::Tool, Some("tool result"), text)),
        }
    }

    fn assistant(&mut self, n: usize, content: &Value) {
        let Value::Array(blocks) = content else {
            let t = text_of(content);
            return if !t.is_empty() {
                self.b.said.push(self.entry(n, Who::Agent, None, t))
            };
        };
        for block in blocks {
            match (block["type"].as_str(), block["text"].as_str()) {
                (Some("text"), Some(t)) if !t.trim().is_empty() => {
                    self.b.said.push(self.entry(n, Who::Agent, None, t.into()))
                }
                (Some("tool_use"), _) => self.call(n, block),
                _ => {}
            }
        }
    }

    fn call(&mut self, n: usize, block: &Value) {
        let tool = block["name"].as_str().unwrap_or("?").to_string();
        let input = &block["input"];
        let paths =
            ["file_path", "path", "notebook_path", "url"].iter().filter_map(|k| input[*k].as_str());
        self.touched.extend(paths.map(str::to_string));
        if let (true, Some(s)) = (tool == "Skill", input["skill"].as_str()) {
            self.told(n, "skill", format!("loaded skill {s}"));
        }
        let key = format!("{tool} {input}");
        if self.failed.contains(&key) {
            self.struggle(n, Struggle::Retry, Some(tool.clone()), input.to_string());
        }
        if let Some(id) = block["id"].as_str() {
            self.calls.insert(id.into(), (self.b.did.len(), key));
        }
        let at = format!("{}:{n}", self.file);
        self.b.did.push(Did {
            at,
            tool,
            input: input.to_string(),
            truncated: false,
            result: None,
            failed: false,
        });
    }
}
