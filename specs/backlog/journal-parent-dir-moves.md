# Backlog: journal-parent-dir-moves

## What

"remove" takes back a save the session made unless a later journal line deletes or renames that exact path. A delete or rename of a parent dir (`/memories/dir` when the save was `/memories/dir/a.md`) is not followed, so a later move onto that dir could put another file at the path "remove" deletes.

## Why

Review cycle 2 of stream `rewrite` (a low). Memories sit directly in the served dir today, so no shipped memory makes a sub-dir.

## Open questions

- Treat a later delete or rename of any prefix of the path as "moved"?
