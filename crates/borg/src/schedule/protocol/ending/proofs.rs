//! From the command's end to the free share, against the clock. The production ending and retirement
//! cells run beside workers that never leave by themselves and ignore being asked. That nobody stays
//! is a conclusion here, not an assumption as in the launch proof, whose quiescent markings cannot
//! see an owner that looks again forever.
//!
//! Assumed: the kernel ends a killed process within `REAP`, and one pass of the supervisor takes at
//! most `PASS`. A pass that waits for a busy queue takes longer and moves the bound by that much.
//! One `UNIT` of real time is one second of this net. The verifier counts in floating-point seconds
//! with "never" near 3e9, so only whole seconds are exact: fractions lose states without a word.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use libpetri_core::petri_net::PetriNet;
use libpetri_core::timing::{exact, immediate, window};
use libpetri_core::transition::Transition;
use libpetri_verification::marking_state::MarkingStateBuilder;
use libpetri_verification::state_class_graph::StateClassGraph;

use super::*;
use crate::schedule::protocol::POOL;
use crate::schedule::protocol::change::proofs::world::{lint_boundaries, place, rewrite_output, step};
use crate::schedule::protocol::change::proofs::{lint_arcs, lint_names};
use crate::schedule::protocol::lifetime::{EMPTY_GROUP, EMPTY_TREE, ENTRY, GROUP, RELEASE, RETAIN, TREE, recovery};
use crate::schedule::protocol::tests::compare;
use crate::schedule::run::STOP_GRACE;

const UNIT: Duration = Duration::from_millis(500);
const SECOND: u64 = 1000;
const PASS: u64 = 1;
const REAP: u64 = 1;
const CLASSES: usize = 50_000;

const ALIVE: Name = "WorkersAlive";
const GONE: Name = "WorkersGone";
const KILLED: Name = "WorkersKilled";
const CHARGED: Name = "ShareReserved";
const FREE: Name = "ShareFree";
const RESTING: Name = "OwnerSleeps";
const LOOKING: Name = "OwnerLooks";
const UNASKED: Name = "NothingSent";
const SENT: Name = "SomethingSent";
const UNSEEN: Name = "EndUnseen";
const RUNNING_GRACE: Name = "GraceRuns";
const OVER_GRACE: Name = "GracePassed";
const WATCH: Name = "BoundRuns";
const LATE: Name = "BoundPassed";

fn grace() -> u64 {
    assert!(STOP_GRACE.as_millis().is_multiple_of(UNIT.as_millis()));
    u64::try_from(STOP_GRACE.as_millis() / UNIT.as_millis()).unwrap()
}

/// The pass that notices the end, both graces, each seen by the next pass, the kernel's share, and the pass
/// that finds them gone.
fn bound() -> u64 {
    PASS + 2 * (grace() + PASS) + REAP + PASS
}

/// The verifier reads `Immediate` as "at any later time". Here a step without its own time takes none.
///
/// Without a `bound` the workers never leave by themselves: in an endless run their clock would
/// give every round a state of its own.
fn clocked(net: &PetriNet, bound: Option<u64>) -> PetriNet {
    let timing = |name: &str| match name {
        "Wake" => window(SECOND, PASS * SECOND),
        "GraceEnds" => exact(grace() * SECOND),
        "KernelEnds" => window(0, REAP * SECOND),
        "BoundEnds" => exact(bound.unwrap_or(1) * SECOND),
        // They may also go by themselves, at any time or never.
        "WorkersLeave" => immediate(),
        _ => exact(0),
    };
    let steps = net.transitions().iter().filter(|t| bound.is_some() || t.name() != "WorkersLeave").map(|t| {
        Transition::builder(t.name())
            .inputs(t.input_specs().to_vec())
            .reads(t.reads().to_vec())
            .output(t.output_spec().unwrap().clone())
            .timing(timing(t.name()))
            .action(t.action().clone())
            .build()
    });
    PetriNet::builder("EndToFreeShareClocked").transitions(steps).build()
}

fn host() -> Vec<Transition> {
    let (cell, retire) = (|n: &str| format!("ending/{n}"), |n: &str| format!("retire/{n}"));
    let mut steps = Vec::new();
    let mut add = |name: String, take: &[&str], see: &[&str], give: &[&str]| steps.push(step(name, take, see, give));
    add("Wake".into(), &[RESTING], &[], &[LOOKING]);
    // The command ended right after a pass. The next one sees it: only then the first grace starts, and
    // the owner tries to retire.
    add("Notice".into(), &[LOOKING, UNSEEN], &[], &["Checking", RUNNING_GRACE]);
    add("GraceEnds".into(), &[RUNNING_GRACE], &[], &[OVER_GRACE]);
    add("BoundEnds".into(), &[WATCH], &[], &[LATE]);
    add("WorkersLeave".into(), &[ALIVE], &[], &[GONE]);
    add("KernelEnds".into(), &[ALIVE, KILLED], &[], &[GONE]);
    for (clock, time) in [(RUNNING_GRACE, EARLY), (OVER_GRACE, DUE)] {
        for (sent, stage) in [(UNASKED, FRESH), (SENT, ASKED)] {
            add(format!("Ask.{clock}.{sent}"), &[LOOKING], &[ALIVE, clock, sent], &[&cell(OVER), &cell(stage), &cell(LEFT), &cell(time)]);
        }
        // Each push starts another grace.
        add(format!("Term.{clock}"), &[&cell("Ask"), clock, UNASKED], &[], &[SENT, RUNNING_GRACE, "Checking"]);
        add(format!("Kill.{clock}"), &[&cell("Force"), clock], &[], &[KILLED, RUNNING_GRACE, "Checking"]);
    }
    add("Keep".into(), &[&cell("Wait")], &[], &["Checking"]);
    // The owner tries to retire on every pass. Only the retirement cell may free the share.
    add("Retry".into(), &["Checking", CHARGED], &[ALIVE], &[&retire(ENTRY), &retire(GROUP), &retire(TREE)]);
    add("Retire".into(), &["Checking", CHARGED], &[GONE], &[&retire(ENTRY), &retire(EMPTY_GROUP), &retire(EMPTY_TREE)]);
    for seen in [RUNNING_GRACE, OVER_GRACE] {
        add(format!("Leave.{seen}"), &[LOOKING], &[GONE, seen], &["Checking"]);
    }
    add("Retain".into(), &[&retire(RETAIN)], &[], &[CHARGED, RESTING]);
    add("Release".into(), &[&retire(RELEASE)], &[], &[FREE]);
    steps
}

