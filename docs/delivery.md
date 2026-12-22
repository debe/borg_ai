# Delivery

[← README](../README.md)

This page belongs to **knowledge and learning**, the first of Borg's three features next to
[messaging](commands.md#messages) and [scheduling](commands.md#local-jobs). It says when a lesson reaches your
agent, how Borg chooses which ones, what that costs, and what you see on screen. How lessons are made is in
[Learning](learning.md).

- [When a lesson arrives](#when-a-lesson-arrives)
- [Which lessons are asked](#which-lessons-are-asked)
- [Context and time limits](#context-and-time-limits)
- [On screen](#on-screen)
- [Live mode (removed in 0.7.6)](#live-mode-removed-in-076)

## When a lesson arrives

| When | What arrives | Cost |
|---|---|---|
| **Early:** your prompt or a file the agent touches names a lesson's topic | The topic's best lessons, by word match, as context. Claude Code, and Antigravity at the prompt only | 0 tokens |
| **After a turn:** a check found lessons that apply | Questions, or free context, with the next prompt or tool call | One model call, about $0.07 (Sonnet, mean of 67 calls) and 10 s in the background |

**Early delivery** gives lessons that score at least half as well as the topic's best match, at most 5 at a
time and 3 deliveries per session. A lesson without a topic comes early only once it is long-term
([Memory](learning.md#memory)), at the first prompt. omp, opencode and Codex don't get it yet, and
Antigravity's has not been evaluated. Ratified constraints are the exception: they arrive early, outside these
limits, on every harness that takes the context ([Saying no](learning.md#saying-no)). `BORG_EARLY=off` turns
early delivery off, constraints included.

**The check after a turn** has two steps:

1. **A free word gate.** If no lesson's words match the turn well enough, nothing more happens. It skipped 78%
   of 1,117 real turn ends. `BORG_PREFILTER` sets its threshold (8.0); `off` always calls the model.
   `BORG_STOP_GATE=edits` calls it only for turns that edited files or changed state.
2. **One model call** grades the lessons that could apply: 3 = certain, 2 = likely, 1 = worth a thought. Borg
   then [chooses](#which-lessons-are-asked) which to ask, which to hand over free and which to leave for
   later.

If the repo maps to a known system, lessons scoped to other systems stay out, even if the conversation names
them ([System map](configuration.md#system-map)).

**Nobody waits for it.** The check runs in the background, and the agent's turn ends at once. The questions
name the turn they are about, and the agent may skip one that later work settled. They also wake an idle
session that listens ([Waking a session](commands.md#waking-a-session)); Antigravity can't be woken.

- One check runs per session. If turns end faster than it works, only the newest waiting one runs next.
- A newer check looks at waiting questions again and drops those that later work settled.
- If the session ends during a check, its questions are not delivered.
- A question is recorded with the channel `live` in the statistics; early and free deliveries as `early` and
  `queued` ([What is counted](statistics.md#what-is-counted)).
- `borg status` shows the call's time limit, the checks that reached it, those replaced or too late, and peak
  memory.

**`BORG_ASYNC=off`** makes the turn end wait for the check instead, and a grade 3 then costs one extra round.

**Did it help?** The same call also judges what was delivered earlier: did the work change on the lesson's
point? The [verdicts](learning.md#outcomes-and-the-usefulness-belief) move each lesson's rank. Free deliveries
alone never pay for a check's call. A random half of the questions is judged without the agent's own `applies`
or `skip` line, to measure how much that line sways the judge.

**At the session's end** `borg learn` judges every delivery that is still open. It splits a long list into
several calls, four at a time, on the checks' model (`BORG_PREDICT_MODEL`). A session with nothing open makes
no call. If a call fails, its lessons stay unjudged, which counts as unknown, never as ignored. A session that
never sent its end is judged when a later `borg learn` settles it as idle. The statistics show each call and
its dollars. `BORG_LEARN=off` or `BORG_PREDICT_MODEL=off` turns this off.

Each call's prompt starts at a budget of 72,000 characters, which Borg adjusts per model to the length at
which it still gives clear verdicts. `borg status` and `borg web` show it. Two settings are for evaluations:
`BORG_END_BUDGET=<chars>` pins the budget, and `BORG_END_WORK` says which part of a longer session is read:

| `BORG_END_WORK` | Reads |
|---|---|
| `ends` (default) | Half right after the earliest delivery, half from the session's end |
| `after` | From the earliest delivery on |
| `newest` | The session's end |

## Which lessons are asked

Each lesson that applies takes one route:

- **Asked:** a question the agent answers with `applies` or `skip`.
- **Free:** context with the next prompt or tool call.
- **Not now:** it stays eligible for a later check.

The goal is to avoid mistakes. Borg sets no cost limit here.

**The fixed rule** is the reference and the way back (`BORG_SELECT=fixed`):

| The check found | Asked | Free |
|---|---|---|
| A grade 3 | Every 3 and 2, and 1s while there are fewer than 10 lessons | None |
| No grade 3 | None | The 2s, then the 1s, at most 10 |

A lesson the session already had may be asked again, but is never handed over free again.

**The learned policy** is the default. It estimates from logged outcomes what each route is worth and leaves
the fixed rule only where the outcomes show a gain, apart from the experiments below. A new store therefore
decides as the fixed rule does. The model is refitted at the end of every `borg learn`, never in a hook. Its
limits:

- **A gate** lets it risk at most 10% of the fixed rule's own estimated value while it learns. The
  collective's `risk` changes that share; `0` stops it from holding lessons back and from testing how many to
  ask ([Collectives](configuration.md#collectives)).
- **A monitor** puts the store back on the fixed rule for good if it sees harm beyond 10% of the fixed rule's
  value, after at least 10 sessions. `borg status`, `borg top` and `borg web` then say `REVERTED`. To let the
  policy learn again, delete `<store>/select-reverted`.
- A check with more than 16 lessons that apply, one that waits over 1 s for another check's decision, or one
  it can't record takes the fixed rule. `borg status`, `borg top` and `borg web` count the last two cases.
- With `BORG_ASYNC=off` a grade 3 is always asked.

The policy passed every check set before it was built that could run; an earlier design had failed its own.
Whether leaving the fixed rule on evidence keeps the right lessons could not be tested: on the evaluation's
cases the policy never left it ([Evidence](evidence.md#lesson-selection)).

**It experiments on real sessions,** within the gate's limit:

- **Placebos.** Sometimes Borg holds back a lesson it would deliver, or picks up to two it left out, and has
  the judge grade them although the agent never saw them. That measures what would have changed anyway. The
  chance of holding a lesson back is the estimated chance that delivering it is worth nothing. A held-back
  lesson stays eligible. Placebo results never count for or against a lesson. The readout, what delivering a
  lesson gains over holding it back, is due after 93 placebos whose point came up
  ([Evidence](evidence.md#lesson-selection)).
- **How many to ask.** On checks that don't block the turn, a random number of the lessons the fixed rule
  delivers are asked and the rest handed over free. None is dropped by this test. Its readout on 2026-11-19
  (811 checks in 56 sessions) showed no effect; the test keeps running. A lesson handed over instead of asked
  may land less often, which is the risk the gate limits.

`BORG_SELECT=fixed` stops both, except for placebos among lessons the fixed rule would not deliver anyway.
`borg status`, `borg top` and the Conscience tab of `borg web` show the policy, its experiments and the
readouts.

**The pool.** The model sees every eligible lesson if they fit the token budget, 12,000 tokens at the start.
Otherwise:

- 85% of the budget goes to lessons in [baseline order](learning.md#ranking-the-pool);
- the rest goes to a random **boundary draw** that favours lessons just past the cut;
- a uniform **tail sample** adds lessons from anywhere past the cut: about another 15% of the budget, and at
  least two lessons if there are any. It can exceed the budget.

The draws show whether lessons past the cut would have applied. The learned policy may shrink or grow the
budget with the outcomes; it grows past 12,000 only if the outcomes show a gain and calls of that size fit the
harness's time limit. Under the fixed rule it stays at 12,000.

A lesson's line holds its question, its consequence and, where this machine has it, **the correction it was
learned from, which therefore goes to the model provider**. `BORG_LESSON_LINE=a1` leaves the correction out.

**Cost.** Borg measures spend and never caps it. `borg status`, `borg top`, `borg debug select` and the
Conscience tab show calls, extra rounds and dollars per session. To put a price on it, set a `budget` for the
collective: the pool tokens its checks may read per session on average
([Collectives](configuration.md#collectives)). The fixed rule ignores it.

| Switch | Effect |
|---|---|
| `BORG_SELECT=fixed` | The fixed rule, whatever else is set |
| `BORG_SELECT=learned` | Names the default |
| `BORG_STOP_POOL_TOKENS` | Sets the pool's token budget for every check |
| `BORG_BOUNDARY=off` | Gives the baseline order the whole budget; keeps a tail sample of up to two |
| `BORG_STOP_POOL=shortlist` | Shows the model only the word and vector shortlist, with no draws |
| `BORG_LESSON_LINE=a1` | Leaves your correction out of a lesson's line |
| `BORG_STOP_ASK_CAP`, `BORG_STOP_ATTENTION=on` | For evaluations only. The first wins over the second, and both over the learned policy |

All variables: [Environment variables](configuration.md#environment-variables).

## Context and time limits

**Where context arrives:**

| Harness | At a prompt | At a tool call |
|---|---|---|
| Claude Code, omp, opencode | Yes | Yes, before the model's next step |
| Codex | Yes | Yes; in code mode only after the whole `exec` script |
| Antigravity | Yes, at the turn's first model call | No: hand-overs, messages and questions wait for the next prompt |

Outside Claude Code, the evidence kept with a free hand-over is the turn's tool calls and edits, not the
agent's prose. Per harness: [Capabilities](harnesses.md#capabilities).

**Time limits:**

| Call | Limit |
|---|---|
| Background check (default) | Twice the 95th percentile of the last 64 checks with the same model and harness, between 45 s and 180 s. No hook waits for it |
| `BORG_ASYNC=off`, Claude Code, Codex, Antigravity, opencode | 45 s; the harness gives the stop 90 s |
| `BORG_ASYNC=off`, omp | At most 25 s, since omp gives a stop 30 s and no setting changes that |

`BORG_PREDICT_TIMEOUT_S` replaces the 45 s and, for the background check, the measured limit. Borg passes
omp's and opencode's stop budget on as `BORG_STOP_BUDGET_MS`. A call that fails or runs out of time asks no
questions, and the agent goes on.

## On screen

Borg's texts and the agent's answers to them take one row each where the harness allows it. Only the screen
changes: the model reads the full text, and Borg learns from the stored message. The one exception is
opencode, where the questions ask the agent to put its answers in a ```` ```borg ```` code block. If folding
fails, you see the text as written.

A question asks the agent to end its reply with `<id>: applies` or `<id>: skip`. Those lines fold into
`borg · 3 answered (1 applies)`. A line that is malformed or has no lesson id Borg makes stays as written, so
`Tests: skip` never folds.

| What | Claude Code | omp | opencode 1.x | opencode 2.x |
|---|---|---|---|---|
| Context at a prompt or tool call | hidden | hidden | hidden | hidden |
| A stop that continues the turn (`BORG_ASYNC=off`, the dependency experts' notes) | From 2.1.163 a neutral row (`Stop hook feedback`, `Stop hook says:` on newer versions); before, the red `Stop hook error` row | hidden | one row: `borg: 2 questions on your last turn` | one muted row: `◈ borg: 2 questions on your last turn` |
| Borg wakes an idle session | one dim row | one dim row: `◈ borg: 2 messages  (ctrl+o)`, also counting questions | one row: `borg: 1 message and 2 questions` | one muted row with `◈` |
| A tool call Borg refused (a pause, a taken hand-off) | as Claude Code shows it | one row, from 18.17.0 with a setting | compact | compact |
| The agent's answer lines | one line, from 2.1.152 | one line, from 18.14.0 with a setting | as written | one line, from 2.4.0 |

Checked on 2026-12-16 and 2026-12-17 with Claude Code 2.1.150, 2.1.152, 2.1.162, 2.1.163 and 2.1.350, omp
19.7.0, and opencode 1.19.0 and 2.5.1. The 2.4.0 minimum for opencode comes from its changelog.

**Claude Code.** `borg install claude` adds a `MessageDisplay` hook from Claude Code 2.1.152 on. Version
2.1.150 opens a blocking "Settings Warning" dialog at every start if it finds that hook, so older versions,
and ones Borg can't read, don't get it. **After a downgrade, run the install again** to remove it;
`borg doctor` warns about both cases. The hook runs before anything else in Borg and reads no store. In a repo
that is off it changes nothing. Limits:

- A session resumed with `--resume` shows its earlier replies as written.
- A new session's first stop, a Claude Code version Borg can't read, or a text over 10,000 characters (UTF-16
  units) still shows the red row. The questions arrive all the same.
- After a downgrade below 2.1.163, resuming a session a newer version wrote can lose one round of questions.
  The lessons stay.

**omp.** Two settings are off by default and no extension can turn them on, so set them yourself:

```sh
omp config set extensionRenderers.assistantText true           # fold the agent's answers
omp config set extensionRenderers.transcriptPresenters true    # fold refused tool calls
```

`borg doctor` shows both. A wake takes one row on every supported omp version, without a setting. Ctrl+O opens
a wake or a refused call in full, but not folded answers; the session file keeps those. A call refused before
omp restarted (`omp -c`) shows in full. The footer reads `borg · listening · 1 message waiting · 3 read` and
counts messages, not questions.

**opencode.** From 2.4.0 on, `borg install opencode` and `borg setup` add a TUI plugin,
`plugins/borg-tui/tui.tsx`, beside `plugins/borg.ts`. It folds the answers and counts them in the prompt's
footer. opencode 1 and 2.0 to 2.3 show the answers in their code block. `borg uninstall opencode` removes the
plugin. If `borg doctor` warns about the plugin, `borg install opencode --apply` adds or removes it; a copy
you edited or an older Borg wrote you remove by hand. On opencode 2, a wake or questions sent while an `/undo`
is staged wait for your next prompt.

## Live mode (removed in 0.7.6)

Live mode also checked the work during a turn. It was removed because it cost the most and showed no
measurable gain ([Evidence](evidence.md#experiments)). If `BORG_MODE`, `BORG_LIVE_DEBOUNCE_S` or `"mode"` in
`collectives.json` is still set, remove it: Borg ignores all three, and `borg doctor` notes `BORG_MODE` and
`"mode"` once.
