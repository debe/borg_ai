//! One share of CPUs, held by an owner that sleeps and wakes. The head of the line needs it whole, and a borrower stands
//! behind the head. Three production cells decide for the borrower: whether it may start, its turn in the line, and its
//! promotion. The steps around them model the host.
//!
//! Two nets, so that each stays small. `loan()` is the way of one borrower from its wait to its end. `line()` begins with
//! it running, and adds what may hold up those behind it: later jobs, for which some other CPUs are free that are too few
//! for the borrower, and a machine that gets too small for it. The admission cell decides whether a later job passes, as
//! it does for every waiter.
//!
//! **Assumed and checked elsewhere.** Every decision and its publication lie under one lock (admit.rs `Promote`,
//! job.rs `borrow`). A group with `cpu.idle` takes nothing from an owner that is awake and below the same service manager
//! (the kernel; tests/schedule_cli/lend.rs checks the value). From any other owner it keeps away (lend.rs `open`). The end
//! of borg ends the scope (leaf/linux/scope.rs), so a crash and the end of the job are one step. A later job also passes
//! the head and the borrower while that still waits: both are plain waiters then (admission/proofs.rs). That a share is too
//! large for the machine is arithmetic (admit.rs `promote`, with a test of its own).

use std::collections::{BTreeMap, BTreeSet};

use libpetri_core::arc::inhibitor;
use libpetri_core::petri_net::PetriNet;

use super::*;
use crate::schedule::protocol::admission;
use crate::schedule::protocol::change::proofs::world::{lint_boundaries, place, rewrite_output, step};
use crate::schedule::protocol::change::proofs::{Proof, Property, lint_arcs, lint_names};
use crate::schedule::protocol::tests::compare;

const LOCK: Name = "QueueLock";
const SHARE: Name = "ShareFree";
const HEAD_MEMORY: Name = "MemoryForHead";
const EXTRA: Name = "MemoryBeside";
const NARROW: Name = "NoMemoryBeside";
const HIGH: Name = "pressure.high";
const LOW: Name = "pressure.low";
const OTHER_NEW: Name = "other.new";
const OTHER_SEEN: Name = "other.seen";

const OWNER_NEW: Name = "owner.new";
const ASLEEP: Name = "owner.asleep";
const AWAKE: Name = "owner.awake";
const OWNER_GONE: Name = "owner.gone";
const HEAD_WAITS: Name = "head.waits";
const HEAD_RUNS: Name = "head.runs";
const HEAD_DONE: Name = "head.done";
/// Each comes when the one before it has ended.
const LATER: [Name; 3] = ["later.1", "later.2", "later.3"];
/// A later job started although the borrower could have had its share.
const JUMPED: Name = "later.jumped";
const SHRUNK: Name = "ShareLargerThanMachine";
const PASSES: [Name; 3] = [admission::BOTH, admission::LAST, admission::SPENT];

const WAITS: Name = "job.waits";
const WEIGHS: Name = "job.weighs";
const NEW: Name = "job.new";
const BORROWS: Name = "job.borrows";
const TURN: Name = "job.turn";
const HOLDS_SHARE: Name = "job.holds";
const LEFT_LINE: Name = "job.stays";
const ENDED: Name = "job.ended";
const IDLE_CLASS: Name = "job.idleClass";
const NORMAL_CLASS: Name = "job.normalClass";
const HAS_EXTRA: Name = "job.memoryBeside";
const HAS_HEADS: Name = "job.memoryOfHead";

fn lending(name: &str) -> String {
    format!("lend/{name}")
}

fn promotion(name: &str) -> String {
    format!("promote/{name}")
}

fn turn(name: &str) -> String {
    format!("turn/{name}")
}

#[derive(Default)]
struct Steps(Vec<Transition>);

impl Steps {
    fn add(&mut self, name: &str, take: &[&str], see: &[&str], give: &[&str]) {
        self.0.push(step(name.to_owned(), take, see, give));
    }

