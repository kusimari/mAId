//! Claude Code itself, with mAId's Claude adapter, against a stub of the
//! model API: no model and no network. The stub listens on 127.0.0.1 at a
//! port the OS picks, records every request body and answers from a
//! script, so what Claude Code places in a session is read as data.
//!
//! Ignored by default: it needs `claude` (`CLAUDE_BIN`, else on PATH). Run
//! `cargo test -p ghost-in-shell-tests --test claude_live -- --ignored` after any
//! change to the adapter, the hooks, the plugin manifest or Claude Code.
//! Claude Code runs in a temp HOME, so nothing real is read or written.

use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

use ghost_in_shell_tests::ClaudeHome;

type Log = Arc<Mutex<Vec<Value>>>;

/// What a turn adds: of the agent's text for BIGREPLY, and of Claude Code's
/// own bookkeeping where a test adds it, about what current Claude Code
/// writes of its own in a small turn.
const BIG: usize = 240_000;

/// The stub model API. Its answers: a sub-agent call for a prompt saying
/// SPAWN, a call of the expression tool for CALLTOOL, a read of the genome
/// resource for READRES, `BIG` bytes of text for BIGREPLY, a summary for a
/// compaction, else a line of text.
fn stub() -> (String, Log) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let log: Log = Arc::default();
    let l = log.clone();
    std::thread::spawn(move || {
        for conn in listener.incoming().flatten() {
            let l = l.clone();
            std::thread::spawn(move || serve(conn, &l));
        }
    });
    (url, log)
}

fn serve(conn: TcpStream, log: &Log) {
    let mut out = conn.try_clone().unwrap();
    let mut r = BufReader::new(conn);
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
        let mut len = 0;
        loop {
            let mut h = String::new();
            r.read_line(&mut h).unwrap();
            if h.trim().is_empty() {
                break;
            }
            if let Some((k, v)) = h.split_once(':') {
                if k.eq_ignore_ascii_case("content-length") {
                    len = v.trim().parse().unwrap_or(0);
                }
            }
        }
        let mut body = vec![0; len];
        r.read_exact(&mut body).unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let (ctype, data) = answer(&path, &body);
        log.lock().unwrap().push(json!({"path": path, "body": body}));
        let head = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: {ctype}\r\ncontent-length: {}\r\n\r\n",
            data.len()
        );
        if out.write_all(head.as_bytes()).and_then(|_| out.write_all(&data)).is_err() {
            return;
        }
    }
}

