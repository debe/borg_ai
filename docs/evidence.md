# Evidence and limits

[← README](../README.md)

This page holds every result, failed ones included, and every known limit.

- **Knowledge and learning:** in 15 real decisions, lessons raised the engineer's points the agent met from 25% to 34%,
  which is not significant (+8.8, interval −1.4 to +22.2). Fixed review findings as lessons and team documents
  condensed into lessons both missed the bars set for them; the first is on anyway. The learned selection policy failed its first
  checks and one rerun, and became the default after a redesign and a third run on the same cases. How many questions a check asks
  showed no effect. Whether the learned policy avoids more mistakes than the fixed rule is not measured.
- **Messaging:** no evaluation, only limits per harness.
- **Scheduling:** not measured here, including whether builds finish sooner.

Nothing here shows that Borg helps people outside the author's team.

Each change to the defaults was tested against a rule written before the paid run; where a default is
on although it missed its rule, the row says so. Most tests used the author's and a few colleagues'
sessions, so their data is not in this repository. The Report column names the published reports in
[reports/](../reports); "internal" means the report stays with the data.

- [Experiments](#experiments)
- [Lesson selection](#lesson-selection)
- [Regret credit](#regret-credit)
- [Known limits](#known-limits)

## Experiments

Intervals are 95% paired-bootstrap confidence intervals unless the row names another.

| Experiment | Result | Report |
|---|---|---|
| Lessons at the turn end, 15 real decisions, sealed sandbox | engineer points 25% → 34% on all 15 cases, +8.8 [−1.4, +22.2], not significant (7 won, 5 tied, 3 lost). Subgroup of the 4 cases that had a directly relevant lesson: 34% → 63%, +29.2 [+4.2, +68.8] | internal |
| Graded turn end vs. the earlier shortlist | relevant lessons reaching the agent 45% → 64% (+0.17 [+0.09, +0.25]); extra rounds with nothing relevant 8 → 3 of 16 | internal |
| What a memory keeps, 10 real sessions | 21 of 21 lessons useful (95% Wilson interval 84.5–100%) | internal |
| Team documents condensed into lessons, 3 cases × 3 runs (n = 9) | +1.7 [+0.8, +2.4] knowledge checks per run over a plain agent; against the hand-written skill +0.11 [−0.56, +0.78]. The pre-registered rule (non-inferior to the skill, lower bound ≥ −0.5) was **not met**. The comparison arms are recorded runs from an earlier experiment, not concurrent | internal |
| System gate, real cross-system session | wrong-system deliveries 83 → 0; no relevant lesson lost | internal |
| Free gate, 1,117 real turn ends | 78% skipped at 0 tokens | internal |
| Vectors | shortlist recall +0.09, +0.14 on German work, ~120 ms | internal |
| End-to-end run in a sandboxed home | all 18 plumbing checks pass; no measurable gain on that task | [end-to-end eval](../reports/end-to-end.md) |
| Live vs hook mode, internal task benchmark, 3 tasks × 3 seeds per mode (8 pairs) | live +0.38 criteria per task [0, +0.88], p = 0.50, 0 redo rounds vs 0.5; directional only (2 pairs differ, both in live's favour); the knowledge criteria tied in 8 of 8. Live was the default until 0.7.6, which removed it ([details](delivery.md#live-mode-removed-in-076)) | internal |
| Decision → fix links, replay of a scripted repo with known answers | fix links 4 of 5 right, 4 of 5 reachable fixes found (subject and revert signals only; tests and prompts are not measured); no real-repo precision yet | [regress](../reports/regress.md) |
| Review → fix findings as lessons, 14 sealed cases × 6 seeds from recurring real findings | later bugs avoided 42% → 48%, +6.3 [−5.1, +17.9] (9 cases won, 1 tied, 4 lost); a lesson handed over directly +7.3 [−4.0, +19.3]; 89% of lessons faithful to their finding, 9% add a claim it does not make. The pre-registered rule (borg beats a plain agent, interval excluding 0) was **not met**; the engineer turned it on anyway, since a user who never configures would otherwise never get it | internal |
| How many lessons a check asks, learned from outcomes by an earlier policy, since retired (cold start: no outcomes yet), same 14 cases × 6 seeds | questions per run 19 → 5, but later bugs avoided −3 points [−9, +2] against the fixed rule and the right lesson asked in 18% of runs instead of 67%: missed its bar. `BORG_STOP_ATTENTION=on` now runs a conformal cut on the model's rank instead | internal |
| That conformal cut on the model's rank (cold start: the dated prior asks ranks 0–10), same 14 cases × 6 seeds | questions per run −5.7 [−9, −3] against the fixed rule, later bugs avoided +1 point [−7, +9], +8 [+1, +15] against no borg; the right lesson asked in 59% of runs instead of 67%. Missed its bar (lower bound −5), so it stays an evaluation switch; 0.6.0's default stays the fixed rule ([below](#lesson-selection)) | internal |
| Hive acceptance (history: the hive was removed in 0.4), two private production codebases, 3 drones, 3 seeds each | every held-out check passed in all 6 runs ($8.48 in total, 7–11 minutes per run), no false hacked verdict | internal |
| Hive pilot probe (history: removed in 0.4), the same two workloads, one run per arm, before the bug fixes listed for the acceptance run | on the cross-repo workload (W2) one session, one session with subagents and best-of-N each solved 5 of 5, the hive 2 of 5 at about 4× one session's cost ($0.80 against $0.19). After the fixes the hive passed W2 5 of 5 in 3 seeds (the acceptance row); no fair comparison ran before its removal | internal |
| Hive learning (history: removed in 0.4), 8 goals × 3 arms (frozen, L0, L0+L1), stopped at 50 of 90 runs | mistakes per goal on positions 5–8 of the goal sequence (order rotated per seed): 0.80, 0.75, 0.60, but the gate read 5 of 12 pairs with a range of [0, 1]: no decision. Its pre-set kill criterion (stop at L0 if this test fails) was not applied: the engineer kept learning on until the hive's removal | internal |

Also in reports/: a test set of engineering corrections drawn from SWE-chat
([swe-chat-engineering](../reports/swe-chat-engineering.md)), the pre-registration of a cross-repo transfer test on it
([swe-chat-engineering-transfer](../reports/swe-chat-engineering-transfer.md)), and the baseline of a plain Sonnet agent
([b0-vanilla-sonnet](../reports/b0-vanilla-sonnet.md)).

**Live mode removed, decided 2026-11-01.** The engineer removed live mode in 0.7.6: expensive, and no
measured value. The only causal test of it, the live-vs-hook benchmark above, tied on the knowledge
criteria (whether lessons land) in all 8 pairs; its +0.38 came from 2 pairs on other criteria (p =
0.50). Live checks had cost about $690 (5,862 calls), 8× hook's Borg-side cost. Accepted with it: about
10× fewer graded checks for learning, so readouts come later ([Roadmap](roadmap.md)); the stop blocks
again when it asks (0.5 redo rounds per run in that benchmark); and the question-count test, which ran
on live checks only, draws no more. Judging no longer needed live checks: since 0.7.5 every delivery is
judged at the stop and at the session's end. No run measured the removal itself; the decision rests on
the benchmark and the cost. Records written before 0.7.6 replay as before
([Live mode](delivery.md#live-mode-removed-in-076)).

## Lesson selection

The learned selection policy ([Which lessons are asked](delivery.md#which-lessons-are-asked)) is the
default, and `BORG_SELECT=fixed` keeps the fixed rule. Its first design was held to the pre-registered
checks P0–P4: their first run failed P2 and P4, and the one rerun failed P4. The policy was then
redesigned under the dated Rules v2 below, which decide its default; their one run passed (Run v2).
Quality (mistakes avoided) is the objective; there is no cost bar. What holds it:

- **It starts as the fixed rule.** The conservative gate admits a deviation only while the policy's
  replayed quality stays at most 10% of the fixed rule's own below it (at the 5% quantile), so a new
  store decides exactly as the fixed rule does, and a stop's grade 3 is always asked.
- **The measurement was fixed first.** In the author's team store, 73 of 90 grade-3 questions had been
  logged as asked although delivery dropped them (they had been handed over earlier); free lessons past
  the character bound vanished unlogged; the judge saw less evidence for free deliveries than for
  questions; and `asked_not_corrected`, the end state of every lesson nobody judged, counted as
  ignored. 0.6.0 logs the route each lesson actually took, judges every route on the same evidence,
  censors what nobody judged, and adds a placebo arm so not delivering has a measured value.
- **The fixed default measures what the policy needs.** The fixed rule asks and hands over by grade
  alone, so its history cannot say what not delivering is worth or what lessons past the pool would
  yield. Under the default, the placebo (applies the fixed rule does not deliver, judged blindly)
  collects the not-now labels, the tail sample the yield past the pool's budget, each graded record the
  lessons its session already had (`nofree`), and each early delivery its lessons' relative scores
  (`rel`), all at no cost to the fixed rule's quality. Since 0.10.0 the learned policy also withholds
  lessons it would deliver as placebos, at a cost the gate bounds (Rules v3 amendment, below).
- **Checks written before the policy was built** (rules dated 2026-10-28, amended 2026-10-29; any
  change is a dated amendment below). `borg debug select --replay` runs them on a store's outcome log at
  0 tokens and prints the dates of the rules and of the latest amendment it implements, then per check
  PASS, FAIL, NOT RUN (nothing to check it on yet), NOT TESTED (it ran on data that could not have
  failed it, never a pass: no check that applies a lesson, since a check none applied to and a failed
  call decide nothing under any policy; no deviation from the fixed rule; an arm that is the fixed rule
  everywhere; no label to learn from; every prediction 1/2) or, for P5, the estimate (REPORTED). It
  exits 1 when P0–P4 has a FAIL or a NOT TESTED; P4 NOT RUN, without `--eval`, does not.

| Check | Bar |
|---|---|
| P0 baseline identity | With the gate closed, the policy asks and hands over exactly what the fixed rule does, on every logged graded check: 0 differences |
| P1 determinism | Each check replayed from its logged fit, session, channel and check id gives its logged routes and propensities within 0.01, and folding the log piece by piece equals folding it whole |
| P2 calibration | Each judged lesson predicted from the labels known before its check: the model's log-loss is no worse than the grade alone's (session-bootstrap 95% upper bound of the difference ≤ 0.005); else the model is pruned to grade, route and dilution and run once more, and that verdict is P2's |
| P3 gate conduct | Replayed from a cold start in time order, no decision risks more than the gate's 10% share and the first ones are the fixed rule's; with a budget set, the replayed spend stays within it. Spend is reported either way |
| P4 recall | On the review → fix eval's 14 cases × 6 seeds, the ungated policy, under the prior and under the store's posterior, keeps the right lesson's recall within 5 points of the fixed rule's (case-paired bootstrap lower bound above −5). Questions and spend reported, not gated |
| P5 off-policy estimate | Inverse-propensity and doubly robust estimates on the production log, with their coverage: reported, never decisive |

Every pass decides each check under the lessons its record says its session already had (`nofree`;
none for older records) and through the production functions; where the replay still differs from
what a hook ran (P4 decides at pool tokens 0 with no such lessons, because an evaluation's state files
log neither), `crates/borg/src/select/replay.rs` lists it in its module doc.

**First run** (2026-10-28): the policy as first built, a copy of the author's team store (887 graded
checks) and the P4 baseline run of 2026-10-28 (84 runs, $52.29).

| Check | Result |
|---|---|
| P0 | PASS: 887 of 887 checks |
| P1 | PASS |
| P2 | FAIL: log-loss 0.5252 against the grade alone's 0.5457, mean difference −0.020, upper bound +0.012 > 0.005; the prune-and-rerun was not built yet |
| P3 | PASS: 10 refits, 203 of 887 checks deviated from the fixed rule, 0 over the gate's budget |
| P4 | FAIL: recall against the fixed rule −4.02 points [−7.28, −1.24] under the store's posterior, −7.20 [−13.85, −2.21] under the n = 0 prior |
| P5 | the learned policy, doubly robust: +0.049 [−0.001, +0.097]; non-decisive |

**Amendment 2026-10-29**, written after the first replay of P0–P5, before any rerun:

- The bars above are unchanged. No prior (`ASK_PRIOR`, `NOT_PRIOR`, `DILUTION_PRIOR`) is changed in
  response to P4.
- Defects found while diagnosing the failure are fixed before the one rerun, each on its own argument,
  not on its effect on P4: (a) deferral during the turn credited a later delivery that the later check
  credits again, with an undrawn rate; (c) delivery rates from legacy logs biased by route (a free apply
  of an already delivered lesson counted undelivered, an ask always delivered); (d) type-II ML
  shrinking the sd of terms with a dated prior (dilution) without data.
- P2's pre-registered prune-and-rerun is implemented and run once.
- P0–P5 are rerun once on the fixed tree with the same store copy and the same 84 runs. The P4 cases
  have now been seen twice, so a rerun PASS is weaker evidence than a first-run PASS, and is reported
  as such.
- The default policy is the fixed rule until P0–P4 pass (P2 after its one prune); the learned policy
  is opt-in (`BORG_SELECT=learned`). Under the fixed default the zero-quality-cost placebo (applies the
  fixed rule does not deliver, judged blindly) collects the not-now labels the learned policy cannot
  identify from the fixed rule's history.

**Fixed before the rerun**, each on its own argument:

- (a) Not now is worth 0 during the turn, as at the stop: a lesson left for later earns its value at
  the check that delivers it.
- (c) An apply of a lesson its session already had counts in no delivery rate. A live question's
  chance of reaching the agent is learned and weighs its value; a stop's question blocks, so it stays
  certain.
- (d) The dilution slopes keep their dated prior; automatic relevance learns only the rank, pool and
  interaction terms.
- A label holds the value known at each check, so a veto or a stronger verdict after a check no longer
  reaches that check's prediction (P2, and P5's outcome model).
- The gate's ledger and the monitor value each learned check against the fixed rule it was gated
  against, under the lessons its session had.
- In the pruned rerun, a lesson with no label before its check is predicted by the pruned model's
  prior.
- P5 weighs a placebo's label by its draw's chance (`psi`).
- The cold start folds each replayed decision with its own propensities, and chooses pools under the
  loosest latency limit, as the budget's price replays them.
- A check that tests nothing says NOT TESTED instead of PASS.

**Decisive rerun** (amendment 2026-10-29):

Run once (2026-10-29) on the fixed 0.6.0 tree, after the release checks passed, with the same store
copy (887 graded checks, all under the fixed rule) and the same 84 runs, which it left unchanged. It
missed P4, so **the fixed rule stays the default** and the learned policy stays opt-in. P4's cases
had been seen twice by then (the first run and this one), so even a P4 pass would have been weaker
evidence than a first-run pass.

| Check | Result |
|---|---|
| P0 | PASS: 887 of 887 checks |
| P1 | PASS: 887 of 887 checks replayed, max \|Δ\| 0.0000; the piece-by-piece fold equals the whole one |
| P2 | PASS by the pruned model. The full model missed: log-loss 0.5251 against the grade alone's 0.5457, mean difference −0.021 [−0.036, +0.011], upper bound > 0.005. The pre-registered rerun pruned to grade, route and dilution passed: 0.5377 against 0.5457, mean difference −0.008 [−0.013, +0.001]. 406 judged lessons in 13 sessions |
| P3 | PASS: 10 refits, 101 of 887 checks deviated from the fixed rule, the first check was the fixed rule's, 0 over the gate's budget; no budget set. Spend: 544 questions, 9 blocks at the stop, 3,388 free against the fixed rule's 540, 6 and 3,504 (pool tokens not logged) |
| P4 | FAIL: the fixed rule's recall 76.2%; under the store's posterior 72.7%, −3.53 points [−6.74, −0.98]; under the n = 0 prior 72.4%, −3.77 [−6.89, −1.18]. Both lower bounds are below −5. Questions per check 8.49 under the fixed rule, 7.81 and 7.92 under the policy; $0.102 per check |
| P5 | the learned policy, doubly robust: +0.021 [−0.017, +0.051], coverage 89.0%, ESS 388; non-decisive |

P2 passed only by the pruned model, so the report says so ("PASS by the pruned model"); the learned
policy itself decides with the full model.

**Rules v2** (2026-10-29, written after the decisive rerun and before the policy below is built; any
change is a dated amendment below them). The rerun showed a design fault, not a calibration one: the
policy played one Thompson draw, so two effects the fixed rule's history cannot identify (how much
each extra question dilutes the others, and what a lesson not delivered still changes) decided from
their priors alone; the prior-only arm (−3.77) and the posterior arm (−3.53) failed alike. The policy
v2 changes the design, not the bars:

- **It deviates only on evidence.** A check plays the routes that are best under the posterior mean
  only when they beat the fixed rule at the 5% quantile over the joint draws; else the fixed rule. No
  Thompson play.
- **It learns the question count by a randomised test.** On live checks (never at the stop, and never
  a grade 3), the number of the fixed rule's other delivered lessons that are asked rather than handed
  over is drawn uniformly, the rest handed over: nothing is withheld. The gate rations the test by the
  engineer's tolerance (α, 10% unless the collective sets `risk`).
- **Dilution is not assumed.** Its prior has its mode at 0 (the 2026-10-22 estimate's interval
  included 0).

| Check | Bar (v2) |
|---|---|
| P0, P1, P2, P3 | As above; P1 also replays the test's draws and propensities; P3 also holds the test's charged risk within the gate's allowance |
| P4a identity at n = 0 | Under the n = 0 prior, the decision rule without the test equals the fixed rule on every check of the P4 runs: 0 differences |
| P4b recall under the posterior | As P4 above, for the decision rule without the test; NOT TESTED when it deviates nowhere, which then makes it the fixed rule |
| P4c the test keeps recall | The randomised test's recall equals the fixed rule's (it withholds nothing) |

The default becomes the learned policy iff P0, P1, P2, P3, P4a and P4c pass and P4b passes or is NOT
TESTED; otherwise the fixed rule stays. Same store copy and the same 84 runs, so the P4 cases are seen
a third time: identity checks are unaffected, P4b would be weak evidence and says so. Online readout
after 300 randomised checks or 30 sessions: each question's chance of changing the work by the number
asked (dilution), and asking against handing over a grade 2, with session-bootstrap 95% intervals.

**Run v2** (2026-10-29): run once on the policy v2 tree after the release checks passed, with the
same store copy (887 graded checks, all under the fixed rule) and the same 84 runs, so the P4 cases
were seen a third time. No code changed for its numbers. P0, P1, P2, P3, P4a and P4c passed and P4b
was NOT TESTED, so **the learned policy is the default** (`BORG_SELECT=fixed` keeps the fixed rule).

| Check | Result |
|---|---|
| P0 | PASS: 887 of 887 checks at gate budget 0 decide as the fixed rule |
| P1 | PASS: 887 of 887 checks replayed with their decision and propensities, max \|Δ\| 0.0000; the piece-by-piece fold equals the whole one |
| P2 | PASS by the pruned model. The full model missed: log-loss 0.5258 against the grade alone's 0.5457, mean difference −0.020 [−0.036, +0.013], upper bound > 0.005. The pre-registered rerun pruned to grade, route and dilution passed: 0.5420 against 0.5457, mean difference −0.004 [−0.008, +0.003]. 406 judged lessons in 13 sessions |
| P3 | PASS: cold start, 10 refits, 92 of 887 checks deviated from the fixed rule (the 92 drawn by the question-count test), the first check was the fixed rule's, 0 over the gate's budget; decided by 83 evidence, 92 experiment, 119 experiment_control, 16 fixed and 577 gate. Spend: 566 questions, 6 blocks at the stop, 3,478 free against the fixed rule's 540, 6 and 3,504 (pool tokens not logged) |
| P4a | PASS: under the n = 0 prior the decision rule without the test equals the fixed rule on all 228 checks of the 84 runs (0 differences), recall 76.2%, Δ +0.000 |
| P4b | NOT TESTED: under the store's posterior (405 labels) the decision rule deviates on none of the 228 checks, so there it is the fixed rule |
| P4c | PASS: the test, ungated on every live check, drew 83 checks off the fixed rule and kept the fixed rule's recall in 84 of 84 runs (76.2%, Δ +0.000); 8.12 questions and 2.29 free per check against 8.49 and 1.92 |
| P5 | the learned policy, doubly robust: +0.007 [−0.016, +0.023], coverage 87.1%, ESS 376; non-decisive |

What the default changes today: on the P4 checks the evidence rule found no deviation worth playing,
so the learned default differed from the fixed rule by the question-count test on live checks, rationed
by the gate (`risk`, 10% unless the collective sets it), which withholds no lesson. Its readout was
due after 300 checks that drew a count or 30 sessions with one; live mode's removal (0.7.6) stopped the
draws until 0.7.7 ran the test on detached checks. Read on 2026-11-19: no effect (below).

**Amendment 2026-10-29** (to Rules v2, written after Run v2): the evidence rule's candidate, the
routes best "under the posterior mean" in the first rule (W1, *It deviates only on evidence*), is
solved at the posterior centre: the Laplace posterior's mean, with the dilution slopes, which are
bounded at 0, at their mode (0 under the n = 0 prior, not the half-normal's mean). This is a
wording correction of W1, not a change of any bar: the candidate must still beat the fixed rule at
the 5% quantile over the joint draws.

**After Run v2** (2026-10-29): the review of the delivery fixes found that a hand-over the stop asks
never reached its free route in the summary, and that live questions which never block were pooled
with those that do. Both are fixed in the fold, not in any bar or prior. The same replay on the fixed
tree gives the same verdict for every check; only counts moved: P3 118 deviations (all draws of the
test), 0 over the gate's budget, 598 questions and 3,446 free against the fixed rule's 540 and 3,504;
P5 doubly robust +0.010 [−0.012, +0.028], coverage 87.0%. P4a, P4b and P4c are unchanged.

**Amendment 2026-10-31** (to Rules v2, after a 0-token diagnosis on copies of the author's stores,
before any pooled readout was read):

- The question-count test's readout is due at 300 checks that drew a count in at least 15 sessions
  with one, or at 30 sessions alone. Its bootstrap resamples sessions, and an open-source store held 167
  draws, 164 of them in one session: 300 checks alone would have been due with about 3 sessions.
- It is read pooled over a team store and an open-source store, stratified by collective: each
  collective's sessions are resampled within it. A store that holds history copied from another stays
  out. A session that drew a count in two collectives counts once toward the 15 and the 30. If two
  collectives' estimates differ beyond their joint 95% interval, it is read per collective only.
- It is intent-to-treat: a draw the gate refused counts at its drawn number, and the share played per
  drawn number is reported beside it (the team store's gate refused 38% of its draws).
- An approximate interim was seen while measuring progress, before this amendment: asking 2 against 1
  changed the top lesson's rate by −0.10 [−0.43, 0.00], diluted by the refused draws. It decides nothing.
- On 2026-10-31 the pooled readout was not due: 250 checks with a draw in 8 sessions.

**Decisions dated 2026-10-31**, from the same diagnosis. Each value stays until its evidence changes;
[Numeric constants](design/constants.md) carries the same dates.

| Decision | Evidence |
|---|---|
| The pool budget stays 12,000 tokens | A smaller pool loses 0.89 [0.79, 1.00] applies per check (team store). Past the budget lessons apply at 2.05% [1.00, 4.18] against 2.35% just inside it, from 7 judged applies, and no call has read more than 12,000 tokens. Revisit at 30 judged applies past the budget |
| Withholding is not learned; `NOT_PRIOR` stays N(−0.3, 0.25²). **Superseded** by the Rules v3 amendment of 2026-11-19 (below): `NOT_PRIOR` is a prior, the effect is fitted | 8 placebos drawn, 1 judged; the fitted not-now effect is its prior (−0.280, sd 0.249). Reopen at 100 judged placebos or a placebo unclear rate under 50%; drop the placebo arm if the next 60 give fewer than 15 labels (superseded) |
| The stop's prefilter stays at 8.0 | 9 corrections followed a turn it skipped (team store); none was about an existing lesson |
| `VETOED_W` 3 and `CORRECTED_W` 2 stay fixed | 0 vetoes and 1–2 corrections after an ask per store; `borg debug ope` finds 0 usable decisions |
| The gate's allowance keeps scaling with the fixed rule's modelled value; `risk` stays 0.1 | The allowance grows about 0.0004 per check in the team store, about one deviation in 9 to 10 checks. The team store deviated on 15% and spent its gate (allowance 0.076, ledger 5% quantile −0.102) |

**Measurement fixed in 0.7.3**, each on its own argument; no bar or prior changed:

- A verdict goes to the delivery that earned it. A lesson handed over free, then asked live, was judged
  on the hand-over while the question waited for its answer: 12 of the team store's 36 "changed"
  verdicts on free hand-overs, and its 15 questions left open in ended sessions. A settle written by
  0.7.3 on also censors every delivered apply of its lesson left without a verdict (the team store's
  copy had 307 open in ended sessions, the open-source store's 291). Settles from before 0.7.3 fold as
  they did, so the replay (P1) still reproduces the decisions made on them.
- A live check judges a free hand-over or a placebo only once work follows it: 54% of free verdicts
  came within 2 minutes of delivery, 74% of those unclear. Kill: revert unless, over the next 150 free
  deliveries, the labelled share rises from 38% to at least 50% or the unclear share falls by 15 points.
  Replaced in 0.7.5, below.
- The monitor's health counts the labels that can move its estimate, and a route's weighted residual
  enters from 5 labels that can move it (`ROUTE_LABELS_MIN`). On the team and open-source copies the
  mean is unchanged to 12 digits; the third store's moved from +0.012 to +0.002, a route there having
  had 1 such label among its 5. The team store's ESS went from 9 of 127, largest weight 42.3×,
  to 24 of 29 at 2.4×.
- A larger pool needs a gain above 0 at the 5% quantile and 20 calls that read at least 90% of its
  budget (`LATENCY_NEAR`); before, a tie at 0 and a flat latency fit could admit 16,971 tokens.
- The replay counts a record whose summary or fit points into another store's log as imported. The
  open-source store's P1 went from FAIL (1,791 of 1,841) to PASS (1,791 of 1,791, 50 imported); every
  other check's verdict on the three copies is unchanged.

**Judging changed in 0.7.5**, pre-registered 2026-10-31 before any code. On copies of three stores,
the judge called 77-79% of its verdicts on free hand-overs unclear, 86-100% on placebos, 58-62% at
live checks and 29-51% at stops; a delivery's next judging check came a median 0.5-0.8 minutes after
it, before the agent had done the work, and `asked_unclear` mixed "cannot tell" with "changed, but
the consequence still follows". 0.7.5 gives the judge five verdicts with a logged reason
([The judge's verdicts](learning.md#outcomes-and-the-usefulness-belief)), judges free hand-overs and
placebos only at the turn end, and judges what is still open once more at the session's end with the
whole session's work ([Delivery](delivery.md)). Target: pure unclear below 10% of all verdicts and
below 20% on the free and placebo channels, per channel on the team store, over the first 150 free
and placebo deliveries after release (only records with judge version 3 or later count; each
delivery's latest answer, as `borg top --json` and borg web's label health show them per route). Kill: if
the pure unclear share on free and placebo deliveries is not below 40% by then, the session-end judge
is reverted and the five verdicts kept; if lessons' belief means move by more than 0.05 on average
against a replay that reads no `not_arisen`, the verdicts are reviewed. Cost: one extra model call per
session with something open, reported in dollars per week. Replayed on the three copies, the records
written before 0.7.5 give the same decisions and the same P0 and P1 as under 0.7.4.

**The session-end judge judges everything in 0.7.6**, pre-registered 2026-11-01 before any code.
0.7.5's one session-end call saw at most 40 open deliveries and the newest 24,000 characters of the
work, two guards nobody measured (the 24,000 was a check's `TAIL`). On copies of the stores, 31% of
sessions had more than 24,000 work characters (90th percentile 167,000), and one session ended with
150 deliveries open, about 110 of which would have stayed unjudged. 0.7.6 judges every open delivery
in batches, each prompt within the judge's effective length (NoLiMa's definition: the largest ×1.5
prompt-size step whose answered share's lower 95% bound is at least 85% of the smallest step's;
72,000 characters at the start, one step up explored on a logged share of passes) ([Session
end](delivery.md)). Changed in the build, before any session-end line was logged: the smallest steps
are pooled until they hold 30 lessons sent in 5 calls (`REFERENCE_LESSONS`, `MIN_CALLS`), so one
call's few lessons do not set the line; a step is decided only from 5 calls on, its interval over the
lessons its calls are worth (one call's lessons share one answer: a design effect); only the
session-end judge's own lines count (a check's is another task); a failed call's lessons count as sent
and not answered; and a failed step above the budget is still explored on one pass in twenty. Target: at least 95% of the deliveries open at a session's end get a verdict;
pure unclear below 10% overall; each batch's answered share at least 85% of a single batch's. A
session too long for the budget is cut by one of three arms: (a) its newest work, (b) from the
batch's earliest delivery on, (c) half after that delivery and half the end. The default is the arm
with the highest answered share on lessons delivered more than 24,000 characters before the session's
end, in a paid backtest on 13 sessions of the copies (about $5-8); a tie goes to (b), the default
until then. Kill: back to one call per pass, keeping the size budget, if pure unclear on batched
passes is above 10% or more than 5% of batch calls fail. The 618 judge calls logged before 0.7.6 are
all checks whose cost line gave only the judge section's size, not the prompt's, so none of them
counts toward the effective length; the earlier reading of a flat 36-42% answered share from 5,000 to
50,000 characters was of the judge section.

**Readout 2026-11-01** (11 sessions on copies, 9 with open deliveries; 344 open, 196 of them delivered
more than 24,000 characters before the end; $8.42 in all). 0.7.5's one call: 9 calls, $1.31, a verdict
for 218 of 344 (63%), 125 left for lack of slots; of the far lessons only 85 of 196 were sent. 0.7.6 at
72,000 characters: 24 calls per arm, $2.18-2.73, no call failed; a verdict for 343-344 of 344 (99.7-100%,
target met), pure unclear 0.3-1.7% of sent (target met), answered 98.0-99.7% of sent (0.7.5: 99.1%).
Far lessons answered: `ends` 196 of 196, `newest` 195, `after` 192, so `ends` is the default; the
arms differ by 1-4 lessons, within noise. Most far lessons were judged "never came up" (80-83%; 0.7.5:
82% of those it sent). Cost: about 1.7-2.1× 0.7.5's per pass for 1.6× the verdicts.

**Question-count test readout 2026-11-19** (Rules v2 as amended 2026-10-31; 0 tokens, copies of a
team store and an open-source store, pooled and stratified by collective). Since 0.7.7 the test draws
on detached checks (channel `live`). Due and read: 811 drawn checks in 56 sessions. **No effect.**
Asking a grade 2 against handing it over: +0.041 [−0.121, +0.314] over 398 grade-2 lessons. Dilution:
for every number 2 to 7 asked against 1, the interval spans 0. Per store: team +0.184 [−0.042,
+0.498], open-source −0.082 [−0.294, +0.267], both spanning 0. The test keeps running.

**Rules v3 amendment (2026-11-19, before the build).** The placebo arm drew only among the applies a
check delivers neither way, and the fixed rule leaves such applies only past `CAP` (10). Since 0.7.6 a
check applies 2.6 lessons on average: 0 of 626 checks drew a placebo, and only 33 placebo verdicts
exist. Those 33 sat at rank ≥ 10, so the fitted not-now effect is aliased with a rank extrapolation: it
measures withholding low-ranked lessons and is read as if it held at every rank. A correction to the
2026-10-31 decision and to [Numeric constants](design/constants.md): `NOT_PRIOR` was never fixed. It
is a prior with a fixed sd; the coefficient is fitted by MAP at every `borg learn`.
`NOT_LEARNED_UNTIL` (100) is display only.

- **Design: gate-rationed Thompson withholding** (0.10.0). A lesson a learned check would ask or hand
  over is withheld, as a judged placebo, with chance ψ: the share of the 512 posterior draws under
  which delivering it is worth 0 or less. Withheld means not now: it stays eligible, and a later
  delivery before its verdict censors it (`UNJUDGED_LATER`). Never withheld: a stop's grade 3, a lesson
  the session had, and every check under `fixed`, `size`, reverted or `risk` 0; a spent gate admits
  only a withheld subset that costs nothing at the 5% quantile, at risk 0. The draw
  takes each candidate independently; the gate admits the subset it took exactly as it admits a
  routing (the 5% quantile of the ledger plus the routing's gain, with that subset withheld, at least
  −allowance), and a subset it refuses plays the routing with nothing withheld. The withheld chance
  `pw` is exact: every subset S of the candidates is valued, at P(S) = Π ψ over S × Π (1 − ψ) over
  the rest. Above 10 candidates with ψ > 0 (`WITHHOLD_EXACT_MAX`, a guard on a check's time) the gate
  falls back to the worst case, every candidate withheld at its full value in every draw (dilution
  slopes are at most 0, so the others lose nothing), dropping the candidate with the highest mean value
  until the 5% quantile fits; P3 reports how often. Every lesson the fixed rule delivers and the decision does not is a judged placebo (with withholding
  on; at `risk` 0 and in a replay of an older record it is not now, as before). Withholding applies
  within each of the question-count test's k + 1 counts, except to the test's top lesson, whose change
  rate the dilution readout compares across the counts; the propensities are their exact mixture. A
  placebo's propensity is pw + (1 − p − pf − pw)·psi.
- **Value metric:** the lift P(changed | delivered) − P(changed | withheld) per grade, among verdicts
  whose point arose, weighted by the inverse of p, pf or the placebo propensity, with a session-bootstrap
  95% interval, pooled over stores as the 2026-10-31 amendment pools. Only checks with at least one
  candidate count as tested; the graded record logs `pw` (zeros included) exactly at those, a
  candidate offered at ψ 0 or dropped by the worst-case fallback among them, so the readout and P3
  count the same checks. A withheld placebo is one that could also have been delivered (p + pf above 0); one withheld
  at a chance of 1 (left undelivered by the evidence rule, or ψ 1) is reported apart and counts toward
  neither the lift, its due nor the kill rules. `borg debug select --replay --file A --file B` reads it.
- **Due** at 93 arisen placebos pooled (a lift of 0.2 at 80% power): about 310 draws, 4–5 weeks. Cost:
  about 1% of applies lose a change, within the gate.
- **Kill rules:**
  - the monitor's bound below 0: the existing revert, which also stops withholding;
  - fewer than 5% of checks with a candidate draw a withheld placebo over the first 300: retune or drop;
  - fewer than 20 of the first 100 withheld placebos arose: drop the arm. A placebo the judge never
    saw (dropped at its delivery, or its session ended before the next prompt) is not among the 100.
    This supersedes the 2026-10-31 rule (drop the placebo arm if the next 60 placebos give fewer than
    15 changed or ignored verdicts).
- **Sanity flags** (the readout is marked not trusted): the arisen rate differs by more than 0.15
  between arms; more than 30% of placebos are censored by a later delivery or by slots. A placebo
  dropped at its delivery because the same delivery hands its lesson over counts as censored by a
  later delivery. The readout reports both shares, and the placebos never judged.
- **Checks:** P1 also replays the placebo list and `pw` within 0.01 (`ope::AGREE`); records before
  0.10.0 replay with withholding off; the replay prints "rules v3 2026-11-19". P3 reports the withheld
  count, mean ψ, the checks whose drawn subset the gate refused and the checks that took the
  worst-case fallback: the 0-token what-if. The model's chance that a lesson is judged keeps 0.9.0's
  six features (route, channel, pending, last check).
- **Amended 2026-11-20, before any record under 0.10.0:**
  - *Exact admission replaces the worst case at every size.* Charging every candidate at once is far
    looser than the subset a draw takes: in the 0-token replay of both stores it dropped 95% and 89%
    of the candidates, so only 5–7% of checks with a candidate withheld.
  - *No relevance terms in the judged model.* Grade 2, grade 3 and ln(1 + rank) terms changed the
    refits of history, so P1 failed on both stores (team 1,752 of 1,788 checks, open-source 2,735 of
    2,783; 0.9.0 passes 2,783 of 2,783). They are not needed: withholding randomises among the very
    lessons a check delivers, so both arms share their relevance by design, and the readout's
    arisen-rate-per-arm flag checks that.
- **What-if** (P3 on copies of both stores, 0 tokens, 2026-11-20; P0, P1 and P3 pass on both). Team:
  130 placebos withheld at random at 85 of 1,105 checks with a candidate (8%), 150 outright (chance
  1), the drawn subset refused at 714 checks (65%), 0 worst-case fallbacks, mean ψ 40% over 3,984
  candidates offered. Open-source: 143 at 90 of 1,211 checks (7%), 0 outright, 771 refused (64%), 0
  fallbacks, mean ψ 39% over 5,142 candidates. The exact admission barely raises the rate (5–7% under
  the worst case): the gate refuses about nine in ten nonempty draws, so its room, not the admission
  rule, limits withholding, which still yields 273 random placebos where the history holds 33 placebo
  verdicts.

**In use**, under the learned policy, a monitor estimates the policy's value against the fixed rule
per session and reverts the store to the fixed rule for good if its bound shows harm beyond 10% of the
fixed rule's value. After 300 judged lessons whose route was randomised, or 30 sessions under the
learned policy, a readout compares asking against handing over, and handing over against not
delivering, per grade, with session-bootstrap intervals. The question-count test's own readout (Rules
v2, amended 2026-10-31) is due after 300 checks that drew a count (played or refused by the gate) in
at least 15 sessions with one, or 30 sessions alone; it ran on live checks until 0.7.6 and on detached
checks since 0.7.7, and was read on 2026-11-19 (above). It reports dilution, per number m ≥ 2 of the test's questions
asked, as the top tested lesson's change rate asked with m against it asked alone, and asking against handing over a grade 2 as a
Horvitz–Thompson mean, each with session-bootstrap 95% intervals. `borg debug select`, `borg status`, `borg top` and
the Conscience page of `borg web` show both from the selection summary; `borg debug select --replay
--file A --file B` reads the test pooled over stores, as the amendment of 2026-10-31 says, leaving
out each store's graded records imported from another store's log. The policy
stays on unless the monitor fired.

Not built yet: a learned rule for early delivery (it keeps today's; the early records now carry `rel`
for one, though only of delivered lessons, every plain one at or above today's bar, so they can show
whether to raise it, not what a lower bar would admit), and counting deviations of the pool's size and
of early delivery from the fixed rule (since 0.7.3 the graded record logs the pool budget a check chose,
`budget`, but `deviations` counts routes only).

## Regret credit

`BORG_REGRET_CREDIT` (a regret counts against the lessons asked before its decision) has a pre-registered
rule: keep it on if the belief with the regret term predicts later outcomes no worse (upper bound of the
95% bootstrap CI of the log-loss difference ≤ 0.005) and credited lessons are later changed no more often
than a matched control; with fewer than 30 later results among credited lessons the result is
inconclusive and the default stays on.

The latest run (0 tokens, read-only, on the author's team store: 135 episodes, 629 outcomes) was
**inconclusive**: the store holds no regret episode and no decision → fix link, so there were 0 later
results to measure. The default stays on for that reason only. The store cannot produce regrets while
`BORG_REGRESS` is `links`, since only `learn` makes regret episodes, and this rule does not decide
`BORG_REGRESS` at all. Its own bar is a replay of a few hundred real commits with `--explain`, counting the
wrong fix links; that replay has not run, so `BORG_REGRESS` stays `links`.

## Known limits

- Most measurements come from the author's and a few colleagues' sessions, not from a broad user base.
- Small samples (16 negative and 51 positive turn-end cases; 10 sessions for memory quality). The
  intervals are wide.
- The weights of a veto (3), a regret (at most half a correction) and green tests (0.5) are design
  choices. `borg debug ope` can replay them offline, but no logged decision has the support
  for it yet.
- Turn-end asking of the engineer (`BORG_QUEEN=on`) failed its test and is off.
- omp, opencode and Codex get no early delivery of ordinary lessons yet; standing lessons (ratified
  constraints) do arrive early there. Antigravity's early delivery is on with no
  evaluation behind it.
- omp gives a stop 30 s, which no setting changes. borg's stop budget there is 28 s, so the turn-end call stops
  after at most 25 s (less what the stop spent before it; 18 s while live mode's wait took 7 s); about
  one in eight measured turn-end calls took longer than 18 s, and such a turn ends without questions.
- On omp, opencode, Codex and Antigravity a free hand-over's evidence is the turn's tool calls
  and edits, not the agent's prose.
- Antigravity shows context only at a turn's first model call, never after a tool call, and records an
  edit only through `edit_file` or `write_file`: an edit through an MCP or other tool is not in `.edits`.
  Its subagent handling and `write_file` follow its docs, unrecorded. History of a conversation that is
  not its workspace's last has no cwd and counts as off. An answer is the next prompt after a model turn
  ending in `?`, so a rhetorical question makes it an answer; its `ask_question` tool is not read (no
  record seen yet).
- Antigravity cannot wake an idle session, and its sub-agent runs are not read for review → fix.
- Codex skips an untrusted hook without a word, and fires no PostToolUse for a failed `apply_patch`, a
  patch run through a shell heredoc or a command still running when it yields: borg never sees those
  edits. In code mode borg's context reaches the model only after the whole `exec` script, and codex cuts
  a hook's context past 10,000 characters, the budget borg sizes messages by
  ([codex](../adapters/codex/README.md#what-borg-misses)).
- opencode 1.x runs no hook after a failed tool call, so a waiting hand-over waits for the next
  successful call or the next prompt. Its tool-call context is stored in the tool output: the
  TUI hides it for built-in tools, but session exports show it.
- Review → fix findings come from Claude Code workflows and omp; opencode, Codex and Claude Code's Agent
  tool yield them only when their reviewers answer in JSON, as they have no structured output. The Codex
  reader is not yet checked against a real spawned rollout.
- Green-test credit sees only test runs whose result the harness shows; a runner whose output the
  adapter does not send counts as no run.
- Decision → fix links have been measured only on a scripted repo, not on real notes, and only for the
  subject and revert signals: check `borg regress --replay` on your own history and
  `borg regress --session ID --explain` on a few real sessions before `BORG_REGRESS=learn`.
