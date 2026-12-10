//! The ghost in Claude Code: it wires `ghost` and `infusion` into this one
//! shell. See the initiative spec `harness-core`, "System design" and
//! "On Claude Code".

pub mod hook;
pub mod install;
pub mod installed;
pub mod mcp;
pub mod package;
pub mod plugins;
pub mod reuse;
pub mod rollback;
pub mod status;
pub mod switch;
pub mod transcript;
pub mod uninstall;
pub mod validate;

/// Test fixtures shared by the modules' tests: the fixture session lives
/// with the tests that span crates (`ghost-in-shell/tests/fixtures`).
#[cfg(test)]
pub(crate) mod fixtures {
    use std::fs;
    use std::path::{Path, PathBuf};

    /// The fixture Claude Code session (`tests/fixtures/claude/-work`).
    pub const SESSION: &str = "0b7c6a8e-1111-4222-8333-944455556666";

    /// A copy of the fixture projects dir at `<dir>/claude`.
    pub fn claude_projects(dir: &Path) -> PathBuf {
        let to = dir.join("claude");
        copy(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/claude"),
            &to,
        );
        to
    }

    fn copy(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for e in fs::read_dir(from).unwrap().flatten() {
            let t = to.join(e.file_name());
            match e.file_type().unwrap().is_dir() {
                true => copy(&e.path(), &t),
                false => {
                    fs::copy(e.path(), t).unwrap();
                }
            }
        }
    }
}
