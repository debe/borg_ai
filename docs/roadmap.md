# Roadmap

This page lists what is open, with what would show it done, and what was tried and dropped.

- **Knowledge and learning,** most of the page. Next: a verdict for 95% of delivered lessons (90% and 88% in the two main
  stores on 2026-11-19), a readout of what withholding a lesson costs, and one of reworded lessons, due by 2027-01-20.
  Ranking lessons by value failed its replay. The learned pool order is retired: its estimates after rollout
  showed neither gain nor harm. Which lessons will change the work is still not predictable.
- **Messaging:** wider sync tests between two machines, faster first messages to a new remote partner, and erasing only a
  phrase instead of the whole lesson.
- **Scheduling:** nothing is planned on this page yet. It is on by default since 0.18. Whether builds finish sooner is not measured.

What 0.10.0 leaves open, each with what would show it done. Selection changes follow the rule of
0.6.0: checks written and dated before the change is built ([Evidence](evidence.md#lesson-selection)),
quality the objective, no cost cap. The numbers below were measured on 2026-11-19 at 0 tokens, on
copies of the author's two main stores (`borg status`, `borg debug select --replay`, `borg debug ope`
and the outcome logs); "a / b" gives the team store, then the open-source store. Older numbers carry
their date.

## Lesson selection: the path to fully adaptive

**Done means:**

- Every number that shapes which lessons are delivered, how, and how they are learned is either learned
  from outcomes under the gate, with its readout in [Evidence](evidence.md#lesson-selection), or fixed
  by a dated decision with its evidence in [Numeric constants](design/constants.md).
- The gate is open in the main stores (a team store and an open-source store), and the monitor has a
  harm bound.

**Today** (2026-11-19): the learned policy is the default. Its gate is open in both main stores (4.606
/ 7.148), and the monitor's bound shows no harm (+0.070 over 43 sessions / +0.032 over 24). P2 passes
with the full model. One readout is in: the question-count test, no effect (step 2). The placebo arm
had drawn 0 placebos in 626 checks since 0.7.6, 33 placebo verdicts ever; 0.10.0's withholding
replaces it as the not-now measurement, its readout due at 93 arisen placebos (step 5).

**Since live mode was removed (0.7.6, [why](delivery.md#live-mode-removed-in-076)) every readout comes
later.** Live checks were most of the graded checks: about 10× as many as the stops' in the live-mode
months (5,862 live calls). A session now makes only its stops' checks, so each target below that
counts checks or labels takes about that much longer to reach; the sessions targets are unchanged. The
question-count test draws on detached checks (channel `live`) since 0.7.7 (411 / 407 drawn).

The steps are ordered by what unblocks the rest.

### 1. Measurement that can be trusted

Every later readout reads these labels, this monitor and this status line.

**Done in 0.7.3** ([Evidence](evidence.md#lesson-selection)):

- A verdict goes to the delivery that earned it: a lesson handed over free, then asked, is judged on the
  question once answered (12 of the team store's 36 free "changed" verdicts had gone to the hand-over,
  and 15 questions in ended sessions were stuck open).
- The judge's cost line names the ids each call returned and those that matched no pending lesson.
- omp's calls ask a Sonnet-class model unless one is pinned (8 of 13 omp stop checks had failed at
  the deadline).
- The monitor's ESS and largest weight count only labels that can move its estimate, and a route's
  residual enters from 5 such labels (team store: ESS 9 of 127 at 42.3× became 24 of 29 at 2.4×).
- A session's settle closes every delivered lesson it left without a verdict, from sessions settled by
  0.7.3 on (the team store's copy had 307 delivered applies open in ended sessions).
- The graded record logs the pool budget its check filled to (`budget`).
- `borg status` says "gate spent" instead of "cold start" when the allowance is used up.
- The replay counts records copied from another store's log instead of failing P1 (open-source store:
  PASS, 50 imported), and `borg assimilate` no longer duplicates an episode a turn end captured.

**Done by 2026-11-19:**

- **The monitor's harm bound.** +0.070 over 43 learned sessions / +0.032 over 24.
- **Missing verdicts are explained.** The session-end judge leaves 1–3% of the lessons it is sent
  without a verdict. Per-check calls leave 40–42% without one; the session end then judges those.

**Still open:**

- **Delivered lessons get a verdict.** 90% / 88% of the lessons delivered in ended sessions are judged.
  Target: 95%.
- **Fresh copies confirm the verdict fix.** Done when copies taken after new sessions show no free
  verdict after a later question and no delivered lesson left open in an ended session. The 15 stuck questions
  settled before 0.7.3 stay open in the team store's summary, so the replay still reproduces the
  decisions made on it; closing them needs a dated re-settle.
- **omp's stop answers in time.** The faster model is an expectation, not a measurement. Kill: revert
  it if more than 20% of the next 20 omp stops fail, or P2 on omp's labels worsens by more than 0.01
  log-loss. Status counts a failed call at its deadline, so its p95 ("omp 24.8 s of 28.0 s") is the
  deadline, not the tail: show "p95 ≥ deadline" when failures reach the top 5%. The model calls' log
  does not name the model that answered.
- **Each store's log describes its own work.** 726 of the team store's 1,104 graded checks are this
  project's history from before the stores were split; a dated note decides whether it stays. A third
  store holds 698 of its 699 checks copied from the open-source store; pooled readouts leave it out by
  the files they are given, since its copies cannot be told apart by their offsets.

### 2. The question-count test's readout

- **Amended 2026-10-31:** due at 300 checks in at least 15 sessions with a draw, or 30 sessions; pooled
  over the two main stores, stratified by collective; intent-to-treat, with the share played per drawn
  count (`borg debug select --replay --file A --file B`, records copied from another store's log left
  out). Then: 243 checks in 7 sessions.
- **Stalled 2026-11-01:** the test ran on live checks only, and live mode was removed in 0.7.6, so no
  check draws a count now and the readout is no longer due on a date. Its draws so far stay in the log
  and count toward it. Done needs either a readout on what exists (243 checks, under the bar) labelled
  as such, or a stop design of the test (a stop's question blocks, so it is not the live test moved),
  pre-registered before it is built.
- **Drawing again since 0.7.7:** the test runs on detached checks (channel `live`), 411 / 407 drawn.
- **Done 2026-11-19: no effect** ([Evidence](evidence.md#lesson-selection)). Pooled over both stores,
  811 drawn checks in 56 sessions. Asking a grade 2 against handing it over: +0.041 [−0.121, +0.314]
  over 398 grade-2 lessons; per store +0.184 [−0.042, +0.498] / −0.082 [−0.294, +0.267]. Every
  dilution comparison, 2 to 7 asked against 1, has an interval spanning 0. The test keeps running. The
  readout reads only the top tested lesson; pooling lower positions would add power.

### 3. Decisions the data already answers

**Dated 2026-10-31** in [Evidence](evidence.md#lesson-selection) and
[Numeric constants](design/constants.md): the gate's allowance keeps scaling with the fixed rule's
modelled value at `risk` 0.1; the pool stays 12,000 tokens, and grows only on a gain above 0 with
latency measured near the larger size (0.7.3); the stop's prefilter stays at 8.0. The decision that
withholding is not learned and `NOT_PRIOR` fixed is superseded (Rules v3 amendment, 2026-11-19):
`NOT_PRIOR` is a prior with a fixed sd and the not-now coefficient is MAP-fitted; `NOT_LEARNED_UNTIL`
is display only.

**Done by 2026-11-19:**

- **The gate reopens.** `borg status` shows a positive gate in both main stores: 4.606 / 7.148.
- **One model for calibration and decisions.** P2 passes with the full model: log-loss difference
  −0.022 [−0.045, +0.001] over 1,485 units in 49 sessions / −0.026 [−0.059, −0.007] over 1,125 in 24.

**Still open:**

- **The pool's size.** The graded record logs the budget a check chose (`budget`, 0.7.3); the
  selection summary does not count a pool deviation yet. The revisit set for 30 judged applies past the
  budget is due: 126 / 102 tail lessons applied past it. Kill for any pool exploration: revert if the
  stop's p95 at the larger budget exceeds the harness's stop budget, or more than 2% of stop calls
  fail, over 20 calls.

### 4. Learning weights

`borg debug ope` finds 0 usable decisions in every store: the weights reach a logged propensity only
through the Thompson slot draw over a pool, which the default graded check never takes (ope.rs module
doc). `VETOED_W` and `CORRECTED_W` are fixed by dated decision (0 vetoes, 1–2 corrections after an
ask).

- **Proposed 2026-11-19: date `REGRET` and `TESTED_W` fixed.** `borg debug ope` still finds 0 usable
  decisions; the tail sample applied 126 / 102 lessons, but the off-policy mode over pool membership
  below is not built. Needs the engineer's decision.
- **`REGRET` and `TESTED_W` learn through the tail sample.** All regret credit comes from one session
  in the team store and two in the open-source store. The weights decide which lessons fill the pool
  when its budget forces a choice (173 of 195 pool checks in the team store), and the tail sample
  randomises exactly that choice, with its chance logged. Build: an off-policy mode over pool
  membership, each candidate weight (half, double) re-ranking the pool, scored on applies and judged
  changes, with a session bootstrap. Kill: date both weights fixed if after 10 more sessions any
  candidate rests on fewer than 30 tail-sampled lessons, or its ESS is under 30.

### 5. Learning quality: judging with the session's own evidence

- **Verdicts the judge can give, judged after the work** (0.7.5, replacing 0.7.3's wait for work after
  the delivery). The judge gives one of five verdicts with a logged reason: changed, ignored, not
  arisen (the point never came up; censored for the belief, no change for selection), consequence
  remains, or unclear. A live check never judged a free hand-over or a placebo; a stop's judge call
  does, and `borg learn --session` judges what is still open once more, in one call with the whole
  session's work (its prompts and touches, edits and answers, and the agent's messages). Before:
  unclear (`asked_unclear`, which then also held a remaining consequence) 77-79% of free and 86-100% of placebo verdicts, 58-62% live, 29-51% at the stop; a
  delivery's next judging check came after a median 0.5-0.8 minutes. Target: pure unclear below 10% of
  all verdicts and below 20% on the free and placebo channels over the first 150 free and placebo
  deliveries after release. Kill: revert the session-end judge if that free and placebo share is not
  below 40% by then; review the verdicts if lessons' belief means move by more than 0.05 on average
  against a replay without `not_arisen`. Cost: one extra model call per session with something open
  ([Evidence](evidence.md#lesson-selection)). **Met:** pure unclear 1–5% per channel since 2026-11-01.
- **The session-end judge judges everything, sized by what it reads well** (0.7.6). 0.7.5's one call
  saw at most 40 open deliveries and the newest 24,000 work characters, both unmeasured. 0.7.6 judges
  every open delivery in batches, one call each, each prompt within the judge's effective length per
  model, measured from its own cost lines (72,000 characters until they decide; one step up explored
  on a logged share of passes). A session too long for the budget is cut from each batch's earliest
  delivery on until a paid backtest of the three cuts (newest, after, ends) picks the default. Target:
  at least 95% of open deliveries judged, pure unclear below 10%. Kill: one call per pass again if
  batched passes are more than 10% unclear or more than 5% of batch calls fail
  ([Evidence](evidence.md#lesson-selection)). Open: 90% / 88% of delivered lessons in ended sessions
  are judged (step 1).
- **A check's work and lessons, measured the same way.** A check still reads the newest 24,000
  characters of the turn's work (`TAIL`) and judges at most 10 lessons (`MAX_PENDING`), two unmeasured
  guards kept for the stop's latency. Since 0.7.6 a check's cost line logs its prompt's size, so its
  answered share per size step can be read as the session end's is. Done when `TAIL` and
  `MAX_PENDING` are each either derived from the judge's effective length within the stop's latency
  budget or fixed by a dated decision with that evidence.
- **Relevance is the bottleneck.** 63–88% of verdicts now say the point never came up (early
  deliveries 87–88%). Withholding (below) measures what such a lesson is worth; a better pool or early
  bar (step 6) would deliver fewer of them.
- **Withholding as learned, gate-rationed placebos** (0.10.0, [Evidence](evidence.md#lesson-selection),
  Rules v3 amendment 2026-11-19). The fixed rule's placebo draw needs more than 10 applies in a check:
  0 placebos in 626 checks since 0.7.6, 33 placebo verdicts ever, all at rank ≥ 10. The learned policy
  now withholds a lesson it would deliver with ψ, the posterior chance that delivering it is worth 0
  or less, as a judged placebo; the gate bounds the cost. Value metric: the lift of delivering over
  withholding per grade among arisen verdicts, IPW, session bootstrap, pooled over both stores. Due at
  93 arisen placebos, about 310 draws. Kill: the monitor's revert; fewer than 5% of checks with a
  candidate withhold over the first 300 (retune or drop); fewer than 20 of the first 100 withheld
  placebos arose (drop). Flagged as not trusted if the arisen rate differs by more than 0.15 between
  arms or more than 30% of placebos are censored.
- **omp's labels catch up.** Labelled share of omp's questions: 27% against Claude's 39%; omp's free
  hand-overs end unclear 71% of the time, Claude's 49%. 18 omp questions saw no judge call after them.
  Re-measure over 10 omp sessions; if more than 10% of omp's questions still see no judge call, check
  whether omp sessions end before it runs.
- **Mistakes, not only recall.** P4 measures whether the right lesson reaches the agent. Whether the
  learned default avoids more mistakes is open until the online readout, or a paid review → fix run of
  the learned default against the fixed rule scored on mistakes (about $55 per arm, run only when
  asked).

### 6. Hand-set delivery cutoffs

- **Early delivery learns its bar.** It keeps today's rule (`RELATIVE` 0.5 of the best match's score,
  `EARLY_CAP` 5 lessons). 233 early lessons carry their relative score (`rel`; 7 on 2026-10-31).
  Lessons below the bar are never logged, so a lower bar cannot be judged; the below-bar sample is not
  built. Build: a blind-judged sample of 1–2 lessons just below the bar (`rel` 0.3 to 0.5) per early
  delivery, with its chance logged, then a learned bar under the gate.
  Kill: stop if after 30 sessions there are fewer than 30 judged below-bar labels, or the judge calls
  more than half of them unclear; until then a dated note keeps 0.5.
- **The other baselines.** The stop block's 10 lessons (`CAP`), the fixed rule's placebo draw's and the
  tail's 2 slots, and
  the judge's 2 tries stay baselines until steps 1–5 hold; each then gets a test or a dated decision.

### Smaller items

- The replay's cold start grows about quadratically with sessions.

## Lesson wording: what a lesson says

Selection is learned; the wording of a lesson never was. One fixed prompt writes it, and only merges
reword it. Since 0.15.0 every `asked` record carries the wording it delivered (`ver`).

**Measured (2026-12-08, offline):**
- **About 1 judged lesson in 5 is too broad.** It is delivered on every channel where its point never
  comes up, more often than chance allows.
- **Too broad costs most in early delivery.** "Never came up" verdicts: early 83%, live and queued about
  50%, the blocking turn end about 1%.
- **A one-shot rewrite of the too-broad lessons failed the offline replay.** It cut deliveries where the
  point never came up (−0.24) but lost too many where it did (−0.11, lower bound −0.19 against a −0.10
  bar). The rewrites generalised instead of narrowing and dropped the rare words the useful cases
  matched on.
- **The replay** (`borg debug wording`) reproduces past early and live deliveries at 0.84–0.99 within the
  last 28 days. Queued is reproduced at 0.52–0.72, and older sessions are not reproducible.

**Attempt 2 (run 2026-12-09; readout pending).**
- **The method:**
  - Several candidates per too-broad lesson: narrower, broader, or other trigger words, rewriting
    question and facets together.
  - Each is scored by the replay on the 28 days before the run, on channels it reproduces.
  - The original stays unless a candidate loses no useful delivery and cuts a useless one.
- **The run, on two stores:**
  - 59 lessons were flagged. 39 had no evidence: the replay never delivers them where their point came
    up, so they are not asked.
  - 20 were asked for $0.44 in all.
  - A candidate won for 6 (narrow 3, broaden 2, re-term 1); 14 kept their wording; 0% void.
- **The test** is on sessions after the run, at 117 labelled deliveries or on 2027-01-20.

**Ideas from world-model research, and their status:**

| Idea | Use here | Status |
|---|---|---|
| Configurator (LeCun, *A Path Towards Autonomous Machine Intelligence*) | a derivation prompt learned per knowledge area | waits for a rewrite that passes; two areas are weak as a whole |
| Counterfactual world models | a randomised old-vs-new arm to prove a rewording helps | served offline by the replay for now; a live arm only after an offline pass |
| Violation of expectation (surprise) | when to derive a lesson: when existing lessons failed to predict a correction | measured: surprise-born lessons come up less (.32 vs .41) but change the work more (.74 vs .51); no slice yet |
| H-JEPA, hierarchical planning | plan-level lessons early, edit-level lessons at the turn end | measured: early comes up .14 but changes the work .77 when it does; attempt 2 reports a 0-token "no early delivery" probe |
| VICReg / LeJEPA collapse | whitening the lesson vectors | failed: r@10 −0.044 |
| Value-guided planning | — | parked: too few positives |
| LLM-JEPA, VL-JEPA, PLDM, LeWorldModel, Causal-JEPA | — | not applicable: no model is trained here, or they are about vision and robotics |

**Too narrow** (a lesson not delivered where its concern recurred) cannot be diagnosed yet. Too few
replayable cases exist, and nothing records when a lesson version was learned. Recording that learn
time comes first.

## Lesson importance: value over frequency

The worry: as stores grow, lessons of small value fill the budget and push out the ones that change
the work. A lesson's weight today is its activation (how often and how recently it was used) times a
draw from its usefulness.

**Measured (2026-12-09, offline, 0 tokens):**
- **Severity is its own axis.** Reviewer severity (blocker to nit) is independent of how often a point
  comes up and of how often it changes the work. A pairwise consequence scale from the logged order of
  deliveries is valid but weak.
- **Ranking by value instead of frequency failed its replay.** Past checks of two stores (28 days each)
  were replayed with the weight replaced by the value posterior, P(the work changes | the point comes
  up), at the logged budget and at half of it. The pre-registered bars were all missed: the lessons
  that change the work were delivered less, not more, under pressure (−0.14, lower bound −0.24), and
  adding the severity scale made it worse.
- **Neither ranking tells a useful delivery from a wasted one.** Split by the real verdict, the value
  ranking drops deliveries that changed the work and deliveries whose point never came up at the same
  rate, and fills the slots with lessons that have no verdict there. Whether a lesson's point comes up
  depends on the check, not on the lesson's past value.
- **The waste is "never came up", not "ignored":** 73% of early deliveries; ignored deliveries are rare.
- `borg debug wording --ranking` runs such replays.

- **How much a change mattered, measured pairwise.** A model compared 3,480 pairs of real changes
  ("which prevented the more costly mistake?"), blind to frequency, store and severity ($7.76). The scale
  is consistent (78% of swapped repeats agree) and agrees with reviewer severity it never saw (τ 0.22,
  lower bound 0.16). Low-impact lessons are doc and cleanup sweeps; high-impact ones are races, hot-path
  cost and false PASS verdicts.
- **Today's ranking is indifferent to impact.** Under a halved budget it keeps high- and low-impact
  changes alike (0.49 against 0.52 mid-turn). Lessons of low impact take about a third of early delivery.
- **A learned ranking failed its replay (2026-12-10).** Each lesson was ranked by expected impact per
  token: the chance that delivering it changes the work, times its measured impact, divided by its size.
  The chance came from a model fit on past outcomes, with frequency, usefulness, relevance and the
  channel as inputs whose weights it learned. Fit only on the weeks before the replayed ones, about 500
  labels, it predicted the replayed weeks worse than a constant. Every bar was missed, and even with
  impact known in hindsight it failed. Impact did shift early delivery toward high-impact changes
  (+0.20 top minus bottom quartile, against −0.03 today), but not significantly.
- **This replay cannot prove a different ranking.** Labels exist only for what today's rule delivered.
  A ranking that swaps a third of the deliveries is scored as losing them, and what it swaps in has no
  label. The bars measure how far a ranking moves from today's, not whether it is better.

- **An off-policy test from the pool's own random draws works (2026-12-10).** Every check shows the
  grading model some lessons outside the ranking, drawn at random with a logged chance. Weighting their
  real outcomes by that chance values any ranking without the replay's bias; the logs hold enough of
  them (effective sample over 2,800 per ranking).
  - **Today's order barely separates value.** A lesson the ranking left out, shown by the random draw,
    changed the work as often as one it ranked in (0.87% against 0.90% per shown lesson).
  - **Impact runs against frequency of change.** Lessons whose past changes mattered most change the
    work less often (AUC 0.40 within the random draws), so weighting by impact gained nothing.
  - **A learned ranking by expected changes per token** fit 41% more (shorter) lessons into the same
    budget and gained +0.30 changes per check [+0.02, +0.60]. The pre-registered impact-weighted bar was
    missed (+0.25 [−0.06, +0.63]), and with exact chances only the gain is not significant.
  - **Paid judging cannot tighten it.** The noise is which few shown lessons the grader delivers (2%),
    not whether their point came up; even an outcome model that knew every delivery would narrow the
    interval by a fifth. A blind judge was built and reviewed, then stopped at $0.

**Pool ranking: learned order retired.** Both detached and synchronous checks use the [baseline
order](learning.md#ranking-the-pool). The separate delivery policy still learns at session end.

- **What ran (Slice R1, 2026-12-10).** Each collective fit its own ranking at session end, anchored on
  the baseline fill order, shortlist included. A held-out log-likelihood gate was tried first and
  dropped: it kept baseline on both stores. The deployed rule instead marked a fit reverted when the
  upper end of the 95% interval for logged minus baseline was strictly below zero and at least four
  of the newest 256 sessions had a nonzero total difference. That rule is now historical only.
- **Earlier replay.** Fit before the off-policy test's window and valued on it, R1's estimate was
  +0.21 changes per check [+0.01, +0.49] over the baseline's 0.57 (+38%). That historical replay split
  by check time only: a later verdict on an earlier check could enter the fit. `--fit-before` now cuts
  off verdicts as well as checks; the number above predates that correction.
- **Evidence after rollout.** On 341 checks from 20 sessions in the team store, the rolling learned
  orders were estimated at −0.237 changes per check versus baseline (95% session bootstrap −0.734 to
  +0.241). The initial model frozen at rollout was estimated at −0.031 (−0.361 to +0.293). Both
  intervals include zero. These off-policy estimates neither establish harm nor trigger the former
  revert rule. Retiring the feature was a product decision, not a statistical revert.
- **Early and queued delivery** keep their existing order. Early deliveries still log ranking features
  for offline analysis.
- **Relevance at the check stays the bottleneck:** no ranking tells which lessons will change the work.
- Pool budgets cannot be judged by replay until it reproduces the live and queued channels (0.75 and
  0.57 against the 0.80 anchor).

## Messages and the mesh

- **The two-node simulation covers more of the sync.** `crates/borg-mesh/tests/two_nodes_cli.rs` runs
  a Claude Code and an opencode session across two nodes through the real merge, without a network. Not
  yet covered: the membership exchange and quarantine, the `borg/mesh/13` (0.5) path, the gate before
  lines leave, the frame budget's "the rest goes next session", the daemon's dial and retry loop, and
  clock skew between nodes.
- **A remote pair's first messages.** Until a remote node acknowledges one of a pair's messages, the pair
  is paced at 0.5.0's rate (one per 10 minutes); afterwards the window. Pair-local and from synced data
  by design; worth revisiting once 0.5 nodes are gone.
- **Redact by text.** `borg memory forget --text` erases every lesson and episode whose text fields
  hold a phrase, whole, from a fixed list of fields per file, the hand-off files and a codex waiter's
  wake log among them ([By text](learning.md#by-text)). Next: redacting only the phrase and keeping a
  corrected lesson, and finding a phrase a cut text holds only part of.
- **A forged line stamp.** `now - ms` in the message log's expiry overflows in a debug build for a
  forged stamp near `i64::MIN` (release wraps and keeps the line). Changing it changes which lines every
  node keeps, so it needs a protocol decision.

## What a mesh session and the web page still cost

Measured on 2026-11-12, counting fixed work rather than wall-clock time, on a copy of a team store
(a 16 MB statistics log). Reading the store is no longer the cost; what is left:

- **A session that stores a lesson reads every lesson to index it.** The model is loaded once per
  process now, and a session without a lesson does no vector work, but one lesson still costs 2.85× the
  mesh work (104 M instructions against 36.5 M): `vectors::engine::update` parses all of
  `lessons.jsonl`, hashes every lesson's text and opens and commits the index. Following the file
  (`follow`) would embed only the appended lessons. A process that indexes also peaks at 1.88 GB of
  heap, mostly SeekStorm buffers it never touches (RSS peaks near 0.5 GB).
- **The statistics log keeps every version.** 94% of its lines are superseded. Dropping them locally
  does not work: reconciliation compares hash sets, so peers send them back. This needs a protocol
  decision.
- **The web page's heap peak is the stats view's decisions.** With 8 requests at once the peak is
  94.4 MB; `ope::decisions_in` holds 46.9 MB of it. `stats::current` reads this node's
  `stats/{backfill,events,ignores}.jsonl` whole on every request: 93% of its instructions (222 of
  236 M per call). The statistics log itself is now read whole once, then only what was appended.

## Context borg reads

- borg judges a session by its prompt, its tool calls, its edits and the agent's last message. It never
  reads an omp session title or a separate plan file. If intent often lives only there, reading them is
  a small adapter change.

## Tooling

- borg-eval's runners still bound each paid drone run with `--max-budget-usd`. It is a guard on paid
  evaluation runs, not on the product; keep it or drop it by decision.
- borg web's Conscience view has a branch for a fixed default that no longer occurs; remove it at the
  next rebuild of the page.
