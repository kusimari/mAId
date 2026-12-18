# Backlog: journal-other-sessions

## What

Before "remove" deletes a save, only this session's journal is checked. If another session deleted and re-created the same `/memories` path after the save, "remove" here deletes that session's file.

## Why

Review cycle 2 of stream `rewrite` (a low). Sessions on one persona's memory can overlap.

## Open questions

- Check every journal for the same memory and path after the save's time, or state the limit in project.md?
