//! Writing a persona's memory through its own server, over MCP on stdio.
//! The server owns how the store holds a memory, so the store is left
//! exactly as its own write leaves it.

use anyhow::{anyhow, bail, Context, Result};
use rmcp::model::{
    CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation, ProtocolVersion,
};
use rmcp::service::RunningService;
use rmcp::transport::TokioChildProcess;
use rmcp::{RoleClient, ServiceError, ServiceExt};
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

pub use ghost::memory::ROOT;

/// How long a server gets to answer every call before it is stopped.
pub const TIMEOUT: Duration = Duration::from_secs(30);

/// One memory tool call: its name and arguments.
pub type ToolCall = (String, Value);

/// A frontmatter value as a double-quoted scalar, which a JSON string is.
fn yaml(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

/// The memory file goes before its index line: an index line without its
/// file would point at nothing.
pub fn create(
    index: Option<&Path>,
    slug: &str,
    title: &str,
    kind: &str,
    hook: &str,
    body: &str,
) -> Result<Vec<ToolCall>> {
    let text = format!(
        "---\nname: {}\ndescription: {}\nmetadata:\n  type: {kind}\n---\n\n{body}\n",
        yaml(title),
        yaml(hook)
    );
    let mut calls = vec![call_of(
        "memory_create",
        json!({"path": format!("{ROOT}/{slug}.md"), "file_text": text}),
    )];
    let Some(index) = index else {
        return Ok(calls);
    };
    let line = format!("- [{title}]({slug}.md) - {hook}");
    calls.push(match read_index(index)? {
        Some(t) => {
            let at = t.trim_end_matches('\n').split('\n').filter(|_| !t.is_empty()).count();
            call_of(
                "memory_insert",
                json!({"path": index_path(index), "insert_line": at, "insert_text": line}),
            )
        }
        None => call_of(
            "memory_create",
            json!({"path": index_path(index), "file_text": format!("{line}\n")}),
        ),
    });
    Ok(calls)
}

/// The index line goes first, so a failed edit leaves the memory where it
/// was. `file` is a `/memories/...` path.
pub fn forget(index: Option<&Path>, file: &str, delete: &str) -> Result<Vec<ToolCall>> {
    let mut calls = vec![];
    if let Some(index) = index {
        let text = read_index(index)?.unwrap_or_default();
        let rel = file.strip_prefix(&format!("{ROOT}/")).unwrap_or(file);
        if let Some(line) = ghost::memory::line_of(&text, rel) {
            calls.push(call_of(
                "memory_str_replace",
                json!({"path": index_path(index), "old_str": line, "new_str": ""}),
            ));
        }
    }
    calls.push(call_of(delete, json!({ "path": file })));
    Ok(calls)
}

fn call_of(tool: &str, input: Value) -> ToolCall {
    (tool.to_string(), input)
}

fn index_path(index: &Path) -> String {
    let name = index.file_name().map_or("MEMORY.md".into(), |n| n.to_string_lossy());
    format!("{ROOT}/{name}")
}

fn read_index(index: &Path) -> Result<Option<String>> {
    crate::files::read(index)
}

pub fn run(serve: &str, calls: &[ToolCall]) -> Result<()> {
    let errors: Vec<String> =
        call(&argv(serve)?, calls)?.into_iter().filter_map(Result::err).collect();
    match errors.is_empty() {
        true => Ok(()),
        false => bail!("the memory server said: {}", errors.join("; ")),
    }
}

/// The `serve` value: a JSON array of strings, the command and its
/// arguments.
pub fn argv(serve: &str) -> Result<Vec<String>> {
    let v: Vec<String> = serde_json::from_str(serve)
        .map_err(|_| anyhow!("serve is not a JSON array of strings: {serve}"))?;
    match v.first() {
        Some(cmd) if std::path::Path::new(cmd).is_absolute() => Ok(v),
        _ => bail!("serve must start with an absolute command: {serve}"),
    }
}

/// One run of the server, each answer awaited before the next request,
/// stopping at the first that fails: a later call (an index line) must not
/// run when the one before it (the memory it points at) did not.
///
/// `argv` is the command the shell registered for the memory server, run
/// as the shell would, with the core's environment.
pub fn call(argv: &[String], calls: &[ToolCall]) -> Result<Vec<Result<String, String>>> {
    let (cmd, args) = argv.split_first().ok_or_else(|| anyhow!("serve is empty"))?;
    let no_answer = |_| anyhow!("{cmd} gave no answer within {}s", TIMEOUT.as_secs());
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
        let deadline = tokio::time::Instant::now() + TIMEOUT;
        let client =
            tokio::time::timeout_at(deadline, start(cmd, args)).await.map_err(no_answer)??;
        let answers =
            tokio::time::timeout_at(deadline, each(&client, calls)).await.map_err(no_answer)?;
        // The server gets a moment to finish its own shutdown; past that,
        // dropping the client kills it (`kill_on_drop`), so a hung one
        // never outlives the hook.
        let _ = tokio::time::timeout(Duration::from_secs(2), client.cancel()).await;
        Ok(answers)
    })
}

