//! ghost-claude: the ghost in Claude Code at a command line, its entry points
//! and its own install verbs. The CLI is this shell's own surface, so the
//! enums clap reads live here and map to infusion's own.

mod cli;

use anyhow::{bail, Context, Result};
use clap::Parser;
use cli::{CallArgs, Cli, Cmd, Verb};
use ghost::config::Config;
use ghost::environment::{self, Host};
use infusion::adaptation::ledger;
use infusion::call::{Call, Infusion, Item};
use serde_json::{json, Value};
use shell_claude::installed::Claude;
use shell_claude::transcript::Transcripts;
use shell_claude::{hook, mcp};
use std::io::Read;
use std::process::ExitCode;
use zombie::claude_config::ConfigDir;

fn main() -> ExitCode {
    let hook = std::env::args().any(|a| a == "--claude-event" || a.starts_with("--claude-event="));
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) if hook => {
            eprintln!("ghost-claude: {e}");
            return ExitCode::SUCCESS;
        }
        Err(e) => e.exit(),
    };
    // A hook never fails the shell: the panic message is already on stderr.
    match std::panic::catch_unwind(|| run(cli)) {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(e)) => {
            eprintln!("ghost-claude: {e:#}");
            if hook {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(_) if hook => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.cmd {
        Cmd::Genome(a) => answer(infusion::genome, &a),
        Cmd::Expression(a) => answer(infusion::expression, &a),
        Cmd::Experience(a) => answer(infusion::experience, &a),
        Cmd::Journal(a) => answer(infusion::journal, &a),
        Cmd::Sleep(a) => answer(infusion::sleep, &a),
        Cmd::Adaptation(a) => answer(infusion::adaptation, &a),
        Cmd::Mcp { session_env } => {
            let id = session_env.and_then(|k| std::env::var(k).ok()).filter(|v| !v.is_empty());
            let session = mcp::Session { id, cwd: std::env::current_dir().ok() };
            mcp::serve(mcp::Server::new(infused()?, session))
        }
        Cmd::Ledger { json } => print_ledger(&infused()?.config, json),
        Cmd::Ghost => {
            println!("{}", serde_json::to_string_pretty(&here(&infused()?)?)?);
            Ok(())
        }
        Cmd::Environment { json } => print_environment(&infused()?, json),
        Cmd::Verb(v) => match verb(v)? {
            0 => Ok(()),
            n => bail!("finished, with {n} step(s) left alone; see above"),
        },
    }
}

fn verb(v: Verb) -> Result<u8> {
    use shell_claude::{dry_run, install, package, rollback, status, uninstall};
    // Only the verbs that read a project ask where they run: a hook must
    // still answer when its working dir is gone.
    let cwd = || std::env::current_dir().context("cannot read the working dir");
    match v {
        Verb::Validate(c) => install::validate(&c.setup()?).map(|()| 0),
        Verb::Install { checkout, prefix: Some(prefix), exe, .. } => {
            let s = checkout.setup()?;
            // Its own plugin only: nix runs this on the plugin alone.
            install::validate_plugin(&s)?;
            let v = package::install(&s.plugin(), &exe.unwrap_or(s.exe.clone()), &prefix)?;
            println!("installed ghost {v} into {}", prefix.display());
            Ok(0)
        }
        Verb::Install { checkout, dry_run: true, .. } => dry_run::dry_run(&checkout.setup()?),
        Verb::Install { checkout, .. } => install::install(&checkout.setup()?),
        Verb::Uninstall(c) => uninstall::uninstall(&c.setup()?),
        Verb::On { scope } => switched(true, &scope, &cwd()?),
        Verb::Off { scope } => switched(false, &scope, &cwd()?),
        Verb::Status(c) => status::status(&c.setup()?, &cwd()?),
        Verb::Rollback(c) => rollback::rollback(&c.setup()?),
    }
}

fn switched(on: bool, scope: &str, here: &std::path::Path) -> Result<u8> {
    let config = ConfigDir::from_env()?.context("HOME is not set")?;
    shell_claude::switch::switch(&shell_claude::plugins::Cli::from_env(config), on, scope, here)?;
    Ok(0)
}

fn infused() -> Result<Infusion> {
    let config = Config::from_env()?;
    // Where this shell keeps its own things, read the same way for every
    // command, so a config dir it cannot take fails them all alike.
    let dir = ConfigDir::from_env()?;
    let cache = Some(config.shells().join("claude"));
    Ok(Infusion {
        host: Host::from_env(),
        source: Box::new(Transcripts { projects: dir.as_ref().map(|d| d.projects()) }),
        installed: Box::new(Claude { config: dir, cache, vars: None }),
        config,
    })
}

fn answer(entry: fn(&Infusion, &Call) -> Result<Vec<Item>>, a: &CallArgs) -> Result<()> {
    let items = entry(&infused()?, &call(a)?)?;
    match (&a.claude_event, a.json) {
        (Some(_), _) if items.is_empty() => {}
        (Some(event), _) => {
            let context: String = items.iter().map(|i| i.text.as_str()).collect();
            println!(
                "{}",
                json!({"hookSpecificOutput": {"hookEventName": event, "additionalContext": context}})
            );
        }
        (None, true) => println!("{}", json!({ "items": items })),
        (None, false) => items.iter().for_each(|i| print!("{}", i.text)),
    }
    Ok(())
}

fn print_ledger(config: &Config, json: bool) -> Result<()> {
    let records = ledger::read(config)?;
    let (rows, dismissed) = (ledger::summary(&records), ledger::dismissed_count(&records));
    match json {
        true => println!(
            "{}",
            serde_json::to_string_pretty(&json!({"things": rows, "dismissed": dismissed}))?
        ),
        false => print!("{}", ledger::render(&rows, dismissed)),
    }
    Ok(())
}

fn print_environment(ctx: &Infusion, json: bool) -> Result<()> {
    let ghost = here(ctx)?;
    let rows = environment::derive(&ghost, &ctx.host);
    if json {
        println!("{}", serde_json::to_string_pretty(&rows)?);
        return Ok(());
    }
    for r in rows {
        let why = r.readiness.why().map(|w| format!(" ({w})")).unwrap_or_default();
        println!("{:<11} {} ({}){why}", r.readiness.label(), r.name, r.part);
    }
    ghost.not_understood.iter().for_each(|n| println!("not understood {n}"));
    Ok(())
}

fn here(ctx: &Infusion) -> Result<ghost::Ghost> {
    ctx.ghost(std::env::current_dir().ok().as_deref())
}

fn call(a: &CallArgs) -> Result<Call> {
    let json = match a.input.as_deref() {
        None => Value::Null,
        Some("-") => {
            let mut text = String::new();
            std::io::stdin().read_to_string(&mut text)?;
            serde_json::from_str(&text).context("--input - is not JSON")?
        }
        Some(text) => serde_json::from_str(text).context("--input is not JSON")?,
    };
    let read = hook::read(&json)?;
    Ok(Call {
        session: a.session.clone().or(read.session),
        carrier: a.carrier.into(),
        reset: a.reset,
        slice: a.slice.into(),
        at: read.at,
        prompt: read.prompt,
        close: read.close,
        input: read.own,
        used: read.used,
    })
}
