# Configuration

[← README](../README.md)

This page covers all three features: knowledge and learning, messaging, and scheduling. It says how to install
Borg, which repos it may use, where it keeps its files, and which settings you can change. Every setting is optional.

- [Install](#install) · [Upgrade and uninstall](#upgrade-and-uninstall) · [What `borg install` writes](#what-borg-install-writes)
- [Features on and off](#features-on-and-off) · [Collectives](#collectives) · [Who hears a lesson](#who-hears-a-lesson)
- [Storage](#storage) · [System map](#system-map) · [Vectors](#vectors)
- [Import what you already have](#import-what-you-already-have) · [Decision → fix links](#decision--fix-links) ·
  [Review → fix findings](#review--fix-findings)
- [Environment variables](#environment-variables) · [Model runner](#model-runner)

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/debe/borg_ai/main/scripts/install.sh | sh
```

This puts prebuilt `borg`, `borg-mesh` and `borg-web`, checked by sha256, into `~/.local/bin` and runs
`borg setup`. Release binaries exist for Linux with glibc (x86_64, arm64) and macOS on Apple silicon.
[install.sh](../scripts/install.sh) takes options after `sh -s --`:

```sh
curl -fsSL https://raw.githubusercontent.com/debe/borg_ai/main/scripts/install.sh | sh -s -- --version v0.16.0 --dir ~/bin --no-setup
```

**With cargo.** Elsewhere, such as on Alpine, build it yourself; on an Intel Mac this may work. You need Rust 1.91
or newer from [rustup](https://rustup.rs). The package is `borg-ai`, the binary `borg`:

```sh
cargo install borg-ai --locked      # the CLI and hook binary, vectors included
cargo install borg-mesh --locked    # only for a team: sync, messages and borg top across machines
cargo install borg-web --locked     # only for borg web

git clone https://github.com/debe/borg_ai borg && cd borg
cargo install --path crates/borg --locked    # and crates/borg-mesh, crates/borg-web
```

They go to `~/.cargo/bin`. `--no-default-features` builds `borg` without vectors. On macOS the vectors build needs
the Xcode command line tools; if `esaxx-rs` cannot find the C++ headers, set
`CXXFLAGS="-isystem $(xcrun --show-sdk-path)/usr/include/c++/v1"`. The hooks call `borg` by absolute path, so keep it
where you installed it.

**Harness versions**

| Harness | Tested with | Needs |
|---|---|---|
| Claude Code | | 2.1.152 or newer to fold the agent's answers to lessons on screen |
| opencode | 1.18.32, 1.19.0, 2.0.23, 2.0.29, 2.5.1 | 2.4.0 or newer for the same fold |
| omp | 18.8.5, 18.10.4, 18.15.0, 19.7.0 | 18.4.4 or newer for context on a tool call |
| Codex CLI | 0.153.2 | `/hooks` once, to trust Borg's hooks |
| Antigravity | `agy` 1.5.31; the App and the IDE share its hooks | |

Learning and the checks also need a logged-in model CLI on `PATH`: `claude`, `omp` or `opencode`, or Codex once you
[name a model for it](#model-runner). Without one, Borg still records corrections and delivers lessons by word
matching, but learns nothing. Messaging and scheduling need no model.

### As a plugin

Claude Code, opencode, omp and Antigravity can install a small plugin that sets up Borg for you. The commands are in
the [README](../README.md#quick-start). Start it with `/borg:setup` in Claude Code, `/borg-setup` in opencode, and
by asking for "Set up Borg" in the other two.

The plugin holds only instructions: no hooks, no program, and nothing runs by itself. The agent shows the
[install command](#install), asks which folders, features and agents you want, and then runs `borg setup` with your
answers. That one run connects every agent you chose, so you need the plugin in only one of them. For a team, run
`borg setup` in a terminal yourself.

`borg update` keeps Borg current, with or without the plugin. Removing the plugin leaves Borg connected; `borg service
remove` and `borg uninstall all --apply` disconnect it. On opencode 1, add `"plugin": ["borg-opencode"]` to
`opencode.json`.

### borg setup

Setup asks its questions, shows everything it will change, and writes nothing until you confirm. A second run
changes nothing.

- **Harnesses:** which to connect; by default every one whose CLI is on `PATH`. Each gets its hooks or adapter and the
  `borg` skill ([what is written](#what-borg-install-writes)).
- **Collectives:** a private one, a team or company one (start it and become its admin, or join with a `BORG1...`
  ticket), or both. Then the repo directories of each, the repos no collective may see, and where every other repo
  goes (`off` is recommended). An existing `collectives.json` is only added to, with a backup.
- **Team:** if you start one, the relay: n0's public relays, `disabled` for LAN or VPN only, or your company's
  `iroh-relay`.
- **Vectors:** downloads the model (about 490 MB, once) and indexes stores that have lessons. A failed download asks
  for a mirror and never stops setup.
- **Import:** if you want, learns the 50 newest corrections from your past sessions. This makes model calls.
- **Services and check:** installs Borg's [services](#services) and ends with `borg doctor`.

Flags answer the questions for scripts:

```sh
borg setup --yes --private ~/src                              # no questions; saved choices or defaults for the rest
borg setup --team platform --paths ~/work --relay disabled    # start a team collective
borg setup --join BORG1... --paths ~/work                     # join one with a ticket
borg setup --no-vectors --harness claude,codex
```

All flags: [Commands](commands.md#setup). For a team, continue with [Team sync](team-sync.md).

### By hand

**Write [`collectives.json`](#collectives) first.** Without it, every repo joins one team collective named `default`,
which a mesh would share. Check a repo with `borg collective ~/work/some-repo`. Then:

```sh
borg install all              # dry run: prints the diff for every harness
borg install all --apply      # each changed file gets a backup
borg doctor                   # checks hooks, skill, config, model CLI, stores and vectors
borg vectors --fetch          # about 490 MB, once
borg vectors --rebuild        # only for a store that already has lessons
borg assimilate --apply --limit 50    # optional: learn from past sessions (model calls)
```

`all` also connects harnesses this machine does not have: it creates `~/.gemini/config/hooks.json`, for example. Name
one (`borg install claude --apply`) to connect only that.

## Upgrade and uninstall

```sh
borg update            # install the latest release, refresh harnesses and services, run borg doctor
borg update --check    # only ask: exit 0 current, 10 a newer release exists, 1 the check failed
borg service           # state of the services; also install, restart, remove
```

`borg update` installs the way Borg was installed: with `cargo install` when `borg` is in `~/.cargo/bin`
(`$CARGO_HOME/bin`), otherwise from the release tarball, checked by sha256. If it stops halfway, run it again. For a
build under `target/`, or a platform without release binaries, it prints the commands and changes nothing.

It then refreshes the harnesses that are connected now, never a new one, and the services. `borg listen` waiters and a
mesh daemon started by hand restart by themselves. A `borg web` started by hand keeps the old version: `borg update`
tells you whether to stop or restart it. Stores need no migration. If Borg moved or a timeout changed, Codex needs
`/hooks` again; `borg doctor` says so.

### Update notices

Once a day the prompt hook runs `borg update --check` in the background. When a newer release exists, your agent tells
you once per session and runs `borg update` only when you say yes. `borg status`, `borg doctor`, `borg top` and
`borg web` show it too. `BORG_UPDATE_CHECK=off` turns the check off.

### Mixed versions

A team member on an older Borg syncs what its protocol carries and misses the rest. `borg status` lists the members by
version, and `borg doctor` names a member nothing syncs with and which side has to upgrade. Your agent also tells you
when a member runs a newer release, or when nothing syncs because a member's protocol is newer. The first node that
syncs with a member on an older protocol tells the collective once, in a message (`BORG_ANNOUNCE=off` stops it).
Details: [Versions on the mesh](team-sync.md#how-a-sync-works).

### Services

Borg runs a mesh daemon for each team collective you are a member of, and `borg web`, as services of your user:

| System | Files |
|---|---|
| Linux (systemd) | `~/.config/systemd/user/borg-mesh-<collective>.service`, `borg-web.service` |
| macOS (launchd) | `~/Library/LaunchAgents/borg.mesh.<collective>.plist`, `borg.web.plist`; logs in `~/Library/Logs/borg/` |

- `borg setup`, `borg install <harness> --apply` and `borg update` write, start and refresh them.
- Borg rewrites these files, so your edits are lost. A unit of the same name that Borg did not write is replaced and
  kept as `<file>.bak`. Units of a collective that is gone are removed.
- `borg service remove` stops and removes them and keeps them off until `borg service install`.
- On Linux they stop when you log out unless you run `loginctl enable-linger`.
- Without a systemd user session (WSL, containers), or for a build under `target/`, Borg installs none and says why.
  Run `borg mesh serve` and `borg web` yourself.

### Uninstall

```sh
borg service remove                           # first: stop and remove the services
borg uninstall all --apply                    # remove what install added; keeps a backup
cargo uninstall borg-ai borg-mesh borg-web    # or delete the three from ~/.local/bin
```

An adapter or skill file you edited stays, and Borg names it. **Your data stays too.** To remove it, delete
`~/.local/share/borg` (lessons and messages), `~/.config/borg` (settings) and `~/.local/state/borg` (scheduling's
history and finished jobs; its queue in `/dev/shm/borg-<your user number>` goes with your last logout or a restart), and run `git update-ref -d refs/notes/borg` in each repo for the reasoning notes.

## What `borg install` writes

`borg install` edits your **user** harness config. It prints a diff until you pass `--apply` and backs up every file
it changes. Your other keys and hooks stay. A second run changes nothing. `--home DIR` installs into another home, for
testing.

If a file changed after you saw the plan, Borg plans that file again, so your edit stays, and says so. A file that
changes while Borg writes is refused with `changed since the plan`. A harness whose config or adapter could not be
written gets none of its other files.

| Harness | What is written | Where |
|---|---|---|
| Claude Code | One hook per event: `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `PostToolUseFailure`, `Stop` (90 s, and a second one that waits for messages), `SessionEnd`, `MessageDisplay` (only for 2.1.152 or newer) | `~/.claude/settings.json` or `$CLAUDE_CONFIG_DIR` |
| omp | The adapter `borg.ts` | `~/.omp/agent/extensions/` or `$PI_CODING_AGENT_DIR/extensions` |
| opencode | The adapter `borg.ts`, and the TUI plugin `borg-tui/tui.tsx` (only for 2.4.0 or newer) | `~/.config/opencode/plugins/`, `$OPENCODE_CONFIG_DIR/plugins` or `$XDG_CONFIG_HOME/opencode/plugins` |
| Codex CLI | One hook per event: `UserPromptSubmit` (30 s), `PreToolUse` (10 s), `PostToolUse` (30 s), `Stop` (90 s), `SessionEnd` (3 s), `Interrupt` (3 s) | `~/.codex/hooks.json` or `$CODEX_HOME/hooks.json` |
| Antigravity | The group `"borg"`: `SessionStart` (10 s), `PreInvocation` (30 s), `PreToolUse` (10 s), `PostToolUse` (30 s), `Stop` (90 s) | `~/.gemini/config/hooks.json`, shared by the App, `agy` and the IDE |

- **Claude Code and opencode:** when Borg cannot read the harness version, it leaves out `MessageDisplay` or the TUI
  plugin. On an opencode older than 2.4.0, remove a TUI plugin that you edited, or that an older Borg wrote, by hand;
  `borg doctor` names it.
- **omp:** two of the screen folds need omp's settings `extensionRenderers.assistantText` and
  `extensionRenderers.transcriptPresenters`. Both are off by default, and Borg never writes them. `borg doctor` says
  which are on.
- **Codex** runs the hooks only after you trust them: open codex and run `/hooks`. `borg doctor` lists untrusted ones.
- **Antigravity:** set `"enabled": false` on the group to switch Borg off there; updates keep it. Borg refuses to
  write if a group named `borg` holds a hook of yours.
- **The `borg` skill** teaches the agent to explain Borg, edit `collectives.json`, message other sessions and run
  these commands for you, showing you every dry run before `--apply`. It goes to `~/.claude/skills/borg`
  (`$CLAUDE_CONFIG_DIR/skills/borg`), `~/.omp/agent/skills/borg`, `~/.config/opencode/skills/borg`,
  `~/.codex/skills/borg` (`$CODEX_HOME/skills/borg`) and `~/.gemini/config/skills/borg`. A skill directory that is a
  symlink is yours and left alone. Uninstall keeps files you edited and the backups beside them.

`borg status` and `borg doctor` report a missing or stale skill. After an upgrade by hand, `borg install <harness> --apply`
brings the adapter and the skill up to date.

## Features on and off

Messaging, learning and scheduling are on by default. `--features` replaces the whole list, so name the ones you
want; `none` turns all three off:

```sh
borg evolution                                         # what is on, and the limits
borg evolution --features messaging,learning --apply   # without scheduling; a dry run without --apply
```

A choice you once saved stays as it is, also one from before 0.18, when scheduling was off by default. Add
scheduling to it with `borg evolution --features messaging,learning,scheduling --apply`.

The choice is kept in `~/.config/borg/evolution.json`, for this user and every collective. Reload running harnesses
afterwards. Limits for jobs, and what turning a feature off leaves in place: [Commands](commands.md#setup).

## Collectives

`~/.config/borg/collectives.json` (or `BORG_CONFIG`) says which collective each repo belongs to. Lessons and messages
stay within a collective.

```json
{
  "default": "off",
  "off": ["~/work/payroll-secrets", "~/personal/journal"],
  "collectives": [
    { "name": "platform-team", "paths": ["~/work"], "share": "team" },
    { "name": "private", "paths": ["~/personal"], "share": "local" }
  ],
  "engineers": [
    { "name": "alex", "emails": ["alex.doe@example.com", "alex@home.example"] }
  ]
}
```

The first rule that matches applies:

1. A path under `off` wins over everything: Borg's hooks do nothing there. A [queued job](commands.md#local-jobs) is
   still recorded, on this machine only.
2. The collective with the longest matching path.
3. `default`: `"off"` or a collective's name.

Paths match whole components: `~/work` does not match `~/work-old`.

| Key | Meaning |
|---|---|
| `share` | `"team"` (default) syncs with the members; `"local"` never leaves the machine |
| `engineers` | Optional, never synced. Merges one person's git emails and gives them the name you use in `borg tell <name>`, `borg status` and `borg top`. Without it, a person shows by their git `user.name`, else by email |

These keys are optional and set per collective:

| Key | Meaning |
|---|---|
| `relay` | How machines connect through NAT: [Relays](team-sync.md#how-peers-find-each-other) |
| `experts` | Local checkouts of dependencies to cite at the turn end: `[{"name": "flowlib", "repo": "~/src/flowlib", "match": ["flowlib"]}]`. `"drone": true` (off by default) also asks a read-only agent there when the index has nothing: at most 120 s, with no spending limit |
| `budget` | None by default. The lesson tokens this collective's checks may read per session, on average. The learned policy then keeps its replayed spend within it; `BORG_SELECT=fixed` ignores it. Without a budget, spend is measured and shown, not limited |
| `risk` | `0.1` by default, from 0 to 1. The share of the fixed rule's measured quality that the learned policy may risk while it learns. `0`: it deviates only where earlier gains cover the risk. `BORG_SELECT=fixed` ignores it |
| `mode`, `personal` | Accepted, without effect. `borg doctor` notes a `mode` that is still set |

A `budget` or `risk` with an invalid value counts as not set. Both are explained in
[Which lessons are asked](delivery.md#which-lessons-are-asked).

**An invalid config routes everything off**, and `borg doctor` reports it: bad JSON, two collectives sharing one
store, an engineer without a name or emails, a name or email listed twice, or `personal` naming a collective that is not
`local`.

```sh
borg collective ~/work/some-repo   # -> platform-team (Team, may sync: true) store ~/.local/share/borg/collectives/platform-team
borg collective ~/personal/notes   # -> private (Local, may sync: false) ...
```

## Who hears a lesson

Every lesson has a **reach**. The model picks it by asking whether a teammate working on the same code would get this
correction too.

| Reach | What it is | Who hears it |
|---|---|---|
| team | A concern about the code, its design or its verification | Everyone in the collective |
| repo | A convention of one repo, such as its branch or deploy workflow | Everyone in the collective, only in that repo |
| personal | How you like the agent to work: commit style, AI attribution, when to branch or push, tone | Only you, in the collective it was learned in. Never synced |

Imported team documents are always team lessons. Reach also decides which sessions make an unused lesson go dormant:
for a team lesson every session of the collective, a teammate's included; for a repo lesson only sessions started in
that repo ([Memory](learning.md#memory)).

**Collectives never mix on their own.** A personal lesson from a team collective reaches your sessions there, not your
other collectives. When one of your own team lessons turns out to be personal, it is withdrawn from the team, but
**older versions keep its text, here and on every teammate's machine**;
[`borg memory forget`](learning.md#forgetting) removes them. A lesson that involves another engineer, or that was
imported, is never withdrawn.

**Moving is explicit.** You say so, and the agent runs one of these:

```sh
borg move L42 --to oss                       # dry run: what the move would write
borg move L42 --to oss --apply               # move the lesson
borg move ~/src/lib --to oss --apply         # a repo that changed collectives: its waiting corrections follow
borg correct --collective oss "Keep the public API free of the platform's types"
```

- **`borg move <id>`** puts the lesson into the target and withdraws it from the source, which won't learn it again. A
  lesson that involves another engineer is copied instead. `--personal` makes it personal in the target; `--from`
  names the source when the current directory belongs elsewhere.
- **`borg move <repo-path>`** moves a repo's corrections that no lesson was learned from yet to the collective the repo
  belongs to now; any other target is refused. Until then Borg holds them and does not learn from them.
- **`borg correct --collective <name>`** records a correction of the current session in that collective. Another
  collective gets only your words: no task, proposal or email. Run it once for each collective the correction
  concerns, the session's own included, because it replaces what the hooks captured there.

`borg doctor` lists what may be in the wrong place, with the command for each. It never moves anything.

**Sort older lessons by reach.** Lessons learned by an early Borg have none:

```sh
borg reach                              # writes a plan; one model call per session lesson (~$0.02 each)
borg reach --apply --plan <store>/reach-plan.json
```

`--apply` makes the changes the model was sure about and turns the others into questions for `borg queen`. It never
touches a lesson that involves another engineer.

## Storage

Each collective keeps plain files in `~/.local/share/borg/collectives/<name>/` (`BORG_HOME` moves the root). Files
marked **synced** go to the members, for team collectives only.

| File | Holds |
|---|---|
| `lessons.jsonl` | The lessons. **Synced** |
| `personal.jsonl` | Your personal lessons of this collective |
| `episodes.jsonl` | The corrections, vetoes and regrets that become lessons |
| `outcomes.jsonl` | What followed each lesson asked (ignored, changed, corrected, vetoed, regretted, tested), and every graded check |
| `outcomes-team.jsonl` | The outcomes for the team: lesson ids, what followed, when, the asking probability; session and repo hashed. **Synced** |
| `stats.jsonl` | Usage per machine, engineer and day: counts, cost, lesson ids. **Synced.** Raw events stay in `stats/events.jsonl` |
| `constraints.jsonl` | Constraints ratified from a [`borg no`](commands.md#saying-no). **Synced** |
| `messages.jsonl` | [Messages](commands.md#messages), pauses, resumes, vetoes and their acknowledgements: at most a week, and 1 MiB per class and member. **Synced.** `messages/` records which session saw what |
| `reasoning.jsonl` | Redacted reasoning excerpts and [decision → fix links](#decision--fix-links). **Synced**; each excerpt goes to two members |
| `erased.jsonl` | One record per [`borg memory forget`](learning.md#forgetting): ids and hashes, no text. The team's record beside it is **synced** ([Across the mesh](learning.md#across-the-mesh)); this one is not. `erasing.json` marks an erase that stopped midway: `borg status` names the command that finishes it |
| `select-summary.json`, `beliefs.bin`, `beliefs-regrets.bin`, `outcomes.settle` | Caches, rebuilt when missing |
| `select-reverted` | Exists when Borg put the fixed selection rule back because the learned one measured worse. Delete it to let the learned policy learn again |
| `variants.jsonl`, `placed.jsonl` | Rewordings from `borg memory reword`; lessons you moved here |
| `queen/` | Open questions for you, and your answers |
| `presence/`, `listen/` | The running sessions, and those a message can wake |
| `vectors/`, `mesh/` | The vector index; the state of the sync |
| `state/` | Per-session scratch files. `BORG_STATE` moves them. Some commands you run by hand use `/tmp/borg` without it |
| `*.lock`, `.write.skipped` | Locks between Borg's own processes, and a count of writes given up during an erase |

**Erasing and locks.** `borg memory forget --apply` cleans scratch files outside the store only when `BORG_STATE`
names their directory in that command's own environment, `/tmp/borg` included. It refuses to run on a file system
without `flock(2)` locks. On NFS the lock holds across machines only while the server's lock manager runs.

Scheduling belongs to no collective, so it records jobs in repos that are `off` too. Its history, finished jobs, what recent runs used (`usage.json`), the turns of the full request (`turns.json`) and its locks are in
`~/.local/state/borg/schedule/`, for your user only and never synced ([what they hold](commands.md#linux-and-macos)). On Linux
its queue is in memory, in `/dev/shm`, and `queue.json` points to it. The turns in use are beside it, and `turns.json` here is
a copy ([where the queue is](commands.md#linux-and-macos)). What ended jobs leave for these files waits beside the queue until it
is written, usually for less than a second ([when it is written](commands.md#linux-and-macos)).

## System map

Some lessons belong to one system. Borg keeps them out of repos that belong to another. Without a map it matches the
collective's own scope names against repo names (scope `Zeus`, repo `zeus_core`). For aliases, and for repos whose
names don't show their system, write `~/.config/borg/systems.json` (or `BORG_SYSTEMS`) in the format of
[`crates/borg/data/systems.json`](../crates/borg/data/systems.json).

## Import what you already have

### Past sessions

Borg can learn from your past Claude Code, omp, opencode, Codex and Antigravity sessions: your corrections, and your
answers to the agent's questions.

```sh
borg assimilate                         # dry run: what it found and what learning would cost; no model calls
borg assimilate --apply --limit 50      # learn the newest 50 new ones (model calls)
borg assimilate --apply --since 2026-09-01
borg assimilate --session <id>          # one session only, to check what it gives
```

It makes one model call per episode found. Each episode goes to the collective of the directory it happened in, so
repos that are off contribute nothing. A second run adds nothing twice. Sub-agent sessions are skipped.
`BORG_ASSIMILATE_SKIP=word1,word2` drops every episode that mentions one of the words.

| Harness | Read from | Limits |
|---|---|---|
| Claude Code | `~/.claude/projects` (`$CLAUDE_CONFIG_DIR/projects`), or `--claude DIR` | |
| omp | `~/.omp/agent/sessions` (`$PI_CODING_AGENT_DIR/sessions`), or `--omp DIR` | |
| opencode | The `opencode` CLI, read-only, or `--opencode DIR` with files from `opencode export` or `opencode session export` | 2.x lists sessions by project: Borg asks for the directories of your Claude Code and omp sessions, your collectives' paths, and git repos up to two levels inside them. 2.x does not list sessions it migrated from 1.x: export those with a 1.x |
| Codex | `~/.codex/sessions` (`$CODEX_HOME/sessions`), or `--codex DIR` | Answers only: Codex records no rejected tool calls |
| Antigravity | `brain` in `~/.gemini/antigravity-cli`, `~/.gemini/antigravity`, `~/.gemini/antigravity-ide` and `$ANTIGRAVITY_APP_DATA_DIR`, or `--antigravity DIR` (one `brain` directory) | Only each workspace's last conversation can be placed; older ones count as off. A reply to a message that ends in a question counts as an answer; `ask_question` is not read ([notes](harnesses.md#antigravity-notes)) |

### Team documents

Turn a git checkout of written team knowledge into lessons:

```sh
borg assimilate --from-dir ~/work/handbook --plan /tmp/plan.json           # model calls; writes only the plan
borg assimilate --from-dir ~/work/handbook --apply --plan /tmp/plan.json   # applies that plan; no model calls
```

**This dry run calls the model**, once per chunk and 4 at a time. Review the plan before you apply it. Borg reads
tracked Markdown files that match `skills/*-knowledge/...`, `docs/*retrospectives/*.md`,
`docs/**/*coverage-audit*.md`, and decision markers in `docs/**/*.md`. Change these with `--knowledge`, `--retros`,
`--families` and `--decisions`. Lessons go to the collective of the directory unless you pass `--collective NAME` or
`--for PATH`. Open decisions go to [the queen](commands.md#answering-the-queen).

## Vectors

Vectors find lessons that share no rare word with the work: paraphrases, German work against English lessons, renamed
identifiers. Only the turn-end check uses them. They are **on by default** once the model is there; without it, Borg
matches words only. `borg setup` fetches the model unless you pass `--no-vectors`. By hand:

```sh
borg vectors --fetch      # downloads the model once (about 490 MB, pinned revision, sha256 checked)
borg vectors --rebuild    # indexes this directory's store (--store FILE: any store)
borg vectors              # model and index status
```

The model is Model2Vec potion-multilingual-128M. The index updates itself. `--rebuild` is only for a store that had
lessons before the model arrived, or whose index another model built. `borg doctor` warns when either is missing. No
hook downloads the model.

**Behind a proxy or offline.** `--fetch` uses `curl`, which honours `HTTPS_PROXY` and `CURL_CA_BUNDLE`.
`BORG_VECTOR_URL` names a mirror, `file://` included, that serves `config.json`, `tokenizer.json` and
`model.safetensors`. Each must match its pinned sha256.

## Decision → fix links

Some choices look fine and break weeks later. When a session ends, Borg checks in the background which earlier
decisions its commits fixed, and links the two in their git notes and in `borg why`. By default it **only records the
links and learns nothing from them**. How often a link is right on real history is not measured.

| `BORG_REGRESS` | Effect |
|---|---|
| `links` (default) | Record the links |
| `learn` | Also turn each *fix* link into a lesson, with one model call, and lower the rank of the lessons that were asked before the decision (`BORG_REGRET_CREDIT=off` stops the second part; [Outcomes](learning.md#outcomes-and-the-usefulness-belief)) |
| `off` | No links |

**What links.** Borg blames the lines a commit removed or changed. The commit they came from is linked when it has a
Borg note or a reasoning record, comes from another session, is an ancestor, and is at least `BORG_REGRESS_MIN_AGE`
older (2 days). Merges, root commits, pure additions, formatting, moved lines, binary, lock and generated files, and
commits over 40 files or 2,000 changed lines don't count. A session gets at most 5 links, fixes first.

**Fix or revisited.** A link is a *fix* when the commit reverts the decision, when its subject reads like a fix
(`fix: ...`, `resolves #12`, `ABC-12`), or when tests went from red to green in the session **and** your prompts named a
bug, crash, regression or failing test. Any other link is *revisited*: shown, never learned from.

| Repo | Both git notes | Link record on the mesh | Lesson with `learn` |
|---|---|---|---|
| team collective | yes | yes | yes |
| private collective | yes | no | yes, stays on the machine |
| off | no | no | no |

Notes are redacted before they are written and again when `borg why` shows them. Before you switch to `learn`, check
your own history and a few real sessions:

```sh
borg regress --replay HEAD~200..HEAD --explain
borg regress --session ID --explain
```

A replay has no test runs and no prompts. A live run therefore makes fix links that a replay never shows, and those
are the ones most likely to be wrong. Method and results on a scripted repo: [reports/regress.md](../reports/regress.md).

**Rebases** give commits new ids and leave their notes behind. Run this once per repo, or a rebased decision can no
longer be linked:

```sh
git config notes.rewriteRef refs/notes/borg
```

Each git call stops after `BORG_REGRESS_TIMEOUT_S` (10 s) and the whole run after 60 s of git. A timeout, a shallow
clone or an unreadable diff means fewer links, never a failed hook.

## Review → fix findings

Most bugs are found inside a session: one agent builds, a reviewer finds a problem, a fix step fixes it, all before a
commit. Borg reads these findings from the sub-agents your harness ran and learns from them. This is **on by
default** and costs one model call per finding learned, with the redacted finding and, where there is one, the
builder's task and account. `BORG_REVIEW_FIX=off` turns it off.

```sh
borg review-fix                       # your findings and how many were fixed; no model calls
borg review-fix --since 2026-09-01 --json
borg review-fix --apply               # record past findings
```

It is on although it did not pass the test set for it: the measured gain is not significant
([Evidence and limits](evidence.md)).

**What counts.** A reviewer's output must hold a `findings` or `issues` array, as structured output or as JSON in its
text. Tell reviewers to answer in JSON in opencode, in Codex, and as Claude Code Agent-tool sub-agents: these have no
structured output.

- A **finding** has a `severity` (or a `priority`: 0 to 3, or `P0` to `P3`) and a text (`title`, `claim`, `problem`,
  `description`, `issue` or `body`). Its file is `file`, `path`, `file_path`, `fileLines` or `where`.
- It is **fixed** when a later step of the same run, whose label, phase or type says fix or repair, names its file.
- Borg learns only from findings that were fixed and that no verifier rejected (a `real` flag or a `verdict`).

`borg review-fix` also shows how often the file rule matches by chance. A learned finding also lowers the rank of the
lessons asked in the session before it (`BORG_REGRET_CREDIT=off` turns that off).

| Harness | What is read | Where |
|---|---|---|
| Claude Code | Workflow runs and Agent-tool sub-agents | `~/.claude/projects/` (`$CLAUDE_CONFIG_DIR/projects`) |
| omp | A session's task agents | `~/.omp/agent/sessions/` (`$PI_CODING_AGENT_DIR/sessions`) |
| opencode | A session's subagents, through the `opencode` CLI, read-only | Needs `~/.local/share/opencode` (`$XDG_DATA_HOME/opencode`). `borg review-fix` over all sessions: 1.x only; at session end: 1.x and 2.x |
| Codex | A session's spawned agents. Not yet checked against a real one | `~/.codex/sessions/` (`$CODEX_HOME/sessions`) |
| Antigravity | Nothing yet | |

`--home DIR` reads under another home; the variables above still win.

## Environment variables

All are optional.

### Paths and binaries

| Variable | Default | Effect |
|---|---|---|
| `BORG_CONFIG` | `~/.config/borg/collectives.json` | The collectives config |
| `BORG_HOME` | `~/.local/share/borg` | Root of the stores |
| `BORG_STATE` | `<store>/state` for a hook in a collective, else `/tmp/borg` | Per-session scratch files |
| `BORG_BIN` | `borg` on `PATH` | The binary the omp and opencode adapters run |
| `BORG_OPENCODE_LOG` | none | A file where the opencode adapter logs what it did and every error it swallowed |

### Learning

| Variable | Default | Effect |
|---|---|---|
| `BORG_LEARN` | on | `off`: record no corrections and no outcomes |
| `BORG_LEARN_MODEL` | the harness's; Codex: none | The [model](#model-runner) for `borg learn`, `assimilate`, `reach`, `facets`, `cues` and `memory reword`. `off`: no model call; corrections wait |
| `BORG_LEARN_TIMEOUT_S` | `300` | Time limit of one such call. The session-end judge's call also stays within twice `BORG_PREDICT_TIMEOUT_S` |
| `BORG_CORRECTION_GATE` | model | One model call per session decides which of your prompts are corrections, in any language. `regex`: only prompts that open with an English correction word ("no", "don't", "instead", …) count, unjudged |
| `BORG_TRANSCRIPT_CAPTURE` | on | `off`: only the hooks capture corrections; Borg no longer reads [the harness's transcript](harnesses.md#the-harnesss-own-transcript) for them. `borg assimilate` still does |
| `BORG_VETO` | on | `off`: a prompt that starts with "borg no" is an ordinary prompt. The command [`borg no`](commands.md#saying-no) still works |
| `BORG_REVIEW_FIX` | on | `off`: learn nothing from [review findings](#review--fix-findings) |
| `BORG_REGRESS` | `links` | [Decision → fix links](#decision--fix-links): `links`, `learn` or `off` |
| `BORG_REGRESS_MIN_AGE` | `2d` | Least age of a decision that a fix may link to: `2d`, `12h`, `90m`, or seconds |
| `BORG_REGRESS_TIMEOUT_S` | `10` | Time limit of each git call while linking; `0` links nothing |
| `BORG_REGRET_CREDIT` | on | `off`: a later fix or a review finding no longer counts against the lessons asked before it |
| `BORG_TEST_CREDIT` | on | `off`: tests that turn green after a lesson was asked no longer credit it. Also off with `BORG_LEARN=off` |
| `BORG_SHARE_OUTCOMES` | on | `off`: publish no outcomes to the team and read none. What already synced stays |
| `BORG_CUES` | on | `off`: write no retrieval cues for new lessons (`borg cues --apply` still does). Asking for cues sends the agent's proposal and your correction to the model. Cues are only logged and change nothing an agent sees ([The pool log](learning.md#the-pool-log)) |
| `BORG_REWORD` | on | `off`: `borg memory reword` asks and writes nothing. Its rewordings change nothing an agent sees |
| `BORG_ASSIMILATE_JOBS` | `4` | Parallel model calls in `assimilate --from-dir` |
| `BORG_ASSIMILATE_SKIP` | none | Comma-separated words; episodes and documents that mention one are skipped |

### Delivery and the turn-end check

[Delivery](delivery.md) explains the terms.

| Variable | Default | Effect |
|---|---|---|
| `BORG_PREDICT_MODEL` | the harness's; Codex: none | The [model](#model-runner) for the turn-end check and the session-end judge. `off`: no model call |
| `BORG_OMP_MODEL` | `claude-sonnet-5` | The model of Borg's calls through omp when `BORG_PREDICT_MODEL` and `BORG_LEARN_MODEL` name none. `default`: omp's own default |
| `BORG_PREDICT_TIMEOUT_S` | `45` | Time limit of the turn-end call. When unset, a background check may take longer, from what recent checks took: 180 s at most |
| `BORG_STOP_BUDGET_MS` | omp 28 s, opencode and Codex 90 s, Claude Code none | The stop hook's time budget, set by the adapters. It bounds the stop's own model call (what is left, less 3 s; on omp at most 25 s) and the expert agent (60 s without a budget) ([Capabilities](harnesses.md#capabilities)) |
| `BORG_ASYNC` | on | The check runs in the background, and its questions arrive with the next prompt or tool call, or wake an idle session that listens. `off`: the stop makes the check itself, and the agent waits for it |
| `BORG_LISTEN` | on | A message wakes an idle interactive session ([Waking a session](commands.md#waking-a-session)); a headless `claude -p` never listens. `off`: only sessions where `borg listen` ran |
| `BORG_EARLY` | on | `off`: no lessons by word matching at a prompt or a touched file, ratified constraints included. Lessons and questions from an earlier check still arrive |
| `BORG_MATCH` | model | `bm25`: word matching only, no model call |
| `BORG_PREFILTER` | `8.0` | Threshold of the free word filter; `off` always calls the model |
| `BORG_STOP_GATE` | word filter | `edits`: call the model only for turns that edited files or changed state |
| `BORG_STOP_POOL` | whole pool | `shortlist`: show the model only the lessons that words and vectors found; no pool log |
| `BORG_STOP_POOL_TOKENS` | the learned policy's choice; `12000` under the fixed rule | Token budget for the lessons in one check. The [tail sample](delivery.md#which-lessons-are-asked) can go over it |
| `BORG_BOUNDARY` | on | When not all lessons fit, 15% of the budget goes to a weighted random draw at the boundary. `off`: no draw |
| `BORG_LESSON_LINE` | `a2` | `a2` shows the model a lesson with the correction behind it, where this machine has it. `a1` leaves the correction out; more lessons then fit |
| `BORG_STOP_FORMAT` | compact | `classic`: the older prompt layout |
| `BORG_STOP_GRADED` | on | `off`: no grades; any lesson that applies blocks |
| `BORG_SELECT` | `learned` | The learned policy chooses which lessons are asked and leaves the fixed rule only where outcomes support it, within `risk`. `fixed`: always the fixed rule ([Which lessons are asked](delivery.md#which-lessons-are-asked), [Evidence](evidence.md#lesson-selection)) |
| `BORG_SYSTEM_GATE` | on | `off`: lessons of other [systems](#system-map) are delivered too |
| `BORG_SYSTEMS` | `systems.json` next to `BORG_CONFIG` | Your system map |
| `BORG_CONSCIENCE` | the store's `lessons.jsonl` | Read lessons from another file |
| `BORG_VECTORS` | on | `off`: no vectors |
| `BORG_VECTOR_MODEL` | `~/.local/share/borg/models/potion-multilingual-128M` | Model directory |
| `BORG_VECTOR_K` | `10` | Vector hits added to the shortlist |
| `BORG_VECTOR_URL` | Hugging Face | Mirror for `borg vectors --fetch` |
| `BORG_EXPERT_MODEL` | `sonnet` | Model of the optional expert agent |
| `BORG_MODE` | ignored | Without effect; `borg doctor` notes that it is set |

### Queen, team and updates

| Variable | Default | Effect |
|---|---|---|
| `BORG_QUEEN_ASK` | on | `off`: the agent asks you no queued question at a session's first prompt. Also off with `BORG_LEARN=off` |
| `BORG_NOTIFY` | on | `off`: no desktop notification (`notify-send`) for new questions |
| `BORG_RELAY` | the collective's `relay` | Relay for every collective: `default` (n0), `disabled`, or URL(s) |
| `BORG_ANNOUNCE` | on | `off`: this machine never tells the collective about a newer mesh protocol. Read when `borg mesh serve` or `borg mesh sync` starts |
| `BORG_UPDATE_CHECK` | on | `off`: no release check and no notice of one, and `borg update` refuses (exit 1). The notice about a member on a newer mesh protocol stays |
| `BORG_RELEASES_URL` | `https://api.github.com/repos/debe/borg_ai/releases/latest` | The release feed; any URL `curl` reads, `file://` included |
| `BORG_DOWNLOAD_URL` | `https://github.com/debe/borg_ai/releases/download` | Where `borg update` and `install.sh` download `v<X>/borg-v<X>-<target>.tar.gz` and its `.sha256` |
| `BORG_LEND` | on | `off`: a job of `borg schedule run` waits for CPUs of its own and never starts on [those that others leave idle](commands.md#borrowed-cpus). Read when the job queues |

`install.sh` also reads `BORG_VERSION` (default: the latest release) and `BORG_INSTALL_DIR` (default `~/.local/bin`).

### Scheduling

Borg sets these for each [job](commands.md#local-jobs); you read them.

| Variable | Holds |
|---|---|
| `BORG_SCHEDULE_CPU` | The CPUs of the job at its start: its own, or [as many as it asked for](commands.md#borrowed-cpus) if it borrows |
| `BORG_SCHEDULE_MEMORY_MIB` | The memory planned for it at its start: less than `--memory-mib`, or more if the command needed more before |
| `BORG_SCHEDULE_TICKET` | Its ticket, for `borg schedule resize` |

### Experiments and evaluation

The first two are off by default. They failed their test and stay for further experiments. The others exist for
evaluation only.

| Variable | Default | Effect |
|---|---|---|
| `BORG_QUEEN` | off | `on`: the turn end may queue questions for you |
| `BORG_FACETS` | off | `on`: `learn` and `assimilate` write facets |
| `BORG_STOP_ASK_CAP` | none | A block asks only the first N lessons of grade 3. Wins over the next row and the learned policy; `BORG_SELECT=fixed` wins over it |
| `BORG_STOP_ATTENTION` | off | `on`: a block asks a calibrated number of the top lessons and hands over the rest. It missed its bar ([Evidence](evidence.md#experiments)). `BORG_SELECT=fixed` wins over it |
| `BORG_END_BUDGET` | the judge's effective length | Pins the prompt size of a session-end batch, in characters |
| `BORG_END_WORK` | `ends` | How a session-end batch cuts long work: `ends` keeps the part after the earliest delivery and the session's end, `after` only the first, `newest` only the second |

Also for evaluation: `BORG_BEFORE`, `BORG_CRITIC`, `BORG_ONLY`, `BORG_EXPERT_CEILING`, `BORG_VECTORS_TRACE`.

## Model runner

Borg makes its own model calls through a CLI you are logged in to. It tries the session's own harness first, then the
other installed ones of `claude`, `omp` and `opencode`, until one answers.

| Runner | Model by default | Name another with `BORG_PREDICT_MODEL` or `BORG_LEARN_MODEL` |
|---|---|---|
| `claude` | `sonnet` | `claude:opus`; a name without a prefix is a Claude model |
| `omp` | `claude-sonnet-5`, else omp's own default when no provider of yours offers it | `omp:<model>`, `omp:` for omp with its default here, or `BORG_OMP_MODEL` for omp alone |
| `opencode` | the one you configured there | `opencode:github-copilot/gpt-6.1-sol` |
| `codex` | none: used only when named | `codex:gpt-5` |

- **Only Codex, or only Antigravity and Codex, installed:** set `BORG_PREDICT_MODEL=codex:<model>` and
  `BORG_LEARN_MODEL=codex:<model>`. Without them nothing is checked by a model and Borg learns nothing. `borg doctor`
  says so.
- **Antigravity** has no runner of its own; its sessions use one of the others.
- Calls run without tools, plugins, extensions or hooks, and end at their time limit. A Codex call ignores your codex
  config. An opencode 2.x call uses a private server and your providers' config. opencode keeps each call as a session
  titled `borg (model call)` in the temp directory.