fn world() -> PetriNet {
    let mut builder = PetriNet::builder("EndToFreeShare");
    let mut ports = BTreeMap::new();
    for (prefix, def) in [("ending", ending_def()), ("retire", recovery())] {
        let bound = |name: &str| if name == POOL { POOL.to_owned() } else { format!("{prefix}/{name}") };
        ports.insert(prefix.to_owned(), def.iface().ports().map(|p| bound(&p.name)).collect::<BTreeSet<_>>());
        builder = builder.compose_with(&def.instantiate_unit(prefix), |bind| {
            if prefix == "retire" {
                bind.bind_port(POOL, &place(POOL));
            }
        });
    }
    let net = builder.transitions(host()).build();
    lint_boundaries(&net, &ports);
    net
}

/// `bound` starts a clock that marks `LATE`. Without it an endless run is a loop.
fn explore(net: &PetriNet, bound: Option<u64>) -> StateClassGraph {
    let clock = bound.map(|_| WATCH);
    let seed = [POOL, ALIVE, CHARGED, RESTING, UNASKED, UNSEEN].into_iter().chain(clock);
    let marking = seed.fold(MarkingStateBuilder::new(), |m, p| m.tokens(p, 1)).build();
    let graph = StateClassGraph::build(&clocked(net, bound), &marking, CLASSES);
    eprintln!("bound {bound:?}: {} state classes", graph.class_count());
    assert!(graph.is_complete() && !graph.is_stopped());
    for (i, class) in graph.classes().iter().enumerate() {
        assert!(!graph.successors(i).is_empty() || !held(&graph, i), "stuck with the share: {:?}", class.marking);
        assert!(held(&graph, i) || class.marking.count(GONE) == 1, "freed beside a live worker: {:?}", class.marking);
        assert!(class.marking.places().all(|(_, n)| n <= 1), "{:?}", class.marking);
    }
    graph
}

fn held(graph: &StateClassGraph, class: usize) -> bool {
    graph.classes()[class].marking.count(FREE) == 0
}

/// Whether some run still holds the share when `bound` has passed since the command ended.
fn holds_past(net: &PetriNet, bound: u64) -> bool {
    let graph = explore(net, Some(bound));
    (0..graph.class_count()).any(|i| held(&graph, i) && graph.classes()[i].marking.count(LATE) == 1)
}

/// Whether some run never gives the share back: a loop among the states that hold it. Every loop
/// passes `Wake`, and so takes time.
fn holds_forever(net: &PetriNet) -> bool {
    let graph = explore(net, None);
    let mut left: BTreeSet<usize> = (0..graph.class_count()).filter(|&i| held(&graph, i)).collect();
    loop {
        let before = left.len();
        let kept = left.iter().copied().filter(|&i| graph.successors(i).iter().any(|next| left.contains(next))).collect();
        left = kept;
        if left.len() == before {
            return !left.is_empty();
        }
    }
}

#[test]
fn what_a_command_leaves_behind_cannot_keep_the_share_past_the_bound() {
    let net = world();
    assert!(!holds_past(&net, bound() + 1));
    assert!(holds_past(&net, bound() - 1), "the bound must be the real one, not a loose one");
    assert!(!holds_forever(&net));
}

/// Without the first step this is the scheduler up to 0.17: it waited for as long as they lived.
#[test]
fn without_either_push_a_worker_can_hold_the_share_forever() {
    let net = world();
    for (step, push) in [("ending/AskLeftovers", "ending/Ask"), ("ending/EndByForce", "ending/Force")] {
        let mutant = rewrite_output(&net, step, push, &["ending/Wait"]);
        assert!(holds_forever(&mutant), "{step}");
    }
}

#[test]
fn every_state_has_one_push_on_both_executors() {
    lint_names(ENDING.owned.net(), false);
    lint_arcs(ENDING.owned.net());
    let ticket = Arc::new(7);
    for bits in 0..8_u8 {
        let over = Over { asked: bits & 1 != 0, stopped: bits & 2 != 0, due: bits & 4 != 0 };
        let expected = match (over.asked, over.stopped, over.due) {
            (true, _, true) => Push::Force,
            (false, true, _) | (false, false, true) => Push::Ask,
            _ => Push::Wait,
        };
        assert_eq!(compare(&ENDING, &ticket, &facts(over)), expected, "{over:?}");
    }
}
