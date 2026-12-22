# Statistics and the live page

[← README](../README.md)

Borg counts what its features do: for knowledge and learning, the checks, questions, outcomes, corrections and
model costs; for messaging, the messages, pauses and hand-offs. `borg web` shows the numbers, the lessons and
the sessions on a local page. **The page does not show scheduling:** for local jobs use `borg top` or
`borg schedule status` ([Local jobs](commands.md#local-jobs)).

- [The page](#the-page)
- [The Cube](#the-cube)
- [The Conscience tab](#the-conscience-tab)
- [In the terminal](#in-the-terminal)
- [How counting works](#how-counting-works)
- [What is counted](#what-is-counted)
- [The page's API](#the-pages-api)
- [Privacy](#privacy)

## The page

```sh
borg web                  # http://127.0.0.1:7979/, the collective of the current directory first
borg web --port 8080 --dir ~/work/some-repo
```

If your install has no `borg-web`, add it with `cargo install borg-web --locked` (or `--path crates/borg-web`
from a checkout). The page reads the same local files as `borg top`, so it needs no `borg mesh serve`, and it
also shows private collectives. It follows changes within about a second.

It listens on 127.0.0.1 only and answers only requests addressed to `127.0.0.1`, `localhost` or `[::1]`. Any
other Host gets a 403, so a web page whose name re-resolves to your machine (DNS rebinding) cannot read it.

| Tab | Shows |
|---|---|
| Overview | The day's activity and a live feed |
| Cube | The collective live, and a replay of the last 7 days ([below](#the-cube)) |
| Knowledge | Every lesson, its state and what came of it |
| Conscience | The checks, what the agents did with the questions, and how lessons are picked ([below](#the-conscience-tab)) |
| Learning | Week by week, whether learning works |
| Steering | Corrections, pauses, resumes, vetoes and refused steers |
| Messages | The conversations between sessions and with you, with filters, and the refused sends. Opening a conversation acknowledges the messages to you in it |
| Queen | Her questions and your answers |
| Cost | What the model calls cost |
| Drones | Which sessions run where, and their unread messages |
| Hand-offs | Open and taken hand-offs, and which machine can take what |

A banner over the tabs appears only when a newer Borg release exists, or when a member's mesh protocol differs
from yours: it says what that member misses, or why nothing syncs.

**Is learning working?** The Learning tab shows the lessons written per source (session, review, regret, veto,
queen, import), the share of asked lessons that changed the work (should rise) and the share of vetoes that
repeat an earlier "no" (should fall). Each panel is labelled `team` when it reads synced logs, or `this machine`
when it reads the local event log, the only place a lesson's source is kept. The current week is marked "so
far". Series that cannot be derived for the past start in the week live counting began on this machine.

## The Cube

The cube in the centre is the collective. Machines float around it, yours in front, with their drones in orbit.
Lines from your machine are its own links; it never learns the links between two others.

| You see | It means |
|---|---|
| A packet between drones, or a ring | A message, or a broadcast |
| A drone flashes | It was shown a message |
| A shockwave and a packet into the cube | A new lesson (smaller: a new version) |
| A ring at the cube | A lesson absorbed or released |
| A diamond | A hand-off on its way to the machine it asks; declined and aborted ones stop part-way |
| Dots along a link, or red flicker | A sync, or a failed one |

What happened on other machines plays when it syncs in. Syncs are only this machine's own: those that moved
lines, or failed after one that worked.

**The core** holds one light per lesson, in one structure per concern area (`other` without one), the largest
first. Dive in with the knowledge button, `k` or a double-click; leave with Esc or `k`.

- **Brightness** is the rank of the lesson's activation. Dormant lessons are nearly out. A faint halo marks a
  consolidated lesson.
- **Colour** is what sessions did with it. Blue: not judged yet. Red: corrected or vetoed more often than acted
  on. Green: acted on in at least half of the judged sessions. Dull green: acted on in under half, or held by an
  outside store (`borg memory absorb`) and no longer delivered.
- Hover a light for its question; click it to open the lesson.

**Controls.** Opening the tab replays the last 8 hours in 8 seconds, then plays live. Click or drag the 7-day
strip to play from there at 3600×, 600×, 60× or 1×, or go back to LIVE. The chips choose which kinds play and
are listed. Drag to turn, scroll or `+`/`-` to zoom, double-click or `0` to reset. Click a machine, a drone or
the cube for its panel, or step through them with `]` and `[`. Drag the bottom edge to resize, or go full
screen. With reduced motion set, nothing turns and the tab opens live. The counters for messages and new lessons
start at your local midnight.

## The Conscience tab

Tiles show the last 7 days and the change against the 7 before; hover a tile, a heading's ⓘ, a bar or a legend
row for what it means and its lifetime value.

1. **Is the conscience working?** Turn ends seen, the share that passed free and why, paid checks with cost,
   failures and time, and per day what happened at each turn end.
2. **How the list is ordered.** The baseline order, and a historical comparison with the retired learned order
   ([Ranking the pool](learning.md#ranking-the-pool)). No estimate in the newest 256 sessions is not a zero
   difference, and no new trial is waiting to start.
3. **Did the agent act on what Borg said?** Of the judged deliveries, the share acted on, not acted on and
   corrected anyway; how many got a verdict at all; how many were about a situation that never came up; the rate
   per delivery path; and the lessons said and still corrected.
4. **What does it cost?** Spend on checks, per session and per lesson that landed.
5. **Which lessons matter?** One row per lesson with its outcomes per session. The rate appears from 5 judged
   sessions on. "Rarely acted on" lists candidates to reword or retire.
6. **How lessons are picked, and is the learned policy safe?** The fixed rule or the learned policy, the monitor
   that reverts it, the risk it may still take, and the experiments that run ([Which lessons are
   asked](delivery.md#which-lessons-are-asked)).
7. **Diagnostics for the author** (folded).

## In the terminal

`borg status` shows, per store:

- `turn check`: whether checks run detached or at the stop, the call limit, the cost of detached checks, the
  failed and the dropped ones, their largest peak memory and the lessons shown per check.
- the selection line: the policy in force and the pool log (checks logged, its size, why relevant lessons ranked
  low).
- `ranking`: `baseline order`, and any historical fit or why its archive was refused.

`borg top` shows the running sessions, and the first three local jobs.

## How counting works

1. **Events, local.** Hooks and commands append one line per event to `<store>/stats/events.jsonl`. A line can
   hold the session, the repo and a short excerpt of a correction, so this file never leaves the machine.
2. **History, once.** The first time a store is counted, Borg derives earlier events from the logs it already
   has and writes them to `<store>/stats/backfill.jsonl`.
3. **Rollups, shared.** At each session end, and once a minute while `borg web` runs, the events become one line
   per machine, engineer and UTC day in `<store>/stats.jsonl`. In a team collective this file syncs like
   lessons. A teammate's activity appears after their next rollup reaches you.

## What is counted

These names appear in the events, the API and the page's hover texts.

| Kind | When |
|---|---|
| `turn_end` | A drone finished a turn |
| `gate_skip` | The free gate decided no lesson applies: no model call, 0 tokens |
| `check` | The model call that checks a turn: `n` lessons shown, cost, duration. `why: failed` when it gave no answer; `mode: async` when it ran detached |
| `check_dropped` | A detached check that never called the model. `why`: `superseded` (a newer stop replaced it), `gone` (the session ended first), `unstarted` or `unplaced` (it could not start or be placed) |
| `block` | An extra round: the drone was stopped and asked `n` questions |
| `live_ask` | `n` questions of a detached check, delivered with the next prompt or tool call or in a wake. No extra round |
| `early`, `queued_free` | Lessons handed over free: at a prompt or touched file, or left from a check |
| `changed`, `ignored`, `corrected`, `not_corrected` | What followed a lesson: used, ignored, corrected anyway, or no correction |
| `regretted` | A later fix or review finding counted against a lesson asked before the decision |
| `tested` | A lesson credited because the session's own tests went from failing to passing after it. Counts 0.5, once per session and lesson; never for an ignored question |
| `correction` | You corrected a drone. `why`: `rejected_tool`, `pushback`, `regret` (a later fix) or `answer` (your answer to its question) |
| `veto` | You said no (`borg no`, or a prompt starting "borg no"). `why`: `cli`, `prompt` or `mesh` (from another machine) |
| `veto_repeat` | A veto merged into a lesson an earlier veto made. Counted when learned, dated when said, so the latest days can still grow |
| `review_finding` | A review step found a bug and its fix step fixed it before any commit. `why`: severity |
| `lesson_new`, `lesson_merged`, `not_a_lesson` | What `borg learn`, an import or a queen answer made of it |
| `model_call` | A model call outside the turn-end check: learning, importing, the expert drone, the session-end judge |
| `steer_issued`, `steer_delivered`, `steer_dropped` | A pause, resume or veto message sent, shown, or refused because the sending machine may not steer here |
| `msg_sent`, `msg_delivered`, `msg_dropped` | A message (`borg tell`, `borg ask`) sent, shown, or dropped. `why: window`: the sender must wait ([Pacing](commands.md#messages)); `why: bounds`: the log's bound of 1 MiB per member and class cut lines. Messages that expire after 7 days are not counted |
| `pause_refused` | A tool call refused because its drone was paused |
| `handoff`, `handoff_refused` | A hand-off offered, taken, taken back, aborted or done (`why`); a tool call refused because the work was handed over |
| `queen_queued`, `queen_delivered`, `queen_answered`, `queen_skipped`, `queen_dismissed` | The queen's questions; an answer carries the time it took |
| `queen_no`, `queen_stamp`, `queen_missed` | An escalation answered by changing course; one answered "yes, fine"; a veto or later fix the queen never asked about |
| `assimilated` | One imported chunk of team documents and the lessons it gave |
| `live_check`, `rank_fit` | History only, from features Borg no longer has |

- `<kind>_n` sums the events' `n`: `block_n` is the number of questions asked.
- `<kind>:<why>` counts reasons: `gate_skip:noedit`, `gate_skip:score` (word match below the bar),
  `gate_skip:empty` (no candidate lessons), `gate_skip:other`, `check:failed`, `check_dropped:<why>`. A machine
  on a Borg before 0.7.9 counts no reasons, so the page says for how many it knows them.
- `<kind>@<channel>` says how the lesson arrived: `stop` (a turn-end block), `live` (a detached check's
  question), `early` or `queued`.

**Verdicts.** A judge model decides what came of each delivered lesson:

| Verdict | Meaning | Counts for the lesson |
|---|---|---|
| `asked_then_changed` | The work changed and the consequence was avoided | yes |
| `asked_ignored` | The point came up, nothing changed | yes |
| `asked_not_arisen` | The point never came up | no |
| `asked_consequence_remains` | The work changed, but the consequence still follows | no; can be judged again |
| `asked_unclear` | The judge can't tell | no; can be judged again |

A `placebo` is a lesson a check left out or held back on purpose. The judge grades it although the agent never saw
it, which measures what delivering it would change; it is left out of every count here. Verdicts, their reasons, and the record of how each check chose its lessons stay in the
store's local `outcomes.jsonl`. `outcomes-team.jsonl` holds the redacted outcomes a team collective syncs, with
session and repo hashed.

## The page's API

Local, for the page itself; its fields can change between releases. `?c=` names the collective.

| Path | Returns |
|---|---|
| `/api/collectives` | The collectives on this machine and which to show first |
| `/api/stats` | Totals, per day and per engineer: counts, cost (`usd`, `usd_by` kind, `usd_mode`), channels, durations |
| `/api/lessons` | Every lesson with its state and usage |
| `/api/memory?absorbed=` | The `borg memory export --json` document ([Memory](learning.md#memory)); `absorbed=true` keeps only absorbed lessons |
| `/api/feed?limit=` | This machine's notable events, newest first (default 200, at most 2000) |
| `/api/drones` | The sessions, as in `borg top` |
| `/api/messages?limit=` | Messages of the last 7 days with sender, recipient, conversation, status and unread count |
| `POST /api/messages/seen` | Acknowledges messages to you: a JSON body `{"ids": [...]}`, at most 2000. Without a JSON body it answers 415, so another site's page cannot call it |
| `/api/handoffs` | The hand-offs this machine knows and which machines could take them |
| `/api/queen` | The queen's questions, answers and `queen_*` counts |
| `/api/learning` | The Learning tab's weeks; `null` before `live_from` where history cannot be derived |
| `/api/select` | Lesson selection: the policy, its gate and monitor, effects with 95% intervals, label health. A section not measured yet is empty or `null` |
| `/api/ranking` | The historical comparison of lesson orders; `ranking_refused` says why an archive could not be read |
| `/api/mesh?since=` | The Cube: machines, links, drones and the events of the last 7 days |
| `/api/update` | This Borg's version, the last release check and each member's version and protocol |
| `/api/events` | A server-sent event stream naming the views that changed |

## Privacy

Shared rollups name the engineer (their git email) and carry counts, cost and lesson ids per day. They never
carry prompts, corrections, session ids or repo names; those stay in the local event files. Private and off
collectives never sync.

To drop the statistics on this machine, delete `<store>/stats/` and `<store>/stats.jsonl`. Borg starts counting
again, and derives history again, at the next event. In a team collective the members keep the rollups they
already have, and the next sync brings them back.
