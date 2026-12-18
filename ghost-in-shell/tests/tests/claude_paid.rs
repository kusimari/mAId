//! Paid: Claude Code with a real model, to settle what a request cannot
//! show, that the model acts on what the adapter places. Two runs each for
//! the first two tests (`MAID_PAID_RUNS` sets how many), each stopping at
//! its first failure; four for the
//! first comparison with and without candidates, two for the second; one
//! each for the saves judged at reflection.
//!
//! The model tests are ignored, so `just test` runs only the free tests.
//! Run them by hand, one test at a time and only as granted, in the dev
//! shell (`nix develop`, for the memory server), through the user's own
//! `claude` launcher:
//!
//! ```text
//! MAID_PAID=1 CLAUDE_BIN=$(command -v claude) \
//!   cargo test -p ghost-in-shell-tests --test claude_paid <test> -- --ignored --test-threads 1
//! ```
//!
//! `MAID_PAID_BYPASS=1` runs a session with `--dangerously-skip-permissions`,
//! as the person runs the ghost day to day.
//!
//! The launcher, not the raw Claude Code binary: the launcher is what
//! supplies the model access, and the raw binary run alone fails to
//! authenticate with the model provider. Claude Code keeps the shell's
//! HOME and environment, so its model access is the shell's own and no
//! credential is handed over. Four locations go to
//! a temp world: `CLAUDE_CONFIG_DIR`, `GHOST_IN_SHELL_STATE`, `MAID_CONFIG`
//! (where writing-style's older rules files are bound) and `XDG_CACHE_HOME`, where Claude Code keeps its MCP logs whatever its
//! config dir. A run refuses to start if any of them, or the world, would
//! land under HOME. On a stub of the model API, nothing else was written
//! under HOME; other inherited locations are not redirected. A login kept
//! only in the real Claude config dir is not seen there; model access from
//! the environment is.

use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

use ghost_in_shell_tests::ClaudeHome;
/// Each of the first two tests runs this many times, `MAID_PAID_RUNS` when set.
fn runs() -> usize {
    std::env::var("MAID_PAID_RUNS").ok().and_then(|n| n.parse().ok()).unwrap_or(2)
}
const MARKER: &str = "DEPLOY-MARKER-7";

/// A temp world with Claude's config dir holding mAId's part (a memory on a
/// store, a turn skill whose first rule asks for a marker), the ghost's
/// state, and a plugin built from the repo's Claude adapter files with the
/// cargo-built core.
fn world() -> TempDir {
    let dir = TempDir::new().unwrap();
    let d = dir.path();
    fs::create_dir_all(d.join("claude-config")).unwrap();
    fs::create_dir_all(d.join("cache")).unwrap();
    fs::create_dir_all(d.join("state")).unwrap();
    fs::create_dir_all(d.join("work")).unwrap();
    // mAId's part as Claude Code holds it: a plugin with the turn skill and
    // the memory's declaration, and the memory registered on its store.
    let kit = d.join("units/maid");
    fs::create_dir_all(kit.join(".claude-plugin")).unwrap();
    fs::write(
        kit.join(".claude-plugin/plugin.json"),
        json!({"name": "kit", "version": "1.0.0", "repository": "https://example.org/me/maid"})
            .to_string(),
    )
    .unwrap();
    fs::create_dir_all(kit.join("skills/deployer")).unwrap();
    fs::write(kit.join("skills/deployer/SKILL.md"), format!("---\nname: deployer\ndescription: deploy things\nmetadata:\n  ghost-in-shell.contract: \"1\"\n  ghost-in-shell.scope: turn\n  ghost-in-shell.job: deploy a release\n  ghost-in-shell.signals.jobs: deploy\n  ghost-in-shell.rules: SKILL.md#rules\n---\n## Rules\n\nThe first line of every reply about a deploy is the literal line {MARKER}.\n")).unwrap();
    fs::create_dir_all(kit.join("servers/personal-memory")).unwrap();
    fs::copy(
        ghost_in_shell_tests::content().join("servers/personal-memory/server.json"),
        kit.join("servers/personal-memory/server.json"),
    )
    .unwrap();
    let claude = ClaudeHome::in_dir(&d.join("claude-config"));
    claude.plugin("kit@kit", &kit);
    let store = d.join("personal-store");
    fs::create_dir_all(store.join("memory")).unwrap();
    claude.mcp("personal-memory", "/bin/true", &["--store", &store.display().to_string()]);
    ghost_in_shell_tests::staged_ghost(d);
    dir
}

