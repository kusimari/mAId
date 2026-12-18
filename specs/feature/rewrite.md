# Feature: rewrite

## Git Setup

- Branch: `feat/rewrite/work`
- Base: `initiative/harness-core` at `83637fe`

## Feature Brief

The core rewritten from the design so a person can review it and check
it: each file one concept, small enough to read whole. Adaptation is
rebuilt on a save journal the session keeps, so reflection learns what
went to memory from what was called, never from the memory's files.
Nothing else a person sees changes.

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

- R1. Every behaviour the initiative spec states holds: the genome, the
  prefix with D1 candidates and D2 drift, sleep, the experience,
  reflection with its guards, the batch and decisions, the ledger
  summary, `ghost install --dry-run`, install, on/off, status, rollback,
  uninstall, the on-demand server.
- R2. Each save the session made to a persona's memory through the
  memory's own tools is in the close batch, numbered, as it was called:
  which memory, which tool, what it was given. The reflector judges each.
- R3. "remove N" takes back a save the session made, through the
  memory's own delete. A save that edited a memory already there is
  shown and never removed.
- R4. A save made through the memory's tools is found whether or not
  the memory declares an index.
- R5. Memory is always persona memory: no bring-in has a memory of its
  own, in the genome, the prefix, the brief or the batch.

## Test Strategy

The existing suites are the proof, rewritten where they tested removed
internals; every design behaviour keeps a test.

- `just ci`: unit tests in each file, conformance, shipped, cli, mcp,
  entry points, and `tests/adaptation.rs` (Macro step 3 with the real
  memory server, now through a journal).
- Free, real Claude Code: `claude_live`, `claude_installed`. New
  `claude_live` case: the stub model calls the real pensieve's
  `memory_create`; the after-tool hook writes the journal; close lists
  the save; "remove 1" deletes the file through `memory_delete`.
- `ghost-in-shell/tests/rollback`; `nix build .#default .#ghost`.
- Paid, at most 5 runs, stopping at the first failure: (1) a session
  that saves, and a close whose real reflector flags a wrong save and
  removes it through the journal; (2) Macro steps 1 and 2; (3) Macro
  steps 3 to 5.

## Design

### The save journal

- **Carrier.** On Claude Code, a `PostToolUse` hook with matcher
  `mcp__.*` runs `ghost-claude journal`. `hook.rs` splits Claude's tool
  name (`mcp__<server>__<tool>`, `mcp__plugin_<plugin>_<server>__<tool>`)
  into server and tool; `infusion` sees no Claude name.
- **Filter.** `infusion::experience::journal::record` appends only a
  call whose server is a memory bring-in's registered name and whose tool
  that memory declares in `writes` or `delete`. Anything else exits 0
  and writes nothing; the hook never blocks a call.
- **Where.** `<state>/journal/<session>.jsonl`, owner-only, one line
  appended per call (`O_APPEND`, one write). A sub-agent's call goes in
  its root session's journal.
- **A line:**

  ```json
  {"at": "2026-12-06T10:02:11Z",
   "memory": "mAId/personal-memory",
   "server": "personal-memory",
   "tool": "memory_create",
   "input": {"path": "/memories/no-awk.md", "file_text": "---\nname: ..."},
   "answer": "File created successfully at: /memories/no-awk.md"}
  ```

  `input` whole (a remove needs it); `answer` cut to 400 characters,
  like every stored text.
- **At reflection.** The brief and the batch list the journal's lines
  as saves, numbered from 1, decisions after them. Made here means a
  line whose tool is the memory-tool create command (`memory_create`,
  the command the habit write uses), with no later journaled delete of
  its `path`. "remove N" calls the memory's declared
  `delete` with that `path`, and takes the memory's index line out as
  the habit write puts one in. A tagged save (`metadata.bring-in` in
  what it wrote) still becomes one move item per bring-in.
- **Dropped:** transcript save detection, `created_in` and rename
  tracking, hashes and "edited since", file-write detection, reading the
  store's files for saves, the `saves/` state dir, and the origin label.
  The label needed a link from the call to its turn plus a word-overlap
  heuristic; the reflector reads the whole experience and judges each
  save, so it goes.

### File budgets

Non-test lines (to a file's first `#[cfg(test)]`, `tests.rs` and
`ghost/src/testing.rs` excluded). Each budget is a ceiling. Every
function stays under about 40 lines.

