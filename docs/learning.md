# How one session learns

[← README](../README.md)

This page belongs to **knowledge and learning**, the first of Borg's three features next to
[messaging](commands.md#messages) and [scheduling](commands.md#local-jobs). It says where lessons come from,
how outcomes rank them, how they fade, and how to hand one over or erase it. All of it works in one session
without a team; a team adds other people's lessons ([Team sync](team-sync.md)).

![A correction becomes a lesson, changes another drone's work, reaches a colleague over the mesh and becomes long-term memory](img/one-correction.svg)

- [Sources of lessons](#sources-of-lessons)
- [Outcomes and the usefulness belief](#outcomes-and-the-usefulness-belief)
- [The pool log](#the-pool-log) and [Ranking the pool](#ranking-the-pool)
- [Saying no](#saying-no)
- [Memory](#memory) and [handing a lesson to an outside store](#handing-a-lesson-to-an-outside-store)
- [Forgetting](#forgetting): [by text](#by-text), [across the mesh](#across-the-mesh), [what it cannot
  reach](#what-it-cannot-reach)
- [Reach and collectives](#reach-and-collectives)
- [The queen](#the-queen)
- [Also included](#also-included)

## Sources of lessons

Borg first records an *episode*: what the agent proposed and what you said. At session end `borg learn` makes
one model call per episode and writes a lesson, or updates the lesson that already covers the point. That
costs about $0.02 per correction ([Cost](../README.md#cost)).

| Source | What becomes an episode | Switch or command |
|---|---|---|
| Corrections | A prompt that pushes back on the agent, in any language, or a rejected tool call with your reason | `BORG_CORRECTION_GATE=regex`: only English openers like "no" or "don't", not judged by a model |
| Answers | Your answer to a question the agent asked. A pick that only fits the task becomes no lesson. Counted apart from corrections | |
| Vetoes | The reason of a [`borg no`](#saying-no) | |
| Review → fix | A problem a reviewing sub-agent found and a later step of the same run fixed, unless a verifier rejected it. Found at 0 tokens | On; `BORG_REVIEW_FIX=off` |
| Decision → fix links (regrets) | A commit that fixed lines of an earlier decision | By default only linked; `BORG_REGRESS=learn` makes lessons of them |
| Team documents | A checkout of written team knowledge; its open decisions become questions for [the queen](#the-queen) | `borg assimilate --from-dir` |

**Corrections.** Every prompt you type after the agent's message is kept as a candidate. At session end one
model call per session decides which are corrections, tasks or neither. Two harnesses differ:

- Codex records no rejected tool calls.
- Antigravity takes the reason from your hook that refused the call. For a command you refused at the prompt,
  or a call headless mode denied, it takes your next prompt. [Antigravity
  notes](harnesses.md#antigravity-notes) list what counts as a refusal.

**Answers** come from Claude Code's `AskUserQuestion`, omp's `ask`, opencode's `question` and Codex's
`request_user_input`. In Antigravity your prompt after an agent message that ends in a question counts as one.

**Transcripts.** Borg captures corrections through hooks and also reads each harness's own transcript: at
every turn end (Claude Code, omp, Codex, Antigravity), at session end, and from `borg learn` once a session
was idle for a day. Nothing is counted twice. Antigravity sends no session end, so its sessions are learned
when idle. `BORG_TRANSCRIPT_CAPTURE=off` leaves only the hooks. `borg doctor` warns when transcripts hold more
than Borg does ([The harness's own transcript](harnesses.md#the-harnesss-own-transcript)). If the store can't
be written, for example on a full disk, the corrections in that part of the transcript are lost.
`borg assimilate` imports past sessions ([Import](configuration.md#import-what-you-already-have)).

**Review → fix** reads the sub-agent runs of Claude Code, omp, opencode and Codex, not yet Antigravity's. On
opencode, Codex and Claude Code's Agent tool only reviewers told to answer in JSON yield findings, and the
Codex reader has not been checked against a real run ([Review → fix
findings](configuration.md#review--fix-findings)). Check your own history before you turn on
`BORG_REGRESS=learn` ([Decision → fix links](configuration.md#decision--fix-links)).

## Outcomes and the usefulness belief

What happens after a lesson was delivered moves its *usefulness belief*. The belief ranks it against other
lessons and lets an unused one fade. The policy that decides [which lessons are
asked](delivery.md#which-lessons-are-asked) learns from the same outcomes.

| Outcome | Weight in the belief |
|---|---|
| `changed`: the work changed on the lesson's point and avoids the consequence | For it, 1 |
| `ignored`: the point came up and the work did not change | Against it, 1 |
| `corrected`: you corrected the agent on the point anyway | Against it, 2 |
| `vetoed`: you said `borg no` after it was shown | Against it, 3 (a design choice, no evaluation yet) |
| `regretted`: a later fix or review finding showed the decision was wrong | Against it, at most half a correction ([Evidence](evidence.md#regret-credit)) |
| `tested`: the session's own tests went green after it was asked | For it, 0.5 (a design choice, not evaluated) |
| Not judged, unclear, or the point never came up | None: it counts as unknown, never as ignored |

**The judge's verdicts.** A model call judges each delivery against the work around it, at a later check or at
the session's end ([when](delivery.md#when-a-lesson-arrives)). It gives a verdict and a reason of at most 240
characters, redacted and kept only on this machine:

| Verdict | Recorded as | Effect |
|---|---|---|
| `changed` | `asked_then_changed` | Counts for the lesson; settled |
| `ignored` | `asked_ignored` | Counts against it; settled |
| `not_arisen` | `asked_not_arisen` | Moves no belief. Only the session-end judge settles it, since the point may still come up |
| `consequence_remains` | `asked_consequence_remains` | Measured only: the work changed but the consequence still follows. Stays open |
| `unclear` | `asked_unclear` | Measured only. Stays open |

A delivery with no verdict by then is recorded as `asked_not_corrected`, with the reason. Ignores recorded
before 0.7.5 count as unknown, because that judge also used them for points that never came up.

**Regrets.** A regret learned as a lesson also counts against the lessons asked in the deciding session before
the decision. If the lesson it merged into was asked, that one takes the blame; otherwise the asked lessons
share it. More evidence for the fix means more blame, up to half a correction. Each regret counts once, and
one session's regrets blame a lesson at most as much as that session's corrections could (at least one). Only
decisions made on this machine count. A regret that is no lesson, or whose lesson went to a private store,
blames nothing. `BORG_REGRET_CREDIT=off` turns this off.

**Green tests.** A lesson earns `tested` when the session's tests failed and then passed after it was asked,
or passed after the agent changed its work on it. The last run must pass. It counts once per session and
lesson, at 0 tokens. A lesson that was ignored, never came up, was only handed over, or drew a correction or
veto earns nothing. A run whose result the harness doesn't show counts as no run. omp and opencode hand Borg
the last 4,000 characters of a shell call's output, which stays on the machine; the outcome itself syncs to
the team. `BORG_TEST_CREDIT=off` turns this off.

`borg debug memory <lessons.jsonl>` shows each lesson's belief, activation and state. `borg debug ope` and
`borg debug select` replay the weights and the selection policy on your logged outcomes; they change nothing.

## The pool log

The *pool* is the set of lessons the model may grade at a check. With learning on, each background check
writes one line to `pools.jsonl` beside the store's outcomes: every eligible lesson, whether the model saw it,
its chance of being shown, its grade, and scores for offline comparison. The log is never synced and never
changes what the agent sees. `borg status` shows its size. A check run with `BORG_ASYNC=off` or
`BORG_STOP_POOL=shortlist` writes no line. `crates/borg/src/pools.rs` documents the columns.

**Cues.** `borg learn` also makes one model call per new or reworded lesson (about 2,100 tokens) for ten short
search cues, stored in the local `cues.jsonl`. The call sends the agent's proposal and your correction to the
model. Cues are logged as a score only and don't change which lessons arrive. `BORG_CUES=off` stops them.
`borg cues` shows what adding them to older lessons would cost; `--apply` adds them.

**Miss causes.** `borg status` and the Conscience tab of `borg web` count why a lesson that applied (grade 2
or 3) ranked low:

| Cause | Meaning |
|---|---|
| `no_word_match` | No word of the work matched |
| `vector_only` | Only the vectors found it |
| `demoted` | Its words matched well, but weight and trust pushed it down |
| `weak_words` | Its words matched less than half of the pool's |
| `scope` | Its scope did not fit |
| `other` | The shortlist, ties or newest-first order |

### Ranking the pool

When the lessons don't all fit a check's budget, Borg fills the list in **baseline order**: the word and
vector shortlist, then other matches by relevance × weight × trust, then the newest. It skips a lesson that no
longer fits. [Random draws](delivery.md#which-lessons-are-asked) add some lessons from beyond the cut. The
order decides what the model grades, not what the agent receives.

Borg no longer learns this order. `borg status` shows `baseline order` and, if a `rank-model.json` from an
older version exists, its saved estimate; checks never read that file. The
[roadmap](roadmap.md#lesson-importance-value-over-frequency) has the decision.

- **Compare orders offline:** `borg debug ope --store DIR` estimates how a learned order would have done
  against the baseline, from the logged draws. `--fit-before MS` trains only on checks and verdicts before
  that time and scores later checks; `--until` limits the checks' dates, not the verdicts'. With
  `--model FILE` you choose the window, so avoid overlap with its training data.
- **Look at past checks:** in `borg web`, **List order** on Overview opens the comparison on the Conscience
  tab: the estimated difference with a 95% interval over the newest 256 sessions, its course over time, and
  the newest 40 checks that used a learned order, side by side. A store without such checks has no estimate.

These numbers are estimates. They assume that a lesson's verdict doesn't depend on which others were shown
with it.

## Saying no

`borg no <reason>`, or a prompt that starts with "borg no", is your veto of what an agent is doing. It costs 0
tokens:

1. Every lesson the agent was shown in the session loses credit, more than for a correction.
2. The reason becomes a lesson at the next session end.
3. If the reason names an invariant of the system, Borg proposes a **constraint** in `borg queen`. Only you
   can ratify it.
4. The agent is told to stop and not argue.

A ratified constraint is a *standing lesson*. It reaches every later session on every harness that takes
context, and your team's through the mesh: at the first prompt, or once its scope is named if it has one. It
goes only where the lesson it came from goes. It doesn't block work.

`--session` names the drone, also one on a teammate's machine. There the veto travels as a
[message](commands.md#messages) and counts only if your machine is an `admin` or `steer` member. `borg web`
shows the *repeat-veto rate*, the vetoes that repeat an earlier one, and counts a veto of merged work the
queen never asked you about as a missed escalation. More: [Saying no](commands.md#saying-no).

## Memory

Use strengthens a lesson and disuse lets it fade. After about 54 sessions without use it goes **dormant**:
only a strong match wakes it, and nothing is deleted. The clock counts sessions, not days. A team lesson ages
with every session of the collective, a teammate's included; a repo convention only with sessions started in
its repo ([details](configuration.md#who-hears-a-lesson)). A lesson that changed work in at least three
sessions, across two repos or from two engineers, fades more slowly and doesn't go dormant.

To remove a lesson and its text for good, see [Forgetting](#forgetting).

<p align="center"><img src="img/memory.svg" width="480" alt="Activation of a lesson rises at each use and decays between uses; spaced uses keep it above the dormancy line"></p>

### Handing a lesson to an outside store

If your team keeps settled knowledge elsewhere, for example in a reviewed skills repo, Borg can stop
delivering its own copy. Your agent runs these for you ([commands](commands.md#learning)):

```sh
borg memory export --json                                   # every lesson's evidence
borg memory absorb L42 --note "skills/review@2026-10-30"    # held elsewhere now
borg memory release L42                                     # Borg delivers it again
```

**Export** is read-only and costs 0 tokens. It lists the lessons of the directory's collective, personal
lessons left out and text redacted; an `off` directory prints nothing. `--absorbed` lists only absorbed
lessons, `--since YYYY-MM-DD` those changed on or after that UTC day. `--json` prints
`{"schema": 1, "collective", "lessons": [...]}`. A field the logs don't hold is omitted:

| Field | What it holds |
|---|---|
| `id`, `version`, `repo`, `question`, `situations`, `consequence`, `area`, `scope` | The lesson as stored |
| `reach` | `team` or `repo` |
| `overrides`, `supersedes`, `superseded_by` | Its relation to other lessons |
| `source`, `origin`, `support`, `engineers`, `history` | Where it came from, how many episodes back it, who corrected it, earlier wordings |
| `memory` | The belief: `alpha`, `beta`, `mean`, `ci95` (95% credible interval); the counts `changed`, `ignored`, `corrected`, `vetoed`, `regretted`, `tested`; and `activation`, `consolidated`, `dormant` |
| `breadth` | How many sessions and repos changed work on it (counts, no names) |
| `placebo`, `tail` | Raw counts (`count`, `applied`) of this machine's [placebos and tail samples](delivery.md#which-lessons-are-asked) |
| `absorbed` | `{note, ms, by, version}` or `null` |
| `recurrence` | Absorbed lessons only: episodes merged into it since |
| `last_change_ms` | Its latest change |

**Absorb** stops the lesson on every harness and every path, `borg why` included. In a team collective it
syncs to the members (`borg/mesh/15` and later). In a private one it stays on the machine. It applies only to
that collective's store. Any member may absorb or release; the latest record wins. An id the store doesn't
hold yet is accepted with a warning and applies when the lesson arrives.

- The note is a label of at most 1,000 characters. Borg redacts, stores, syncs and shows it, and never
  resolves it.
- A constraint ratified from the lesson is still delivered.
- A lesson the absorbed one replaced doesn't come back.
- Borg keeps learning: a new correction of the same point counts as a **recurrence**, a sign the outside copy
  didn't hold. The lesson stays absorbed. `borg status` prints `absorbed N, recurred R`; `borg web` marks the
  lessons.

## Forgetting

`borg memory forget` erases lessons and episodes from Borg's store on this machine for good, Borg's own
backups included. **It cannot be undone, and it does not reach everything:** read [What it cannot
reach](#what-it-cannot-reach) before you rely on it for a secret.

```sh
borg memory forget L42            # a dry run: what would go, and what Borg cannot reach
borg memory forget L42 --apply    # erase it
borg memory forget --text -       # everything holding a phrase, read from stdin
```

**What goes with it.** A lesson id takes every version of the lesson, team and personal, and the episodes it
was learned from. An episode id takes every lesson that lists it. Both follow links further, so an episode
shared by two lessons takes both. A constraint's own id (`c…`) takes that constraint alone. The dry run lists
the lessons, episodes, files and lines. `--apply` plans again, so the result can differ if Borg wrote in
between.

**What goes and what stays in the files:**

- Removed: the lines of lessons, episodes, candidates, constraints ratified from the lesson, cues, rewordings,
  reasoning excerpts, queen questions, the inbox and mesh lines; the erased episode's words in its session's
  state files and in its presence prompt; and torn lines that name an erased id.
- Kept without text: outcome and statistics lines with their ids and counts, so the team's numbers don't
  change. The judge's reasons and the texts about an erased lesson or episode are cleared. A delivery keeps a
  hash of its wording.
- Deleted and rebuilt: caches, and the vector index if it held the lesson. An old `rank-model.json` is deleted
  for good if the erase changes the outcomes or it names the lesson.
- **Not touched by an erase by id:** messages to or from the episode's session. They stay until they expire, 7
  days after they were sent.

**While it runs,** other Borg processes wait, so nothing they write is lost or brings the text back:

| Who | Waits | Then |
|---|---|---|
| A hook | at most 1 s in all | Skips that write and answers the harness. `--apply` prints how many writes it caused to be skipped |
| `borg learn`, the mesh, `borg move`, the web page | at most 60 s per write | Skip it, counted too. opencode corrections skipped at a session's end are not recorded; other transcripts are read again later |
| The erase itself | at most 10 s for the others | Stops with "busy, try again"; nothing has changed |

An erase by text also stops, unchanged, while a hand-off that holds the phrase is running an operation. Run it
again afterwards. Borg versions before 0.14 don't wait for an erase. A model call already running can't write
an erased lesson back, and `borg learn` sends no erased text to the model once the erase has finished.

**Never learned again.** `<store>/erased.jsonl` records the ids and hashes, without text. Learning, imports
and delivery consult it, so an erased episode read again from a transcript is not captured, and an erased
lesson that arrives again is not delivered. An erase that stopped midway leaves `erasing.json`, which guards
the same way: run the command again to finish it. `borg debug select` leaves checks logged before an erase out
of its replay test.

### By text

```sh
borg memory forget --text -           # type the phrase, then Ctrl-D: a dry run
borg memory forget --text - --apply   # erase it
```

**Run it in your own terminal, not through an agent:** an agent's command line lands in its transcript.
`--text -` keeps the phrase out of your shell history and the process list; `--text "<phrase>"` works, but the
shell keeps it.

**How it matches.** The whole phrase at word boundaries: `nebula-key-77` is not found in `nebula-key-777`.
Case doesn't matter, and whitespace in the phrase matches any whitespace, line breaks included. A phrase found
nowhere changes nothing and exits 1.

**What it does.** A lesson, episode or constraint that holds the phrase is erased as if you had named its id,
with everything that takes along. Other lines that hold it go. Where Borg needs a line for its ids and counts,
only the field goes: a judge's reason, a statistics text, a presence prompt, an absorb's note (the lesson
stays absorbed), a hand-off's note, brief head or reason (the hand-off goes on). `reach-plan.json` is deleted
if it holds the phrase.

**Where it searches.** Only in a fixed list of text fields; the dry run prints the full list:

| Files | Fields |
|---|---|
| `lessons.jsonl`, `personal.jsonl` | Question, situations, consequence, history, overrides, facets, scope, a queen lesson's decision question |
| `episodes.jsonl`, `candidates.jsonl` | Task, agent text, correction, refused tool call, a regret's decision and fix |
| `constraints.jsonl`, `cues.jsonl`, `variants.jsonl`, `reach-plan.json` | Their texts, questions and reasons |
| `reasoning.jsonl` | Tasks, proposal, commit subjects |
| `outcomes.jsonl` | The judge's reasons, the check's reasons and design moves |
| `messages.jsonl`, `steer/inbox.jsonl`, `mesh/directives.jsonl` | Text; a hand-off message's note, brief head and reason |
| `absorbed.jsonl`, `queen/queue.jsonl` | The note; question, options, evidence, answer, dismissal, payload |
| `stats/events.jsonl`, `stats/backfill.jsonl`, `presence/<session>.json` | Text and reasons; the prompt |
| `handoffs.jsonl` and `handoff/` | Note, brief head, reason, a fenced session's refusal |
| `mesh/quarantine.jsonl` | The fields above, of every synced log |
| A session's state files, a Codex waiter's `listen/<session>.log` | Plain-text files whole, paths, commands and repo names included; of the others, the text fields |

A line too damaged to parse is searched whole.

**What it does not find:**

- **Names in bookkeeping.** Ids, email addresses, names, repos, paths, hashes, dates and numbers in their own
  fields are not searched, nor are the files that hold only those (`stats.jsonl`, `names.json`,
  `handoff/clones.json`, `experts.jsonl`, the mesh's member files, the team outcomes). A customer's name
  inside a repo name stays there.
- **A field a newer Borg added,** until the list names it.
- **Text Borg cut through the phrase.** It holds only a part. Search for the part that was kept; the dry run
  lists the cuts:

  | Text | Kept |
  |---|---|
  | Presence prompt | First line, 100 characters |
  | Statistics text | 160 characters |
  | A session's task | First 3,000 |
  | A correction, a veto's reason | First 1,500 |
  | The agent's proposal | Last 2,000 |
  | A review finding's details; its episode | First 800; first 1,600 of the prompt and last 1,600 of the account |
  | A message | 16,384 |

- **The presence of members' sessions** (`mesh/presence.jsonl`, the first line of each latest prompt), kept a
  day.

**What can bring it back.** Borg stores the phrase nowhere, so it can't guard against it:

- A session that is still running, or not read yet, whose transcript holds the phrase: a correction there
  comes back as a new episode. End such sessions, let Borg read them, then run the same erase again.
- A model call that runs during the erase may write the phrase into a reason. Run the erase again.
- A Codex waiter still listening writes on into the log the erase replaced; that text is gone when it stops.
- Teammates' lines that have not reached your machine yet ([Across the mesh](#across-the-mesh)).

**If it stops midway,** `borg status` and `borg doctor` say so. Only the same command with the same phrase
finishes it.

**What the output shows.** The dry run shows the phrase only in a terminal, `--apply` never does. If the
phrase is part of an id, a collective or repo name or a path, the output contains it and says so, and the
erase record keeps the id. If it is part of your git email, this erase's records leave your email out; records
of other erases keep it.

You can't redact only the phrase and keep the lesson.

### Across the mesh

In a team collective an erase reaches every member on `borg/mesh/16`. `--apply` writes a record for the team:
who erased, when, the ids of the team lessons and constraints, and the hashes of the synced lines removed. It
holds no text and never expires. If the collective doesn't sync yet, the record travels once it does. A member
revoked later still counts for the erases it signed before; one made `observe` later does not.

**What a member does.** After its next sync it erases those lessons and constraints with every version, their
episodes, the constraints ratified from them and its personal lessons learned from those episodes. It removes
the synced lines with those hashes, and never takes any of it back. A busy or interrupted erase finishes at
its next sync session. `borg mesh sync` prints how many lessons and constraints were erased.

**What stays with the members:**

- **An older Borg.** A member on `borg/mesh/15` or older (Borg 0.13 and earlier) gets no erase and keeps
  everything until it is upgraded and syncs. `borg status`, `borg doctor` and the web page name such members
  ([Versions](team-sync.md#how-a-sync-works)).
- **An `observe` member's erase** stays on its own machine, also if it becomes a writer later.
- **Personal lessons** that were never on the team are not named to it; only the synced lines the erase
  removed (a constraint ratified from one, a reasoning excerpt) go at the members. One withdrawn from the team
  is named, since members may still hold its team versions. The dry run says which ids travel.
- **A team lesson the record doesn't name** stays on every member, even if a member's own copy links it to an
  erased episode. So does a personal lesson a constraint was ratified from, with that constraint. Erase each
  by its id.
- **A team lesson with no line left in your store** is not named.
- **An unusual id** (over 128 characters, or with characters other than letters, digits and `-_#.`) does not
  travel.
- **The phrase of an erase by text** does not travel. A member drops the named lessons and lines, and keeps
  its own copies: its sessions' episodes, candidates, state, outcome reasons, statistics and presence, and
  reasoning that was not replicated.

**To erase a phrase from the whole team,** run `borg memory forget --text - --apply` on each member first, or
once each has synced with you, and then again on your machine. Otherwise a member's lines that had not reached
you (a new lesson or version, a constraint, a message, an absorb, a reasoning excerpt) bring the phrase back
at its next sync or with `borg notes fetch`.

**A veto you sent to another machine** made an episode of your words there. An erase by text that takes the
veto's message also erases that episode; a lesson learned from it goes only if it holds the phrase itself.
Once the message has expired (7 days after it was sent), only an erase by text on that machine does.

### What it cannot reach

**On other machines:** everything under [What stays with the members](#across-the-mesh), and:

- Messages to or from an erased episode's session, here and at the members, until 7 days after they were sent,
  unless an erase by text finds the phrase in them.
- The offer of a hand-off (note and head of the brief) in the log of a member that took or declined it, until
  an erase by text runs there.
- The presence the mesh already carried to the members, kept a day.
- A reasoning excerpt attached later, on a member that has not applied the erase yet. A member that knew the
  lesson or episode refuses it. One that held no line of the lesson may take it and keeps it.

**Outside Borg's store,** on this machine or elsewhere. The dry run lists each copy it can name:

- **The harness's own transcripts:** of the session the episode came from, and of every session the lesson was
  delivered to.
- **Git notes** with reasoning excerpts. The dry run prints the command that removes each locally. The notes
  ref's history and any remote keep it.
- **Hand-off briefs** on the repos' remotes, which `borg handoff done` removes, and the taker's copy in
  `<git dir>/borg-handoff/<id>/HANDOFF.md`, which you delete by hand.
- **Lessons an outside store absorbed** ([above](#handing-a-lesson-to-an-outside-store)).
- **What a model provider already received.**

An erase by id also leaves `<store>/listen/<session>.log`, the wake log of a Codex session. One written before
0.14 may hold lesson questions, and the dry run doesn't list it; an erase by text searches it. The log goes
when the session stops listening and is cut past 64 KiB.

**Other collectives.** An erase reaches one store. A lesson moved with `borg move` keeps its older versions
and episodes in the collective it came from, and an erase there leaves the moved copy. The dry run names the
other collective: run `borg memory forget <id> --dir <a repo of that collective>` there too.

## Reach and collectives

A correction about the code becomes a **team** lesson. A convention of one **repo** is delivered only there.
One about how *you* like the agent to work (commit style, AI attribution, branching) is **personal**:
delivered only to you, only in the collective it was learned in, and never synced. More: [Who hears a
lesson](configuration.md#who-hears-a-lesson).

Each repo path belongs to one collective: a **team** one syncs to its members over the [peer
mesh](team-sync.md), a **private** one (`"share": "local"`) never leaves the machine, and in an **off** repo
Borg's hooks do nothing; [queued jobs](commands.md#local-jobs) are still recorded, on this machine only. A
session reads only its own collective's lessons, and collectives never mix on their own. If a repo changes
collectives, its unlearned corrections wait until you move them; `borg doctor` names the command.

**Move a misplaced lesson** with `borg move <id> --to <collective>`, a dry run until `--apply`. The source
keeps a tombstone. A lesson another engineer is on is copied, never hidden from their team.

**Correct another collective** when one session touches two, such as an open-source library during team work:

```sh
borg correct --collective oss "Validate the input length before parsing"
```

Only these words go there, with the session's id and the email that collective's repo (`--repo`) knows you by;
never the session's task, the agent's proposal or this repo's email. In the session's own collective the task
and the agent's last proposal are recorded too (Claude Code transcripts). Run one command per collective the
correction concerns, the session's own included: once `borg correct` runs, the words the hooks captured are
set aside. Without it, a correction stays in the session's collective. The `borg` skill teaches your agent
both commands.

## The queen

The queen holds the decisions no lesson answers: open decisions from team documents, proposed constraints, and
questions about who should hear a lesson. At the first prompt of a session the agent asks you one question
about that repo, in Claude Code as a dialog, elsewhere at the start of its reply. Answer in the terminal with
`borg queen` and `borg queen ask`. `BORG_QUEEN_ASK=off` stops the questions. More: [Answering the
queen](commands.md#answering-the-queen).

The design escalates from memory to an expert repo, a live session and then you. Asking a live session is not
automatic; an agent can do it with `borg ask`:

![Escalation: memory, an expert repo, a live drone, the engineer](img/escalation.svg)

## Also included

- `borg why <file>:<line>` shows the redacted reasoning behind a commit and both ends of a decision → fix
  link. It is kept as a git note (`refs/notes/borg`) that Borg never pushes.
- **Expert repos:** a collective can name local checkouts of its dependencies. A turn that touches one gets at
  most three cited claims from that checkout, at the pinned version.

![Layers: harness hooks, the borg CLI, the local store and the turn-end check, the peer mesh, team trust](img/architecture.svg)