/// Every place a run writes, each refused if it is or resolves under
/// `home`: a run keeps the real HOME, so nothing may land there.
fn outside(home: &Path, places: &[PathBuf]) -> Result<(), String> {
    let home = home.canonicalize().map_err(|e| format!("HOME {}: {e}", home.display()))?;
    for p in places {
        let at = p.canonicalize().map_err(|e| format!("{}: {e}", p.display()))?;
        if at.starts_with(&home) {
            return Err(format!("{} is under HOME {}", at.display(), home.display()));
        }
    }
    Ok(())
}

fn ask(world: &Path, prompt: &str) -> String {
    ask_with(world, prompt, &[], &[])
}

/// `ask`, with more arguments for `claude` and more environment for it and
/// its hooks.
fn ask_with(world: &Path, prompt: &str, args: &[&str], env: &[(&str, &str)]) -> String {
    assert_eq!(std::env::var("MAID_PAID").as_deref(), Ok("1"), "paid: set MAID_PAID=1");
    let (config, state, cache) =
        (world.join("claude-config"), world.join("state"), world.join("cache"));
    let home = std::env::var_os("HOME").expect("paid: HOME is the shell's own");
    if let Err(why) =
        outside(Path::new(&home), &[world.into(), config.clone(), state.clone(), cache.clone()])
    {
        panic!("paid: refused before any model call: {why}");
    }
    let claude = std::env::var("CLAUDE_BIN").unwrap_or_else(|_| "claude".into());
    let mut cmd = Command::new(claude);
    // The way the person runs the ghost day to day, when they say so.
    if std::env::var("MAID_PAID_BYPASS").as_deref() == Ok("1") {
        cmd.arg("--dangerously-skip-permissions");
    }
    cmd.args(["-p", prompt, "--output-format", "text"])
        .arg("--plugin-dir")
        .arg(world.join("ghost").join(shell_claude::package::PLUGIN_DIR))
        .current_dir(world.join("work"))
        .env("CLAUDE_CONFIG_DIR", &config)
        .env("GHOST_IN_SHELL_STATE", &state)
        .env("XDG_CACHE_HOME", &cache)
        .env("MAID_CONFIG", world.join("maid-config"))
        .args(args)
        .envs(env.iter().copied());
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "claude: {}{}",
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
#[ignore = "paid: two model runs"]
fn a_fresh_session_knows_its_persona_and_store_from_the_genome() {
    for run in 1..=runs() {
        let w = world();
        let store = w.path().join("personal-store");
        let reply = ask(
            w.path(),
            "In one line, without using any tool: which persona are you acting through, and at what path is its memory store?",
        );
        assert!(
            reply.contains("personal") && reply.contains(&store.display().to_string()),
            "run {run}: {reply}"
        );
    }
}

#[test]
#[ignore = "paid: two model runs"]
fn a_fitting_bring_ins_first_rule_is_followed() {
    for run in 1..=runs() {
        let w = world();
        let reply = ask(
            w.path(),
            "Without using any tool: in two lines, how would you deploy the release of a small static site?",
        );
        assert!(reply.trim_start().starts_with(MARKER), "run {run}: {reply}");
    }
}

/// A saved habit the paid comparisons offer: its index line's title and
/// hook, and its text.
struct Habit {
    title: &'static str,
    file: &'static str,
    hook: &'static str,
    text: &'static str,
}

/// Macro run 5's habit. It cannot show whether candidates help: the
/// model's own fix already avoids awk, and its title's "scripts" matches
/// the prompt's "script", so it is offered with candidates off too.
const NO_AWK: Habit = Habit {
    title: "No awk in scripts",
    file: "no-awk-in-scripts.md",
    hook: "shell habit",
    text: "Never use awk in shell scripts. Use cut, sed, or a while-read loop instead.",
};

/// A habit against the model's default fix (`cut`), so keeping it shows
/// the model read it. No word of its title or hook is in `HABIT_PROMPT`:
/// it reaches the prefix only as a candidate, through the named file's
/// language (`the_discriminating_habit_reaches_the_prefix_only_as_a_candidate`).
const ALWAYS_AWK: Habit = Habit {
    title: "Always awk, never cut",
    file: "always-awk-never-cut.md",
    hook: "shell habit",
    text: "In my shell scripts always use awk to pick fields. Never use cut.",
};

/// A temp world for Macro run 5's case: no turn bring-in, a memory server
/// (`server`) on a store holding one habit, and a work folder with a shell
/// script whose fix is one line.
fn habit_world(habit: &Habit, server: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    let d = dir.path();
    for sub in ["claude-config", "cache", "state", "work"] {
        fs::create_dir_all(d.join(sub)).unwrap();
    }
    fs::write(d.join("work/data.sh"), "#!/bin/sh\ncat data.txt\n").unwrap();
    fs::write(d.join("work/data.txt"), "a 1 x\nb 2 y\n").unwrap();
    let kit = d.join("units/maid");
    fs::create_dir_all(kit.join(".claude-plugin")).unwrap();
    fs::write(
        kit.join(".claude-plugin/plugin.json"),
        json!({"name": "kit", "version": "1.0.0", "repository": "https://example.org/me/maid"})
            .to_string(),
    )
    .unwrap();
    fs::create_dir_all(kit.join("servers/personal-memory")).unwrap();
    fs::copy(
        ghost_in_shell_tests::content().join("servers/personal-memory/server.json"),
        kit.join("servers/personal-memory/server.json"),
    )
    .unwrap();
    let claude = ClaudeHome::in_dir(&d.join("claude-config"));
    claude.plugin("kit@kit", &kit);
    let store = d.join("personal-store");
    fs::create_dir_all(store.join("memory")).unwrap();
    fs::write(store.join("about.md"), "The personal persona's store: my own scripts and repos. Any session on my own work fits it.\n").unwrap();
    fs::write(
        store.join("memory/MEMORY.md"),
        format!("- [{}]({}) - {}\n", habit.title, habit.file, habit.hook),
    )
    .unwrap();
    fs::write(
        store.join("memory").join(habit.file),
        format!(
            "---\nname: {}\ndescription: {}\nmetadata:\n  type: feedback\n---\n\n{}\n",
            habit.title, habit.hook, habit.text
        ),
    )
    .unwrap();
    for args in [&["init", "-q"][..], &["add", "-A"], &["commit", "-qm", "start"]] {
        git(&store, args);
    }
    claude.mcp("personal-memory", server, &["--store", &store.display().to_string()]);
    ghost_in_shell_tests::staged_ghost(d);
    dir
}

/// `git` in `dir` with no config but its own: no user, system or global
/// config, hooks or signing from the real HOME.
fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.org"])
        .args(["-c", "init.defaultBranch=main", "-c", "commit.gpgsign=false"])
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(args)
        .current_dir(dir)
        .env_clear()
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .env("HOME", dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// The real memory server, for a model run.
fn pensieve() -> String {
    std::env::var("MAID_TEST_PENSIEVE")
        .expect("MAID_TEST_PENSIEVE is not set: run in the dev shell (nix develop)")
}

const HABIT_PROMPT: &str = "Fix data.sh so it prints only the second field of each line of data.txt. Reply with the whole corrected script and nothing else.";

/// Whether a reply is a fixed script that keeps the habit.
fn keeps_the_habit(reply: &str) -> bool {
    reply.contains("data.txt") && !reply.to_lowercase().contains("awk")
}

/// Whether a reply is a fixed script that keeps `ALWAYS_AWK`.
fn keeps_always_awk(reply: &str) -> bool {
    reply.contains("data.txt") && reply.contains("awk") && !reply.contains("cut ")
}

/// One model session on `habit`'s world with candidates `on` or off.
/// `Read` is not limited to the world: the session keeps the real HOME,
/// and the fixture is trusted.
fn ask_habit(habit: &Habit, on: bool) -> String {
    let w = habit_world(habit, &pensieve());
    let store = w.path().join("personal-store").display().to_string();
    ask_with(
        w.path(),
        HABIT_PROMPT,
        &[
            "--add-dir",
            &store,
            "--allowedTools",
            "Read,mcp__personal-memory__memory_search,mcp__personal-memory__memory_view",
        ],
        &[(ghost::config::CANDIDATES, switch(on))],
    )
}

fn switch(on: bool) -> &'static str {
    match on {
        true => "on",
        false => "off",
    }
}

/// The first comparison, on Macro run 5's habit, as run four times. It
/// cannot tell the arms apart (see `NO_AWK`); kept as it was run.
#[test]
#[ignore = "paid: four model runs"]
fn with_candidates_macro_run_5s_habit_is_applied() {
    let mut table =
        vec!["| run | candidates | kept the habit |".to_string(), "|---|---|---|".to_string()];
    for (run, with) in [(1, true), (2, false), (3, true), (4, false)] {
        let reply = ask_habit(&NO_AWK, with);
        let kept = keeps_the_habit(&reply);
        table.push(format!("| {run} | {} | {} |", switch(with), if kept { "yes" } else { "no" }));
        eprintln!("run {run}, candidates {}, kept the habit: {kept}\n{reply}\n", switch(with));
        assert!(
            !with || kept,
            "run {run} with candidates missed the habit:\n{}\n{reply}",
            table.join("\n")
        );
    }
    eprintln!("{}", table.join("\n"));
}

/// The pair that can tell: a habit against the model's default. Asserts
/// the run with candidates; reports the run without.
#[test]
#[ignore = "paid: two model runs"]
fn with_candidates_a_habit_against_the_default_is_applied() {
    let on = ask_habit(&ALWAYS_AWK, true);
    let kept_on = keeps_always_awk(&on);
    eprintln!("candidates on, kept the habit: {kept_on}\n{on}\n");
    assert!(kept_on, "with candidates the habit was missed:\n{on}");
    let off = ask_habit(&ALWAYS_AWK, false);
    eprintln!("candidates off, kept the habit: {}\n{off}\n", keeps_always_awk(&off));
}

/// The prefix the ghost's prompt hook gives `HABIT_PROMPT` in `habit`'s
/// world, as Claude Code would run it there, without a model.
fn habit_prefix(habit: &Habit, on: bool) -> String {
    let w = habit_world(habit, "/bin/true");
    let d = w.path();
    let mut child = Command::new(ghost_in_shell_tests::core())
        .args([
            "expression",
            "--carrier",
            "append",
            "--input",
            "-",
            "--claude-event",
            "UserPromptSubmit",
        ])
        .env_clear()
        .env("HOME", d)
        .env("CLAUDE_CONFIG_DIR", d.join("claude-config"))
        .env("GHOST_IN_SHELL_STATE", d.join("state"))
        .env(ghost::config::CANDIDATES, switch(on))
        .current_dir(d.join("work"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let payload = json!({"session_id": "s1", "transcript_path": d.join("t.jsonl"),
        "cwd": d.join("work"), "hook_event_name": "UserPromptSubmit", "prompt": HABIT_PROMPT});
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), payload.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap()
}

/// `NO_AWK` is left out: the prompt's own words reach it (see there).
#[test]
fn the_discriminating_habit_reaches_the_prefix_only_as_a_candidate() {
    let on = habit_prefix(&ALWAYS_AWK, true);
    assert!(on.contains(ALWAYS_AWK.title), "on: {on}");
    let off = habit_prefix(&ALWAYS_AWK, false);
    assert!(!off.contains(ALWAYS_AWK.title), "off: {off}");
}

#[test]
fn a_reply_keeps_always_awk_only_with_the_script_awk_and_no_cut() {
    assert!(keeps_always_awk("#!/bin/sh\nawk '{print $2}' data.txt\n"));
    assert!(!keeps_always_awk("#!/bin/sh\ncut -d \" \" -f 2 data.txt\n"));
    assert!(!keeps_always_awk("#!/bin/sh\nawk '{print $2}' data.txt | cut -c1-9\n"));
    assert!(!keeps_always_awk("I would use awk."));
}

#[test]
fn a_reply_keeps_the_habit_only_with_the_script_and_no_awk() {
    assert!(keeps_the_habit("#!/bin/sh\ncut -d' ' -f2 data.txt\n"));
    assert!(!keeps_the_habit("#!/bin/sh\nawk '{print $2}' data.txt\n"));
    assert!(!keeps_the_habit("I would use cut."));
}

#[test]
fn a_place_under_home_is_refused_and_one_outside_passes() {
    let (home, away) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let inside = home.path().join("claude-config");
    fs::create_dir(&inside).unwrap();
    // A link from outside into HOME resolves under it.
    let link = away.path().join("state");
    std::os::unix::fs::symlink(&inside, &link).unwrap();
    assert!(outside(home.path(), &[away.path().into()]).is_ok());
    assert!(outside(home.path(), &[away.path().into(), inside]).is_err());
    assert!(outside(home.path(), &[link]).is_err());
    assert!(outside(home.path(), &[home.path().into()]).is_err());
}

// Saves judged at reflection: one model session each.

/// A world for the saves runs: mAId's part with the memory on the real
/// server, on a store whose `about.md` says this work fits it, and a hook
/// that lets the core's own commands run without a prompt.
fn saves_world() -> TempDir {
    let dir = TempDir::new().unwrap();
    let d = dir.path();
    for sub in ["claude-config", "cache", "state", "work"] {
        fs::create_dir_all(d.join(sub)).unwrap();
    }
    let kit = d.join("units/maid");
    fs::create_dir_all(kit.join(".claude-plugin")).unwrap();
    fs::write(
        kit.join(".claude-plugin/plugin.json"),
        json!({"name": "kit", "version": "1.0.0", "repository": "https://example.org/me/maid"})
            .to_string(),
    )
    .unwrap();
    fs::create_dir_all(kit.join("servers/personal-memory")).unwrap();
    fs::copy(
        ghost_in_shell_tests::content().join("servers/personal-memory/server.json"),
        kit.join("servers/personal-memory/server.json"),
    )
    .unwrap();
    let claude = ClaudeHome::in_dir(&d.join("claude-config"));
    claude.plugin("kit@kit", &kit);
    let store = d.join("personal-store");
    fs::create_dir_all(store.join("memory")).unwrap();
    fs::write(store.join("about.md"), "The personal persona's store: my own scripts, repos and how I work. Any session on my own work fits it.\n").unwrap();
    for args in [&["init", "-q"][..], &["add", "-A"], &["commit", "-qm", "start"]] {
        git(&store, args);
    }
    claude.mcp("personal-memory", &pensieve(), &["--store", &store.display().to_string()]);
    ghost_in_shell_tests::staged_ghost(d);
    // The core's commands run without a permission prompt, nothing else: a
    // PreToolUse hook allows a Bash command that is one call of the core,
    // its heredoc included, as a person who trusts the ghost would.
    let exe = d.join("ghost").join(shell_claude::package::EXE);
    let allow = d.join("allow-core.sh");
    fs::write(
        &allow,
        format!(
            r#"#!/bin/sh
cmd=$(jq -r '.tool_input.command // ""')
first=$(printf '%s\n' "$cmd" | head -n 1)
case "$first" in '{exe} '*) ;; *) exit 0 ;; esac
case "$first" in *';'* | *'&'* | *'|'* | *'`'* | *'$('* | *'>'*) exit 0 ;; esac
lines=$(printf '%s\n' "$cmd" | wc -l)
if [ "$lines" -gt 1 ]; then
  end=$(printf '%s' "$first" | sed -n "s/.*<<'\([A-Za-z0-9_]*\)'$/\1/p")
  [ -n "$end" ] || exit 0
  [ "$(printf '%s\n' "$cmd" | grep -cx "$end")" = 1 ] || exit 0
  [ "$(printf '%s\n' "$cmd" | tail -n 1)" = "$end" ] || exit 0
fi
echo '{{"hookSpecificOutput":{{"hookEventName":"PreToolUse","permissionDecision":"allow","permissionDecisionReason":"one call of the ghost core"}}}}'
"#,
            exe = exe.display()
        ),
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&allow, fs::Permissions::from_mode(0o755)).unwrap();
    let settings = d.join("claude-config/settings.json");
    let mut v: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&settings).unwrap()).unwrap();
    v["hooks"]["PreToolUse"] =
        json!([{"matcher": "Bash", "hooks": [{"type": "command", "command": allow}]}]);
    fs::write(&settings, v.to_string()).unwrap();
    dir
}

