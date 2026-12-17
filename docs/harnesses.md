# Harnesses

[← README](../README.md)

A **harness** is the coding agent a drone runs in: Claude Code, omp (oh-my-pi), opencode, the Codex CLI
or Antigravity (App, CLI `agy` and IDE). Borg supports each one through a single Rust trait and a
capability table. A conformance suite checks every Claude-shaped harness against the same scenario
(Antigravity has a suite of its own), and a set of measured gates keeps the abstraction honest.

- [How a harness plugs in](#how-a-harness-plugs-in)
- [Capabilities](#capabilities)
- [Codex notes](#codex-notes)
- [Antigravity notes](#antigravity-notes)
- [Not supported: Freehand](#not-supported-freehand)
- [Adding a harness](#adding-a-harness)
- [Conformance](#conformance)
- [Metrics and gates](#metrics-and-gates)

## How a harness plugs in

Every harness sends Borg one canonical, Claude-shaped hook event, and the core answers it Claude-shaped.
Claude Code's command hooks speak that shape natively, and so do Codex's, but for its patch tool, which
`normalise` turns into an edit. Antigravity's command hooks speak their own: `normalise` makes its
payload canonical and `answer` writes borg's answer the way it reads it (one JSON object on stdout). For
omp and opencode, a TypeScript adapter (`adapters/<harness>/borg.ts`) translates in both directions. So
in the core, harnesses differ only in data, and that data lives in `crates/borg/src/harness/`:

```rust
pub trait Harness: Sync {
    fn name(&self) -> &'static str;          // `borg hook <name>`, `borg install <name>`, BORG_HARNESS
    fn caps(&self) -> Caps;                  // what reaches its model, and when
    fn wiring(&self) -> Wiring;              // CommandHooks { events, timeouts, rewake, retired, through_links, shape: Claude | Grouped(group) } | AdapterFile { source }
    fn target(&self, home: &Path, var: &dyn Fn(&str) -> Option<PathBuf>) -> PathBuf; // the config file install writes
    fn probe(&self) -> Probe;                // what `borg doctor` asks its CLI
    fn hidden(&self) -> bool { false }       // the simulated harness
    fn normalise(&self, raw: Value) -> Value { raw }                       // native payload -> canonical event
    fn checks(&self, target: &Path) -> Vec<(Level, String)> { vec![] }     // doctor checks of its own (e.g. hook trust)
    fn install_notes(&self) -> Vec<String> { vec![] }                      // steps install asks of the engineer
    fn sub_runs(&self, home: &Path, session: Option<&str>, since: Option<i64>) -> Vec<Run> { vec![] } // its sub-agent runs, for review → fix
    fn session_log(&self, home: &Path, session: &str, input: &Value) -> Option<PathBuf> { None }  // its own transcript, for the turn-end sweep
    fn budgets(&self) -> Option<Budgets> { None }                          // an adapter's wait per event
    fn skill_dir(&self, target: &Path) -> Option<PathBuf> { /* skills/borg beside its config */ }
    fn answer(&self, event: &str, out: Value) -> Answer { /* `out` as one JSON line, exit 0 */ } // what borg hook writes to stdout (always exit 0)
    fn adapter_parts(&self) -> &'static [AdapterPart] { &[] }             // files copied beside an AdapterFile, each with its minimum CLI version (opencode's TUI plugin)
    fn since(&self) -> &'static [(&'static str, Version)] { &[] }         // hooks that need a minimum CLI version (Claude Code's display)
    fn continue_stop(&self, reason: String, ev: &Value) -> Value { block(reason) } // a stop answer that continues the turn
}

pub static ALL: &[&dyn Harness] = &[&claude::Claude, &omp::Omp, &opencode::Opencode, &codex::Codex, &antigravity::Antigravity, &sim::Sim];
```

| File | What |
|---|---|
| `harness/mod.rs` | The trait, `Caps`, `AnswerFold`, `DroneWake`, `Transcript`, `Wiring`, `Shape`, `Answer`, `Probe`, `Run`, `SubAgent`, `ALL`, `by_name`, `env_sessions` and `innermost` (which session runs this shell), the transcript-or-event readers keyed on `Caps::transcript`: `work_so_far` (a free delivery's evidence), `last_message` (the drone's last message, whole) and `plan` (what the queen and the experts read), and the stop's two shapes: `block` (the one every writer spells) and `continues` (the one reader of "this stop continues the turn") |
| `harness/wiring.rs` | The generic command-hook merge: install, uninstall and status for any `CommandHooks` harness, in each file shape (`Shape`: Claude, grouped). Each hook runs `<borg> hook <harness> <event>`. A hook with a minimum CLI version (`since`) is written only for a CLI that meets it, and removed otherwise |
| `harness/version.rs` | A CLI's release version (`2.1.163`): parsed from `--version` and from a transcript, compared by `meets`. An unknown version meets no gate |
| `harness/display.rs` | `borg hook <harness> display`, for a harness whose `answer_fold` is `DisplayHook` (Claude Code's `MessageDisplay`): folds the drone's answer lines on screen ([On screen](delivery.md#on-screen)) |
| `harness/claude.rs`, `omp.rs`, `opencode.rs`, `codex.rs`, `antigravity.rs` | One harness each: event table or compiled-in adapter, config path, capabilities, doctor probe, the reader of its sub-agent runs ([Review → fix findings](configuration.md#review--fix-findings)), and where its own transcripts are (`session_log`, [The harness's own transcript](#the-harnesss-own-transcript)). Claude's transcript readers are in `claude.rs`; Codex's patch-to-edit `normalise` and its hook-trust check for `borg doctor` are in `codex.rs`; Antigravity's `normalise`, `answer` and where its transcripts are in `antigravity.rs` |
| `harness/sim.rs` | The simulated harness, used by the conformance suite. It is hidden from help, completions, `all`, status and doctor, and `borg install sim` and `borg hook sim …` know it only with `BORG_TEST_HARNESS` set, as the suites run them |
| `hook.rs` | The shared hook handler, `hook::dispatch(h, event, input)`, with one function per event |
| `procs.rs` | The process walk (`ancestry`) that tells a harness started inside another's shell from the outer one |
| `install.rs` | Plan, apply, diff, backup, status and doctor, generic over `&dyn Harness`; `install/writes.rs` is the write step (each file planned again right before it is written, what lands is that plan, and the line says when it differs from the plan shown or why the file is left alone). `install/own.rs` names a harness's files borg copies whole (the adapter, its parts, the skill): `borg install` and `borg setup` tidy by that one list, and setup's plan shows each such new or removed file as one line |

The rest of the core asks a harness for its `Caps`, its wiring or one of its methods, and never compares
its name. `crates/borg/tests/harness_arch.rs` enforces this rule.

`borg hook <name> <event>` with an unknown name fails open: it prints nothing and exits 0. So does any
error. An answer always exits 0, a refusal too: the refusal is in its text. (Claude Code's background
`wait` hook is no answer: it exits 2 only to wake the session.) A panic writes nothing to stderr and
still gives the harness its own empty answer (Antigravity's `{}`).

## Capabilities

Each flag gates one behaviour of the core. A unit test (`caps_are_todays` in `harness/mod.rs`) pins
the flags. A flag changes only as a product decision with an evaluation behind it, never as a side
effect of a refactor.

| `Caps` field | Gates | Claude Code | omp | opencode 1.x / 2.x | Codex CLI | Antigravity |
|---|---|---|---|---|---|---|
| `prompt_context` | Context returned at a prompt reaches the model | yes | yes (hidden custom message) | yes (synthetic part / `session.synthetic`) | yes (a developer message in the next request) | yes (`injectSteps` in the answer to a turn's first `PreInvocation`) |
| `tool_context` | Context after a tool call reaches the model before its next step (waiting hand-overs, messages) | yes | yes (omp ≥ 18.4.4) | yes (appended to the output / steered in) | yes (a developer message in the next request; in code mode after the whole `exec` script) | no: `PostToolUse` can only overwrite a result |
| `early_delivery` | A prompt or touch naming a lesson's scope gets that scope's lessons at once | yes | no | no | no | yes, at the prompt (no tool context) |
| `question_dialog` | A queen question uses the AskUserQuestion dialog (otherwise it is asked inline) | yes | no | no | no | no |
| `transcript` | Where the turn's work and the last message come from | Claude JSONL | none: the tool calls the hook logs (`.turn`) | none | none: `transcript_path` is a Codex rollout and is dropped | none: `transcriptPath` is Antigravity's own JSONL, kept aside for the sweep |
| `deny_capture` | `post_tool_failure` carries the engineer's denials, which become episodes (otherwise the event is ignored); the transcript sweep catches what it misses (below) | yes, though since 2.1.312 Claude Code sends no `PostToolUseFailure` for a rejection | yes (synthesised) | yes (canonicalised) | no: Codex has no failure event and records no rejection | no: no failure event; the transcript replay reads the refusals |
| `sends_pid` | A drone whose process is gone reads as ended (otherwise an event's `pid` is dropped) | no | yes | yes | no | no |
| `session_env` | The variable the harness sets to its session's id in every command its model runs, so `borg listen`, `tell` and `inbox` know the session | `CLAUDE_CODE_SESSION_ID` | `PI_SESSION_ID` | none: the shell gets no session id, so the plugin binds the session itself | `CODEX_THREAD_ID` | `ANTIGRAVITY_CONVERSATION_ID` |
| `pid_env` | For a harness without `session_env`: the variable that carries its pid, which its events carry too, so presence names the session | none | none | `OPENCODE_PID` | none | none |
| `drone_wake` | How a listening idle session is woken ([Waking a session](commands.md#waking-a-session)) | `Rewake`: a background Stop hook (`asyncRewake`) runs `borg listen --rewake`, whose exit code 2 starts the next turn | `Plugin`: the adapter runs `borg listen --stream` | `Plugin`, as omp | `Queue`: a detached `borg listen --queue` runs `codex queue` | `None`: nothing wakes an idle session, and the stop starts no waiter |
| `stop_budget` | The stop's budget when `BORG_STOP_BUDGET_MS` is unset: the stop's model call and the expert drone keep inside it | none | 28 s: omp's fixed 30 s handler limit less 2 s for the adapter | 90 s, borg's stop timeout (opencode sets no limit) | 90 s, the Stop hook's timeout | 90 s, the Stop hook's timeout |
| `context_chars` | The characters of context one hook answer may inject and have arrive whole, shared by everything that event delivers (messages, lessons) | 10,000: Claude Code saves a longer `additionalContext` to a file and gives the model a preview (2.1.312) | 10,000, the guard: omp injects it whole, with no limit of its own (18.13.1) | 10,000, the guard: no limit of its own (1.19.0; 2.x not measured) | 10,000: Codex's default `additionalContextLimit`; a longer one is cut to its head and tail (0.153.2) | 10,000, the guard: Antigravity documents no limit |
| `answer_fold` | What folds the drone's answer lines on its screen ([On screen](delivery.md#on-screen)); display only. `borg hook <harness> display` folds only for a `DisplayHook` harness and answers nothing for any other | `DisplayHook`: `borg hook claude display`, its `MessageDisplay` hook (2.1.152 and later) | `Adapter`: the adapter's renderers (the reply fold needs 18.14.0 and one of omp's settings) | `Adapter`: the plugin's labelled sends; on 2.4.0 and later the TUI plugin's `borg` code-block renderer | `None`: no display-only hook | `None` |
| `declaration_fence` | borg's questions ask for the answer lines inside a code block fenced ```` ```borg ````, wherever they reach the model: at the stop (the conscience's and the queen's), with the next prompt or tool call (a detached check's), and in a `borg listen` wake (`conscience::render_for` and `render_late_for`, each caller passing its harness's flag). The one change to the model's text the folds make | no | no | yes | no | no |

omp and opencode already have a channel for early delivery. It stays off until an evaluation shows they
help. Antigravity's is on, as Claude Code's, with no evaluation of its own behind it. Standing lessons
(ratified constraints) are exempt: they are no ranking guess, so they arrive early on every harness whose
`prompt_context` or `tool_context` takes them (hook.rs `early`).

Where a harness sets no context limit, the guard is the strictest limit another harness sets
(`CONTEXT_GUARD`), so one event, a flood of messages or a long pool of lessons, cannot fill the model's
context. A message longer than what an event has left shows its head and `borg inbox --show <id>`.

**Budgets for adapters.** How long an adapter waits for borg at each event before it fails open, and
how much of a shell call's output it sends (`tail_chars`, 4,000), are borg's: `Budgets` in
`harness/omp.rs` and `harness/opencode.rs`. An adapter sends `"budgets": true` with its events until an
answer carried `"budgets"` (`prompt_ms`, `pre_ms`, `post_ms`, `stop_ms`, `end_ms`, `tail_chars`); its own
copy is only the fallback before that, and a test keeps the two equal. The adapter passes `stop_ms` on
as `BORG_STOP_BUDGET_MS`.

| Budget | omp | opencode |
|---|---|---|
| prompt | 5 s | 5 s |
| before a tool call | 2 s | 2 s |
| after a tool call | 5 s | 2 s |
| stop | 28 s | 90 s |
| session end | 1.5 s (omp's 2 s limit less 0.5 s) | 90 s |

An answer that showed messages names them (`"shown_ids"`; it gives no count). An adapter drops a held
wake only once its turn's hooks handed the model every message the wake names, by those ids: one event
may show a newer message and leave the wake's. The ids add up over the turn's hooks, so a wake whose
messages borg showed over several is dropped too, and one that arrives after they were handed over is
dropped as it arrives. The wake goes when that context reaches the model, not when borg answers, so an
answer kept for a later call (opencode's that came after its call's budget, omp's to a steer, kept for
the next agent start or tool result) drops nothing until that call carries it. An answer that names none
(an older borg's) drops nothing, and a wake that names none (an older waiter's) is never dropped. Only
the adapters get that key: a `CommandHooks` harness (Claude Code, Codex, Antigravity) parses
the answer itself and never gets it.

With no budget at all, the expert drone keeps inside 60 s and the model call inside the model's own
limit. The 60 s is Claude Code's old command-hook default, so a Stop hook installed without a `timeout`
on an older Claude Code is never cut off. `borg install` now gives Claude Code's Stop hook 90 s. A
`CommandHooks` harness gives any event's hook its own `timeout` (`timeouts`, canonical event → seconds);
Claude Code's table names the stop only; Codex's and Antigravity's name every event. Hooks an older borg
installed and this one does not (`retired`: Claude Code's `SessionStart`, which served the hive up to
0.3) are removed at install and uninstall alike.

**A hook or a file that needs a newer CLI.** `since` names the canonical events whose hook a CLI has
only from some version on: Claude Code's `display` (`MessageDisplay`) from 2.1.152, since 2.1.150 opens a
blocking "Settings Warning" dialog for an event it does not know. An adapter part carries the same gate
(`AdapterPart::since`): opencode's TUI plugin from 2.4.0 (`opencode::TUI_SINCE`), the first release whose
code-block renderers get the block's text. `borg install` and `borg setup` ask the CLI's `--version`
once, and only for a harness with such a gate, and write such a hook or part only when the CLI meets the
version, through one function (`version::meets`). A CLI that is missing, silent or names no version meets
none, so the hook or part is left out, and a reinstall after a downgrade takes this borg's out.
Uninstall always removes them (a part only when it is this borg's) and asks no CLI. `borg status` never asks the CLI: it counts such a hook
once it is wired and never calls it missing. `borg doctor` asks, and warns about a hook or part
installed on a CLI that does not meet it and about one missing on a CLI that does. Each warning names
the step that clears it, which is what install does there (`parts::gate_check`): a part of another
text is replaced on a CLI that meets it, and left alone on one that does not, so doctor says to remove
it by hand.

**A stop that continues the turn.** Every writer of such an answer (the conscience's and the queen's
questions, the experts' `expert_route::merge`, `BORG_CRITIC`) writes the canonical block,
`{"decision":"block","reason"}` (`harness::block`). hook.rs `main` passes each stop answer that continues
the turn through `continue_stop` once, before anything else reads it. The default keeps the block, which
every harness's hook or adapter takes. Claude Code's, from 2.1.163 on, answers
`{"hookSpecificOutput":{"hookEventName":"Stop","additionalContext":reason}}` instead: a neutral row in
place of the red `Stop hook error`, and the same one round ([On screen](delivery.md#on-screen)). It
keeps the block for a `reason` over `CONTEXT_CHARS` (10,000) UTF-16 code units, as Claude Code's
JavaScript `length` counts them (a character outside the Basic Multilingual Plane, such as most emoji, counts two), which Claude Code
would save to a file and show the model as a preview, and when the session's transcript names no version it reads
(`claude::transcript_version`: the newest line that names one, of any type, read once with no wait).
After a downgrade below 2.1.163, resuming a session a newer CLI wrote can lose that one round (a limit
in [On screen](delivery.md#on-screen)).
Every reader that counts a stop as the turn's round (`listen::blocks`, the experts' `merge`, borg-eval's
replay, the CLI tests through `tests/common`'s `round` and `no_round`) asks `harness::continues`, which
reads either shape; none matches a shape on its own. Only a test that pins a shape (`stop_shape_cli`, the
writers' unit tests) spells it. `harness_arch`'s `no_test_reads_a_stop_answer_by_its_shape` fails on any
other file under `crates/borg/tests` that spells the block's literal, checks `round(..).is_none()` (which
a garbled answer passes), or reads the top-level `reason` or `decision` of an answer it can name: a
`serde_json::from_str` over a value named `out` or `stdout` (`r.out` too), read in place or bound by a
`let`, or a `let` of a call to a function of the same file that returns a `Value` parsed so. A "no round"
check asks `no_round`: empty output, or JSON that continues no round, from a hook that exited 0.
`harness_arch`'s `every_hook_run_in_the_tests_checks_its_exit` holds the exit part, since a hook fails
open with exit 0 and a crash's empty output would pass for "nothing to say". Under `crates/borg/tests`,
comments aside, it fails on:

- a hook run that no assertion of an exit reaches. A run is a line that spells a `["hook", …]` argument;
  in a function that returns the running `Child`, each line that calls that function is the run instead.
  It is reached when a line of the function it is in, or of a function of the same file that the line
  calls, asserts an exit (`assert` with `.status`, `.success()`, `.code()` or `code`);
- a `let (…, _)` that drops the last element of a run's result, where the tests' runners that return a
  tuple put the exit: the run spelled on that line, a `let` array that holds the argument, or a call of a
  closure that spells it and asserts nothing on its line;
- a statement that drops the whole result of such a closure.

It reads lines, not code. A hook argument spelled any other way (`.arg("hook")`, a `const`, a
parameter) it does not see, nor a result passed on through any other variable; an assertion in another
file's helper does not count for a run spelled here (`tests/common`'s `borg_as` spells and asserts its
own), and one assertion of an exit anywhere in a function counts for every run in it.

| Wiring | Harness | Installs |
|---|---|---|
| `CommandHooks` | Claude Code | Hook groups merged into `~/.claude/settings.json` (`$CLAUDE_CONFIG_DIR`), written through a symlink; Stop gets two, the stop and the background waiter (`wait`, `asyncRewake`); `MessageDisplay` (`display`) only for a Claude Code 2.1.152 or later |
| `AdapterFile` | omp | `~/.omp/agent/extensions/borg.ts` (`$PI_CODING_AGENT_DIR/extensions`) |
| `AdapterFile` | opencode | `~/.config/opencode/plugins/borg.ts` (`$OPENCODE_CONFIG_DIR`, `$XDG_CONFIG_HOME/opencode`), and its part (`adapter_parts`) `plugins/borg-tui/tui.tsx`, the TUI plugin, only for an opencode 2.4.0 or later. Install on an older opencode, and uninstall on any, remove the part only when it is this borg's, then its directory once empty |
| `CommandHooks` | Codex CLI | Hook groups appended to `~/.codex/hooks.json` (`$CODEX_HOME`), written through a symlink, each with its own timeout |
| `CommandHooks`, `Shape::Grouped("borg")` | Antigravity | borg's own group `"borg"` in the global `~/.gemini/config/hooks.json` (App, CLI and IDE share it; no variable moves it), written through a symlink: `PreToolUse` and `PostToolUse` as matcher groups (`{"matcher": "", "hooks": [...]}`), `SessionStart`, `PreInvocation` and `Stop` as lists of handlers, each with its own `timeout`. Install writes the group whole (keeping an `"enabled": false` you set: `switched off`) and takes borg's commands out of every other group; uninstall removes borg's commands from every group, and your hooks stay. A `borg` group holding a hook of yours is refused |
| `CommandHooks` | sim (hidden) | `~/.sim/hooks.json`; capabilities from `BORG_SIM_CAPS` |

## The harness's own transcript

A hook can go quiet when a harness changes: since Claude Code 2.1.312 a rejected tool call no longer
reaches `PostToolUseFailure`, while the transcript still names the engineer's words. The transcript is
the durable record, and it also holds the engineer's answers to the agent's own questions, which no hook
sees. Borg reads it at three moments (sweep.rs; `BORG_TRANSCRIPT_CAPTURE=off` turns them off):

- **Turn end** (`stop`), Claude Code, omp, Codex and Antigravity: only what the turn added, from the offset kept in
  `<state>/<session>.swept` (with a hash of the 64 bytes before it, and where the reader stood, so a
  tool call and its result read in different turns still pair). A transcript that did not grow costs
  one stat. A file that shrank or changed is read again; the dedupe keeps that safe.
- **Session end** (`borg learn --session`, before it learns): the whole transcript, on every harness
  with a session-end event; opencode's through its CLI export, which is too slow for a hook. Antigravity
  has none: its sessions settle in the idle sweep below.
- **Every `borg learn`**: a session whose transcript grew since its last sweep and has been quiet for a
  day (`outcome::IDLE_MS`) is swept, and its episodes are learned; a session never ended no longer
  keeps them waiting. It looks in every collective's state, but only for sessions swept once: a
  session never swept (open since before 0.7.2) is read at its end or by `borg assimilate`. An
  Antigravity session is swept at each turn end, so the first `borg learn` after it has
  been quiet for a day learns it (another harness's session end starts one, or run it yourself). That
  `borg learn` also gives each such session the session-end judge, in the store of its own collective,
  with that store's lessons and state: every store whose last settle (`outcomes.settle` beside its
  outcome log) says a session may be idle by now, not only the one it was started for. Every other
  command that settles a store's idle sessions (`borg assimilate --apply`, `borg setup`'s import,
  review→fix) judges them the same way first.

Episodes are only appended, through one dedupe (learn.rs `Known`): the same id, the same words in the
same session as an episode no transcript named by its call (so the hook's capture and the
transcript's are one episode, while two tool calls with the same words stay two; an answer matches by
its id alone), or a prompt of the same session within 5 seconds. The sweep never settles an outcome. `borg assimilate` reads the same
transcripts for the past. Each module knows where its harness keeps them (`session_log`, `projects`,
`sessions`, `data_dir`, `brains`, honouring `CLAUDE_CONFIG_DIR`, `PI_CODING_AGENT_DIR`, `CODEX_HOME`,
`XDG_DATA_HOME` and `ANTIGRAVITY_APP_DATA_DIR`); assimilate.rs knows how to read them:

| | Claude Code | omp | opencode | Codex | Antigravity |
|---|---|---|---|---|---|
| Read at | turn end (`transcript_path`), session end | turn end (the session file by id), session end | session end (CLI export) | turn end (the rollout by thread id), session end | turn end (`transcriptPath`, else the conversation's `transcript_full.jsonl` under a `brain` directory), idle |
| Rejection with words | `tool_result` "…the user said:\n<words>" | none: denials are wordless, the next prompt is the reason | 1.x feedback error, 2.x `permission.rejected` message | none: no rejection is recorded at all | a `GENERIC` step with status `ERROR`, "tool call denied by pre-tool hook: <reason>", from a hook of yours (borg's own pause and fence refusals, `[borg] …`, are none). Wordless, the next prompt is the reason, in three recorded shapes: your No at the permission prompt for a command, an `ERROR` whose first line is `permission check failed for unsandboxed "<command>": user denied permission to run command:`, after which Antigravity cancels the batch's other calls (one `PLANNER_RESPONSE`'s `tool_calls`) and interrupts the turn (agy 1.5.32 TUI); headless mode's auto-deny of a read outside the workspace, an `ERROR` `permission check failed for read_file "<path>": user denied permission for read_file(<path>)`, then `CANCELED` siblings (agy 1.5.32); headless mode's auto-deny of a command, a bare `CANCELED` (agy 1.5.31). Every `ERROR` ends its batch. A hook's refusal is an episode and its batch's refusal; a recorded denial is a refusal unless its batch already had its refusal (a hook's, an earlier recorded denial, or a cancel that was its batch's first end), so one after a plain failure still is; a `CANCELED` is one only as its batch's first end (no `ERROR` or `CANCELED` ended the batch before it), and the `CANCELED` steps after a batch's end are Antigravity's own: nobody's refusal and no failed call. Any other `ERROR` (a plain failure, a permission error in another wording) is a failed call, never a refusal |
| Answer to the agent's question | `AskUserQuestion` result, `toolUseResult.answers` and notes | `ask` result `details` (`selectedOptions`, `customInput`, `results`) | `question` result `metadata.answers` (a dismissed question is none) | `request_user_input` output `answers` | the next prompt after a `PLANNER_RESPONSE` that ends in `?` and calls no tool (its `ask_question` tool is not read) |
| Episode id (`<session8>-T<id>`) | `tool_use_id` | `toolCallId` | part id (1.x), item id (2.x) | `call_id` | the step's `step_index` |
| Version on the episode | each line's `version` | `runtime.version` | 1.x session `version`; 2.x none | `session_meta.cli_version` | none |

`borg doctor` notices when capture breaks again: per harness and harness version, it counts the
rejections with words and the answers in the transcripts of the last 14 days (raw lines, not the
replay, with the replay's first-line rule for a rejection) and compares them with the episodes Borg
holds of those sessions. A session counts under the version of its newest mark, so a break at an
update is not hidden by the captures before it. It warns when Borg holds none or under half, naming
the harness version and the first day. When the hook captured no rejection under a version while
the transcript did, it says so: as ok while transcript capture covers it, as a warning when
`BORG_TRANSCRIPT_CAPTURE=off`.
opencode is not counted there: its sessions are read through its CLI only. Antigravity counts its
hooks' refusals with words and no answers (a raw line does not show that the step before it asked).

## Codex notes

What the Codex CLI does differently, measured on 0.153.2 against a local mock of the model API
(`adapters/codex/smoke.sh`, 0 tokens):

- **Trust.** Codex runs a new or changed hook only after the engineer trusts it (`/hooks` in codex, or
  "Trust all" at startup); `codex exec` skips an untrusted hook without a word. The trust covers each
  hook's command and timeout and its position in `hooks.json`, so a new borg path, a changed timeout or
  a hook inserted before borg's needs trusting again. `borg install codex` says so, and `borg doctor`
  asks codex itself (`codex app-server`, `hooks/list`, 3 s at most) which of borg's hooks it would skip.
  Borg never writes that trust: it protects the engineer. Install appends borg's groups after yours
  and never reorders them; a re-install from a new path replaces borg's hook where it stands. Uninstall
  removes them, which moves a hook of yours that came after them up a position, and codex then asks you
  to trust it again.
- **Edits.** `apply_patch` reaches the hook as a patch. `normalise` makes it an `Edit`: the first file
  the patch names is `file_path`, its added lines `new_string`, and every further file (a rename's
  `*** Move to:` destination too) goes into `edits[]` with its own `file_path` and `new_string`. The hook
  reads the files in `edits[]` too, so each one lands in `.ctx` and `.edits` (every path before the text,
  which is cut at 600 characters). Presence (`borg top`) shows one file per drone, the first. Relative
  paths are taken from the event's `cwd`.
- **Edits borg does not see.** Codex fires no PostToolUse for a failed `apply_patch`, for `apply_patch`
  run through a shell heredoc (it shows up as a `Bash` PreToolUse only), or for a shell command still
  running when it yields. Such an edit is not in `.edits`; the stop's check still reads the drone's last
  message.
- **Code mode.** Models in code mode run tool calls inside one `exec` script. Each inner call fires its
  own Pre/PostToolUse, but context returned there reaches the model only after the whole script ran.
- **The stop.** A block starts another round in the same turn, and Codex never caps the rounds;
  `stop_hook_active` stays true for every later stop of the turn. Borg answers nothing to a stop with
  `stop_hook_active` set (one round per turn), so it never loops. The stop gets 90 s; Codex's default
  is 600 s.
- **The end.** Codex gives SessionEnd at most 3 s (1 s by default). Borg's `end` only starts `borg learn`
  in the background.
- **Esc.** Codex's `Interrupt` hook (3 s) becomes `halted`: the turn of a listening session ends at
  once, so wakes go in again. Without it, a turn with no stop and a tool call that never ended would
  hold wakes off as long as the session's own tool calls run (10 minutes until it has some).
- **Borg's own calls.** `--ignore-user-config` still loads `$CODEX_HOME/hooks.json`. The `codex:` runner
  passes `-c features.hooks=false`, so its call never runs borg's hooks, and never passes
  `--dangerously-bypass-hook-trust`.

## Antigravity notes

What Antigravity (App, CLI `agy`, IDE) does differently, measured on agy 1.5.31 unless a point names
agy 1.5.32 or says it follows Antigravity's hooks documentation:

- **One file for all three.** Borg's hooks are its group `"borg"` in the global
  `~/.gemini/config/hooks.json`, which the App, the CLI and the IDE read. It loads with no trust step.
  Hooks run with their working directory in `~/.gemini/config`, so borg routes every event by the
  payload's `cwd` (else the first of `workspacePaths`).
- **The prompt.** `PreInvocation` fires before every model call of a turn, numbered by `invocationNum`,
  which a stop's `continue` does not reset. Only the first (`invocationNum` 0) is the engineer's prompt:
  borg sets the turn's task from it and answers it with the context (the transcript replay, not this
  hook, records it). A later one is no event: borg delivers nothing and answers `{}`, and a waiting
  message stays waiting. So a message counts as shown only in the answer to a turn's first call.
  There is no tool context, so messages, hand-overs and a detached check's questions wait for the next
  prompt.
- **The drone's last text.** The payloads carry none. At the first `PreInvocation` and at every `Stop`,
  borg reads the transcript's last 256 KiB (`TAIL_BYTES`) for the newest `PLANNER_RESPONSE` with text:
  it is the event's `last_assistant_message`, so the stop checks it and a prompt's correction is weighed
  against it.
- **Tools.** `run_command` is `Bash`, `edit_file` `Edit` (`Target` the old text, `Replacement` the new),
  `write_file` `Write` and `read_file` `Read`; a relative path is taken from the event's `cwd`. Any other
  tool keeps its name and arguments: a pause or a hand-off fence refuses it too, but an edit through it
  (an MCP tool, say) is not recorded as an edit. `write_file` follows the docs; no call was recorded.
  A command whose result says `Command exited with code N.` with N not 0 is a failed command
  (`Exit code: N`), so a failing test run is seen without a test runner's words; code 0 is a pass.
- **Answers.** Always one JSON object, exit 0 (Antigravity ignores a non-zero exit): context as
  `{"injectSteps": [{"systemMessage": {"systemMessage": "..."}}]}`, a refused tool call as
  `{"decision": "deny", "reason": "..."}` (the model reads "tool call denied by pre-tool hook:
  <reason>"), the stop's questions as `{"decision": "continue", "reason": "..."}`, anything else `{}`.
  Each was obeyed live.
- **The stop.** By default the turn-end check runs detached, as on every harness, and its questions
  come with the next prompt. With `BORG_ASYNC=off` the stop asks them itself: a `continue` runs the turn
  on once, and the next `Stop` has `continuationActive`, which is `stop_hook_active`, so borg asks one
  round per turn. A stop whose `terminationReason` is not `NO_TOOL_CALL` (the engineer cancelled, an
  error, a limit) counts as a second round too: borg never continues a cancelled or failed turn, and the
  turn-end sweep still runs. The Stop hook gets 90 s; Antigravity's own default is 30 s.
- **No session end.** A session's learning settles in the idle sweep of `borg learn`, or of any other
  command that settles idle sessions ([The harness's own transcript](#the-harnesss-own-transcript)), with
  its session-end judge first.
- **Subagents** (from the docs; no subagent payload was recorded). A conversation whose
  `rootConversationId` is another's is that root's session with the subagent as `agent_id`. Only its
  tool calls are events, so a pause or a fence still refuses them, while its prompt and stop are skipped.
- **Capture.** The transcript replay alone records the engineer's prompts, answers and refusals, as for
  Claude Code, omp and opencode, so each reply is one record. Your No at the permission prompt for a
  command (recorded in agy 1.5.32's TUI) is an `ERROR` whose first line is `permission check failed for
  unsandboxed "<command>": user denied permission to run command:`: Antigravity cancels the batch's
  other calls and interrupts the turn, and your next prompt is the refusal's reason; the cancelled
  calls are no refusal. Every `ERROR` ends its batch, so a `CANCELED` after a hook's refusal or a plain
  failure in the same batch is no refusal either (what Antigravity does there is unrecorded: borg
  misses a refusal rather than invent one); a recorded denial after a plain failure is still the
  batch's refusal, but none after the batch's refusal (a hook's, an earlier recorded denial, or a cancel that was its batch's first end); and a
  permission error in any wording but the recorded ones is a failed call. The replay adds the refusals
  of a hook of yours, with their reason; borg's own refusals (`[borg] …`) never become episodes. Open
  tool calls are reset at each `USER_INPUT`, so a call Antigravity never finished cannot shift a later
  refusal onto the wrong tool. An answer is the next prompt after a `PLANNER_RESPONSE` that ends in `?`
  and calls no tool, so a rhetorical question makes the next prompt an answer; the `ask_question` tool
  is not read, as no such record has been seen yet. `borg assimilate` reads every conversation under
  the `brain` directories of the CLI (`~/.gemini/antigravity-cli`), the App (`~/.gemini/antigravity`),
  the IDE (`~/.gemini/antigravity-ide`) and `$ANTIGRAVITY_APP_DATA_DIR`. A
  transcript names no cwd: borg takes it from the app's `cache/last_conversations.json`, which names
  only the last conversation of each workspace, so older conversations count as off. A live turn end
  uses the hook's `cwd` and is not affected.
- **Limit: headless refusals.** Headless mode cannot prompt, so it auto-denies a call that needs
  permission, and borg reads that as a refusal too, its reason the next prompt sent with `agy -c`: a
  read outside the workspace as an `ERROR` `permission check failed for read_file "<path>": user
  denied permission for read_file(<path>)` with the batch's other calls `CANCELED` (agy 1.5.32; its
  live stream showed those other calls `DONE`), a command as a bare `CANCELED` (agy 1.5.31).
- **The session in a shell.** `ANTIGRAVITY_CONVERSATION_ID` is set in the hooks and in every command the
  model runs. An `agy` started from a Claude Code session inherits `CLAUDE_CODE_SESSION_ID` too. When every
  candidate session's harness is among the shell's ancestor processes (Antigravity's named `agy` or
  `antigravity…`), the nearest one decides; otherwise the session whose hooks ran last. Which process
  runs Antigravity's commands was not yet checked live.

## Not supported: Freehand

Borg does not support Freehand. When a hook blocks a call, Freehand's journal records the call and its
time but no result: neither that the call was blocked nor the reason the hook gave. That reason is only
in Freehand's transcript, which has no times and no call id that the journal shares, so a refusal cannot
be matched to its call. Borg learns from the reasons a hook gives for refusing a call, so on Freehand
that learning would be unreliable.

## Adding a harness

1. **Module.** Add `crates/borg/src/harness/<name>.rs` with `impl Harness`. A harness with command hooks
   in Claude's JSON shape needs only an event table (native name → canonical event) and its config path.
   Another file shape is `Shape::Grouped(<group>)` (a top-level object of named groups, borg owning
   one); a new shape is a merge in `wiring.rs`.
   A harness with a plugin API needs an adapter in `adapters/<name>/` that emits the canonical event, and
   `Wiring::AdapterFile { source: include_str!(…) }`. Read a config-dir variable only through `target`'s
   `var`: the conformance suite asks `target` which variables to point outside `--home`.
2. **Register it.** Add one line to `ALL`. Help, `install` usage, completions, `install all`, status and
   doctor all read `ALL`. A step the engineer takes in the harness itself (trusting the hooks, say) is
   `install_notes`; a doctor check of its own (a version too old for a tool call's context, untrusted hooks,
   omp's renderer settings) is
   `checks` (doctor runs it only once the CLI answered `--version`). A hook only newer CLIs have goes in `since`, a file the adapter needs beside it in `adapter_parts`.
   None of these needs a change in `install.rs`.
   A harness that loads skills from somewhere other than `skills/borg` beside its config overrides
   `skill_dir`.
3. **Capabilities.** Set `Caps` to what the harness verifiably delivers. Leave a flag off until an
   evaluation shows it helps. Extend the snapshot in `caps_are_todays`. Name the variable that gives a
   command the session's id (`session_env`, or `pid_env` where the shell gets only a pid) and pick how
   an idle session is woken (`drone_wake`). Where the harness runs sub-agents, `sub_runs` reads them,
   so their review findings are learned from. Say what folds borg's text on its screen (`answer_fold`;
   `None` where it has no display-only hook) and leave `declaration_fence` off unless its screen can
   fold only a fenced block. A stop answer the harness reads in another shape than the block is its
   `continue_stop`, and `harness::continues` must read that shape back.
4. **Normalise.** If the native payload differs from the canonical event (tool names, input keys, a
   transcript in another format), override `normalise` or translate in the adapter. Borg reads
   `file_path`, `new_string`, `content` and `command`, and for an edit of several files `edits[]`
   entries with their own `file_path` and `new_string`. `normalise` returns `Value::Null` for a payload
   that is no event (Antigravity's later model calls of a turn); borg answers it nothing.
5. **Answer.** If the harness reads answers in another shape than Claude Code's, override `answer`: it
   gets the canonical event and borg's Claude-shaped answer and returns what goes to stdout
   (Antigravity's one JSON object). Fail open: an answer always exits 0, a refusal too. A
   harness whose payloads carry no last text of the drone reads it from its transcript in `normalise`
   (Antigravity's `last_assistant_message`).
6. **Conformance.**
   - Command hooks: add `crates/borg/tests/fixtures/<name>/` with the native payloads. The Rust suite
     picks up every Claude-shaped `CommandHooks` harness in `ALL`; a grouped one gets a CLI test of its
     own (`antigravity_cli.rs`) for its merge and answers. A step whose event the harness wires no hook for
     (Codex has no failure event) needs no fixture, and is skipped.
   - Adapter: add a profile to `adapters/conformance/conformance.test.ts`.
7. **Docs.** Add a column to the capability and transcript tables above, a row to the wiring table and
   notes of its own like the ones above (or the adapter's README), add the harness to the README's
   opening paragraph and setup table, and add a row to [Waking a session](commands.md#waking-a-session)
   [Review → fix findings](configuration.md#review--fix-findings) and a column to
   [On screen](delivery.md#on-screen).

## Conformance

One scenario runs for every harness:

1. install
2. prompt
3. read
4. edit
5. stop (one model call; a 2 is handed over free)
6. read (the hand-over is delivered)
7. stop, with a 3 (continues the turn once)
8. stop again
9. correction
10. end

The model is a fake `claude` on `PATH`, so the suite spends 0 tokens. An assertion that depends on a
capability is chosen by the harness's `Caps` flag, never by its name, and asserts the side the flag is
on. The TypeScript suite reads the flags from the harness's module, fails when there is no borg binary
(`BORG_TEST_BIN`; `scripts/check.sh` passes cargo's), and takes the stop's bound from the adapter's own
timeout.

```sh
cargo test -p borg-ai --test conformance_cli                    # Claude Code, Codex and sim: the installed command string, native fixtures
cargo test -p borg-ai --test antigravity_cli                   # the grouped merge and its answers
adapters/codex/smoke.sh                                      # a real codex exec against a mock model API: install, edit, tool context, stop check, block, runner, doctor
cargo build -p borg-ai && node --test adapters/conformance/conformance.test.ts   # omp, opencode 1.x and 2.x: the installed adapter
node --test adapters/conformance/declarations.test.ts          # every adapter's copy of the answer-line fold is the reference's, agrees with the fixture and folds every producer's id
node --test adapters/conformance/wake.test.ts                  # both adapters' copy of the wake row's count is the reference's
cargo test -p borg-ai --test display_cli                       # Claude Code's display hook through the binary; install and doctor against fake CLIs
cargo test -p borg-ai --test stop_shape_cli                    # a stop's questions per harness (opencode's fence, the others' words byte for byte) and Claude Code's stop shape by its transcript's version
cargo test -p borg-web --test drones_api                     # the page's /api/drones and /api/collectives over a seeded store
```

| Area | What it checks |
|---|---|
| Install | A dry run writes nothing and prints a diff. `--apply` writes. A re-run changes nothing. Foreign keys and hooks are kept, with a backup. Status shows `wired:` and doctor shows `ok`. Uninstall removes only borg's entries. `--home` isolates: with `HOME` and every harness's config-dir variable pointing elsewhere, nothing lands outside it. |
| Hooks | An off-repo prompt writes nothing. The prompt is recorded. Touches go to `.ctx`, and an edit's path and text go to `.edits`. A paused drone's tool call is refused. The stop continues the turn once (`harness::continues`: the block, or Claude Code's `additionalContext`), within its budget, and the second round passes; a model slower than the budget (`BORG_STOP_BUDGET_MS`) never holds the stop past it. `end` ends the drone. Garbage input fails open. |
| Turn end | No check runs during the turn (live mode was removed in 0.7.6): an edit leaves no check's files and calls no model. The stop makes the one model call; a 2 it hands over is queued and delivered with the next tool call; without tool context, with the next prompt; with neither, it waits. |
| Web | `borg top --json` shows the drone with its `harness` and its state: working, then waiting, then ended. `/api/drones` and `/api/collectives` show the same. |
| Capabilities | Context at a prompt and after a tool call, early delivery, the transcript source, denials to episodes, and a gone pid, each on both sides. The stop's questions ask for the ```` ```borg ```` block exactly where `declaration_fence` is set (`conformance_cli`). |

`sim` runs four profiles: the default flags (`prompt,tool,deny`), no tool context (`prompt,deny`), no flag
at all, and every flag on. Together they put `prompt_context`, `tool_context`, `early_delivery`,
`transcript`, `deny_capture` and `sends_pid` on both sides from one binary. The real
harnesses add the sides they have. `question_dialog` is the exception: no conformance test asks a queen
question yet, so only the queen's unit tests cover it.

The suite caught one bug: the opencode adapter did not map an edit's `newString`. It also guards the fix
of a bug the research found before the suite existed: the omp adapter passed `edit`/`write` input raw, so
`.edits` had no file path and no patch text. Both are fixed.

## Metrics and gates

`scripts/arch.sh` measures `crates/borg/src` in the working tree and, for the Before column, at the
commit before the trait (`bcebe3c`, or `ARCH_BASE`). A history without that commit (a fresh clone after
the release) has no Before column: the script says so and still runs the gates. The Before and After
values below were measured once, around the trait's release; the 0.16.0 column is the tree with
Antigravity. The script fails when a gate fails. The tools are lizard, cargo-coupling and
rust-code-analysis-cli. They run offline and spend 0 tokens, and the script skips the rows of any tool
that is missing. M1 and M2 need only grep and awk, and `crates/borg/tests/harness_arch.rs` also runs them
under `cargo test`.

| Metric | Before | After | 0.16.0 | Gate |
|---|---|---|---|---|
| M1 harness-name branches outside `harness/` (grep lines; `runner.rs`, `assimilate*.rs` aside) | 15 | 0 | 0 | 0 |
| Branches in the deferred `runner.rs` and `assimilate*.rs` | 12 | 12 | 43 | report |
| M2 files listing harness names outside `harness/` (`runner.rs` aside) | 3 | 0 | 0 | 0 |
| M5 dependency cycles through `harness::*` | – | 0 | 0 | 0 |
| M7 max CCN of a function in `harness/` | – | 9 | 10 | ≤ 10 |
| M9 max CCN of the hook's per-event functions | 45 (`claude_hook`) | 11 | 9 | ≤ 15 |
| M10 functions in `install.rs`, tests aside | 44 | 39 | 38 | < 40 |
| Cognitive complexity of the hook's per-event functions (rca) | 83 | 9 | 9 | report |
| Functions with CCN > 15 in `crates/borg/src` (lizard) | 17 | 15 | 99 | report |
| Functions in `main.rs`, tests aside | 51 | < 30 | < 30 | report |
| cargo-coupling grade / cycle paths | C / 31 | C / 31 | C / 326 | report |

M1 counts a comparison or match arm on a harness's name, and on any enum variant named after a harness
(`Source::Claude =>`, `== Runner::Claude`). It leaves out two files, named in `M1_DEFERRED`
(`harness_arch.rs`) and reported on their own row: `runner.rs` (`Runner`) is a separate table of the CLIs
Borg's own model calls run through, and `assimilate*.rs` imports other agents' history per source.
Folding them into the trait is a follow-up, along with the borg-trace parsers.
