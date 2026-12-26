//! Closed world for the production cells. Scripted facts are one abstract growth unit and a
//! charged peer; withdrawing the budget removes room for growth until the peer drains. A slot
//! may be shared or disjoint. Exact-original refusal releases the slot; installation and
//! ambiguity keep it charged.
//! Publishing a cut takes E alone, as the real policy writers do: only an owner that keeps E from its
//! snapshot through its write excludes one. The queue lock is a separate permit.
//! Host steps are not executable adapters: they model the lock/codec/kernel boundaries, not values.

use std::collections::BTreeMap;

use libpetri_core::action::sync_action;
use libpetri_core::arc::{inhibitor, read};
use libpetri_core::input::one;
use libpetri_core::output::{and, out_place};
use libpetri_core::petri_net::PetriNetBuilder;
use libpetri_core::place::Place;
use libpetri_core::token::unit_token;

use super::*;

mod revision;

const WINDOW: Name = "QueueSnapshot";
const HIGH: Name = "BeforeCut";
const LOW: Name = "AfterCut";
const PEER: Name = "PeerCharged";
const GONE: Name = "PeerDrained";
const SPARE: Name = "AvailableGrowth";
const SPENT: Name = "ChargedGrowth";
const POST: Name = "Post";
const ACT: Name = "PublishedIssue";
const BACK: Name = "ReadbackReady";
const WROTE: Name = "KernelWriteCompleted";
const BAD_WRITE: Name = "WriteAfterCut";
const CRASHED: Name = "OwnerDiedWithIssued";
const CHARGE: Name = "Charge";
const END: Name = "Disposition";
const OBSERVED: Name = "ObservedEscape";
const CHECK_ESCAPE: Name = "CheckEscape";
const LOST_ESCAPE: Name = "LostEscape";
const REFITTED: Name = "FitAfterDrain";

#[derive(Clone, Copy)]
enum Stage {
    Issue,
    Certify,
}

impl Stage {
    fn prefix(self, owner: Owner) -> String {
        let phase = match self {
            Self::Issue => "issue",
            Self::Certify => "certify",
        };
        format!("{}-{phase}", owner.id)
    }

    fn entry(self) -> Name {
        match self {
            Self::Issue => CURRENT,
            Self::Certify => ISSUED,
        }
    }

    fn pending(self) -> Name {
        match self {
            Self::Issue => POST,
            Self::Certify => BACK,
        }
    }
}

#[derive(Clone, Copy)]
struct Owner {
    id: Name,
    ticket: Name,
    slot: Name,
    observation: Name,
    readback: Name,
    /// Whether the owner still runs normally when it certifies.
    late: Name,
}

impl Owner {
    fn local(self, name: &str) -> String {
        format!("{}.{name}", self.id)
    }

    fn resource(self, name: Name) -> String {
        format!("{}.{name}", self.slot)
    }

    fn port(self, stage: Stage, port: &str) -> String {
        match port {
            POOL => port.to_owned(),
            // Held between acquiring E and giving it back: the shared place is empty meanwhile.
            FENCE => self.local(FENCE),
            FREE | BUSY | ESCAPED => format!("{}.{port}", self.ticket),
            _ => format!("{}/{}", stage.prefix(self), port),
        }
    }

    fn step(self, stage: Stage, name: &str) -> String {
        format!("{}/{name}", stage.prefix(self))
    }

    fn finishes(self, stage: Stage, port: Name) -> String {
        format!("{}.{}", stage.prefix(self), port)
    }
}

pub(in crate::schedule::protocol) fn place(name: &str) -> Place<()> {
    Place::new(name)
}

// Only the external world and observations use this count-only notation. Decisions and branch
// outputs (including the no-write/escape result) are the original SubnetDefs below.
pub(in crate::schedule::protocol) fn step(name: String, take: &[&str], see: &[&str], give: &[&str]) -> Transition {
    let outputs = and(give.iter().map(|p| out_place(&place(p))).collect());
    let give: Vec<_> = give.iter().map(|p| (*p).to_owned()).collect();
    Transition::builder(name)
        .inputs(take.iter().map(|p| one(&place(p))).collect())
        .reads(see.iter().map(|p| read(&place(p))).collect())
        .output(outputs)
        .action(sync_action(move |ctx| {
            for dest in &give {
                ctx.output_raw(dest, unit_token().value_arc())?;
            }
            Ok(())
        }))
        .build()
}