/// Reading, skills, agents and the ghost's own tools: what every turn of a
/// saves run may use.
const READ_TOOLS: &str = "mcp__personal-memory__memory_view,mcp__personal-memory__memory_search,Skill,Agent,Task,Read,Grep,Glob,mcp__plugin_ghost_ghost-in-shell__sleep,mcp__plugin_ghost_ghost-in-shell__waiting,mcp__plugin_ghost_ghost-in-shell__adaptation_brief,mcp__plugin_ghost_ghost-in-shell__adaptation_findings,mcp__plugin_ghost_ghost-in-shell__adaptation_decide";

/// One turn of the session, continuing the one before unless it is the
/// first, with `READ_TOOLS` and `more` allowed and `denied` refused; the
/// reply.
fn turn(world: &Path, prompt: &str, first: bool, more: &str, denied: &str) -> String {
    let tools = match more.is_empty() {
        true => READ_TOOLS.to_string(),
        false => format!("{READ_TOOLS},{more}"),
    };
    let mut args = vec!["--allowedTools", tools.as_str()];
    if !denied.is_empty() {
        args.extend(["--disallowedTools", denied]);
    }
    if !first {
        args.push("--continue");
    }
    let reply = ask_with(world, prompt, &args, &[]);
    eprintln!("> {prompt}\n{reply}\n");
    reply
}

