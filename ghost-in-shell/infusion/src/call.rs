//! The call every entry point takes, and what it answers with: one shape
//! for every carrier, which the shell builds from its own input.

use crate::expression::delivery;
use ghost::config::Config;
use ghost::environment::Host;
use ghost::installed::Installed;
use ghost::Ghost;
use serde::Serialize;
use serde_json::Value;
use std::path::PathBuf;

/// How a carrier keeps what it is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Carrier {
    /// Kept in the session's history: send only what changed.
    Append,
    /// Sent with one call only: send everything every time.
    Transient,
    /// Asked for: return everything, and record it as sent.
    OnDemand,
}

/// How much of the genome a session is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Slice {
    #[default]
    Whole,
    /// A sub-agent's: who and what, without what waits for the person
    /// (the environment's detail and pending decisions).
    SubSession,
}

/// Where a call is, as far as the carrier knows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Where {
    /// The file the source holds the session in.
    pub transcript: Option<PathBuf>,
    pub cwd: Option<PathBuf>,
}

/// Why a session is done: it ended, or the person said so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Close {
    End,
    /// The person said so: a close, a reflect.
    Named(String),
}

/// What one carrier asks of one entry point.
#[derive(Debug, Clone)]
pub struct Call {
    /// The session, or sub-session, this call is for. Without one nothing
    /// can be remembered, so everything is answered every time.
    pub session: Option<String>,
    /// Decides what the session is sent again.
    pub carrier: Carrier,
    /// Forget what the session was sent before answering: after a
    /// compaction, a clear or a resume.
    pub reset: bool,
    pub slice: Slice,
    pub at: Where,
    pub prompt: Option<String>,
    pub close: Option<Close>,
    /// The person's own input, as they gave it: the reflector's findings
    /// and the person's decisions (`adaptation`).
    pub input: Value,
    /// The tool call an after-tool carrier saw.
    pub used: Option<crate::experience::journal::Used>,
}

impl Default for Call {
    fn default() -> Call {
        Call {
            session: None,
            carrier: Carrier::OnDemand,
            reset: false,
            slice: Slice::Whole,
            at: Where::default(),
            prompt: None,
            close: None,
            input: Value::Null,
            used: None,
        }
    }
}

/// A sub-session's id: `<session>.<agent>`, or `<session>.a-<hash>` when
/// that would not be a plain id. A carrier that runs sub-agents names
/// them its own way; the id a record can hold is this.
pub fn sub_session(session: &str, agent: &str) -> String {
    let joined = format!("{session}.{agent}");
    match delivery::check_id("session id", &joined) {
        Ok(()) => joined,
        Err(_) => format!("{session}.a-{:016x}", delivery::fnv1a(agent)),
    }
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Item {
    pub id: String,
    pub text: String,
    pub data: Value,
}

/// What every entry point infuses the ghost through. See the initiative
/// spec `harness-core`, "The five entry points".
pub struct Infusion {
    pub config: Config,
    pub host: Host,
    pub source: Box<dyn crate::experience::source::SessionSource>,
    pub installed: Box<dyn Installed>,
}

impl Infusion {
    pub fn ghost(&self, here: Option<&std::path::Path>) -> anyhow::Result<Ghost> {
        Ghost::from(&*self.installed, here)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sub_sessions_id_is_its_agents_name_or_a_hash_of_it() {
        assert_eq!(sub_session("s1", "a7"), "s1.a7");
        let long = sub_session("s1", &"x/".repeat(80));
        assert!(long.starts_with("s1.a-") && delivery::check_id("id", &long).is_ok(), "{long}");
    }
}
