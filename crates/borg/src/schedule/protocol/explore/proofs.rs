//! Two submissions of one profile. Each reads the permit under the queue lock; a holder keeps it
//! until its job ends. Every other fact is chosen freely, one after the other under the same lock.

use std::collections::{BTreeMap, BTreeSet};

use libpetri_core::petri_net::PetriNet;

use super::*;
use crate::schedule::protocol::change::proofs::world::{lint_boundaries, rewrite_output, step};
use crate::schedule::protocol::change::proofs::{Proof, Property, lint_arcs, lint_names};
use crate::schedule::protocol::tests::compare;

const JOBS: [Name; 2] = ["A", "B"];
const LOCK: Name = "QueueLock";
const FREE: Name = "ProfilePermit";
const LENT: Name = "ProfilePermitLent";
const CHOICES: [&[Name]; 4] = [&[COLD, WARM], &[REFRESH, PROBE, PLAIN], &[OPEN, SHUT], &[GAIN, LOSS]];
const EXITS: [Name; 4] = ["Reference", "HeldReference", "Neighbor", "Learned"];

fn world() -> PetriNet {
    let def = explore_def();
    let mut ports = BTreeMap::new();
    let mut steps = Vec::new();
    let mut builder = PetriNet::builder("TwoSubmissions");
    for job in JOBS {
        let own = |name: &str| format!("{job}/{name}");
        let at = |name: &str| format!("{job}.{name}");
        ports.insert(job.to_owned(), def.iface().ports().map(|p| own(&p.name)).collect::<BTreeSet<_>>());
        builder = builder.compose_with(&def.instantiate_unit(job), |_| {});
        for (i, facts) in CHOICES.iter().enumerate() {
            let next = if i + 1 == CHOICES.len() { own(SLOT) } else { at(&format!("reads.{}", i + 1)) };
            steps.extend(facts.iter().map(|fact| step(at(&format!("See.{fact}")), &[&at(&format!("reads.{i}"))], &[], &[&own(fact), &next])));
        }
        steps.push(step(at("SubmitWithPermit"), &[LOCK, FREE, &at("new")], &[], &[&at("reads.0"), &own(PERMIT), &at("reading")]));
        steps.push(step(at("SubmitWithout"), &[LOCK, &at("new")], &[LENT], &[&at("reads.0"), &own(TAKEN), &at("reading")]));
        for exit in EXITS {
            for (mark, give) in [
                (PERMIT, vec![LOCK.to_owned(), FREE.to_owned(), at("runs")]),
                (TAKEN, vec![LOCK.to_owned(), at("runs")]),
                (HELD, vec![LOCK.to_owned(), LENT.to_owned(), at("holds")]),
            ] {
                if OUT.iter().any(|rest| rest.0 == exit && rest.2.contains(&mark)) || mark == HELD {
                    let give: Vec<_> = give.iter().map(String::as_str).collect();
                    steps.push(step(at(&format!("Commit.{exit}.{mark}")), &[&own(exit), &own(mark), &own(DECIDED), &at("reading")], &[], &give));
                }
            }
        }
        steps.push(step(at("Finish"), &[LOCK, &at("holds"), LENT], &[], &[LOCK, FREE, &at("held")]));
    }
    let net = builder.transitions(steps).build();
    lint_boundaries(&net, &ports);
    net
}

fn proof_of(net: &PetriNet) -> Proof<'_> {
    let of = |names: &[&str]| JOBS.iter().flat_map(|job| names.iter().map(move |name| format!("{job}.{name}"))).collect::<Vec<_>>();
    let host = |extra: Vec<String>| [LOCK.to_owned(), FREE.to_owned()].into_iter().chain(extra).collect::<Vec<_>>();
    // A cold decision may commit before the voided facts of its own slot have been read.
    let void = JOBS.iter().flat_map(|job| CHOICES[1..].concat().into_iter().map(move |fact| format!("{job}/{fact}")));
    let sinks = host(of(&["runs", "held"])).into_iter().chain(void).collect();
    Proof::new(net, host(of(&["new"])), sinks)
}

#[test]
fn a_profile_never_has_two_permit_holders_but_can_have_one_after_the_other() {
    let net = world();
    let proof = proof_of(&net);
    proof.proven(Property::deadlock_free());
    proof.one_safe();
    let holds = JOBS.map(|job| format!("{job}.holds"));
    proof.forbidden(&holds);
    proof.forbidden(&[FREE.to_owned(), LENT.to_owned()]);
    proof.witness(&JOBS.map(|job| format!("{job}.held")), &["A/TryNeighbor", "A.Finish", "B/TryNeighbor", "B.Finish"]);
    proof.witness(&["A.holds".to_owned(), "B.runs".to_owned()], &["A/TryNeighbor", "B.SubmitWithout"]);
}

#[test]
fn a_probe_beside_the_holder_is_caught() {
    let net = world();
    for step in ["B/ProbeBesideHolder", "B/RefreshBesideHolder"] {
        let mutant = rewrite_output(&net, step, "B/PermitTaken", &["B/PermitHeld"]);
        proof_of(&mutant).witness(&JOBS.map(|job| format!("{job}.holds")), &["A/TryNeighbor", step]);
    }
}

#[test]
fn all_48_combinations_match_the_written_cadence_on_both_executors() {
    lint_names(EXPLORE.owned.net(), false);
    lint_arcs(EXPLORE.owned.net());
    let slot = Arc::new((Demand { cpu: 4, memory_mib: 1024 }, 3));
    let mut met = BTreeSet::new();
    for bits in 0..16_u8 {
        for due in [Due::Refresh, Due::Probe, Due::Nothing] {
            let on = |bit: u8| bits & (1 << bit) != 0;
            let known = Known { reference: on(0), due, permit: on(1), neighbor: on(2), gain: on(3) };
            let use_known = if known.gain { Width::Learned } else { Width::Reference };
            let expected = match (known.reference, due, known.permit) {
                (false, ..) | (true, Due::Refresh | Due::Probe, false) => Width::Reference,
                (true, Due::Refresh, true) => Width::HeldReference,
                (true, Due::Probe, true) if known.neighbor => Width::Neighbor,
                (true, Due::Probe, true) | (true, Due::Nothing, _) => use_known,
            };
            assert_eq!(compare(&EXPLORE, &slot, &facts(known)), expected, "{known:?}");
            met.insert(format!("{expected:?}"));
        }
    }
    assert_eq!(met.len(), EXITS.len());
}