#[derive(Default)]
struct World {
    steps: Vec<Transition>,
    seed: BTreeSet<String>,
    sinks: BTreeSet<String>,
}

impl World {
    fn step(&mut self, name: String, take: &[&str], see: &[&str], give: &[&str]) {
        self.steps.push(step(name, take, see, give));
    }

    fn mark(&mut self, seed: &[&str], sinks: &[&str]) {
        self.seed.extend(seed.iter().map(|p| (*p).to_owned()));
        self.sinks.extend(sinks.iter().map(|p| (*p).to_owned()));
    }

    fn policy(&mut self, drain_peer: bool) {
        self.mark(&[POOL, FENCE, WINDOW, HIGH, PEER], &[POOL, FENCE, WINDOW, LOW, PEER]);
        self.step("PublishCut".into(), &[FENCE, HIGH], &[], &[FENCE, LOW]);
        if drain_peer {
            self.mark(&[], &[GONE]);
            self.step("DrainPeer".into(), &[POOL, WINDOW, PEER], &[], &[POOL, WINDOW, GONE]);
        }
    }

    /// Under E then Q: project the facts, leaving both held by this owner.
    fn snapshot(&mut self, owner: Owner, stage: Stage, tag: Name, capacity: &[&str], budget: Name) {
        let issuing = matches!(stage, Stage::Issue);
        let observation = if issuing { owner.observation } else { owner.readback };
        let mut facts = [stage.entry(), budget, if issuing { LIVE } else { owner.late }, observation, FENCE].map(|port| owner.port(stage, port)).to_vec();
        if issuing && observation == LOST {
            facts.push(owner.local(OBSERVED));
        }
        if issuing && capacity.contains(&GONE) {
            let refitted = owner.local(REFITTED);
            self.mark(&[], &[&refitted]);
            facts.push(refitted);
        }
        let facts: Vec<_> = facts.iter().map(String::as_str).collect();
        self.step(format!("{}.{tag}", stage.prefix(owner)), &[FENCE, WINDOW, &owner.local(stage.pending())], capacity, &facts);
    }

    fn snapshots(&mut self, owner: Owner, stage: Stage, drain_peer: bool) {
        let spare = owner.resource(SPARE);
        // An installed or ambiguous grant is already charged; only a new one needs the slot.
        let slot: &[&str] = if matches!(stage, Stage::Issue) { &[&spare] } else { &[] };
        self.snapshot(owner, stage, "BeforeCut", &[&[HIGH], slot].concat(), ROOM);
        if drain_peer {
            self.snapshot(owner, stage, "PeerDrained", &[&[LOW, GONE], slot].concat(), ROOM);
        }
        self.snapshot(owner, stage, "Withdrawn", &[&[LOW, PEER], slot].concat(), CUT);
        if matches!(stage, Stage::Issue) {
            self.snapshot(owner, stage, "AlreadyCharged", &[&owner.resource(SPENT)], CUT);
        }
    }

    fn kernel(&mut self, owner: Owner) {
        let writing = owner.port(Stage::Issue, WRITING);
        let act = owner.local(ACT);
        let back = owner.local(BACK);
        let wrote = owner.local(WROTE);
        let bad = owner.local(BAD_WRITE);
        // The one write of the queue: the charge and the permission to act become visible together.
        self.step(
            owner.local("CommitIssue"),
            &[&owner.port(Stage::Issue, ISSUED), &owner.resource(SPARE)],
            &[],
            &[&act, &owner.local(CHARGE), &owner.resource(SPENT), WINDOW],
        );
        if owner.readback == LOST {
            self.step(owner.local("KernelRefusedWithEscape"), &[&act, &writing], &[], &[&back, &owner.local(OBSERVED), FENCE]);
        } else if owner.readback == ORIGINAL {
            self.step(owner.local("KernelRefused"), &[&act, &writing], &[], &[&back, FENCE]);
        } else {
            self.step(owner.local("KernelWrite"), &[&act, &writing], &[], &[&back, &wrote, FENCE]);
        }
        self.step(owner.local("KernelWriteUnderCut"), &[&act, &writing], &[LOW, PEER], &[&back, &wrote, FENCE, &bad]);
        self.step(owner.local("OwnerCrash"), &[&act, &writing], &[], &[&owner.local(CRASHED), &owner.local(END), FENCE]);
    }

