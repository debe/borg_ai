# borg for opencode

`borg.ts` is an opencode plugin that connects opencode sessions to Borg's knowledge and learning and to its
messaging. Scheduling needs no plugin. One file serves opencode 1.x (1.18.29 or newer; tested on 1.18.32 and
1.19.0) and 2.x (tested on 2.0.23, 2.0.29 and 2.5.1). All harnesses compared:
[Harnesses](../../docs/harnesses.md).

- [Install](#install)
- [What it does](#what-it-does)
- [On screen](#on-screen)
- [borg's model calls and `borg assimilate`](#borgs-model-calls-and-borg-assimilate)
- [Reasoning on demand: `borg why`](#reasoning-on-demand-borg-why)
- [Limits](#limits)
- [Tests](#tests)

## Install

```sh
borg install opencode              # shows what it would write
borg install opencode --apply      # copies the plugin, with a backup of anything it replaces
borg uninstall opencode --apply    # removes it; a file Borg did not write stays
borg doctor                        # checks the wiring and names the step for each warning
```

Or let a plugin guide you from inside opencode: [As a plugin](../../docs/configuration.md#as-a-plugin).

| File in `~/.config/opencode/plugins/` | For |
|---|---|
| `borg.ts` | Every version |
| `borg-tui/tui.tsx` | opencode 2.4.0 or newer: folds the agent's answers on screen |

On an older opencode, or one whose version Borg can't read, install leaves the TUI plugin out and removes Borg's
own copy. A `tui.tsx` you edited, or an older Borg's, stays there; `borg doctor` tells you to remove it by hand.

By hand:

1. Build borg and put it on `PATH`, or point `BORG_BIN` at it:

   ```sh
   cargo build --release -p borg-ai
   export BORG_BIN=$PWD/target/release/borg   # or copy it into a directory on PATH
   ```

2. Copy the plugin into a plugins directory that opencode reads:

   ```sh
   # for every project
   mkdir -p ~/.config/opencode/plugins && cp adapters/opencode/borg.ts ~/.config/opencode/plugins/
   # and on opencode 2.4.0 and later, the TUI plugin in a directory of its own
   mkdir -p ~/.config/opencode/plugins/borg-tui && cp adapters/opencode/tui/tui.tsx ~/.config/opencode/plugins/borg-tui/
   # or for one project only
   mkdir -p .opencode/plugins && cp adapters/opencode/borg.ts .opencode/plugins/
   ```

   The config directory is `$OPENCODE_CONFIG_DIR` or `$XDG_CONFIG_HOME/opencode` if set. Copy only `borg.ts`
   there: opencode loads every `.ts` file in `plugins/` as a plugin.

3. Start opencode as usual. opencode 1 installs `@opencode-ai/plugin` on its first start, so npm must be
   reachable; opencode 2 needs no package. opencode 2 reloads a changed plugin, which ends the sessions Borg
   knew.

Set `BORG_OPENCODE_LOG=/tmp/borg-opencode.log` to see what the plugin sends and every error it swallowed. Borg's
other settings, such as `BORG_HOME`, `BORG_LEARN=off`, `BORG_CONSCIENCE` and `BORG_MATCH`, work here too:
[Environment variables](../../docs/configuration.md#environment-variables).

## What it does

| opencode 1.x | opencode 2.x | borg event | What happens |
|---|---|---|---|
| `chat.message` | `prompt` | `prompt` | Your text goes to Borg; messages and lessons reach the model, hidden in the TUI |
| `tool.execute.before` | `execute.before` | `pre_tool` | Refuses the call when the session is paused, and an edit in a repo whose hand-off someone took; without an answer in 2 s it runs |
| `tool.execute.after` | `execute.after` | `post_tool` | Records what the agent touched. Messages and waiting lessons reach the model before its next step |
| A tool part that ends in `error` | `execute.after` with an error, `session.tool.failed` | `post_tool_failure` | The words of your rejection are recorded. Without words, your next prompt is the reason |
| `session.idle` | `session.execution.succeeded` | `stop` | Starts the check after a turn in the background. When the stop itself asks, as with `BORG_ASYNC=off`, the questions go back into the session |
| `session.deleted`, shutdown | `session.deleted`, plugin cleanup | `end` | Starts learning in the background |
| `session.idle` after an abort | `session.execution.interrupted`, `.failed` | `halted` | Your turn is over, so messages can wake the session again |

- **Questions** at a stop come at most once per prompt of yours. A turn you or the provider stopped gets none.
  If you type while Borg is still checking, the questions about the earlier turn are dropped.
- **After a tool call,** opencode 1.x appends Borg's text to the tool's output. The TUI hides it for built-in
  tools, but **session exports show it**. opencode 2.x sends it as a separate input and leaves the output alone.
- **Late answers** go with the next tool call or prompt, so nothing is lost.
- **Subagents** are ignored, except that a paused session can't keep working through one.
- **Automatic rejections** by a non-interactive `opencode run` on opencode 2 are not feedback and record
  nothing.
- **If borg is missing, slow or broken,** opencode carries on without it.

**Waking.** While the session is idle, a waiter (`borg listen --stream`) holds it ready at no token cost, and a
message starts a turn. A message that arrives during a turn waits for its end, and wakes nobody if the model has
read it by then. A wake opencode refuses is tried again after 10 s, doubling up to 5 minutes.
`borg listen --off` or the session's end stops the waiter. opencode gives its shell no session id, so the plugin
binds the session itself (`BORG_LISTEN_BINDER=opencode`). More: [Waking a
session](../../docs/commands.md#waking-a-session).

**Time limits.** opencode waits for Borg at most 5 s at a prompt, 2 s before and after a tool call, and 90 s at
a stop and at the session's end. Borg gets the last 4,000 characters of a shell call's output.

## On screen

The model reads Borg's whole text; you see one row in its place.

| What | How it shows | Needs |
|---|---|---|
| Questions at a stop | `borg: 2 questions on your last turn` | every version |
| A message or question that woke the session | `borg: 1 message and 2 questions` | every version |
| The agent's answers | `borg · 2 answered (1 applies)`, and a count in the prompt's footer | opencode 2.4.0 or newer and the TUI plugin |

To make the last one possible, Borg asks opencode's agent to write its answers in a ```` ```borg ```` code
block. This is the one change to the text the model reads. If the TUI plugin fails, opencode draws the block as
it is.

## borg's model calls and `borg assimilate`

Borg can run its own model calls through opencode, so you need no `claude` CLI. They run without plugins and
with every permission denied: `opencode run --pure` on 1.x, `opencode run --standalone` on 2.x with your
providers' config (`OPENCODE_CONFIG`, else your global `opencode.json`). Each call is stored as a session titled
`borg (model call)` under the temp dir.

`borg assimilate` imports corrections from past sessions of both versions. It only reads, through opencode's
CLI. opencode 2.x lists sessions per project, so Borg reads the projects it knows: the directories of your
Claude Code and omp sessions, your collectives' paths and the git repos up to two levels inside them. Sessions
2.x migrated from 1.x are not listed: export them with an opencode 1.x into a directory and pass
`--opencode DIR`.

## Reasoning on demand: `borg why`

When a session lands commits, Borg keeps the agent's redacted reasoning as a git note (`refs/notes/borg`, never
pushed). It costs no tokens until someone asks:

```sh
borg why src/login.rs:40-60   # each commit behind these lines, its task and proposal, linked lessons
borg why 3f2a9c1              # one commit
borg why src/login.rs --full --json
```

If the repo lacks the note, `borg why` uses the copy the collective's store holds, also from teammates. It
prints nothing in a repo that belongs to no collective, and shows a private collective's note only inside that
collective.

## Limits

- **opencode 1, `opencode run "…"`** exits before the turn that answers Borg's questions. They work in the TUI,
  under `opencode serve` and with `opencode run --attach <server>`.
- **opencode 1 after a failed tool call** runs no hook, so a waiting message or lesson comes with the next
  successful call or prompt.
- **opencode 1, and 2.0 to 2.3,** show the agent's answers as written, in their `borg` block. The TUI plugin was
  checked live on 2.5.1; its 2.4.0 minimum comes from opencode's changelog.
- **opencode 2 with an `/undo` staged** doesn't start a turn for a wake or a stop's questions. They come with
  your next prompt; nothing is lost.
- **A killed server** (opencode 1 always, opencode 2 on SIGKILL) reports no session end, so nothing is learned
  then. Run `borg learn` by hand.
- For a lesson handed over free, Borg keeps the turn's tool calls and edits as evidence, not the agent's prose.

## Tests

```sh
cargo build -p borg-ai
node --test adapters/opencode/borg.test.ts              # the plugin's contract, both APIs; Node >= 23.6
node --test adapters/opencode/tui/tui.test.ts           # the TUI plugin; node only, not bun
node --test adapters/conformance/wake.test.ts           # the wake row's count
node --test adapters/conformance/conformance.test.ts    # the harness conformance scenario, 1.x and 2.x
adapters/opencode/live/run.sh                           # real opencode 1.x, isolated homes, mock LLM, 0 tokens
adapters/opencode/live/run-v2.sh                        # real opencode 2.x, likewise
```

Set `OPENCODE=/path/to/opencode` for the live tests if opencode is not on `PATH`, for example a 1.x binary from
the `opencode-linux-x64` npm package. The fake hosts are in `fakes.ts`, shared with the [conformance
suite](../../docs/harnesses.md#conformance).
