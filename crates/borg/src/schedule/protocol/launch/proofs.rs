//! From the gated helper to the next job's use of the same lanes. The production launch and
//! retirement cells run against a policy publisher, a stop signal, a leader that exits before its
//! workers, and an owner that may die at any point after GO.

use std::collections::{BTreeMap, BTreeSet};

use libpetri_core::petri_net::PetriNet;
use libpetri_core::transition::Transition;

use super::*;
use crate::schedule::protocol::change::proofs::world::{lint_boundaries, place, rewrite_output, step};
use crate::schedule::protocol::change::proofs::{Proof, Property, lint_arcs, lint_names};
use crate::schedule::protocol::lifetime::{EMPTY_GROUP, EMPTY_TREE, ENTRY, GROUP, RELEASE, RETAIN, TREE, recovery};
use crate::schedule::protocol::tests::compare;

const LOCK: Name = "QueueLock";
const HIGH: Name = "BeforeCut";
const LOW: Name = "AfterCut";
const CALM: Name = "NoSignal";
const SIGNALLED: Name = "Signalled";
const READY: Name = "HelperReady";
const RUNS: Name = "WorkloadRuns";
const NEVER: Name = "NeverStarted";
const LATE: Name = "StartedUnderCut";
const ALIVE: Name = "GroupPopulated";
const GONE: Name = "GroupEmpty";
const BUSY: Name = "TreePopulated";
const BARE: Name = "TreeEmpty";
const CHARGED: Name = "LanesCharged";
const SPARE: Name = "LanesFree";
const REUSED: Name = "NextJobRuns";
const OWNER: Name = "OwnerAlive";
const DEAD: Name = "OwnerDead";

fn at_launch(name: &str) -> String {
    format!("launch/{name}")
}

fn retiring(name: &str) -> String {
    format!("retire/{name}")
}

fn host() -> Vec<Transition> {
    let mut steps = Vec::new();
    let mut add = |name: &str, take: &[&str], see: &[&str], give: &[&str]| steps.push(step(name.to_owned(), take, see, give));
    add("PublishCut", &[FENCE, HIGH], &[], &[FENCE, LOW]);
    add("Signal", &[CALM], &[], &[SIGNALLED]);
    add("OwnerDies", &[LOCK, OWNER], &[RUNS], &[LOCK, DEAD]);
    // Launch snapshots under E then Q. The claim is what admission already charged.
    for (budget, room) in [(HIGH, ROOM), (LOW, CUT)] {
        for (signal, watched) in [(CALM, WATCHED), (SIGNALLED, STOP)] {
            for placed in [PLACED, ADRIFT] {
                add(
                    &format!("Ask.{budget}.{signal}.{placed}"),
                    &[FENCE, LOCK, READY, CHARGED],
                    &[budget, signal, OWNER],
                    &[&at_launch(GATED), &at_launch(FENCE), &at_launch(CLAIM), &at_launch(room), &at_launch(watched), &at_launch(placed)],
                );
            }
        }
    }
    let (go, sending, claim, fence) = (at_launch(GO), at_launch(SENDING), at_launch(CLAIM), at_launch(FENCE));
    // Q is free again before the byte; E is not.
    add("PublishGo", &[&go, &claim], &[], &["PermissionHeld", CHARGED, LOCK]);
    add("SendGo", &["PermissionHeld", &sending], &[HIGH], &[RUNS, ALIVE, BUSY, FENCE]);
    add("SendGoUnderCut", &["PermissionHeld", &sending], &[LOW], &[RUNS, ALIVE, BUSY, FENCE, LATE]);
    add("Abandon", &["PermissionHeld", &sending], &[SIGNALLED], &[NEVER, GONE, BARE, FENCE]);
    add("Refuse", &[&at_launch(WITHHELD), &claim, &fence], &[], &[NEVER, GONE, BARE, FENCE, CHARGED, LOCK]);
    // The leader's exit is no fact at all here. Workers leave the group and the tree on their own.
    add("GroupEmpties", &[ALIVE], &[], &[GONE]);
    add("TreeEmpties", &[BUSY], &[], &[BARE]);
    for (group, fact) in [(ALIVE, GROUP), (GONE, EMPTY_GROUP)] {
        for (tree, other) in [(BUSY, TREE), (BARE, EMPTY_TREE)] {
            for who in [OWNER, DEAD] {
                add(&format!("Retire.{who}.{group}.{tree}"), &[LOCK, CHARGED], &[group, tree, who], &[&retiring(ENTRY), &retiring(fact), &retiring(other)]);
            }
        }
    }
    add("KeepCharge", &[&retiring(RETAIN)], &[], &[CHARGED, LOCK]);
    add("ReturnLanes", &[&retiring(RELEASE)], &[], &[SPARE, LOCK]);
    add("GrantNextJob", &[LOCK, SPARE], &[], &[LOCK, REUSED]);
    steps
}