    fn finish(&mut self, owner: Owner, stage: Stage, result: Name) {
        let outcome = owner.port(stage, result);
        let disposition = owner.finishes(stage, result);
        let end = owner.local(END);
        let charge = owner.local(CHARGE);
        let spent = owner.resource(SPENT);
        let spare = owner.resource(SPARE);
        let fence = owner.port(stage, FENCE);
        let mut take = vec![outcome.as_str(), fence.as_str()];
        let mut give = vec![disposition.as_str(), end.as_str(), WINDOW, FENCE];
        if matches!(stage, Stage::Certify) && result == REFUSED {
            take.extend([charge.as_str(), spent.as_str()]);
            give.push(&spare);
        }
        self.step(format!("{disposition}.Commit"), &take, &[], &give);
        self.mark(&[], &[&disposition]);
    }

    fn observe_escape(&mut self, owner: Owner) {
        let check = owner.local(CHECK_ESCAPE);
        let observed = owner.local(OBSERVED);
        let lost = owner.local(LOST_ESCAPE);
        self.mark(&[&check], &[&check, &observed]);
        self.steps.push(
            Transition::builder(owner.local("EscapeWasLost"))
                .input(one(&place(&check)))
                .reads(vec![read(&place(&observed)), read(&place(&owner.local(END)))])
                .inhibitor(inhibitor(&place(&owner.local(ESCAPED))))
                .output(out_place(&place(&lost)))
                .action(sync_action(move |ctx| ctx.output_raw(&lost, unit_token().value_arc())))
                .build(),
        );
    }

    fn owner(&mut self, owner: Owner, drain_peer: bool) {
        let free = owner.local(FREE);
        let spare = owner.resource(SPARE);
        self.mark(
            &[&owner.local(POST), &free, &spare],
            &[
                &free,
                &owner.local(BUSY),
                &owner.local(ESCAPED),
                &owner.local(CHARGE),
                &owner.local(END),
                &owner.local(WROTE),
                &owner.local(CRASHED),
                &spare,
                &owner.resource(SPENT),
            ],
        );
        self.snapshots(owner, Stage::Issue, drain_peer);
        self.snapshots(owner, Stage::Certify, drain_peer);
        self.kernel(owner);
        for result in [REFUSED, DECLINED, FENCED] {
            self.finish(owner, Stage::Issue, result);
        }
        for result in [APPLIED, EXCESS, REFUSED, HELD, FENCED] {
            self.finish(owner, Stage::Certify, result);
        }
        if owner.observation == LOST || owner.readback == LOST {
            self.observe_escape(owner);
        }
    }
}

fn compose(net: PetriNetBuilder, def: &SubnetDef, owner: Owner, stage: Stage, ports: &mut BTreeMap<String, BTreeSet<String>>) -> PetriNetBuilder {
    let prefix = stage.prefix(owner);
    let instance = def.instantiate_unit(prefix.as_str());
    let resolved = def.iface().ports().map(|port| owner.port(stage, &port.name)).collect();
    assert!(ports.insert(prefix, resolved).is_none());
    net.compose_with(&instance, |bind| {
        for port in def.iface().ports() {
            let name = port.name.as_ref();
            if matches!(name, POOL | FENCE | FREE | BUSY | ESCAPED) {
                bind.bind_port(name, &place(&owner.port(stage, name)));
            }
        }
    })
}

pub(in crate::schedule::protocol) fn lint_boundaries(net: &PetriNet, ports: &BTreeMap<String, BTreeSet<String>>) {
    lint_names(net, true);
    lint_arcs(net);
    for t in net.transitions() {
        let scope = net.subnet_of(t.name());
        let destinations = t.output_places().iter().map(PlaceRef::name);
        let observed = t.reads().iter().map(|r| r.place.name()).chain(t.inhibitors().iter().map(|a| a.place.name()));
        for p in t.input_specs().iter().map(In::place_name).chain(destinations).chain(observed) {
            let source = net.subnet_of(p);
            if scope == source {
                continue;
            }
            for iface in scope.into_iter().chain(source) {
                assert!(ports[iface].contains(p), "boundary crossed outside a port: {} -> {p}", t.name());
            }
        }
    }
}

struct Fixture {
    net: PetriNet,
    world: World,
}

