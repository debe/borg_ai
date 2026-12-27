# Statistics and the live page

[← README](../README.md)

Borg counts what its features do: for knowledge and learning, the checks, questions, outcomes, corrections and
model costs; for messaging, the messages, pauses and hand-offs. `borg web` shows the numbers, the lessons, the sessions and
this machine's local jobs on a local page. In the terminal, `borg top` and `borg schedule status` show the jobs
([Local jobs](commands.md#local-jobs)).

- [The page](#the-page)
- [The Cube](#the-cube)
- [The Conscience tab](#the-conscience-tab)
- [In the terminal](#in-the-terminal)
- [How counting works](#how-counting-works)
- [What is counted](#what-is-counted)
- [The page's API](#the-pages-api)
- [Local jobs in the API](#local-jobs-in-the-api)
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
| Cube | The collective and this machine's local jobs live, and a replay of the last 7 days ([below](#the-cube)) |
| Scheduling | This machine's local jobs: what they hold and use now, who waits, and who used the machine in the last 15 minutes to 30 days. Click a job for its details |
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

**The ring around your machine** is its CPUs, one segment each, with the local jobs on them. They are of every
collective on this machine.

| You see | It means |
|---|---|
| A coloured segment | A CPU a job has reserved, in the colour of its drone. The bright part is what the job uses, if that is known |
| An outlined segment | A free CPU. The faint one is the CPU Borg leaves free |
| A line from a drone | It leads to that drone's job |
| A circle below the ring | A waiting job. A filled dot is a job on [borrowed CPUs](commands.md#borrowed-cpus), which reserves no CPU |
| A circle closing on or opening from a CPU | A job starts, or ends. Red: it failed |

Hover or click a segment or a dot for the job, its drone and how long it runs. The CPUs button, `r` or
a double-click on the ring brings it near, with CPU numbers and job names. With scheduling off there is no ring; if
the queue cannot be read, a counter says so. In a replay each job has the CPUs it had reserved, but not their
numbers, which are not on record. If its share changed while it ran, the ring shows the most it held and the counters say
"or more", because when it changed is not on record either. Of a job that still runs, the most it held may not be on record
after a third change. Then its share is the first one "or more", and segments that it may have held have no fill.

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

`borg top` shows the running sessions and the local jobs, under what those jobs reserve:

```
LOCAL JOBS  2 running  1 waiting  1 left over
CPU ███████░░░░░░░░  7 of 15 reserved · 4.1 used · load 7.7
MEM █░░░░░░░░░░░░░░  4.0 GB of 50.1 GB reserved · 1.2 GB used · 29.3 GB available
```

- **Reserved** is what the scheduler has granted, out of what it may hand out: the same numbers as in
  `borg schedule status`. A job that is `left over` keeps its share for the
  few seconds in which Borg stops what its ended command left behind.
- **Used** is what these jobs use now, in total and in each job's line (`2 CPU, uses 1.4  1.0 GB, uses 300 MB`). The
  CPU use is the average since the screen before; `--once` looks twice, up to 0.2 seconds apart. Files that
  several processes use count once, and shared memory as often as it is really there. On macOS mapped files do not
  count, and shared memory counts for each.
- **Load** is the whole machine's over the last minute. **Available** is the memory free right now, less the part
  Borg leaves to other programs. With a ceiling (`borg evolution --max-memory-mib`) nothing is left aside, and it is
  never more than that ceiling. Reservations are not taken off: a job may have reserved memory it doesn't use yet.
- `-` means Borg can't tell. The bars shrink with the window and go when there is no room for them.

The jobs take up to a third of the window. `j` shows them alone, with all of them to scroll through;
`borg top --once` prints every job.

Below them, `j` lists the last 100 finished jobs, dimmed and newest first. Only `j` shows them, and the counts and
bars above leave them out:

```
J27 failed (3) 12s ago  1m02s  2 CPU  1.0 GB  widgets · claude  api: gradlew
```

- **The outcome** is `finished`, `failed` with the exit code, `cancelled`, `refused`, `timed out` (no capacity in
  time), `not started` (the program could not be executed) or `lost` (it ran, but Borg could not follow it to its end).
- **The time** is how long the command itself ran, and the share is the largest it had. `-` means there was none, or
  Borg can't tell.
- `[share held 5s longer]` means that processes the command left behind kept its share. With `[share not confirmed
  free]`, Borg could not tell whether they were gone.

[What is stored of a finished job](commands.md#linux-and-macos), and which jobs are missing.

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

Local, for the page itself; its fields can change between releases. `?c=` names the collective, except for
`/api/schedule`, which is about the machine.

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
| `/api/schedule?from=&to=` | This machine's local jobs, live and finished ([below](#local-jobs-in-the-api)). The Scheduling tab and the Cube show them |
| `/api/events` | A server-sent event stream naming the views that changed |

### Local jobs in the API

`/api/schedule` takes no collective: it names the drones of every collective `borg web` shows. `from` (included)
and `to` (excluded) are Unix milliseconds, at most 30 days apart. Without `to` it is now, without `from` a day
before `to`. A bad value or another parameter gets a 400 that says why.

**What is not known is absent, never 0.** Each part has a state of its own, so one that fails hides no other:

| Field | Holds |
|---|---|
| `scheduling` | `on`, `off`, or `unreadable` settings. Jobs started by hand show either way |
| `capacity`, `load` | What jobs may use: `cpu`, `memory_mib` and `available_mib`, as in `borg schedule status`, and `cpu_ids`, the CPUs jobs are placed on. By default that is one more than `cpu`, because one stays free. No `capacity` when the settings are unreadable |
| `queue` | `state` is `ok` or `unreadable`, then with a `reason` if it is known: `unreachable` (`borg web` runs in a sandbox that does not see the queue or as another user than the owner of the state folder, or this home is a copy and jobs of the original still run) or `damaged`. `reserved` is what all jobs hold, `lent` how many CPUs [borrowers](commands.md#borrowed-cpus) were told to use on top of that, whichever are idle; `jobs` are the live ones. `missing` is the ticket of a running job that has not yet entered a lost queue again: until it has, no job starts |
| `history` | `state` is `ok`, `empty` (no finished job Borg can read) or `unreadable`. `since_ms` is the end of the oldest job kept, `skipped` the lines Borg could not read |

**A live job** has its ticket, phase, drone, session, harness, repository, directory name, label and command.
The command is the text `borg top` shows, with recognized secrets hidden as a best effort; its arguments can
hold paths. `queued_ms` and `started_ms` are Unix times. `asked` is what it asked for, `cpu` and `memory_mib` are its share, `reserved` is
what it is charged for, which is more while its share changes. `smallest` and `largest` are the least and the most it has held so far. A number is
left out of `largest` when Borg does not know it: the queue keeps only the first share and the last change. If it `borrows`, it runs on idle CPUs and reserves none. `borrowed_ms` is how long it did before it got a share of its own.
`in_line` means that it waits for a share: to start, or for CPUs of its own while it borrows. `held_after_end` means that its command ended and
what it left behind keeps the share; when it ended is not recorded. `expected_ms` is how long the command took
before with the CPUs this job was queued for, as `borg schedule estimate` says. If its share has changed
since, that is not the time for the `cpu` shown. `used` is what the job uses now, `cpu_milli` in thousandths of
a CPU and `memory_mib`, and `queue.used` the same for all jobs. The CPU use is the average since the request
before. A request less than 0.2 seconds after the last reading gets its value again. Without a reading in the
last 60 seconds it is absent. One job that Borg cannot read leaves the sum absent.

**A finished job** has the fields of its line in [`jobs.jsonl`](commands.md#linux-and-macos), and `drone` when its session
still shows in `borg top`. It belongs to the time `ms`, just after its share was given
back, so a job that left processes behind counts later than its command ended. At most the newest 1,000 of the range
are listed, newest first; `truncated` and `omitted` say whether and how many are missing. `busiest_milli` and
`peak_mib` say how much it needed at most; with `measured: partial`, and for the memory with `peak_by: largest`, it may have
been more. `asked` is what it asked for and `share` what it got, which
[may be less](commands.md#what-a-job-gets). `largest` is the most CPUs and memory it held at any time; `smallest` the least, if
that was less than `share`.

A job shows as soon as it ended, also while its line still [waits for the disk](commands.md#linux-and-macos).

**The sums** cover every job of the range, listed or not: `totals`, `days`, and `by_drone`, `by_repo` and `by_job` (the
label, or the program without one), each with its own `totals` and `days`.

- Days are this machine's local days, also when the clocks change, in the time zone `borg web` started with. A
  day without jobs is left out, and the first and last day hold only what is in the range.
- `failed` counts commands that ended with an exit code other than 0, not jobs that were cancelled or never ran.
- `waited` is the time until the command started, or until a job without a share gave up. Its `jobs` says of how many
  jobs that is known.
- `cpu` compares CPU time used with CPU time reserved: the share, from the command's start until it was given back. Its
  `jobs` says over how many. Left out are jobs without both numbers, those whose CPUs changed while they ran, because
  when is not recorded, and those that ran on [borrowed CPUs](commands.md#borrowed-cpus).
- `top` lists the 50 groups with the most jobs, `rest` the sum of the others and how many they are. A group without
  a name holds the jobs that have none. A drone's group has its `session`; drones that no longer show are
  grouped by repository and harness.

`/api/events` names the view `schedule`, on the stream of any collective, when the queue, the finished jobs or the
settings change. A job whose `borg` was killed leaves `queue` with the next request, but without an event until
another job changes the queue.

`borg web` keeps the finished jobs in memory: about 5.5 MB for 9,000 of them and 44 MB for 90,000, plus each different name once. It also keeps
its last 4 answers about them: about 0.6 MB each for 1,000 listed jobs, and up to about 1.2 MB with a month of sums for 50 groups of each kind. After the
first request it reads only what was appended, unless the file was pruned or replaced. A line over 128 KiB is damage: it
is counted in `skipped` and not kept.

## Privacy

Shared rollups name the engineer (their git email) and carry counts, cost and lesson ids per day. They never
carry prompts, corrections, session ids or repo names; those stay in the local event files. Private and off
collectives never sync.

To drop the statistics on this machine, delete `<store>/stats/` and `<store>/stats.jsonl`. Borg starts counting
again, and derives history again, at the next event. In a team collective the members keep the rollups they
already have, and the next sync brings them back.
