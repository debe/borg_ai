//! Four lanes, two of them held by an older job. The oldest waiter needs all four, so only later
//! narrow arrivals can use the spare pair, one at a time. The production cell judges both the head
//! and the arrival; the steps around it model the host: queue lock, published passes, polling.

use std::collections::{BTreeMap, BTreeSet};

use libpetri_core::petri_net::PetriNet;

use super::*;
use crate::schedule::protocol::change::proofs::world::{lint_boundaries, place, rewrite_output, step};
use crate::schedule::protocol::change::proofs::{Proof, Property, lint_arcs, lint_names};
use crate::schedule::protocol::tests::compare;

const PASSES: [Name; 3] = [BOTH, LAST, SPENT];
const FACTS: [Fact; 5] = [Fact::Blocked, Fact::Stalled, Fact::Fits, Fact::Uncovered, Fact::Foreign];
const JOBS: [Name; 3] = ["J1", "J2", "J3"];
const OVERTAKES: [Name; 4] = ["NotOvertaken", "OvertakenOnce", "OvertakenTwice", "OvertakenThrice"];

const LOCK: Name = "QueueLock";
const LANE: Name = "SpareLanes";
const PEER: Name = "OlderJobRunning";
const GONE: Name = "OlderJobDrained";
const COMMIT: Name = "CommitGrant";
const SAVED: Name = "PassesSaved";
const COUNT: Name = "CountOvertake";
const RESTORE: Name = "DropScan";
const DROPPED: Name = "PaymentsDropped";
const HEAD_TURN: Name = "HeadPollsItself";
const HEAD_RUNS: Name = "HeadRuns";

fn head(name: &str) -> String {
    format!("head/{name}")
}

fn young(name: &str) -> String {
    format!("young/{name}")
}

fn published(passes: &str) -> String {
    format!("saved.{passes}")
}

fn was(passes: &str) -> String {
    format!("before.{passes}")
}

struct World {
    net: PetriNet,
    seed: Vec<String>,
    sinks: Vec<String>,
}

#[derive(Default)]
struct Steps(Vec<Transition>);

impl Steps {
    fn add(&mut self, name: String, take: &[&str], see: &[&str], give: &[&str]) {
        self.0.push(step(name, take, see, give));
    }

    /// Either an arrival polls past the head, or the head polls for itself once everything drained.
    fn polls(&mut self) {
        for p in PASSES {
            let (saved, before, projected) = (published(p), was(p), head(p));
            for job in JOBS {
                let (idle, scan) = (format!("{job}.waits"), format!("{job}.scans"));
                let take = [LOCK, &saved, &idle];
                let turn = head(TURN);
                self.add(format!("{job}.PollPastBlockedHead.{p}"), &take, &[PEER], &[&turn, &projected, &head(BLOCKED), &before, &scan]);
                self.add(format!("{job}.PollBehindReadyHead.{p}"), &take, &[GONE, LANE], &[&turn, &projected, &head(FOREIGN), &before, &scan]);
            }
            self.add(format!("HeadPolls.{p}"), &[LOCK, &saved, LANE], &[GONE], &[&head(TURN), &projected, &head(FITS), HEAD_TURN]);
        }
        self.add("HeadCommits".into(), &[&head(GRANTED), &head(CLAIM), HEAD_TURN], &[], &[HEAD_RUNS, POOL, LOCK]);
    }

    fn arrival(&mut self, job: Name) {
        let (idle, scan, turn, runs, done) =
            (format!("{job}.waits"), format!("{job}.scans"), format!("{job}.turn"), format!("{job}.runs"), format!("{job}.done"));
        let paid = head(SKIPPED);
        let (entry, fresh) = (young(TURN), young(BOTH));
        self.add(format!("{job}.Fits"), &[&paid, &scan, LANE], &[], &[&entry, &fresh, &young(FITS), &turn]);
        for fact in [BLOCKED, STALLED, UNCOVERED, FOREIGN] {
            self.add(format!("{job}.{fact}"), &[&paid, &scan], &[], &[&entry, &fresh, &young(fact), &turn]);
        }
        self.add(format!("{job}.HeadStops"), &[&head(STOPPED), &scan], &[], &[&idle, RESTORE]);
        self.add(format!("{job}.Grant"), &[&young(GRANTED), &young(CLAIM), &turn], &[], &[&runs, POOL, COMMIT]);
        for (exit, passes) in [(SKIPPED, LAST), (DEFERRED, BOTH), (STOPPED, BOTH)] {
            self.add(format!("{job}.{exit}"), &[&young(exit), &young(passes), &turn], &[], &[&idle, RESTORE]);
        }
        self.add(format!("{job}.Finish"), &[LOCK, &runs], &[], &[&done, LANE, LOCK]);
    }

    /// A commit saves the head's payment; anything else puts back what was there before.
    fn settle(&mut self) {
        for p in PASSES {
            self.add(format!("SavePayment.{p}"), &[COMMIT, &head(p)], &[], &[&published(p), SAVED]);
            self.add(format!("ForgetBefore.{p}"), &[SAVED, &was(p)], &[], &[COUNT]);
            self.add(format!("DropPayment.{p}"), &[RESTORE, &head(p)], &[], &[DROPPED]);
            self.add(format!("KeepPasses.{p}"), &[DROPPED, &was(p)], &[], &[&published(p), LOCK]);
        }
        for pair in OVERTAKES.windows(2) {
            self.add(pair[1].replace("Overtaken", "Overtake"), &[COUNT, pair[0]], &[], &[pair[1], LOCK]);
        }
        self.add("OlderJobDrains".into(), &[LOCK, PEER], &[], &[LOCK, GONE]);
    }
}