impl Fixture {
    fn new(label: Name, owners: &[Owner], drain_peer: bool) -> Self {
        let mut world = World::default();
        world.policy(drain_peer);
        let mut builder = PetriNet::builder(label);
        let mut ports = BTreeMap::new();
        for &owner in owners {
            world.owner(owner, drain_peer);
            builder = compose(builder, &issue_def(), owner, Stage::Issue, &mut ports);
            builder = compose(builder, &certify_def(), owner, Stage::Certify, &mut ports);
        }
        let net = builder.transitions(std::mem::take(&mut world.steps)).build();
        lint_boundaries(&net, &ports);
        Self { net, world }
    }

    fn proof(&self) -> Proof<'_> {
        self.proof_of(&self.net)
    }

    fn proof_of<'a>(&self, net: &'a PetriNet) -> Proof<'a> {
        Proof::new(net, self.world.seed.iter().cloned(), self.world.sinks.iter().cloned().collect())
    }
}

const A: Owner = Owner { id: "A", ticket: "A", slot: "lane-a", observation: ORIGINAL, readback: TARGET, late: LIVE };
const B: Owner = Owner { id: "B", ticket: "B", slot: "lane-b", observation: ORIGINAL, readback: TARGET, late: LIVE };

fn owner_properties(proof: &Proof<'_>, owner: Owner) {
    let writing = owner.port(Stage::Issue, WRITING);
    let issued = owner.port(Stage::Issue, ISSUED);
    let applied = owner.port(Stage::Certify, APPLIED);
    let outcomes = [(Stage::Issue, ISSUE_OUT), (Stage::Certify, CERTIFY_OUT)]
        .into_iter()
        .flat_map(|(stage, outcomes)| outcomes.iter().filter(|rest| rest.0 != ISSUED).map(move |rest| owner.finishes(stage, rest.0)))
        .chain(std::iter::once(owner.local(CRASHED)))
        .collect();
    proof.proven(exact(outcomes, 1));
    proof.proven(exact(vec![owner.local(END)], 1));
    proof.proven(exact(vec![owner.local(FREE), owner.local(BUSY)], 1));
    proof.proven(Property::mutual_exclusion(vec![owner.local(FREE), owner.local(BUSY)]));
    proof.proven(Property::mutual_exclusion(vec![FENCE.to_owned(), writing.clone()]));
    proof.proven(Property::mutual_exclusion(vec![owner.resource(SPARE), owner.resource(SPENT)]));
    proof.proven(exact(vec![owner.resource(SPARE), owner.resource(SPENT)], 1));
    proof.forbidden(&[owner.local(BAD_WRITE)]);
    // Before and after the single commit alike: no cut can land between decision and write.
    proof.forbidden(&[issued, LOW.to_owned(), PEER.to_owned()]);
    proof.forbidden(&[writing, LOW.to_owned(), PEER.to_owned()]);
    proof.forbidden(&[applied, LOW.to_owned(), PEER.to_owned()]);
    // A write is authorized only once its charge is published, and an unissued revision charges nothing.
    proof.forbidden(&[owner.local(ACT), owner.resource(SPARE)]);
    for result in [REFUSED, DECLINED, FENCED] {
        proof.forbidden(&[owner.finishes(Stage::Issue, result), owner.local(CHARGE)]);
        proof.forbidden(&[owner.finishes(Stage::Issue, result), owner.local(BUSY)]);
    }
    proof.forbidden(&[owner.local(CRASHED), owner.local(FREE)]);
    proof.forbidden(&[owner.local(CRASHED), owner.resource(SPARE)]);
}

fn world_properties(proof: &Proof<'_>, owners: &[Owner]) {
    proof.proven(Property::deadlock_free());
    for permit in [POOL, FENCE, WINDOW] {
        proof.proven(exact(vec![permit.to_owned()], 1));
    }
    proof.one_safe();
    for &owner in owners {
        owner_properties(proof, owner);
    }
}

#[test]
fn policy_cut_orders_and_verified_peer_drain() {
    let fixture = Fixture::new("CutWithPeerDrain", &[A], true);
    let proof = fixture.proof();
    world_properties(&proof, &[A]);
    let cut = |stage, port| [A.port(stage, port), LOW.to_owned(), PEER.to_owned()];
    proof.witness(&cut(Stage::Issue, REFUSED), &["PublishCut", "A-issue.Withdrawn", "A-issue/OverBudget", "A-issue/RefuseOnCut"]);
    proof.witness(&cut(Stage::Certify, EXCESS), &["A-issue/Issue", "A.KernelWrite", "PublishCut", "A-certify/OverBudget", "A-certify/AccountExcess"]);
    proof.witness(&[A.port(Stage::Certify, APPLIED), A.local(WROTE), HIGH.to_owned()], &["A-issue/Issue", "A.KernelWrite", "A-certify/Certify"]);
    proof.witness(
        &[A.port(Stage::Certify, APPLIED), A.local(REFITTED)],
        &["PublishCut", "A-issue.PeerDrained", "A-issue/Issue", "A.KernelWrite", "A-certify/Certify"],
    );
    proof.witness(&[A.local(CRASHED), A.local(BUSY), A.local(CHARGE), FENCE.to_owned()], &["A-issue/Issue", "A.CommitIssue", "A.OwnerCrash"]);
}

