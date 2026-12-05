# How one session learns

[← README](../README.md)

Everything on this page works in one plain interactive session, with no team. A team adds other
people's lessons ([Team sync](team-sync.md)) and changes nothing else a session does, on every harness
([Delivery](delivery.md), `crates/borg/tests/plain_cli.rs`).

A **drone** is one agent session. A **lesson** is what a correction becomes: a question the agent should
ask itself, the situations where it applies, and the consequence it prevents. A **collective** is one
shared memory for a set of repos and engineers.

![A correction becomes a lesson, changes another drone's work, reaches a colleague over the mesh and becomes long-term memory](img/one-correction.svg)

- [Sources of lessons](#sources-of-lessons)
- [Outcomes and the usefulness belief](#outcomes-and-the-usefulness-belief)
- [The pool log](#the-pool-log)
- [Saying no](#saying-no)
- [Memory](#memory)
- [Reach and collectives](#reach-and-collectives)
- [The queen](#the-queen)
- [Also included](#also-included)

## Sources of lessons

**Corrections.** Borg records an *episode* when you push back on the agent ("no, use a channel", in any
language) or reject a tool call with a reason (Codex records no rejected calls). Every prompt you type after
the agent's message is first kept as a *candidate*; at session end `borg learn` judges each session's
candidates in one model call (correction, task or neither) and keeps the corrections
(`BORG_CORRECTION_GATE=regex`: only English openers like "no" or "don't", unjudged). It then makes one
model call per episode and writes a lesson. A new correction on the same point updates the existing
lesson.

**Answers to the agent's questions.** When the agent asks you (Claude Code `AskUserQuestion`, omp `ask`,
opencode `question`, Codex `request_user_input`), your answer is an episode too, marked `via: answer`:
the questions and their options are what the agent proposed, your picks, typed words and notes the
correction. The learn call decides whether the answer holds a rule beyond its task; a pick that only
fits the task is no lesson. Answers are counted apart from corrections.

**Where they come from.** The hooks capture corrections live. Each harness's own transcript is read too:
at every turn end (Claude Code, omp, Codex: only what the turn added), at session end (all four, opencode
through its CLI export), and by every `borg learn` for a session left open and idle for a day. One
dedupe keeps the hook's episode and the transcript's as one. So a correction still arrives when a
harness stops telling a hook (Claude Code 2.1.312 sends no `PostToolUseFailure` for a rejected tool
call), and `borg doctor` warns when the transcripts name more than Borg holds
([The harness's own transcript](harnesses.md#the-harnesss-own-transcript)). `borg assimilate` reads the
same transcripts for the past ([Import](configuration.md#import-what-you-already-have)).
`BORG_TRANSCRIPT_CAPTURE=off` leaves the hooks alone.

**Team documents.** `borg assimilate --from-dir` condenses a checkout of written team knowledge into
scoped lessons, and its open decisions into queen questions ([Import](configuration.md#import-what-you-already-have)).

**Decision → fix links (regrets).** Some choices look fine and break weeks later. At session end Borg
links each landed commit to the earlier decisions whose lines it fixed. With `BORG_REGRESS=learn` a fix
becomes a lesson for the decision point; by default links are only recorded. How links are found, where
they are written and how to check them first: [Decision → fix links](configuration.md#decision--fix-links).

**Review → fix.** Most bugs never reach a commit. A workflow builds, a reviewer finds a problem, and a
fix step fixes it, all inside one session. `borg review-fix` reads the sub-agent runs of Claude Code
(workflows, and Agent-tool sub-agents; one a workflow's agent started joins that workflow's run), omp
(task agents), opencode (subagents) and Codex (spawned agents) at 0 tokens. It finds each reviewer
finding that a later fix step of the same run fixed and no verifier rejected. At session end those
findings become episodes, and `borg learn` words each as a question for the moment of building. On by
default; `BORG_REVIEW_FIX=off` turns it off. opencode, the Agent tool and Codex have no structured
output, so only reviewers told to answer in JSON yield findings there, and the Codex reader is built from
codex's serde names, not yet checked against a real spawned rollout. See
[Review → fix findings](configuration.md#review--fix-findings).

**Vetoes.** The reason of a `borg no` becomes a lesson at the next session end ([Saying no](#saying-no)).

## Outcomes and the usefulness belief

Each delivered lesson gets an `asked` outcome, and what follows is recorded against it: `changed` or
`ignored` (the judge's verdicts, below), `corrected` anyway,
`vetoed`, `regretted`, `tested`. These outcomes form each lesson's usefulness belief, which ranks it
against others for the model's pool and lets an unused one fade. Which of the lessons the model grades
are asked, handed over free or left for later is the selection policy's call: by default a policy that
learns from the same outcomes, refitted at the end of every `borg learn`, and deviates from the fixed
rule only where they show a gain; `BORG_SELECT=fixed` keeps the fixed rule ([Which lessons are
asked](delivery.md#which-lessons-are-asked)).
`borg debug memory <lessons.jsonl>` shows each lesson's belief, activation and state. `borg debug ope`
replays the hand-set weights offline against the logged asks, with their asking probability, and
reports; it never changes them. `borg debug select` does the same for the selection policy.

**The judge's verdicts.** A model call judges each delivery against the work around it, at a check
or at the session's end ([when](delivery.md)), and gives one of five verdicts with a short reason
(at most 240 characters, redacted, kept in the local outcome log only):

| Verdict | Recorded as | Means | For the lesson |
|---|---|---|---|
| `changed` | `asked_then_changed` | The work changed on the lesson's point and avoids its consequence | Counts for it; the delivery is settled |
| `ignored` | `asked_ignored` | The point came up and the work did not change | Counts against it; settled |
| `not_arisen` | `asked_not_arisen` | The point never came up in this work | Censored: says nothing of the lesson's use and moves no belief. The selection model and its replay read it as no change, what delivering it there was worth. At a check the delivery stays open (the point may come up later); the session-end judge's settles it |
| `consequence_remains` | `asked_consequence_remains` | The work changed on the point, but the consequence still follows | Measurement only; the delivery stays open for another try |
| `unclear` | `asked_unclear` | The judge cannot tell | Measurement only; stays open |

Before 0.7.5 the judge had three verdicts, and `asked_unclear` also held a change whose consequence
still followed; those records keep that meaning. That judge also wrote a point that never came up as
`asked_ignored`: of the questions judged since, about nine in ten that were not acted on never came up.
From 0.7.10 an `asked_ignored` by a judge before version 3 (the record's `judge`) is censored like
`asked_not_arisen`, so old lessons no longer carry those ignores against them. Team lines carry the
judge's version from 0.7.10; an older line's ignore is read as one from before 0.7.5. A placebo's verdict (a lesson judged blindly, never
shown) is measurement only, whatever it says. No belief, trust, statistic or team line reads an
unclear verdict, a remaining consequence, a point that never came up or a placebo's result.

At session end `borg learn --session` first judges every delivery no verdict settled yet, in batches
of one model call each with the session's work in view (read whole when it fits the judge's budget)
([Delivery](delivery.md)); a session whose end hook never ran gets the same pass when a later `borg
learn` settles it as idle. Then every delivered lesson that no correction followed settles as
`asked_not_corrected`, with the reason when it had no verdict (no model call came after it, the
judge's tries ran out, the session-end judge's included, a check's slots ran out, or the session-end
judge's call failed). A session whose lock another pass still holds is not settled until it lets go. That mark is censored: it counts as unknown, never as ignored, and a verdict counts on its own.

| Outcome | Weight in the belief | Set by |
|---|---|---|
| a correction after the lesson was asked | 2 | design |
| `vetoed` | 3 | design, no eval yet |
| `regretted` | at most half a correction | design; on while its offline check is inconclusive, see [Evidence](evidence.md#regret-credit) |
| `tested` | 0.5 (`TESTED_W`) | design, not evaluated |
| `asked_not_corrected`, `asked_not_arisen`, an `asked_ignored` from before 0.7.5, an unclear verdict, a remaining consequence, a placebo's result | none | censored or measurement only |

**Regret reaches back.** A regret learned as a lesson, from a later fix or a review finding, also counts
against the lessons asked in the deciding session before the decision: asking them did not prevent it.
The lesson it merged into takes the blame if it was asked; otherwise the asked lessons share it equally.
The blame grows with the fix's evidence (one signal 0.5, two 0.75, three 0.875; a review finding 0.5,
confirmed by a verifier 0.75). It costs 0 tokens, each regret counts once, and it weighs at most half a
correction, so a lesson that keeps being asked before decisions that break sinks slowly. One deciding
session's regrets give a lesson at most as much blame as that session had corrections (at least one),
so a long build whose work later took many fixes cannot outweigh every other session. A regret judged
"not a lesson", or one whose lesson went to a private store, blames nothing. Regret credit reads only
this machine's outcome log, so a decision made on another machine finds no asks here. `borg debug memory` and the page show it as
`regretted`; `BORG_REGRET_CREDIT=off` turns it off. Whether the default stays on is decided by a pre-registered
offline check: the belief with the regret term must predict later outcomes at least as well as without it.

**Green tests credit the question.** A session's own test runs count too. When a lesson was asked and the session's tests then failed and passed again, or passed after the
drone changed its work on the lesson's point, `borg learn` gives that lesson a `tested` result at session
end, once per session and lesson, at 0 tokens. The last run must pass; a pass before the question, a
question the drone ignored, a question whose point the judge found never came up (a verdict on that
question, not a placebo's or a hand-over's; unless the drone also changed on it), or a lesson only handed over as context earns nothing, and a correction or a
veto of the lesson in the session outranks it. Borg tells a pass from a failure by the shell call's
output: Claude Code and Codex send it, and the omp and opencode adapters send the last 4,000 characters
of a shell call's output (opencode with an `Exit code: N` line when it failed). A run whose result the
harness does not show counts as no run. That output stays on the machine; the `tested` outcome syncs to
the team like the others. `BORG_TEST_CREDIT=off` turns it off.

## The pool log

Which lessons the model is shown at a check is decided by one fixed order: the shortlist, then word
match × weight × trust, then newest first. Whether another order would find more of what the judge
applies can only be measured on what the model was shown. So every detached check (0.7.7) logs its pool
to `pools.jsonl` beside the store's outcomes, one line per check, failed calls included: every eligible
lesson in fill order with its role (in the prefix, drawn at the boundary, in the tail sample, not
shown), its exact chance to be shown ([The pool](delivery.md#which-lessons-are-asked)), the grade it
got, and the scores of the candidate orders a pre-registered switch test compares:

| Column | What it scores |
|---|---|
| `bm25q` | Today's word match of the work, before weight and trust; `w`, `trust`, `act`: the memory weight, the authors' trust, the activation behind the weight |
| `bm25f` | Word match of question, situations and consequence against the whole work, word weights from the store's lessons at the stop |
| `cue` | The lesson's best retrieval cue against the work's newest part; empty without cues |
| `mv` | Situations and cues against the design moves the model named at the session's latest earlier check; empty without them |
| `q` | The lesson's value from its earlier verdicts: each changed moves it a fifth of the way to +1, each ignored to −0.5, from 0; placebos count for nothing |
| `cos` | The cosine of the lesson's vector to the work's newest part; empty without vectors |
| `rrf` | Reciprocal rank fusion of `bm25f`, `cue`, `mv` (`bm25f` without moves) and `q` over the lessons the model was shown |

None of these reaches the pool, its order or the prompt; a test pins that the prompt is byte for byte
the same with and without cues and earlier moves. The order changes only once the switch test, fixed before any of this
data was read, passes. The log is local (never synced or shared), kept whole until that test reads it,
and its size is in `borg status`. Nothing is logged with `BORG_LEARN=off`, nor by a stop's own check
(`BORG_ASYNC=off`).

**Cues.** At the end of `borg learn`, one model call per new or reworded lesson writes ten short cues
in the words of the work where it matters again (prompts, paths and commands, proposals,
identifiers, design moves), with the correction it was learned from. They go to the store's local
`cues.jsonl`, never into the lesson: as facets they would change the word match now and travel over the
mesh. `borg cues` backfills a store learned before 0.7.7 (a dry run with its cost by default);
`BORG_CUES=off` stops `borg learn` from writing them.

**Miss causes.** For each first apply at grade ≥ 2 the fill order ranked low (past half the prefix, or
shown only by a draw), the logged scores name a mechanical cause: `no_word_match` (no word of the work
matched), `vector_only` (no word matched, the vectors found it), `demoted` (its words matched in the
pool's top half, weight and trust put it in the bottom half), `weak_words` (its words matched less than
half the pool's), `scope`, or `other` (the shortlist, ties, newest first). `borg status` and the
Conscience tab of `borg web` count them, folded from the log at 0 tokens.

## Saying no

`borg no <reason>` (or a prompt that starts with "borg no") is your veto of what a drone is doing. It
costs 0 tokens and has these effects:

1. Every lesson the drone was shown in the session loses credit, weighed above a correction, so lessons
   that did not prevent the vetoed work sink.
2. The reason becomes a lesson at the next session end, like a correction.
3. When the reason names an invariant of the system, Borg proposes it as a constraint in `borg queen`;
   only you can ratify it. A ratified constraint is a standing lesson: it reaches every later session on
   every harness that takes context (and your team's, through the mesh), as soon as its scope is named,
   an unscoped one at the first prompt, marked as a ratified constraint. It reaches only where the
   lesson it came from reaches: a repo convention's constraint stays in that repo. Nothing blocks work
   on it yet.
4. In the session, the drone is told to stop and not argue the veto back.

The measure is the *repeat-veto rate*: vetoes that repeat an earlier one, which should fall toward zero;
`borg web` shows it. Name a drone on a teammate's machine with `--session` and `borg no` sends it a veto
[message](commands.md#messages). It counts there only when the mesh admitted your machine as an `admin`
or `steer` member; that machine records the credit and the lesson, and its drone hears the veto at its
next prompt or tool call. A veto of work that already merged, from a session the
queen never asked you about, counts as a missed escalation in the queen's attention score, shown in the
queen view; nothing optimises it. See [Saying no](commands.md#saying-no).

## Memory

Use strengthens a lesson; disuse lets it fade. A lesson unused for about 54 sessions of its collective
goes dormant. Only a strong match wakes it, and nothing is deleted. The clock counts sessions, not days,
so a holiday erases nothing. A team lesson ages with every session of the collective, a teammate's
included; a repo convention ages only with sessions started in its repo
([details](configuration.md#who-hears-a-lesson)).
Dormancy deletes nothing; to remove a lesson and its text for good, see [Forgetting](#forgetting).

<p align="center"><img src="img/memory.svg" width="480" alt="Activation of a lesson rises at each use and decays between uses; spaced uses keep it above the dormancy line"></p>

### Handing a lesson to an outside store

A team may keep its settled knowledge somewhere else, for example a reviewed skills repo or a
handbook. Once a lesson is held there, Borg delivering it too is a second copy that can drift. Borg
does not know that store and never names it. Three commands hand a lesson over; the agent runs them
for the engineer ([commands](commands.md#learning)):

```sh
borg memory export --json                                   # every lesson's evidence
borg memory absorb L42 --note "skills/review@2026-10-30"    # held elsewhere now
borg memory release L42                                     # Borg delivers it again
```

**The export** is read-only and costs 0 tokens. It holds one record per lesson of the collective the
directory routes to; an `off` directory prints nothing. `--json` prints `{"schema": 1, "collective",
"lessons": [...]}`. Personal lessons (`personal.jsonl`) and their tombstones are left out. Every
text field but the ids (`id`, `supersedes`, `superseded_by`) and `reach` is redacted, the engineers and
an absorb's `by` too. A field the logs do not hold is omitted, never guessed.

| Field | What it holds |
|---|---|
| `id`, `version`, `repo`, `question`, `situations`, `consequence`, `area`, `scope` | The lesson as stored |
| `reach` | `team` or `repo` |
| `overrides`, `supersedes`, `superseded_by` | What it overrides, the lessons it supersedes, and those that supersede it |
| `source`, `origin`, `support`, `engineers`, `history` | Where it came from, how many episodes back it, who corrected it, and its old versions' wording |
| `memory` | The belief the conscience weighs it by: `alpha`, `beta`, `mean`, `ci95` (the Beta belief's 95% equal-tailed credible interval), the counts `changed`, `ignored`, `corrected`, `vetoed`, `regretted` and `tested`, and `activation`, `consolidated`, `dormant` |
| `breadth` | The distinct sessions that changed their work on it, and the number of distinct repos of those changes, as memory.rs counts them to consolidate it (a change without a repo counts as one more). Team lines carry hashed repos, so this is a count, never names |
| `placebo`, `tail` | Raw counts from this machine's outcome log: how often it was judged as a placebo or shown in the tail sample (`count`), and how often it applied (`applied`). No estimate and no threshold. Omitted when the log holds none |
| `absorbed` | `{note, ms, by, version}`, or `null` |
| `recurrence` | Absorbed lessons only: the episodes merged into it since the absorbed version |
| `last_change_ms` | The latest of its first correction, an engineer joining it, its episodes held here, an outcome naming it, and its last absorb or release |

`--absorbed` lists only absorbed lessons. `--since YYYY-MM-DD` lists lessons whose last change is on
or after that UTC day.

**Absorb and release** append one line per id to `<store>/absorbed.jsonl`: the id, `absorb` or
`release`, the time, the engineer's git email, and for an absorb the note and the lesson's current
version. Any member may write it. A lesson's state is its record that sorts last by time, then kind (a
release after an absorb), then the line's text, so neither line order nor arrival order decides. An id
the store does not hold yet is accepted with a warning and applies when the lesson arrives. A missing
file or a malformed line counts as no absorb, and so does a line stamped more than a minute (the
members' clock skew) ahead of this machine's clock. A command is stamped after the records of its ids
that it sees, so a release always takes effect over the absorb it releases.

**What an absorb does.** Borg stops delivering the lesson on every harness and every path that hands
lessons to a drone: early delivery, standing lessons, the queue of hand-overs, the stop's check,
the vector shortlist, `borg why`, and `borg debug recall`, `prefilter` and `vectors --query`. A lesson
the absorbed one replaced does not come back in its place. An absorbed lesson that a live lesson
supersedes stays hidden behind it, so the live lesson ranks as it did before. In a team collective the line syncs to the members
(`borg/mesh/15`); in a private one it stays on the machine.

**What it does not do.** The note is an opaque label: Borg redacts, stores, syncs and shows it, and
never reads, resolves or matches it. A note longer than 1,000 characters is refused: name where the
lesson is held, do not copy it. The state is what Borg acts on, not the note. An absorb never widens a
lesson's reach and applies only in the store it was written to. A constraint ratified from the lesson
is its own standing item and is still delivered. A lesson delivered before its absorb still gets the
judge's verdict on that delivery: that is evidence about the lesson, not a delivery.

**Recurrence keeps measuring.** Learning still sees an absorbed lesson. `borg learn` offers it for
merging, so a correction of the same concern can merge into it. Each episode merged after the absorb
counts as a recurrence: a sign the outside copy did not hold. The lesson stays absorbed. `recurrence`
is the latest version's episodes beyond those of the version absorbed. It is omitted when the absorb
recorded no version (the lesson was not in the store yet, or its line has no version) or the store no
longer holds that version's line. `borg status` prints `absorbed N, recurred R` per collective: R is
the number of absorbed lessons with at least one recurrence. borg web's Knowledge view marks absorbed
lessons with their note and recurrence, and `/api/memory` serves the export.

## Forgetting

`borg memory forget` erases lessons and episodes from borg's store on this machine for good: the text
goes from the store's lessons, episodes, logs and Borg's own backups, and borg keeps no copy of it.
Messages to or from an erased episode's session stay until they expire. What can bring it back, and
what it cannot reach, is [below](#what-it-cannot-reach).

```sh
borg memory forget L42            # a dry run: what would go, and what Borg cannot reach
borg memory forget L42 --apply    # erase it
```

**What is erased.** A lesson id erases the lesson, every version, team and personal, and the episodes
it was learned from. An episode id erases the episode and every lesson that lists it. Both follow the
links further, so an episode shared by two lessons takes both. A constraint's own id (`c…`, the id
borg asks about it under) erases that constraint alone, its lesson staying. The dry run lists the lessons, the
episodes and each file with the lines it would lose, and changes nothing. It reads while borg keeps
writing, so nothing it lists is guaranteed until `--apply`, which plans again.

**Where it goes.** Each file is rewritten in one pass: lines naming an erased id as a whole id go
(`L4` never matches `L42`). The lessons, episodes, candidates, constraints ratified from the lesson,
cues, reasoning excerpts, queen questions, inbox and mesh lines. A constraint is checked under its own
id, so that id is erased with the lesson, and the text logged under it goes too. The outcome log and
the statistics keep every line, id and count, so the team's numbers do not change; only the judge's
reasons and the graded whys of the erased lessons are cleared, and the text of a statistics event that
names an erased id or is an erased episode's own correction, veto or review finding. In session state, a hook's bookkeeping line of ids (`#borg-asked L1,L2`, a queue or cost
line) carries no text and stays, so the other lessons on it keep their asks. In the state files of an
erased episode's session, each line that holds its words goes too, since its prompt lines carry no id;
a session still running keeps the rest of its state. A line torn by a crash or a full disk that names
an erased id goes whole: no reader can read it, and it may hold the text. A session's presence
record, which `borg top` shows for a day, loses its prompt when that prompt was the erased episode's.
Derived caches (`beliefs.bin`, `select-summary.json`, and the vector index when it holds an erased
lesson) are deleted and rebuilt from what is left. The vector index is checked once the erase has
waited for any rebuild in flight, so a rebuild that read the lesson before the erase cannot put its
vector back. A file is written beside the original and renamed over it, so no backup of the text is left
behind; a file with nothing to erase is not written at all.

**What waits during an erase.** `--apply` holds the store's write fence (`<store>/.write.lock`, and the
same file in `BORG_STATE` when that lies outside the store) for its whole rewrite. Every borg writer of
a file the erase changes takes the fence around its write, so nothing borg writes meanwhile is lost or
brings erased text back. Files no erase or quarantine needs fenced (messages, which the mesh's
quarantine excludes by their own lock, the hand-off log) and removals take no fence, so an erase never
holds them up. The mesh's synced logs that the erase leaves alone (the statistics rollups, the team
outcomes, the absorbs) take it for the quarantine, so their writers wait for an erase too:

- A hook waits at most 1 s for all its writes together (a third of what the stop keeps for its
  records), then skips each write it could not make, as it does when any write fails, and answers the
  harness. The transcript sweep at a stop runs in the hook and waits the same, and so do the checks a
  stop starts in the background and a session's wake waiter (1 s for each look at its messages). A
  sweep whose state directory lies outside the store (`BORG_STATE`) does not wait for the store's
  erase: its placing of episodes tries the store's fence once and keeps its place in the transcript
  for the next sweep. `.write.skipped` beside the lock counts the writes given up, and `--apply`
  prints how many it caused.
- Other writers (`borg learn` and the transcript sweep it runs, the mesh, `borg move`, the web view)
  wait at most 60 s per write, then skip the write the same way, counted too.
- A writer takes the fence before a file lock a hook may take, and a fence taken while holding a file
  lock (such as a sweep placing episodes into another collective) is tried once instead of waited
  for. The one exception is the lessons' lock, which `borg learn` holds for its whole run and no hook
  takes: under it, `borg learn` waits for an erase as any command does. `borg move` takes the lessons'
  locks first too, then the fences, then the episodes' locks, so a move waiting for a learn run holds
  nothing a hook or an erase waits on. So no borg process waits for
  an erase while it holds a lock a hook needs, and an erase never holds a hook up for longer than the
  1 s above.
- A transcript sweep whose store's fence refused its episodes keeps its place in the transcript, so
  the next sweep reads that part again and records them. A store that cannot be written for any other
  reason loses that segment's episodes, and the sweep moves on. A session's end that exports the
  session instead (opencode) keeps no place: episodes its store's fence refused (an erase that held
  it past the 60 s wait) are not recorded.
- The mesh's quarantine of a revoked member's lines takes the fence the way an erase does, for the
  read and rewrite of one log, and the log's own lock inside it, which the writers of messages
  take instead of the fence. For the lessons it takes their lock first, so it waits for a `borg learn`
  run to end. So no line appended meanwhile is lost. Writers wait for it as for an erase. A round
  polls for the fence at most 10 s for all its logs together (the wait for a `borg learn` run is not
  part of that); past it, it leaves the log it is at, and the logs after it, for its next round, and
  `borg mesh revoke` and `borg mesh join` say which log was left.
- A peer's messages arriving while an erase or a quarantine holds the fence end that sync session with
  an error, nothing written; the peer offers them again at the next round.
- The erase waits at most 10 s in all for writers that hold the fences, then stops with "busy, try
  again", having changed nothing.

A rewrite of a 184 MB store took about a second. Learning that calls the model on an episode while the
episode is erased writes no lesson of it: the answer is checked against the erases under the fence, and
so is an answer whose prompt listed a lesson erased meanwhile (that episode waits for the next run, and
its session is not settled before). The same holds for the judge's reasons and a check's whys in
`outcomes.jsonl`, and for the plan of `borg reach`. A `borg learn` run (its candidates and the
session-end judge too), `borg reach`, `borg cues` and `borg facets` look at the erases again before each
model call: once an erase finished, they send the model none of its lessons, `borg learn` none of its
episodes and no erased lesson among the similar ones it shows with an episode, and the session-end judge
reads the session's state files again, as the erase left them. Writers of a borg version before the fence take none.

**Never learned again.** `<store>/erased.jsonl` records each erase: the ids, the episodes' session,
time and a hash of their words, and the hashes of the synced log lines removed. It holds no text.
Learning, the transcript sweep, `borg assimilate`, the regret links of git history, the review
findings and delivery consult it: an erased episode read again from a transcript, a fix link or a
workflow's log is not captured, and an erased lesson that arrives again is never delivered.
An erase that stops midway leaves `erasing.json`; it guards the same way, and a run again finishes it.

**Replay.** The erase rewrites the outcome log, so the checks logged before it name bytes that are
gone. `borg debug select` counts them as before an erase, like imported records, and does not fail
them.

### What it cannot reach

**Peers.** Erases do not travel over the mesh yet. In a collective that syncs, every member keeps the
erased lines of the synced logs (`lessons.jsonl` with every version and its question,
`constraints.jsonl`, `reasoning.jsonl`), and the next sync brings them back to this machine's files.
Borg never delivers a lesson it erased, but its text is on disk again. Stop the mesh on every member,
run the same erase on each, then start the mesh again; running the erase again on one machine removes
what came back. `messages.jsonl` is not erased either: a message to or from an erased episode's
session (a veto sent from another machine carries the engineer's words) stays, here and on the peers,
until it is dropped 7 days after it was sent. The dry run lists both.

**Elsewhere.** Copies outside borg's store: the coding harness's own transcript of an erased
episode's session, which borg captured the episode from, and the transcripts of the sessions an erased
lesson was delivered to, where the agent saw its question; lessons an outside store absorbed
([above](#handing-a-lesson-to-an-outside-store)); git notes of reasoning excerpts, which borg leaves
alone, local and pushed: the dry run prints the command that removes each one locally, and the notes
ref's history and any remote keep it; hand-off briefs on the repos' remotes (`borg handoff done` removes
those); and a session's presence the mesh already carried to peers. The dry run lists each one it can
name. One it does not: the wake log of a codex session's waiter (`<store>/listen/<session>.log`) that a
borg before this release wrote holds the questions of the lessons its wakes asked. This release logs no
lesson text there; the log goes when the session stops listening, and is cut once past 64 KiB.

**Other collectives.** `borg move` keeps a lesson's id in the collective it moves the lesson to, and an
erase reaches one store. Erased where it was moved to, its older versions, the episodes it was learned
from and their text stay in the collective it came from; erased there, its copy lives on where it went.
The dry run names the collective a lesson was moved here from (`placed.jsonl`), or says it was moved
away: run `borg memory forget <id> --dir <a repo of that collective>` there too.

## Reach and collectives

A correction about the code becomes a team lesson. One about how *you* like the agent to work (commit
style, AI attribution, branching) is personal: it stays in the collective it was learned in, in that
store's `personal.jsonl`, delivered only to you and never synced. A convention of one repo is delivered
only there. See [Who hears a lesson](configuration.md#who-hears-a-lesson).

Each repo path belongs to one collective, or to none:

- **team** collectives sync to their members over the [peer mesh](team-sync.md);
- **private** collectives (`"share": "local"`) never leave the machine;
- **off** repos are invisible: Borg returns before it reads or writes anything.

A session reads only its own collective's lessons.

**Isolation.** Collectives never mix on their own: a personal lesson never reaches your teammates or
another collective, nothing of the team reaches your private collective, and `borg reach` never
withdraws or re-sorts a lesson another engineer is on. A personal lesson is learned once, in its own collective, since its episodes and the
lesson share a store. When a repo moves to another collective, its corrections not yet learned stay
where they were captured and wait: `borg learn` never learns them in a store the repo no longer routes
to, and `borg doctor` names the `borg move <repo-path> --to <collective>` that sends them on.

**Crossing on your word.** A misplaced lesson moves with `borg move <id> --to <collective>`: a dry run,
then `--apply`. The target gets it as its next version and the source a tombstone that keeps its
episodes; a lesson another engineer is on is copied, never hidden from their team.

**Correcting another collective.** One session can touch two collectives' work, such as an open-source
library during team work. The agent records a correction about the library in its collective:

```sh
borg correct --collective oss "Validate the input length before parsing"
```

Into another collective goes only what the command says, with the session's id and the email that
collective's repo (`--repo`) knows you by: never the session's task, the agent's proposal or the email
of the session's repo. In the session's own collective it carries the task and the agent's last
proposal (Claude Code transcripts). Either is learned when the session ends. Run one command per
collective the correction concerns, the session's own included: once `borg correct` runs, the words
the hooks captured in the session's collective are set aside, so each collective learns only what was
said for it. Without the command, a correction stays in the session's collective; Borg never guesses
across a boundary. The `borg` skill teaches the agent both commands.

## The queen

The queen holds the decisions no lesson answers: open decisions from team documents, proposed
constraints and reach questions. At the first prompt of a session the drone asks you one
question of that session's repo: Claude Code in its question dialog, the other harnesses at the start of
the reply. Answer
in the terminal with `borg queen` and `borg queen ask`. See [Answering the queen](commands.md#answering-the-queen).

When memory cannot answer, the design escalates. Steps 1, 2 and 4 are built. Step 3, asking a live
drone, is not automatic; a session can ask one itself with `borg ask`:

![Escalation: memory, an expert repo, a live drone, the engineer](img/escalation.svg)

## Also included

- `borg why <file>:<line>` shows the redacted reasoning behind a commit, kept as a git note
  (`refs/notes/borg`, never pushed), and both ends of a decision → fix link: "→ fixed in Y" on the
  decision, "← decided in X → fixed here" on the fix.
- `borg top` lists the drones running across the team. `borg tell`, `borg ask` and `borg inbox` let
  sessions and engineers talk, on any harness and across machines; `borg pause` and `borg resume` hold
  or release a drone; `borg listen` wakes an idle session when a message arrives. See
  [Messages](commands.md#messages).
- **Expert repos:** a collective can name local checkouts of its dependencies. A turn end that touches
  one gets at most three cited claims from that checkout, at the pinned version.

![Layers: harness hooks, the borg CLI, the local store and the turn-end check, the peer mesh, team trust](img/architecture.svg)
