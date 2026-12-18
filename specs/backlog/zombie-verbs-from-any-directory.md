# Backlog: zombie-verbs-from-any-directory

## What

Make `just zombie install|uninstall|status|rollback` work from any
directory of the checkout, as the old root shortcuts did before the root lost its mode verbs. The zombie recipes are `[no-cd]`, so they run where `just` was
invoked. The browser-server steps then call `resources/browser/manage`,
and the verify steps call `zombie/tests/*`, by paths relative to that
directory. From a subdirectory they fail partway through.

## Why

Found by the zombie-mode stream's review briefing. The limit is older
than the rename: every `just zombie::*-browser-mcp` verb had it, and the
root verbs hid it by running at the root first. Now that `just zombie
<verb>` is the only form, a person is more likely to type it from wherever
they are. (`just zombie verify-install` already anchors its script at the
workspace root.)

## Open questions

- Anchor the scripts at the workspace root (`justfile_directory()` when
  the file runs as a module), or drop `[no-cd]` and `cd` to the root
  inside each recipe. Either way, `just -f zombie/Justfile` must keep
  working.