    /// The pressure, the memory and the borrower before this one change by themselves.
    fn others(&mut self) {
        self.add("OwnerPauses", &[OWNER_NEW], &[], &[ASLEEP]);
        self.add("PressureFalls", &[HIGH], &[], &[LOW]);
        self.add("MemoryGetsFree", &[LOCK, NARROW], &[], &[LOCK, EXTRA]);
        self.add("OtherIsSeen", &[OTHER_NEW], &[], &[OTHER_SEEN]);
        self.head_and_owner();
    }

    /// The scan of each later job finds the borrower blocked, or ready to take its share. One that has to stop looks again
    /// only when that can have changed, or a stop for ever would look like a poll.
    fn later(&mut self) {
        let at = |job: &str, state: &str| format!("{job}.{state}");
        let scan = [turn(admission::TURN), turn(admission::BLOCKED), turn(admission::FOREIGN)];
        for (i, job) in LATER.into_iter().enumerate() {
            let [waits, past, behind, stops, runs, ended] = ["waits", "past", "behind", "stops", "runs", "ended"].map(|state| at(job, state));
            // Whoever has the share, or nobody because the machine is too small.
            for taken in [ASLEEP, AWAKE, HEAD_RUNS, SHRUNK] {
                self.add(&format!("{job}.FindsItBlocked.{taken}"), &[LOCK, &waits], &[BORROWS, taken], &[&scan[0], &scan[1], &past]);
            }
            self.add(&format!("{job}.FindsItReady"), &[LOCK, &waits], &[BORROWS, SHARE], &[&scan[0], &scan[2], &behind]);
            self.add(&format!("{job}.Passes"), &[&turn(admission::SKIPPED), &past], &[], &[LOCK, &runs]);
            self.add(&format!("{job}.Jumps"), &[&turn(admission::SKIPPED), &behind], &[], &[LOCK, &runs, JUMPED]);
            for scanned in [&past, &behind] {
                self.add(&format!("{scanned}.Stops"), &[&turn(admission::STOPPED), scanned], &[], &[LOCK, &stops]);
            }
            for gone in [LEFT_LINE, ENDED, HOLDS_SHARE] {
                self.add(&format!("{job}.Starts.{gone}"), &[LOCK, &waits], &[gone], &[LOCK, &runs]);
                self.add(&format!("{job}.LooksAgain.{gone}"), &[&stops], &[gone], &[&waits]);
            }
            self.add(&format!("{job}.LooksAgain.{HEAD_RUNS}"), &[&stops], &[HEAD_RUNS], &[&waits]);
            let next = LATER.get(i + 1).map_or(ended, |next| at(next, "waits"));
            self.add(&format!("{job}.Ends"), &[LOCK, &runs], &[], &[LOCK, &next]);
        }
    }

    /// The user lowers the limit for jobs.
    fn shrink(&mut self) {
        self.add("MachineShrinks", &[LOCK, SHARE], &[BORROWS, HEAD_DONE], &[LOCK, SHRUNK]);
        self.add("NeverFits", &[LOCK, BORROWS], &[SHRUNK], &[LOCK, LEFT_LINE]);
    }

    fn head_and_owner(&mut self) {
        self.add("OwnerWakes", &[ASLEEP], &[], &[AWAKE]);
        self.add("OwnerSleeps", &[AWAKE], &[], &[ASLEEP]);
        self.add("OwnerEnds", &[LOCK, ASLEEP], &[], &[LOCK, OWNER_GONE, SHARE]);
        self.add("HeadStarts", &[LOCK, SHARE, HEAD_MEMORY, HEAD_WAITS], &[], &[LOCK, HEAD_RUNS]);
        self.add("HeadEnds", &[LOCK, HEAD_RUNS], &[], &[LOCK, SHARE, HEAD_MEMORY, HEAD_DONE]);
    }

