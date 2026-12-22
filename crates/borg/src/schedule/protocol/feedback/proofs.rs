//! A worker may leave the tree at any time. The owner looks once, a peer may look before the release,
//! and the release reads under the queue lock what either of them recorded.

use std::collections::{BTreeMap, BTreeSet};

use libpetri_core::petri_net::PetriNet;

use super::*;
use crate::schedule::protocol::change::proofs::world::{lint_boundaries, rewrite_output, step};
use crate::schedule::protocol::change::proofs::{Proof, Property, lint_arcs, lint_names};
use crate::schedule::protocol::tests::compare;

const LESSONS: [Name; 4] = ["MemoryAndWidth", "MemoryOnly", "WidthOnly", "UpwardOnly"];

fn cell(name: &str) -> String {
    format!("cell/{name}")
}

fn world() -> PetriNet {
    let def = feedback_def();
    let ports = BTreeMap::from([("cell".to_owned(), def.iface().ports().map(|p| cell(&p.name)).collect::<BTreeSet<_>>())]);
    let mut steps = vec![
        step("WorkerLeaves".into(), &["Inside"], &[], &["Left"]),
        step("OwnerSeesAll".into(), &["OwnerLooks"], &["Inside"], &[&cell(WHOLE), "OwnerLooked"]),
        step("OwnerSeesGap".into(), &["OwnerLooks"], &["Left"], &[&cell(GAP), "OwnerLooked", "OwnerSaw"]),
        step("PeerSeesGap".into(), &["RowClean"], &["Left"], &["RowDisputed", "PeerSaw"]),
        step("ReleaseClean".into(), &["RowClean", "OwnerLooked"], &[], &[&cell(DONE), &cell(SETTLED)]),
        step("ReleaseDisputed".into(), &["RowDisputed", "OwnerLooked"], &[], &[&cell(DONE), &cell(DOUBT)]),
    ];
    for (open, facts) in [("Counters", [COUNTED, UNCOUNTED]), ("Width", [STABLE, UNSTABLE])] {
        steps.extend(facts.map(|fact| step(format!("See.{fact}"), &[open], &[], &[&cell(fact)])));
    }
    steps.extend(LESSONS.map(|lesson| step(format!("Merge.{lesson}"), &[&cell(lesson)], &[], &["Merged", &format!("learned.{lesson}")])));
    let net = PetriNet::builder("Completion").compose_with(&def.instantiate_unit("cell"), |_| {}).transitions(steps).build();
    lint_boundaries(&net, &ports);
    net
}

fn proof_of(net: &PetriNet) -> Proof<'_> {
    let own = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    let mut sinks = own(&["Inside", "Left", "OwnerSaw", "PeerSaw", "Merged"]);
    sinks.extend(LESSONS.map(|lesson| format!("learned.{lesson}")));
    Proof::new(net, own(&["Inside", "OwnerLooks", "RowClean", "Counters", "Width"]), sinks)
}

#[test]
fn an_escape_anyone_recorded_never_lowers_the_memory_floor() {
    let net = world();
    let proof = proof_of(&net);
    proof.proven(Property::deadlock_free());
    proof.one_safe();
    proof.proven(Property::quiescent_count(vec!["Merged".to_owned()], 1, Some(1), Vec::new()));
    for witness in ["OwnerSaw", "PeerSaw"] {
        for lesson in ["MemoryAndWidth", "MemoryOnly", "WidthOnly"] {
            proof.forbidden(&[witness.to_owned(), format!("learned.{lesson}")]);
        }
        proof.witness(&[witness.to_owned(), "learned.UpwardOnly".to_owned()], &["WorkerLeaves"]);
    }
    for lesson in LESSONS {
        proof.witness(&["Inside".to_owned(), format!("learned.{lesson}")], &["ReleaseClean"]);
    }
}

#[test]
fn ignoring_the_owner_or_the_release_is_caught() {
    let net = world();
    for (step, from, to, witness) in [("cell/DoubtTree", OUTSIDE, INSIDE, "OwnerSaw"), ("cell/DoubtRelease", "Disputed", "Joined", "PeerSaw")] {
        let mutant = rewrite_output(&net, step, &cell(from), &[&cell(to)]);
        proof_of(&mutant).witness(&[witness.to_owned(), "learned.MemoryAndWidth".to_owned()], &["WorkerLeaves", step]);
    }
}

#[test]
fn memory_and_width_qualify_apart_on_both_executors() {
    lint_names(FEEDBACK.owned.net(), false);
    lint_arcs(FEEDBACK.owned.net());
    for bits in 0..16_u8 {
        let on = |bit: u8| bits & (1 << bit) != 0;
        let ended = Ended { whole: on(0), settled: on(1), counted: on(2), stable: on(3) };
        let joined = ended.whole && ended.settled;
        let expected = Lesson { memory: joined && ended.counted, width: joined && ended.stable };
        assert_eq!(compare(&FEEDBACK, &Arc::new(7), &facts(ended)), expected, "{ended:?}");
    }
}
