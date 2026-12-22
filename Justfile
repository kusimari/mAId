_default:
    @just --list --unsorted --list-submodules

# ── modules ──────────────────────────────────────────────────────
# Per-area verbs live next to the area they operate on. mAId has two
# modes, and the root has no verbs of either: zombie mode registers mAId's
# resources (skills, servers, plugins) with every coding agent, or one
# (claude|kiro|codex|agy): `just zombie install|uninstall|status|rollback`.
# Ghost mode infuses the harness, Claude Code today: `just ghost ...`.
# kaimux builds the pane orchestrator: `just kaimux build`.
mod zombie
mod ghost 'ghost-in-shell/shell/claude/Justfile'
mod kaimux

# ── workspace hygiene ────────────────────────────────────────────
# These verbs operate on the Rust workspace itself. They never touch
# $HOME or AI tools.

# Workspace unit tests for every member.
test:
    cargo test --workspace

fmt:
    cargo fmt --all

fmt-check:
    cargo fmt --all --check

lint:
    cargo clippy --workspace --all-targets -- -D warnings

check:
    cargo check --workspace

# Every ghost-in-shell declaration the ghost will read.
validate:
    just ghost::validate

# Full workspace quality + test gate.
ci: fmt-check lint check validate test