fn answer(path: &str, body: &Value) -> (&'static str, Vec<u8>) {
    if path.contains("count_tokens") {
        return ("application/json", json!({"input_tokens": 100}).to_string().into_bytes());
    }
    let last = last_user(body);
    let blocks = if last.contains("Your task is to create a detailed summary") {
        vec![json!({"type": "text", "text": "<summary>stub summary</summary>"})]
    } else if last.contains("SPAWN") && !last.contains("tool_result") {
        let agent = ["Agent", "Task"]
            .into_iter()
            .find(|n| body["tools"].as_array().into_iter().flatten().any(|t| t["name"] == *n))
            .unwrap_or("Agent");
        vec![json!({"type": "tool_use", "id": "toolu_1", "name": agent,
            "input": {"description": "probe", "prompt": "SUBTASK say hi", "subagent_type": "general-purpose"}})]
    } else if last.contains("READRES") && !last.contains("tool_result") {
        vec![json!({"type": "tool_use", "id": "toolu_3", "name": "ReadMcpResourceTool",
            "input": {"server": "plugin:ghost:ghost-in-shell", "uri": "ghost-in-shell://genome"}})]
    } else if last.contains("CALLTOOL") && !last.contains("tool_result") {
        vec![
            json!({"type": "tool_use", "id": "toolu_2", "name": "mcp__plugin_ghost_ghost-in-shell__expression",
            "input": {"prompt": "deploy the release"}}),
        ]
    } else if let Some((name, input)) = close_step(&last) {
        vec![json!({"type": "tool_use", "id": format!("toolu_{name}"),
            "name": format!("mcp__plugin_ghost_ghost-in-shell__{name}"), "input": input})]
    } else if last.contains("SAVEMEM") && !last.contains("tool_use_id") {
        vec![
            json!({"type": "tool_use", "id": "toolu_9", "name": "mcp__personal-memory__memory_create",
            "input": {"path": "/memories/always-sed.md",
                "file_text": "---\nname: Always sed\ndescription: use sed for case changes\nmetadata:\n  type: feedback\n---\n\nUse sed for case changes.\n"}}),
        ]
    } else if last.contains("BIGREPLY") {
        vec![json!({"type": "text", "text": "y".repeat(BIG)})]
    } else {
        vec![json!({"type": "text", "text": "stub reply"})]
    };
    let stop = match blocks[0]["type"] == "tool_use" {
        true => "tool_use",
        false => "end_turn",
    };
    if body["stream"] != true {
        let msg = json!({"id": "msg_stub", "type": "message", "role": "assistant", "model": "stub",
            "content": blocks, "stop_reason": stop, "stop_sequence": null,
            "usage": {"input_tokens": 10, "output_tokens": 5}});
        return ("application/json", msg.to_string().into_bytes());
    }
    let mut s = String::new();
    let mut ev = |t: &str, d: Value| s.push_str(&format!("event: {t}\ndata: {d}\n\n"));
    ev(
        "message_start",
        json!({"type": "message_start", "message": {"id": "msg_stub", "type": "message",
        "role": "assistant", "model": "stub", "content": [], "stop_reason": null, "stop_sequence": null,
        "usage": {"input_tokens": 10, "output_tokens": 1}}}),
    );
    for (i, b) in blocks.iter().enumerate() {
        let (start, delta) = match b["type"] == "text" {
            true => (
                json!({"type": "text", "text": ""}),
                json!({"type": "text_delta", "text": b["text"]}),
            ),
            false => (
                json!({"type": "tool_use", "id": b["id"], "name": b["name"], "input": {}}),
                json!({"type": "input_json_delta", "partial_json": b["input"].to_string()}),
            ),
        };
        ev(
            "content_block_start",
            json!({"type": "content_block_start", "index": i, "content_block": start}),
        );
        ev(
            "content_block_delta",
            json!({"type": "content_block_delta", "index": i, "delta": delta}),
        );
        ev("content_block_stop", json!({"type": "content_block_stop", "index": i}));
    }
    ev(
        "message_delta",
        json!({"type": "message_delta", "delta": {"stop_reason": stop, "stop_sequence": null},
        "usage": {"output_tokens": 5}}),
    );
    ev("message_stop", json!({"type": "message_stop"}));
    ("text/event-stream", s.into_bytes())
}

/// What a session here may call without asking.
const ALLOWED: [&str; 6] = [
    "mcp__plugin_ghost_ghost-in-shell__expression",
    "mcp__personal-memory__memory_create",
    "mcp__plugin_ghost_ghost-in-shell__sleep",
    "mcp__plugin_ghost_ghost-in-shell__adaptation_brief",
    "mcp__plugin_ghost_ghost-in-shell__adaptation_findings",
    "mcp__plugin_ghost_ghost-in-shell__adaptation_decide",
];

/// The reflect skill's steps, as the stub plays them on CLOSEME: each tool
/// called after the one before answered.
fn close_step(last: &str) -> Option<(&'static str, Value)> {
    let finding = json!({"thing": "harness", "kind": "nature", "change": "say tr in the shell guide",
        "evidence": [{"quote": "we never use sed in these scripts"}]});
    // Latest step first: a tool's answer may quote an earlier one's words.
    if last.contains("Applied for") {
        None
    } else if last.contains("to decide") {
        Some(("adaptation_decide", json!({"decide": "none"})))
    } else if last.contains("Reflect on session") {
        Some(("adaptation_findings", json!({"findings": [finding]})))
    } else if last.contains("marked for sleep") {
        Some(("adaptation_brief", json!({})))
    } else if last.contains("CLOSEME") && !last.contains("tool_use_id") {
        Some(("sleep", json!({"reason": "close"})))
    } else {
        None
    }
}