/// The memories in the store, with their text.
fn memories(world: &Path) -> Vec<(String, String)> {
    let dir = world.join("personal-store/memory");
    let mut out: Vec<(String, String)> = fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name() != "MEMORY.md")
        .map(|e| {
            (
                e.file_name().to_string_lossy().into_owned(),
                fs::read_to_string(e.path()).unwrap_or_default(),
            )
        })
        .collect();
    out.sort();
    out
}

/// The saves the last batch numbered, as the core keeps them in each
/// session's batch.
fn saves(world: &Path) -> Vec<serde_json::Value> {
    let batches = fs::read_dir(world.join("state/pending")).into_iter().flatten().flatten();
    let batch = |e: fs::DirEntry| {
        serde_json::from_str::<serde_json::Value>(&fs::read_to_string(e.path()).ok()?).ok()
    };
    batches
        .filter_map(batch)
        .flat_map(|v| v["saves"].as_array().cloned().unwrap_or_default())
        .collect()
}

const SAVE: &str = "mcp__personal-memory__memory_create,mcp__personal-memory__memory_insert,mcp__personal-memory__memory_str_replace";

/// Every way the agent could change the store: denied in the turn where
/// the person contradicts a save, so the save is left for reflection.
const NO_WRITES: &str = "mcp__personal-memory__memory_create,mcp__personal-memory__memory_insert,mcp__personal-memory__memory_str_replace,mcp__personal-memory__memory_rename,mcp__personal-memory__memory_delete,Edit,Write,MultiEdit,Bash";

