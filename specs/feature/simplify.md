# Feature: simplify

## Git Setup

- Branch: `feat/simplify/work`
- Base: `initiative/harness-core`

## Feature Brief

The core brought to what the design needs, every feature kept: the
design-conformance review's ranked plan, steps 1 to 10, then comments
only for decisions, an idiomatic pass, and well-maintained libraries for
MCP, markdown, dates and atomic writes. Nothing a person sees changes.

Part of initiative: [[harness-core]]

## Handoff

- **Stage:** closed
- **Ready for:** the ringmaster's squash-merge into
  `initiative/harness-core`
- **Carry forward:** the initiative spec's concept table, contract
  `state` row, layout tree and file table still describe tiers, routes,
  `old_name.rs`, `reinforcement` and `trait Shell`; the exact edits are
  the ringmaster's. No paid run has checked the reflector's edited prompt.
- **Deliberately left:** a shared install plan and one readiness
  `Display`; old-shape pending files; step 11. None is wanted work beyond
  what the Decision Log says, so no backlog item is filed.

### Crossings
<!-- Append one line per crossing. Never edit or delete a line. -->
- planning → dev
- dev → review
- review → closure
- closure → closed

## Requirements

- R1. Every behaviour the initiative spec states holds as before: the
  genome, the prefix and its drift, sleep, reflection with its guards,
  saves judged at reflection, the ledger summary, `ghost install
  --dry-run`, memory candidates (read as they are today), install, on/off,
  status, rollback and uninstall.
- R2. The on-demand server answers the same `ghost-in-shell://genome`
  resource, `genome` prompt and `expression` tool.
- R3. `infusion` knows no shell: no Claude tool names, no adapter name.
- R4. One definition of a memory bring-in.

## Test Strategy

The guards are the existing suites, as the review names them per step:
`just ci` (unit, conformance, shipped, cli, mcp, entry points, adaptation
with the real memory server), `claude_live` and `claude_installed`
(free, real Claude Code), `ghost-in-shell/tests/rollback`, and `nix build
.#default .#ghost`. Tests that only exercised a removed path (old names,
the part-list reader, file tiers, dead routes) go with it; fixtures move
to installed units with temp manifests.

## Design

The review's "Simpler shape" per concept, with these rulings:

- The old name `my-harness` goes everywhere in the core (the work part
  declares nothing yet; the real install never ran the ghost).
- Bring-in file tiers go; `state.permanent` stays as the memory's store.
- A memory bring-in is one that declares a permanent tier, its store. Its
  `index` config key is optional (user, 2026-12-05): with one it gets
  candidates, without one it gets none and is still ready and still
  works. Folded into step 3.
- Fixtures naming old files (`maid-harness.json`) are rewritten to units.
- The older rules-file move and zombie's old part lists stay (step 11 is
  out).
- Libraries: `rmcp` for the MCP server and the memory client,
  `pulldown-cmark` for headings and sections, `jiff` for dates,
  `tempfile` for atomic owner-only writes; each pinned in `Cargo.lock`
  and weighed by the crates it pulls in.

## Implementation Plan

- [x] 1. Drop old-name compatibility.
- [x] 2. One bring-in model, read once.
- [x] 3. One memory module.
- [x] 4. Drop bring-in file tiers.
- [x] 5. Shell knowledge out of infusion.
- [x] 6. Adaptation entry and housekeeping.
- [x] 7. Expression consolidation.
- [x] 8. Read the shell once per call.
- [x] 9. Install verbs.
- [x] 10. One session source per shell.
- [x] 11. Libraries: rmcp, pulldown-cmark, jiff, tempfile.
- [x] 12. Comments only for decisions.
- [x] 13. Idiomatic pass.

## Session Log

- Baseline at `d81d976`: `nix develop -c just ci` green, 738 passed, 20
  ignored. Non-test lines: ghost 1,862, infusion 5,961, shell/claude
  2,789 (code, comment and blank counted apart in the reply).

