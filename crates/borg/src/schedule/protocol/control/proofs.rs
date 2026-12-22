//! Every rung's fact is chosen freely by the host, in any order, and stays visible afterwards.

use std::collections::{BTreeMap, BTreeSet};

use libpetri_core::petri_net::PetriNet;

use super::*;
use crate::schedule::protocol::change::proofs::world::{lint_boundaries, rewrite_output, step};
use crate::schedule::protocol::change::proofs::{Proof, Property, lint_arcs, lint_names};
use crate::schedule::protocol::tests::compare;

const RUNGS: [&[Name]; 6] = [&[BARRED, MAY_ACT], &[RECALLED, NO_RECALL], &[ASKED, DENIED, UNASKED], &[PRESSED, UNPRESSED], &[HUNGRY, FED], &[IDLE, BUSY]];

/// What must not have been seen when a choice is made, written down apart from the arcs.
const EXCLUDES: [(Name, &[Name]); 8] = [
    ("Inhibited", &[MAY_ACT]),
    ("Recall", &[BARRED, NO_RECALL]),
    ("Operator", &[BARRED, RECALLED, DENIED, UNASKED]),
    ("Denied", &[BARRED, RECALLED, ASKED, UNASKED]),
    ("Relief", &[BARRED, RECALLED, ASKED, DENIED, UNPRESSED]),
    ("Growth", &[BARRED, RECALLED, ASKED, DENIED, PRESSED, FED]),
    ("Return", &[BARRED, RECALLED, ASKED, DENIED, PRESSED, HUNGRY, BUSY]),
    ("Hold", &[BARRED, RECALLED, ASKED, DENIED, PRESSED, HUNGRY, IDLE]),
];

fn cell(name: &str) -> String {
    format!("cell/{name}")
}

fn seen(name: &str) -> String {
    format!("seen.{name}")
}

fn world() -> PetriNet {
    let def = control_def();
    let ports = BTreeMap::from([("cell".to_owned(), def.iface().ports().map(|p| cell(&p.name)).collect::<BTreeSet<_>>())]);
    let host = RUNGS
        .iter()
        .enumerate()
        .flat_map(|(rung, facts)| facts.iter().map(move |fact| step(format!("See.{fact}"), &[&format!("open.{rung}")], &[], &[&cell(fact), &seen(fact)])));
    let net = PetriNet::builder("ControlTurn").compose_with(&def.instantiate_unit("cell"), |_| {}).transitions(host.collect::<Vec<_>>()).build();
    lint_boundaries(&net, &ports);
    net
}

fn proof_of(net: &PetriNet) -> Proof<'_> {
    let seed = (0..RUNGS.len()).map(|rung| format!("open.{rung}")).chain([cell(DECIDE)]);
    let choices = OUT.iter().map(|rest| cell(rest.0));
    let sinks = RUNGS.concat().into_iter().map(seen).chain(choices).chain([cell(DECIDED)]).collect();
    Proof::new(net, seed, sinks)
}

#[test]
fn one_choice_and_never_past_a_more_urgent_fact() {
    let net = world();
    let proof = proof_of(&net);
    proof.proven(Property::deadlock_free());
    proof.one_safe();
    proof.proven(Property::quiescent_count(OUT.iter().map(|rest| cell(rest.0)).collect(), 1, Some(1), Vec::new()));
    for (choice, excluded) in EXCLUDES {
        for fact in excluded {
            proof.forbidden(&[cell(choice), seen(fact)]);
        }
        proof.witness(&[cell(choice)], &[]);
    }
    // The choice did not wait for facts that no longer matter, and those are still void afterwards.
    proof.witness(&[cell("Recall"), seen(ASKED), seen(PRESSED), seen(HUNGRY), seen(IDLE)], &["cell/RecallLoan"]);
}

#[test]
fn a_dropped_stop_or_recall_and_a_request_after_relief_are_each_caught() {
    let net = world();
    for (step, from, to, choice, fact) in [
        ("cell/Inhibit", "Inhibited", RUNNING, "Recall", BARRED),
        ("cell/RecallLoan", "Recall", KEPT, "Operator", RECALLED),
        ("cell/FollowRequest", "Operator", FREE, "Relief", ASKED),
        ("cell/RelieveMemory", "Relief", CALM, "Growth", PRESSED),
        ("cell/LendLane", "Growth", STEADY, "Return", HUNGRY),
    ] {
        let mutant = rewrite_output(&net, step, &cell(from), &[&cell(to)]);
        proof_of(&mutant).witness(&[cell(choice), seen(fact)], &[step]);
    }
}

#[test]
fn all_96_combinations_follow_the_written_order_on_both_executors() {
    lint_names(CONTROL.owned.net(), false);
    lint_arcs(CONTROL.owned.net());
    let turn = Arc::new((7, 3));
    let mut met = BTreeMap::new();
    for bits in 0..32_u8 {
        for asked in [None, Some(false), Some(true)] {
            let on = |bit: u8| bits & (1 << bit) != 0;
            let wants = Wants { permitted: on(0), recall: on(1), asked, relief: on(2), growth: on(3), idle: on(4) };
            let order = [
                (!wants.permitted, Choice::Inhibited),
                (wants.recall, Choice::Recall),
                (asked == Some(true), Choice::Operator),
                (asked == Some(false), Choice::Denied),
                (wants.relief, Choice::Relief),
                (wants.growth, Choice::Growth),
                (wants.idle, Choice::Return),
            ];
            let expected = order.iter().find(|(due, _)| *due).map_or(Choice::Hold, |(_, choice)| *choice);
            assert_eq!(compare(&CONTROL, &turn, &facts(wants)), expected, "{wants:?}");
            *met.entry(format!("{expected:?}")).or_insert(0) += 1;
        }
    }
    assert_eq!(met.len(), OUT.len(), "{met:?}");
    assert!(CONTROL.run(&turn, &[MAY_ACT, NO_RECALL, PRESSED, FED, BUSY]).is_err(), "a missing fact is not a decision");
}
