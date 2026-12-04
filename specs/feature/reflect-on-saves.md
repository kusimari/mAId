# Feature: reflect-on-saves

## Git Setup

- Branch: `feat/reflect-on-saves/work`
- Base: `initiative/harness-core` at `b22c4a5`

## Feature Brief

The user's ruling of 2026-12-02: reflection after sleep is where memory is
updated. The agent saves to memory freely during a session; at the close
batch each save is shown, the person can undo one ("remove 2") through the
memory's own delete, and the reflector judges the saves: it flags a wrong
one for removal, and when the saves show a pattern it proposes a change to
how the memory is hooked in or to the memory itself. The ledger counts
saves kept and removed, per memory.

Part of initiative: [[harness-core]]

## Handoff

- **Stage:** closed
- **Ready for:** the ringmaster's squash-merge into
  `initiative/harness-core`
- **Carry forward:** no reviewer has read the fixes after review cycle
  2 (the briefing says so first); a Bash write to a store is
  `backlog/held-saves-file-writes.md`.
- **Deliberately left:** a directory's rename is not followed (saves
  under it go unshown, project.md says so); paid run 2 not run, as the
  ringmaster ruled.

### Crossings
<!-- Append one line per crossing. Never edit or delete a line. -->
- start → planning
- planning → dev
- dev → review · EXCEPTION · skipping: a third review cycle on the fixes
  after cycle 2 · why: the retry budget is 2; the ringmaster ruled to go
  on and flag it in the briefing
- review → closure
- closure → closed

## Requirements

- R1. **Each save shown.** The close batch lists every memory the session
  saved as a numbered item, before the decisions: what was saved, in which
  memory and persona, where it came from (your words, the agent's own, or
  tool or web content), and the words of the person that led to it.
- R2. **Remove a save.** "remove 2" (with or without "ok" for the rest)
  removes save 2 from its memory through the memory's own delete, and its
  index line. The store is left as the memory's own write leaves it, so the
  person's sync puts the removal in the store's history. A save no one
  answers stays. Only a memory the session made is removed: an edit of
  one that was there is shown and marked, never deleted. A memory that
  declares no delete tool, or a borrowed one, has no save removed, and
  says why.