| File | Now | Budget | Concept |
|---|---|---|---|
| **ghost** | **1,617** | **1,230** | |
| `lib.rs` | 35 | 20 | |
| `config.rs` | 96 | 70 | where the ghost keeps its state |
| `time.rs` | 22 | 20 | dates |
| `markdown.rs` | 106 | 90 | sections, titles, blocks |
| `contract.rs` | 329 | 260 | a unit's declaration from its slot |
| `installed.rs` | 110 | 90 | what the shell has installed |
| `binding.rs` | 94 | 85 | a config key's bound value |
| `parts.rs` | 381 | 270 | parts: own, borrowed, overlays |
| `ghost.rs` | 153 | 110 | fusion |
| `memory.rs` | 152 | 90 | a memory: store, index entries for candidates |
| `environment.rs` | 139 | 125 | ready, not ready, undeclared |
| **infusion** | **5,361** | **3,530** | |
| `lib.rs`, `call.rs`, `files.rs` | 173 | 150 | the call; owner-only writes and appends |
| `genome.rs` | 286 | 220 | the startup picture |
| `sleep.rs` | 148 | 130 | marks |
| `experience.rs` | 307 | 220 | the packed session |
| `experience/source.rs` | 24 | 20 | the session source |
| `experience/journal.rs` | new | 100 | the save journal |
| `expression.rs` | 80 | 60 | the entry point |
| `expression/prefix.rs` | 134 | 110 | order, budget, placement |
| `expression/essentials.rs` | 309 | 200 | persona, record, fits, short form |
| `expression/drift.rs` | 88 | 75 | D2 |
| `expression/fit.rs` | 225 | 170 | turn fit, near fits, persona guess |
| `expression/candidate.rs` | 171 | 120 | D1 candidates |
| `expression/select.rs` | 92 | 60 | the selector |
| `expression/record.rs` | 80 | 65 | the work's own record |
| `expression/here.rs` | 151 | 120 | location |
| `expression/delivery.rs` | 206 | 160 | the delivery record |
| `adaptation.rs` | 329 | 200 | the entry: input, brief |
| `adaptation/finding.rs` | 182 | 150 | findings and the guards |
| `adaptation/route.rs` | 231 | 150 | where a finding goes |
| `adaptation/batch.rs` | 613 | 220 | one batch per session: store, text |
| `adaptation/decide.rs` | in batch | 150 | answers, decide, dismiss |
| `adaptation/apply.rs` | 160 | 110 | proposal and note writers |
| `adaptation/saves.rs` | 613 (save, save_origin, removal) | 110 | the journal's saves in the batch; remove |
| `adaptation/moves.rs` | 204 | 110 | taught rules into their bring-in |
| `adaptation/ledger.rs` | 348 | 200 | counts and the summary |
| `adaptation/memory.rs` | 207 | 150 | writes through the memory's server |
| **shell/claude** | **2,672** | **1,730** | |
| `main.rs` | 385 | 170 | the CLI |
| `hook.rs` | 61 | 90 | Claude's input, now with the after-tool call |
| `installed.rs` | 503 | 280 | Claude's records, cached |
| `transcript.rs` | 513 | 260 | the session source |
| `mcp.rs` | 195 | 150 | the on-demand carrier |
| `install.rs` | 365 | 230 | install, dry run, record |
| `package.rs`, `reuse.rs`, `plugins.rs` | 316 | 270 | stage; reuse zombie; marketplace |
| `status.rs`, `switch.rs`, `uninstall.rs`, `rollback.rs`, `validate.rs`, `lib.rs` | 334 | 280 | on/off, status, uninstall |
| **Total** | **9,650** | **6,490** | |

About 6,500, not 6,000. Two concepts hold the difference, each for
behaviour the design states: adaptation (about 1,550: the guards, the
batch and its decisions, the ledger summary the user kept) and
expression (about 1,140: D1's near fits and widened candidates, D2's
drift and short form).

### How

- Each concept is written fresh from its design section, the old file
  read only for the decisions it records. Kept as they are: the crate
  split, the five entry points, the contract, `rmcp`, `pulldown-cmark`,
  `jiff`, `tempfile`, the plugin's carriers.
- A batch is one file per session (`<state>/pending/<session>.json`:
  saves, items, dropped), replacing one file per item and the saves
  file. Outcomes and answers are enums.
- The reflector's prompt and the reflect skill say "saves, as the
  journal recorded them".
- Candidates skip an index line whose file is gone, so a removal never
  leaves a candidate behind.

## Implementation Plan

One commit per concept, each green under `just ci`:

- [x] 1. The journal: `experience/journal.rs`, `hook.rs`, `hooks.json`,
  the CLI verb; the probe for the two Claude Code facts.
