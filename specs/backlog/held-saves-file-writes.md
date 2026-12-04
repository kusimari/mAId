# Backlog: held-saves-file-writes

## What

Let reflection see a memory store changed by the agent's Bash. A save is
found from the memory's declared writes and, since reflect-on-saves, from
Claude Code's own `Edit`, `MultiEdit` and `Write` on a file the memory
serves. A shell command can write any file, and reading its intent from
the command line is not a guard, so a store changed through Bash is not
shown in the batch today.

## Why

From the reflect-on-saves stream (2026-12-02). In its first paid run the
agent changed a memory in a turn whose memory write tools were not
allowed; how it did is not known, since the run's transcript was not
kept. Edit and Write are now counted; Bash is what is left.

## Open questions

- Whether the core should compare the store with how it was at the
  session's start (a snapshot or the store's own git state) instead of
  reading tool calls, which would cover Bash and any other writer.
- What a found change shows when no call says what was written.
