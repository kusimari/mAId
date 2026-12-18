//! The command line: each entry point, the ghost's own verbs, and the call
//! shape every carrier gives. The help each value gets is the person's.

use anyhow::Result;
use clap::{Parser, Subcommand};
use infusion::call::{Carrier, Slice};
use shell_claude::install::Setup;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum CarrierArg {
    /// Kept in the session's history: send only what changed.
    Append,
    /// Sent with one call only: send everything every time.
    Transient,
    /// Asked for: return everything, and record it as sent.
    OnDemand,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum SliceArg {
    /// All of it.
    Whole,
    /// A sub-agent's: who and what, without what waits for the person.
    SubSession,
}

impl From<CarrierArg> for Carrier {
    fn from(a: CarrierArg) -> Carrier {
        match a {
            CarrierArg::Append => Carrier::Append,
            CarrierArg::Transient => Carrier::Transient,
            CarrierArg::OnDemand => Carrier::OnDemand,
        }
    }
}

impl From<SliceArg> for Slice {
    fn from(a: SliceArg) -> Slice {
        match a {
            SliceArg::Whole => Slice::Whole,
            SliceArg::SubSession => Slice::SubSession,
        }
    }
}

#[derive(Parser)]
#[command(
    name = "ghost-claude",
    about = "The core of my harness: the entry points, the ghost and the environment."
)]
pub struct Cli {
    #[command(subcommand)]
    pub cmd: Cmd,
}

/// The call shape every entry point takes.
#[derive(clap::Args)]
pub struct CallArgs {
    /// The session (or sub-session) this call is for.
    #[arg(long)]
    pub session: Option<String>,
    /// How the carrier keeps what it is given.
    #[arg(long, value_enum, default_value_t = CarrierArg::OnDemand)]
    pub carrier: CarrierArg,
    /// Forget what this session was sent first (after a compaction, a clear or a resume).
    #[arg(long)]
    pub reset: bool,
    /// The carrier's own input as JSON; `-` reads it from stdin.
    #[arg(long)]
    pub input: Option<String>,
    /// How much of the genome to give: a sub-agent takes `sub-session`.
    #[arg(long, value_enum, default_value_t = SliceArg::Whole)]
    pub slice: SliceArg,
    /// Print the items as JSON instead of their text.
    #[arg(long, conflicts_with = "claude_event")]
    pub json: bool,
    /// Answer as a Claude Code hook for this event: its JSON output with
    /// the items as `additionalContext`, and always exit 0, since exit 2
    /// blocks the prompt and any other failure shows the person an error.
    #[arg(long, value_name = "EVENT")]
    pub claude_event: Option<String>,
}

#[derive(Subcommand)]
pub enum Cmd {
    /// Who the session is: personas, bring-ins, environment, pending.
    Genome(CallArgs),
    /// What this turn needs: the essentials that changed, their short form
    /// once drifted, and candidates (memories, near fits).
    Expression(CallArgs),
    /// What happened in a session, packed; with none named, the sessions
    /// waiting to be reflected on.
    Experience(CallArgs),
    /// Keep a call to a memory's declared write or delete in the session's save journal.
    Journal(CallArgs),
    /// Mark a session for sleep: its end, or a close or reflect.
    Sleep(CallArgs),
    /// Turn experience into changes: the reflector's brief, then the
    /// decision batch, then what the person's decisions applied.
    Adaptation(CallArgs),
    /// What reflections saw and the person decided, counted by thing.
    Ledger {
        #[arg(long)]
        json: bool,
    },
    /// The ghost, every part fused, as JSON.
    Ghost,
    /// Each bring-in's readiness where this runs.
    Environment {
        #[arg(long)]
        json: bool,
    },
    /// Serve the on-demand carrier as an MCP server on stdio: the genome
    /// as a resource and a prompt; expression, sleep, waiting and adaptation
    /// as tools.
    Mcp {
        /// The environment variable that holds the shell's session id.
        #[arg(long, value_name = "NAME")]
        session_env: Option<String>,
    },
    #[command(flatten)]
    Verb(Verb),
}

/// The ghost's own install, on and off, and what it sees.
#[derive(Subcommand)]
pub enum Verb {
    /// Check every `ghost-in-shell` declaration in the checkout's resources and the ghost's plugin.
    Validate(Checkout),
    /// Install the ghost: its profile, zombie's install when Claude Code
    /// does not have this checkout's, its plugin, its record. With
    /// `--prefix`: only the package, into that dir (a new or empty dir, or
    /// an earlier install of it, which is replaced whole).
    Install {
        #[command(flatten)]
        checkout: Checkout,
        #[arg(long)]
        prefix: Option<PathBuf>,
        /// With `--prefix`: the executable to put in it (default this one).
        #[arg(long, requires = "prefix")]
        exe: Option<PathBuf>,
        /// Print what the install would do and where, and write nothing.
        #[arg(long, conflicts_with = "prefix")]
        dry_run: bool,
    },
    /// Remove the ghost's plugin, profile and record; zombie stays.
    Uninstall(Checkout),
    /// Switch the ghost on at a scope (user, project or local).
    On {
        #[arg(default_value = "user")]
        scope: String,
    },
    /// Switch the ghost off at a scope (user, project or local).
    Off {
        #[arg(default_value = "user")]
        scope: String,
    },
    /// The ghost's install and what it sees, from here.
    Status(Checkout),
    /// The ghost's profile one generation back; zombie stays.
    Rollback(Checkout),
}

/// The checkout an install verb works from.
#[derive(clap::Args)]
pub struct Checkout {
    /// The mAId checkout (default: the working dir).
    #[arg(long, default_value = ".")]
    pub root: PathBuf,
}

impl Checkout {
    pub fn setup(&self) -> Result<Setup> {
        Setup::from_env(&std::path::absolute(&self.root)?)
    }
}

/// The CLI's enums mirror infusion's, so a value infusion gains and this
/// shell does not would be unreachable from a command line. These matches
/// are over infusion's own, so that does not compile.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_carrier_and_slice_infusion_has_can_be_asked_for() {
        let carrier = |c: Carrier| match c {
            Carrier::Append => CarrierArg::Append,
            Carrier::Transient => CarrierArg::Transient,
            Carrier::OnDemand => CarrierArg::OnDemand,
        };
        for c in [Carrier::Append, Carrier::Transient, Carrier::OnDemand] {
            assert_eq!(Carrier::from(carrier(c)), c);
        }
        let slice = |s: Slice| match s {
            Slice::Whole => SliceArg::Whole,
            Slice::SubSession => SliceArg::SubSession,
        };
        for s in [Slice::Whole, Slice::SubSession] {
            assert_eq!(Slice::from(slice(s)), s);
        }
    }
}