    /// One look at the machine, and what it leads to.
    fn borrow(&mut self) {
        let facts = [
            (EXTRA, MEMORY, "memory"),
            (NARROW, NO_MEMORY, "memory"),
            (ASLEEP, IDLE, "cpus"),
            (AWAKE, IN_USE, "cpus"),
            (OWNER_NEW, IN_USE, "cpus"),
            (OWNER_GONE, IN_USE, "cpus"),
            (LOW, CALM, "pressure"),
            (HIGH, PRESSED, "pressure"),
            (OTHER_SEEN, SEEN, "last"),
            (OTHER_NEW, RECENT, "last"),
        ];
        let stages = ["memory", "cpus", "pressure", "last"].map(|stage| format!("job.reads.{stage}"));
        self.add("Weigh", &[LOCK, WAITS], &[], &[WEIGHS, &stages[0]]);
        for (truth, fact, stage) in facts {
            let at = stages.iter().position(|name| name.ends_with(stage)).unwrap();
            let next = stages.get(at + 1).cloned().unwrap_or_else(|| lending(SHORT));
            self.add(&format!("See.{truth}"), &[&stages[at]], &[truth], &[&lending(fact), &next]);
        }
        let lent = [lending(LENT), lending(LOAN)];
        self.add("StartBeside", &[&lent[0], &lent[1], WEIGHS, EXTRA], &[], &[LOCK, NEW, IDLE_CLASS, HAS_EXTRA]);
        self.add("StartOnMemoryOfHead", &[&lent[0], &lent[1], WEIGHS, HEAD_MEMORY], &[NARROW], &[LOCK, NEW, IDLE_CLASS, HAS_HEADS]);
        let wait = step("WaitOn".to_owned(), &[&lending(NOT_LENT), WEIGHS], &[], &[LOCK, WAITS]);
        // The cell has come to rest before the host reads what it decided.
        let left = LEND_IN.iter().filter(|&&fact| fact != POOL).map(|fact| inhibitor(&place(&lending(fact)))).collect();
        self.0.push(
            Transition::builder(wait.name())
                .inputs(wait.input_specs().to_vec())
                .inhibitors(left)
                .action(wait.action().clone())
                .output(wait.output_spec().unwrap().clone())
                .build(),
        );
        self.add("EffectIsSeen", &[NEW], &[], &[BORROWS]);
        self.add("StartOnOwnShare", &[LOCK, SHARE, WAITS, EXTRA], &[HEAD_DONE], &[LOCK, HOLDS_SHARE, NORMAL_CLASS, HAS_EXTRA]);
        self.add("End.job.new", &[LOCK, NEW, IDLE_CLASS, HAS_EXTRA], &[], &[LOCK, EXTRA, ENDED]);
    }

    /// Its turn comes only behind the head, and takes the share before the kernel is asked. The passes it has left lie
    /// between two scans where the admission cell finds them.
    fn promote(&mut self) {
        for passes in PASSES {
            let (left, before) = (turn(passes), format!("before.{passes}"));
            let (entry, fits) = (turn(admission::TURN), turn(admission::FITS));
            self.add(&format!("Offer.{passes}"), &[LOCK, SHARE, BORROWS, &left], &[HEAD_DONE], &[&entry, &left, &fits, TURN, &before]);
            let kept = [promotion(PROMOTED), CLAIM.to_owned()];
            let take = [&kept[0], &kept[1], TURN, NORMAL_CLASS, &before];
            self.add(&format!("PublishFails.{passes}"), &take, &[], &[LOCK, POOL, SHARE, BORROWS, IDLE_CLASS, &left]);
        }
        let granted = turn(admission::GRANTED);
        self.add("KernelTakes", &[&granted, IDLE_CLASS], &[], &[&promotion(OFFERED), &promotion(HOLDS), NORMAL_CLASS]);
        self.add("KernelRefuses", &[&granted], &[IDLE_CLASS], &[&promotion(OFFERED), &promotion(FAILED)]);
        let kept = [promotion(PROMOTED), CLAIM.to_owned()];
        self.add("Publish", &[&kept[0], &kept[1], TURN], &[], &[LOCK, POOL, HOLDS_SHARE]);
        self.add("LeaveLine", &[&promotion(STAYS), TURN], &[], &[LOCK, SHARE, LEFT_LINE]);
    }