impl World {
    fn new() -> Self {
        let mut steps = Steps::default();
        steps.polls();
        for job in JOBS {
            steps.arrival(job);
        }
        steps.settle();
        let def = definition_of();
        let mut builder = PetriNet::builder("Backfill");
        let mut ports = BTreeMap::new();
        for prefix in ["head", "young"] {
            let bound = |name: &str| if name == POOL { POOL.to_owned() } else { format!("{prefix}/{name}") };
            ports.insert(prefix.to_owned(), def.iface().ports().map(|p| bound(&p.name)).collect::<BTreeSet<_>>());
            builder = builder.compose_with(&def.instantiate_unit(prefix), |bind| {
                bind.bind_port(POOL, &place(POOL));
            });
        }
        let net = builder.transitions(steps.0).build();
        lint_boundaries(&net, &ports);
        let own = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        let mut seed = own(&[POOL, LOCK, LANE, PEER, OVERTAKES[0]]);
        seed.push(published(BOTH));
        seed.extend(JOBS.map(|job| format!("{job}.waits")));
        let mut sinks = own(&[POOL, LOCK, GONE, HEAD_RUNS]);
        sinks.extend(own(&OVERTAKES));
        sinks.extend(JOBS.iter().flat_map(|job| [format!("{job}.waits"), format!("{job}.done")]));
        Self { net, seed, sinks }
    }

    fn proof_of<'a>(&self, net: &'a PetriNet) -> Proof<'a> {
        Proof::new(net, self.seed.iter().cloned(), self.sinks.clone())
    }

    /// Passes and overtakes as both stand in the queue, between two transactions.
    fn at_rest(passes: Name, overtakes: Name) -> [String; 3] {
        [LOCK.to_owned(), published(passes), overtakes.to_owned()]
    }
}

#[test]
fn two_later_grants_can_pass_a_blocked_waiter_and_a_third_cannot() {
    let world = World::new();
    let proof = world.proof_of(&world.net);
    proof.proven(Property::deadlock_free());
    proof.one_safe();
    proof.forbidden(&[OVERTAKES[3].to_owned()]);
    for (i, passes) in PASSES.into_iter().enumerate() {
        for (n, overtakes) in OVERTAKES.into_iter().enumerate() {
            // Polls, holds and refusals run in every order here; only grants may move the passes.
            if i == n {
                proof.witness(&World::at_rest(passes, overtakes), &[]);
            } else {
                proof.forbidden(&World::at_rest(passes, overtakes));
            }
        }
    }
    let running: Vec<_> = JOBS.iter().map(|job| format!("{job}.runs")).chain([HEAD_RUNS.to_owned()]).collect();
    for (i, one) in running.iter().enumerate() {
        for other in &running[i + 1..] {
            proof.proven(Property::mutual_exclusion(vec![one.clone(), other.clone()]));
        }
    }
    proof.witness(
        &[OVERTAKES[2].to_owned(), HEAD_RUNS.to_owned()],
        &["head/SpendFirstPass", "OvertakeOnce", "head/SpendLastPass", "OvertakeTwice", "head/GrantPassedTwice", "HeadCommits"],
    );
}

#[test]
fn reading_a_pass_ignoring_the_barrier_or_charging_a_refusal_breaks_the_bound() {
    let world = World::new();
    let thrice = &[OVERTAKES[3].to_owned()];
    let mutant = rewrite_output(&world.net, "head/SpendLastPass", &head(SPENT), &[&head(LAST)]);
    world.proof_of(&mutant).witness(thrice, &["head/SpendLastPass", "OvertakeTwice", "head/SpendLastPass", "OvertakeThrice"]);
    let mutant = rewrite_output(&world.net, "head/DrainForWaiter", &head(STOPPED), &[&head(SKIPPED)]);
    world.proof_of(&mutant).witness(thrice, &["OvertakeTwice", "head/DrainForWaiter", "OvertakeThrice"]);
    let mutant = rewrite_output(&world.net, "KeepPasses.BothPasses", &published(BOTH), &[&published(LAST)]);
    world.proof_of(&mutant).witness(&World::at_rest(LAST, OVERTAKES[0]), &["KeepPasses.BothPasses"]);
}

#[test]
fn every_fact_and_pass_has_one_outcome_on_both_executors() {
    lint_names(ADMISSION.owned.net(), false);
    lint_arcs(ADMISSION.owned.net());
    let waiter = Arc::new((7, Process::current().unwrap(), Demand { cpu: 1, memory_mib: 64 }));
    for (spent, passes) in (0..).zip(PASSES) {
        for fact in FACTS {
            let expected = match fact {
                Fact::Blocked if spent < 2 => Verdict::Skip(spent + 1),
                Fact::Fits => Verdict::Grant,
                Fact::Stalled => Verdict::Defer,
                _ => Verdict::Stop,
            };
            assert_eq!(compare(&ADMISSION, &waiter, &[POOL, passes, fact.port()]), expected);
        }
        assert!(ADMISSION.run(&waiter, &[passes, FITS]).is_err(), "no grant without the pool token");
    }
    let row = Row { bypasses: 3, ..Row::default() };
    assert!(turn(&row, Fact::Fits).is_err());
}