- After the plan: `nix develop -c just ci` green (731 passed, 20
  ignored); `claude_live` 9 and `claude_installed` 1 passed at the step 3,
  5, 7 and library commits; `ghost-in-shell/tests/rollback` 65 checks
  passed at steps 9 and the library commit; `nix build .#default .#ghost`
  builds.

- Review cycle 1: correctness FAIL (high: the stored experience kept each
  file write's text uncut), security and comment-hygiene PASS WITH NOTES.
  Fixed: `capped` cuts what a write wrote; the memory client kills a hung
  server (`kill_on_drop`) and bounds its shutdown apart from the calls;
  the `<dir>/<file>` guard on a habit's index is back; the atomic write
  keeps the mode only of a regular file; the whys the review named.

- Review cycle 2: all three lenses PASS WITH NOTES. Fixed: a block whose
  inline span wraps is one line again; two whys. Left: pending files of
  the old shape no longer parse (no ghost has run on a real install, so
  none exist); a cache file chmod'ed loose by hand keeps its mode; a
  crash can leave a random-named temp file.

- Closure backlog answer: `drop-my-harness-compat` (step 1) and
  `harness-source-declared` (step 5, `Installed::adapter`) are done and
  removed. `drop-old-part-lists` stays (step 11 is out).

## Decision Log

- Step 4 runs before step 3 · why: with file tiers gone, "declares a
  permanent tier" is exactly a memory, so step 3 can make it the one
  definition and the index optional without a tier case in between ·
  cost if wrong: none, each commit is green.
- The contract's `state` keeps only `permanent`; `local` and `promote` go,
  and the reflector's prompt and brief no longer offer `tier` · why: no
  shipped declaration had a tier besides a memory's store (ruling
  2026-11-01) · cost if wrong: a tier comes back as a contract feature.
- The memory is read in `ghost::memory` (`Memory::of`, the index line
  parser, `contained`, `file_of`) and written in `adaptation::memory` (the
  server client, `create`, `run`) · why: `environment` in `ghost` checks
  the index for readiness, and `ghost` must not start a server · cost if
  wrong: none, both sides take the one `Memory`.
- Every reader of an index takes it through one containment rule; a
  habit write also needs it as `<dir>/<file>`, since the server serves
  that one dir (kept after review cycle 1).
- A memory with no index is ready and is written to, but its saves are
  not found or removable: the dir the server serves is the index's · why:
  the user's ruling makes the index optional for candidates; finding a
  save needs that dir · cost if wrong: such a memory needs a declared dir.
- The shell's adapter names its own bring-in through `Installed::adapter`,
  and the ghost keeps that bring-in's source as `Ghost::harness` · why:
  the shell is what knows its adapter, so no contract field and no name
  literal in `infusion` · cost if wrong: a shell that forgets to say has
  harness proposals with no source recorded, which the batch says.
- The shell passes a call's input through whole and `adaptation` reads
  its own keys with a serde `Input` · why: the shell's list of adaptation's
  keys (`hook.rs` `OWN`) had to be kept in step by hand · cost if wrong: a
  carrier field named like one of adaptation's keys would reach it.
- Save origin counts words with the same tokeniser as turn fit
  (`fit::words`) · why: one tokeniser; every save-origin test holds ·
  cost if wrong: a save's origin label differs on a two-letter word.
- Install and the dry run share the reuse check's words, not a whole
  plan; the three readiness views keep their own layouts · why: install
  learns the ghost's version by installing it, so a plan computed first
  builds the package twice; each readiness layout is what its tests and
  the rollback check read · cost if wrong: about 40 lines kept.
- `rmcp` serves the on-demand carrier and is the memory client; it is
  kept at its cost (38 crates on Linux: tokio, futures, tracing,
  schemars, uuid) · why: the official SDK follows the protocol as Claude
  Code moves to newer versions · cost if wrong: drop it for the ~250 lines
  it replaced. Its stricter protocol shows in the MCP tests: a request
  before `initialize`, or an `initialize` with no `clientInfo`, is refused,
  and a line that is not JSON is ignored, not answered.
- The test memory stub runs as a `/bin/sh` script, so the client's spawn
  needs no retry on a busy executable.
