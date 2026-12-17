# borg for omp (oh-my-pi)

`borg.ts` is an omp extension. It turns omp's events into `borg hook omp <event>` calls and hands borg's answer back to omp. Tested against omp 18.8.5, 18.10.4, 18.15.0 and 19.7.0; a tool call's context needs 18.4.4 or newer.

| omp event | borg event | Notes |
|---|---|---|
| `input` (interactive, RPC) | `prompt` | The engineer's raw text. `/commands` and `!shell` lines are skipped: omp emits `input` before handling them. borg's context for the prompt (a queen question) joins the turn at `before_agent_start` as a hidden custom message. |
| `before_agent_start` | `prompt` | Used until an `input` arrives, because `omp -p` emits no `input`, and for a `/command` that starts an agent run (its expansion). borg's own questions are skipped. |
| `tool_call` | `pre_tool` | A drone paused by `borg pause` gets `{block: true, reason}`; anything else (or no answer within 2 s) lets the call run. |
| `tool_result` | `post_tool` / `post_tool_failure` | A failure passes the result text as `error`. Tool names map to Claude's (`bash` → `Bash`, `find` → `Glob`, …), and so do the input keys of a read, write or edit: `path` → `file_path`, an edit's patch → `new_string` (its files, from the patch headers, → `file_path`). borg's context for a successful call (waiting graded lessons, messages) is returned as `additionalContext`: omp 18.4.4 and newer show it to the model before its next step as a hidden message and leave the tool output as it is. Older omp ignores it, and the text is lost. |
| `tool_approval_resolved`, denied by the user | `post_tool_failure` | `error` is omp's own text, `Tool call denied by user: <tool>`. |
| `session_stop` | `stop` | borg's `{"decision":"block","reason"}` goes straight back to omp. omp then continues the turn with the reason and sets `stop_hook_active` for the next stop, so you get one round of questions per turn. omp gives the handler a fixed 30 s, so borg's stop budget for omp is 28 s, which the extension passes on as `BORG_STOP_BUDGET_MS`: borg gives its model call what is left but 3 s (at most 25 s). If omp gives up on the handler anyway, the extension kills borg. |
| `agent_end` whose last assistant message was aborted (Esc) | `halted` | Only for a session that listens: no stop follows an abort, so borg hears here that the engineer's turn is over and wakes go in again. |
| `session_shutdown` | `end` | borg starts `borg learn --session` in the background. The session's waiter, if one runs, is stopped. |

**Listening sessions.** After the model runs `borg listen` (omp gives the command `PI_SESSION_ID`, so it opts this session in), the extension starts the session's waiter, `borg listen --stream --session <id> --dir <cwd>`, as soon as the `tool_result` shows `[borg listen] This session listens`. A stop whose answer carries `"listen": true` (the session listens and no waiter runs) starts it too. The waiter costs no tokens and holds wakes off while the engineer's turn runs. Each `{"wake": text, "n": count, "ids": [...]}` line goes in with `pi.sendMessage({customType: "borg-listen", content, display: true}, {deliverAs: "nextTurn", triggerTurn: true})`, which starts a turn on an idle session. A wake that arrives while omp runs a turn of the session (from its prompt or tool call to its last `agent_end`, or a stop that does not block) is held until that turn ends, and dropped once the turn's hooks handed the model every message it names (borg's answer names them, `"shown_ids"`), over one hook or several, and one that comes after they did is dropped as it comes, so no turn is spent on messages the model has read. A steer's context, kept for the next agent start or tool result, drops nothing before it goes in, and an older borg's answer, which names none, drops nothing: its wake goes in. The extension answers each wake on the waiter's stdin: `{"sent": ids}`, or `{"failed": ids}` when omp refused it; the waiter then wakes the session again for those messages 10 s later, doubling up to 5 minutes. The wake names only who sent what kind; the hooks then show the messages themselves. An `{"end"}` line ends the waiter until the next `"listen": true`. `borg listen --off` in the session and the session's end stop it.