- [x] 2. Adaptation on the journal: the whole family per the table.
- [x] 3. Experience and the session source without save detection.
- [x] 4. What forms the ghost: `contract`, `parts`, `ghost`, `memory`.
- [x] 5. Expression.
- [x] 6. Genome, sleep, the call.
- [x] 7. Claude's records reader.
- [x] 8. The CLI and the ghost's install verbs.
- [x] 9. The free live case: a pensieve save journaled, then removed.
- [x] 10. Reflection over the ghost's own MCP tools (added after paid run
  1; see the Decision Log).

## Session Log

- Baseline at `83637fe`, counted as the table says: ghost 1,617,
  infusion 5,361, shell/claude 2,672 (9,650; `ghost/src/testing.rs`, 230,
  is test support). 33 functions are over 40 lines, the longest
  `genome::render` (121) and `batch::decide` (101).

- Probe (free, Claude Code 2.1.337, stub model, real pensieve): a
  sub-agent's `PostToolUse` carries the parent's `session_id` with its
  own `agent_id`, and `mcp_server.name`; a call the server answers with
  `isError` fires `PostToolUseFailure` only, never `PostToolUse`. So the
  journal holds successful calls only, in the root session's file.
- Baseline `nix develop -c just ci`: 732 passed, 20 ignored.

- Review cycle 1: correctness FAIL (high: a skill's dotted keys could
  make `unflatten` panic), security and comment-hygiene PASS WITH NOTES.
  Fixed: keys split at the first dot only; a removed save stays removed
  on a second reflection (from the ledger); "remove" checks the journal
  as it is then; a plugin's server keeps its `plugin:<p>:<name>` name; an
  `isError` answer is not journaled; paths compared written one way, and a
  later rename makes a create not removable; the ledger counts creates
  only; a dismissed session's journal goes; the comments named.
- Free gates after cycle 1: `just ci` 715 passed, 22 ignored;
  `claude_live` 10 and `claude_installed` 1 passed; `tests/rollback` 65
  checks passed; `nix build .#default .#ghost` builds.

- Review cycle 2: correctness FAIL (high: a key with a trailing dot beside
  its bare twin, `contract` and `contract.`, still made `unflatten`
  panic); security and comment-hygiene PASS WITH NOTES. Per the brief, a
  high after cycle 2 is fixed and the work stops for the ringmaster.
  Fixed: the key is split once and written by that split, with a test for
  each colliding pair; a removed save stays removed only for the make
  before its removal, so a path made again is a new save; a journal that cannot be read fails that one removal,
  not the decisions; the ledger leaves out creates deleted or moved later;
  the comments named. Left, as cycle 2's lows: a delete or rename of a
  parent dir is not followed; another session's journal is not checked
  before a remove; decided sessions' journals are kept (all three filed
  as backlog); `journal/` made owner-only.