    /// Without this the borrower runs for ever.
    fn end(&mut self) {
        let kept = [promotion(PROMOTED), CLAIM.to_owned()];
        self.add("CrashBeforePublish", &[&kept[0], &kept[1], TURN, NORMAL_CLASS, HAS_EXTRA], &[], &[LOCK, POOL, SHARE, EXTRA, ENDED]);
        self.add("End.job.borrows", &[LOCK, BORROWS, IDLE_CLASS, HAS_EXTRA], &[], &[LOCK, EXTRA, ENDED]);
        self.add("End.job.stays", &[LOCK, LEFT_LINE, IDLE_CLASS, HAS_EXTRA], &[], &[LOCK, EXTRA, LEFT_LINE, "job.gone"]);
        self.add("End.job.holds", &[LOCK, HOLDS_SHARE, NORMAL_CLASS, HAS_EXTRA], &[], &[LOCK, SHARE, EXTRA, ENDED]);
    }
}

fn world(name: &str, steps: Steps, cells: &[(&str, SubnetDef)]) -> PetriNet {
    let mut builder = PetriNet::builder(name);
    let mut ports = BTreeMap::new();
    for (prefix, def) in cells {
        let shared = [POOL, CLAIM].into_iter().filter(|port| def.iface().ports().any(|p| *p.name == **port)).collect::<Vec<_>>();
        let bound = |name: &str| if shared.contains(&name) { name.to_owned() } else { format!("{prefix}/{name}") };
        ports.insert((*prefix).to_owned(), def.iface().ports().map(|p| bound(&p.name)).collect::<BTreeSet<_>>());
        builder = builder.compose_with(&def.instantiate_unit(*prefix), |bind| {
            for port in &shared {
                bind.bind_port(*port, &place(port));
            }
        });
    }
    let net = builder.transitions(steps.0).build();
    lint_boundaries(&net, &ports);
    net
}

fn loan() -> PetriNet {
    let mut steps = Steps::default();
    steps.others();
    steps.borrow();
    steps.promote();
    steps.end();
    world("Loan", steps, &[("lend", lend_def()), ("turn", admission::definition_of()), ("promote", promote_def())])
}

/// `ends`: whether the borrower ever does.
fn line(ends: bool) -> PetriNet {
    let mut steps = Steps::default();
    steps.head_and_owner();
    steps.later();
    steps.shrink();
    steps.promote();
    if ends {
        steps.end();
    }
    world("Line", steps, &[("turn", admission::definition_of()), ("promote", promote_def())])
}

/// Where nothing more has to happen, whatever came before.
fn rest() -> Vec<String> {
    let passes = PASSES.into_iter().flat_map(|passes| [turn(passes), format!("before.{passes}")]);
    marked(&[POOL, LOCK, SHARE, HEAD_MEMORY, OWNER_GONE, HEAD_DONE, LEFT_LINE]).into_iter().chain(passes).collect()
}

fn proof_of(net: &PetriNet) -> Proof<'_> {
    let seed = marked(&[POOL, LOCK, HEAD_MEMORY, NARROW, HIGH, OTHER_NEW, OWNER_NEW, HEAD_WAITS, WAITS]);
    let sinks = [rest(), marked(&[EXTRA, LOW, OTHER_SEEN, ENDED, "job.gone"])].concat();
    Proof::new(net, seed.into_iter().chain([turn(admission::BOTH)]), sinks)
}

