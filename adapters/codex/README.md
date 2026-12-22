# borg for the Codex CLI

Borg connects to Codex through hooks, for knowledge and learning and for messaging. This page covers installing
them and what Borg misses there. Scheduling needs no hooks. Tested with codex-cli 0.153.2. All harnesses compared: [Harnesses](../../docs/harnesses.md).

## Install

```sh
borg install codex            # shows the diff
borg install codex --apply    # writes it, with a backup; your own hooks stay first
```

Then open codex and run `/hooks` to trust borg's hooks, or choose "Trust all" when codex starts. **Codex skips
an untrusted hook silently.** It asks again when a hook's command, timeout or position in `hooks.json` changes.
`borg doctor` asks codex which hooks it would skip. Borg never trusts its hooks on your behalf.

`borg uninstall codex --apply` removes them. A hook of yours that came after borg's then needs trusting again.

## What the hooks do

They are in `~/.codex/hooks.json` (`$CODEX_HOME/hooks.json`), and each runs `<path to borg> hook codex <event>`.

| Codex event | borg event | Timeout | What happens |
|---|---|---|---|
| `UserPromptSubmit` | `prompt` | 30 s | Messages and lessons reach the model with your prompt |
| `PreToolUse` | `pre_tool` | 10 s | Refuses the call when the session is paused, and an edit in a repo whose hand-off someone took. If the hook is too slow, Codex runs the tool |
| `PostToolUse` | `post_tool` | 30 s | Records edits. Messages and waiting lessons reach the model's next request |
| `Stop` | `stop` | 90 s | Starts the check after a turn in the background. When the stop itself asks, as with `BORG_ASYNC=off`, it starts one more round, at most once per turn |
| `SessionEnd` | `end` | 3 s | Starts learning in the background |
| `Interrupt` | `halted` | 3 s | Esc ends the turn, so messages can wake the session again |

**Waking.** While a session is idle, a detached waiter (`borg listen --queue`) holds it ready at no token cost.
A message starts a turn through `codex queue` (codex 0.149 or newer), or waits behind a running one. A failed
call is tried again after 10 s, doubling up to 5 minutes. The log is `<store>/listen/<session>.log`.
`borg listen --off` or the session's end stops the waiter. More: [Waking a
session](../../docs/commands.md#waking-a-session).

## What borg misses

- A refused tool call: Codex reports none, so it doesn't become a lesson. Corrections you type do.
- The edit of an `apply_patch` that fails or runs through a shell heredoc, and of a shell command still running
  when it yields.
- In code mode, messages and lessons reach the model only after the whole `exec` script.
- Codex cuts a hook's context past 10,000 characters (about 2,500 tokens) to its head and tail and saves the
  whole text under `hook_outputs`. Borg stays within that; a longer message shows its head and
  `borg inbox --show <id>`.
- For a lesson handed over free, Borg keeps the turn's tool calls and edits as evidence, not the agent's prose.

## borg's own model calls

Learning needs a model. Borg uses `claude`, `omp` or `opencode` if one is on `PATH`. With only Codex, set
`BORG_LEARN_MODEL=codex:<model>` and `BORG_PREDICT_MODEL=codex:<model>`. Without either, no turn is checked and
nothing is learned; messaging and scheduling still work.

These calls run `codex exec` read-only and ephemeral, with your config ignored and `-c features.hooks=false`.
`--ignore-user-config` alone would still load your hooks.

## Smoke test

For contributors: a real `codex exec` in a temp dir against a local mock of the model API, 0 tokens, no network.

```sh
cargo build -p borg-ai && adapters/codex/smoke.sh     # KEEP=1 keeps the temp dir
```

The test passes `--dangerously-bypass-hook-trust`, because trusting hooks is your step. Borg itself never passes
it.