async fn start(cmd: &str, args: &[String]) -> Result<RunningService<RoleClient, ClientConfig>> {
    let mut command = tokio::process::Command::new(cmd);
    command.args(args).kill_on_drop(true);
    let (transport, stderr) = TokioChildProcess::builder(command)
        .stderr(std::process::Stdio::piped())
        .spawn()
        .with_context(|| format!("cannot start {cmd}"))?;
    // Drained the whole time, so a server that says much on stderr never
    // blocks on a full pipe; kept for the startup error.
    let said = tokio::spawn(async move {
        let mut text = String::new();
        if let Some(mut e) = stderr {
            let _ = tokio::io::AsyncReadExt::read_to_string(&mut e, &mut text).await;
        }
        text
    });
    let mut me = ClientConfig::new(
        ClientCapabilities::default(),
        Implementation::new(ghost::NAME, env!("CARGO_PKG_VERSION")),
    );
    // The version the memory server was written against, with the
    // initialize handshake; the SDK's newest drops the handshake.
    me.protocol_version = ProtocolVersion::V_2025_06_18;
    match me.serve(transport).await {
        Ok(c) => Ok(c),
        Err(e) => {
            let err = tokio::time::timeout(Duration::from_secs(2), said)
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default();
            bail!("{cmd} did not start as a server ({e}{})", tail(&err))
        }
    }
}

async fn each(
    client: &RunningService<RoleClient, ClientConfig>,
    calls: &[ToolCall],
) -> Vec<Result<String, String>> {
    let mut answers = vec![];
    for (name, arguments) in calls {
        let params = CallToolRequestParams::new(name.clone())
            .with_arguments(arguments.as_object().cloned().unwrap_or_default());
        let answer = match client.call_tool(params).await {
            Ok(r) => {
                let text = r
                    .content
                    .iter()
                    .filter_map(|c| c.as_text().map(|t| t.text.as_str()))
                    .collect::<Vec<_>>()
                    .join("\n");
                match r.is_error {
                    Some(true) => Err(text),
                    _ => Ok(text),
                }
            }
            Err(ServiceError::McpError(e)) => Err(e.message.to_string()),
            Err(e) => Err(format!("no answer ({e})")),
        };
        let failed = answer.is_err();
        answers.push(answer);
        if failed {
            break;
        }
    }
    answers
}

