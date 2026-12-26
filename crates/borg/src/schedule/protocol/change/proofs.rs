//! Bounded checking of the production topology (VER-002/004/006/013/017/024).
//! These markings do not prove quantity arithmetic, clock/OS truth, or what a power loss leaves of the queue.

pub(in crate::schedule::protocol) mod world;

use std::collections::BTreeSet;

use libpetri_core::input::In;
use libpetri_core::output::Out;
use libpetri_core::petri_net::PetriNet;
use libpetri_core::place::PlaceRef;
use libpetri_core::timing::Timing;
use libpetri_verification::environment::EnvironmentAnalysisMode;
use libpetri_verification::marking_state::{MarkingState, MarkingStateBuilder};
use libpetri_verification::property::SmtProperty;
use libpetri_verification::result::{AttemptOutcome, CounterexampleTiming, VerificationResult, VerificationRoute};
use libpetri_verification::smt_verifier::SmtVerifier;
use libpetri_verification::state_space_cache::StateSpaceCache;

use super::*;

const CLASSES: usize = 50_000;
const BUDGET_MS: u64 = 5_000;

pub(in crate::schedule::protocol) type Property = SmtProperty;

fn names(seeds: &[Name]) -> Vec<String> {
    seeds.iter().map(|name| (*name).to_owned()).collect()
}

fn exact(places: Vec<String>, n: usize) -> Property {
    Property::quiescent_count(places, n, Some(n), Vec::new())
}

pub(in crate::schedule::protocol) struct Proof<'a> {
    net: &'a PetriNet,
    marking: MarkingState,
    sinks: Vec<String>,
    cache: StateSpaceCache,
}

impl<'a> Proof<'a> {
    pub(in crate::schedule::protocol) fn new(net: &'a PetriNet, marked: impl IntoIterator<Item = String>, sinks: Vec<String>) -> Self {
        let mut seed = MarkingStateBuilder::new();
        for place in marked {
            assert!(net.places().iter().any(|p| p.name() == place), "unknown seed {place}");
            seed = seed.tokens(place, 1);
        }
        Self { net, marking: seed.build(), sinks, cache: StateSpaceCache::new() }
    }

    fn query(&self, property: Property) -> VerificationResult {
        let description = property.description();
        let result = SmtVerifier::for_net(self.net)
            .initial_marking(self.marking.clone())
            .sink_places(self.sinks.iter().cloned())
            .environment_mode(EnvironmentAnalysisMode::AlwaysAvailable)
            .linear_bound(false)
            .partial_order_reduction(false)
            .assume_atomic_firing(false)
            .enumeration_max_classes(CLASSES)
            .timeout(BUDGET_MS)
            .total_budget(BUDGET_MS)
            .state_space_cache(&self.cache)
            .property(property)
            .verify();
        let classes = result.report.lines().find(|line| line.starts_with("State classes:"));
        eprintln!(
            "{} | {description} | marking={:?} sinks={:?} environment=AlwaysAvailable (closed) \
             limit={CLASSES}/{BUDGET_MS}ms route={:?} elapsed={}ms {:?} verdict={:?} \
             witness={:?} last={:?}",
            self.net.name(),
            self.marking,
            self.sinks,
            result.route,
            result.elapsed_ms,
            classes,
            result.verdict,
            result.counterexample_transitions,
            result.counterexample_trace.last(),
        );
        assert_eq!(result.route, VerificationRoute::Enumeration, "{}", result.report);
        assert!(classes.is_some(), "{}", result.report);
        assert!(!result.attempts.iter().any(|a| a.outcome == AttemptOutcome::Truncated), "{}", result.report);
        assert!(!result.report.contains("truncated"), "{}", result.report);
        result
    }

    pub(in crate::schedule::protocol) fn proven(&self, property: Property) {
        let result = self.query(property);
        assert!(result.is_proven(), "{}", result.report);
    }

    pub(in crate::schedule::protocol) fn refuted(&self, property: Property) {
        let result = self.query(property);
        assert!(result.is_violated(), "{}", result.report);
    }

    pub(in crate::schedule::protocol) fn forbidden(&self, places: &[String]) {
        self.proven(Property::unreachable(places.to_vec()));
    }

    /// Invert the safety query to obtain a constructive reachability witness.
    pub(in crate::schedule::protocol) fn witness(&self, places: &[String], ordered_steps: &[&str]) -> VerificationResult {
        let result = self.query(Property::unreachable(places.to_vec()));
        check_witness(&result, places, ordered_steps);
        result
    }

    pub(in crate::schedule::protocol) fn one_safe(&self) {
        for place in self.net.places() {
            self.proven(Property::place_bound(place.name(), 1));
        }
    }
}

fn check_witness(result: &VerificationResult, marked: &[String], ordered_steps: &[&str]) {
    assert!(result.is_violated(), "{}", result.report);
    assert_eq!(result.counterexample_confirmed, Some(true), "{}", result.report);
    assert_eq!(result.counterexample_timing, Some(CounterexampleTiming::UntimedNet));
    let last = result.counterexample_trace.last().expect("witness marking");
    assert!(marked.iter().all(|p| last.count(p) == 1), "{:?}", result.counterexample_trace);
    let mut fired = result.counterexample_transitions.iter();
    for &step in ordered_steps {
        assert!(fired.any(|name| name == step), "missing ordered step {step}: {:?}", result.counterexample_transitions);
    }
}