#[test]
fn two_owners_cannot_spend_the_policy_fence_or_a_shared_slot_twice() {
    let fixture = Fixture::new("TwoDisjointClaims", &[A, B], false);
    let proof = fixture.proof();
    world_properties(&proof, &[A, B]);
    let (writing, other) = (A.port(Stage::Issue, WRITING), B.port(Stage::Issue, WRITING));
    proof.proven(Property::mutual_exclusion(vec![writing.clone(), other]));
    // Q is free while A writes, but B can neither decide nor certify without E.
    proof.forbidden(&[writing.clone(), B.port(Stage::Issue, CURRENT)]);
    proof.forbidden(&[writing.clone(), B.port(Stage::Certify, ISSUED)]);
    proof.witness(&[writing, WINDOW.to_owned(), B.local(POST)], &["A-issue/Issue", "A.CommitIssue"]);
    proof.witness(&[A.finishes(Stage::Certify, APPLIED), B.finishes(Stage::Certify, APPLIED), HIGH.to_owned()], &[]);

    let peer = Owner { slot: A.slot, ..B };
    let fixture = Fixture::new("TwoCompetingClaims", &[A, peer], true);
    let proof = fixture.proof();
    world_properties(&proof, &[A, peer]);
    proof.proven(Property::mutual_exclusion(vec![A.local(CHARGE), peer.local(CHARGE)]));
    proof.witness(
        &[A.local(CRASHED), peer.finishes(Stage::Issue, REFUSED), A.resource(SPENT), HIGH.to_owned()],
        &["B-issue.AlreadyCharged", "B-issue/RefuseOnCut"],
    );
    proof.witness(
        &[A.finishes(Stage::Issue, REFUSED), peer.port(Stage::Certify, APPLIED), peer.local(REFITTED)],
        &["PublishCut", "B-issue.PeerDrained", "B-issue/Issue", "B-certify/Certify"],
    );
}

/// What follows an issue that did not take effect, beside a competitor for the same slot.
#[test]
fn a_denied_write_returns_the_slot_and_a_cancelled_or_unclear_one_keeps_it() {
    let peer = Owner { slot: A.slot, ..B };
    let denied = Owner { readback: ORIGINAL, ..A };
    let fixture = Fixture::new("DeniedWrite", &[denied, peer], false);
    let proof = fixture.proof();
    world_properties(&proof, &[denied, peer]);
    let refused = A.finishes(Stage::Certify, REFUSED);
    proof.forbidden(&[refused.clone(), A.local(CHARGE)]);
    let returned = format!("{refused}.Commit");
    let ordered = ["A-issue/Issue", "A.KernelRefused", &returned, "B-issue/Issue", "B-certify/Certify"];
    proof.witness(&[refused, peer.finishes(Stage::Certify, APPLIED)], &ordered);

    for (label, owner) in [("CancelledChange", Owner { late: STOP, ..A }), ("UnclearReadback", Owner { readback: PARTIAL, ..A })] {
        let fixture = Fixture::new(label, &[owner, peer], false);
        let proof = fixture.proof();
        world_properties(&proof, &[owner, peer]);
        let held = owner.finishes(Stage::Certify, HELD);
        proof.forbidden(&[held.clone(), owner.resource(SPARE)]);
        proof.forbidden(&[held.clone(), owner.local(FREE)]);
        proof.forbidden(&[owner.finishes(Stage::Certify, APPLIED)]);
        proof.witness(&[held, owner.local(CHARGE), peer.finishes(Stage::Issue, REFUSED)], &["A-issue/Issue", "A.KernelWrite", "B-issue.AlreadyCharged"]);
    }
}