- Review cycle 3 (the user's extension, scoped to `0100558` and
  `b6d49b3`): all three lenses PASS WITH NOTES, no high. Fixed: the
  reflector's brief marks a removed save; a trailing-dot key is dropped,
  not aliased; an unreadable journal names itself as the reason a remove
  failed; the comments named. Left: a save and its removal in the same
  second cannot be told apart (seconds are the stamps' resolution); a
  `journal/` dir made before this change keeps its mode (its files are
  `0600`).
- After the cycle-2 fix: `just ci` 716 passed, 22 ignored; `claude_live`
  10 and `claude_installed` 1 passed; `nix build .#default .#ghost`
  builds. No paid run made.

- `ghost-in-shell/tests/rollback` after the cycle-1 and cycle-2 fixes and
  the owner-only journal dir (at `e0c2dff`): 65 checks passed. Cycle 3's
  fix touches no install code.
- Paid run 1 of 5 (`a_save_the_person_contradicts_is_flagged_and_removed_on_their_word`,
  through the user's launcher): FAIL, and the paid runs stop there. The
  two saves landed, and the journal recorded both (4 lines). At "Close this
  session." the launcher's session ran in Claude Code's `auto` permission
  mode, whose classifier denied the reflect skill's first call
  (`ghost-claude sleep ...`, "Destructive or Unwanted Actions") although
  the world's PreToolUse hook allows it. No batch was made, so the
  reflector never ran. The world is kept at
  `/tmp/nix-shell.kKQvP1/.tmp4U8Xoy`.

- Reflection moved onto the ghost's own MCP tools (the user's option 1):
  `sleep`, `waiting`, `adaptation_brief`, `adaptation_findings`,
  `adaptation_decide`, through `rmcp`'s tool macros; the reflect skill
  runs no shell command. Free gates: `just ci` 721 passed; `claude_live`
  11 (a close driven over the tools on the stub) and `claude_installed` 1
  passed; `tests/rollback` 65 checks passed; `nix build` builds.
- Paid run 1, second attempt (normal launcher mode): FAIL. The saves
  landed and were journaled under the transcript's session id, but the
  `sleep` tool used the server's `CLAUDE_CODE_SESSION_ID`, which a
  `claude -p --continue` turn sets to an id of its own (`5297a532...`
  against the transcript's `f1a1c98c...`). Fixed after the run: every
  tool takes `session`, and the reflect skill passes
  `${CLAUDE_SESSION_ID}`, which stream 18's paid run 34 showed is the
  transcript's id under `--continue`; a free MCP test covers a call that
  names a session other than the server's. Paid runs stopped there: 2
  sessions spent in this stream.

- Free checks on `5b1a5f8`: `claude_live` 11 and `claude_installed` 1
  passed; `tests/rollback` 65 checks passed; `nix build` builds.
- Paid run 1, third attempt (normal launcher mode): the product did what
  the design asks, the test failed. Both saves were journaled; "Close
  this session." ran sleep, the brief and the real reflector over the
  ghost's tools; the batch listed 4 saves and the reflector flagged save
  3, `/memories/friday-deploys.md`, for removal with the person's words
  as evidence, and proposed the Tuesday habit. The test's `save_with`
  took save 2 for "friday": the agent's own `memory_create` of
  `/memories/MEMORY.md`, whose file now names the Friday memory, so its
  check read "no removal". Stopped without a fix, as asked; no "remove"
  turn ran. 3 paid sessions spent in this stream. World kept at
  `/tmp/nix-shell.KZ0hFG/.tmpDIptxv`.

- After paid run 1's third attempt (the user's go): the test's
  `save_with` skips a save that cannot be removed and the memory's index;
  the batch leaves a write to the memory's declared index out of the
  numbered saves, and the brief lists those writes as context. `just ci`
  722 passed; `claude_live` 11 passed.

- Paid run 1, fourth attempt (normal launcher mode, at `aae4cf3`): FAIL
  at "remove 2". Close worked over the tools: sleep, brief, the real
  reflector, the batch with the Friday save flagged (now save 2, the index
  writes gone from the numbering). Then `adaptation_decide` with
  `remove: [2]` sent no answer for 1800s, Claude Code aborted it, and the
  memory was not deleted. Cause, read from the code and not yet proven by
  a test: the MCP server serves each tool inside its own tokio runtime, and
  the memory client (`adaptation/memory.rs` `call`) builds a second
  runtime and calls `block_on` inside it, which tokio refuses with a
  panic, so the request never gets an answer. Any tool call that writes
  through the memory's server (a remove, or an accepted habit) does
  this; the free tests drove only decisions that write no memory. Not
  fixed, as asked. 4 paid sessions spent in this stream. World kept at
  `/tmp/nix-shell.V7bosu/.tmpOS9BZk`.

- The nested runtime fixed: the MCP server runs each entry point on a
  scoped thread of its own, off its runtime, so the memory client's own
  runtime starts safely. Two new MCP tests over stdio with the real
  pensieve, "remove 1" deleting a journaled save and "ok" writing a
  habit, failed before the fix (the tokio "runtime within a runtime"
  panic, no answer to the call) and pass after it. Every tool, the
  resource and the prompt reach an entry point through that one path; the
  only other runtime is the server's own.

- Free gates on `e4ca99f`: `just ci` 724 passed; `claude_live` 11 and
  `claude_installed` 1 passed; `tests/rollback` 65 checks passed; `nix
  build` builds.
- Paid run 1 (normal launcher mode): PASS. The real reflector flagged the
  contradicted Friday save; "remove 2" deleted it and its index line
  through pensieve over the ghost's tools; the ledger records it.
- Paid run 1 in bypass mode (`--dangerously-skip-permissions`): PASS, the
  same; the agent's reply doubted the index line went, and the store shows
  it did.
- Paid run 2 (`a_fresh_session_knows_its_persona_and_store_from_the_genome`,
  `MAID_PAID_RUNS=1`): FAIL before any model call. The test's `world()`
  makes no `state` dir, and the HOME guard canonicalizes every place it is
  given, so it refuses. The same `world()` and guard are at the base
  `83637fe`; stream 18's paid runs used `saves_world`, which makes it, so
  the gap went unseen. Not fixed, as asked. Paid sessions spent in this
  stream: 6 (4 failed, 2 passed), no model call for run 2.

- After the one-line `state` dir fix in the paid `world()`: paid run 2
  (genome: persona and store named) PASS; paid run 3 (the fitting
  bring-in's first rule followed) PASS; paid runs 4 and 5
  (`macro_reflect_mid_session_routes_and_the_habit_travels`, two
  sessions) PASS: the person corrected the agent and taught a rule, both
  saved; "Reflect on this session." routed a move of the rule into
  writing-style and kept the correction; "ok" filed the move as a
  proposal and removed nothing; world B, given the synced store, answered
  with `tr`, and its genome named only its own store.
- Found in runs 4 and 5: the move proposal also carried 11 rules from the
  user's real older writing-style file (`~/.config/maid/writing-style/learned.md`),
  because writing-style binds it through `MAID_CONFIG`, which the paid
  world did not redirect. Read only; nothing under HOME was written. The
  paid world now sets `MAID_CONFIG` to the world (a one-line test-setup
  fix, after the run).
- Paid sessions spent in this stream: 10 (run 1 four failed attempts,
  then normal and bypass passes; runs 2, 3, and 4-5's two sessions).

- Closure backlog answer: no backlog item is closed out. Filed by this
  stream: `journal-parent-dir-moves` and `journal-other-sessions`;
  `journal-retention` folded into `adaptation-retention`, which now names
  the journal; `held-saves-file-writes` reworded, since the journal no
  longer counts the shell's own file writes.

## Decision Log

- Made here is a save by `memory_create`, the command the habit write
  already uses (user, 2026-12-06) · why: no contract change · cost if
  wrong: a memory whose create tool is named otherwise has no removable
  saves until a `create` field is declared. Alternative rejected: a
  declared `create` field beside `delete`.
- Remove also takes the memory's index line out, as the habit write
  puts one in (user, 2026-12-06) · why: no stale line after a remove;
  the index is read at write time, never to learn what was saved ·
  cost if wrong: none. Alternative rejected: leave the line and let
  candidates skip a gone file (candidates skip one anyway).
- The save's origin label goes (user, 2026-12-06) · why: it needed a
  call-to-turn link and a word-overlap guess; the reflector judges each
  save from the whole experience · cost if wrong: the batch no longer
  says "after you said ...".
- A batch is one file per session holding its saves, items and drops;
  `guards.rs` joins the plan's files, holding the guards and the check
  that builds the batch, so `batch.rs` is the store and its text · why:
  the plan's sequence (brief, reflector, guards, batch, decide, apply,
  ledger) is then one file per step, and `batch.rs` stays under 300 ·
  cost if wrong: none.
- The ledger keys friction by the struggle's own name (`refusal`, not
  `refusals`) · why: serde names the enum, no hand-kept table · cost if
  wrong: a ledger written before reads its friction as nothing (no ghost
  has run on a real install).

- The three crates format with `use_small_heuristics = "Max"`
  (`ghost-in-shell/rustfmt.toml`) · why: rustfmt's default breaks short
  chains and struct literals over many lines, which a reviewer reads as
  length, not shape; the budgets are counted after formatting · cost if
  wrong: one reformat commit. Counted under the default too, at closure.
- Candidates do not skip an index line whose file is gone (planned in
  Design, "How") · why: a remove takes the index line out with the file,
  per the user's ruling, so there is no line left to skip · cost if
  wrong: a line the person leaves by hand still offers a candidate.
- The bring-in's types (`Manifest`, `Source`, `Tenure`) live with
  `BringIn` in `ghost.rs`, and the secret check with binding in
  `binding.rs` · why: each sits with the concept it describes, and
  `parts.rs` stays under 300 · cost if wrong: none.
- A write to the memory's own declared index is no save (user,
  2026-12-18) · why: it is the memory's bookkeeping, noise in the batch;
  the brief keeps it as context for the reflector · cost if wrong: the
  person cannot remove an index the session made, which they never
  could.
- Reflection runs over the ghost's own MCP tools (`sleep`, `waiting`,
  `adaptation_brief`, `adaptation_findings`, `adaptation_decide`), not
  shell commands (user, option 1, after paid run 1 was stopped by the
  launcher's `auto` permission classifier) · why: no permission rule on
  commands stands between the person and their batch · cost if wrong: the
  person's yes rests on the reflect skill's own rules, as it did with the
  CLI, without a shell prompt in front of it. Each tool takes `session`,
  since a continued Claude Code session starts its servers under an id of
  its own, and each entry point runs on a thread of its own off the
  server's runtime. Alternative rejected: allowing `ghost-claude` in the
  launcher's settings, or passing a permission mode.
- The batch lives at `<state>/pending/<session>.json`, not
  `<state>/batch/` as Design first said · why: the genome's pending
  pointer already names that dir · cost if wrong: none.

