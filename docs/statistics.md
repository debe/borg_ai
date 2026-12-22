# Statistics and the live page

[← README](../README.md)

Borg counts what it does: turn ends it checked, questions it asked, what the drones did with them,
corrections, pauses and vetoes, messages between sessions, the queen's decisions and model costs. Each team member sees the whole team's
numbers, and `borg web` shows them with the collective's knowledge on a local page.

- [The page](#the-page)
- [How counting works](#how-counting-works)
- [What is counted](#what-is-counted)
- [Privacy](#privacy)

## The page

```sh
borg web                  # http://127.0.0.1:7979/, the collective of the current directory first
borg web --port 8080 --dir ~/work/some-repo
```

The page listens on 127.0.0.1 only and answers only requests addressed to `127.0.0.1`, `localhost` or
`[::1]`: any other Host gets a 403, so a web page whose name re-resolves to 127.0.0.1 (DNS rebinding)
cannot read it. It updates live: within about a second of a store file changing,
it fetches the views that changed. It reads the same files as `borg top`, so it needs no
`borg mesh serve` and also shows private collectives. Install it with
`cargo install borg-web --locked` (or `--path crates/borg-web` from a checkout).

| API | Returns |
|---|---|
| `/api/collectives` | The collectives on this machine, each with its `share`, and which one to show first |
| `/api/stats?c=` | Totals, a zero-filled series per day, the same per engineer, the number of machines counted (`nodes`) and the support of off-policy evaluation on this machine (`ope`: decisions, and those left out for lack of `p` or a pool). Totals carry `counts`, `usd`, `usd_by` (cost per kind), `usd_mode` (check cost per delivery mode; `live` only before 0.7.6), `channels` (asks and results per channel) and `dur_ms` |
| `/api/lessons?c=` | Every lesson with its memory state and how often it was asked, used, ignored or corrected |
| `/api/feed?c=&limit=` | This machine's notable events, newest first (200 by default, at most 2000) |
| `/api/queen?c=` | The queen's questions and answers, and the team's attention reward (`queen_no`, `queen_stamp`, `queen_missed`) |
| `/api/drones?c=` | The sessions, as in `borg top`, each with its label (`designation`), `number`, `host` (empty for this machine), engineer by name and unread messages |
| `/api/messages?c=&limit=` | Messages between sessions from the last 7 days, newest first: sender, recipient (`to_kind`: `all`, `engineer` or `session`), text, how many sessions here were shown it, and the unread total. Each row also carries `unread` (the running sessions here it still waits for, a broadcast possibly several; the rows sum to the total), `from_key` and `to_key` (`<session>@<node>`, or `engineer` for any engineer address), `conversation` (the broadcast address, or both keys sorted, so A→B and B→A share one), `mine` (sent from this node), `status` (`broadcast`, `engineer`, `read`, `unread`, `missed` or `elsewhere`) and each end's `*_repo`, `*_engineer` and `*_state` as `borg top` lists the drone, empty when it lists none |
| `POST /api/messages/seen?c=` | The Messages view showed the engineer these messages (a JSON body, `{"ids": [...]}`, at most 2000): those to the engineer are acknowledged as the engineer of the directory `borg web` started in, as `borg inbox` does; any other id is ignored. 415 without a JSON body, so another site's page cannot call it (a JSON body needs a CORS preflight, which the server never answers) |
| `/api/select?c=` | Lesson selection ([Which lessons are asked](delivery.md#which-lessons-are-asked)), from the store's selection summary: the `policy` of this process, the `default` (`learned`) and the `source` (`reverted` once the monitor put the fixed rule back), the `gate` (the quality the learned policy may still risk below the fixed rule, not money; 0 under the fixed rule) and its two parts, the `allowance` the fixed rule's value accrued and the `ledger`'s 5% quantile (a gate of 0 with a positive allowance is spent, not a cold start), the `fit`, `checks` and `sessions` folded, `deviations` from the fixed rule (routes only), `fallbacks` (per `reason` a learned decision took the fixed rule instead, `lock_busy`, `lock_failed` and `unrecorded`, the graded checks it did of those folded), `spend` per source (`stop`, `live`: calls, extra rounds, dollars), the engineer's `budget` (`{tokens, spent, price}`, `null` unless one is set), `effects` with 95% intervals, the forgetting `half_life`, label health (`labels`: the judged share per route (a verdict: changed, ignored or not arisen), the shares of the judge's answers from judge version 3 (0.7.5) on, each apply's latest, that were `unclear` (also per route: `unclear, asked`, `unclear, free`, `unclear, placebo`), `not arisen` and `consequence remains`; an older `unclear` also held a remaining consequence and is in none of them, and an apply the judge never answered is in the judged share, not here; the placebo rate; the free row leaves out applies of a lesson the session already had or had waiting in its queue, which delivery drops as given before or queued twice, while a question of one is delivered and judged as any other), the `declaration`'s effect on the judge, the fitted `delivery` rates (`free_stop`, `free_live` and `ask_live` weigh a route's value: `ask_live` a live question's of a check with a 3, `free_live` a hand-over's and a live question's of a check without one; `later` and `wait` are only shown), the monitor's `evaluation` (its `mean` and upper bound `ucb` over its `sessions`, and the weights' health over the labelled applies that can move the estimate, on a route with at least 5 labels: labelled `units`, `ess`, `max_weight` against the mean, `truncated`), the `measurement` for the learned policy (`placebos` drawn; `judged`, those with a verdict that says something; `withheld`, those the learned policy withheld from a delivery; `psi`, the mean chance of being withheld (`pw`) over the applies with one; `arisen`, the withheld placebos that could also have been delivered whose point arose, and `arisen_needed`, the withholding readout's due at 93; `placebos_needed`, display only; `tail_shown` and `tail_applied`), `pool` yield by fill position, `latency` per harness (the blocking stop calls' `p50_ms` and `p95_ms` against the harness's `budget_ms`, `over`: failed calls, `last_ms`: the newest call's time, since 0.7.7 a check blocks only under `BORG_ASYNC=off`), and `judge`, the judge's effective length per model ([Session end](delivery.md)): the session-end budget `chars`, whether it is still the `start`, the `line` a step must reach, per prompt-size `steps` (`upto` characters) the lessons `sent` and `answered` with their 95% Wilson interval `lo`–`hi` and `decision` (`reference`, `below`, `holds`, `fails`, `open`), the step it `explore`s and the chance `psi`. A section not measured yet is empty or `null` |
| `/api/ranking?c=` | [Historical comparison](learning.md#ranking-the-pool) from the pool log (`view`) and the same archive metadata as `/api/select`'s `selection.ranking`. A readable `ranking` has `learned: false`, `because: "learned ranking retired"`, the saved `reverted` flag and any estimate at fit time (`ranking.value`). Without a readable archive `ranking` is null, `ranking_refused` explains a refusal and `view.factors` is empty. The log still supplies `view.value` (learned-order checks in the newest 256 sessions), `cumulative`, `weeks`, `checks` and `lessons`. `today` means baseline |
| `/api/learning?c=` | Whether learning works, per week: lessons written per source, the asked→changed and repeat-veto counts; each section with its `scope` (`team` or `this machine`); `weeks` run to the current one (`partial_week`), and series history cannot derive are `null` before `live_from` |
| `/api/memory?c=&absorbed=` | The `borg memory export --json` document (`{"schema": 1, "collective", "lessons"}`, [Memory](learning.md)); `absorbed=true` keeps only absorbed lessons |
| `/api/update?c=` | borg itself: this borg (`borg`), its mesh `protocol`, whether the release check is on (`check`), the last check's `latest`, `checked_ms` and `error` (`null` before the first), `update` (a newer release exists and the check is on), and `members`: each member the mesh last heard from with its `key`, `engineer` (when known), `name` (the engineer, else `peer <short key>`), `host` (its hostname, else its short key), `borg` (`null`: older than 0.7, it sent no version), the `protocol` its last session agreed on (or the one it speaks when nothing syncs with it), `ms`, `syncs` (`false`: nothing syncs with it) and `note` (what it misses on an older protocol, or why nothing syncs; `null` on this node's footing). No members without the store's `mesh/` ([Versions on the mesh](team-sync.md#how-a-sync-works)) |
| `/api/handoffs?c=` | The hand-offs this node knows (`borg handoff`'s board): each with its state, whom it asks, who took or declined it and which engineers have a machine that could take it, and every machine the presence shows with its borg and clones. Engineers show by name. No remote is asked |
| `/api/mesh?c=&since=` | The Cube: `me`, `nodes` (this node, the members it heard from, the peers it dials: `host`, `engineer`, `borg`, `protocol`, `syncs`), `links` (only this node's own: `dial`, the last session `ms`, `ok`), `drones` (as `/api/drones`, with `number` and `state`) and `events` from the last 7 days in time order. An event is a message (`tell`, `ask`, `pause`, `resume`, `veto`), `seen`, `lesson`, `lesson_update`, `absorb`, `release`, `handoff` (`why`: `offer`, `taken`, `back`, `declined`, `aborted`, `done`), `sync` or `sync_failed`, with a stable `id`. Every node key and session is sent once in `strs` and named by its index. `since` (the `now` of the previous response) gives the events this process first held after it, by arrival, not by when they were written, so a line that synced in late still comes |
| `/api/events?c=` | A server-sent event stream naming the views whose files changed |

**Is learning working?** The Learning tab answers it per collective, week by week, from the logs
Borg keeps anyway (no state of its own, so the history is there from the first view): lessons written
per source (session, review, regret, veto, queen, import) and the team's lessons written
and merged; the share of asked lessons that changed the work (should rise) and of vetoes that repeated
an earlier "no" (should fall). Each panel
is labelled `team` when it folds synced logs (rollups, lessons) of a team collective,
or `this machine` when it folds the local event log, the only place a lesson's source is kept.
The weeks run up to the current one, marked "so far", so an idle month shows as idle weeks. The team's
new lessons are counted from the lessons themselves, each once in the week it was learned. The history derived before live counting began holds no lesson sources, merges or
repeated vetoes: those series start at the week live counting began on this machine (the API's
`live_from`; earlier weeks are `null`), and a repeated veto is dated when it was said, in its veto's
week. A "verdict on an asked lesson" is a Stop's changed or ignored, or a later correction anyway, which
one lesson can get on top of either, as on the Conscience tab.

**The tabs.** Overview (the day's activity and a live feed), Cube (below), Knowledge (the lessons),
Conscience (below), Learning (above), Steering (corrections, pauses, resumes, vetoes and refused steers),
Messages (the conversations between sessions and the engineer, as a chat, with filters, and the refused
sends; the messages to the engineer in the open conversation are acknowledged), Queen, Cost, Drones
(which sessions run where, and their unread messages) and Hand-offs (open and taken hand-offs, and
which machine can take what).

**The Cube tab** draws the collective as a Borg cube on a canvas. The cube in the centre is the
collective; each machine floats around it, this one in front, and its drones orbit it ("Seven of
Twelve · repo"). Lines from this machine are the links it has itself; a node never learns the links
between two others, so what moves between them is drawn through the cube. Every event plays where it
happened: a message is a packet from the sending drone to the receiving one (a broadcast a ring), a
session shown a message flashes, a new lesson sends a shockwave and a packet into the cube (a new
version a smaller one), an absorb or release is a ring at the cube, a hand-off a diamond that travels
to the machine it asks (declined and aborted stop part-way), a sync dots run along its link (more for
more lines) and a failed one flickers red. What it shows is what this node's store holds: messages,
hand-offs, lessons and absorbs arrive from other machines through the mesh, so they play when they
sync in; syncs are only this node's own sessions with its members, those that moved lines or failed
after one that worked, from the local log `mesh/sessions.jsonl` (never synced; trimmed to the last week once a day). A
lesson's machine and time come from its origin record (`mesh/origins.jsonl`); a lesson with none counts
as this node's.

**The core** holds the collective's lessons, the same ones the Knowledge tab lists, built as a Borg
cube with a light for each lesson:

- The shell is dark plating on every face. The faces turned toward you are broken open from their
  edges, so the inside shows; which ones follows the camera.
- Inside, a box per concern area (`other` without one), each sized by its lessons, the largest first,
  with shafts between them where corridors run. An area holds its lessons of every system (a lesson's
  first scope, `general` without one), each system's together, so a store of several systems still
  shows a few large areas. Each area is one of eight Borg structures (tiers of regeneration alcoves,
  alcoves ringed round a column, a gallery, spires, a honeycomb, maturation chambers, a vinculum,
  vents), handed out by the area's name so the areas of one view differ.
- Each lesson is one light of its area: an alcove's glowing back, a node, a cell, a slit, a panel or a
  status light. Brightness is strength: the rank of the lesson's activation among all lessons, the
  strongest brightest. Dormant lessons are nearly out. A consolidated lesson has a faint halo.
- Colour is what sessions did with it, counted per session: blue, not judged yet (no change, ignore,
  correction or veto); red, corrected or vetoed more often than acted on; green, acted on in at least
  half the judged sessions; dull green, the rest (acted on in under half), and a lesson an outside
  store holds (`borg memory absorb`), which borg no longer delivers.
- A new lesson, a new version, an absorb or a release lights its light, and the light fades within two
  seconds. When the lessons change, the core is rebuilt and each lesson's light moves to its new place at once.
- The knowledge button, `k`, or a double-click on the core dives into it; Esc, `k` or a double-click
  between the lights comes back out. In the core a key line explains the areas, the lights, brightness,
  halo and colours (and, wider than a phone, what hover, a click and the keys do; a phone shows the
  colours alone, a word or two each), areas wide enough
  on screen for their name show it, and the toasts make way for the core. Hover a light for
  its question, where it sits and how strong it is; click it to open the lesson (in full screen, in the
  cube's own panel).

- Opening the tab replays the last 8 hours at 3600× (8 seconds), then plays live. The strip at the
  bottom shows the 7 days per hour by kind; click or drag it to play from there at 3600×, 600×, 60×
  or 1×, or go back to LIVE. A rate is that many times the real clock (600×: ten minutes per second),
  kept to real time however the frames fall.
- The counters count up: machines, links (machines this one dials or has synced with, on its
  protocol), drones active and working, tells and asks sent, sessions shown a message and new lessons
  since your local midnight, and the pulse (events in the last minute, against the busiest minute of
  the week).
- The chips (messages, received, lessons, syncs, hand-offs, steering) choose what plays, lists, stacks
  in the strip and toasts; the page remembers them. The ticker lists the newest events in words (a
  lesson opens its card), and toasts name new lessons, drones that join and first links.
- Drag the bottom edge to make the view taller or shorter (the page remembers it; a double-click on
  the edge goes back), or show it full screen. Drag to turn, scroll or +/- to zoom, double-click or 0
  to reset. Click a machine, a drone or the cube
  for its panel, or step through them with `]` and `[`. Under reduced motion nothing turns and the tab
  opens live, listing the newest events.

**The Conscience tab** answers a developer's questions top-down. Every card names its question, its
unit and how to read it; hover a tile, a heading's ⓘ, a bar or a legend row for what the number means
and its raw names. Activity tiles show the last 7 days, with the change against the 7 before;
lifetime values are in the hover text. **List order** on Overview opens the historical comparison.

1. *Is the conscience working?* Turn ends seen, the share that passed free and why (no edits, nothing
   matched well enough, no lessons), paid checks with their cost, failures and average time, and the
   lessons read per check. Per day, what happened at each turn end (passed free, checked with nothing
   to ask, asked with the next prompt, asked in an extra round, check dropped), and the checks that did
   not finish, by reason.
2. *How the list is ordered.* Baseline order is independent of any archived fit. The historical
   estimates compare logged and baseline orders on the same checks. No estimate in the newest 256
   sessions does not erase older checks or their cumulative estimate.
3. *Did the agent act on what borg said?* Of judged lesson deliveries (per lesson, from `/api/lessons`
   usage), the share acted on, not acted on and corrected anyway, with the verdict coverage and the
   share about a situation that never came up; the acted-on rate per delivery path (verdict events,
   which can cover several lessons each); how lessons reached agents (asked in an extra round, asked with
   the next prompt, side note, up front); the lessons said and still corrected.
4. *What does it cost?* Checking spend and cost per lesson that landed (7 days), spend per session and
   where it goes (blocking or detached), and live mode's history (removed in 0.7.6) in one line.
5. *Which lessons matter?* One table per lesson: asked, passed along, outcome per session (acted on, not
   acted on, corrected anyway) and the rate from 5 judged sessions on; sorted by asked, acted on, rarely
   acted on (candidates to reword or retire) or best rate. Click a lesson to open it.
6. *How lessons are picked, and is the learned policy safe?* Who picks the questions (fixed rule or
   learned policy), the safety brake (the monitor: no harm while its upper bound stays above 0), the
   safety budget left (the gate: allowance plus the ledger's 5% quantile), how often the learned policy
   differed from the fixed rule; what makes a lesson land (the model's effects in percentage points for a
   grade-2 lesson); the question-count experiment (draws, vetoes, progress to its pre-registered readout,
   the placebo controls); whether deliveries arrived per path; where useful lessons sit in the ranked
   list, past the budget, and why relevant lessons ranked low.
7. *Diagnostics for the author* (folded): raw coefficients, spreads and fit facts, verdict coverage per
   route, the judge's answers, the self-report effect, the session-end judge's length, the randomisation
   check, the safety brake's reliability and fallbacks, blocking check speed, the data for testing other
   selection rules (`borg debug ope`) and the pool log.

The per-check estimate is absent if no successful learned-order check in the newest 256 sessions
left lessons outside its prefix. That is not a zero difference or a new trial waiting to start.

**In the terminal.** `borg status` shows, per store, the turn-end check (`turn check`: detached or at
the stop, the call limit now, the detached checks with their cost, failed ones and those at the limit,
the jobs a newer stop superseded or that came after the session ended, the largest peak memory, the
lessons shown per check and the lesson line format) and, in its selection line, the pool log: checks
logged, its size, the exploration share and the miss causes. The separate `ranking` line starts with
`baseline order` and reports any historical fit and saved estimate, or why the archive was refused.

**The banner.** Over the tabs, the page says when borg itself has news, and only then: a newer
release than this borg, with `borg update` to install it, and each member whose mesh protocol differs
from this node's: one on an older protocol with what it misses, one nothing syncs with and why. It
reads `/api/update` and follows the release check and the mesh's version records live.

## How counting works

1. **Events, local.** Hooks and commands append one line per event to
   `<store>/stats/events.jsonl`. The line can hold the session, the repo and a short excerpt of a
   correction, so this file never leaves the machine.
2. **History, once.** The first time a store is counted, Borg derives earlier events from the logs it
   kept anyway: corrections, outcomes, lessons, the queen's queue, imports, expert calls, pauses and vetoes.
   It writes them to `<store>/stats/backfill.jsonl`. Turn ends from before then are dated by the time
   their session's state file last changed.
3. **Rollups, shared.** At each session end, and once a minute while `borg web` runs, the events
   become one line per machine, engineer and UTC day in `<store>/stats.jsonl`. A rollup holds counts,
   cost and lesson ids. The mesh syncs this file like lessons, and the newest version of each line
   wins everywhere. Team members' activity appears after their next rollup reaches you. A process
   reads `stats.jsonl` whole once and then, per request, only the lines appended since; a file renamed
   over it (the mesh's quarantine) or rewritten in place is read whole again.

## What is counted

| Kind | When |
|---|---|
| `turn_end` | A drone finished a turn |
| `gate_skip` | The free gate decided no lesson applies: no model call, 0 tokens |
| `check` | The turn-end model call; `n` lessons shown, its cost and duration. `why: failed` when it gave no answer. A detached check's (0.7.7, [Delivery](delivery.md#when-a-lesson-arrives)) has `mode: async`, its call's limit (`limit_ms`) and the process's peak memory (`rss_kb`) |
| `check_dropped` | A detached check that never called the model: `why: superseded` (a newer stop's job replaced it), `gone` (the session ended first), `unstarted` or `unplaced` (its check could not start, or its job not be placed or read) |
| `block` | An extra round: the drone was stopped and asked `n` questions |
| `live_check` | History only (live mode, removed in 0.7.6): a model call during the turn (`borg check`); as `check`, but never a turn end |
| `live_ask` | The `n` questions a detached check asked (0.7.7), delivered with the next prompt or tool call or in a wake; before 0.7.6 a live check's. No extra round |
| `early`, `queued_free` | Lessons handed over free at a prompt or touch |
| `changed`, `ignored`, `corrected`, `not_corrected` | What happened after a lesson was asked: used, ignored, corrected anyway, or no correction followed |
| `regretted` | `borg learn` counted a later fix, or a review finding, against a lesson asked before the decision (`lessons`: that lesson). Its share of the blame is the `credit` of the `regretted` record in `outcomes.jsonl`, keyed by the regret episode (`cause`) |
| `tested` | `borg learn` credited a lesson asked before the session's own tests went green: a failed run after the question, then a pass, or a pass after the drone changed its work on it; never for a question it ignored (`lessons`: that lesson). Weighs 0.5 in its usefulness, once per session and lesson |
| `correction` | An engineer corrected a drone: `why` `rejected_tool` or `pushback`, `regret` for a later fix, or `answer` for an answer to the drone's own question, which the daily counts keep apart as `answer`. `source` names the harness and version whose transcript it was read from; empty when a hook captured it (or `borg assimilate` before 0.7.2 imported it) |
| `veto` | An engineer said no to a drone's work (`borg no`, or a prompt starting "borg no"); `lessons` the lessons shown in the session so far, `n` their number, `why` `cli`, `prompt` or `mesh` (a `borg no` from another machine, counted where the session runs) |
| `veto_repeat` | `borg learn` merged a veto into a lesson an earlier veto made: the same reason said twice. Repeated vetoes per veto is the rate the collective should bring to zero. It is counted when the veto is learned and dated when the veto was said, so the latest days can still grow |
| `review_finding` | A workflow review step found a bug and its fix step fixed it before any commit (recorded as an episode; `why`: severity) |
| `lesson_new`, `lesson_merged`, `not_a_lesson` | What `borg learn`, an import or a queen answer made of it |
| `model_call` | A model call outside the turn end: learn, assimilate, facets, retrieval cues (`why: cues`), the expert drone, the session-end judge (`why: judge`, one per batch, `n` lessons sent to the judge, its `usd` and `dur_ms`; `text: no answer` when the call failed) |
| `steer_issued`, `steer_delivered`, `steer_dropped` | A pause, resume or veto message (`borg pause`, `borg resume`, or `borg no` naming a session on another machine) sent, shown to a session, or refused because the sending machine may not steer here (`why`: its role, or that it is revoked or unknown). On the first two, `why` is the kind (`pause`, `resume`, `veto`). A store from before 0.4 adds its old directives to the history |
| `msg_sent`, `msg_delivered`, `msg_dropped` | A message (`borg tell`, `borg ask`) sent, shown to a session, or dropped: `why: window` when the sender's window to that recipient was full and its one-minute floor not yet due, or its unread messages there filled its machine's share of the log ([Pacing](commands.md#messages)), `why: bounds` when the log's bound of 1 MiB per member and class cut lines (`n` lines). `why: rate` is 0.5's rate limit, in older events. Lines that expire after 7 days are not counted |
| `pause_refused` | A tool call refused because its drone was paused |
| `queen_queued`, `queen_delivered`, `queen_answered`, `queen_skipped`, `queen_dismissed` | The queen's questions; an answer carries the time it took |
| `queen_no`, `queen_stamp`, `queen_missed` | The queen's attention reward, shown on the Queen tab and never optimised: an escalation answered by changing course, one answered "yes, fine", and a veto or a later fix of merged work from a session the queen never escalated |
| `assimilated` | One imported chunk of team documents and the lessons it gave |
| `rank_fit` | Historical only: an automatic pool ranking fit at session end. `n` was the row count, `dur_ms` the fit time, `why` the former decision (`learned`, `reverted` or `today`), `text` the half-life, features moved, positives and rows missing token costs. `borg learn` no longer emits this event ([Ranking the pool](learning.md#ranking-the-pool)) |

`<kind>_n` in the counts sums the events' `n`, for example `block_n` is the number of questions asked.

Reasons are counted too, as `<kind>:<why>` (0.7.9): `gate_skip:noedit`, `gate_skip:score` (the word
match scored below the bar), `gate_skip:empty` (no candidate lessons), `gate_skip:live_covered` (live
mode, before 0.7.6) and `gate_skip:other`; `check:failed` and `live_check:failed`; `check_dropped:superseded`,
`gone`, `unstarted` and `unplaced`. `check_ms` and `check_timed` sum the time of the checks that report
one, for the average. A node counts them for its own history at its next rollup; a node on an older
borg counts none, so the page states how many reasons it knows.

**Mode and channel.** Events from a hook before 0.7.6 carry `mode`: the delivery mode it ran in
(`hook` or `live`); since live mode was removed ([Live mode](delivery.md#live-mode-removed-in-076))
events carry none, and count as `hook`. Asks and their results carry `channel`: how the lesson reached
the drone, `stop` (a turn-end block), `early` or `queued` (free), or `live` (a live check, before 0.7.6). The
`asked` outcome records and the judge's records in `outcomes.jsonl` carry the same `channel`. The judge
gives one of five verdicts, each with a short reason (`reasons`, redacted, local only):
`asked_then_changed` (changed, the consequence avoided), `asked_ignored` (the point came up, nothing
changed), `asked_not_arisen` (the point never came up in the work), `asked_consequence_remains` (changed,
but the consequence still follows) and `asked_unclear`; before 0.7.5 a remaining consequence was written
as `asked_unclear`. The first three settle the delivery; the last two leave it pending for another try. A
placebo's verdicts carry channel `placebo`: the lesson was never shown, so they measure the judge and are left out
of every count, belief and team line, as are an unclear verdict, a remaining consequence and a point that
never came up (censored: it says nothing of the lesson's use; the selection model reads it as no
change). A verdict the session-end judge gave carries `at: "end"` (local, empty at a check); its records
keep the delivery's channel. Records before 0.7.5 have neither `reasons` nor `at`. A free delivery's
`asked` record counts as its `early` or `queued_free` event, never as a `block`, and a turn end's model
call judges it as it judges a question (questions keep their judge slots first; free deliveries alone
pay for no check's call, only for the session-end judge's). A
correction `borg learn` merges into a lesson delivered free is `asked_then_corrected`; one a graded check
left unchosen stays `applied_then_corrected` too, since a free delivery asks nothing, and `borg debug ope`
leaves free deliveries out: they draw from no pool. A veto adds a `vetoed` record per lesson shown in the session
before it (no channel; it is counted as the `veto` event, not as an outcome kind of its own). `asked`
and `graded` records also carry `p`, each lesson's probability of being asked under the policy in force,
for off-policy evaluation (for an early delivery, the share of the session's draws that deliver it; for
a queued hand-over, the routing check's `pf`). An early delivery's `asked` record also carries `rel`,
each lesson's score as a share of the best on-topic match, for a learned early rule. Since 0.15.0 every
`asked` record also carries `ver`, the stored wording each lesson was delivered at (`id@vN#hash`, the
hash over its question, situations and consequence at that version), so a verdict, joined to its
`asked` record by session, check and lesson, knows which version of the lesson it judged. It stays
local, like the selection records, and an erase keeps it as it keeps the id.

**Selection records** (local, never in the team file). A `graded` record is one model call of a check,
also one that found nothing applying: its `check` id, the `policy` (`fixed`, `cap`, `attention` or
`learned`) and `fit`, what set the routes (`source`: under the learned policy `evidence` for the
evidence rule, `experiment` or `experiment_control` for a check of the question-count test, `gate` when
the gate kept the fixed rule, `size` past 16 applies, `fixed` when it could not decide yet, `reverted`
after the monitor's revert; `learned` on records from before the second design, which played one draw
of the model; `fixed`, `cap` or attention's source under the other policies), the test's k and s
(`xk`, the fixed rule's delivered lessons below grade 3 that may go free, and `xs`, the number of them
drawn to be asked; also on a check the gate refused the draw, which then asked as the fixed rule did;
absent on every other check), the collective's tolerance the check was decided under (`alpha`, its
`risk`, under every policy, absent at the default 0.1; a replay decides the check under it), the lessons with their grades and ranks, the asked (`chosen`) and `free` ones, `p`
and `pf` (the probability of being handed over free), the `placebo` lessons (the fixed rule's draw
among the applies delivered neither way, and since 0.10.0 those the learned policy withheld), `psi`
(each fixed-rule candidate's chance of the draw) and `pw` (each apply's chance of being withheld,
zeros included, on a check where withholding had a candidate, one offered at ψ 0 too; absent
otherwise, as on a fixed-rule check; a placebo's chance is pw + (1 − p − pf − pw)·psi),
the applies the session already had, or had waiting in its queue from another check, which could not
go free (`nofree`), the pool (`eligible`, `shown`, `tokens`, the token `budget` it filled to, each
lesson's `fill` position), the tail
sample (`tail`, the lessons past the budget it showed, each with the chance `pt`; their places follow
the applies' in `fill`, from `shown` on, and they are not in `shown` or `tokens`), the summary the
decision read (`seen`), why a learned check fell back to the fixed rule (`reason`: `lock_busy`,
`lock_failed` or `unrecorded`, [Which lessons are asked](delivery.md#which-lessons-are-asked)), and
the call (`model`, `prompt_hash`, `harness`, `version`, `dur_ms`, `failed`, `usd` as the CLI reported
it). A `delivery` record says what delivery did with each lesson of a check: `route` `asked`, `free`,
`placebo`, `dropped_done` (the session had it already, or it was queued twice), `dropped_chars` (past
the delivery's character bound), `never_delivered` (the session ended first) or `superseded` (a newer
detached check asked it again; out of the live-question rate), with its `reason`. An
`ended` record marks each run of a session's end hook; the selection summary counts the session's
delivery rates there. Every result of a routed lesson carries the `check` too, and the judge's carry
its template version (`judge`) and whether the agent's declaration was left out (`stripped`). Records
from before 0.6.0 lack these fields and read as the fixed rule.

`outcomes-team.jsonl` holds the redacted outcomes the mesh syncs (session and repo hashed); the
statistics never read it, since the rollups already sync their counts. Rollups keep two splits beside the counts:

- `usd_mode`: the cost of `check` and `live_check` per mode. Checks without a mode (from before modes
  existed, a stop's own check since 0.7.6) count as `hook`; `async` holds detached checks (0.7.7), `live`
  live mode's checks before 0.7.6. It is part of `usd`, never added to `usd_by`.
- `channels`: events per `<kind>@<channel>`, for example `changed@live` (a question a live check asked
  that changed the work) or `block@stop`.

The Conscience page splits the turn-end chart into turn-end checks and live checks before 0.7.6, and
states what the questions led to per channel; the Cost page shows check cost per day, live checks
before 0.7.6 apart.

A check with nothing in its pool and nothing to judge makes no model call; the turn end logs
`#borg-skip empty`. A session state file (`<store>/state/<session>.ctx`) from before 0.7.6 may also
mark live mode: `#borg-asked <ids>` followed by `#borg-live <ids> ms=<epoch ms>` when a live check's
lessons were delivered, `#borg-live-skip <score>` when a live check skipped the model, and its model
call as `live usd=… lessons=…` in the `.cost` file, which `borg status` still counts apart; they are
read, never written now. Each judge call adds
`judge call=<n> pending=<n> resolved=<n> chars=<n> returned=<ids> unmatched=<ids> verdicts=<word>:<n>,…
reason_chars=<n>`: `resolved` counts the verdicts that settle (changed, ignored, not_arisen); then the ids
the model's answer named, and those of them no pending lesson has, each empty for none; then the verdicts
on pending lessons by word (`changed`, `ignored`, `not_arisen`, `consequence_remains`, `unclear`, always all
five) and the characters of their reasons. A pending lesson in neither id list was left out by the model;
one returned but not counted in `resolved` got a pending (unclear, consequence_remains) or unreadable
verdict. Every judge line then names the judge's model (` model=<runner>:<model>`). A check's line adds
` prompt=<chars>`, its whole prompt's characters. The session-end judge's lines add ` at=end
batch=<i>/<n> budget=<chars> psi=<p> explore=0|1 cut=none|newest|after|ends` (its batch, the prompt
budget, the chance the pass explored the size step above the judge's effective length and whether it
did, and how the session's work was cut, `none` when read whole; no `psi` or `explore` under
`BORG_END_BUDGET`); their `chars` is the whole prompt's characters (0.7.5's: its bytes), a check's
the judge section's bytes. The session-end judge numbers its answered calls after the session's
checks, in the order they answer. A failed session-end batch logs `judge-failed pending=<n> chars=<n>
model=<runner>:<model> at=end batch=…` with the same fields after ` at=end`: its lessons count as sent
and not answered in the judge's effective length. An id
is logged as the model wrote it, a space or comma in it as `_`, so a padded id is returned and
unmatched. The whole pool's
line there reads
`pool mode=all eligible=<n> shown=<n> budget=fits|full`, with ` tail=<n>` when a tail sample was
shown, then ` boundary=<n>`, the lessons the boundary draw showed (0.7.7). A detached check's turn
starts with `#borg-checking @<check>` at its stop; the turn ends there, never at its later lines. A graded check writes `#borg-graded n=<applies> <id>:<grade>:<rank>,…`,
`#borg-select policy=… source=… fit=… gate=… applied=… @<check>`, `#borg-p` and `#borg-pf` before it
delivers anything; every delivery marker (`#borg-asked`, `#borg-early`, `#borg-queued`, `#borg-placebo`)
ends in ` @<check>`, the check that routed it, and `#borg-unjudged <ids> why=<reason>` names what a judge
call left out. Each judged lesson gets `#borg-judged <id>=<verdict>`, `pending` for a verdict that does
not settle (`unclear`, `consequence_remains`) or none; after the session-end judge, `#borg-end-judged
<ids>` names the lessons it was shown, settled for every later call until one is delivered again.

## Privacy

Shared rollups name the engineer (their git email) and carry counts, cost and lesson ids per day. They
never carry prompts, corrections, session ids or repo names. Those stay in the local event files.
Private and off collectives never sync. Delete `<store>/stats/` and `<store>/stats.jsonl` to drop the
statistics; Borg starts counting again, and derives history again, at the next event.
