//! Claude Code's transcripts as a session source: one JSONL file per session,
//! each sub-agent's under `<session>/subagents/`. Claude Code calls the line
//! format internal, so lines are read as plain JSON values: a line that is
//! not JSON is counted, and `packer` skips one of a shape it does not know.

use crate::packer::pack_lines;
use anyhow::{anyhow, bail, Context, Result};
use infusion::call::Where;
use infusion::experience::source::{Located, SessionSource};
use infusion::experience::{Bundle, Who};
use infusion::expression::delivery::check_id;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use zombie::claude_config::project_dir_name;

pub const DEFAULT: &str = "claude-code";

pub struct Transcripts {
    pub projects: Option<PathBuf>,
}

impl SessionSource for Transcripts {
    fn name(&self) -> &'static str {
        DEFAULT
    }

    fn locate(&self, session: Option<&str>, at: &Where) -> Result<Located> {
        session.map(|s| check_id("session id", s)).transpose()?;
        let transcript = match (at.transcript.as_deref(), session) {
            (Some(p), _) => self.inside(p, session)?,
            (None, Some(s)) => self.by_id(s)?,
            (None, None) => self.newest(at.cwd.as_deref())?,
        };
        let session = stem(&transcript)?;
        check_id("session id", &session)?;
        let subs = jsonl_in(&transcript.with_extension("").join("subagents"))?;
        Ok(Located { source: DEFAULT.into(), session, transcript, subs })
    }

    /// Sub-agents in their own files, and those inline as side chains.
    fn pack(&self, at: &Located) -> Result<Bundle> {
        let (lines, skipped) = read_lines(&at.transcript)?;
        let (side, main): (Vec<_>, Vec<_>) =
            lines.into_iter().partition(|(_, v)| v["isSidechain"] == true);
        let file = at.transcript.display().to_string();
        let mut bundle =
            Bundle { skipped_lines: skipped, ..pack_lines(&at.session, &file, main, Who::Person) };
        for sub in &at.subs {
            let (lines, skipped) = read_lines(sub)?;
            let b = pack_lines(&stem(sub)?, &sub.display().to_string(), lines, Who::Agent);
            bundle.sub_sessions.push(Bundle { skipped_lines: skipped, ..b });
        }
        let mut chains: BTreeMap<String, Vec<(usize, Value)>> = BTreeMap::new();
        for (n, v) in side {
            chains
                .entry(v["agentId"].as_str().unwrap_or("sidechain").into())
                .or_default()
                .push((n, v));
        }
        let inline =
            chains.into_iter().map(|(agent, lines)| pack_lines(&agent, &file, lines, Who::Agent));
        bundle.sub_sessions.extend(inline);
        Ok(bundle)
    }
}

/// Each JSON line with its number, and how many lines were not JSON.
fn read_lines(path: &Path) -> Result<(Vec<(usize, Value)>, usize)> {
    let text =
        fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    let lines = text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty());
    let parsed: Vec<(usize, Option<Value>)> =
        lines.map(|(n, l)| (n + 1, serde_json::from_str(l).ok())).collect();
    let skipped = parsed.iter().filter(|(_, v)| v.is_none()).count();
    Ok((parsed.into_iter().filter_map(|(n, v)| Some((n, v?))).collect(), skipped))
}

impl Transcripts {
    fn root(&self) -> Result<&Path> {
        self.projects
            .as_deref()
            .ok_or_else(|| anyhow!("no Claude Code dir: HOME and CLAUDE_CONFIG_DIR unset"))
    }

    /// Only a regular file `<session>.jsonl` inside the projects dir.
    fn inside(&self, p: &Path, session: Option<&str>) -> Result<PathBuf> {
        let at = self.root()?;
        let root = fs::canonicalize(at)
            .with_context(|| format!("no Claude Code projects dir at {}", at.display()))?;
        let real =
            fs::canonicalize(p).with_context(|| format!("no transcript at {}", p.display()))?;
        if !real.starts_with(&root) || !fs::metadata(&real)?.is_file() {
            bail!("{} is not a transcript under {}", p.display(), root.display());
        }
        match session {
            Some(s) if real.file_name().and_then(|n| n.to_str()) != Some(&format!("{s}.jsonl")) => {
                bail!("{} is not session {s}'s transcript", p.display())
            }
            _ => Ok(real),
        }
    }

    fn by_id(&self, session: &str) -> Result<PathBuf> {
        let root = self.root()?;
        let mut dirs = infusion::files::list(root)?;
        dirs.sort();
        let found =
            dirs.into_iter().map(|d| d.join(format!("{session}.jsonl"))).find(|f| f.is_file());
        found.ok_or_else(|| anyhow!("no transcript for session {session} under {}", root.display()))
    }

