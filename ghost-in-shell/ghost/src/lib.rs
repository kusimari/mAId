//! What forms the ghost: every part present, fused into one ghost, and what
//! of it is ready where the session runs. See the initiative spec
//! `harness-core`, "What forms the ghost".
//!
//! Dependencies run down this list:
//!
//!   config       the ghost's own dirs
//!   markdown     sections, titles, blocks
//!   contract     what a bring-in declares
//!   installed    what the shell has installed
//!   binding      a config key's bound value
//!   parts        each repo's persona and bring-ins
//!   ghost        fusion into one ghost
//!   memory       a memory bring-in's files
//!   environment  the ghost as resolved here
//!   time         UTC stamps

pub mod binding;
pub mod config;
pub mod contract;
pub mod environment;
pub mod ghost;
pub mod installed;
pub mod markdown;
pub mod memory;
pub mod parts;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod time;

pub use ghost::{BringIn, Declared, Ghost, Manifest, Persona, Source, Tenure};

/// The concept's name: the bring-in contract's namespace, the ghost's
/// state dir and its MCP server.
pub const NAME: &str = "ghost-in-shell";
