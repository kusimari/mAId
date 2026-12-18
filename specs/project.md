# Project: mAId

## Mission

<!-- What this project exists to do, and who it serves. One
     paragraph. Change only when the goal itself changes. -->

Tool-agnostic source of truth for my agentic resources — mostly skills
— compiled into whatever AI tool I'm using (Claude Code, Kiro, Codex,
future tools). The repo is the checked-in source; `just zombie install`
builds it into a nix profile in user space and links each tool at that
profile, so what is installed never depends on the checkout. claude
and codex install the skills as a plugin through their own plugin
commands; kiro (and agy) discover them natively at their own skills
path, by symlink. Either way there is no global instruction file; the
runnable resources (the browser-control and memory MCP servers, the
core) are closures in the profile, the servers registered via Just
verbs (see Architecture). One canonical set of resources, many
consumer surfaces. mAId also ships the core that makes those resources
a ghost in each shell, built so any base harness launched plain acts
like me and gets better from use, through its own extension points,
never a wrapper; today only Claude Code carries it. So mAId has two
modes: **zombie mode** registers its resources with any agent, which
runs as its vendor shipped it (`just zombie install`); **ghost mode** infuses
the harness (`just ghost install`). Apps that ship
binaries (today: future `kaimux/`, the agent-orch successor) live as
sibling workspace members with their own native cargo verbs.

## Architecture

<!-- The logical shape: components, responsibilities, how they
     talk. Diagrams optional; words mandatory. Not a file-layout
     listing — see Layout for that. -->

Three parts at the top level:

- **`resources/`** — three layers, working together:
  1. **Content** (`resources/skills/<name>/SKILL.md`) —
     the skill definitions the AI tools load, beside the server and
     overlay declarations the ghost reads (see Layout). Each tool
     auto-discovers the skills at its own skills path.

     A skill may ship **deferred modules** beside its `SKILL.md` —
     sibling files, or files under subdirectories — that the
     always-on `SKILL.md` inline-Reads when a stated trigger
     fires. `SKILL.md` stays the only validated and discovered
     file; modules ride along because a skill is installed as a whole
     *directory* (copied into the plugin, or linked), so adding one
     needs no zombie change.
     This is how an always-on file stays lean as a workflow grows:
     new phase-specific rules land in a module, not in the file
     loaded every session. `kdevkit` is the worked example
     (`phases/`, `tiers/`, plus `setup.md` / `interviews.md`).

     Skills are mostly independent, but one may **dispatch another
     by role** rather than by name: the caller declares the role it
     needs, the fillers advertise that they fill it, and install (or
     a project's own context file) binds them. `kdevkit` reaching for
     an "independent review-briefing tool" — which `kreviewkit`
     fills — is the first instance; its "developer-judgement" role, which
`kyodakit` fills, is the second. Two rules keep that from becoming
     coupling: **the caller names a role, or at most a default filler
     that project config overrides** (kdevkit's judge is `kyodakit`
     unless `project.md` sets `judgement:`), so a different filler can
     be swapped in without editing the caller; and **the filler owns its own invocation contract** (what it
     needs, how it must be run), which the caller consults rather
     than defines. A caller that dispatches another skill also owes
     it a **safety floor** — limits the dispatched skill cannot widen
     by asking, since a role it fills may be resolved from content it
     doesn't control.
  2. **Tooling** (`zombie/`) — Rust crate
     organised as the pipeline it performs: validate content,
     check each skill in isolation, install into each agent (plugin
     or `$HOME` symlinks), then smoke-test what is deployed. One file per
     category — `main.rs` (the clap shim), `shared.rs` (agents,
     registry, roots), `harness.rs` (driving an agent and scoring
     the reply), `deploy.rs` (how a skill reaches an agent), `stages.rs`
     (the pipeline: content → check → install → smoke). Dependencies
     run one direction: stages → {harness, deploy} → shared.

     **`deploy.rs` hands over to the agent where it can.** The pipeline
     declares *what* it wants deployed; `deploy.rs` alone knows *how*,
     behind a `Deploy` trait (`install` / `uninstall` / `status` /
     `is_deployed`, each returning a `Report`, never a path, and
     `placed`, what the install record records). `Plugins`
     drives claude's and codex's own plugin CLIs; `Symlinks` (the
     $HOME-layout knowledge, `Link`/`FanOut` registry expansion,
     `--force` semantics) covers the agents with no such command (kiro,
     agy). `Deployment` routes each agent to one of them, then runs
     `Vendors` (the vendor marketplaces, below), so nothing in
     `stages.rs` knows which. `check` needs no deployment at all — it receives a
     `NoDeploy` target and runs with no `$HOME`, which is what makes
     "check needs no install" a structural fact rather than a
     convention the prompt merely honours. The only bash left in the
     whole pipeline is what is genuinely shell — a fixture's
     `--- setup ---` / `--- assert ---` blocks, executed by the runner.
  3. **Verbs** (Justfile recipes that use the tooling) —
     `just zombie::install-skills`, `…::uninstall-skills`,
     `…::status-skills`, `…::check-skills`, `…::smoke-skills`,
     `…::verify-skills` (both stages; single-fixture:
     `just zombie::verify-skills-one <name>`).
     Every verb follows the `<action>-<resource-kind>` pattern and
     takes an optional coding-agent selector (`claude|kiro|codex`;
     omit for all three). These are how a human or another tool
     consumes the
     tooling.
- **`zombie/`** — the zombie installer (crate and bin `zombie`): validates
  the resources, stages them into a package, keeps its profile, places
  them on each agent and records what it placed. It uses nothing of the
  ghost. `just zombie install|uninstall|status|rollback`.
- **`ghost-in-shell/`** — the core, laid out as the concept: the crates
  `ghost` (what forms the ghost), `infusion` (the five entry points) and
  `shell/claude` (the wiring into Claude Code: it builds `ghost-claude`,
  holds the ghost's own plugin, and installs it over zombie's with `just
  ghost install|uninstall|on|off|status|rollback`), beside one tests
  crate. See the initiative spec `harness-core`, "System design", and
  "My harness" below.
- **`kaimux/`** — tmux-pane orchestrator for coding-agent
  sessions. Single-binary Rust crate (workspace member).
  Wraps `claude` / `kiro-cli` calls so each running agent
  registers itself as a tracked tmux pane; a top-level
  dashboard pane shows the inventory, status, and a
  one-key jump to any of them. State lives in
  `$XDG_STATE_HOME/kaimux/sessions.json`. No symlinking;
  built by `just kaimux::build` to `dist/kaimux` and
  invoked directly (typically via a tmux keybind that
  `kaimux setup` installs into the user's tmux config).

Both halves are members of one cargo workspace at the
root, so `cargo build --workspace` covers everything.

**Registry** lives inline at the top of
`zombie/src/shared.rs`: `REGISTRY`, a slice of
`(home_subpath, source_subpath, kind, agent)` tuples for the linked
agents, and `PLUGIN_AGENTS` for the plugin ones (with where each
one's pre-plugin links lived, which install reaps), and `zombie::external::VENDORS` for
the vendor marketplaces mAId registers with the plugin ones. The
authoritative manifest for what gets installed where. The
`agent` tag is what lets install/uninstall/status be scoped
to one coding agent (`--agent`, surfaced as the Just verbs'
selector) or, by default, cover them all. Tool adaptation
lives here: adding a new coding-agent tool = adding its
expected `$HOME` paths as registry entries, not rewriting
content. Content stays tool-agnostic; the registry translates
it into each tool's expected layout.

**Install = a profile, then links.** `just zombie install` (one verb, `zombie
setup`: the profile, then each agent placed and recorded, then the browser
server; a step that fails is said and the rest still runs) builds the
checkout into the mAId profile (`${XDG_STATE_HOME:-~/.local/state}/maid/profile`,
set in `zombie/env.just`) with `zombie profile install`. With `nix` on PATH
that is the flake's `default` package as a new generation, the package
built by zombie's own `zombie install --prefix $out` (nix only hands it the
resources and the pinned runtimes); without nix the same staging into a
real profile dir, with the runtimes PATH has, and no rollback. Either
way the package holds the skills under
`share/maid/skills`, and the runtimes resources need as nix closures
under `bin/`, and the plugin marketplace under `share/maid/marketplace`
(the skills live in its plugin; `share/maid/skills` links there). Every
link and MCP registration names the *profile* path, never a store path
or a checkout, so the checkout can be deleted, and an install from any
other checkout or worktree takes over by adding a generation without
touching agent config. The profile is addressed by its content: nothing
in it may change with a commit alone (no revision, no build date), so a
commit that changes no installed file makes no new generation and the
rollback window holds only real changes.

**Plugins (claude, codex).** codex is pointed at `<profile's
dir>/marketplace`, a real directory of links into the profile path: it
records a marketplace by its resolved path, so registering the profile
itself would pin one generation's store path. claude is pointed at the
profile's own `share/maid/marketplace`: it refuses a file the plugin
manifest names (the manifest, `hooks`, `mcpServers`) that resolves outside
the marketplace dir as resolved, so a dir of links loses the hooks; it
records the path as given, so the profile link still moves it to each
generation, a rollback included.
The plugin's version is a hash of its content, computed by zombie's
staging (`zombie::stage`, a sha256 over the plugin's paths and bytes), so
a nix build and a cargo one of the same tree agree; both CLIs cache by version and only compare for change, so an
install updates exactly when content changed (claude reads the
marketplace live; codex reads its cached copy, so install must run
`codex plugin add`). A disabled plugin stays disabled: `codex plugin
add` would re-enable it, so install leaves a disabled codex plugin
alone. Skills are `maid:<name>` there; a bare name still resolves.
mAId's marketplace and plugin are recognised by name (`maid`,
`maid@maid`), as its links are by path shape. Install
takes over a link only when it points at a mAId skills tree (a
profile's, or a checkout's from before the profile); any other
symlink at a managed path is kept and reported, since mAId never
touches agent config it did not write. Install and uninstall run
their other steps past such a location, then exit non-zero. Nix GC roots keep each
generation alive; an install that adds a generation wipes those older
than 30 days, and nix keeps the newest one older than that, so the
install before the live one survives (an unchanged install adds none and
skips the wipe, which would otherwise keep only the live one). **Rollback** is `nix profile rollback` plus the plugin install
(codex serves its cached copy until `codex plugin add` runs). It refuses
a generation without the skills, the plugin manifest or the browser
launcher, before switching; it does not switch back on an install
failure, since install also exits non-zero for a link it left alone.
nix rolls back to the next lower generation number, so install drops
the generations above the live one (the ones a rollback returned from),
after its build succeeds; otherwise a rollback after rollback-then-install would land on
them rather than on the install before.

**The ghost's install.** `just ghost install` (`ghost-claude install`)
validates every `ghost-in-shell` declaration in `resources/` and the ghost's
plugin, builds the ghost's own profile
(`${XDG_STATE_HOME:-~/.local/state}/maid/ghost/profile`, `GHOST_PROFILE`:
the flake's `ghost` package, or a dir without nix) holding `bin/ghost-claude`
and its plugin `ghost@ghost-in-shell` (the adapter's declaration, the
hooks, the MCP config, the reflect skill, the reflector), each
`@ghost-claude@` filled with that profile's binary. Then the reuse check:
it reads what Claude Code has (through the adapter, never zombie's record)
and reuses zombie when `maid@maid` is installed and at the version this
checkout's zombie install would build (with nix, the flake's `default`);
one the person turned off is reused as it is and never re-enabled, and the
ghost says "mAId's plugin is disabled; its skills are off" there, in
`ghost status` and on the genome's environment lines. Otherwise it says
which and runs zombie's install through `zombie` as a library. Then it adds the
marketplace at the profile and installs or updates the plugin, reads it
back, and writes its own record (`install-records/ghost.json`, with the
version of mAId's plugin it was installed with). `just ghost install
--dry-run` prints each of those steps and where (the profile and the
ghost's version, zombie reused or installed for every agent, the plugin
and its marketplace dir, the record) and writes nothing: it reads Claude
Code's records without running `claude`, and with nix builds this
checkout's packages for their versions (the nix store only). `just ghost on|off
[user|project|local]` is `claude plugin enable|disable`; for one launch,
`claude --settings '{"enabledPlugins":{"ghost@ghost-in-shell":false}}'`.
`just ghost status` reports the profile, on or off here and at which
scope, mAId's plugin, a warning when it is not the version the ghost was
installed with, each bring-in as the ghost sees it, each Claude Code record
not understood, and what waits; `just ghost rollback` moves the ghost's
profile alone; `just ghost uninstall` removes what its record names, its
profile and `<state>/shells/`, names the project and local settings that
still switch it (Claude Code leaves them), and leaves zombie whole. Nothing refuses on a
revision mismatch, and the genome does not mention it.

**Claude's config dir.** Every `~/.claude/…` and `~/.claude.json` path in
this file is Claude Code's default. With `CLAUDE_CONFIG_DIR` set, Claude
Code (checked on 2.1.314) keeps all of it in that dir, `.claude.json`
included, and reads nothing from `~/.claude`; empty is unset. One resolver,
`zombie::claude_config::ConfigDir`, places those paths for zombie and the
core alike. zombie resolves it once, in `main`, and passes it as a
value: nothing deeper reads the variable, so a test with a temp HOME can
never reach a config dir the shell sets. Every `claude` zombie starts
gets the variable exactly as the value has it, removed when unset
(`shared::claude_env`). Claude Code writes its MCP logs under
`$XDG_CACHE_HOME`, not its config dir. The one path left at HOME is the
reap of an old `~/.claude/skills` link, where older mAId made it.

**Skill reads (claude).** Claude loads a plugin of a `directory`
marketplace live from the marketplace path, so it reports each mAId skill's
base dir as `<marketplace>/plugins/maid/skills/<skill>`, and a Read of a
module there asks for permission in manual mode. A plugin cannot grant
itself reads (a plugin's settings take no permissions; a skill's
`allowed-tools` lasts one turn), and a `Read` allow rule on that path does
not match, since Claude also checks the file it resolves to, in the store.
So install adds `<marketplace>/plugins/maid` (the profile-side path, never a
store path) to `permissions.additionalDirectories` in
`~/.claude/settings.json`: Claude then reads anything under it without
asking. This widens Claude's working directories only to a read-only tree,
so the edit half of a working directory grants nothing there. It is one
element of a list the user and other parts also write: mAId owns the element
its install record holds, and adopts an identical one it finds (rule 2),
removing either on uninstall; any other element is left alone, and a recorded value not of
that shape is not mAId's. claude not on PATH, or no plugin in the profile,
writes nothing; a value that is not a list is left and recorded skipped.

**Skill state (claude).** writing-style keeps the style rules a person
teaches in the persona's memory: on "new rule: …" it saves one memory
through that memory server's own tools during the session, tagged
`metadata.bring-in: writing-style` (Memory, below), and at session start
it finds them with `memory_search` and applies them on top of its shipped
body. That memory is its temporary tier; its permanent home is its own
checked-in text, reached by the move a reflection offers (Adaptation).
Its older files in its dir under mAId's config dir,
`${XDG_CONFIG_HOME:-~/.config}/maid/writing-style/` (`MAID_CONFIG` in
`zombie/Justfile`), `learned.md` (`## Learned rules`) and `promoted.md`
(`## Promoted rules`), are the user's data: still read and applied, never
written or deleted, and their rules go with that move. They are its
optional config keys `learned` and `promoted`, which install binds to those
files (a skill's config key `<k>` binds to `<config dir>/<skill>/<k>.md`).
The skill reads them only at the paths the genome names for those keys,
and no skill text carries a default location (a content test holds it). No
skill tells the runtime to find, read or edit a checkout; content
validation fails a skill file that says `resources/`, "mAId
checkout", `just zombie` or `just ghost`. Changing a shipped body is
a maintainer action, an edit under `resources/` and `just zombie install`,
never a runtime one. So install adds `Edit(/<config dir>/<skill>/**)` to
`permissions.allow` in `~/.claude/settings.json` for each skill in
`reads::STATEFUL_SKILLS` (today writing-style), and the same rule on the
path it resolves to when that differs: Claude checks a path as written and
as resolved, so behind a symlinked HOME a rule on one form is denied. With
both, Read and Write there pass with no prompt in the default mode (checked
on Claude Code 2.1.296); an `additionalDirectories` element would grant
reads only. Only skill dirs are granted, never the config dir itself: it
also holds the browser allowlist, which no agent may write, and the memory
store's file. The rules follow the same element rules as the plugin dir
(owned, adopted, another part's left alone, a stale one replaced, removed
on uninstall), one part-list entry each; a recorded value not of the shape
`Edit(/<absolute path>/<stateful skill>/**)` (no `..`, no glob or rule
characters) is not mAId's, and a config path whose rule would not be of it
is granted nothing and recorded skipped, and mAId's earlier rules are
removed. Install does not create the dirs. The rules are user settings, so
they hold in every session in every repo: content a session reads there can
write rules a later session loads, so at session start writing-style says
how many saved rules apply and quotes the newest three.

**Bring-ins (claude, codex).** A vendor's plugin marketplace mAId
brings in is a `VENDORS` row in `zombie::external`: the name both CLIs list
it under, its public git source, a commit, the plugins to install from
it, and the commands its skills run. Install registers it and installs
the plugins through each CLI, after mAId's own plugin, so a failure there
(no network) leaves mAId's skills in and exits non-zero. Nothing of the
vendor's is copied into the profile. Neither CLI records who added a
marketplace, so an item is mAId's only when mAId's install record names it
as placed or the run added it; a marketplace or plugin the user had
already is kept, recorded skipped "not mAId's", and never removed. A run
that cannot list them (no CLI, or a listing that cannot be read) keeps
what the install record names as mAId's placed.
Uninstall removes mAId's plugins, then mAId's marketplace unless a plugin
not mAId's is installed from it (removing a marketplace uninstalls every
plugin from it). codex is pinned to the commit (`--ref`); claude's CLI
takes only a branch or tag, so claude holds the commit current when it
first registered it, and third-party marketplaces do not auto-update.
The row's commit applies to fresh installs only: a marketplace already
registered is not re-pinned when it changes. An install record (or old
part list) that cannot be read stops install and uninstall (ownership is
unknown); `status` reports it and carries on. kiro and agy have no plugin
marketplace, so the install record holds them skipped. The first row is the vendor's document skills
(`xlsx`, `pptx`, `docx`, `pdf`).

Skills reach kiro (and agy) through the registry as symlinks at their
own skills path, verified to load with no extra preamble. kiro reads
`~/.kiro/skills/*/SKILL.md`, a dir that also holds the user's own
skills, so it gets one link per skill (`FanOut`); kiro's steering dir
is context, not skills, and the link an older install left there is
reaped (`LEGACY_LINKS`). In a FanOut dir mAId owns only links into a
profile's skills, since it never put a checkout link there: those it
repoints, and removes when the profile no longer ships the skill.
Anything else there is the user's, kept even with `--force`, and
reported as kept without failing the run, so a user's skill named
like a mAId one wins in kiro. mAId installs no global instruction file:
`AGENTS.md` is a repo-root convention (per-project, alongside
README.md), not a global per-tool preamble, and "load the project's
AGENTS.md / project.md" is kdevkit's work-time instruction rather
than something deployed here. The ghost's context reaches a session
through hooks, not a file (see "The Claude Code adapter").

**Browser-control MCP** was the first resource that isn't a skill, and the
first *runnable* one (skills are markdown symlinks; this is a live
server). It lets the agent drive the user's already-running Chrome
over the DevTools Protocol, so existing logins are reused with no
re-auth. Its shape differs from skills in two ways:

- **Registration vs. runtime split.** A skill lives entirely
  in the harness config as a symlink. An MCP server is an
  out-of-process service the harness *calls*, so only its
  *registration* goes in each harness's global config (`claude mcp
  add` / `codex mcp add`, and for kiro an edit of
  `~/.kiro/settings/mcp.json`); its *runtime* (the pinned
  chrome-devtools-mcp and its Node) is a closure in the mAId
  profile. This is why the registry
  above can't express it — registration is a runnable command,
  not a symlink — so it lives in `zombie::browser-mcp-*`
  Just verbs (shell over each harness's MCP CLI), keeping the
  Rust zombie installer pure-symlink.
- **Kiro's registration is a direct edit.** `kiro-cli mcp add`
  needs a login and writes every other server back through its own
  struct, dropping keys it does not know, so `manage` sets mAId's
  entry in kiro's global config with `jq` and leaves every other key
  as it is. The entry is mAId's only while its `command` is the
  profile's `bin/maid-browser-mcp`: install and uninstall leave any
  other `chrome-devtools` alone (install records it as skipped, "not
  mAId's"). The write is atomic (a temp file beside the resolved
  target, with its mode, renamed over it), and uninstall needs no
  `kiro-cli`. Kiro agents get it by pulling the global config in; mAId
  writes into no kiro agent file.
- **Its declaration** is `resources/servers/browser/server.json`
  (see "My harness"): a turn bring-in, with no rules of its own, since
  the browser skill carries them.
- **Browser-enforced allowlist.** The agent may act only on
  sites in a user-owned allowlist file
  (`${XDG_CONFIG_HOME:-$HOME/.config}/maid/browser-allowlist`).
  Enforcement is at the browser (a launch flag), not in skill
  prose — a prompt-injected agent still can't leave the list.
  Deny-by-default: an empty/absent list refuses to start. A
  thin launcher (`resources/browser/launch`, installed as the
  profile's `bin/maid-browser-mcp`) re-reads the file on each
  (re)connect, so edits apply next session without restarting
  Chrome.

### My harness

My harness is a ghost in the shell. The terms:

- **Shell** (base harness): a model plus a vendor coding agent
  (`claude`, `codex`, `kiro-cli`, `agy`), run as the vendor ships it. It
  can do the work and knows nothing about me.
- **Ghost** (my harness): what every part adds on top of the shells
  (skills, MCP servers, plugins, sub-agents), through each shell's own
  extension points, so the shell acts like me. It has no driver loop of
  its own.
- **Part**: what one repo installs into the shells: one persona and its
  bring-ins. A part is named by the repository its units declare: mAId's is
  `mAId`, persona `personal`, and it also ships the core. Other parts sit beside it; the ghost is the union.
- **Persona**: a name for who the work is for. It owns nothing; each
  persona's learnings go to its own memory, so fusing parts never mixes
  their stores.
- **Bring-in**: a plain standard unit a part installs (a skill, an MCP
  server, a plugin) that declares what the ghost needs to know about it.
  A **session** bring-in acts for the whole session (memory, the core's
  adapter); a **turn** bring-in attaches when it fits the work. Each is
  the part's own or borrowed.

The core gives the ghost five functions, each an entry point every
carrier calls the same way:

| Function | What it does | Paragraph |
|---|---|---|
| `genome` | who I am at session start, every persona fused | "Genome" |
| `expression` | only what this turn needs, sent when it changed | "Expression" |
| `experience` | the session as it happened, packed to learn from | "Experience" |
| `sleep` | marks the session done, so learning never interrupts work | "Sleep" |
| `adaptation` | turns experience into habits and proposals, the person deciding | "Adaptation" |

On Claude Code the carriers are the plugin's hooks and MCP server ("The
Claude Code adapter"). The other shells get the skills only, for now.

The rules every part follows, so that parts add up and never fight:

1. No wrapper. The base harness binaries run as the vendor ships them:
   no wrapper scripts, aliases or `PATH` shims.
2. A part owns only what it wrote in each extension point, and
   removes only that. A setting's value (for a list, one element) that is
   exactly what the part would write is adopted: the part records it with
   `adopted`, reports it `already present, adopted`, and owns and removes
   it as if it had written it. Before adopting or writing a value it does
   not already hold, it reads the other install records (and old part
   lists): when any of format 1 records that setting with that value and no
   `skipped`, the value is that package's, so the part neither adopts nor
   writes it and records `skipped: "another part's"`. Two records never
   both claim one value. Any other value
   it did not write is another's.
3. A setting that holds one value is set only when it is empty or
   already this part's.
4. Each package's installer keeps its own install record (below), written
   on install and removed on uninstall. It is the installer's business;
   the ghost never reads it.
5. Setup is idempotent and assumes nothing about other parts.

**The install record.** Each package's zombie installer keeps one file,
`${XDG_STATE_HOME:-$HOME/.local/state}/install-records/<package>.json`
(`INSTALL_RECORDS` names the folder), that says what it placed on each
agent, so its uninstall removes exactly that and status can check it.
Plain facts only. A package writes only its own file, and may keep a
temporary dotfile beside it while it writes. A whole-status reads every
`*.json` file in the folder that is not a dotfile.

```json
{
  "format": 1,
  "package": "maid",
  "source": { "repo": "github.com:me/maid.git", "rev": "<commit>" },
  "installed": "2026-10-31",
  "root": "/home/me/.local/state/maid/profile/share/maid",
  "config": "/home/me/.config/maid",
  "agents": {
    "claude": [
      { "kind": "marketplace", "name": "maid" },
      { "kind": "plugin", "name": "maid@maid", "at": "<root>/marketplace/plugins/maid" },
      { "kind": "plugin", "name": "document-skills@anthropic-agent-skills",
        "source": { "repo": "https://github.com/anthropics/skills.git", "rev": "<commit>" } },
      { "kind": "mcp", "name": "personal-memory", "at": "<root>/servers/personal-memory",
        "source": { "repo": "https://github.com/kusimari/pensieve", "rev": "<pin>" },
        "values": { "store": "/home/me/store", "index": "memory/MEMORY.md", "serve": "[...]" } },
      { "kind": "mcp", "name": "chrome-devtools", "skipped": "no graphical Chrome" }
    ],
    "kiro-cli": [
      { "kind": "skill", "name": "notes", "at": "<root>/skills/notes" }
    ]
  }
}
```

- `format`: 1. A reader refuses a format it does not know, and ignores
  keys it does not know.
- `package`: the package's name, the same as the file name.
- `source`: the package's repo (never a path on this machine, never with a
  user or token) and the revision installed: mAId records its checkout's
  `HEAD` at install, `-dirty` when the tree has changes; nothing in the
  profile names a revision, so a commit that changes no installed file
  makes no new generation.
- `installed`: the date the package was first installed here; a reinstall
  keeps it. `root`, optional: where its files were installed. `config`,
  optional: its own config dir.
- `agents`: keyed by the agent's command (`claude`, `codex`, `kiro-cli`,
  `agy`), one list of entries each.
- `kind`: `skill`, `mcp`, `agent`, `plugin`, `marketplace` or
  `setting`. `name`: what the agent's own listing calls it; for a
  `setting`, its key, or a dotted path to a nested one
  (`permissions.additionalDirectories`); a top-level key that holds the
  dots itself wins (rule 14).
- `scope`, optional: where inside the agent, for a package that places
  something in one of several places. mAId writes none.
- `skipped`, optional: install meant to place this and did not, and
  why. A reader reports such an entry and does not check it for presence.
- `value`, optional: for a `setting`, the value the package set (for a
  list, one element). Writers write a string; a reader checks no other
  type (rule 14). `adopted`, optional: `true` when the package found this
  exact value already there and took it over.
- `at`, optional: the absolute dir the entry's files are in. `source`,
  optional: where it came from when not the package's repo. `values`,
  optional: the settings it was bound with, strings, a secret only as
  `env:<NAME>`.
- An entry without `skipped` is placed: the agent lists it, in whatever
  state (a plugin the user disabled is still placed).

The record says what is there after install, read back from each step,
plus what install skipped. Uninstall leaves only what it could not
remove, and deletes the file when nothing is left. In mAId,
`install_record.rs` is the one writer.

**The old part lists, for one release.** Before install records, each part
wrote `<part>.json` in `${XDG_STATE_HOME:-$HOME/.local/state}/my-harness/parts`
(`MY_HARNESS_PARTS`, overridden by `GHOST_IN_SHELL_PARTS`): `part` for
`package`, `harnesses` for `agents`, the
same entries, and from mAId also `persona` and `bring_ins`. Whole-status
still checks that folder's entries after the install records' (an old
list whose name an install record has is not read). mAId's own
`maid-harness.json` is taken as its record and removed on its next install.

**What the ghost reads.** The ghost builds itself from what is installed in
the shell, however it got there (zombie, another installer, by hand), never
from an installer's record. `ghost::installed::Installed` is what it needs
of a shell, read once per call (`Installed::read`): the units it has
(skills, agents, MCP servers, plugins and the skills in them), where each
unit's files are, whether it is enabled, how each MCP server is
registered, and each record whose shape is not understood. `shell/claude`'s `installed.rs`
implements it from Claude Code's own records under the resolved config
dir, as Claude Code 2.1.319 writes them:

- `plugins/installed_plugins.json`: `{"version": 2, "plugins": {"<name>@<marketplace>":
  [{"scope": "user"|"project"|"local", "installPath", "version", "installedAt",
  "gitCommitSha"?, "projectPath"?}]}}`; `installPath` is Claude's own copy
  under `plugins/cache/`;
- `plugins/known_marketplaces.json`: `{"<marketplace>": {"source": {"source":
  "git", "url"} | {"source": "github", "repo"} | {"source": "directory", "path"}}}`;
- `enabledPlugins` (`{"<id>": true|false}`) in `settings.json`, the
  project's `.claude/settings.json` and `.claude/settings.local.json`, the
  most specific one that names a plugin deciding; none names it: off;
- MCP servers: `.claude.json`'s `mcpServers` (user), its
  `projects["<dir>"].mcpServers` (local), and the project's `.mcp.json`
  (project), each `{"type", "command", "args", "env"}`; one name at several
  scopes is the one Claude Code runs (local, then project, then user), and
  a project's server counts only once the person approved it (in the
  user's settings, the project's `.claude/settings.local.json` or
  `.claude.json`'s project entry, never the settings a repo commits) and
  did not disable it. An env value is kept only as a `${VAR}` reference; a
  value registered as written is never held;
- skills and agents: `skills/<name>/SKILL.md` and `agents/<name>.md`, the
  user's and the project's `.claude/`.

Each entry is read leniently, but a record that exists and is not of the
shape above (`installed_plugins.json`'s `version` 2 and `plugins`, the
marketplaces, `.claude.json`'s `mcpServers` and `projects`, a project's
`.mcp.json`) is named on the genome's environment lines, in `ghost-claude
environment` and in `just ghost status`: `<file>: shape not understood
(Claude Code <its version, from .claude.json's lastReleaseNotesSeen>)`, so a
Claude Code that changed its formats is said to have, not taken to have
nothing installed.

What it derived is cached under `<state>/shells/claude/` (the dir `0700`,
each file `0600`), keyed on those files' and dirs' modification times and
each directory marketplace's resolved path, since `.claude.json` can be
large and the hooks run on every prompt; declarations are read afresh each
call. Adaptation reads the user's scope only, so nothing a project ships
reaches the command it runs.

From the enabled units, the ghost finds the parts (`ghost::parts`):

1. A unit whose own manifest holds a declaration is its author's, **own**,
   in the part its `repository` names (the last path segment, `.git`
   dropped). A skill or a server's declaration inside a plugin takes the
   plugin manifest's standard `repository`. No git revision is stamped:
   the plugin's content-hash `version` stands as the revision, and a
   proposal carries it with the date Claude Code installed the plugin.
2. A plugin ships declarations for units outside it: each MCP server it
   registers, by name, at `servers/<name>/server.json`, and an overlay for
   each unit it borrows, at `overlays/<name>/<its manifest>`.
3. A unit with no declaration of its own is **borrowed**, reported only:
   declared by an overlay some plugin ships, in that plugin's part, or not
   at all, in the part named by its marketplace (else `local`). Borrowed
   from its marketplace, since Claude installed it.
4. A plugin brings in each skill of it that declares itself, and itself
   when it declares or is overlaid; with neither, no skill declared and
   nothing shipped, it is one borrowed unit.
5. A part's persona is the one its memory declares (`persona`). A part
   none of whose units declares has no persona, and the genome says
   `no persona (<part>, nothing declared)`.
6. Each declared config key with a `bind` takes its value from where the
   unit runs (below). Fusion: personas in part order, and a bring-in name
   two parts both bring in is a clash.

**The bring-in contract.** A bring-in stays a plain unit of its standard
and declares what the ghost needs in that standard's own extension slot,
under the namespace `ghost-in-shell`; a shell that does not know the slot
ignores it:

- an Agent Skill: frontmatter `metadata`, flat string keys:
  `ghost-in-shell.contract` (`"1"`), `ghost-in-shell.scope` (`session` or `turn`), `ghost-in-shell.job`,
  `ghost-in-shell.signals.<outcomes|jobs|states|locations|files>` (comma
  lists), `ghost-in-shell.rules`, `ghost-in-shell.package`,
  `ghost-in-shell.config.<key>` (its description, after optional `[secret]`
  and `[optional]` markers), `ghost-in-shell.state.permanent` (the config
  key of a memory's store), `ghost-in-shell.requires` (commands, a comma list), `ghost-in-shell.record`
  (pointers, a comma list), `ghost-in-shell.bind.<key>` (where a config key's
  value comes from), `ghost-in-shell.persona`, `ghost-in-shell.writes` (tool
  names, a comma list), `ghost-in-shell.delete` and
  `ghost-in-shell.repository`;
- a plugin manifest: `extensions["ghost-in-shell"]`, and an MCP server's
  `server.json`: `_meta["ghost-in-shell"]`, each the same fields as one JSON
  object (lists as arrays; `config` as `{ "<key>": { "about", "secret",
  "optional", "bind" } }`; `state` as `{ "permanent" }`;
  `contract` a number). A plugin's own declaration may give `name`, the
  bring-in's name where the plugin's is not it.

`contract` (today 1), `scope` and `job` are required; a declaration of a
contract the ghost does not know, or of none, is unreadable, and named. A
unit with no declaration is undeclared: its standard's own description
stands in for `job`. `persona`, on a memory bring-in only: the persona it
remembers for. `writes` and `delete`, on a memory bring-in only: the tools
of its server that change its store, which is how a save is found, and the
one that removes a memory, which a removal goes through; with no `writes`
no save is found, with no `delete` none is removed. `repository`: where a change to it is proposed; on a
plugin, its standard `repository` field stands, and the units it ships
take it.

`bind`, on a config key: `arg:<flag>` (the registered argument after the
flag), `command` (the registered command and arguments, a JSON array
string), `env:<NAME>` (the registered env value, only as Claude's `${VAR}`,
which binds `env:VAR`; a value registered as written binds nothing), `value:<text>`, or `path:<template>` (`$NAME`,
`${NAME:-default}`, from the environment the shell runs units in; a
variable unset with no default binds nothing).

`rules` is `<file>#<anchor>`: `file` relative to the unit's manifest dir
(never absolute, never through `..`), `anchor` a heading's slug as GitHub
makes it. The rules are that heading's section, up to the next heading of
the same or a higher level, fenced code skipped; `ghost::contract::rules`
reads it, and content validation fails a skill whose declaration does not
read or whose pointer names no heading. mAId keeps each to at most 30
lines.

`record`, optional, on a turn bring-in that knows where the work keeps its
own record: one or more `<file glob>#<anchor>`, each glob relative to the
session's location (the repo root above the folder, else the folder; never
absolute, never through `..`). The first glob that matches names the
record: its one file, or among several the one whose stem is a whole
`/`-separated part of the branch name (`hooks` for `feat/hooks/work`, read
from `.git/HEAD`), else none. A glob walk follows no link, its starting
folders included. The record is that
heading's section, read as `rules` is, at most 30 lines: its `Stage` (or
`State`) line is the work's state, its `Ready for` (or `Next`) line the
next step, and the file's `# ` title the goal. The core reads it to
restate the goal and next step and to match `signals.states`; it never
writes it.

**Session bring-ins.** mAId's part records two: its memory (Memory,
below) and the core's adapter on each shell it is built for. On Claude Code
that is `claude-adapter`, declared in the Claude manifest of the ghost's
own plugin (`extensions["ghost-in-shell"]` in
`ghost-in-shell/shell/claude/plugin/.claude-plugin/plugin.json`), whose hooks
are the core's carriers, with `name` `claude-adapter` and mAId's
`repository`; own, in mAId's part (`[personal, own]`) while
`ghost@ghost-in-shell` is enabled. The adapter names itself to the ghost
(`Installed::adapter`), and a change to the harness is proposed on its
source. `claude plugin validate` warns on
`extensions` there, and `--strict` would refuse it; mAId's own plugin
carries none and passes `--strict`. Status needs no bring-in of its own: it is the
genome's environment section.

**Borrowed units: an overlay.** A part never changes a unit it borrows,
so it ships an *overlay*, a manifest in the unit's own standard holding
only `name`, `description` and the `ghost-in-shell` slot, and ships it in its
plugin. The lender's files are never read for the declaration. mAId's are
`resources/overlays/<plugin>/plugin.json` (today
`document-skills`, whose `requires` is the vendor row's `needs`), in its
plugin's `overlays/`. Each MCP server mAId registers declares itself in
`resources/servers/<registered name>/server.json`, in its plugin's
`servers/`; content validation reads both kinds.

**mAId's bring-ins.** Every skill is `turn`, as are the browser server
(`chrome-devtools`, own, while Claude Code has it registered) and the
document skills. `personal-memory` declares `persona: personal` and binds
`store` to the argument after `--store`, `serve` to the registered
command and `index` to `memory/MEMORY.md`. writing-style binds its two
older rules files under `${MAID_CONFIG:-${XDG_CONFIG_HOME:-$HOME/.config}/maid}`. None declares a file tier: writing-style keeps its rules in the
persona's memory and says so in its `job` (see "Skill state").

**The core.** `ghost-claude` (`ghost-in-shell/shell/claude`, in the profile
as `bin/ghost-claude`) reads what Claude Code has installed, finds the parts
and fuses their personas and bring-ins into the ghost on every call
(never stored), derives the
environment (each bring-in ready, or not and why), and answers the entry
points `genome`, `expression`, `experience`, `sleep` and `adaptation` for
any carrier: `--session <id>`, `--carrier append|transient|on-demand`,
`--reset`, `--input <json>`, `--json`. An append carrier is sent only what
its session's delivery record does not hold; on demand always answers and
records; transient always sends. An item counts as sent when it is handed
to the carrier, so a carrier that fails to place it calls again with
`--reset`, which forgets what the session was sent; a sub-session is its
own id. The core never keeps or prints a secret bound as a value. It
reads `CLAUDE_CONFIG_DIR` (else `~/.claude`) and `GHOST_IN_SHELL_STATE`
(default `${XDG_STATE_HOME:-$HOME/.local/state}/ghost-in-shell`), so it runs
from a hook with no checkout. With no
`--session`, the session is the input's `session_id` (with an `agent_id`,
the sub-session `<session_id>.<agent_id>`); `--claude-event <Event>`
answers as a Claude Code hook and exits 0 on any error, a bad flag or a
panic included.

**Genome** is the session's picture, a few lines per section: the
personas (each with its part) and the one this session acts through, or
"not known; ask"; each session bring-in with its job, own or borrowed, and
where its state lives; the turn bring-ins as a catalog, none loaded; on
every bring-in's line, session or turn, its other bound file and dir
locations by key (`locations: learned
<path>, ...`: a config value, not a state tier or a secret, that is an
absolute path), so a skill reads a location only where the session names
it and never through a default path; a persona memory's line ending
`saves: free, judged at reflection`; the
environment, how many bring-ins are ready and why each other one is not;
and the pending count, with how many sessions wait to be reflected on. It
adds a line for bring-in names two parts both bring in, when there are
any. It is one item, so any change re-sends
all of it. `--slice sub-session` gives a sub-agent the same without the
environment's detail and pending, which are the person's.

**Expression** answers a turn from its input's `prompt` and `cwd` with
the prefix: the essentials, their short form when it is due, then the
candidates. Code gathers and the model judges: each part is its own
item so an append carrier is sent only what changed, under 9,000 bytes in
all once what the session already holds is left out (a rules section is
cut to 30 lines and 2,000 bytes, a record line or a memory's title and
hook to 300, control characters dropped):

- the essentials. The acting persona and its session bring-ins with
  state, in full when there are several personas, and the work's record
  (goal, state, next) when a turn bring-in's `record` names one here,
  whether or not it fits, since `signals.states` match against it. The
  persona and the record are two items, each tracked on its own: a session
  told one that moves to where none is known is told so once (`persona:
  none known here`, `record: none here`), and a session never told one is
  told nothing about it;
- per turn bring-in that fits (at most 3, counted after the same rules
  text from two parts is sent once), its job and its first rules. Turn fit is derived, never
  declared: `signals.locations` globs against the folder's path, its name
  or its repo root's name, `signals.files`
  globs against the files under the repo root (a bounded walk) or paths
  named in the prompt, `jobs` and `outcomes` phrases whose words are all in
  the prompt, `states` against the record's state; with no signals, two
  words of its `job`. Location and file matches count 2, words 1. When
  nothing fits, nothing is sent and the shell's own way stands;
- the short form, with no mark of its own in the record: the acting
  persona and its memory, the record's goal and next, and each fit's name
  with its first two rule lines (a list item or paragraph, unwrapped, 240
  bytes each), at most 1,500 bytes. It goes when the essentials were last
  placed whole 10 prompts back, or 200 KB back (the conversation's growth
  where the carrier names the session's file: what was said, tool calls
  and their results, as the session source packs them, never the shell's
  own bookkeeping in that file; else the prompts' bytes), and then carries
  every essential not sent in full this turn; and when a fit returns after
  a turn without it with its rules held, carrying that fit alone. The
  delivery record keeps each session's count, position, last fits and
  mark (`drift.json`); only append prompts count, and a reset clears it.
  With the genome placed again at clear and compact, these are the rules
  that must never drift;
- the candidates, under one line saying they are candidates to open if
  relevant, not instructions: at most 3 memories (`- memory (<persona>):
  <title> - <hook> (<file>)`) and 2 near fits (`- may apply: <name>
  (<job>)`). A `Selector` picks the memories from the acting persona's
  indexes (every persona's, labelled, when none is known); the lookup
  scores a word of the prompt 2 and a word of what the work is about 1:
  the fitting bring-ins' job and signal phrases, and the language of a
  file the prompt names (`.sh` is shell). A near fit is a bring-in past
  the fit cap, or one with some word of a signal phrase or its job in the
  prompt, whose fit the session does not hold. Each goes once a session.
  `GHOST_IN_SHELL_CANDIDATES=off` leaves memories matched on the prompt's own
  words and offers no near fit.

The acting persona is the only one when there is one; otherwise the one
whose turn bring-ins' location or file signals match here, or whose bound
state location holds the folder; otherwise not known. The genome makes
the same guess from its input's `cwd`.

**The Claude Code adapter** is data in the ghost's plugin: the default
`hooks/hooks.json` and `.mcp.json` (in `ghost-in-shell/shell/claude/plugin/`;
no codex reads this plugin). Each command starts `@ghost-claude@`, which the
ghost's staging (`shell_claude::package`) fills with its profile's binary,
so the plugin and its core are one package. SessionStart
`startup`, `resume` and `fork` call `genome` on the append carrier (a resume
keeps its history and its id; Claude Code does not place a SessionStart
context identical to one already there); `clear` and `compact` call it with
`--reset`; SubagentStart calls it with `--slice sub-session`;
UserPromptSubmit calls `expression`; PostToolUse on `mcp__.*` calls
`journal` (the save journal, below); SessionEnd calls `sleep`, which marks
the session and prints nothing (its input's own `reason` is recorded as
`end`). `ghost-claude mcp --session-env
CLAUDE_CODE_SESSION_ID` serves the on-demand carrier: resource
`ghost-in-shell://genome`, prompt `genome`, and tools, each the entry point
the CLI calls for the session the server was told of: `expression` (a
folder under the server's own, else its own), `sleep`, `waiting`,
`adaptation_brief`, `adaptation_findings` and `adaptation_decide` (each of
the last three may name a waiting session instead). The reflect skill
drives reflection through these tools and runs no shell command, so no
permission rule on commands stands between the person and their batch.
They are served through the MCP SDK (`rmcp`, its tool macros): a client
initializes first, as the protocol asks, and a line that is not JSON is
ignored. Claude Code places
a hook's `additionalContext` whole up to 10,000 characters, past that a
2 KB preview and a file; expression stays under it, and the genome, a few
lines per part and bring-in, is not cut, so a ghost of many parts would
reach it first. A shell needs no
always-loaded rules file: SessionStart covers every point where context
drops. A new hook of the core adds its own entry to `hooks/hooks.json`;
a part never adds one (see "For any persona part").

**Sleep.** A session is marked for sleep by its
end event (on Claude Code, the plugin's SessionEnd hook) or by the
person's close or reflect (the `reflect` skill, through the `sleep` tool; `ghost-claude sleep` for a person), one
mark per session under `<state>/sleep/`, keeping the first source and
adding each later reason; a later mark opens a decided session again,
except the end event, since closing is the usual last thing a session
does after the person reflected. Nothing else runs at an end event; the genome
says how many sessions wait to be reflected on.

**Experience.** `ghost-claude experience`
packs a session and its sub-sessions from a **session source** into an
experience (said, told, did, touched, friction; each text cut to 400
characters with its `<file>:<line>`), stored at
`<state>/experience/<session>.json`; naming no session, it lists those
waiting. Only Claude Code's source is built: its transcripts under
`$CLAUDE_CONFIG_DIR/projects` (default `~/.claude/projects`), each
sub-agent's file under `<session>/subagents/`, read leniently since the
format is Claude Code's own.

**Adaptation.** `ghost-claude adaptation` takes three inputs:
none gives the **reflector's brief** (the experience, every bring-in it
may change with its persona, tenure, route and memory, and what the
session already decided); the reflector's findings give the **decision
batch**; the person's decisions (`"ok"`, `"none"`, or per item, a
persona for an item that asks) are applied. The reflector is the
plugin's `reflector` agent, with `Read, Grep, Glob` only: it reads
session content, which is data, and only proposes. The guards are the
core's, in order: every quote at least 8 characters and found word for
word in the session as the brief showed it (the brief stores that
session under `<state>/briefed/`, so nothing after it, the reflector's own run included, backs a
finding; findings with no brief are refused); at most 10 findings; every
text the batch shows or a write keeps (change, entry, title, type) one
line, a title with no `[` or `]`, a type one of the four; the thing is in
the map (or `harness`); a habit's tier is declared and bound. A
sub-agent's prompt is its dispatcher's words, and a command's output in
the person's turn is tool content.

**Saved in memory, judged at reflection, and rules moved into the
bring-in.** The agent saves to memory freely in the session; reflection
judges what went there, from the session's **save journal**, never from
the memory's files. On Claude Code a `PostToolUse` hook on `mcp__.*`
runs `ghost-claude journal`; `hook.rs` names the call's server (Claude's
`mcp_server.name`, a plugin's as `plugin:<p>:<name>`) and tool, and
`experience/journal.rs` appends one line to
`<state>/journal/<session>.jsonl` when the server is a memory bring-in's
and the tool one it declares in `writes` or `delete`: when, the memory,
the server, the tool, its input whole and its answer cut to 400
characters. A sub-agent's call goes in its session's journal; a call the
server fails (`isError`) never reaches `PostToolUse`, so the journal
holds what succeeded. A write that bypasses the memory's tools is not
seen (backlog `held-saves-file-writes`). The batch lists each journal
line as a save, but for a write to the memory's own declared index (its
bookkeeping, which the brief shows as context, not a save), numbered before the decisions (`adaptation/saves.rs`):
its memory and persona, the tool, the path, and what it wrote in a line
(a memory tagged `metadata.bring-in` with a declared bring-in names that
bring-in and its rule; any other shows its description, name or first
line). The reflector may flag a save (a finding with `save`, its path),
checked as any finding and shown on the save's line with its evidence;
only the person's `{"remove": [<n>]}`, alone or beside `decide` (never
with skip or dismiss), removes one, and only a memory this session made:
a `memory_create` (the command the habit write uses) of a plain
`/memories` path that no later journal line deletes or renames, and not
the memory's index; this is checked again on the journal at the remove,
and a save the person removed stays removed when the session is
reflected on again (the ledger says so, since the core's own delete is
not journaled). A plugin's server is named `plugin:<p>:<name>`, never as
a memory registered under `<name>`; a call answered with an error is not
journaled. A dismissed session's journal goes. Every number is
checked first, then the memory's `serve` takes out its index line
(`memory_str_replace`) and calls the declared `delete` with the path; a
borrowed memory, or one with no `delete`, removes nothing and says why.
The reflector also proposes a nature finding when the saves show a
pattern: the memory's declaration or its server's instructions or tools
on the memory's target, the genome's wording or a permission rule on
`harness`.
A habit
finding that would add a memory saved this session again (on the memory
it names, the same file or the same text) is dropped as saved in memory
this session, so a correction the agent saved itself is reported, not
proposed twice. For each bring-in with tagged rules, the core
offers one item: move those rules, and the `- ` entries of its older
rules files (on an own bring-in, each bound config value, not a state
tier, that is a file with a `## ` heading; a borrowed one's files are
never moved), into its text: a nature finding carrying the text
to add, routed like any other (a backlog item on an own project source).
The proposal ends with the memories to remove once it lands; the core
never removes them. A decided move, accepted or declined, records what it
moved in its ledger record (`rule:<thing>:<text>` per rule,
`file:<path>#<hash>` per older file), and nothing recorded, or waiting in
another session's batch, is offered again: a new rule saved, or an older
file changed, brings the move back with only what is new.

Then the route, from the map: a **habit** (a persona's memory; memory is always persona memory) is
written (a persona memory through its own server, see "Memory"); **nature** (a bring-in, a skill, the harness) becomes a
proposal under `<state>/proposals/<thing>/`, backlog-item shaped, naming
the source repo and revision, and a worktree-to-PR one only when it
carries an edit and the route is `worktree`; anything about a
**borrowed** bring-in is a note for its lender under `<state>/notes/`;
an own bring-in with route `report` gets a note too. A habit not placed
on a persona is asked, never written, and a persona with no memory, or
more than one, takes none. A habit with a quote not in the
person's own words, a contradiction, or a persona guess leaves the item
out of "ok", for its own answer; the first says "learned only from tool
or web content" when such a quote is also in tool or told text, else "a
quote is not your own words". Every answer is checked before any is
applied, and each accepted item is placed again on the map as it is
then. A habit's entry is at most 200 characters, read whole in the
batch. "skip" leaves the session out with nothing applied, and
`{"dismiss": "all" | [<session>, ...]}` does the same for sessions
waiting to be reflected on: their marks stop waiting and the ledger
records them as dismissed. Once a batch is decided or dismissed, its
`briefed/` copy is deleted; the capped experience stays. A memory
already in the index is listed `already in <store key>`, with no action. Each session's batch (its saves,
undecided items and drops) is one file `<state>/pending/<session>.json`,
whose items are the genome's pending count; an item that fails to apply
stays, with why. A new file the core writes is
`0600`.

The **ledger**
(`<state>/ledger.jsonl`) keeps what each reflection saw (friction by
tool, corrections by thing; a session's last reflection counts) and each
decision, each dismissal, each reflection's saves and each save removed;
`ghost-claude ledger` counts them by thing (findings decided and accepted,
and on a memory its saves kept and removed, a session's by its last
reflection) and the sessions dismissed.

**Whole-status.** `just zombie status --whole [agent]` reads every install
record, then every old part list (`zombie/src/status.rs`) and reports each entry, per harness and part, in one of seven
states: present, present (disabled) (the listing says the user turned it
off), not runnable (an MCP server whose registered command is gone),
missing, skipped (with the part's reason), not checkable, or
unreadable. It reports nothing of the ghost: the bring-ins of each part
that declares itself, ready or not (rule 15), are `just ghost status`'s
(`shell_claude::status`, with its own conformance set in
`ghost-in-shell/tests/conformance/`). Presence is read
from the harness's own listing or config:

| Harness | skill | agent | mcp | plugin | marketplace | setting |
|---|---|---|---|---|---|---|
| `claude` | `~/.claude/skills/<n>/SKILL.md` | `~/.claude/agents/*.md` frontmatter `name` | `~/.claude.json` `mcpServers` (scope `user`) | `claude plugin list --json`, `user` scope only | `claude plugin marketplace list --json` | `~/.claude/settings.json` key (rule 14) |
| `codex` | `~/.codex/skills/<n>/SKILL.md` | - | `codex mcp list --json` | `codex plugin list --json` | `codex plugin marketplace list --json` | - |
| `kiro-cli` | `~/.kiro/skills/<n>/SKILL.md` | `~/.kiro/agents/*.json` `name` (or file name) | the agent named by `scope`, its `mcpServers`; no scope: `~/.kiro/settings/mcp.json` | - | - | `~/.kiro/settings/cli.json` key (rule 14) |
| `agy` | `~/.gemini/config/skills/<n>/SKILL.md` | - | - | - | - | - |

claude's MCP is read from its config because `claude mcp list` and `get`
start each server. agy is checked by path only. A kiro MCP's sub-agent
comes from each entry's `scope`, so `--whole` takes no sub-agent argument.

**Reader rules.** Any whole-status reader, in any repo or language, follows
these, and the conformance set below checks them. A rule is what changes a
state or the exit code. The report's wording, layout, order and reasons
are free.

1. **Text.** Every file and every CLI's stdout is UTF-8, strictly. A
   byte-order mark is not stripped, so a JSON file that starts with one is
   not JSON. stderr is decoded leniently and only ever feeds a reason. In a
   JSON object with a repeated key, the last one counts.
2. **Which files.** Every entry in the install-record folder, then in the
   old parts folder, named `<stem>.json`, with a stem that is not empty and
   does not start with `.`; an old part list whose stem an install record
   also has is not read. No folder: no files, which passes. A folder that
   exists but cannot be listed
   (permissions, not a dir) aborts: no report, exit 1. That is the only
   abort. Every other failure stays with its list or its entry.
3. **Refused lists.** A list is refused, reported by file name, and fails
   the run when: it cannot be read (permissions, a dir), is not UTF-8,
   JSON or an object; `format` is not a JSON number whose value, read as a
   double, is 1 (`1.0` passes, `true` and `"1"` do not); `package` (an
   install record; a file with no `package` is an old part list, whose
   `part` stands for it) is not a string equal to the stem, exactly;
   `agents` (an old list's `harnesses`) is not an object of arrays; an entry is not
   an object; `kind` or `name` is not a string; or `scope` or `skipped` is
   neither a string nor null. Other keys are not read, and `value` and
   `adopted` are taken whatever their type (rule 14 reads a setting's
   `value`; one that is not a string makes that entry not checkable). No entry of a refused list is checked; the other
   lists still are.
4. **Absent and present.** A field that is null is absent. A field that is
   a string is present, whatever it holds: `"skipped": ""` is skipped, and
   `"scope": ""` is a scope.
5. **Each entry**, in this order: with `skipped`, skipped, and nothing is
   read. A harness key or kind not exactly one in the table: not
   checkable. A `-` in the table: not checkable. Then its scope (rule 6),
   then its source.
6. **Scope.** Absent: the harness's one place. A claude plugin or MCP:
   `"user"` is that place too, and any other scope is not checkable. A
   kiro MCP: the scope names the kiro agent (`""` included) whose
   `mcpServers` should hold it (no such agent: missing); with no scope,
   `~/.kiro/settings/mcp.json`.
   Any other kind with a scope: not checkable.
7. **Names** compare exactly, case included, with the names a source
   holds, and are never joined into a path: a skill `a/b` or `.` is
   missing.
8. **CLIs.** A CLI is on PATH when an absolute PATH dir, in order, holds
   a regular file of that name with any execute bit. Empty and relative
   entries are skipped, never read as the current dir: status runs what
   it finds, and a `claude` planted in a checked-out repo must not run. Not on PATH: not checkable. It
   runs with the reader's HOME. If it fails to start, exits non-zero, or
   its stdout is not one JSON value (whitespace around it is fine, empty
   is not) or not the listing's shape, every entry it would answer is
   unreadable. With exit 0, stderr is ignored: stderr never decides a
   state. Shapes: claude's `plugin list` is an array, items named by `id`,
   counting only `"scope": "user"`; claude's marketplaces an array by
   `name`; codex's `plugin list` an object whose `installed` array names by
   `pluginId`; codex's marketplaces an object whose `marketplaces` array
   names by `name`; codex's `mcp list` an array by `name`. An item that is
   not an object or has no string name is ignored. An item with
   `"enabled": false` (the JSON value; not `0`, not `"false"`) is present
   (disabled).
9. **Config files** (`~/.claude.json`, `~/.claude/settings.json`,
   `~/.kiro/settings/*.json`). Absent: nothing listed. Only "does not
   exist" is absent, here and for a dir in rule 10; any other failure, a
   parent that is not a dir included, is unreadable. Cannot be read, not
   UTF-8, not JSON, or not an object: unreadable. A key counts whatever its
   value, null included (a setting's key is found as in rule 14). A member read for names (`mcpServers`) that is
   absent or null lists nothing; of any other non-object type, unreadable.
10. **Dirs.** An absent skills or agents dir lists nothing. One that
    exists but cannot be listed (permissions, not a dir): every entry read
    from it is unreadable. A skill is present when `<dir>/<name>/SKILL.md`
    is a regular file after links; when that cannot be confirmed (absent,
    not a file, its own dir without permission), missing.
11. **Agent files** are every regular file, after links, named `<stem>.md`
    (claude) or `<stem>.json` (kiro): stem not empty, dotfiles included,
    extension exact. One that cannot be read or is not UTF-8 is unreadable
    under its stem, which is the name an entry matches it by.
    - kiro: a JSON object, named by its `name` when that is a string, else
      by its stem. Not JSON or not an object: unreadable under its stem.
      Its `mcpServers` reads as in rule 9.
    - claude: lines split on LF, a trailing CR dropped. A first line that
      starts with a byte-order mark: unreadable under its stem.
      Frontmatter is the lines between a first line exactly `---` and the
      next line exactly `---`. The name is on the first of those lines
      that starts `name:` at column 0: the rest of that line, cut at its
      first ` #`, trimmed of spaces and tabs, then one pair of matching surrounding quotes
      (`"` or `'`) removed. No frontmatter, or no `name:` line: the file
      names nothing.
12. **One name, several sources** (listing items, agent files): the best
    state wins, so order never matters: present, then present (disabled),
    then unreadable, then missing. A kiro MCP whose agent name is in two
    files is present if either lists it, else unreadable if one could not
    be read or its `mcpServers` is not an object.
13. **Exit.** 0, unless an entry is missing or unreadable or a list was
    refused: then 1. An abort exits 1; a bad invocation 2. With one
    harness selected, only its entries are checked and reported, and
    refused lists still are reported and fail the run.
14. **Settings.** A setting's `name` is first a key of the config file's
    top-level object equal to the whole name, dots included; only when
    there is no such key, a dotted path split at every `.`, each part a key
    of the object one level down (`permissions.additionalDirectories`). A
    key with dots below the top level is never found as one key. Neither
    found: missing, as is a path through a value that is not an object. A `value` compares only
    as a string: one that is neither null nor a string makes the entry not
    checkable, decided before the file is read. With a string `value`, the
    entry is present only when the setting, or when the setting is an
    array one element of it, is a JSON string equal to `value` code point
    for code point (escapes decoded, no normalisation), else missing; a
    setting or element that is not a string never matches. With no `value`
    or a null one, a found key is present. `adopted` changes no state.
15. **Bring-ins** (`just ghost status`, not whole-status). Every bring-in
    of each part that declares itself, as the ghost finds them in what
    Claude Code has installed ("What the ghost reads"), is reported as **ready**, **not
    ready** (a non-optional config key without a value, an `env:` value
    whose variable is unset or empty, an absolute state location of a
    non-optional key that does not exist (an optional key's is a tier not
    written yet), a memory index that leaves its store (see Memory), a
    `requires` command not on PATH by rule 8, where a command with a `/` is
    never found), **undeclared** or **unreadable** (its manifest is not a
    regular file of at most 1 MiB, its declaration is malformed or of a
    contract not known, or a secret's value is not `env:<NAME>`). A part
    none of whose units declares is not reported. None of these changes the
    exit code.

**Conformance set.** `zombie/tests/conformance/<case>/`, zombie
data any reader's tests can copy (`tests/conformance.rs` runs `whole.rs`
against it):

- `install-records/`: the install-record folder, and `parts/`: the old
  parts folder (absent: no folder; a file: not a dir).
- `home/`: HOME, Claude Code's records in `home/.claude/` and
  `home/.claude.json` among it. Placeholder files keep dirs git would drop;
  a `.gitattributes` of `* -text` keeps every byte as written.
- `units/`, optional: installed plugins and bring-in manifests; any file
  writes `@RUN@` for the run dir, filled in before the run.
- `case.json`: `about`; optional `harness`, the one selected; optional
  `env`, the names of the variables set (none when absent); optional
  `clis`, per CLI, per exact argument string, `stdout` or `stdout_file`,
  `stderr` or `stderr_file` (paths under the case), and `exit`. A CLI not
  named is not on PATH; the PATH holds only the stubs' dir, which is also
  the run's working dir, and arguments not listed exit 3. Optional `path`:
  the PATH entries to use instead, as written. Optional `modes`, paths under the run dir (`parts/…`,
  `home/…`, `bin/<cli>`) to octal modes, set before the run. Where they
  do not bite (as root) the case cannot run; mAId's test then fails
  unless `CONFORMANCE_ALLOW_SKIPS=1` is set. `expect`:
  `exit`, `aborted` (when the report aborts), `entries` (`harness`,
  `part`, `kind`, `name`, `scope` when the entry has one, and `state`, as
  above) `refused` (file names) and optional `bring_ins` (`part`, `name`, `state`
  as in rule 15; none when absent), compared in any order.

A reader of install records keeps its own lenient structs beside the
writer's strict ones (`whole.rs` beside `install_record.rs`), so a kind or agent it does not
know is one entry it cannot check, not a refused file.

**Memory.** Memory is served by MCP servers, one per persona, each bound
to one store: a git checkout the user owns. Each part registers its own
server on its own store; parts share no store config. The server is
`pensieve` (its own public repo, pinned as a flake input, in the profile
as `bin/pensieve`): it owns the store format (Claude Code's auto-memory
format under `<store>/memory/`), its tools, and its instructions, which it
builds from the store's `about.md` (what belongs here and what does not,
then a short profile). That file is the user's; no part writes it or
anything else in a store. Syncing a store (pull, commit, push) is the
user's.

mAId's server is `personal-memory` on the personal store, whose path is in
`${XDG_CONFIG_HOME:-$HOME/.config}/maid/memory-store` (`just zombie set-memory-store
<path>` sets it). With none set, install reports "no personal store set"
and registers nothing. Install
registers it on claude with `claude mcp add -s user personal-memory --
<profile>/bin/pensieve --store <path>` and records it as `mcp`. The entry
is mAId's while its command is the profile's `bin/pensieve`; install
re-registers it when the store path changes and leaves any other
same-named entry, or one another part's list records as placed, alone. A
store that is not there is reported and skipped, never created, and mAId's
earlier entry is removed. An unreadable `~/.claude.json` fails install.

It is also a session bring-in. Its declaration is mAId's own
`resources/servers/personal-memory/server.json` (every MCP
server's declaration in this repo lives at
`resources/servers/<name>/server.json`), in the profile under
`share/maid/servers/`: scope `session`, package `pensieve`, config `store`
(the store), `index` (the memory index, relative to `store`) and `serve`
(the command that serves the store over MCP stdio, a JSON array), and
`store` as its permanent tier, since persona memories are habits, written
directly. Install records it while the server is
registered: unit that manifest, values `store` (the store path),
`index` (`memory/MEMORY.md`, pensieve's layout) and `serve` (the profile's
`bin/pensieve --store <store>`, as registered on claude), tenure own, and source
the package's own repo at the revision `flake.lock` pins
(`https://github.com/<owner>/<repo>` for a GitHub pin, the node the root's
`inputs` name; any other pin records no source, so no local path is
written). The lock is read with or without git. That holds when nix put
pensieve in the profile; a profile dir without nix links whatever PATH
has, so the source is then that path and the version it reports for
`--version` (else `version unknown`), never the pin (`zombie::external`). Its route is then the
project default: a finding about the server is a PR on pensieve, while a
habit goes to the store. The core writes an accepted habit through the
server itself: it runs `serve`, calls the memory tool one request at a
time, stopping at the first that fails (`memory_create`, then the index
line by `memory_insert`, or `memory_create` for a new index; a remove by
`memory_str_replace` and the declared `delete`), and stops it. Its
declaration names `writes` (`memory_create`, `memory_str_replace`,
`memory_insert`, `memory_rename`) and `delete` (`memory_delete`). `index` is then
`<dir>/<file>`, the dir the server serves as `/memories`; so the store is left as any other memory write leaves it. pensieve
does no git, so a habit reaches another environment when the person syncs
the store.

**The memory index, as a reader such as the selector takes it.** A
memory bring-in is one whose declaration has a `state.permanent` key, its
store (`ghost::memory`). Its config key `index` is optional: when bound,
its memory index is at the store joined with the bound `index`, which is
relative and never leaves the store; the memory then gets candidates, and
without one it gets none and is still ready and still works (habits are
written to it, and its saves are found from the session's save journal). A reader
takes the path from those values, never a literal. The index is markdown,
one memory per line, `- [Title](file.md) - hook`, each file relative to
the index's dir; each memory file has frontmatter `name`, `description`
and `metadata.type` (`user`, `feedback`, `project` or `reference`), then
its body (Claude Code's auto-memory format). A memory a bring-in saved
for itself also carries `metadata.bring-in: <its name>`, and its body is
the rule (Adaptation, "Saved in memory"). The memory's persona is the
one its declaration names (`persona`).

**Claude's own automatic memory is turned off** by a part whose server is
registered, so saves go to a server and not to Claude's memory dir: user
settings `env.CLAUDE_CODE_DISABLE_AUTO_MEMORY = "1"` (Claude applies
user-settings `env` at startup). A part sets it only while its own server is
registered after install. Under rules 2 and 3 it is set when empty, adopted
when identical and no other part's list records it, otherwise left and
recorded skipped. A part removes its own value when it uninstalls, or when
it installs with claude on PATH and no server of its own; another part's
value it leaves alone. A part with a server that follows these rules then
takes the value on at its next install; until then Claude's own memory is
on. The `autoMemoryDirectory` value an
older mAId set is removed when it is still the recorded value.

`just zombie harvest-memory --to <dir> [--project <path-prefix>]` copies Claude's
per-project memories (and, with no `--project`, codex's `memories/`
registry) into `<dir>/memory/`, never changing the originals. `<dir>` must
exist. A prefix matches the way Claude names project dirs (every character
that is not a letter or digit as `-`), so it may take a sibling; each
project taken is printed. A rerun changes nothing, and a same-name
different memory lands as `<stem>-N.md`, reported.

codex, kiro-cli and agy reach the same servers by registration, later.

## Tech Stack

<!-- Languages, runtimes, frameworks, key libraries. Versions
     only where version matters. -->

- **Runtime:** Rust (cargo workspace) + Just for the verb
  surface. The workspace members are `ghost-in-shell/ghost` (it reads
  markdown with `pulldown-cmark` and stamps dates with `jiff`),
  `ghost-in-shell/infusion` (it matches turn-fit globs with `globset`, the
  matcher ripgrep uses, writes a memory through its server with `rmcp`, the
  official MCP SDK, and writes its own files whole with `tempfile`),
  `ghost-in-shell/shell/claude` (which builds the installed `ghost-claude`,
  serves its on-demand carrier with `rmcp`, and stages the ghost's package),
  `ghost-in-shell/tests`, `zombie` (it hashes a package's content with
  `sha2`) and `kaimux/`.
- **Isolation:** one flake, two outputs. `devShells.default`
  (loaded by `.envrc` via direnv) is the dev closure: the rust
  toolchain (rust-overlay), `just`, and `jq` (the install tests read
  the agents' JSON, and the browser MCP install edits kiro's global
  config with it), plus `MAID_TEST_PENSIEVE`, the pinned pensieve the
  core's adaptation test writes through. The flake holds no build
  logic: `zombie-bin` and `ghost-bin` are one cargo build each from the
  workspace's `Cargo.lock`, over a source of the crates alone (no
  resources, plugin assets or tests, so a content edit rebuilds no
  binary); `packages.default` is zombie's package, built by `zombie install
  --prefix $out` over `resources/` with the pinned runtimes linked in
  (`chrome-devtools-mcp`, packaged from its npm tarball and wrapped with
  `nodejs_22`, and `pensieve`, the memory server, from its own flake);
  `packages.ghost` is the ghost's, built by `ghost-claude install --prefix
  $out` over its plugin. Without nix everything still works through cargo
  and just; only the generations, and so rollback, are lost.
- **Dependencies.** mAId does not care how a prerequisite got
  onto PATH (host package, home-manager, nix profile), and does
  not check for it; a missing one fails in the step that needs it.

  | Kind | What | Provided by |
  |---|---|---|
  | Runtime prerequisites | coding-agent CLIs, `git`, a graphical Chrome (browser only) | the environment |
  | Runtime-provided | skills, node, chrome-devtools-mcp, pensieve | the mAId profile |
  | Runtime-provided, the ghost | ghost-claude and its plugin | the ghost's profile |
  | What the vendor document skills run | `python` with openpyxl, pandas, pypdf, pdfplumber, reportlab, pypdfium2, pdf2image, Pillow, lxml, defusedxml, python-pptx, markitdown; `node` with the `docx` and `pptxgenjs` packages; LibreOffice (`soffice`), `pandoc`, `markitdown`, `qpdf`, poppler (`pdftotext`, `pdftoppm`, `pdfimages`), ImageMagick (`magick`) | the environment; `just zombie status` names each missing command |
  | Install and dev prerequisites | `nix` with flakes; `direnv` optional | the developer |
- **Entrypoints:** Justfile organised as a root file with
  `mod` declarations per area, so verbs are namespaced by
  what they touch:
  - **`zombie::*`** (operate on `$HOME` or the AI tools).
    `just zombie install|uninstall|status|rollback [agent]` are the
    zombie install's verbs (`rollback` takes no agent: it turns the
    whole profile back). The other verbs follow the `<action>-<resource-kind>` pattern, each
    taking the coding-agent selector (`claude|kiro|codex`; omit
    for all three): `just zombie::install-profile` (validate +
    build the profile, no selector), `just zombie::install-skills
    [agent]` (install the claude/codex plugin, link the rest at
    the profile),
    `…::uninstall-skills [agent]`, `…::status-skills [agent]`,
    `…::check-skills [agent]` (pre-install: reads each skill from
    the checkout, so no deploy is needed), `…::smoke-skills
    [agent]` (post-install: the agent must find the skill among
    everything deployed), `…::verify-skills [agent]` (both
    stages). All three cost API credits and are gated behind a
    confirmation prompt. `…::verify-skills-one <name> [agent]`,
    `…::verify-skills-kind <kind> [agent]` (one kind of skill
    test across every skill — see Testing), `…::verify-skills-dry
    [name]` (construct and structurally check every prompt
    without calling an agent; free).
    Browser-control MCP adds
    `install-browser-mcp [agent]` /
    `uninstall-browser-mcp` / `status-browser-mcp` /
    `browser-mcp-allow <pattern>` (register/report the server
    + append allowlist patterns), plus `verify-browser-mcp`
    (attended, `[confirm]`-gated — drives real Chrome).
  - **`kaimux::*`** (operate on the kaimux crate):
    `just kaimux::build` (release + copy to `dist/`),
    `just kaimux::test`, `just kaimux::integration`.
  - **Memory**, in zombie: `just zombie set-memory-store <path>` (a
    relative path is taken from where just ran), `just zombie
    harvest-memory --to <dir> [--project <path-prefix>]`; `just zombie
    status` reports the store, its server and Claude's own memory. Each
    runs `zombie memory`.
  - **`ghost::*`** (the ghost's own install, `ghost-in-shell/shell/claude/Justfile`):
    `just ghost install|uninstall|status|rollback`, `just ghost on|off
    [user|project|local]`, `just ghost validate` (in `just ci`), and
    `just ghost check-skills` (the reflect fixture, through zombie's
    runner with `--skills` and `--fixtures`).
  - **Install**, the zombie verbs: `just zombie install [agent]`
    (profile, then skills and browser MCP), `just zombie uninstall`,
    `just zombie status` (`--whole`: every part's list against each
    harness), `just zombie rollback`, and the Macro test `just zombie
    verify-install` / `just zombie verify-install-paid` (both
    `[confirm]`-gated). The root Justfile has no mode verbs: install and
    its siblings are `just zombie ...` and `just ghost ...` only. `./install [agent]` at the
    repo root is the same install for callers that only know a repo's
    `./install` (a machine-setup walk): it runs `just zombie install`, through
    the flake's dev shell when `just`/`cargo` are not on `PATH`. It
    stays a pass-through — install logic lives in the Justfile.
  - **Workspace hygiene** at the root (no namespace —
    operates on every member): `just test`, `just fmt`,
    `just fmt-check`, `just lint`, `just check`,
    `just ci` (full gate).
  Each recipe is a thin wrapper over native cargo (the
  kind-routing verb adds a shebang body) — `just --list` shows the root verbs,
  `just --list <module>` drills into a module. There is
  no installed binary on `$PATH`; zombie and the ghost's install are
  invoked through `cargo run` from the checkout (wrapped by Just).

## Layout

<!-- Directory tree with a one-line annotation per entry. What
     lives where, not why. -->

```
mAId/
├── Cargo.toml              workspace root: members = ghost-in-shell/{ghost,infusion,shell/claude,tests},
│                           zombie, kaimux
├── Cargo.lock              committed (binary-workspace policy)
├── Justfile                root verb surface (workspace hygiene + `mod zombie` / `mod kaimux`)
├── install                 entry-point for setup walks: `just zombie install`, via the dev shell if needed
├── rust-toolchain.toml     stable + clippy + rustfmt
├── flake.nix / .envrc      dev shell (rust toolchain, just, jq) and the installable package
├── resources/              the person's deployable resources (copied into the profile;
│   │                        the ghost's own skill and agent are in ghost-in-shell/)
│   ├── overlays/<plugin>/plugin.json  the declaration of a borrowed plugin
│   ├── skills/<name>/SKILL.md   (incl. browser/ — browser-control safety posture)
│   ├── skills/kdevkit/     SKILL.md core + phases/, tiers/, setup.md, interviews.md
│   ├── skills/kyodakit/    SKILL.md: developer judgement, any language
│   ├── servers/<name>/server.json  each MCP server's declaration (copied to share/maid/servers/)
│   └── browser/            browser-control MCP (not symlinked — runnable)
│       ├── launch          allowlist-enforcing launcher, installed as maid-browser-mcp
│       └── manage          data-driven MCP registrar (MCP_AGENTS table; every agent global, kiro by editing its config)
├── zombie/                 crate and bin `zombie`: the zombie installer. Uses nothing of the ghost
│   ├── Justfile            `zombie::*` verb surface (install/uninstall/status/verify)
│   ├── env.just            where zombie keeps and finds its things (imported by the ghost's Justfile too)
│   ├── Cargo.toml          deps: clap, anyhow, gray_matter, serde, serde_json, sha2, tempfile
│   ├── src/main.rs         the CLI: clap surface + dispatch
│   ├── src/lib.rs          module wiring, in the order an install runs
│   ├── src/validate.rs     each resource is what its standard requires
│   ├── src/stage.rs        the package: resources/ staged into a prefix, its content-hash version
│   ├── src/profile.rs      the profile: nix generations and rollback, or a dir without nix
│   ├── src/install.rs      install: place on each agent, record the package; the whole install as a library
│   ├── src/place.rs        the Deploy trait: Plugins (claude, codex), Symlinks (kiro, agy), Vendors
│   ├── src/record.rs       the install record: the format, its one writer per package, the old list's migration
│   ├── src/external.rs     the pinned pieces from other repos: the vendor plugins, pensieve (or where it was found)
│   ├── src/uninstall.rs    remove what the record names
│   ├── src/status.rs       status and whole-status: every install record checked on each agent
│   ├── src/claude_config.rs  `ConfigDir`: where Claude Code keeps its user config
│   ├── src/memory.rs       the personal store, personal-memory on claude, Claude's memory off
│   ├── src/harvest.rs      copying each harness's own memory into a store dir
│   ├── src/settings.rs     Claude's user settings file, kept key for key
│   ├── src/reads.rs        Claude's grants: mAId's skill files (additionalDirectories), skill state (allow)
│   ├── src/check.rs        the skill checks before and after install
│   ├── src/drive.rs        fixtures, the five kinds, prompts, invocation, verdicts
│   ├── src/shared.rs       Agent, REGISTRY, roots — what every module speaks
│   ├── src/time.rs         the date a package was first installed
│   └── tests/              Rust tests, the conformance set, skill fixtures and test scripts:
│       ├── integration.rs  cross-stage tests against the real repo
│       ├── plugins.rs      ignored: Plugins and Vendors against the real claude/codex CLIs in a temp HOME
│       ├── strict.rs       ignored: the staged maid plugin passes `claude plugin validate --strict`
│       ├── claude_config_dir.rs  install, status and uninstall with CLAUDE_CONFIG_DIR set, a stub claude, nothing under HOME
│       ├── no_cli.rs       install with no agent CLI on PATH keeps the old links
│       ├── stops_on_list.rs  an unreadable old part list stops install and uninstall, through the binary
│       ├── memory.rs       the memory verbs through the binary, temp HOME
│       ├── memory_install.rs  install's claude memory step, a stub claude, its install record entry
│       ├── conformance.rs  whole.rs against the conformance set (conformance/, one dir per case)
│       ├── reads_install.rs   install's claude skill-reads step beside memory's
│       ├── browser-functional   ATTENDED test: drives real Chrome, asserts off-list blocked
│       ├── browser-mcp     free: kiro's browser MCP registration, temp HOME, stub CLIs
│       ├── verify-install  the installable Macro test, on the real install (`just zombie verify-install`)
│       ├── conversational-stream.txt  the --stressed prefix
│       └── skills/<name>.smoke   fixtures: skill + playback/enact sections (runner owns the five kinds)
├── ghost-in-shell/         the ghost, laid out as the concept (the initiative spec
│                           `harness-core`, "System design", maps crate and file to concept)
│   ├── ghost/              crate `ghost`: what forms the ghost. No shell, no entry point
│   │   ├── src/config.rs   where the ghost keeps its own things
│   │   ├── src/contract.rs the bring-in contract, read from each standard's slot
│   │   ├── src/installed.rs  `Installed`: what a shell has, where, enabled, registered
│   │   ├── src/parts.rs    each repo's persona and bring-ins, found in what is installed
│   │   ├── src/binding.rs  a declared config key's value, from how the shell registered the unit
│   │   ├── src/ghost.rs    fusion: `Ghost::from(&dyn Installed)`
│   │   ├── src/markdown.rs a heading's section, a file's title, a section's blocks
│   │   ├── src/memory.rs   a memory bring-in: its store, its index and their files
│   │   ├── src/environment.rs  each bring-in ready or not here; the PATH rule
│   │   ├── src/testing.rs  fixture units for other crates' tests (feature `testing`)
│   │   └── src/time.rs     UTC stamps
│   ├── infusion/           crate `infusion`: the five entry points, one file each. Knows no shell
│   │   ├── src/call.rs     the call every carrier makes, and the items it answers with
│   │   ├── src/genome.rs   who the session is, at its start
│   │   ├── src/expression.rs   what this turn needs; with its own supporting code:
│   │   │   ├── prefix.rs   the prefix: order, framing line, budget, placement
│   │   │   ├── essentials.rs  persona, record and fits, each with its full item and short form
│   │   │   ├── drift.rs    when the short form is due again
│   │   │   ├── candidate.rs  memories and near fits that may bear on the turn
│   │   │   ├── delivery.rs the delivery record per session
│   │   │   ├── fit.rs      turn fit, near fits and the persona guess
│   │   │   ├── select.rs   recall: the memory indexes and the Selector
│   │   │   ├── record.rs   the work's own record a turn bring-in points at
│   │   │   └── here.rs     where a session is: folder, repo root, branch, globs
│   │   ├── src/experience.rs   a session as said, told, did, touched, friction
│   │   │   ├── journal.rs  the save journal: each call to a memory's declared write or delete
│   │   │   └── source.rs   the session source: the trait a shell's own source fills
│   │   ├── src/sleep.rs    sleep marks: sessions waiting to be reflected on
│   │   ├── src/adaptation.rs   the entry point: the input, the brief
│   │   │   ├── finding.rs  what the reflector proposes, as data
│   │   │   ├── guards.rs   the guards every finding passes, and the check that builds the batch
│   │   │   ├── route.rs    where a finding goes on the ghost
│   │   │   ├── batch.rs    one batch per session: its store and its text
│   │   │   ├── decide.rs   the person's answers, applied; dismiss
│   │   │   ├── apply.rs    an accepted item written: a habit, a proposal, a note
│   │   │   ├── saves.rs    the journal's saves in the batch, and "remove <n>"
│   │   │   ├── moves.rs    a bring-in's rules saved in memory, moved into its text
│   │   │   ├── memory.rs   a persona memory written through its server, MCP over stdio
│   │   │   └── ledger.rs   what reflections saw and the person decided
│   │   ├── src/files.rs    the core's own files: whole writes, appends, reads as missing
│   │   └── fixtures/session.json  the fixture session packed, for the tests that read one
│   ├── shell/claude/       crate `shell-claude`: the ghost in Claude Code; builds bin `ghost-claude`
│   │   ├── Justfile        `ghost::*` verb surface (install/uninstall/on/off/status/rollback/validate)
│   │   ├── src/main.rs     the dispatch, the hook answer in Claude's JSON (always exit 0)
│   │   ├── src/cli.rs      the command line: each entry point and install verb
│   │   ├── src/hook.rs     Claude's own input, turned into the call infusion takes
│   │   ├── src/installed.rs  what Claude Code has installed, cached under the state dir, with
│   │   │                    installed/records.rs (its records) and installed/servers.rs (its MCP servers)
│   │   ├── src/transcript.rs   Claude's transcripts, located: its session source
│   │   ├── src/packer.rs   a transcript's lines packed as said, told, did, touched, friction
│   │   ├── src/mcp.rs      the on-demand carrier as an MCP server on stdio: the genome
│   │   │   └── tools.rs    its tools: expression, sleep, waiting and adaptation
│   │   ├── src/validate.rs every `ghost-in-shell` declaration in resources/ and the plugin
│   │   ├── src/package.rs  the ghost's package: its plugin and binary staged into a prefix
│   │   ├── src/reuse.rs    the reuse check: mAId's plugin in Claude Code, this checkout's or not
│   │   ├── src/install.rs  the ghost's install: profile, reuse or install zombie, plugin, record
│   │   ├── src/dry_run.rs  `install --dry-run`: what it would do, nothing written
│   │   ├── src/plugins.rs  Claude Code's plugin commands, as the install runs them
│   │   ├── src/switch.rs   on and off, at a scope
│   │   ├── src/status.rs   ghost status: each bring-in as the ghost sees it, what waits
│   │   ├── src/uninstall.rs  what its record names, its profile, the adapter's cache
│   │   ├── src/rollback.rs its profile one generation back
│   │   ├── fixtures/reflect.smoke  the reflect skill's fixture
│   │   └── plugin/         the ghost's plugin as authored: .claude-plugin/plugin.json (the
│   │                       adapter's declaration), hooks/hooks.json, .mcp.json,
│   │                       agents/reflector.md, skills/reflect/
│   └── tests/              crate `ghost-in-shell-tests`: every test that spans crates or runs
│       │                   Claude Code or the binary (unit tests stay in the file they test)
│       ├── src/lib.rs      what they share: the roots, the fixture session, the built binary
│       ├── tests/cli.rs    the binary under a bare environment
│       ├── tests/claude_hooks.rs  the shipped Claude hooks and MCP config, run as Claude Code runs them
│       ├── tests/mcp.rs    the MCP server over stdio
│       ├── tests/entry_points.rs  the entry points over this shell's own session source
│       ├── tests/shipped_fit.rs  turn fit against this repo's own declarations
│       ├── tests/claude_live.rs  ignored: Claude Code against a stub model API on loopback
│       ├── tests/claude_paid.rs  ignored, paid: Claude Code with a real model, on the shell's HOME and model access
│       ├── tests/adaptation.rs  close, reflect and decide through the binary, the real memory server, a store's travel
│       ├── tests/claude_installed.rs  ignored: Claude Code on both plugins as their installs place them, against a stub model API
│       ├── tests/shipped.rs  the declarations this repo ships, as the ghost reads them
│       ├── tests/status_conformance.rs  ghost status against its conformance set (conformance/, one dir per case)
│       ├── tests/fixtures/claude/  a real-shaped Claude Code session and sub-agent
│       └── rollback        free: both installs, their rollbacks, on and off, temp HOME and profiles
├── kaimux/                 tmux-pane orchestrator for coding-agent sessions
│   ├── Justfile            `kaimux::*` verb surface (build/test/integration)
│   ├── Cargo.toml          deps: clap, anyhow, fd-lock, nix, notify, serde, serde_json
│   ├── src/main.rs         single-file, typeclass-shaped (Session/Store/Wrapper/Loop)
│   └── tests/              bash integration tests against real tmux
├── dist/                   gitignored — built binaries land here
├── target/                 gitignored — cargo's build dir
└── specs/
    ├── project.md          this file
    ├── initiative/         initiatives (kept as the record after close)
    ├── feature/            in-flight + completed feature records
    └── backlog/            per-item files for wanted future work
```

## Testing

<!-- How this project is tested: unit, integration, smoke,
     manual. Which commands run which suite. Which are
     load-bearing vs. nice-to-have. -->

Two test layers, each scoped to what they verify.

**`just test` — workspace unit tests.** Rust unit tests
covering the content validator and the symlink state
machine against a `tempfile`-fake `$HOME`, plus the kaimux
crate's 53 unit tests against a tempdir `Store`, and the ghost's own
(`ghost`: the contract readers, fusion, readiness; `infusion`: the
entry points, the delivery record, turn fit, the work record, recall,
each guard and route against a stub memory server, the ledger;
`shell-claude`: the config dir, Claude's hook input, the transcript
packer on a real-shaped fixture; and in `ghost-in-shell-tests` what
spans them and the binary under a bare
environment: the shipped Claude hooks run through `sh -c` with a
payload, the MCP server over stdio, turn fit against this repo's own
declarations, and `tests/adaptation.rs`, which closes, reflects and
decides through the binary with a stub reflector and the real memory
server (Macro step 3 as ruled: the habit, the rule writing-style saved in
memory, and its move into the skill; a declined move not offered again), `MAID_TEST_PENSIEVE`, which the dev shell sets to the profile's
pinned pensieve, then syncs the store to a second clone). Fast
(sub-second). No real `$HOME` side effects, no API credits.
Load-bearing — this is the kdevkit Test Gate default. `deploy.rs` carries
the structural coverage: a full install→status→uninstall round-trip in
a fake `$HOME`, `--force` semantics per state, and deployment
detection — the tests most sensitive to a symlink-layout regression —
and, for `Plugins`, reading each CLI's listing, the commands each
plugin state leads to, and reaping the links an older install left.
`whole.rs` checks each (harness, kind) against a temp HOME and stub CLIs
on a PATH it is handed, never the real ones, and `tests/conformance.rs`
runs it, and the binary for the exit code, against every case of the
conformance set (see "My harness").

`cargo test -p ghost-in-shell-tests --test claude_live -- --ignored` drives the real
Claude Code (`CLAUDE_BIN`, else `claude` on PATH) in a temp HOME with
`--plugin-dir` on the ghost's plugin staged by its own step around the
cargo-built binary, against a stub of the model API on `127.0.0.1` at a port the OS
picks, which records every request: the genome placed once at start, a
fitting prompt's rules and memory candidate, the candidates under their
framing line once, nothing new on a second prompt, the short form once
ten prompts on in a long session, no short form for 240 KB of Claude
Code's own bookkeeping entries a turn (a Stop hook appends them, as the
stub gets far fewer) and the short form for 240 KB of the agent's text,
a sub-agent's slice, the genome again once after `/compact`, the MCP tool
answering, the plugin loading with `extensions` in its manifest, and a
session that ends marked for sleep. Free
(no model, no network). Run it after any change to the adapter or the
plugin manifest, and after a Claude Code update.

`cargo test -p ghost-in-shell-tests --test claude_installed -- --ignored`
starts the real Claude Code (`CLAUDE_BIN`, else `claude` on PATH) on both
plugins as their installs place them, with no `--plugin-dir`: zombie's
package staged by `zombie::stage` and placed by `Plugins::install`, then a
session with no genome and no ghost hook or server; the ghost's staged by
`shell_claude::package` into generations outside the state dir, as nix
keeps them, and placed by the ghost's own step, then a session against the
same kind of stub (the MCP server connects, the genome placed once); off
and on, and off for one launch with `--settings`; a new generation and a
move back by the link alone, with nothing registered again. It builds
`ghost-claude` (dev profile) and is free.

`cargo test -p zombie --test strict -- --ignored` runs `claude plugin
validate --strict` on the `maid` plugin as zombie stages it. Free.

`MAID_PAID=1 CLAUDE_BIN=$(command -v claude) cargo test -p ghost-in-shell-tests --test claude_paid <test> -- --ignored --test-threads 1`,
in the dev shell, runs Claude Code with a real model (`MAID_PAID_RUNS=<n>`
sets the repeated tests' runs; `MAID_PAID_BYPASS=1` runs a session with
`--dangerously-skip-permissions`, as the person runs the ghost): one test at a time,
its model calls only as granted. `CLAUDE_BIN` is the user's `claude`
launcher, not the raw Claude Code binary: the launcher supplies the model
access, and the raw binary run alone fails to authenticate. It keeps the
shell's HOME and environment, so the model access is the shell's own and
no credential is handed to it; Claude's config dir, the ghost's state and
parts, and `XDG_CACHE_HOME` go to a temp world, and it refuses to start if
any of them would land under HOME. Its free tests (the HOME guard, the
reply checks, and that the comparison's habit reaches the prefix only as a
candidate) run in `just test`.

**After any Claude Code upgrade**, run both before trusting the ghost on
the new version, since where Claude takes its marketplace from (the path as
given, its files checked against the dir as resolved) is undocumented:

```
cargo test -p ghost-in-shell-tests --test claude_installed -- --ignored
cargo test -p ghost-in-shell-tests --test claude_live -- --ignored
```

`cargo test -p zombie --test plugins -- --ignored` drives the real
claude and codex CLIs in a temp HOME (install, update, a disabled
plugin, a codex marketplace whose dir is gone, uninstall), and the
bring-ins: install and a no-op reinstall, uninstall keeping a marketplace
another plugin uses, the user's own marketplace kept and not claimed, and
an unreachable source failing the run. Free (no model calls) but needs
both CLIs and network (it clones the vendor repo), so it is out of `just
test`; run it after any change to `Plugins` or `Vendors`.

`nix develop -c zombie/tests/browser-mcp` drives
`resources/browser/manage` for kiro in a temp HOME with stub `kiro-cli`
and Chrome (free, seconds): other servers and keys in kiro's global
config kept, reruns byte-identical, a same-named entry that is not
mAId's left alone, a config that is not JSON left alone, a linked
config kept a link with its mode through an atomic rename, a link
cycle refused, uninstall with no `kiro-cli`, the install record's
entries and whole-status reading them, the server's files named and
dropped with its entry, and kiro-cli never run. Run it after
any change to `manage`.

`nix develop -c ghost-in-shell/tests/rollback` drives both installs
against the real claude and codex CLIs in a temp HOME and temp profiles
(free, a few minutes). Zombie: rollback, an
install whose build fails keeping the generations it would drop,
rollback after rollback-then-install, an earlier generation the agents
cannot take, no earlier generation, the 30-day cleanup keeping the
previous install (also after an unchanged install), rollback past a
link mAId did not write, the install record install leaves (placed,
skipped, the vendor marketplace, gone after uninstall, with no old list
left), an install over an old `maid-harness.json` taking its entries as
mAId's own with nothing adopted anew, install and
uninstall with no claude or codex on PATH keeping the bring-ins mAId's
(a later uninstall still removes them), Claude's
plugin-dir and config-dir grants (there after install, gone after uninstall), and `just
zombie status --whole` finding what mAId placed, then a second package's record beside
it; the record holding this
checkout's revision (dirty or not) and no ghost fact, the memory's source
as pensieve at the flake's pin and its `serve` the profile's pensieve on
the store, the package holding nothing of the ghost and passing `claude
plugin validate --strict`, a spec-only commit building the same profile,
and, with no nix on PATH, an install into a profile dir and a rollback
that refuses, naming nix. The ghost, over it: from another revision it
says why and installs zombie from this checkout; again it reuses zombie,
whose generation and record stay; its record; its hooks and MCP server
naming its profile's binary and a start hook answering; the binary's
genome under `env -i HOME=…` with mAId's persona, the memory and the
adapter as `[personal, own]`; a skill put into Claude Code by hand joining
by its own declaration; the reflector and reflect in its plugin; off and
on; `ghost status`; a second generation from a clone with only the ghost
changed, and `ghost rollback` back to the first with zombie untouched; a
generation without its binary refused; the warning once zombie is rolled
back; `ghost uninstall` leaving zombie's record byte-identical; zombie
uninstalled under it, then the ghost alone installing zombie again. It sets a temp personal store, so the memory server is
registered on the temp HOME's claude.
It needs network for the vendor marketplace.
Run it after any change to the profile recipes or the install record.

**`just zombie verify-install` is the installable Macro test**
(`zombie/tests/verify-install`), run on the real install: install
from a clone that is then deleted, what each agent's own CLI lists, the
browser server under `env -i HOME=…`, a search for checkout paths, a
second clone's takeover and rollback, uninstall keeping user data, and a
reinstall from the checkout it ran from (a trap guarantees that, and
removes any placeholder user-data file it wrote). Free, under a minute;
`just zombie verify-install-paid` adds 9 model calls asking each agent for its
skills and for a marker line. It ends with no earlier install to roll
back to, since uninstall removes the profile.

One test deliberately breaks the fake-`$HOME` pattern:
`shipped_content_validates` points the validator at the **real**
`resources/`. Everything else here builds a synthetic tree, so
without it the suite can be green while the content on disk is
uninstallable — which is exactly what happened when two descriptions
carried an unquoted `: ` (see "Writing a skill"). It also fails a skill
that points the runtime at the repo ("Skill state"), or whose bring-in
declaration does not read or names a rules heading that is not there.
Beside it, `shipped_skills_declare_the_contract` and
`shipped_servers_and_overlays_declare_the_contract` hold every shipped
unit to the contract (turn, a job, rules of at most 30 lines, no file
tier, writing-style's two optional older-file keys, no default location
such as `~/.config` in any file a skill ships, the overlay's `requires`
equal to the vendor's `needs`). They read only, so they keep the no-side-effects
property.

**`just zombie::check-skills` / `…::smoke-skills` — AI-tool
functional tests, on opposite sides of install.** Drives
the real coding agents (claude, kiro, codex) against the `.smoke`
fixtures under `zombie/tests/skills/`. How a test is scored is a
property of the fixture (`harness::Assertion`), not of the kind:
**Reply** (a literal substring, a judged narrative, or both — checked
together) for a skill with no inspectable side effect, or **Behavioral**
(`--- setup ---` / `--- assert ---` shell blocks — the agent runs
against a seeded scratch workdir and the assert inspects what it did)
wherever an artefact exists. Every fixture runs against each requested
agent; the verb's `--agent` selector (a comma list on the verification
verbs) scopes to one or more, default all three, all required. Slow
(minutes) and costs API credits; gated behind a confirmation prompt in
the Justfile.

**Only `smoke` needs the skills installed** (it reads the installed
copy, so run `just zombie install` after an edit). The reach axis is the
install boundary: an explicit prompt carries the skill's own text
inline, so `check` needs no install at all — which is what makes a
content change provable *before* it is made live for every session on
the machine. An implicit prompt makes the agent find the skill unaided,
competing against every other installed skill for a capped, shared
description listing, so `smoke` requires `just zombie install` to have run
(it says so and stops, rather than failing every test obscurely), and
`smoke-skills`, `verify-skills` and `verify-skills-one` refuse a profile
that is not this checkout's build. A failure therefore
localises: pre-install means the content is wrong; post-install with
check passing means deployment or description-budget competition.

### The five kinds of skill test

A verification *style* (above) is how a test checks. A **kind** is what
question it answers. The two are orthogonal, and conflating them is how
the suite once drifted into a dozen fixtures that all answered the same
question. Kinds are two axes composed:

- **How the skill is reached.** *Explicit* — the prompt carries the
  skill's text inline, which isolates content: a failure means the skill
  is wrong, not that it failed to load, and nothing needs deploying.
  *Implicit* — the prompt states only the task, so the agent must
  recognise it and load the right skill unaided from what is installed.
  Discovery borrows a fixture's enact task, so it runs in that fixture's
  seeded dir, read-only, where the files the task names exist.
- **What is verified.** The skill *plays back* the contract it was
  designed for (recites its rules), or *enacts* it (does the thing).

| Kind | Reach | Verifies | Question it answers |
|---|---|---|---|
| `activation` | explicit | announces | Is the skill reachable and parseable, and does it load when named? |
| `discovery` | implicit | announces | Does the skill's own `description:` trigger from a bare task? |
| `playback` | explicit | recites | Does it state its own rules correctly? |
| `enact` | explicit | performs | Loaded, does the agent actually do the thing? |
| `integration` | implicit | performs | End to end — does it fire *and* do the thing? |

`playback` + implicit is deliberately empty: reciting rules is not a
task a user phrases implicitly, so the cell has no natural test.

**`activation` and `discovery` depend on a self-announce contract.** A
skill that declares `You begin every response … with the literal line
[<skill>] applies` (today: `browser`, `notes`, `writing-style`,
`kreviewkit`, `kyodakit`) can be
checked at the reply level, because the marker is text the agent can
only know from the file. The announce line is there for the reader, not
for ceremony — it attributes a reply to a written contract rather than
to the model's own judgement, which is what lets you calibrate trust,
tell "the rules are wrong" apart from "the skill never fired", and
notice a broken install instead of silently getting plausible
non-skill output. A **workflow** skill earns that differently:
`kdevkit`'s evidence is the artefacts it leaves (phase-prefixed
commits, a feature spec, gate-shaped PR bodies), so a per-turn stamp
across a long session would be noise. The runner therefore reads the
contract from the skill itself rather than assuming it; a
skill without one skips activation/discovery and is proven to fire by
its `enact` / `integration` artefacts instead. The contract is read from
the **checkout** copy, which is the same file the deployed symlink
resolves to, so both stages agree on whether a marker is promised.

The pair is diagnostic. When a skill's explicit test passes and its
implicit counterpart fails, the fault is triggering, not content — no
bisection needed. `activation` and `discovery` are **generated** by the
runner from a fixture's `skill:` field, so no fixture authors them. No
prompt carries a path at all now: an explicit prompt carries the skill's
text, and the deployed roots stay derived from `REGISTRY` for the
install verbs alone — hand-copying them into prompts is what let them
drift out of sync per fixture.

**What a new skill is expected to carry.** At minimum one `enact`
section per load-bearing behavior — which also produces its
`integration` run — plus one `playback` section per guardrail or
absence path that produces no artefact (a refusal, a stop-with-error, a
safety posture). `activation` and `discovery` come free. Prefer the
behavioral form for `enact` wherever the skill's correct action leaves
an inspectable change; fall back to a judge narrative only when the
output is irreducibly prose.

**A skill's own loading is a load-bearing behavior too.** Where a skill
defers content to modules (see Architecture), "reads the right module
at the right moment" is a behavior that fails *silently* — the agent
proceeds from memory and the output looks plausible. It therefore earns
a fixture like any other: a `playback` that the right module is named
per stage, and a behavioral `enact` that drives a stage transition and
asserts the next stage's discipline shows up in the artefacts
(`kdevkit-module-load`, `kdevkit-phase-boundary`,
`kdevkit-handoff-resume`, `kdevkit-consolidate`, `kdevkit-closure`,
`kdevkit-code-review-panel`, `kdevkit-judgement-load`). A wrong trigger is
invisible to the deterministic gates, so this layer is the only one
that can catch it.

The same applies to **state carried across a boundary**: a stale or
missing handoff record fails silently too, and the agent proceeds
plausibly from the wrong starting point. Assert on the artefact the
boundary should have left, and pair every negative check with a
positive one — "the block no longer says planning" passes if the
block was deleted, which is not the behaviour wanted.

The record's **append-only** half needs its own trap check. A
count-based assertion ("there are crossings") passes when the list
was *replaced* rather than appended to, which destroys the history
the list exists for. Seed a crossing and assert it survives — the
positive check for an append-only structure is that the *earlier*
entry is still there, not that some entry is.

### Writing a skill

A skill has to survive two things. Design for both.

**It has to be found.** An agent sees only `name` + `description`
before deciding whether a skill applies — never the body — and that
listing is capped and shared across every installed skill. Over
budget, descriptions get shortened. So the description carries the
triggers, in the words a user would actually type, in a line or two;
the announce line is named there too. A "when to use this" section in
the body cannot fire a skill, because only an already-fired skill
reads the body.

**It also has to parse.** Frontmatter is YAML, so a `: ` anywhere
inside a `description:` value reads as a nested mapping and the whole
skill fails validation — `just zombie install` then refuses to deploy *any*
skill, not just the broken one. Descriptions naturally attract it
(`specs/: plan or start`, `briefing tool: read-only`). **Single-quote
the value** whenever it contains a colon; the values already use `"`
freely, so `'…'` avoids escaping. `shipped_content_validates` in
zombie is the test that catches this — every other validator test
builds a synthetic `TempDir` tree, so before it existed the suite could
be green while the real content was uninstallable.

**It has to hold.** Loading a skill buys the start of adherence, not
all of it. On a long prompt, with a large skill, the rule that slips
is the one about order — do X before Y. So the rules that must not
break go at the top, ranked, saying what they outrank ("rule 0; beats
anything else about how the reply starts"), and each imperative sits
where the agent acts on it rather than sections earlier. Precedence is
what holds; rewording is not.

**It has to outlast its agents.** Write each instruction as *what*
must be done, in terms true for any coding agent. Then, where it
helps, say *how* for each current agent, labelled by agent, using its
CLI or tools as they are today (checked, with the version where it
matters). A new agent, or an upgrade, then changes only the "how"
lines, and the rule an agent must keep never names one host's tool as
the rule itself.

Both failure modes are silent — the skill does the work and omits the
contract, or never loads and the agent improvises a plausible answer.
That is why `discovery` and `integration` exist as test kinds, and why
they assert an artefact or a self-emergent marker rather than trusting
the reply.

Two habits the suite depends on: trigger and marker behavior is
probabilistic, so sample 3–5 runs and record the ratio rather than
trusting one pass; and when a test fails, check the answer against
`SKILL.md` before concluding the agent misbehaved — a fixture that
contradicts the skill it tests fails honest work.

A fixture therefore carries only what is specific to it — never a path,
never a load-the-skill preamble:

```
skill: <skill-name>          which skill is under test (required)
tools: claude,kiro,codex     agents to run (default claude)
--- playback ---             optional; explicit recitation test
task: <the question>
expect: <narrative the judge scores against>
--- enact ---                optional; drives enact + integration
task: <the imperative task, phrased as a user would>
expect: <narrative>          for prose skills with no artefact
--- setup --- / --- assert --- optional; seed and inspect a workdir
```

`--dry-run` on either stage constructs every prompt and checks it
structurally **without calling an agent** — explicit prompts must carry
the skill's own text, implicit prompts must leak no skill name, path, or
marker, and a malformed fixture fails without stopping the run before any
credits are spent. Run it before any paid run. `--kind <list>` scopes a run to one
kind (`just zombie::verify-skills-kind <kind>`).

**Prefer behavioral where an artefact exists.** When a skill's
correct behavior produces an inspectable change (a file written, a
commit made), the fixture should be behavioral (setup/assert) and
run tri-tool — a recitation probe only proves the agent *says* the
right thing. Reserve substring/semantic for genuinely non-artefact
behavior: error or absence paths (a refused action, a
stop-with-error) where a compliant agent writes nothing. A
behavioral assert must fail a no-op agent (pair a presence check
with the absence check) or it proves nothing.

**Discount what you know; don't threshold what you don't.** When an
assert has to decide whether the agent produced *prose* — a why, a
summary, an explanation — a length threshold is the wrong tool in both
directions, and tuning it converges on nothing. Measured: two lines
rejected a compliant one-line answer; fifteen words rejected an
eight-word one; four words was satisfied by a coding agent's own
attribution footer, which is five. Filter the boilerplate you can
*name* — blank lines, git trailers, attribution and URL lines, all
line-initial by convention — and then require that something survives.
That check has no threshold to be wrong about.

**Two checks needing the same set share one definition.** Two asserts
both wanted "list markers an agent might write in front of a line" and
each carried its own enumeration; one commit edited both lines and added
different markers to each, reopening a hole the earlier fix had closed.
Where two checks depend on the same notion, define it once in the
fixture (a shell function is enough) — an enumeration duplicated is an
enumeration that will drift, and it drifts in the commit that edits it.

**A fixture proving itself is not the same as two fixtures being
comparable.** The vacuity check above — a behavioral assert must fail a
no-op agent — is per-fixture, and it cannot tell you that two fixtures
demand the same work. A/Bing two designs against each other needs both
arms audited for equal demand: one arm requiring a commit while the other
was satisfiable by uncommitted edits produced a clean-looking result that
measured the difference in demand, not the difference in design.

**A skill's pre-install stage carries only `SKILL.md`.** Prose added to a
module is invisible there no matter how well written, so a fixture testing
module content must run post-install. A module-prose fix that "fails" at
the pre-install stage is telling you about the stage, not the fix.

**Adding a second mechanism to a skill means auditing every place the
first one is *instructed*, not just where it is *described*.** Describing
a new way to do something while other files still instruct the old way
unconditionally produces two rules an agent cannot both obey — and a
compliant agent then does both, which reads as drift. The description is
the tempting place to look and the wrong one.

kdevkit's Test Gate uses `just test` by default. SKILL.md
prose revisions add `just zombie::check-skills` (judge mode)
as their A/B evidence — the pre-install stage is the one that
isolates content, so it is the honest A/B. kdevkit's close-out can run
`just zombie status` after an install to confirm the profile generation and
that every link resolves.

### Functional tests are user-driven

Agentic runs (an AI assistant working through this project)
**must** stop at `just test`. The `check-skills` / `smoke-skills` /
`verify-skills` verbs cost API credits and take minutes; whether to spend that budget
on a given change is a human call. The agent prepares the
fixture, names the exact command, and hands off — it does
not run it. The Justfile's `[confirm]` gate on each of those verbs
provides a second line of defense. `verify-skills-dry` is free and
un-gated — it constructs and structurally checks every prompt without
calling an agent, so an agentic run may use it.

Commands the user runs by hand:

- Pre-install only (no deploy needed): `just zombie::check-skills`
- Post-install only: `just zombie::smoke-skills`
- Both stages: `just zombie::verify-skills`
- A single fixture, both stages: `just zombie::verify-skills-one <name>`
  (e.g. `just zombie::verify-skills-one notes-git-commit`).

The fixture file's basename (without `.smoke`) is the
`<name>`.

**Prefer the isolated verb for any paid run.** `just
zombie::verify-skills-isolated <check|smoke|verify> [name] [flags]`
runs the same tests from a throwaway clone of the committed branch: it
builds the clone into a throwaway profile, points every agent's skill
links at it, runs, puts the links back on whichever profile owned them,
and exits 3 if a test changed
the clone or this checkout (4 if the links could not be put back). It
needs an existing `just zombie install`, the profile it restores the links to. Tests have escaped their scratch dir into
the real checkout before (see
`specs/backlog/test-runner-workdir-containment.md`); in the clone,
that damage is contained and reported. Commit first: uncommitted edits
are not in the clone.

Flags any check/smoke/verify run takes:

- `--repeat N` — each test N times, with a `TALLY <test>: k/N` line.
  Agent runs are noisy; use 3 before trusting a difference.
- `--control` — beside each enact test, the same task and check
  without the skill ("do not load or follow any skill"). The gap is
  what the skill adds. Meaningful at the check stage.
- `--drift` — the skill, then ~4,000 words of unrelated conversation,
  then the task: rules read early and acted on later.
- `--stressed` — the same conversation before the skill (retention
  when the skill is still the latest thing read).

### Testing the developer-judgement slot

kdevkit reads a senior-developer judge at session start and with every
phase module, and tells every dispatched agent to load it. The judge is
`kyodakit` unless `project.md` sets `judgement:`. Three things are tested,
each at three levels:

| | A. kdevkit still works | B. the slot works, for any judge | C. kyodakit is a good judge |
|---|---|---|---|
| Unit — `just test` | existing zombie tests | `shipped_judgement_role_contract`: kdevkit names `kyodakit` as the default and `judgement:` as the override; the default ships; `judgement:` is documented | — |
| Integration — `check` | every `kdevkit-*` fixture | `kdevkit-judgement-slot` (a stub judge via `judgement: path:`, leaving `JUDGED.md`), `kdevkit-judgement-load`, `kdevkit-judgement-live` (the default judge), `kdevkit-judgement-named` (judge set in `project.md`) | `kyodakit*` fixtures, with `--control` for the gap |
| Production smoke — `smoke` | the same, skills found unaided | the same | the same |

The full replay, cheapest first:

```
just test                                   # unit, free
just zombie::verify-skills-dry           # every prompt, free
just zombie::verify-skills-isolated verify 'kdevkit-*'           # A
just zombie::verify-skills-isolated verify 'kdevkit-judgement-*' --repeat 3   # B
just zombie::verify-skills-isolated check 'kyodakit*' --repeat 3 --control   # C
just zombie::verify-skills-isolated check 'kdevkit-judgement-*' --drift      # B under drift
just zombie::verify-skills-isolated check 'kyodakit*' --drift                # C under drift
```

**Trimming kyodakit.** Keep the judge minimal so it holds in long
sessions. Trim with kdevkit's "Tuning what an agent uses" loop, scored by
`zombie/tests/kyodakit-trim-score` (~20 paid runs): the feedback test on
claude and codex (the one test kyodakit clearly changes) and the all-rules
recital on every agent, 3 repeats each and once under `--drift`. Cuts
change wording only and never remove a rule, since a rule no test can
fail would otherwise be "trimmed" away at no cost to the score. A shorter
file at an equal score is kept. Run the full judgement replay above once on
the final version.

A fixture selector ending in `*` matches by prefix (`'kdevkit-*'`
is every kdevkit fixture); without it, it names one fixture. Tuning kyodakit against these results follows
kdevkit's "Tuning what an agent uses" (`phases/dev.md`): one change per
run, fixtures fixed, keep only what raises the tally.

Quality gate: `just fmt-check` + `just lint` + `just check`
(or the bundled `just ci`). Run after any implementation
slice.

## Deployment

<!-- How code reaches users. Build, release, install, symlink,
     container, whatever applies. If the project isn't deployed
     in a traditional sense, describe how it's consumed. -->

Not a service — consumed locally.
`just zombie install` validates content, builds the mAId profile, installs
the claude/codex plugin and links kiro and agy at it, registers the
vendor marketplaces it brings in (Architecture, "Bring-ins"), points
`personal-memory` on the personal store and turns Claude's own automatic
memory off (Architecture, "Memory"), lets Claude read mAId's skill files and read and write each skill's state
dir (Architecture, "Skill reads", "Skill state"), and writes mAId's install record (see Architecture, "My harness");
`just zombie uninstall` reverses it, removing the record, and removes the profile;
`just zombie status` reports the generation, each plugin and
each link, and `just zombie status --whole` checks every install record against
each agent; `just zombie rollback` returns every agent to the previous install
(no selector: the profile is shared; it needs nix). On Claude Code, `just
ghost install` adds the ghost over that, with its own profile, plugin and
record (Architecture, "The ghost's install"): `just ghost
on|off|status|rollback|uninstall` beside it, and zombie left whole by every
one of them. `just zombie::verify-skills` drives the
real AI tools against the installed content. Each takes an
optional coding-agent selector (`claude|kiro|codex`; omit for all
three). App workspace members (`kaimux/`) build via
`just kaimux::build` (a one-liner over `cargo build -p kaimux
--release` + copy into `dist/`).

The browser-control MCP is registered by `just zombie install` too
(env-gated): `just zombie::install-browser-mcp [agent]`, which
it calls, registers the server globally with each harness (kiro in
its global MCP config) and prints the
one-time manual step (enable Chrome remote debugging via
`chrome://inspect`). It graceful-skips where a prereq is missing
(no GUI Chrome, no harness CLI) — never a
half-register. `uninstall-browser-mcp` removes the registration
but preserves the user-owned allowlist (it's user data). Skills
and the installable stay separate verbs (skills always safe;
the installable env-gated) but share the uniform
`<action>-<resource-kind>` naming and coding-agent selector, so
the experience is symmetric across resource kinds.

### Hard constraints

- **Never write into mAId's links under `~/.kiro/skills/`, any registry
  destination, or the plugin's copies under claude's and codex's
  plugin dirs directly.** They are symlinks into the mAId profile (a
  read-only nix store path) or the agent's own cache. Edit the source
  under `resources/` and `just zombie install` (or, for the ghost's own skill and
  agent, `ghost-in-shell/shell/claude/plugin/` and `just ghost install`). (This
  guardrail is mAId-project context — it protects mAId's own deploy
  invariant — which is why it lives here, not in a globally-installed
  preamble.)
- **Registry is the single source of truth** for deployment.
  Adding a new managed path = a registry change + CR, never an
  ad-hoc edit.
- **No global state mutation** on install beyond what mAId
  owns: the mAId profile, its marketplace dir, the registry's links,
  the `maid@maid` plugin and `maid` marketplace registrations, the
  bring-in marketplaces and plugins it added, the MCP registrations, its
  elements of Claude's settings (`env.CLAUDE_CODE_DISABLE_AUTO_MEMORY`, its
  `additionalDirectories` element, its `Edit` rules on skill state dirs in
  `permissions.allow`), and its own install record; the ghost's install
  adds only its own profile, the `ghost@ghost-in-shell` plugin and
  `ghost-in-shell` marketplace, and its record. Never the user's default
  nix profile (a home-manager may own it). The rust toolchain and `just` come
  from the dev shell; `zombie` and `ghost-claude` are invoked through `cargo
  run` (wrapped by Just) from the checkout — no shim
  under `~/.local/bin`, no `cargo install` anywhere in the
  install path.
- **Installed means checkout-free.** Nothing installed may name a
  checkout path, and no runtime fetch (no `npx …@latest`): a
  runtime is a pinned closure in the profile.
- **No changes to the user's env-workplace** from this
  repo. mAId stays a pure-content workspace; bootstrap
  drivers belong on the env side.
- **Public repo — no internal references in any
  artefact.** Skills, specs, commit messages, PR
  descriptions, and project docs must not name internal
  products, teams, tickets, code reviews, repos, or
  stores. Use generic placeholders or hobbyist-flavoured
  examples. When asked to capture work that mentions
  internal names, route it to a corporate spec tree
  rather than letting names land here. The `kdevkit`
  skill encodes this rule for every project; this bullet
  declares mAId as a public repo so the rule fires.

## For any persona part

What a repo that delivers a persona does to join the ghost. It needs
nothing from the repo that ships the core but this list, and its units
still work as plain standard units where the core is absent. Each shape
named here is defined under Architecture, "My harness".

1. **Declare the contract on every unit it ships,** in that standard's
   slot under the namespace `ghost-in-shell`: a skill's frontmatter `metadata`
   (flat keys, `ghost-in-shell.contract: "1"`, `ghost-in-shell.scope`, ...), a
   plugin manifest's `extensions["ghost-in-shell"]`, an MCP server's
   `server.json` `_meta["ghost-in-shell"]`, with the standard's own fields too
   (a `server.json` has `name`, `description` and `version`). Key and value
   shapes per slot: Architecture, "The bring-in contract". `contract`
   (`1`), `scope` (`session` or `turn`) and `job` are required. Name where
   a change to it is proposed: `repository` in the slot, or, for what a
   plugin ships, the plugin manifest's standard `repository` field (its
   skills, server declarations and overlays take it); that repository
   names the part. Add what applies: `signals`, `rules`
   (`<file>#<heading slug>`, relative to the manifest's dir, at most 30
   lines), `package`, `config` (every key it needs, secrets marked, every
   state location included, each with `bind` where its value comes from),
   `state`, `requires`, and on a turn bring-in that knows where the work
   keeps its record, `record`. A bring-in may instead keep what it learns
   in the persona's memory: it declares no `state`, says so in its `job`,
   and saves each memory through the memory's own tools with
   `metadata.bring-in: <its name>`.
2. **Give its persona exactly one memory,** a session bring-in that
   declares `persona` (the persona's name), names its memory package in
   `package`, and binds `store` (the persona's own store, a git checkout the
   person owns; a private one for anything that names work), `index`
   (optional, `<dir>/<file>` relative to `store`, for candidates) and `serve` (the command that serves
   the store over MCP stdio, `bind: command`), with `state`
   `{"permanent": "store"}`. Its `server.json` ships in
   the part's plugin at `servers/<registered name>/server.json`. Register
   the server with each shell yourself (on Claude Code, `claude mcp add -s
   user <name> -- <command>`). A persona with two memories, or none, gets
   no habit written. On Claude Code, turn Claude's own automatic memory off
   while the server is registered (Architecture, "Claude's own automatic
   memory is turned off").
3. **Declare what it borrows by overlay,** a manifest in the unit's own
   standard holding only `name`, `description` and the `ghost-in-shell` slot,
   shipped in its plugin at `overlays/<name>/`, and never change the unit.
   A unit with no declaration of its own is borrowed: reported only, a
   note for its lender, never written.
4. **Install however it likes.** Its installer needs nothing of the ghost:
   the ghost finds what the shell has installed and enabled (Architecture,
   "What the ghost reads"). Its own record of what it placed is its
   business; mAId's zombie installer keeps one (Architecture, "The install
   record"), and a package that wrote an old part list moves to it by
   writing `<package>.json` in the install-record folder, renaming `part`
   and `harnesses` to `package` and `agents`, adding `source`, `installed`,
   `root`, `at` and `values`, and removing the old file. Follow the five
   part rules.
5. **Report ready, not just registered.** Status checks each bring-in by
   reader rule 15; the genome's environment line says the same in every
   session.
6. **Leave the core's carriers alone.** The core owns the shell's start,
   sub-agent start, turn and end hooks and the on-demand server that
   serves the genome and expression; on Claude Code there is no
   always-loaded rules file. A part adds bring-ins, never a second copy of
   those.
7. **Keep its own copy** of this list, the bring-in contract and the
   reader rules in its own docs, kept in step by the person, and name no
   other part.
8. **Install from one canonical clone.** An install record is keyed by
   the package's name, so a second checkout installing replaces the first.

## Agent Development

<!-- Skill-scoped preferences. Each subsection is a skill name. -->

### kdevkit

- `code_review:`
  - `lenses:` — the shipped panel (`correctness`, `security`,
    `comment-hygiene`), dispatched as the host coding agent's
    native review with the three-perspective prompt (no
    project-specific reviewer skill). Opted in here as this
    repo's own dogfood of the panel this project builds —
    revisit if it proves noisier than the single-lens shape it
    replaces.
  - `fail_on: high` (default) — no per-project override needed
    yet.
- `review_brief:`
  - `enabled: true` — dev-loop completion generates a review
    briefing and uses it as the PR body. Complements
    `code_review:` rather than replacing it: that gate scores the
    diff against the project blind to the spec; the briefing is
    generated with the spec in hand.
  - `generator:` omitted — resolve the single installed tool
    advertising the review-briefing role. kdevkit dispatches the
    *role*, never a named product; this repo happens to ship one
    (`resources/skills/kreviewkit/`), and dogfoods it.
    What the briefing contains and how the generator runs are
    that generator's contract, not kdevkit's.