    fn newest(&self, cwd: Option<&Path>) -> Result<PathBuf> {
        let cwd = cwd
            .and_then(Path::to_str)
            .ok_or_else(|| anyhow!("name the session, or the working dir it ran in"))?;
        let root = self.root()?;
        let modified = |f: PathBuf| Some((fs::metadata(&f).ok()?.modified().ok()?, f));
        let newest =
            jsonl_in(&root.join(project_dir_name(cwd)))?.into_iter().filter_map(modified).max();
        newest
            .map(|(_, f)| f)
            .ok_or_else(|| anyhow!("no transcript for {cwd} under {}", root.display()))
    }
}

fn stem(p: &Path) -> Result<String> {
    let name = p.file_stem().and_then(|s| s.to_str());
    name.map(str::to_string).ok_or_else(|| anyhow!("{} has no name", p.display()))
}

fn jsonl_in(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = infusion::files::list(dir)?;
    out.retain(|p| p.extension().is_some_and(|x| x == "jsonl") && p.is_file());
    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packer::SKILL_BODY;
    use infusion::experience::Struggle;
    use tempfile::TempDir;

    use crate::fixtures::SESSION as S;

    /// A call that names the transcript, as an end event does.
    fn at_path(p: &Path) -> Where {
        Where { transcript: Some(p.to_path_buf()), ..Where::default() }
    }

    /// A call that names only the folder it runs in.
    fn at_cwd(cwd: &str) -> Where {
        Where { cwd: Some(PathBuf::from(cwd)), ..Where::default() }
    }

    fn fixture() -> (TempDir, Transcripts) {
        let dir = TempDir::new().unwrap();
        let root = crate::fixtures::claude_projects(dir.path());
        (dir, Transcripts { projects: Some(root) })
    }

    fn packed() -> Bundle {
        let (_d, c) = fixture();
        let at = c.locate(Some(S), &Where::default()).unwrap();
        c.pack(&at).unwrap()
    }

    #[test]
    fn the_persons_words_and_the_agents_text_are_said() {
        let b = packed();
        let person: Vec<&str> =
            b.said.iter().filter(|e| e.who == Who::Person).map(|e| e.text.as_str()).collect();
        assert_eq!(
            person,
            [
                "add a --upper flag to greet.sh",
                "no, use tr, not sed: we never use sed in these scripts",
                "new rule: no em dashes in commit messages",
                "<command-name>/compact</command-name>",
            ]
        );
        assert!(b
            .said
            .iter()
            .any(|e| e.who == Who::Agent && e.text.contains("I'll read greet.sh")));
    }

    #[test]
    fn skill_bodies_hook_context_and_compaction_are_told() {
        let b = packed();
        let kinds: Vec<&str> = b.told.iter().filter_map(|e| e.kind.as_deref()).collect();
        assert_eq!(
            kinds,
            [
                "hook_additional_context",
                "skill",
                "skill",
                "command output",
                "compaction",
                "compaction"
            ]
        );
        assert!(b.told[2].text.starts_with(SKILL_BODY));
        assert_eq!(b.told[3].who, Who::Tool, "a command's output is not the person's");
        assert!(b.told.iter().enumerate().all(|(i, e)| i == 3 || e.who == Who::Told));
    }

    #[test]
    fn tool_calls_are_did_with_their_results_and_paths_touched() {
        let b = packed();
        let tools: Vec<&str> = b.did.iter().map(|d| d.tool.as_str()).collect();
        assert_eq!(tools, ["Read", "Edit", "Skill", "Bash", "Bash", "WebFetch", "Agent"]);
        assert_eq!(b.did[0].result.as_ref().unwrap().text, "1\techo \"hello $1\"\n");
        assert_eq!(b.did[0].result.as_ref().unwrap().who, Who::Tool);
        assert_eq!(b.touched, ["/work/greet.sh", "https://example.org/style-guide"]);
    }

    #[test]
    fn interrupts_refusals_errors_and_a_repeated_failing_call_are_friction() {
        let b = packed();
        let kinds: Vec<(Struggle, Option<&str>)> =
            b.friction.iter().map(|f| (f.kind, f.tool.as_deref())).collect();
        assert_eq!(
            kinds,
            [
                (Struggle::Refusal, Some("Edit")),
                (Struggle::Interrupt, None),
                (Struggle::Error, Some("Bash")),
                (Struggle::Retry, Some("Bash")),
                (Struggle::Error, Some("Bash")),
            ]
        );
        let failed: Vec<&str> =
            b.did.iter().filter(|d| d.failed).map(|d| d.tool.as_str()).collect();
        assert_eq!(failed, ["Edit", "Bash", "Bash"], "the call keeps that it failed");
    }

    #[test]
    fn sub_agents_in_their_own_files_and_inline_become_sub_sessions() {
        let b = packed();
        let subs: Vec<&str> = b.sub_sessions.iter().map(|s| s.session.as_str()).collect();
        assert_eq!(subs, ["agent-a1b2c3", "old-side"]);
        assert_eq!(b.sub_sessions[0].did[0].tool, "Grep");
        assert!(
            b.sub_sessions.iter().all(|s| s.said.iter().all(|e| e.who == Who::Agent)),
            "a sub-agent's prompt is its dispatcher's, not the person's"
        );
        assert!(b.sub_sessions[1].said[0].text.contains("side chain"));
        assert!(
            !b.said.iter().any(|e| e.text.contains("side chain")),
            "inline side chains leave the main session"
        );
    }

    #[test]
    fn unknown_types_are_skipped_and_broken_lines_counted() {
        let b = packed();
        assert_eq!(b.skipped_lines, 1);
        assert!(!b.told.iter().any(|e| e.text.contains("snapshot")));
    }

    #[test]
    fn a_session_is_found_by_its_end_event_path_by_id_or_as_the_newest_for_a_dir() {
        let (d, c) = fixture();
        let path = c.root().unwrap().join(format!("-work/{S}.jsonl"));
        let by_path = c.locate(None, &at_path(&path)).unwrap();
        assert_eq!(by_path.session, S);
        assert_eq!(by_path.subs.len(), 1);
        assert_eq!(c.locate(Some(S), &Where::default()).unwrap().transcript, path);
        let newest = c.locate(None, &at_cwd("/work")).unwrap();
        assert_eq!(newest.session, S);
        let outside = d.path().join(format!("{S}.jsonl"));
        fs::write(&outside, "").unwrap();
        assert!(c.locate(None, &at_path(&outside)).is_err());
        assert!(c.locate(Some("other"), &at_path(&path)).is_err());
        assert!(c.locate(Some("../x"), &Where::default()).is_err());
        assert!(c.locate(Some("nope"), &Where::default()).is_err());
        assert!(c.locate(None, &at_cwd("/elsewhere")).is_err());
    }

    /// Lines of Claude Code's own bookkeeping, as 2.1.329 writes them every
    /// turn, `size` bytes or a little over.
    fn bookkeeping(size: usize) -> String {
        let pad = "x".repeat(4_000);
        let kinds = [
            serde_json::json!({"type": "api-request-blob", "sessionId": S, "hash": "h",
                "message": {"role": "user", "content": [{"type": "text", "text": pad}]}}),
            serde_json::json!({"type": "api-request-shape", "sessionId": S,
                "shape": {"system": [pad], "tools": []}}),
            serde_json::json!({"type": "attachment", "isSidechain": false,
                "attachment": {"type": "prompt_snapshot", "systemPrompt": [pad]}}),
            serde_json::json!({"type": "attachment", "isSidechain": false,
                "attachment": {"type": "skill_listing", "content": pad}}),
        ];
        let mut out = String::new();
        for line in kinds.iter().cycle() {
            if out.len() >= size {
                break;
            }
            out.push_str(&format!("{line}\n"));
        }
        out
    }

    fn conversation(text: &str) -> u64 {
        let dir = TempDir::new().unwrap();
        let root = dir.path().join("projects");
        let t = root.join(format!("-work/{S}.jsonl"));
        fs::create_dir_all(t.parent().unwrap()).unwrap();
        fs::write(&t, text).unwrap();
        let c = Transcripts { projects: Some(root) };
        let at = c.locate(Some(S), &Where::default()).unwrap();
        c.pack(&at).unwrap().conversation_bytes()
    }

    #[test]
    fn claude_codes_bookkeeping_is_no_conversation_and_what_was_said_and_done_is() {
        let book = bookkeeping(240_000);
        assert!(book.len() >= 240_000);
        assert_eq!(conversation(&book), 0, "bookkeeping counts nothing");
        let text = "y".repeat(240_000);
        let said = serde_json::json!({"type": "assistant", "message": {"role": "assistant",
            "content": [{"type": "text", "text": text}]}});
        assert_eq!(conversation(&format!("{book}{said}\n")), 240_000);
        let called = serde_json::json!({"type": "assistant", "message": {"role": "assistant",
            "content": [{"type": "tool_use", "id": "t1", "name": "Read", "input": {}}]}});
        let result = serde_json::json!({"type": "user", "message": {"role": "user",
            "content": [{"type": "tool_result", "tool_use_id": "t1", "content": text}]}});
        assert_eq!(
            conversation(&format!("{called}\n{book}{result}\n")),
            2 + 240_000,
            "a tool call's input and its result"
        );
    }

    #[test]
    fn the_packed_fixture_is_what_infusions_tests_read() {
        let (_d, c) = fixture();
        let at = c.locate(Some(S), &Where::default()).unwrap();
        let packed = serde_json::to_string_pretty(&c.pack(&at).unwrap()).unwrap();
        let here = packed.replace(&c.root().unwrap().display().to_string(), "/fixtures/claude");
        let shared =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../infusion/fixtures/session.json");
        let read = fs::read_to_string(&shared).unwrap();
        assert_eq!(
            here.trim(),
            read.trim(),
            "{} is not this packer's fixture session any more",
            shared.display()
        );
    }
}
