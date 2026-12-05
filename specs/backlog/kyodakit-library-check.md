# Backlog: kyodakit-library-check

## What

kyodakit's "Build the least" order gains a check before writing your own:
is there a well-maintained library for this? Today it asks whether the
code already has it, the standard library, a way in through the tool, an
*installed* library, then the minimum, and agents read that as "add no
dependency".

## Why

The harness-core initiative hand-wrote an MCP server and client, a
markdown section reader, date handling and atomic writes, where the
language's well-maintained libraries do each better. The rule steered
toward it; review accepted it.

## Open questions

- How to weigh a dependency's cost (size, trust, maintenance) in one line.
