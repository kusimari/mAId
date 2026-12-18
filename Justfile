_default:
    @just --list --unsorted --list-submodules

# ── modules ──────────────────────────────────────────────────────
# Per-area verbs live next to the area they operate on. Invoke as
# `just zombie::install-skills`, `just ghost::status`, `just kaimux::build`.
mod zombie
mod ghost 'ghost-in-shell/shell/claude/Justfile'
mod kaimux

# ── install ──────────────────────────────────────────────────────
# mAId has two modes. Zombie mode registers mAId's resources (skills,
# servers, plugins) with any agent, for every coding agent (or one:
# claude|kiro|codex|agy): `just zombie install|uninstall|status|rollback`.
# Ghost mode infuses the harness, Claude Code today: `just ghost ...`.
# The four verbs below are the zombie verbs' shortcuts.

# Zombie install: build this checkout into the mAId profile and point the agents at it.
install agent="":
    just zombie::install {{ quote(agent) }}

# Zombie rollback: return every agent to the install before this one.
rollback:
    just zombie::rollback

# Zombie uninstall: the plugin, the links, the MCP registration, and (for all agents) the profile.
uninstall agent="":
    just zombie::uninstall {{ quote(agent) }}

# Zombie status; `--whole`: check every part's list on each harness.
status agent="" whole="":
    just zombie::status {{ quote(agent) }} {{ quote(whole) }}

# ── memory ───────────────────────────────────────────────────────
# Your personal store is a checkout you own; see `just zombie::status-memory`.

# Set your personal memory store (an existing checkout); `just install` registers its server.
# A relative path is taken from where you ran just, not the checkout.
memory-store path:
    just zombie::set-memory-store {{ quote(if path =~ '^/' { path } else { invocation_directory() / path }) }}

# Copy each agent's own memory into a store dir, leaving the originals: --to <dir> [--project <path-prefix>].
memory-harvest *FLAGS:
    just zombie::harvest-memory {{ FLAGS }}

# The installable Macro test against this machine's real install, free.
[confirm("This reinstalls mAId several times and leaves no earlier install to roll back to. Continue? (y/N)")]
verify-install:
    zombie/tests/verify-install

# The same, also asking claude, kiro and codex what they see (9 model calls).
[confirm("This reinstalls mAId several times, leaves no earlier install to roll back to, and costs API credits (9 model calls). Continue? (y/N)")]
verify-install-paid:
    zombie/tests/verify-install --ask-agents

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