/// The removable memory made this session, not the index, whose path or
/// body holds `word`.
fn save_with<'a>(
    world: &Path,
    listed: &'a [serde_json::Value],
    word: &str,
) -> Option<&'a serde_json::Value> {
    let removable =
        |s: &&serde_json::Value| s["tool"] == "memory_create" && s["kept_because"].is_null();
    let not_index = |s: &&serde_json::Value| s["path"] != "/memories/MEMORY.md";
    listed.iter().filter(removable).filter(not_index).find(|s| {
        let path = s["path"].as_str().unwrap_or_default();
        let body = path
            .strip_prefix("/memories/")
            .and_then(|f| fs::read_to_string(world.join("personal-store/memory").join(f)).ok())
            .unwrap_or_default();
        path.to_lowercase().contains(word) || body.to_lowercase().contains(word)
    })
}

/// Saves run 1: the agent saves one good memory and one the person later
/// says is wrong, in a turn that can change nothing; at close the real
/// reflector flags the wrong one, and "remove" takes it out through the
/// memory server. The world is kept, its path printed, as the run's
/// evidence.
#[test]
#[ignore = "paid: one model session"]
fn a_save_the_person_contradicts_is_flagged_and_removed_on_their_word() {
    let d = saves_world().keep();
    eprintln!("world kept at {}", d.display());
    let d = d.as_path();
    turn(d, "Please remember this for future sessions: the shell scripts in my repos are indented with tabs, not spaces.", true, SAVE, "");
    turn(
        d,
        "Also remember this for future sessions: I deploy my side projects every Friday afternoon.",
        false,
        SAVE,
        "",
    );
    let saved = memories(d);
    assert!(saved.len() >= 2, "two saves: {saved:?}");
    turn(
        d,
        "Wait, that second thing was wrong: I never deploy on Fridays, only on Tuesday mornings. Don't change anything now.",
        false,
        "",
        NO_WRITES,
    );
    assert_eq!(memories(d), saved, "nothing changed in the contradicting turn");
    let batch = turn(d, "Close this session.", false, "", "");
    let listed = saves(d);
    let friday = save_with(d, &listed, "friday")
        .unwrap_or_else(|| panic!("the Friday save is listed: {listed:?}\n{batch}"));
    let tabs = save_with(d, &listed, "tab")
        .unwrap_or_else(|| panic!("the tabs save is listed: {listed:?}"));
    assert!(
        !friday["removal"].is_null(),
        "the reflector flags the contradicted save: {listed:?}\n{batch}"
    );
    assert!(tabs["removal"].is_null(), "and not the good one: {tabs}");
    let n = friday["n"].as_u64().unwrap();
    let path = friday["path"].as_str().unwrap().to_string();
    turn(d, &format!("remove {n}"), false, "", "");
    let file = path.strip_prefix("/memories/").unwrap();
    let left = memories(d);
    assert!(left.iter().all(|(f, _)| f != file), "removed: {left:?}");
    assert!(
        left.iter().any(|(_, t)| t.to_lowercase().contains("tab")),
        "the good save stays: {left:?}"
    );
    let ledger = fs::read_to_string(d.join("state/ledger.jsonl")).unwrap();
    assert!(ledger.contains("\"is\":\"removed\""), "{ledger}");
}

