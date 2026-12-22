# Feature: zombie-mode

## Git Setup

- Branch: `feat/zombie-mode/work`
- Base: `initiative/harness-core` at `0a48c05`

## Feature Brief

mAId has two modes, in the user's terms. **Zombie mode** registers mAId's
AI resources (skills, servers, plugins) with any agent: Claude Code,
codex, kiro, agy. The agent runs as its vendor shipped it. **Ghost mode**
infuses the agentic harness (Claude Code today). Until now the first was
called "plain". This renames it "zombie" everywhere it names the concept,
and leaves the ordinary English word alone.

Part of initiative: [[harness-core]]

## Handoff

- **Stage:** closed

### Crossings
<!-- Append one line per crossing. Never edit or delete a line. -->
- planning → dev
- dev → review
- review → closure
- closure → closed

## Requirements

- R1. `just zombie install|uninstall|status|rollback` work, each with an
  optional agent where the verb took one before (`rollback` turns the
  whole profile back, so it takes none). The root has no shortcuts to
  them; `./install` runs `just zombie install`.
- R2. Every other zombie verb is `just zombie::<verb>` (was
  `just plain::<verb>`).
- R3. What a person reads says "zombie" for the concept: `just ghost
  install` prints `zombie   reused` (or that it would install zombie
  mode), the revision
  warning reads `zombie at X, ghost at Y`, `just ghost status` prints a
  `zombie` line, and help, errors and docs say the same.
- R4. The ordinary word "plain" ("plain text", "a plain unit of its
  standard", "plain words", "launched plain") is untouched.
- R5. No behaviour changes beyond the names.

## Test Strategy

The existing suites prove R5 once renamed; the string tests prove R3.

- `just ci` (fmt, clippy, check, validate, the workspace tests,
  including the ghost CLI test that pins the dry-run's `zombie` line and
  the warning test that pins `zombie at ..., ghost at ...`).
- `claude_live` and `claude_installed` against the real Claude Code
  binary (free).
- `ghost-in-shell/tests/rollback`, which greps `zombie   reused` and
  the zombie status line.
- `nix build .#default .#ghost`.
- In a temp HOME: `just zombie status`, `just zombie install --help` (just's
  own `--usage` form for the recipe) and `just ghost status`.
- A classified grep for `plain`: every hit left is the ordinary word or
  history (list below).

## Design

- `git mv plain zombie`; package and binary `zombie`; `use plain::` →
  `use zombie::`. Modules keep their names. `stage::plain` (stages the
  zombie package) becomes `stage::zombie`.
- The ghost's reuse check keeps its shape, named for the concept:
  `reuse::ZOMBIE`, `zombie_plugin`, `this_checkouts_zombie`,
  `zombie_env`, and the ghost record's value key `zombie` (was `plain`;
  no record on disk holds it).
- The four top-level verbs move into `zombie/Justfile` as `install`,
  `uninstall`, `status`, `rollback`; the root Justfile's verbs call
  them. `mod zombie`.
- Docs: README (with a two-line statement of the two modes),
  `specs/project.md`, the initiative spec's main body (above `##
  Streams`), and the current-state sections of feature specs and
  backlog items. "Plain, then the ghost" becomes "Zombie, then the
  ghost"; "Plain and ghost on Claude Code" becomes "Zombie and ghost on
  Claude Code", and the code comments that cite them follow.

## Implementation Plan

- [x] Code: the crate, its dependents, flake, Cargo, Justfiles, scripts,
  strings, tests.
- [x] Docs, and the classified hit list in this spec.
- [x] Gates: `just ci`, `claude_live`, `claude_installed`, rollback, nix
  build, the temp-HOME checks.

## Classified hits

From `git grep -n -i plain` before the change (946 lines in 157 files)
and after it.

**Concept, renamed** (every hit in each file unless an ordinary one is
named below):

- The crate: `plain/` → `zombie/` (package, bin, `use`, `stage::zombie`,
  `CARGO_BIN_EXE_zombie`, its Justfile and `env.just`, its tests and
  scripts, help and error prefixes `zombie:`), and the conformance case
  `install-record-entries` (its record `zombie.json`, package `zombie`).
- Its dependents: `Cargo.toml`, `Cargo.lock`, `flake.nix`
  (`zombie-bin`), the root `Justfile` (`mod zombie`, the four shortcuts),
  `ghost-in-shell/README.md`, `ghost-in-shell/shell/claude/` (`Cargo.toml`,
  `Justfile`, `cli.rs`, `dry_run.rs`, `install.rs`, `installed.rs`,
  `installed/records.rs`, `main.rs`, `package.rs` line 24, `plugins.rs`,
  `reuse.rs`, `rollback.rs`, `status.rs`, `switch.rs`, `transcript.rs`
  line 12, `uninstall.rs`), `ghost-in-shell/tests/` (`Cargo.toml`,
  `rollback`, `src/lib.rs`, `claude_installed.rs`, `claude_paid.rs`,
  `cli.rs`, `mcp.rs`, `shipped.rs`, `shipped_fit.rs` line 11,
  `status_conformance.rs`), `resources/browser/launch` and
  `resources/browser/manage` (lines 5, 8, 12, 131, 352).
- Docs: `README.md` (lines 14, 21, 134-171, 213, 265, 277, 308, 326),
  `specs/project.md` (all but the six named below),
  `specs/initiative/harness-core.md` above `## Streams` (lines 26, 30,
  278, 349-350, 474-611, 742), and the current-state sections of
  `specs/feature/ghost-package.md`, `live-shell.md` (11, 16, 73's first
  word, 114, 128, 129, 151), `drift-measure.md` (46, 90),
  `ghost-in-shell-name.md` (44, 80), `rewrite.md` (162), `simplify.md`
  (71), and backlog `drop-old-part-lists`, `ghost-install-scope`,
  `justfile-argument-quoting`, `reuse-check-untracked-resources`.