struct World(PetriNet);

impl World {
    fn new() -> Self {
        let mut builder = PetriNet::builder("LaunchToReuse");
        let mut ports = BTreeMap::new();
        for (prefix, def) in [("launch", launch_def()), ("retire", recovery())] {
            let bound = |name: &str| if name == POOL { POOL.to_owned() } else { format!("{prefix}/{name}") };
            ports.insert(prefix.to_owned(), def.iface().ports().map(|p| bound(&p.name)).collect::<BTreeSet<_>>());
            builder = builder.compose_with(&def.instantiate_unit(prefix), |bind| {
                bind.bind_port(POOL, &place(POOL));
            });
        }
        let net = builder.transitions(host()).build();
        lint_boundaries(&net, &ports);
        Self(net)
    }

    fn proof_of(net: &PetriNet) -> Proof<'_> {
        let own = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        let seed = own(&[POOL, FENCE, LOCK, HIGH, CALM, READY, CHARGED, OWNER]);
        let sinks = own(&[POOL, FENCE, LOCK, LOW, SIGNALLED, RUNS, NEVER, GONE, BARE, REUSED, OWNER, DEAD]);
        Proof::new(net, seed, sinks)
    }
}

fn both(a: &str, b: &str) -> [String; 2] {
    [a.to_owned(), b.to_owned()]
}

#[test]
fn one_go_and_no_reuse_before_group_and_tree_are_both_empty() {
    let world = World::new();
    let proof = World::proof_of(&world.0);
    proof.proven(Property::deadlock_free());
    proof.one_safe();
    // Every run ends with one launch decision and the lanes with the next job.
    proof.proven(Property::quiescent_count(vec![RUNS.to_owned(), NEVER.to_owned()], 1, Some(1), Vec::new()));
    proof.proven(Property::quiescent_count(vec![REUSED.to_owned()], 1, Some(1), Vec::new()));
    for (one, other) in [("PermissionHeld", RUNS), (READY, RUNS), (RUNS, NEVER), ("PermissionHeld", FENCE), (CHARGED, SPARE)] {
        proof.forbidden(&both(one, other));
    }
    for populated in [ALIVE, BUSY] {
        proof.forbidden(&both(SPARE, populated));
        proof.forbidden(&both(REUSED, populated));
    }
    proof.forbidden(&[LATE.to_owned()]);
    proof.witness(&[REUSED.to_owned(), RUNS.to_owned(), DEAD.to_owned()], &["launch/Start", "SendGo", "OwnerDies", "retire/BothDrained", "GrantNextJob"]);
    proof.witness(&both(REUSED, NEVER), &["retire/BothDrained", "GrantNextJob"]);
    proof.witness(&[RUNS.to_owned(), LOW.to_owned(), SIGNALLED.to_owned()], &["launch/Start", "SendGo"]);
}

#[test]
fn early_release_an_ignored_cut_and_a_returned_fence_are_each_caught() {
    let world = World::new();
    for (step, populated) in [("retire/StillInTree", BUSY), ("retire/StillGrouped", ALIVE)] {
        let mutant = rewrite_output(&world.0, step, &retiring(RETAIN), &[&retiring(RELEASE)]);
        World::proof_of(&mutant).witness(&both(REUSED, populated), &["SendGo", step, "GrantNextJob"]);
    }
    let mutant = rewrite_output(&world.0, "launch/RejectBudget", &at_launch(DENIED), &[&at_launch(COVERED)]);
    World::proof_of(&mutant).witness(&[LATE.to_owned()], &["PublishCut", "launch/RejectBudget", "launch/Start", "SendGoUnderCut"]);
    let mutant = rewrite_output(&world.0, "PublishGo", LOCK, &[LOCK, FENCE]);
    World::proof_of(&mutant).witness(&[LATE.to_owned()], &["launch/Start", "PublishGo", "PublishCut", "SendGoUnderCut"]);
}

#[test]
fn only_all_three_facts_open_the_gate_on_both_executors() {
    lint_names(LAUNCH.owned.net(), false);
    lint_arcs(LAUNCH.owned.net());
    let me = Process::current().unwrap();
    let helper = Arc::new((7, me, me, None, Demand { cpu: 1, memory_mib: 64 }, [5].into_iter().collect()));
    for bits in 0..8_u8 {
        let ready = Ready { placed: bits & 1 != 0, room: bits & 2 != 0, supervised: bits & 4 != 0 };
        assert_eq!(compare(&LAUNCH, &helper, &facts(ready)), bits == 7, "{bits:03b}");
    }
    assert!(LAUNCH.run(&helper, &[POOL, CLAIM, PLACED, ROOM, WATCHED]).is_err(), "no GO without the policy fence");
}