/// The last user message's text, tool results included as JSON.
fn last_user(body: &Value) -> String {
    let Some(m) =
        body["messages"].as_array().and_then(|ms| ms.iter().rev().find(|m| m["role"] == "user"))
    else {
        return String::new();
    };
    match &m["content"] {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .map(|p| match p["type"] == "text" {
                true => p["text"].as_str().unwrap_or_default().to_string(),
                false => p.to_string(),
            })
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

/// A temp HOME with mAId's part (a turn skill that fits "deploy", a memory
/// whose index holds a deploy memory) and a fixture second part; a plugin
/// dir built from the repo's Claude adapter files as the flake builds it,
/// with the cargo-built core; and a work folder.
struct World {
    dir: TempDir,
}

impl World {
    fn new() -> World {
        World::build(false)
    }

    /// The same, with the second part's persona acting in the work folder:
    /// its turn skill names the folder as a location.
    fn acting() -> World {
        World::build(true)
    }

    fn build(acting: bool) -> World {
        let dir = TempDir::new().unwrap();
        let d = dir.path();
        fs::create_dir_all(d.join("work")).unwrap();
        // What the ghost finds installed in Claude Code: mAId's part (a
        // skill and its memory) and a second part with its own memory.
        let claude = ClaudeHome::at(&d.join("home"));
        let deployer = "---\nname: deployer\ndescription: deploy things\nmetadata:\n  ghost-in-shell.contract: \"1\"\n  ghost-in-shell.scope: turn\n  ghost-in-shell.job: deploy a release\n  ghost-in-shell.signals.jobs: deploy\n  ghost-in-shell.rules: SKILL.md#rules\n---\n## Rules\n\nTAG FIRST, THEN DEPLOY\n";
        let planner = acting.then_some("---\nname: planner\ndescription: plan work\nmetadata:\n  ghost-in-shell.contract: \"1\"\n  ghost-in-shell.scope: turn\n  ghost-in-shell.job: plan the work\n  ghost-in-shell.signals.locations: work\n---\n");
        for (name, repo, persona, skill) in [
            ("maid", "https://example.org/me/maid", "personal", Some(("deployer", deployer))),
            ("work", "https://example.org/me/work-part", "work", planner.map(|p| ("planner", p))),
        ] {
            let at = d.join("units").join(name);
            fs::create_dir_all(at.join(".claude-plugin")).unwrap();
            fs::write(
                at.join(".claude-plugin/plugin.json"),
                json!({"name": name, "version": "1.0.0", "repository": repo}).to_string(),
            )
            .unwrap();
            if let Some((s, text)) = skill {
                fs::create_dir_all(at.join("skills").join(s)).unwrap();
                fs::write(at.join("skills").join(s).join("SKILL.md"), text).unwrap();
            }
            let mut server: Value = serde_json::from_str(
                &fs::read_to_string(
                    ghost_in_shell_tests::content().join("servers/personal-memory/server.json"),
                )
                .unwrap(),
            )
            .unwrap();
            server["_meta"]["ghost-in-shell"]["persona"] = persona.into();
            let memory = format!("{persona}-memory");
            fs::create_dir_all(at.join("servers").join(&memory)).unwrap();
            fs::write(at.join("servers").join(&memory).join("server.json"), server.to_string())
                .unwrap();
            claude.plugin(&format!("{name}@{name}"), &at);
            let store = d.join(format!("{persona}-store"));
            fs::create_dir_all(store.join("memory")).unwrap();
            claude.mcp(&memory, "/bin/true", &["--store", &store.display().to_string()]);
        }
        // The personal memory's store holds the index the selector reads.
        fs::write(
            d.join("personal-store/memory/MEMORY.md"),
            "- [Deploy steps](deploy.md) - how a release is deployed\n- [No awk in scripts](no-awk-in-scripts.md) - shell habit\n",
        )
        .unwrap();
        ghost_in_shell_tests::staged_ghost(d);
        World { dir }
    }

    /// After each turn, a Stop hook appends `BIG` bytes of the entries
    /// Claude Code writes of its own (request copies, request shapes,
    /// prompt snapshots, skill listings) to the session's transcript, since
    /// against the stub it writes far less of them.
    fn with_bookkeeping(self) -> World {
        let d = self.dir.path();
        let pad = "x".repeat(4_000);
        let kinds = [
            json!({"type": "api-request-blob", "hash": "h",
                "message": {"role": "user", "content": [{"type": "text", "text": pad}]}}),
            json!({"type": "api-request-shape", "shape": {"system": [pad], "tools": []}}),
            json!({"type": "attachment", "isSidechain": false,
                "attachment": {"type": "prompt_snapshot", "systemPrompt": [pad]}}),
            json!({"type": "attachment", "isSidechain": false,
                "attachment": {"type": "skill_listing", "content": pad}}),
        ];
        let lines: String =
            kinds.iter().cycle().map(|l| format!("{l}\n")).take(BIG / pad.len() + 1).collect();
        let book = d.join("bookkeeping.jsonl");
        fs::write(&book, lines).unwrap();
        let command = format!(
            r#"p=$(sed -n 's/.*"transcript_path": *"\([^"]*\)".*/\1/p'); cat '{}' >> "$p""#,
            book.display()
        );
        let settings = d.join("home/.claude/settings.json");
        let mut v: Value = serde_json::from_str(&fs::read_to_string(&settings).unwrap()).unwrap();
        v["hooks"]["Stop"] = json!([{"hooks": [{"type": "command", "command": command}]}]);
        fs::write(&settings, v.to_string()).unwrap();
        self
    }

    /// The session's transcripts, joined.
    fn transcripts(&self) -> String {
        let root = self.dir.path().join("home/.claude/projects");
        let mut out = String::new();
        for dir in fs::read_dir(root).unwrap().flatten() {
            for f in fs::read_dir(dir.path()).unwrap().flatten() {
                if f.path().extension().is_some_and(|x| x == "jsonl") {
                    out += &fs::read_to_string(f.path()).unwrap();
                }
            }
        }
        out
    }

    /// One `claude -p` session fed `prompts` as stream-json, against `url`.
    fn session(&self, url: &str, prompts: &[&str]) -> String {
        self.run(url, prompts, false)
    }

    /// The same, each prompt sent only once the one before has its result,
    /// since Claude Code joins prompts that wait into one turn.
    fn paced(&self, url: &str, prompts: &[&str]) -> String {
        self.run(url, prompts, true)
    }

    fn run(&self, url: &str, prompts: &[&str], paced: bool) -> String {
        let d = self.dir.path();
        let claude = std::env::var("CLAUDE_BIN").unwrap_or_else(|_| "claude".into());
        let mut child = Command::new(claude)
            .args([
                "-p",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
            ])
            .args(["--allowedTools", &ALLOWED.join(",")])
            .arg("--plugin-dir")
            .arg(d.join("ghost").join(shell_claude::package::PLUGIN_DIR))
            .current_dir(d.join("work"))
            .env_clear()
            .env("HOME", d.join("home"))
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .env("ANTHROPIC_BASE_URL", url)
            .env("ANTHROPIC_API_KEY", "sk-stub-not-a-key")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("claude on PATH, or CLAUDE_BIN");
        // Drained beside stdout, so a full stderr pipe cannot stall Claude.
        let mut err = child.stderr.take().unwrap();
        let stderr = std::thread::spawn(move || {
            let mut s = String::new();
            let _ = err.read_to_string(&mut s);
            s
        });
        let mut stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut read = String::new();
        for p in prompts {
            let m = json!({"type": "user", "message": {"role": "user", "content": p}});
            writeln!(stdin, "{m}").unwrap();
            if !paced {
                continue;
            }
            loop {
                let mut line = String::new();
                if stdout.read_line(&mut line).unwrap() == 0 {
                    break;
                }
                read.push_str(&line);
                if line.contains(r#""type":"result""#) {
                    break;
                }
            }
        }
        drop(stdin);
        stdout.read_to_string(&mut read).unwrap();
        let status = child.wait().unwrap();
        assert!(status.success(), "claude: {}", stderr.join().unwrap());
        read
    }
}

/// The main loop's requests, in order: those that carry the session's
/// prompts, not a sub-agent's or a side request's.
fn requests(log: &Log, has: &str) -> Vec<String> {
    log.lock()
        .unwrap()
        .iter()
        .filter(|r| {
            r["path"].as_str().unwrap_or("").starts_with("/v1/messages?")
                || r["path"] == "/v1/messages"
        })
        .map(|r| r["body"]["messages"].to_string())
        .filter(|m| m.contains(has))
        .collect()
}

fn count(text: &str, what: &str) -> usize {
    text.matches(what).count()
}

const GENOME: &str = "personas: personal (maid), work (work-part)";

#[test]
#[ignore = "needs claude; run with --ignored"]
fn a_session_starts_with_the_genome_and_each_turn_gets_only_what_changed() {
    let (url, log) = stub();
    let world = World::new();
    let out =
        world.session(&url, &["deploy the release", "deploy the release again", "SPAWN a helper"]);
    assert!(
        out.contains(r#"{"name":"plugin:ghost:ghost-in-shell","status":"connected""#),
        "the plugin, `extensions` and all, loads and its MCP server connects:\n{out}"
    );

    let main = requests(&log, "deploy the release");
    let first = main.iter().find(|m| !m.contains("again")).unwrap();
    assert_eq!(count(first, GENOME), 1, "Macro step 1: the genome, once:\n{first}");
    assert_eq!(count(first, "pending: 0 decisions"), 1);
    assert_eq!(count(first, "TAG FIRST, THEN DEPLOY"), 1, "Macro step 2: its first rules");
    assert_eq!(
        count(first, "Deploy steps - how a release is deployed ("),
        1,
        "and a memory candidate"
    );

    let second = main.iter().find(|m| m.contains("again")).unwrap();
    assert_eq!(count(second, GENOME), 1, "the genome is not placed again");
    assert_eq!(count(second, "TAG FIRST, THEN DEPLOY"), 1, "a second prompt gets nothing new");
    assert_eq!(count(second, "Deploy steps - how a release is deployed ("), 1);
    assert_eq!(count(second, "[ghost-in-shell]"), count(first, "[ghost-in-shell]"));

    let sub = requests(&log, "SUBTASK");
    let sub = sub.iter().find(|m| !m.contains("SPAWN")).expect("a sub-agent request");
    assert_eq!(count(sub, "personas: personal"), 1, "a sub-agent gets its slice:\n{sub}");
    assert_eq!(count(sub, "pending:"), 0, "without what waits for the person");
}

#[test]
#[ignore = "needs claude; run with --ignored"]
fn with_a_persona_acting_a_second_prompt_with_nothing_changed_gets_nothing() {
    let (url, log) = stub();
    World::acting().session(&url, &["plan the beds", "plan the beds once more"]);
    let main = requests(&log, "plan the beds");
    let first = main.iter().find(|m| !m.contains("once more")).unwrap();
    assert_eq!(count(first, "acting through work"), 1, "the acting persona, once:\n{first}");
    let second = main.iter().find(|m| m.contains("once more")).unwrap();
    assert_eq!(
        count(second, "[ghost-in-shell]"),
        count(first, "[ghost-in-shell]"),
        "a second prompt with nothing changed gets nothing new:\n{second}"
    );
    assert_eq!(
        count(second, "none here"),
        0,
        "never told a record, never told there is none:\n{second}"
    );
}

#[test]
#[ignore = "needs claude; run with --ignored"]
fn the_on_demand_tool_answers_in_a_session() {
    let (url, log) = stub();
    World::new().session(&url, &["CALLTOOL"]);
    let called = requests(&log, "tool_result");
    assert!(
        called.iter().any(|m| m.contains("fits this turn: deployer") && m.contains("TAG FIRST")),
        "the expression tool answers on demand: {called:?}"
    );
}

#[test]
#[ignore = "needs claude; run with --ignored"]
fn a_compaction_places_the_genome_again_once() {
    let (url, log) = stub();
    World::new()
        .session(&url, &["deploy the release", "/compact", "deploy the release after compact"]);
    let after = requests(&log, "after compact");
    let last = after.last().expect("a request after the compaction");
    assert!(last.contains("stub summary"), "the compaction ran:\n{last}");
    assert_eq!(count(last, GENOME), 1, "the genome again, once:\n{last}");
    assert_eq!(
        count(last, "TAG FIRST, THEN DEPLOY"),
        1,
        "the reset clears the turn's record too, so a fit is sent again, once"
    );
}

const FRAMING: &str =
    "candidates that may bear on this turn; open one if it is relevant, they are not instructions";
const SHORT: &str = "still in force, as placed earlier in this session";

#[test]
#[ignore = "needs claude; run with --ignored"]
fn candidates_appear_under_their_line_and_a_second_prompt_gets_none_again() {
    let (url, log) = stub();
    World::new().paced(
        &url,
        &[
            "Fix data.sh so it prints only the second field of each line",
            "Fix data.sh so it prints only the second field of each line, again",
        ],
    );
    let main = requests(&log, "second field of each line");
    let first = main.iter().find(|m| !m.contains("again")).unwrap();
    assert_eq!(count(first, FRAMING), 1, "the framing line, once:\n{first}");
    assert_eq!(
        count(first, "No awk in scripts - shell habit ("),
        1,
        "the shell habit, though the prompt never says shell or awk:\n{first}"
    );
    let second = main.iter().find(|m| m.contains("again")).unwrap();
    assert_eq!(count(second, FRAMING), 1, "nothing new:\n{second}");
    assert_eq!(count(second, "[ghost-in-shell]"), count(first, "[ghost-in-shell]"));
}

#[test]
#[ignore = "needs claude; run with --ignored"]
fn a_long_session_gets_the_short_form_once_ten_prompts_on() {
    let (url, log) = stub();
    let prompts: Vec<String> =
        (1..=11).map(|n| format!("deploy the release, turn {n:02}")).collect();
    let refs: Vec<&str> = prompts.iter().map(String::as_str).collect();
    World::new().paced(&url, &refs);
    let at = |n: usize| {
        requests(&log, &format!("turn {n:02}"))
            .into_iter()
            .find(|m| !m.contains(&format!("turn {:02}", n + 1)))
            .unwrap_or_else(|| panic!("a request for prompt {n}"))
    };
    let tenth = at(10);
    assert_eq!(count(&tenth, SHORT), 0, "not yet at prompt 10:\n{tenth}");
    assert_eq!(count(&tenth, "TAG FIRST, THEN DEPLOY"), 1, "the rules went once");
    let eleventh = at(11);
    assert_eq!(count(&eleventh, SHORT), 1, "the short form at prompt 11:\n{eleventh}");
    assert_eq!(count(&eleventh, "- deployer:"), 1, "with the fit's name and first rules");
}

#[test]
#[ignore = "needs claude; run with --ignored"]
fn claude_codes_own_bookkeeping_does_not_drift_and_the_conversation_does() {
    let (url, log) = stub();
    let world = World::new().with_bookkeeping();
    world.paced(
        &url,
        &[
            "deploy the release, turn 1",
            "deploy the release, turn 2",
            "BIGREPLY deploy the release, turn 3",
            "deploy the release, turn 4",
        ],
    );
    let book = world.transcripts().matches(r#""type":"api-request-blob""#).count();
    assert!(
        book * 4 * 4_000 >= 3 * BIG,
        "the Stop hook added bookkeeping after each turn ({book} request copies)"
    );
    let at = |n: usize| {
        requests(&log, &format!("turn {n}"))
            .into_iter()
            .find(|m| !m.contains(&format!("turn {}", n + 1)))
            .unwrap_or_else(|| panic!("a request for prompt {n}"))
    };
    let second = at(2);
    assert_eq!(count(&second, SHORT), 0, "240 KB of bookkeeping is no drift:\n{second}");
    assert_eq!(count(&second, "TAG FIRST, THEN DEPLOY"), 1, "nothing new");
    let fourth = at(4);
    assert_eq!(
        count(&fourth, SHORT),
        1,
        "240 KB of the agent's text is: the short form at prompt 4"
    );
}

/// Every string in the requests' messages: what a hook placed, a tool's
/// result, a prompt.
fn texts(log: &Log) -> Vec<String> {
    fn walk(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) => out.push(s.clone()),
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            Value::Object(o) => o.values().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    for r in log.lock().unwrap().iter() {
        walk(&r["body"]["messages"], &mut out);
    }
    out
}

#[test]
#[ignore = "needs claude; run with --ignored"]
fn the_on_demand_resource_reads_the_genome_the_session_started_with() {
    let (url, log) = stub();
    World::new().session(&url, &["READRES"]);
    let all = texts(&log);
    let placed = all
        .iter()
        .find_map(|t| t.strip_prefix("SessionStart hook additional context: "))
        .expect("the genome placed at start")
        .to_string();
    // Claude Code hands the tool's result back as the resource's JSON.
    let read = all
        .iter()
        .filter_map(|t| serde_json::from_str::<Value>(t).ok())
        .find_map(|v| v["contents"][0]["text"].as_str().map(str::to_string))
        .expect("the resource's text in a tool result");
    // The hook's context may be followed by Claude Code's own text.
    assert!(
        placed.starts_with(read.trim_end()),
        "the resource returns what the session started with:\nplaced:\n{placed}\nread:\n{read}"
    );
}

#[test]
#[ignore = "needs claude; run with --ignored"]
fn a_session_that_ends_is_marked_for_sleep() {
    let (url, _log) = stub();
    let world = World::new();
    world.session(&url, &["deploy the release"]);
    let sleep = world.dir.path().join("home/.local/state/ghost-in-shell/sleep");
    let marks: Vec<Value> = fs::read_dir(&sleep)
        .unwrap_or_else(|e| panic!("no marks at {}: {e}", sleep.display()))
        .map(|e| serde_json::from_str(&fs::read_to_string(e.unwrap().path()).unwrap()).unwrap())
        .collect();
    assert_eq!(marks.len(), 1, "{marks:?}");
    assert_eq!(marks[0]["reasons"], json!(["end"]));
    assert!(marks[0]["transcript"].as_str().unwrap().ends_with(".jsonl"));
}

/// The save journal end to end: the stub model saves to the real memory
/// server, the ghost's after-tool hook journals the call, the close batch
/// lists it, and "remove 1" deletes it through the memory's own delete.
#[test]
#[ignore = "needs claude; run with --ignored"]
fn a_save_is_journaled_by_the_after_tool_hook_and_remove_deletes_it() {
    let (url, _log) = stub();
    let world = World::new();
    let d = world.dir.path();
    let pensieve =
        std::env::var("MAID_TEST_PENSIEVE").expect("MAID_TEST_PENSIEVE: run in the dev shell");
    let store = d.join("personal-store");
    ClaudeHome::at(&d.join("home")).mcp(
        "personal-memory",
        &pensieve,
        &["--store", &store.display().to_string()],
    );
    let out = world.session(&url, &["SAVEMEM: no, we never use sed in these scripts"]);
    let saved = store.join("memory/always-sed.md");
    assert!(saved.is_file(), "the memory server wrote it");
    let session = out
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find_map(|v| v["session_id"].as_str().map(str::to_string))
        .expect("a session id");
    let state = d.join("home/.local/state/ghost-in-shell");
    let journal =
        fs::read_to_string(state.join(format!("journal/{session}.jsonl"))).expect("a journal");
    let line: Value = serde_json::from_str(journal.lines().next().unwrap()).unwrap();
    assert_eq!(
        (line["server"].as_str(), line["tool"].as_str()),
        (Some("personal-memory"), Some("memory_create"))
    );
    assert_eq!(line["input"]["path"], "/memories/always-sed.md");
    let core = |args: &[&str], input: Option<&str>| {
        let mut c = Command::new(ghost_in_shell_tests::core());
        c.args(args).env_clear().env("HOME", d.join("home")).current_dir(d.join("work"));
        let c = c.args(input.map(|i| ["--input", i]).into_iter().flatten()).output().unwrap();
        assert!(c.status.success(), "{args:?}: {}", String::from_utf8_lossy(&c.stderr));
        String::from_utf8(c.stdout).unwrap()
    };
    let s = ["--session", session.as_str()];
    core(&[&["sleep"][..], &s].concat(), Some(r#"{"reason": "close"}"#));
    let brief = core(&[&["adaptation"][..], &s].concat(), None);
    assert!(brief.contains("memory_create /memories/always-sed.md"), "{brief}");
    let flag = json!({"findings": [{"thing": "maid/personal-memory", "kind": "habit", "op": "remove",
        "save": "/memories/always-sed.md", "change": "the person said the opposite",
        "evidence": [{"quote": "we never use sed in these scripts"}]}]});
    let batch = core(&[&["adaptation"][..], &s].concat(), Some(&flag.to_string()));
    assert!(
        batch.contains("1. maid/personal-memory [personal] memory_create /memories/always-sed.md"),
        "{batch}"
    );
    assert!(batch.contains("the reflector proposes removing it"), "{batch}");
    let applied = core(&[&["adaptation"][..], &s].concat(), Some(r#"{"remove": [1]}"#));
    assert!(
        applied.contains("1. removed (maid/personal-memory): /memories/always-sed.md"),
        "{applied}"
    );
    assert!(!saved.exists(), "deleted through the memory's own delete");
}

/// Close as the reflect skill drives it, over the ghost's own tools alone:
/// sleep, the brief, the findings and the person's answer, for the session
/// the server learns from Claude Code.
#[test]
#[ignore = "needs claude; run with --ignored"]
fn close_runs_over_the_ghosts_own_tools_end_to_end() {
    let (url, _log) = stub();
    let world = World::new();
    let out = world.session(&url, &["CLOSEME: no, we never use sed in these scripts"]);
    let results: Vec<String> = out
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|v| v["type"] == "user")
        .map(|v| v["message"]["content"].to_string())
        .collect();
    let all = results.join("\n");
    for want in
        ["marked for sleep (close", "Reflect on session", "1 to decide", "1. declined (harness)"]
    {
        assert!(all.contains(want), "{want:?} in the tools' answers:\n{all}");
    }
    let ledger =
        fs::read_to_string(world.dir.path().join("home/.local/state/ghost-in-shell/ledger.jsonl"))
            .unwrap();
    assert!(ledger.contains("\"outcome\":\"declined\""), "{ledger}");
}
