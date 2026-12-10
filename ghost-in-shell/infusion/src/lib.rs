//! infusion: the five entry points, one file each, answering the same way
//! for any carrier. See the initiative spec `harness-core`, "The five entry points".
//!
//!   call         the call every entry point takes, and the items it answers with
//!   genome       who the session is, at its start
//!   expression   what this turn needs: fit, recall, the work's record, delivery
//!   experience   a session packed: said, told, did, touched, friction
//!   sleep        marks: sessions waiting to be reflected on
//!   adaptation   findings, guards, the decision batch, routes, the ledger
//!   files        writing the ghost's own files whole

pub mod adaptation;
pub mod call;
pub mod experience;
pub mod expression;
pub mod files;
pub mod genome;
pub mod sleep;

pub use adaptation::adaptation;
pub use call::{Call, Carrier, Close, Infusion, Item, Slice, Where};
pub use experience::experience;
pub use expression::expression;
pub use genome::genome;
pub use sleep::sleep;

/// What the modules' own tests share.
#[cfg(test)]
pub(crate) mod testing {
    use crate::call::{Call, Carrier, Infusion, Where};
    use crate::experience::source::{Located, SessionSource};
    use crate::experience::{Bundle, Entry, Who};
    use anyhow::{bail, Result};
    use ghost::config::Config;
    use ghost::environment::Host;
    use ghost::testing::Fixture;
    use ghost::Ghost;
    use std::fs;
    use std::path::Path;

    /// The ghost of the fixture units under `dir`.
    pub fn ghost_of(dir: &Path) -> Ghost {
        Ghost::from(&Fixture::new(dir), None).unwrap()
    }

    /// A memory declaration for `persona`, its store bound as `store`.
    pub fn memory(persona: &str, store: &str) -> serde_json::Value {
        ghost::testing::bound(
            serde_json::json!({"contract": 1, "scope": "session", "job": format!("{persona} memory"),
                "persona": persona, "config": {"store": {"about": "the store"}},
                "state": {"permanent": "store"}}),
            serde_json::json!({ "store": store }),
        )
    }

    /// A shell with no session source: what a test that reads no session
    /// hands in. Reading one says so rather than reaching for a file.
    pub struct NoSource;

    impl SessionSource for NoSource {
        fn name(&self) -> &'static str {
            "none"
        }

        fn locate(&self, _: Option<&str>, _: &Where) -> Result<Located> {
            bail!("no session source here")
        }

        fn pack(&self, _: &Located) -> Result<Bundle> {
            bail!("no session source here")
        }
    }

    /// A session source whose file holds one entry a line: a line starting
    /// `said ` is something said, any other is the shell's own and packs as
    /// nothing, as a shell's bookkeeping does.
    pub struct SaidLines;

    impl SessionSource for SaidLines {
        fn name(&self) -> &'static str {
            "said-lines"
        }

        fn locate(&self, _: Option<&str>, at: &Where) -> Result<Located> {
            let Some(t) = at.transcript.clone() else {
                bail!("no file named");
            };
            Ok(Located {
                source: self.name().into(),
                session: "s".into(),
                transcript: t,
                subs: vec![],
            })
        }

        fn pack(&self, at: &Located) -> Result<Bundle> {
            let said = fs::read_to_string(&at.transcript)?
                .lines()
                .filter_map(|l| l.strip_prefix("said "))
                .map(|t| Entry {
                    at: String::new(),
                    who: Who::Agent,
                    kind: None,
                    text: t.into(),
                    truncated: false,
                })
                .collect();
            Ok(Bundle {
                said,
                ..Bundle::default()
            })
        }
    }

    /// A context whose ghost is the fixture units under `dir`, its state
    /// in `<dir>/state`, reading no session.
    pub fn ctx(dir: &Path) -> Infusion {
        Infusion {
            config: Config {
                state: dir.join("state"),
                candidates: true,
            },
            host: Host::default(),
            source: Box::new(NoSource),
            installed: Box::new(Fixture::new(dir)),
        }
    }

    pub fn call(session: Option<&str>, carrier: Carrier, reset: bool) -> Call {
        Call {
            session: session.map(str::to_string),
            carrier,
            reset,
            ..Call::default()
        }
    }
}