fn proof_of_line(net: &PetriNet, ends: bool) -> Proof<'_> {
    // One that never ends may stay with a share or without, but not in the line. Nobody asks for its memory.
    let (more, last): (&[Name], &[Name]) = if ends { (&[HAS_EXTRA], &[EXTRA, ENDED, "job.gone"]) } else { (&[], &[HOLDS_SHARE, NORMAL_CLASS, IDLE_CLASS]) };
    let seed = [marked(&[POOL, LOCK, HEAD_MEMORY, ASLEEP, HEAD_WAITS, BORROWS, IDLE_CLASS, "later.1.waits"]), marked(more)].concat();
    let sinks = [rest(), marked(&[SHRUNK, "later.3.ended"]), marked(last)].concat();
    Proof::new(net, seed.into_iter().chain([turn(admission::BOTH)]), sinks)
}

fn marked(places: &[Name]) -> Vec<String> {
    places.iter().map(|&p| p.to_owned()).collect()
}

/// What must never hold, and why.
const NEVER: [&[Name]; 8] = [
    // The head finds the share and its memory whatever the borrower does.
    &[HEAD_WAITS, HAS_HEADS],
    // It starts only on what was seen idle, without pressure, and after the effect of the last one was seen.
    &[NEW, OWNER_NEW],
    &[NEW, HIGH],
    &[NEW, OTHER_NEW],
    // Between two transactions it is behind everybody without a share, and an equal with one.
    &[LOCK, NORMAL_CLASS, SHARE],
    &[LOCK, HOLDS_SHARE, IDLE_CLASS],
    // While somebody else has the share, it is behind him.
    &[AWAKE, NORMAL_CLASS],
    &[HEAD_RUNS, NORMAL_CLASS],
];

#[test]
fn a_borrower_never_holds_a_share_it_was_not_granted_and_everybody_ends() {
    let net = loan();
    let proof = proof_of(&net);
    proof.proven(Property::deadlock_free());
    proof.one_safe();
    for never in NEVER {
        proof.forbidden(&marked(never));
    }
    let holders = [SHARE, ASLEEP, AWAKE, OWNER_NEW, HEAD_RUNS, HOLDS_SHARE];
    for (i, one) in holders.iter().enumerate() {
        for other in &holders[i + 1..] {
            proof.proven(Property::mutual_exclusion(marked(&[one, other])));
        }
    }
    // Every way of a borrower can happen: beside an owner that wakes, promoted, and refused by the kernel.
    proof.witness(&marked(&[BORROWS, AWAKE, HEAD_WAITS]), &["See.owner.asleep", "OwnerWakes", "StartBeside"]);
    proof.witness(&marked(&[BORROWS, HEAD_RUNS]), &["StartBeside", "OwnerEnds", "HeadStarts"]);
    proof.witness(&[promotion(PROMOTED), NORMAL_CLASS.to_owned()], &["StartBeside", "HeadEnds", "Offer.BothPasses", "KernelTakes", "promote/KeepShare"]);
    proof.witness(&marked(&[LEFT_LINE, IDLE_CLASS]), &["KernelRefuses", "LeaveLine"]);
}

/// Whether it runs for ever or not, at most two later jobs start before it, none of them while it could have its share,
/// and all later jobs end.
#[test]
fn at_most_two_later_jobs_pass_a_borrower_and_it_holds_up_none_for_ever() {
    for ends in [true, false] {
        let net = line(ends);
        let proof = proof_of_line(&net, ends);
        proof.proven(Property::deadlock_free());
        proof.one_safe();
        proof.forbidden(&marked(&[JUMPED]));
        proof.forbidden(&marked(&["later.3.runs", BORROWS]));
        proof.witness(&marked(&["later.2.runs", BORROWS]), &["later.1.Passes", "later.2.Passes"]);
        // Passed as often as it can be, it still gets its share, or lets everybody through.
        let spent = [format!("before.{}", admission::SPENT), HOLDS_SHARE.to_owned()];
        proof.witness(&spent, &["later.2.Passes", "turn/GrantPassedTwice", "Publish"]);
        let spent = [&marked(&["later.3.runs", LEFT_LINE, SHRUNK])[..], &[turn(admission::SPENT)]].concat();
        proof.witness(&spent, &["later.2.Passes", "NeverFits", "later.3.Starts.job.stays"]);
    }
}