**Budgets.** How long each handler waits for borg before it fails open, and how much of a shell call's output borg gets, are borg's (`BUDGETS` in `crates/borg/src/harness/omp.rs`): the extension asks for them with its events until an answer carries them, and uses its own copy, the same values, until then. The prompt and a tool call's end wait 5 s, a tool call 2 s, the stop 28 s and the session's end 1.5 s (omp's own 2 s limit less a margin); borg gets the last 4,000 characters of a shell call's output.

An omp denial carries no words: the approval dialog only offers Approve and Deny. borg remembers the denied call, and the engineer's next prompt becomes the correction (`learn::denied`). omp, unlike Claude, lets the model carry on after a denial, so the wait ends at the next successful tool call or at the end of the session. A plan refined with "Refine plan" arrives as an ordinary prompt.

omp writes no Claude transcript, so the work so far that a free hand-over records as its evidence is the turn's tool calls and edits, not the drone's prose.

**On screen.** The extension folds borg's text on omp's screen; the model's text and what borg learns stay as they are, and the session file keeps the wake card as sent, with its ids in `details` (display data omp never sends to the model). Each part is registered only where omp has its API, and each falls back to omp's own drawing:

| What | How it shows | Needs |
|---|---|---|
| A wake card (`borg-listen`) | One dim row, `◈ borg: 2 messages  (ctrl+o)`, counted from the ids the wake names (the extension puts them in the card's `details`, which omp never sends to the model), never from its text. A detached check's questions count one per `L@<check>:<lesson>` id: `◈ borg: 1 message and 2 questions  (ctrl+o)`, or `◈ borg: 2 questions  (ctrl+o)` alone; a wake from an older waiter, which names no ids, is `◈ borg: messages`. A card without the ids (one an older extension sent) shows its first line. Ctrl+O shows the whole card. | `registerMessageRenderer`, no setting |
| The agent's declaration lines (`<id>: applies` or `skip`) | Each run of them becomes one line, `borg · 3 answered (1 applies)`, by the same grammar as Claude Code's fold (`crates/borg/tests/fixtures/declarations.txt`). While the reply streams, its last line is drawn as it is. | omp 18.14.0 or newer, and omp's setting `extensionRenderers.assistantText` |
| A tool call borg refused (a pause, a taken hand-off) | One row, `borg refused bash: This session is paused by …`. Ctrl+O shows the whole card. | omp 18.17.0 or newer, and omp's setting `extensionRenderers.transcriptPresenters` |
| The footer | `borg · listening · 1 message waiting · 3 read`: whether the session listens, the messages its held wakes name, and the messages borg's answers showed the model. Messages only: borg's questions, and the question ids a wake names beside its messages (`L@<check>:<lesson>`), are not counted. | omp's UI (`ctx.hasUI`) |

Both settings are off by default, and an extension cannot switch them on: `omp config set extensionRenderers.assistantText true` and `omp config set extensionRenderers.transcriptPresenters true` do. `borg doctor` says which ones are on, as `omp config get` answers for the agent dir the adapter is installed in. Limits:

- Ctrl+O does not bring the folded declaration lines back; the session file and omp's exports keep them.
- A refused call from before omp restarted (`omp -c`) shows its full card: the extension remembers only the calls it refused itself.

The extension fails open. If the borg binary is missing, crashes, times out or prints something it cannot read, the extension does nothing. It looks for borg in `$BORG_BIN`, then on `PATH`.

## Install

`borg install omp` shows what it would write; `borg install omp --apply` copies the adapter (built into the binary) to `~/.omp/agent/extensions/borg.ts`, with a backup of anything it replaces. `borg uninstall omp --apply` removes it again, `borg doctor` checks the wiring. By hand:

```sh
cargo install borg-ai --locked              # or --path crates/borg, target/release/borg on PATH, or BORG_BIN
mkdir -p ~/.omp/agent/extensions
ln -s "$PWD/adapters/omp/borg.ts" ~/.omp/agent/extensions/borg.ts
```

Other ways to load it:

- For one project: put it in `<project>/.omp/extensions/borg.ts`.
- For one run: `omp -e adapters/omp/borg.ts`.
- If you set `PI_CODING_AGENT_DIR`, user extensions live in `$PI_CODING_AGENT_DIR/extensions`.

The `BORG_*` variables are listed in [Environment variables](../../docs/configuration.md#environment-variables). Set `BORG_LEARN=off` for eval drones.

## Reasoning on demand: `borg why`

When a session lands commits, borg keeps the drone's redacted reasoning as a git note
(`refs/notes/borg`, never pushed). Ask for it when you need it; nothing injects it, so it costs no
tokens until someone asks:

```sh
borg why src/login.rs:40-60   # blame the span: each commit, its task and proposal, linked lessons
borg why 3f2a9c1              # one commit
borg why src/login.rs --full --json
```

If the repo lacks the note, `borg why` uses the copy the collective's store holds (replicated from
peers). It prints nothing in a repo that belongs to no collective, and shows a private collective's
note only inside that collective.

## Tests

```sh
cargo build -p borg-ai
node --test adapters/omp/borg.test.ts   # contract test: omp-shaped events -> adapter -> real `borg hook omp`
node --test adapters/conformance/declarations.test.ts   # the adapter's copy of the declaration fold is the reference's
node --test adapters/conformance/wake.test.ts   # the adapter's copy of the wake row's count is the reference's
node --test adapters/conformance/conformance.test.ts   # the installed adapter through the harness conformance scenario
adapters/omp/smoke/smoke.sh < /dev/null # one real headless omp run (temp HOME and agent dir, local mock model, no tokens)
```