- R3. **The reflector judges saves.** It may flag a save as wrong,
  duplicated, from tool or web content, or for the other persona: the flag
  is shown on the save's line with its quoted evidence, and the person
  decides with "remove <n>". When the saves show a pattern (too many, too
  few, the wrong kind) it proposes a nature finding: on the memory's
  hookup (its declaration, the genome's memory wording, a permission rule)
  or on the memory itself (its server's instructions or tools), routed as
  any nature finding. The guards stay as they are.
- R4. **The ledger** counts saves kept and saves removed, per memory, and
  `ghost-claude ledger` shows them.
- R5. **The genome's memory line** says saves are free and judged at
  reflection, in a few words.

## Test Strategy

Each test names the change that would break it; temp dirs only.

- Unit, in each file: `contract.rs` reads `writes` and `delete` from a
  server's slot and from flat skill keys; `save.rs` finds saves only on a
  declared write, numbers them, keeps them per session; `save_origin.rs`
  tells the person's words, tool content and the agent's own; `removal.rs`
  sends the index edit and the declared delete, refuses with no delete, a
  borrowed memory, an unknown or removed save; the reflector's flag
  attaches to the save it names and is dropped when it names none;
  `ledger.rs` counts kept and removed per memory, a session reflected
  twice by its last; `genome.rs` adds the memory line's clause.
- Integration (`tests/adaptation.rs`): a session with two saves, the
  taught rule and a wrong one from a web page. The reflector stub flags the
  wrong one; the batch shows both with their origin and the flag; "ok"
  with "remove 2" deletes it through real pensieve; the store's git
  status and its next commit show the deletion; the ledger counts one
  kept and one removed for the memory.
- `claude_live`: no live case reaches the batch; run as a gate.
- Gates: `just ci`, `claude_installed`, `claude_live` and
  `ghost-in-shell/tests/rollback` with the newest installed Claude Code.
- Paid (2 of the 3 granted, after the free gates; stop at the first
  failure): (1) a real session saves one good memory and one the person
  contradicts later; the real reflector flags the wrong one, and "remove"
  deletes it. (2) optional: the reflector proposes a hookup change from a
  pattern.

## Design

- **Contract.** A memory bring-in declares `writes` (the tools of its
  server that change its store) and `delete` (the one that removes a
  memory). Flat skill keys `ghost-in-shell.writes` (comma list) and
  `ghost-in-shell.delete`. pensieve's server.json: `writes`
  `memory_create, memory_str_replace, memory_insert, memory_rename`,
  `delete` `memory_delete`. A memory with no `writes` has no saves found;
  with no `delete`, none removed (a habit's remove included).
- **Save (`adaptation/save.rs`).** `Save`: its number, memory, persona,
  path, text, the bring-in a tagged rule is for, `origin`, the person's
  words that led to it, `at`, `created` (a `memory_create` of the session
  made it, followed through renames; a rename's save is its `new_path`),
  and the reflector's `removal` and `removed`. Found as today (moved from
  `moves.rs`), on a declared write. `check`
  numbers saves first, the decisions after them, and keeps them in
  `<state>/saves/<session>.json` (not pending: a save waits for nothing).
- **SaveOrigin (`adaptation/save_origin.rs`).** `Person`, `Agent` or
  `Tool`, from the texts before the save's call: the saved text's words
  (3 letters or more, a few common words left out) found in the person's
  best turn, and in the best tool result. The person's when they cover at
  least a third (2 at least) and as many as the tool's; else the tool's
  when it does; else the agent's own. The words shown are that best turn
  when the person's, else the person's last turn before the save.
- **Removal (`adaptation/removal.rs`).** The reflector's finding with
  `save: "<path>"` (and its memory as `thing`, when two memories hold the
  path) passes the evidence guard and attaches to that save as
  `Removal { change, evidence }`; it is not an item, and `save` on any
  other kind or op is dropped. The person's
  `{"remove": [n]}`, alone or beside `decide`, is checked before anything
  is applied (never beside skip or dismiss), then, for a created save
  only, runs the memory's `serve`: `memory_str_replace` of the index line
  whose own link is the file, if any, then the declared `delete`. A habit's remove uses
  the same calls.
- **Batch.** `saved in memory this session (each stays unless you answer
  "remove <n>"):` then `<n>. [<thing>, in ]<memory> [<persona>] <path>:
  "<text>" (<origin>, after you said "<words>")[; the reflector proposes
  removing it: <change>; evidence "<quote>"]`. The brief lists the same
  saves for the reflector, and its answer shape gains `save`.
- **Ledger.** `Seen` gains `saves` (`<memory> <path>`); a removal is a
  `Removed { memory, path }` record. Per memory: removed is the session's
  removals; kept is the rest of its last reflection's saves. `render`
  adds `saves kept/removed`.
- **Genome.** A memory bring-in's line ends `; saves: free, judged at
  reflection`.
- **Content.** The reflector: judge each listed save; flag with `save`;
  pattern findings on the hookup (the memory's target for its
  declaration, `harness` for the genome's wording or a permission rule)
  or the memory itself (the memory's target, naming its server's
  instructions or tools). The reflect skill maps "remove 2" to
  `{"remove": [2]}`. project.md: the contract, Adaptation, Memory, Layout.

## Implementation Plan

- [x] Contract `writes` and `delete`; pensieve's server.json.
- [x] `Save`, `SaveOrigin`, `Removal`; check, batch, brief, decide;
  ledger; genome; unit tests.
- [x] Reflector and reflect skill text.
- [x] Integration test; project.md.
- [x] Gates; review panel; paid runs; briefing.

## Session Log

- 2026-12-02: closure. Backlog answer (own judgement, under the
  ringmaster): this stream closes no backlog item and adds
  `held-saves-file-writes` (a store written through Bash). project.md
  was updated in dev: Architecture (the contract's `writes` and
  `delete`, Genome, Adaptation's saves and ledger, Memory) and Layout
  (`save.rs`, `save_origin.rs`, `removal.rs`); Tech Stack, Testing and
  Deployment untouched. The initiative spec is the ringmaster's.

- 2026-12-02: review briefing. Fixed its two defects: a `MultiEdit`
  whose edits are apart read as edited since (now each line is
  checked); a created save whose memory is borrowed or declares no
  delete was offered for removal (now each save carries why it cannot be
  removed, and the offer follows it). Gates again: `just ci` (738),
  rollback, `claude_live`, `claude_installed`.

- 2026-12-02: paid run 1 again (34 of 35, Claude Code 2.1.330 through
  the user's launcher, its world kept at /tmp as evidence): PASS. Two
  saves landed; the contradicting turn, every write denied, changed
  nothing; at close the batch listed both as "from your words", the real
  reflector flagged the Friday save with the person's quote, and also
  proposed the corrected memory as a habit marked "contradicts what is
  there"; "remove 2" deleted the file and its index line through
  pensieve, the tabs memory stayed, the ledger has the removal. Nothing
  of the run under HOME. Gates before it, on 6e79646: `just ci` (736),
  `claude_live` (9), `claude_installed` (1), rollback.

- 2026-12-02: the ringmaster's calls after paid run 1. A save's text and
  origin now come from what the call wrote (the tool input), compared
  with the file's description and body; a save changed since shows
  `edited since: now "<text>"`. Run 1's world was a temp dir, gone with
  the test, so how the agent changed the memory is not known; Claude
  Code's own Edit, MultiEdit and Write on a memory's file now count as
  saves (never made here), and Bash is filed as backlog
  `held-saves-file-writes`. The redo denies every write in the
  contradicting turn, closes in a later turn, matches saves by path or
  body, and keeps its world as evidence.
- 2026-12-02: paid run 1 (33 of 35 for the initiative; Claude Code 2.1.330 through the user's
  launcher, isolated under /tmp; nothing of the run under HOME): FAIL.
  Two saves landed (tabs, Friday deploys). On "that was wrong ... Close
  this session" the agent first edited the deploy memory to Tuesdays
  (it held only the create, insert and str_replace tools in earlier
  turns; this turn's own list did not include them, so how is not
  checked), then ran the reflection. The batch listed both saves,
  created, origins person and agent; the reflector flagged neither,
  which fits a memory already corrected. The test then failed on its own
  selector (the tabs save's description has no "tab"). Stopped there, as
  briefed; paid run 2 not run.

- 2026-12-02: code review cycle 1: correctness FAIL, security FAIL,
  comment-hygiene PASS WITH NOTES. Must fix (high, both lenses): an edit
  of a memory that was there counted as a save, so "remove" would delete
  the older memory whole. Fixed: only a memory a `memory_create` of the
  session made is removable; an edit is shown and marked. Also fixed: a
  rename's save is its new path; `save` on a finding that is no removal
  is dropped; the batch's example numbers are its first decisions; the
  index line matched by its own link, at EOF too; remove with skip or
  dismiss is refused; the removed flag is kept before the ledger write; a
  one-word save can be the person's; the saves file checks its session
  id; module pointers name project.md; "undo" reads "delete".
- 2026-12-02: code review cycle 2 (the last): correctness, security and
  comment-hygiene PASS WITH NOTES; every cycle-1 finding fixed. Fixed its
  medium (a delete, or a sub-session's create, could vouch for an older
  memory moved onto a path the session made): a delete or a rename from
  a path not made here leaves the path not made. Also fixed: a memory
  changed since the batch is not removed (its hash is kept); the
  header's example and its remove offer follow what can be answered; the
  brief tells the reflector which saves cannot be removed; comment
  wording. Left, in project.md: a directory's rename is not followed.
  Not re-reviewed: the retry budget is spent.
- 2026-12-02: gates on the first cut: `just ci`, `claude_live` (9) and
  `claude_installed` (1) on Claude Code 2.1.330 against the loopback
  stub, `ghost-in-shell/tests/rollback` (its memory-line check now
  expects the genome's new clause).

- 2026-12-02: grounded on the initiative's Experience guards, "Close" and
  the 2026-12-02 ruling; saved-in-session and writing-style-memory;
  stream 17's spec and its `writes`; `adaptation.rs`, `moves.rs`,
  `memory.rs`, `ledger.rs`, `genome.rs`, the reflector, the reflect skill,
  `tests/adaptation.rs`, `claude_paid.rs`. pensieve (dev shell
  `MAID_TEST_PENSIEVE`) does no git and has `memory_delete`. A server's
  own `repository` is its code's, not the part's, so a nature finding on
  the memory routes to the part that declares it.

## Decision Log

- Saves are numbered first and kept beside the pending items, not as
  them · why: a save waits for no answer, so it must not count in the
  genome's pending or keep a session from settling.
- The reflector's flag is shown on the save, and only "remove <n>"
  removes · why: the guard is the person's yes on the save itself; a
  second item for the same save would number one thing twice.
- Only a memory the session made is removed · why: review cycle 1 found
  that removing an edit deletes what was there before, which the person's
  "remove" never agreed to, and the store has no history of its own.
- Origin is counted from words seen before the save · why: the least
  that tells the three apart without the model; the reflector judges
  what the count cannot.