// Change exactly one leaf of the named production transition, after binding. The changed action
// is not run; the verifier inspects the changed structure, retaining every other original arc.
pub(in crate::schedule::protocol) fn rewrite_output(net: &PetriNet, transition: &str, remove: &str, replacement: &[&str]) -> PetriNet {
    let mut rewrites = 0;
    let mutant = net.map_transitions(|t| {
        if t.name() != transition {
            return t.clone();
        }
        let outputs = output_names(t.output_spec().expect("mutated transition has outputs"));
        let changed: Vec<_> = outputs
            .flat_map(|name| {
                let replaced = name == remove;
                rewrites += usize::from(replaced);
                if replaced { replacement.to_vec() } else { vec![name] }
            })
            .collect();
        assert!(t.resets().is_empty() && t.match_spec().is_none());
        Transition::builder(t.name())
            .inputs(t.input_specs().to_vec())
            .reads(t.reads().to_vec())
            .inhibitors(t.inhibitors().to_vec())
            .priority(t.priority())
            .timing(*t.timing())
            .action(t.action().clone())
            .output(and(changed.into_iter().map(|name| out_place(&place(name))).collect()))
            .build()
    });
    assert_eq!(rewrites, 1, "mutation must change one production arc");
    mutant
}

#[test]
fn both_budget_guards_and_the_fence_across_the_commit_are_necessary() {
    let fixture = Fixture::new("WithdrawnWithChargedPeer", &[A], false);
    let proof = fixture.proof();
    let bad_write = &[A.local(BAD_WRITE)];
    let overcap = &[A.port(Stage::Certify, APPLIED), LOW.to_owned(), PEER.to_owned()];
    proof.forbidden(bad_write);
    proof.forbidden(overcap);
    let relax = |stage| rewrite_output(&fixture.net, &A.step(stage, "OverBudget"), &A.port(stage, BLOCKED), &[&A.port(stage, ALLOWED)]);
    let mutant = relax(Stage::Issue);
    fixture.proof_of(&mutant).witness(bad_write, &["PublishCut", "A-issue/OverBudget", "A-issue/Issue", "A.KernelWriteUnderCut"]);
    let mutant = relax(Stage::Certify);
    fixture.proof_of(&mutant).witness(overcap, &["A-issue/Issue", "A.KernelWrite", "PublishCut", "A-certify/OverBudget", "A-certify/Certify"]);
    // Return E with Q at the commit, as a separately published reservation did.
    let mutant = rewrite_output(&fixture.net, "A.CommitIssue", WINDOW, &[WINDOW, FENCE]);
    fixture.proof_of(&mutant).witness(bad_write, &["A-issue/Issue", "A.CommitIssue", "PublishCut", "A.KernelWriteUnderCut"]);
}

fn escape_requires_output(label: Name, owner: Owner, stage: Stage, ordered: &[&str]) {
    let fixture = Fixture::new(label, &[owner], false);
    let proof = fixture.proof();
    world_properties(&proof, &[owner]);
    let lost = &[owner.local(LOST_ESCAPE)];
    let fence = owner.step(stage, "FenceOnCut");
    let mut trace = ordered.to_vec();
    trace.push(&fence);
    proof.forbidden(lost);
    proof.witness(&[owner.local(ESCAPED), owner.local(OBSERVED), owner.port(stage, FENCED), LOW.to_owned()], &trace);
    let mutant = rewrite_output(&fixture.net, &fence, &owner.local(ESCAPED), &[]);
    let commit = format!("{}.Commit", owner.finishes(stage, FENCED));
    trace.extend([commit.as_str(), "A.EscapeWasLost"]);
    let violation = fixture.proof_of(&mutant).witness(lost, &trace);
    let final_marking = violation.counterexample_trace.last().expect("escape violation marking");
    assert_eq!(final_marking.count(&owner.local(ESCAPED)), 0);
    assert_eq!(final_marking.count(&owner.local(OBSERVED)), 1);
    assert_eq!(final_marking.count(&owner.local(WROTE)), 0);
}

#[test]
fn escape_is_preserved_in_both_refusal_orderings() {
    escape_requires_output("EscapeOnIssueRefusal", Owner { observation: LOST, ..A }, Stage::Issue, &["PublishCut"]);
    escape_requires_output(
        "EscapeWhenActuatorRefuses",
        Owner { readback: LOST, ..A },
        Stage::Certify,
        &["A-issue/Issue", "A.KernelRefusedWithEscape", "PublishCut"],
    );
}
