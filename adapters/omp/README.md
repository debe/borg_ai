# borg for omp (oh-my-pi)

`borg.ts` is an omp extension that connects omp sessions to Borg's knowledge and learning and to its messaging.
Scheduling needs no extension. This page covers installing it, what you see on screen and its limits. Tested
against omp 18.8.5, 18.10.4, 18.15.0 and 19.7.0. **Use 18.4.4 or newer:** older omp loses what Borg says after a
tool call. All harnesses compared: [Harnesses](../../docs/harnesses.md).

## Install

```sh
borg install omp              # shows what it would write
borg install omp --apply      # copies the extension, with a backup of anything it replaces
borg uninstall omp --apply    # removes it
borg doctor                   # checks the wiring
```

Or let a plugin guide you from inside omp: [As a plugin](../../docs/configuration.md#as-a-plugin).

The file goes to `~/.omp/agent/extensions/borg.ts`, or `$PI_CODING_AGENT_DIR/extensions`. By hand:

```sh
cargo install borg-ai --locked              # or --path crates/borg, target/release/borg on PATH, or BORG_BIN
mkdir -p ~/.omp/agent/extensions
ln -s "$PWD/adapters/omp/borg.ts" ~/.omp/agent/extensions/borg.ts
```

- For one project: `<project>/.omp/extensions/borg.ts`.
- For one run: `omp -e adapters/omp/borg.ts`.

The extension looks for borg in `$BORG_BIN`, then on `PATH`. If borg is missing, crashes or times out, omp
carries on without it. All variables: [Environment
variables](../../docs/configuration.md#environment-variables). Set `BORG_LEARN=off` for evaluation runs.

## What it does

| omp event | borg event | What happens |
|---|---|---|
| `input` | `prompt` | Your text goes to Borg; messages and lessons join the turn as a hidden message. `/commands` and `!shell` lines are skipped |
| `before_agent_start` | `prompt` | The same for `omp -p`, which sends no `input`, and for a `/command` that starts an agent run |
| `tool_call` | `pre_tool` | Refuses the call when the session is paused, and an edit in a repo whose hand-off someone took; without an answer in 2 s it runs |
| `tool_result` | `post_tool`, `post_tool_failure` | Messages and waiting lessons reach the model before its next step |
| `tool_approval_resolved`, denied by you | `post_tool_failure` | Remembers the denied call |
| `session_stop` | `stop` | Starts the check after a turn in the background. When the stop itself asks, as with `BORG_ASYNC=off`, the turn continues once |
| `agent_end` after Esc | `halted` | Your turn is over, so messages can wake the session again |
| `session_shutdown` | `end` | Starts learning in the background |

**Denied calls.** omp's dialog offers only Approve and Deny, so your next prompt counts as the reason. The wait
for it ends at the next successful tool call, because omp lets the model carry on after a denial. A plan you
refine with "Refine plan" arrives as an ordinary prompt.

**Waking.** While the session is idle, a waiter (`borg listen --stream`) holds it ready at no token cost, and a
message starts a turn. A message that arrives during a turn waits for its end, and wakes nobody if the model has
read it by then. A wake omp refuses is tried again after 10 s, doubling up to 5 minutes. `borg listen --off` or
the session's end stops the waiter. More: [Waking a session](../../docs/commands.md#waking-a-session).

**Time limits.** omp waits for Borg at most 5 s at a prompt and after a tool call, 2 s before one, 28 s at a
stop and 1.5 s at the session's end. omp allows a stop 30 s in all, so the model call there gets at most 25 s.
Borg gets the last 4,000 characters of a shell call's output.

## On screen

Only omp's display changes. The model's text and what Borg learns stay the same.

| What | How it shows | Needs |
|---|---|---|
| A message or question that woke the session | `◈ borg: 1 message and 2 questions  (ctrl+o)`; Ctrl+O shows all of it | nothing |
| The agent's answer lines (`<id>: applies` or `skip`) | `borg · 3 answered (1 applies)` | omp 18.14.0 or newer and `extensionRenderers.assistantText` |
| A tool call Borg refused | `borg refused bash: This session is paused by …`; Ctrl+O shows all of it | omp 18.17.0 or newer and `extensionRenderers.transcriptPresenters` |
| The footer | `borg · listening · 1 message waiting · 3 read`; messages only, not questions | omp's UI |

Both settings are off by default, and the extension can't switch them on. `borg doctor` says which are on.

```sh
omp config set extensionRenderers.assistantText true
omp config set extensionRenderers.transcriptPresenters true
```

## Limits

- Ctrl+O does not bring folded answer lines back; the session file and omp's exports keep them.
- After a restart (`omp -c`), an earlier refused call shows in full.
- For a lesson handed over free, Borg keeps the turn's tool calls and edits as evidence, not the agent's prose.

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

## Tests

```sh
cargo build -p borg-ai
node --test adapters/omp/borg.test.ts                    # omp events -> extension -> real `borg hook omp`
node --test adapters/conformance/declarations.test.ts    # the fold of the answer lines
node --test adapters/conformance/wake.test.ts            # the wake row's count
node --test adapters/conformance/conformance.test.ts     # the harness conformance scenario
adapters/omp/smoke/smoke.sh < /dev/null                  # one real headless omp run (local mock model, no tokens)
```