#[test]
fn a_borrower_that_stays_in_line_without_a_share_to_come_blocks_the_later_ones() {
    let net = line(false);
    let steps = net.transitions().iter().filter(|t| t.name() != "NeverFits").cloned().collect::<Vec<_>>();
    let mutant = PetriNet::builder("Line").transitions(steps).build();
    proof_of_line(&mutant, false).refuted(Property::deadlock_free());
    // Without the passes, or past one that could have its share.
    let skipped = turn(admission::SKIPPED);
    let mutant = rewrite_output(&net, "turn/DrainForWaiter", &turn(admission::STOPPED), &[&skipped]);
    proof_of_line(&mutant, false).witness(&marked(&["later.3.runs", BORROWS]), &["turn/DrainForWaiter", "later.3.Passes"]);
    let mutant = rewrite_output(&net, "turn/LeaveUnpassed", &turn(admission::STOPPED), &[&skipped]);
    proof_of_line(&mutant, false).witness(&marked(&[JUMPED]), &["turn/LeaveUnpassed", "later.1.Jumps"]);
}

#[test]
fn without_any_one_guard_the_promise_breaks() {
    let net = loan();
    let lent = [lending(LENT), lending(LOAN)];
    let lent = [lent[0].as_str(), lent[1].as_str()];
    for (guard, never) in ["KeepMemory", "KeepCpus", "AwaitCalm", "AwaitEffect"].into_iter().zip(NEVER) {
        let guard = lending(guard);
        let mutant = rewrite_output(&net, &guard, &lending(NOT_LENT), &lent);
        proof_of(&mutant).witness(&marked(never), &[&guard]);
    }
    // A borrower the kernel took goes on without the share, or one it refused goes on with it.
    let mutant = rewrite_output(&net, "promote/KeepShare", &promotion(PROMOTED), &[&promotion(STAYS)]);
    proof_of(&mutant).witness(&marked(NEVER[4]), &["KernelTakes", "LeaveLine"]);
    let mutant = rewrite_output(&net, "promote/ReturnShare", &promotion(STAYS), &[&promotion(PROMOTED), CLAIM]);
    proof_of(&mutant).witness(&marked(NEVER[5]), &["KernelRefuses", "Publish"]);
    // The kernel keeps what could not be published.
    let mutant = rewrite_output(&net, "PublishFails.BothPasses", IDLE_CLASS, &[NORMAL_CLASS]);
    proof_of(&mutant).witness(&marked(NEVER[4]), &["PublishFails.BothPasses"]);
}

#[test]
fn only_four_good_facts_lend_and_only_the_kernel_promotes() {
    for cell in [&*LEND, &*PROMOTE] {
        lint_names(cell.owned.net(), false);
        lint_arcs(cell.owned.net());
    }
    let job = Arc::new(7);
    for bits in 0..16_u8 {
        let on = |bit: u8| bits & (1 << bit) != 0;
        let idle = Idle { memory: on(0), cpus: on(1), calm: on(2), seen: on(3) };
        assert_eq!(compare(&LEND, &job, &facts(idle)), bits == 15, "{idle:?}");
    }
    for (fact, kept) in [(HOLDS, true), (FAILED, false)] {
        assert_eq!(compare(&PROMOTE, &job, &[CLAIM, fact]), kept);
        assert!(PROMOTE.run(&job, &[fact]).is_err(), "no promotion without a grant");
    }
}
