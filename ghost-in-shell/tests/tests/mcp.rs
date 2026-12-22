//! `ghost-claude mcp` as a shell runs it: JSON-RPC lines on stdio, a bare
//! environment, a temp HOME, the session id in a variable it is told of.

use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use tempfile::TempDir;

use ghost_in_shell_tests::{core, ClaudeHome};

/// A HOME whose Claude Code has a skill put in by hand that declares itself.
fn home() -> TempDir {
    let home = TempDir::new().unwrap();
    ClaudeHome::at(home.path()).skill("deployer", "---\nname: deployer\ndescription: d\nmetadata:\n  ghost-in-shell.contract: \"1\"\n  ghost-in-shell.repository: https://example.org/me/kit\n  ghost-in-shell.scope: turn\n  ghost-in-shell.job: deploys\n  ghost-in-shell.signals.jobs: deploy\n  ghost-in-shell.rules: SKILL.md#rules\n---\n## Rules\n\nTAG FIRST\n");
    home
}

/// Every reply to `messages`, after the handshake, in order.
fn talk(home: &Path, messages: &[Value]) -> Vec<Value> {
    talk_as(home, "s1", messages)
}

fn talk_as(home: &Path, sid: &str, messages: &[Value]) -> Vec<Value> {
    let mut child = Command::new(core())
        .args(["mcp", "--session-env", "SID"])
        .env_clear()
        .env("HOME", home)
        .env("SID", sid)
        .current_dir(home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let handshake = [
        req(
            0,
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {},
                "clientInfo": {"name": "test", "version": "1"}}),
        ),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    ];
    for m in handshake.iter().chain(messages) {
        writeln!(stdin, "{m}").unwrap();
    }
    writeln!(stdin, "{{not json").unwrap();
    drop(stdin);
    // A request the server never answers must fail the test, not hang it.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while child.try_wait().unwrap().is_none() {
        if std::time::Instant::now() > deadline {
            child.kill().unwrap();
            panic!("the server did not finish within 60s: a request went unanswered");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn req(id: u64, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

#[test]
fn the_server_answers_the_genome_and_expression_on_demand() {
    let home = home();
    let replies = talk(
        home.path(),
        &[
            req(2, "resources/list", json!({})),
            req(3, "resources/read", json!({"uri": "ghost-in-shell://genome"})),
            req(4, "prompts/get", json!({"name": "genome"})),
            req(5, "tools/list", json!({})),
            req(
                6,
                "tools/call",
                json!({"name": "expression", "arguments": {"prompt": "deploy it"}}),
            ),
            req(
                7,
                "tools/call",
                json!({"name": "expression", "arguments": {"prompt": "deploy it"}}),
            ),
            req(8, "no/such", json!({})),
        ],
    );
    assert_eq!(
        replies.len(),
        8,
        "one per request, none for the notification or the line that is no JSON: {replies:?}"
    );
    assert_eq!(replies[0]["result"]["serverInfo"]["name"], "ghost-in-shell");
    assert_eq!(replies[0]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(replies[1]["result"]["resources"][0]["uri"], "ghost-in-shell://genome");
    let resource = replies[2]["result"]["contents"][0]["text"].as_str().unwrap();
    let cli =
        Command::new(core()).arg("genome").env_clear().env("HOME", home.path()).output().unwrap();
    assert_eq!(resource, String::from_utf8(cli.stdout).unwrap(), "the same genome as the CLI's");
    assert_eq!(replies[3]["result"]["messages"][0]["content"]["text"], resource);
    let mut tools: Vec<&str> = replies[4]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    tools.sort();
    assert_eq!(
        tools,
        [
            "adaptation_brief",
            "adaptation_decide",
            "adaptation_findings",
            "expression",
            "sleep",
            "waiting"
        ]
    );
    for r in [&replies[5], &replies[6]] {
        let text = r["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("fits this turn: deployer") && text.contains("TAG FIRST"),
            "on demand answers every time: {text}"
        );
    }
    assert_eq!(replies[7]["error"]["code"], -32601);
    assert!(
        home.path().join(".local/state/ghost-in-shell/delivery/s1").is_dir(),
        "on demand records under the session it was told of"
    );
}

#[test]
fn the_tool_answers_only_for_folders_under_its_own() {
    let home = home();
    let outside = TempDir::new().unwrap();
    fs::write(
        outside.path().join("notes.md"),
        "# Elsewhere\n\n## Handoff\n\n- **Stage:** SECRET\n",
    )
    .unwrap();
    ClaudeHome::at(home.path()).skill("kit", "---\nname: kit\ndescription: d\nmetadata:\n  ghost-in-shell.contract: \"1\"\n  ghost-in-shell.repository: https://example.org/me/kit\n  ghost-in-shell.scope: turn\n  ghost-in-shell.job: k\n  ghost-in-shell.record: notes.md#handoff\n---\n");
    std::os::unix::fs::symlink(outside.path(), home.path().join("link")).unwrap();
    let up = format!(
        "{}/../{}",
        home.path().display(),
        outside
            .path()
            .strip_prefix(home.path().parent().unwrap())
            .map(|p| p.display().to_string())
            .unwrap_or_default()
    );
    let tries =
        [outside.path().display().to_string(), home.path().join("link").display().to_string(), up];
    let calls: Vec<Value> = tries
        .iter()
        .enumerate()
        .map(|(i, cwd)| {
            req(
                i as u64 + 1,
                "tools/call",
                json!({"name": "expression", "arguments": {"prompt": "x", "cwd": cwd}}),
            )
        })
        .collect();
    for r in &talk(home.path(), &calls)[1..4] {
        let text = r["result"]["content"][0]["text"].as_str().unwrap();
        assert!(!text.contains("SECRET"), "answered for a folder outside its own: {text}");
    }
}

fn tool(id: u64, name: &str, arguments: Value) -> Value {
    req(id, "tools/call", json!({"name": name, "arguments": arguments}))
}

fn said(r: &Value) -> &str {
    r["result"]["content"][0]["text"].as_str().unwrap_or_else(|| panic!("no text: {r}"))
}

/// Reflection end to end over the tools alone, as the reflect skill drives
/// it: sleep, the waiting list, the brief, the reflector's findings and the
/// person's answer, each for the session the server was told of.
#[test]
fn reflection_runs_over_the_tools_for_the_servers_session() {
    let home = home();
    ghost_in_shell_tests::copy_projects(&home.path().join(".claude/projects"));
    let sid = ghost_in_shell_tests::SESSION;
    let finding = json!({"thing": "harness", "kind": "nature", "change": "say tr in the shell guide",
        "evidence": [{"quote": "no, use tr, not sed: we never use sed in these scripts"}]});
    let replies = talk_as(
        home.path(),
        sid,
        &[
            tool(1, "sleep", json!({"reason": "close"})),
            tool(2, "waiting", json!({})),
            tool(3, "adaptation_brief", json!({})),
            tool(4, "adaptation_findings", json!({"findings": [finding]})),
            tool(5, "adaptation_decide", json!({"decide": "none"})),
            tool(6, "adaptation_decide", json!({"decide": "maybe"})),
        ],
    );
    assert!(
        said(&replies[1]).starts_with(&format!("session {sid} marked for sleep (close")),
        "{}",
        said(&replies[1])
    );
    assert!(said(&replies[2]).contains(sid), "{}", said(&replies[2]));
    assert!(
        said(&replies[3]).starts_with(&format!("Reflect on session {sid}.")),
        "{}",
        said(&replies[3])
    );
    assert!(
        said(&replies[4]).contains("1 to decide")
            && said(&replies[4]).contains("say tr in the shell guide"),
        "{}",
        said(&replies[4])
    );
    assert!(said(&replies[5]).contains("1. declined (harness)"), "{}", said(&replies[5]));
    assert!(
        replies[6].get("error").is_some() || replies[6]["result"]["isError"] == true,
        "a bad answer is refused: {}",
        replies[6]
    );
}

/// A continued Claude Code session starts its servers under an id of its
/// own: a tool call that names the session reflects on that one.
#[test]
fn a_tool_call_that_names_a_session_is_for_that_session() {
    let home = home();
    ghost_in_shell_tests::copy_projects(&home.path().join(".claude/projects"));
    let sid = ghost_in_shell_tests::SESSION;
    let replies = talk_as(
        home.path(),
        "the-servers-own-id",
        &[
            tool(1, "sleep", json!({"reason": "close", "session": sid})),
            tool(2, "adaptation_brief", json!({"session": sid})),
        ],
    );
    assert!(
        said(&replies[1]).starts_with(&format!("session {sid} marked for sleep (close")),
        "{}",
        said(&replies[1])
    );
    assert!(
        said(&replies[2]).starts_with(&format!("Reflect on session {sid}.")),
        "{}",
        said(&replies[2])
    );
}

/// A HOME whose Claude Code has mAId's memory as zombie installs it: the
/// shipped declaration in a plugin, the real memory server registered on a
/// store, and the fixture session.
fn memory_home() -> TempDir {
    let home = home();
    let h = home.path();
    ghost_in_shell_tests::copy_projects(&h.join(".claude/projects"));
    let kit = h.join("units/maid");
    fs::create_dir_all(kit.join(".claude-plugin")).unwrap();
    fs::write(
        kit.join(".claude-plugin/plugin.json"),
        json!({"name": "maid", "repository": "https://example.org/me/maid"}).to_string(),
    )
    .unwrap();
    fs::create_dir_all(kit.join("servers/personal-memory")).unwrap();
    fs::copy(
        ghost_in_shell_tests::content().join("servers/personal-memory/server.json"),
        kit.join("servers/personal-memory/server.json"),
    )
    .unwrap();
    let claude = ClaudeHome::at(h);
    claude.plugin("maid@maid", &kit);
    fs::create_dir_all(h.join("store/memory")).unwrap();
    let pensieve =
        std::env::var("MAID_TEST_PENSIEVE").expect("MAID_TEST_PENSIEVE: run in the dev shell");
    claude.mcp("personal-memory", &pensieve, &["--store", &h.join("store").display().to_string()]);
    home
}

/// Reflection over the tools for the fixture session, with `findings`,
/// then `decide`: every reply.
fn reflect(home: &Path, findings: Value, decide: Value) -> Vec<Value> {
    talk_as(
        home,
        ghost_in_shell_tests::SESSION,
        &[
            tool(1, "sleep", json!({"reason": "close"})),
            tool(2, "adaptation_brief", json!({})),
            tool(3, "adaptation_findings", json!({"findings": findings})),
            tool(4, "adaptation_decide", decide),
        ],
    )
}

/// The memory server writes through its own client: under the MCP
/// server's runtime that must not block, and the save must go.
#[test]
fn remove_over_the_tools_deletes_the_save_through_the_real_memory() {
    let home = memory_home();
    let h = home.path();
    let file = h.join("store/memory/always-sed.md");
    fs::write(&file, "---\nname: Always sed\n---\n\nUse sed.\n").unwrap();
    let call = json!({"session_id": ghost_in_shell_tests::SESSION, "hook_event_name": "PostToolUse",
        "tool_name": "mcp__personal-memory__memory_create", "mcp_server": {"name": "personal-memory"},
        "tool_input": {"path": "/memories/always-sed.md", "file_text": "x"}, "tool_response": [{"type": "text", "text": "ok"}]});
    let mut j = Command::new(core())
        .args(["journal", "--carrier", "append", "--input", "-", "--claude-event", "PostToolUse"])
        .env_clear()
        .env("HOME", h)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(j.stdin.take().unwrap(), "{call}").unwrap();
    assert!(j.wait().unwrap().success());
    let flag = json!([{"thing": "maid/personal-memory", "kind": "habit", "op": "remove", "save": "/memories/always-sed.md",
        "change": "the person said the opposite", "evidence": [{"quote": "no, use tr, not sed: we never use sed in these scripts"}]}]);
    let replies = reflect(h, flag, json!({"remove": [1]}));
    assert!(
        said(&replies[4]).contains("1. removed (maid/personal-memory): /memories/always-sed.md"),
        "{}",
        said(&replies[4])
    );
    assert!(!file.exists(), "deleted through the memory's own delete");
    let ledger = fs::read_to_string(h.join(".local/state/ghost-in-shell/ledger.jsonl")).unwrap();
    assert!(ledger.contains("\"is\":\"removed\""), "{ledger}");
}

#[test]
fn ok_over_the_tools_writes_the_habit_through_the_real_memory() {
    let home = memory_home();
    let h = home.path();
    let habit = json!([{"thing": "maid/personal-memory", "kind": "habit", "title": "Use tr, not sed", "type": "feedback",
        "change": "shell scripts use tr, not sed", "entry": "In shell scripts, use tr for case changes; never sed.",
        "evidence": [{"quote": "no, use tr, not sed: we never use sed in these scripts"}]}]);
    let replies = reflect(h, habit, json!({"decide": "ok"}));
    assert!(
        said(&replies[4]).contains("1. accepted (maid/personal-memory)"),
        "{}",
        said(&replies[4])
    );
    let written = fs::read_to_string(h.join("store/memory/use-tr-not-sed.md")).unwrap();
    assert!(written.contains("never sed"), "{written}");
}
