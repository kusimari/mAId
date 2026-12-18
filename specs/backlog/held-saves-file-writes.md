# Backlog: held-saves-file-writes

## What

Let reflection see a memory store changed other than through the memory's
own tools. Since the rewrite stream, a save is what the session's save
journal recorded: a call to a tool the memory declares in `writes` or
`delete`, seen by the after-tool hook. Claude Code's own `Edit`, `MultiEdit`
and `Write`, and any Bash command, on a file the memory serves are not
journaled, so a store changed that way is not shown in the batch.

## Why

From the reflect-on-saves stream (2026-12-02). In its first paid run the
agent changed a memory in a turn whose memory write tools were not
allowed; how it did is not known, since the run's transcript was not
kept. The rewrite stream dropped file-write detection with the journal
(user, 2026-12-06), so Edit and Write are uncounted again, beside Bash.

## Open questions

- Whether the core should compare the store with how it was at the
  session's start (a snapshot or the store's own git state) instead of
  reading tool calls, which would cover Bash and any other writer.
- What a found change shows when no call says what was written.