**Ordinary word, left** (all remaining hits outside history):

- Code: `ghost-in-shell/ghost/` (`binding.rs` an env var named `PLAIN`
  in a test, `contract.rs` "a plain unit", `environment.rs` and
  `parts.rs` a fixture named `plain`, `memory.rs` a plain path);
  `ghost-in-shell/infusion/` (`guards.rs`, `saves.rs`, `tests.rs`,
  `call.rs`, `candidate.rs`, `delivery.rs`, `drift.rs`, `essentials.rs`,
  `fit.rs`, `genome.rs`: plain paths, ids, data, lines, words, and
  fixtures named `plain`); `shell/claude/src/mcp.rs` (`text/plain`),
  `package.rs` ("plain characters", `plainly`), `transcript.rs` ("plain
  JSON"); `tests/shipped_fit.rs` (a plain dir), the `bring-in-states`
  fixture skill `plain`; `zombie/src/check.rs` (`plainly`), `drive.rs`
  (the unstressed prompt, a fixture), `reads.rs` (a plain config path),
  `record.rs` (an item placed without a path), `shared.rs` ("a plain
  `anyhow!`"), `validate.rs` ("# Plain markdown."), the `claude-agents`
  conformance fixture's agent `plain`; `kaimux/tests/` (a plain shell or terminal).
- Skills, untouched: `browser`, `kdevkit` (`SKILL.md` "explains",
  `interviews.md`, `phases/dev.md`), `kreviewkit`, `kyodakit`, `notes`
  ("explaining"), `writing-style`, and the `.smoke` fixtures ("explain").
- Docs: `README.md` (a plain dir, plain skills, a plain-text file);
  `specs/project.md` (20 "launched plain", 411, 606 and 2099 "a plain
  (standard) unit", 457 "Plain facts only", 888 "a plain `/memories`
  path"); the initiative's Goal ("I launch plain") and lines 170, 251,
  300, 376, 768 ("a plain (standard) unit"); `initiative/my-harness.md`
  and `initiative/installable.md`; and in feature specs and backlog,
  "plainly", "plain text", "plain markdown", "plain shell", "plain
  baseline", "plain `--force`", "plain merge", "plain data", "plain
  facts", "a plain Claude Code session", "plain `just status`", "plain
  skills", and words that contain it ("explain", "complaint").

**History, left as written:** the initiative's Streams table and
Decision Log, and the Handoff, Session Log and Decision Log of 20 closed
feature specs (123 lines in all).

## Session Log

- The output label keeps its nine-character column: `zombie   ` (was
  `plain    `), so `ghost install` and `ghost status` lines still align.
- `cargo fmt` reflowed lines the longer name pushed past the width.
- Gates: `just ci` (724 passed, 23 ignored), `claude_live` (11) and
  `claude_installed` (1) against Claude Code 2.1.351, `rollback` (65
  checks), `nix build .#default .#ghost`. In a temp HOME, `just zombie
  status`, `just status`, `just --usage install`, `just ghost status` and
  `just ghost install --dry-run` print the `zombie` lines (the dry run
  needs nix's own config, so XDG_CONFIG_HOME stays real, as in
  `rollback`).
- Code review (correctness, one cycle): PASS WITH NOTES, no Must Fix.
  Acted on: `resources/browser/manage` line 12 named the concept; the
  skill check's repo pointers now catch `just zombie <verb>` as well as
  `just zombie::` (test watched failing first); `just zombie` alone lists
  its verbs instead of running install. Accepted: the old `plain` value
  key is not read (Carry forward).
- Review briefing: no defects. It raised three items for the user's
  judgement: the old record key (accepted, see the Decision Log); the
  zombie verbs failing from a subdirectory, which is older than this
  change (filed as backlog `zombie-verbs-from-any-directory`); and the two
  small behaviour changes beyond names (`just zombie` lists its verbs,
  and the repo-pointer check catches `just zombie <verb>`), which are
  named in the squash message.
- Closure: project.md's Mission, Architecture, Layout and Testing were
  edited in dev; nothing more changed. The backlog answer is none
  closed. Two backlog edits were made: `justfile-argument-quoting` now
  names where the unquoted arguments live after the move, and
  `zombie-verbs-from-any-directory` is new.

- 2026-12-18 · after closure: the root's mode-verb shortcuts were removed
  (`062c5d1`, user's ruling; `just ci` passed), and zombie and ghost verbs
  were made to work from any directory (`f2736e0`; `just ci` 724 passed,
  rollback 69 checks; backlog zombie-verbs-from-any-directory removed).

## Decision Log

- Closed feature specs: their current-state sections (Brief,
  Requirements, Design, Test Strategy, Plan) are renamed, including
  `plain/` paths, which are `zombie/` today; their Handoff, Session Log
  and Decision Log are history and stay.
- `just zombie rollback` takes no agent: it turns the whole profile back,
  as `just rollback` did.
- Sibling recipes inside `zombie/Justfile` run through `self` (`just -f`
  on that file), as `rollback-profile` already did, so the zombie verbs
  work with or without the root Justfile; `setup` and `rollback-profile`
  became `install` and `rollback`.
- The ghost record's old `plain` key is not read for compatibility: only
  initiative-branch builds ever wrote it, and the real install (`main`)
  has no ghost record.