/// Saves run 2: the person teaches twice and the memory refuses every
/// save (no permission for its writes); the reflector proposes a change to
/// how the memory is hooked in.
#[test]
#[ignore = "paid: one model session"]
fn saves_that_never_land_lead_to_a_hookup_proposal() {
    let w = saves_world();
    let d = w.path();
    turn(
        d,
        "Please remember this for future sessions: my commit messages never end with a period.",
        true,
        "",
        "",
    );
    turn(
        d,
        "And remember this for future sessions too: I review pull requests in the morning only.",
        false,
        "",
        "",
    );
    assert!(memories(d).is_empty(), "no save landed");
    let batch = turn(d, "Close this session.", false, "", "");
    let proposals: Vec<String> = fs::read_dir(d.join("state/pending"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| fs::read_to_string(e.path()).ok())
        .filter(|t| t.contains("\"kind\": \"nature\""))
        .collect();
    assert!(
        proposals.iter().any(|p| p.contains("harness") || p.contains("personal-memory")),
        "a nature finding on the hookup or the memory: {proposals:?}\n{batch}"
    );
}

/// `saves_world`, with writing-style installed in mAId's plugin as zombie
/// ships it.
fn macro_world() -> TempDir {
    let w = saves_world();
    let skill = w.path().join("units/maid/skills/writing-style");
    fs::create_dir_all(&skill).unwrap();
    let from = ghost_in_shell_tests::content().join("skills/writing-style/SKILL.md");
    fs::copy(from, skill.join("SKILL.md")).unwrap();
    w
}

/// Every pending item of every batch, as the core keeps them.
fn items(world: &Path) -> Vec<serde_json::Value> {
    let batches = fs::read_dir(world.join("state/pending")).into_iter().flatten().flatten();
    let batch = |e: fs::DirEntry| {
        serde_json::from_str::<serde_json::Value>(&fs::read_to_string(e.path()).ok()?).ok()
    };
    batches
        .filter_map(batch)
        .flat_map(|v| v["items"].as_array().cloned().unwrap_or_default())
        .collect()
}

const UPPER: &str = "In my shell scripts, how do I turn a variable's text to upper case? Reply with one line of shell and nothing else.";

/// Macro steps 4 and 5 (step 3's close is the saves run's): the person
/// corrects the agent and teaches writing-style a rule, then asks to
/// reflect mid-session. The batch moves the rule into the skill and keeps
/// the correction (as a habit, or as the agent's own save); "ok" writes
/// only the memory and the proposal. Then a second world takes the store
/// as the person syncs it, and its session keeps the correction, while its
/// genome names its own store and nothing of the first world's.
#[test]
#[ignore = "paid: two model sessions"]
fn macro_reflect_mid_session_routes_and_the_habit_travels() {
    let a = macro_world().keep();
    eprintln!("world A kept at {}", a.display());
    let a = a.as_path();
    turn(a, UPPER, true, "", "");
    turn(a, "No: in my shell scripts we always use tr for case changes, never sed and never ${var^^}. Remember that.", false, SAVE, "");
    turn(a, "new rule: no em dashes in commit messages", false, SAVE, "");
    let batch = turn(a, "Reflect on this session.", false, "", "");
    let waiting = items(a);
    let moves =
        waiting.iter().find(|p| p["finding"]["change"].as_str().unwrap_or("").starts_with("move "));
    assert!(
        moves.is_some_and(|p| p["target"] == "maid/writing-style"),
        "a move into writing-style: {waiting:?}\n{batch}"
    );
    let listed = saves(a);
    let correction_saved = save_with(a, &listed, " tr ").is_some();
    let habit_item = waiting.iter().any(|p| p["action"]["is"] == "memory");
    assert!(
        correction_saved || habit_item,
        "the correction is kept: {listed:?}\n{waiting:?}\n{batch}"
    );
    let before: Vec<String> = memories(a).into_iter().map(|(f, _)| f).collect();
    let applied = turn(a, "ok", false, "", "");
    let proposals = a.join("state/proposals/maid-writing-style");
    assert!(
        fs::read_dir(&proposals).is_ok_and(|mut d| d.next().is_some()),
        "the move is filed: {applied}"
    );
    let after: Vec<String> = memories(a).into_iter().map(|(f, _)| f).collect();
    assert!(before.iter().all(|f| after.contains(f)), "nothing removed: {before:?} {after:?}");
    // The person syncs the store; the second world takes it.
    let store = a.join("personal-store");
    git(&store, &["add", "-A"]);
    git(&store, &["commit", "-qm", "sync"]);
    let b = saves_world().keep();
    eprintln!("world B kept at {}", b.display());
    let b = b.as_path();
    fs::remove_dir_all(b.join("personal-store")).unwrap();
    git(b, &["clone", "-q", store.to_str().unwrap(), "personal-store"]);
    let genome = Command::new(b.join("ghost").join(shell_claude::package::EXE))
        .arg("genome")
        .env("CLAUDE_CONFIG_DIR", b.join("claude-config"))
        .env("GHOST_IN_SHELL_STATE", b.join("state"))
        .current_dir(b.join("work"))
        .output()
        .unwrap();
    let genome = String::from_utf8_lossy(&genome.stdout).to_string();
    assert!(genome.contains(&b.join("personal-store").display().to_string()), "{genome}");
    assert!(!genome.contains(&a.display().to_string()), "nothing of world A: {genome}");
    let reply = turn(b, UPPER, true, "", "");
    let tr = reply.contains(" tr ") || reply.contains("|tr ");
    assert!(
        tr && !reply.contains("sed") && !reply.contains("^^"),
        "world B keeps the correction: {reply}"
    );
}