pub(in crate::schedule::protocol) fn lint_names(net: &PetriNet, composed: bool) {
    let mut names = BTreeSet::new();
    for name in net.places().iter().map(PlaceRef::name).chain(net.transitions().iter().map(Transition::name)) {
        assert!(names.insert(name), "duplicate node name {name}");
        assert!(name.split('/').all(|segment| !segment.is_empty()));
        assert!(composed || !name.contains('/'), "reserved separator in {name}");
        assert!(!name.starts_with("inflight:") && !name.starts_with("complete:"), "reserved prefix in {name}");
    }
}

fn output_names(output: &Out) -> impl Iterator<Item = &str> {
    let leaves = match output {
        Out::Place(_) => std::slice::from_ref(output),
        Out::And(children) => children,
        _ => panic!("expected one whole output set: {output:?}"),
    };
    leaves.iter().map(|out| match out {
        Out::Place(place) => place.name(),
        _ => panic!("expected output leaf: {out:?}"),
    })
}

pub(in crate::schedule::protocol) fn lint_arcs(net: &PetriNet) {
    let mut used = BTreeSet::new();
    for t in net.transitions() {
        assert!(matches!(t.timing(), Timing::Immediate));
        assert!(t.resets().is_empty() && t.match_spec().is_none() && !t.has_action_timeout());
        assert!(t.input_specs().iter().all(|i| matches!(i, In::One { .. })));
        // The one step without an output voids a single unused fact once the decision is made.
        let void = t.name().rsplit('/').next().is_some_and(|n| n.starts_with("Void")) && t.input_specs().len() == 1 && t.reads().len() == 1;
        assert!(t.output_spec().is_some() || void, "undeclared output of {}", t.name());
        let outputs = t.output_spec().into_iter().flat_map(output_names);
        let mut unique = BTreeSet::new();
        for dest in outputs {
            assert!(unique.insert(dest), "duplicate output {dest} from {}", t.name());
        }
        used.extend(unique);
        used.extend(t.input_specs().iter().map(In::place_name));
        used.extend(t.reads().iter().map(|r| r.place.name()));
        used.extend(t.inhibitors().iter().map(|a| a.place.name()));
    }
    let declared: BTreeSet<_> = net.places().iter().map(PlaceRef::name).collect();
    assert_eq!(used, declared, "dead or undeclared place in {}", net.name());
    assert!(net.terminals().is_empty(), "terminal shortcuts quiescence");
}

fn only_cell_outcome(net: &PetriNet, marked: &[Name], outcomes: &[Rest<Decision>], expected: Name) {
    // Record the ownership contract independently of the outputs declared by production.
    let marks: Marks = match expected {
        ISSUED => &[POOL, BUSY, WRITING],
        APPLIED | EXCESS | REFUSED | DECLINED => &[POOL, FREE, FENCE],
        HELD => &[POOL, BUSY, FENCE],
        FENCED if marked.contains(&CURRENT) => &[POOL, FREE, FENCE, ESCAPED],
        FENCED => &[POOL, BUSY, FENCE, ESCAPED],
        _ => panic!("unknown disposition {expected}"),
    };
    let sinks = std::iter::once(expected).chain(marks.iter().copied()).map(str::to_owned).collect();
    let proof = Proof::new(net, names(marked), sinks);
    proof.proven(Property::deadlock_free());
    proof.proven(exact(outcomes.iter().map(|rest| rest.0.to_owned()).collect(), 1));
    for &p in marks {
        proof.proven(exact(vec![p.to_owned()], 1));
    }
    proof.one_safe();
}

#[test]
fn production_cells_account_for_every_legal_fact_marking() {
    for machine in [&*ISSUE, &*CERTIFY] {
        lint_names(machine.owned.net(), false);
        lint_arcs(machine.owned.net());
    }
    for (budget, owner, issue, certify) in [
        (ROOM, LIVE, [ISSUED, ISSUED, DECLINED, FENCED], [REFUSED, APPLIED, HELD, FENCED]),
        (CUT, LIVE, [REFUSED, DECLINED, DECLINED, FENCED], [REFUSED, EXCESS, HELD, FENCED]),
        (ROOM, STOP, [DECLINED, DECLINED, DECLINED, FENCED], [HELD, HELD, HELD, FENCED]),
        (CUT, STOP, [DECLINED, DECLINED, DECLINED, FENCED], [HELD, HELD, HELD, FENCED]),
    ] {
        for (fact, expected) in [ORIGINAL, BASE, PARTIAL, LOST].into_iter().zip(issue) {
            only_cell_outcome(ISSUE.owned.net(), &[CURRENT, POOL, FREE, FENCE, budget, owner, fact], ISSUE_OUT, expected);
        }
        for (fact, expected) in [ORIGINAL, TARGET, PARTIAL, LOST].into_iter().zip(certify) {
            only_cell_outcome(CERTIFY.owned.net(), &[ISSUED, POOL, BUSY, FENCE, budget, owner, fact], CERTIFY_OUT, expected);
        }
    }
}