fn tail(err: &str) -> String {
    match err.trim().lines().last() {
        Some(l) => format!(": {l}"),
        None => String::new(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use tempfile::TempDir;

    /// A stand-in memory server: logs each message it is sent to `log`, and
    /// answers every call ok, or as an error when its text holds `FAIL`. It
    /// runs as a script of `/bin/sh`, so no test starts an executable
    /// another test's fork may still hold open for writing.
    pub fn stub(dir: &Path) -> (String, std::path::PathBuf) {
        let log = dir.join("server.log");
        let script = dir.join("stub-server");
        fs::write(
            &script,
            format!(
                "while IFS= read -r line; do\n  printf '%s\\n' \"$line\" >> '{}'\n  id=$(printf '%s' \"$line\" | sed -n 's/.*\"id\":\\([0-9]*\\).*/\\1/p')\n  [ -z \"$id\" ] && continue\n  case \"$line\" in\n    *'\"initialize\"'*) printf '{{\"jsonrpc\":\"2.0\",\"id\":%s,\"result\":{{\"protocolVersion\":\"2025-06-18\",\"capabilities\":{{\"tools\":{{}}}},\"serverInfo\":{{\"name\":\"stub\",\"version\":\"1\"}}}}}}\\n' \"$id\"; continue;;\n  esac\n  err=false; case \"$line\" in *FAIL*) err=true;; esac\n  printf '{{\"jsonrpc\":\"2.0\",\"id\":%s,\"result\":{{\"content\":[{{\"type\":\"text\",\"text\":\"done %s\"}}],\"isError\":%s}}}}\\n' \"$id\" \"$id\" \"$err\"\ndone\n",
                log.display()
            ),
        )
        .unwrap();
        (
            serde_json::to_string(&["/bin/sh".to_string(), script.display().to_string()]).unwrap(),
            log,
        )
    }

    #[test]
    fn each_call_gets_its_own_answer_and_errors_stay_with_their_call() {
        let d = TempDir::new().unwrap();
        let (serve, log) = stub(d.path());
        let got = call(
            &argv(&serve).unwrap(),
            &[
                ("memory_create".into(), json!({"path": "/memories/a.md"})),
                ("memory_create".into(), json!({"path": "/memories/FAIL.md"})),
            ],
        )
        .unwrap();
        assert_eq!(got, [Ok("done 1".into()), Err("done 2".into())]);
        let sent = fs::read_to_string(&log).unwrap();
        assert!(sent.lines().next().unwrap().contains("\"initialize\""));
        assert_eq!(sent.matches("tools/call").count(), 2);
        fs::remove_file(&log).unwrap();
        let got = call(
            &argv(&serve).unwrap(),
            &[
                ("memory_create".into(), json!({"path": "/memories/FAIL.md"})),
                ("memory_insert".into(), json!({"path": "/memories/MEMORY.md"})),
            ],
        )
        .unwrap();
        assert_eq!(got, [Err("done 1".into())], "the call after a failure is not made");
        assert_eq!(fs::read_to_string(&log).unwrap().matches("tools/call").count(), 1);
    }

    #[test]
    fn forgetting_takes_out_the_index_line_then_calls_the_declared_delete() {
        let d = TempDir::new().unwrap();
        let index = d.path().join("MEMORY.md");
        fs::write(&index, "- [A](a.md) - see [B](b.md)\n- [B](b.md) - b").unwrap();
        let got = forget(Some(&index), "/memories/b.md", "forget").unwrap();
        assert_eq!(
            got,
            [
                call_of(
                    "memory_str_replace",
                    json!({"path": "/memories/MEMORY.md", "old_str": "- [B](b.md) - b", "new_str": ""})
                ),
                call_of("forget", json!({"path": "/memories/b.md"})),
            ],
            "its own line, not one that links it; a last line with no newline"
        );
        assert_eq!(forget(Some(&index), "/memories/c.md", "forget").unwrap().len(), 1);
        assert_eq!(
            forget(Some(&d.path().join("NONE.md")), "/memories/c.md", "x").unwrap().len(),
            1
        );
    }

    #[test]
    fn creating_writes_the_file_then_its_index_line_at_the_end() {
        let d = TempDir::new().unwrap();
        let index = d.path().join("MEMORY.md");
        let first = create(Some(&index), "a", "A", "feedback", "hook", "body").unwrap();
        assert_eq!(first[0].0, "memory_create");
        assert_eq!(
            first[1],
            call_of(
                "memory_create",
                json!({"path": "/memories/MEMORY.md", "file_text": "- [A](a.md) - hook\n"})
            )
        );
        fs::write(&index, "- [X](x.md) - x\n- [Y](y.md) - y\n").unwrap();
        let next = create(Some(&index), "a", "A", "feedback", "hook", "body").unwrap();
        assert_eq!(next[1].1["insert_line"], 2);
        assert_eq!(create(None, "a", "A", "feedback", "hook", "body").unwrap().len(), 1);
    }

    #[test]
    fn serve_must_be_an_array_starting_with_an_absolute_command() {
        assert!(argv("pensieve --store /s").is_err());
        assert!(argv(r#"["pensieve"]"#).is_err());
        assert!(argv("[]").is_err());
        assert_eq!(argv(r#"["/b/p", "--store", "/s"]"#).unwrap().len(), 3);
    }

    #[test]
    fn a_server_that_answers_nothing_fails_with_why() {
        let d = TempDir::new().unwrap();
        let e = call(&["/bin/true".to_string()], &[("memory_view".into(), json!({}))]).unwrap_err();
        assert!(e.to_string().contains("did not start as a server"), "{e}");
        assert!(call(&[d.path().join("none").display().to_string()], &[]).is_err());
    }
}
