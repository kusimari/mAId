# ghost-in-shell

The ghost: what makes any shell act like me, and get better from use.
The code is laid out as the design, one crate per idea: `ghost`,
`infusion`, `shell/claude`, and one tests crate.

The design, and what each crate and file holds, is in
[`specs/initiative/harness-core.md`](../specs/initiative/harness-core.md),
"System design". The person's own resources and the zombie installer that
puts them into each shell are in [`resources/`](../resources) and
[`zombie/`](../zombie).
