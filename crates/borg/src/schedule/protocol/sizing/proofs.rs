//! One command, run again and again. The production cell gives each run its share; the steps around it are a command
//! that goes by the memory it is told, so it needs the whole request but shows that only when it has it.
//!
//! A run at a smaller share is a run below the need. That such runs are few in a row, and end for good, is the
//! claim. Assumed: runs follow one another, and no old one is forgotten. That a run is measured is the tests' part, as is
//! the arithmetic of the need (sizing.rs).

use std::collections::BTreeSet;

use libpetri_core::petri_net::PetriNet;
use libpetri_verification::marking_state::MarkingStateBuilder;
use libpetri_verification::state_class_graph::StateClassGraph;

use super::*;
use crate::schedule::protocol::change::proofs::world::{lint_boundaries, rewrite_output, step};
use crate::schedule::protocol::change::proofs::{lint_arcs, lint_names};
use crate::schedule::protocol::tests::compare;

const CLASSES: usize = 1_000;
const IDLE: Name = "NextRun";
const HIDDEN: Name = "need.Hidden";
const SHOWN: Name = "need.Shown";
const BELOW_NEED: &str = "Below.";

fn saved(turn: usize) -> String {
    format!("saved.{}", TURN[turn])
}

fn cell(name: &str) -> String {
    format!("size/{name}")
}

fn world() -> PetriNet {
    let (run, sized) = (cell(RUN), cell("Sized"));
    let mut steps = vec![
        step("Submit.reached".into(), &[IDLE], &[SHOWN], &[&run, &cell(REACHED)]),
        step("Needed".into(), &[&cell("Needed")], &[], &[IDLE]),
        step("Refreshed".into(), &[&cell("Refreshed"), &cell(TURN[0]), HIDDEN], &[], &[IDLE, &saved(0), SHOWN]),
    ];
    for (turn, mark) in TURN.into_iter().enumerate() {
        steps.push(step(format!("Submit.{mark}"), &[IDLE, &saved(turn)], &[HIDDEN], &[&run, &cell(BELOW), &cell(mark)]));
        steps.push(step(format!("{BELOW_NEED}{mark}"), &[&sized, &cell(mark)], &[], &[IDLE, &saved(turn)]));
    }
    let def = sizing_def();
    let ports = def.iface().ports().map(|p| cell(&p.name)).collect::<BTreeSet<_>>();
    let net = PetriNet::builder("OneCommand").compose_with(&def.instantiate_unit("size"), |_| {}).transitions(steps).build();
    lint_boundaries(&net, &[("size".to_owned(), ports)].into());
    net
}

/// The most runs below the need in a row, from any turn; None without an end.
fn longest(net: &PetriNet) -> Option<usize> {
    (0..TURNS).try_fold(0, |most, turn| {
        let seed = [IDLE.to_owned(), HIDDEN.to_owned(), saved(turn)];
        let marking = seed.iter().fold(MarkingStateBuilder::new(), |m, p| m.tokens(p, 1)).build();
        let graph = StateClassGraph::build(net, &marking, CLASSES);
        assert!(graph.is_complete() && !graph.is_stopped());
        for (i, class) in graph.classes().iter().enumerate() {
            assert!(!graph.successors(i).is_empty(), "a run that never gets a share: {:?}", class.marking);
            assert!(class.marking.places().all(|(_, n)| n <= 1), "{:?}", class.marking);
        }
        Some(most.max(streak(&graph)?))
    })
}

fn streak(graph: &StateClassGraph) -> Option<usize> {
    let steps = |at| {
        graph
            .enabled_transitions(at)
            .iter()
            .flat_map(move |name| graph.branch_edges(at, name).into_iter().map(move |edge| (edge.to, name.starts_with(BELOW_NEED))))
    };
    let mut most = vec![0; graph.class_count()];
    // Without a loop through such a run every value is final after as many rounds as there are classes.
    for _ in 0..=most.len() {
        let next: Vec<_> = (0..most.len()).map(|at| steps(at).map(|(to, below)| most[to] + usize::from(below)).max().unwrap_or(0)).collect();
        if next == most {
            return most.into_iter().max();
        }
        most = next;
    }
    None
}

#[test]
fn a_need_that_a_smaller_share_hides_shows_after_four_runs_at_most() {
    assert_eq!(longest(&world()), Some(TURNS - 1));
}

#[test]
fn without_the_full_turn_a_hidden_need_is_never_met() {
    let mutant = rewrite_output(&world(), "size/Refresh", "size/Refreshed", &["size/Sized"]);
    assert_eq!(longest(&mutant), None);
}

#[test]
fn every_state_has_one_answer_on_both_executors() {
    lint_names(SIZING.owned.net(), false);
    lint_arcs(SIZING.owned.net());
    for (need, expected) in [(Need::Unknown, Sizing::Unknown), (Need::Reached, Sizing::Needed)] {
        assert_eq!(compare(&SIZING, &Arc::new(()), &[need.fact()]), expected, "{need:?}");
        assert_eq!(size(need, None).unwrap(), expected);
        assert!(size(need, Some(Spent::FULL)).is_err(), "only a smaller share takes a turn");
    }
    for (turn, name) in (0..).zip(TURN) {
        let next = Spent::new(turn + 1).map_or(Sizing::Refresh, Sizing::Less);
        assert_eq!(compare(&SIZING, &Arc::new(()), &[BELOW, name]), next, "{turn}");
        assert_eq!(size(Need::Below, Spent::new(turn)).unwrap(), next);
    }
    assert!(size(Need::Below, None).is_err(), "a smaller share takes a turn");
    assert_eq!(Spent::new(u8::try_from(TURNS).unwrap()), None);
}
