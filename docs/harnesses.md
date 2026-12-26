# Harnesses

[← README](../README.md)

A **harness** is the coding agent a drone runs in: Claude Code, omp (oh-my-pi), opencode, the Codex CLI or
Antigravity (App, CLI `agy` and IDE). This page says what each one can do with knowledge and learning, messaging
and scheduling, where they differ, and how to add one.

- [What works where](#what-works-where)
- [Capabilities](#capabilities)
- [What Borg installs](#what-borg-installs)
- [The harness's own transcript](#the-harnesss-own-transcript)
- [Codex notes](#codex-notes)
- [Antigravity notes](#antigravity-notes)
- [Not supported: Freehand](#not-supported-freehand)
- For contributors: [How a harness plugs in](#how-a-harness-plugs-in) · [Adding a harness](#adding-a-harness) ·
  [Conformance](#conformance) · [Metrics and gates](#metrics-and-gates)

Per harness: [omp](../adapters/omp/README.md) · [opencode](../adapters/opencode/README.md) ·
[Codex](../adapters/codex/README.md)

## What works where

| Feature | Claude Code | omp | opencode | Codex CLI | Antigravity |
|---|---|---|---|---|---|
| **Knowledge and learning:** your corrections become lessons | yes | yes | yes | yes, but refused tool calls are not recorded | yes, from its transcript |
| Lessons arrive | at the prompt or a touched file; after a check, with the next prompt or tool call | with the next prompt or tool call | with the next prompt or tool call | with the next prompt or tool call | at the prompt only |
| Fixed review findings become lessons ([details](configuration.md#review--fix-findings)) | yes | yes | yes | yes, not yet checked on a real run | no |
| **Messaging:** tell, ask, pause, hand-off | yes | yes | yes | yes | yes |
| Messages arrive | next prompt or tool call | next prompt or tool call | next prompt or tool call | next prompt or tool call | next prompt |
| A message wakes an idle session ([details](commands.md#waking-a-session)) | yes | yes | yes | yes | **no** |
| **Scheduling:** `borg schedule run` | yes | yes | yes | yes | yes |

Scheduling uses no hook: the `borg` skill tells the agent which command to run. It is on by default
([Local jobs](commands.md#local-jobs)). If a harness runs its commands in a sandbox that cannot write to
`~/.local/state/borg` or has a `/dev/shm` of its own, Borg refuses the job with exit code 125 and says so. The agent
then asks you to let that command run outside the sandbox.

Borg's own model calls for learning need a logged-in `claude`, `omp` or `opencode` on `PATH`. With only Codex,
set `BORG_PREDICT_MODEL=codex:<model>` and `BORG_LEARN_MODEL=codex:<model>`. Antigravity can't run them.

If Borg is missing, slow or fails, the harness carries on without it.

## Capabilities

| What | Claude Code | omp | opencode 1.x / 2.x | Codex CLI | Antigravity |
|---|---|---|---|---|---|
| Context at a prompt reaches the model | yes | yes | yes | yes | yes, with a turn's first model call |
| Context after a tool call reaches it before its next step | yes | yes, omp 18.4.4 or newer | yes | yes; in code mode only after the whole `exec` script | no |
| Early delivery: lessons at once when a prompt or file names their scope | yes | no | no | no | yes, at the prompt; not evaluated |
| The queen asks in a question dialog | yes | no, inline | no, inline | no, inline | no, inline |
| Refused tool calls are captured | yes | yes, without words | yes | no | from the transcript |
| Variable that names the session in the agent's shell | `CLAUDE_CODE_SESSION_ID` | `PI_SESSION_ID` | none; the plugin binds it by `OPENCODE_PID` | `CODEX_THREAD_ID` | `ANTIGRAVITY_CONVERSATION_ID` |
| An idle session is woken by | a background Stop hook | the adapter | the plugin | `codex queue` | nothing |
| Time limit for a stop (`BORG_STOP_BUDGET_MS` replaces it) | none of Borg's own (its Stop hook ends after 90 s); 60 s for the expert drone | 28 s | 90 s | 90 s | 90 s |
| Context one event may add | 10,000 characters | 10,000 | 10,000 | 10,000 | 10,000 |
| The agent's answer lines fold on screen ([On screen](delivery.md#on-screen)) | 2.1.152 or newer | 18.14.0 or newer, with an omp setting | 2.4.0 or newer | no | no |

- Early delivery stays off in omp, opencode and Codex until an evaluation shows it helps. Standing lessons
  (ratified constraints) arrive early everywhere.
- Claude Code and Codex cut or move a longer context themselves. For the others Borg uses the same limit as a
  guard, so a flood of messages can't fill the model's context. A message longer than the room left shows its
  head and `borg inbox --show <id>`.
- omp ends a stop handler after 30 s, which no setting changes. A check that needs longer than its share ends
  without questions.
- On every harness but Claude Code, the evidence Borg keeps for a lesson handed over free is the turn's tool
  calls and edits, not the agent's prose.
- opencode's questions ask for the answer lines inside a ```` ```borg ```` block. It is the only harness where
  folding changes the text the model reads.

How long an adapter waits for Borg before it lets the harness carry on:

| Event | omp | opencode |
|---|---|---|
| Prompt | 5 s | 5 s |
| Before a tool call | 2 s | 2 s |
| After a tool call | 5 s | 2 s |
| Stop | 28 s | 90 s |
| Session end | 1.5 s | 90 s |

## What Borg installs

`borg install <harness>` shows the change, `--apply` writes it with a backup. Your own hooks and keys stay.
More: [What `borg install` writes](configuration.md#what-borg-install-writes).

| Harness | Where | Notes |
|---|---|---|
| Claude Code | `~/.claude/settings.json` (`$CLAUDE_CONFIG_DIR`) | The `MessageDisplay` hook only for 2.1.152 or newer: an older one opens a blocking "Settings Warning" |
| omp | `~/.omp/agent/extensions/borg.ts` (`$PI_CODING_AGENT_DIR/extensions`) | |
| opencode | `~/.config/opencode/plugins/borg.ts` (`$OPENCODE_CONFIG_DIR`, `$XDG_CONFIG_HOME/opencode`) | `plugins/borg-tui/tui.tsx` too, only for 2.4.0 or newer |
| Codex CLI | `~/.codex/hooks.json` (`$CODEX_HOME`) | You must trust the hooks ([below](#codex-notes)) |
| Antigravity | The group `"borg"` in `~/.gemini/config/hooks.json`, shared by App, CLI and IDE; no variable moves it | An `"enabled": false` you set on it stays. A `borg` group that holds a hook of yours is refused |

Borg asks the CLI for its version where a file needs a minimum. If it gets no version, it leaves the file out.
After a harness upgrade or downgrade, `borg doctor` names a hook or file that no longer fits and the step that
fixes it.

On Claude Code 2.1.163 or newer, a stop that asks questions shows as a neutral row; older ones show it as a red
`Stop hook error`. It is the same one round. If you downgrade below 2.1.163 and resume a newer session, that
round can be lost.

## The harness's own transcript

A harness update can silence a hook: since 2.1.312, Claude Code sends no event when you reject a tool call. Your
answers to the agent's questions never reach a hook. So Borg also reads the transcript the harness itself keeps.
`BORG_TRANSCRIPT_CAPTURE=off` turns this off.

| When | What Borg reads |
|---|---|
| Turn end, except opencode | What the turn added |
| Session end | The whole transcript. opencode is read here, through its CLI export. Antigravity has no session end |
| Every `borg learn` | Sessions quiet for a day whose transcript grew since the last read, in every collective. It then judges and learns from them. A session never read before is read at its end, or by `borg assimilate` |

What the hook and the transcript both report counts once. Where the transcripts are follows `CLAUDE_CONFIG_DIR`,
`PI_CODING_AGENT_DIR`, `CODEX_HOME`, `XDG_DATA_HOME` and `ANTIGRAVITY_APP_DATA_DIR`. `borg assimilate` reads the
same transcripts for the past.

| | Claude Code | omp | opencode | Codex | Antigravity |
|---|---|---|---|---|---|
| A rejection with your words | the rejected call's result | none; your next prompt is the reason | the feedback you typed | none: Codex records no rejection | a refusal by a hook of yours; for your No, the next prompt is the reason |
| Your answer to the agent's question | `AskUserQuestion` | `ask` | `question` (a dismissed one doesn't count) | `request_user_input` | your next prompt after an agent message that ends in `?` |

`borg doctor` compares the last 14 days of transcripts with what Borg captured and warns when it holds none or
under half, with the harness version and the first day. It does not count opencode, and for Antigravity it
counts only refusals by your hooks.

## Codex notes

Measured on codex 0.153.2. How the hooks behave in detail: [borg for the Codex
CLI](../adapters/codex/README.md).

- **Trust the hooks.** Codex silently skips a hook you have not trusted. Run `/hooks` in codex once, or choose
  "Trust all" at startup. Codex asks again when a hook's command, timeout or position in `hooks.json` changes,
  for example after Borg moved to a new path. `borg doctor` lists the hooks Codex would skip. Borg never trusts
  them for you.
- **Uninstalling** can move a hook of yours up a position, and Codex then asks you to trust it again.
- **Edits Borg misses:** a failed `apply_patch`, one run through a shell heredoc, and a command still running
  when it yields. The check after the turn still reads the agent's last message.
- **Code mode:** messages and lessons reach the model only after the whole `exec` script ran.
- **`borg top`** shows only the first file of a patch that touches several.
- **Session end:** Codex allows 3 s, so learning runs in the background.
- **Borg's own calls** through Codex run with your hooks off, and never with `--dangerously-bypass-hook-trust`.

## Antigravity notes

Measured on agy 1.5.31 and, for refusals in its terminal, 1.5.32. Points marked *docs* follow Antigravity's
documentation and were not seen in a recording.

- **One setup for App, CLI and IDE.** All three read the same hooks file, with no trust step.
- **Messages and lessons arrive only with your prompt,** in the turn's first model call. There is no context
  after a tool call, so messages, lessons and a check's questions wait for the next prompt. Nothing wakes an
  idle session.
- **Pauses and hand-offs.** A pause refuses every tool call. Once someone took your hand-off, edits in its repos
  are refused and reads pass. Both cover subagents' tool calls (*docs*).
- **Edits** are recorded only through `edit_file` and `write_file` (*docs* for `write_file`). An edit through an
  MCP or other tool is not recorded as one.
- **The stop.** The check runs in the background, as everywhere. With `BORG_ASYNC=off` the stop asks once per
  turn. Borg never continues a turn you cancelled or that failed.
- **No session end.** A session is learned from by the first `borg learn` after it was quiet for a day. Another
  harness's session end starts one, or run it yourself.
- **Refusals.** When you answer No to a command, your next prompt is the reason. Refusals by a hook of yours
  count with their reason, Borg's own never do. Permission errors in a wording Borg does not know count as
  failed calls, so it can miss a refusal.
- **Headless runs** refuse what would need permission. Borg reads that as a refusal too, with the next prompt
  sent by `agy -c` as its reason.
- **Answers.** Your prompt after an agent message that ends in `?` counts as an answer, also when the question
  was rhetorical. The `ask_question` tool is not read.
- **Past conversations.** `borg assimilate` reads the CLI's (`~/.gemini/antigravity-cli`), the App's
  (`~/.gemini/antigravity`), the IDE's (`~/.gemini/antigravity-ide`) and `$ANTIGRAVITY_APP_DATA_DIR`.
  Antigravity names the directory only for the last conversation of each workspace; older ones count as off.
- **`agy` started inside Claude Code** inherits that session's variable. Borg takes the nearest harness process
  as the session, else the one whose hooks ran last. This was not checked live.

## Not supported: Freehand

Freehand's journal does not say that a hook blocked a call or why. Its transcript has the reason, but no time or
call id to match it with. Borg learns from the reasons for refusals, so that learning would be unreliable there.

## How a harness plugs in

The rest of this page is for contributors.

Every harness sends Borg one canonical event in Claude Code's hook shape and gets an answer in that shape.
Harnesses differ only in the data and methods of `trait Harness` (`crates/borg/src/harness/mod.rs`, one module
per harness). The core asks for `Caps`, the wiring or a method, and never compares a harness's name;
`crates/borg/tests/harness_arch.rs` enforces this.

| File | What |
|---|---|
| `harness/mod.rs` | The trait, `Caps`, `Wiring`, the table `ALL`, and the two stop shapes (`block`, `continues`) |
| `harness/wiring.rs` | Merging command hooks into a config file: install, uninstall, status |
| `harness/version.rs` | CLI versions; an unknown version meets no minimum |
| `harness/display.rs` | `borg hook <harness> display`: folding the answer lines |
| `harness/<name>.rs` | One harness: events, config path, capabilities, doctor checks, transcripts |
| `harness/sim.rs` | The simulated harness of the conformance suite; needs `BORG_TEST_HARNESS`; `BORG_SIM_CAPS` sets its capabilities |
| `hook.rs`, `install.rs` | The shared hook handler, and install, status and doctor |

- **Wiring** is `CommandHooks` (Claude Code, Codex, Antigravity, sim), or `AdapterFile` for a TypeScript adapter
  in `adapters/<harness>/` (omp, opencode).
- **Failing open.** `borg hook <name> <event>` always exits 0, on an unknown name, an error and a refusal too;
  the refusal is in its text. Only Claude Code's background `wait` hook exits 2, to wake the session.
- **Budgets.** An adapter sends `"budgets": true` until an answer carries `"budgets"` (`prompt_ms`, `pre_ms`,
  `post_ms`, `stop_ms`, `end_ms`, `tail_chars`: 4,000 characters of a shell call's output). Its own copy is only
  the fallback.
- **Messages shown.** Borg's answer names them in `"shown_ids"`, a key only adapters get. An adapter drops a
  held wake once the model got every message the wake names. A context kept for a later call drops nothing until
  that call carries it.
- **A stop that continues the turn** is written as `{"decision":"block","reason"}` and converted once by
  `continue_stop`. Readers, tests included, ask `harness::continues`; only `stop_shape_cli.rs` and unit tests
  spell a shape. A test that expects no round uses `no_round`.
- **Hook exits in tests.** A crashed hook's empty output looks like "nothing to say", so every hook run in the
  tests must assert its exit. `harness_arch.rs` finds those that don't, by reading lines; a hook argument
  spelled in another way escapes it.

## Adding a harness

1. **Module.** Add `crates/borg/src/harness/<name>.rs` with `impl Harness`. Command hooks in Claude's JSON shape
   need an event table and the config path; named groups use `Shape::Grouped(<group>)`; another shape is a merge
   in `wiring.rs`. A plugin API needs an adapter that emits the canonical event, and `Wiring::AdapterFile`. Read
   config-dir variables only through `target`'s `var`, so the suite can isolate them.
2. **Register it** with one line in `ALL`; help, install, completions, status and doctor follow. Use
   `install_notes` for steps the user takes in the harness, `checks` for doctor checks, `since` for hooks that
   need a minimum version, `adapter_parts` for further files and `skill_dir` if skills live elsewhere.
3. **Capabilities.** Set `Caps` to what the harness verifiably delivers, and leave a flag off until an
   evaluation shows it helps. Extend the snapshot test `caps_are_todays`. Name the session variable
   (`session_env` or `pid_env`), how an idle session is woken (`drone_wake`), who folds the answer lines
   (`answer_fold`) and, if it runs sub-agents, `sub_runs`. Leave `declaration_fence` off unless its screen can
   fold only a fenced block.
4. **Normalise** a payload that differs from the canonical event, in `normalise` or the adapter. Borg reads
   `file_path`, `new_string`, `content`, `command`, and `edits[]` for several files. `Value::Null` means "no
   event".
5. **Answer.** Override `answer` if the harness reads another shape, and `continue_stop` for another stop shape,
   which `harness::continues` must then read back.
6. **Conformance.** Command hooks: native payloads in `crates/borg/tests/fixtures/<name>/`. A grouped harness
   gets a CLI test of its own, as `antigravity_cli.rs`. An adapter: a profile in
   `adapters/conformance/conformance.test.ts`.
7. **Docs.** Update the tables and notes on this page, the README's harness table, [Waking a
   session](commands.md#waking-a-session), [Review → fix findings](configuration.md#review--fix-findings) and
   [On screen](delivery.md#on-screen).

## Conformance

One scenario runs for every harness but Antigravity, which has its own suite: install, prompt, read, edit, a
stop that hands a lesson over, its delivery, a stop that asks, a second stop, a correction and the end. The
model is a fake `claude`, so it costs 0 tokens. Assertions follow the `Caps` flags. `sim` runs four profiles to
cover both sides of most flags. No conformance test asks a queen question; only her unit tests cover
`question_dialog`.

```sh
cargo test -p borg-ai --test conformance_cli                    # Claude Code, Codex and sim
cargo test -p borg-ai --test antigravity_cli                    # Antigravity's merge and answers
cargo test -p borg-ai --test display_cli                        # Claude Code's display hook
cargo test -p borg-ai --test stop_shape_cli                     # a stop's questions per harness
cargo test -p borg-web --test drones_api                        # the page's drones and collectives
adapters/codex/smoke.sh                                         # a real codex against a mock model API
cargo build -p borg-ai && node --test adapters/conformance/conformance.test.ts   # omp, opencode 1.x and 2.x
node --test adapters/conformance/declarations.test.ts           # the adapters' copy of the answer fold
node --test adapters/conformance/wake.test.ts                   # the adapters' copy of the wake row's count
```

The TypeScript suite needs a borg binary (`BORG_TEST_BIN`). `scripts/check.sh` runs the suites.

## Metrics and gates

`scripts/arch.sh` measures `crates/borg/src` offline and fails when a gate fails. The tools are lizard,
cargo-coupling and rust-code-analysis-cli; a missing one skips its rows. `ARCH_BASE` sets the commit for its
"before" column. `harness_arch.rs` checks M1 and M2 under `cargo test` too.

| Metric | 0.16.0 | Gate |
|---|---|---|
| M1 harness-name branches outside `harness/` | 0 | 0 |
| M2 files listing harness names outside `harness/` | 0 | 0 |
| M5 dependency cycles through `harness::*` | 0 | 0 |
| M7 max CCN of a function in `harness/` | 10 | ≤ 10 |
| M9 max CCN of the hook's per-event functions | 9 | ≤ 15 |
| M10 functions in `install.rs`, tests aside | 38 | < 40 |

Two places still branch per harness, are reported apart and are a follow-up: `runner.rs` (the CLIs Borg's own
model calls run through; M1 and M2 leave it out) and `assimilate*.rs` (importing other agents' history; M1
leaves it out).
