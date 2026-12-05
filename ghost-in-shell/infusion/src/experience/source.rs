//! Where a session is read from, behind one interface so experience works
//! across shells. Each shell hands in its own with the call's context.

use crate::call::Where;
use crate::experience::Bundle;
use anyhow::Result;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub struct Located {
    pub source: String,
    pub session: String,
    pub transcript: PathBuf,
    /// Its sub-sessions' own files.
    pub subs: Vec<PathBuf>,
}

pub trait SessionSource: Send + Sync {
    fn name(&self) -> &'static str;
    /// Find a session from its id, where the call says it is, or both.
    fn locate(&self, session: Option<&str>, at: &Where) -> Result<Located>;
    /// The whole session and its sub-sessions, every text in full.
    fn pack(&self, at: &Located) -> Result<Bundle>;
}
