//! The ghost's rollback: its profile one generation back, its plugin brought
//! to that generation, zombie untouched. See the initiative spec
//! `harness-core`, "Installing and wiring".

use crate::install::{place, revision_warning, Setup};
use anyhow::Result;

pub fn rollback(s: &Setup) -> Result<u8> {
    let to = s.profile().rollback()?;
    println!("ghost    rolled back to generation {to}");
    place(s)?;
    if let Some(w) = revision_warning(s)? {
        println!("{w}");
    }
    Ok(0)
}
