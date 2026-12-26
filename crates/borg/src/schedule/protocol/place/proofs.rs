//! One share, and everybody who could give it to two: an older Borg, a job, and a second one that may be in a
//! sandbox. The production cell judges every look at the queue. Around it: the lock, the file on the disk, the queue
//! in memory with its one row, the claims of the living owners, and one logout that takes the memory queue away at any
//! moment, also between a look and the write that follows.
//!
//! **Assumed, and where the code holds it:** all share one lock file (store.rs `lock`); a claim ends only with the
//! share or with the last process of the job (claims.rs, runner.rs `Watchdog`, tested there); a place counts as gone
//! only for somebody who would see it (place.rs `reach`), and is made again exactly where the pointer leads (`remake`), by
//! the user who owns the state folder; a copy of the state folder, with another lock file, begins a queue in a folder of its
//! own (`digest`), and under the same lock that is the move from a clear queue; a pointer replaces the queue on the disk in one step
//! (`replace_unsynced`); an older Borg fails on a pointer (tested with its decoder); a loss of the memory leaves the
//! disk as it is. Not modelled: numbers of CPUs (queue.rs), time, and a second loss, which finds the same states.
//!
//! **Time.** A look that changes nothing is left out, but for one per job, so every run ends, and at its end all jobs
//! have ended. Each step on the way is at most one tick of a living owner, or a pass of the watchdog.

use std::collections::{BTreeMap, BTreeSet};

use libpetri_core::petri_net::PetriNet;
use libpetri_core::transition::Transition;

use super::*;
use crate::schedule::protocol::change::proofs::world::{lint_boundaries, rewrite_output, step};
use crate::schedule::protocol::change::proofs::{Proof, Property, lint_arcs, lint_names};
use crate::schedule::protocol::tests::compare;

const LOCK: Name = "QueueLock";
const QUEUE: Name = "disk.queue";
const POINTER: Name = "disk.pointer";
const EMPTY: Name = "disk.empty";
const VACANT: Name = "memory.empty";
const NOTHING: Name = "memory.gone";
/// Written by a move that never came to its pointer.
const LEFTOVER: Name = "memory.leftover";
const LOGIN: Name = "LoggedIn";
const LOGOUT: Name = "LoggedOut";
const SECOND: Name = "SecondQueue";
const JOBS: [Name; 2] = ["J1", "J2"];

fn cell(name: &str) -> String {
    format!("place/{name}")
}

fn of(who: &str, what: &str) -> String {
    format!("{who}.{what}")
}

fn other(job: &str) -> Name {
    if job == JOBS[0] { JOBS[1] } else { JOBS[0] }
}

#[derive(Default)]
struct Steps(Vec<Transition>);

impl Steps {
    fn add(&mut self, name: String, take: &[&str], see: &[&str], give: &[&str]) {
        self.0.push(step(name, take, see, give));
    }

    /// What one look finds. `who` goes on as `next` with the cell's answer.
    fn look(&mut self, name: &str, (who, next): (&[&str], &str), see: &[&str], found: Found) {
        let facts: Vec<_> = facts(found).iter().map(|fact| cell(fact)).collect();
        let entry = cell(WHERE);
        let give: Vec<_> = facts.iter().map(String::as_str).chain([next, &entry]).collect();
        self.add(name.to_owned(), &[&[LOCK], who].concat(), see, &give);
    }

    /// A Borg that knows no pointer, no memory and no claims.
    fn older(&mut self) {
        self.add("old.Grant".into(), &[LOCK, "old.idle", EMPTY], &[QUEUE], &[LOCK, "disk.old", "old.uses"]);
        self.add("old.Refuse".into(), &[LOCK, "old.idle"], &[POINTER], &[LOCK, "old.refused"]);
        self.add("old.Release".into(), &[LOCK, "old.uses", "disk.old"], &[], &[LOCK, EMPTY, "old.done"]);
    }

    fn asks(&mut self, job: Name) {
        let (idle, spare, asks) = (of(job, "idle"), of(job, "look"), of(job, "asks"));
        let (sees, blind, free) = (of(job, "sees"), of(job, "blind"), of(other(job), "unclaimed"));
        let taken = of(other(job), "claimed");
        let (ready, idly) = (of(job, "sawFree"), of(job, "sawTaken"));
        let look = |s: &mut Self, name: &str, may: bool, see: &[&str], found| {
            let take: &[&str] = if may { &[&idle] } else { &[&idle, &spare] };
            s.look(&of(job, name), (take, &asks), see, found);
        };
        look(self, "LookAtFreeDisk", true, &[QUEUE, EMPTY, &free], Found::Clear);
        for row in ["old", other(job)] {
            look(self, &format!("LookAtDiskOf.{row}"), false, &[QUEUE, &of("disk", row)], Found::Kept);
        }
        look(self, "LookHidden", true, &[POINTER, &blind], Found::Hidden);
        look(self, "LookAtLoss", true, &[POINTER, &sees, NOTHING, &free], Found::Lost);
        look(self, "LookAtLossOfOther", false, &[POINTER, &sees, NOTHING, &taken], Found::Lost);
        // The decision goes by the rows as read. A logout can take them away before the write.
        for (name, may, row, claim, saw) in [
            ("LookAtFreeMemory", true, VACANT, &free, &ready),
            ("LookAtHole", false, VACANT, &taken, &idly),
            ("LookAtMemoryOfOther", false, &*of("memory", other(job)), &taken, &idly),
        ] {
            let facts: Vec<_> = facts(Found::Reached).iter().map(|fact| cell(fact)).collect();
            let entry = cell(WHERE);
            let give: Vec<_> = facts.iter().map(String::as_str).chain([asks.as_str(), &entry, saw]).collect();
            let take: &[&str] = if may { &[LOCK, &idle] } else { &[LOCK, &idle, &spare] };
            self.add(of(job, name), take, &[POINTER, &sees, row, claim], &give);
        }
    }

    fn answers(&mut self, job: Name) {
        let (idle, asks, uses) = (of(job, "idle"), of(job, "asks"), of(job, "uses"));
        let (sees, blind) = (of(job, "sees"), of(job, "blind"));
        let free = of(other(job), "unclaimed");
        let (open, claimed) = (of(job, "unclaimed"), of(job, "claimed"));
        let (disk, memory) = (of("disk", job), of("memory", job));
        let (new, on_disk, in_memory, restored, refused) = (cell("New"), cell("OnDisk"), cell("InMemory"), cell("Restored"), cell("Refused"));
        self.add(of(job, "WaitOnDisk"), &[&on_disk, &asks], &[], &[&idle, LOCK]);
        self.add(of(job, "Refuse"), &[&refused, &asks], &[], &[&of(job, "refused"), LOCK]);
        // A sandbox stays on the disk: its memory may be its own. Any other row here would be overwritten.
        for row in [EMPTY, "disk.old", &of("disk", other(job))] {
            for rest in [NOTHING, LEFTOVER] {
                self.add(format!("{job}.Move.{row}.{rest}"), &[&new, &asks, QUEUE, row, rest, &open], &[&sees], &[POINTER, &memory, &uses, &claimed, LOCK]);
            }
            self.add(format!("{job}.GrantOnDisk.{row}"), &[&new, &asks, row, &open], &[], &[&disk, &uses, &claimed, LOCK]);
        }
        self.add(of(job, "DieInMove"), &[&new, &asks, NOTHING], &[&sees], &[LEFTOVER, &of(job, "gone"), LOCK]);
        // Whoever goes on after a loss writes all it knows, to a new folder if it has to.
        for rest in [VACANT, NOTHING] {
            let take = [&in_memory, &asks, &of(job, "sawFree"), rest, &open];
            self.add(format!("{job}.GrantInMemory.{rest}"), &take, &[&free], &[&memory, &uses, &claimed, LOCK]);
        }
        self.add(of(job, "WaitInMemory"), &[&in_memory, &asks, &of(job, "sawTaken")], &[], &[&idle, LOCK]);
        self.add(of(job, "GrantRestored"), &[&restored, &asks, NOTHING, &open], &[&sees, &free], &[&memory, &uses, &claimed, LOCK]);
        self.add(of(job, "GrantRestoredOnDisk"), &[&restored, &asks, POINTER, &open], &[&sees, &free], &[QUEUE, &disk, &uses, &claimed, LOCK]);
        self.add(of(job, "WaitForMissing"), &[&restored, &asks, NOTHING, POINTER], &[&sees], &[VACANT, POINTER, &idle, LOCK]);
        // Only a wrong answer gets here: what a sandbox makes again is its own.
        self.add(of(job, "GrantHidden"), &[&restored, &asks, &open], &[&blind], &[SECOND, &uses, &claimed, LOCK]);
    }

    fn owns(&mut self, job: Name) {
        let (uses, claimed, open, ticks) = (of(job, "uses"), of(job, "claimed"), of(job, "unclaimed"), of(job, "ticks"));
        let (disk, memory, drained, orphan) = (of("disk", job), of("memory", job), of(job, "drained"), of(job, "orphan"));
        for state in [&uses, &drained] {
            for (rest, found) in [(NOTHING, Found::Lost), (VACANT, Found::Reached)] {
                self.look(&format!("{state}.TickAt.{rest}"), (&[state], &format!("{ticks}.{state}")), &[POINTER, rest], found);
            }
            let back = [memory.as_str(), state, LOCK];
            for (answer, rest) in [("Restored", NOTHING), ("InMemory", VACANT), ("InMemory", NOTHING)] {
                self.add(format!("{state}.Enter.{answer}.{rest}"), &[&cell(answer), &format!("{ticks}.{state}"), rest], &[], &back);
            }
        }
        self.add(of(job, "End"), &[&uses], &[], &[&drained]);
        for (row, rest) in [(&disk, EMPTY), (&memory, VACANT)] {
            self.add(format!("{job}.Release.{row}"), &[LOCK, &drained, row, &claimed], &[], &[LOCK, &of(job, "done"), rest, &open]);
            self.add(format!("{job}.Recover.{row}"), &[LOCK, row], &[&of(job, "gone")], &[LOCK, rest]);
        }
        // The watchdog has the claim too, and is one of the processes it kills.
        self.add(of(job, "OwnerDies"), &[&uses, &claimed], &[], &[&orphan, &claimed]);
        self.add(of(job, "Killed"), &[&orphan], &[], &[&of(job, "killed")]);
        self.add(of(job, "ClaimEnds"), &[&of(job, "killed"), &claimed], &[], &[&of(job, "gone"), &open]);
    }

    fn logout(&mut self) {
        for row in [VACANT, LEFTOVER, "memory.J1", "memory.J2"] {
            self.add(format!("Logout.{row}"), &[LOGIN, row], &[], &[LOGOUT, NOTHING]);
        }
    }
}

struct World(PetriNet);

impl World {
    fn new() -> Self {
        let mut steps = Steps::default();
        steps.older();
        for job in JOBS {
            steps.asks(job);
            steps.answers(job);
            steps.owns(job);
        }
        steps.logout();
        let def = place_def();
        let ports = def.iface().ports().map(|p| cell(&p.name)).collect::<BTreeSet<_>>();
        let net = PetriNet::builder("QueuePlace").compose_with(&def.instantiate_unit("place"), |_| {}).transitions(steps.0).build();
        lint_boundaries(&net, &BTreeMap::from([("place".to_owned(), ports)]));
        Self(net)
    }

    /// `second` says whether the second job sees the machine's memory.
    fn proof_of<'a>(net: &'a PetriNet, second: &str) -> Proof<'a> {
        let own = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        let mut seed = own(&[LOCK, QUEUE, EMPTY, NOTHING, LOGIN, "old.idle", "J1.sees"]);
        seed.push(of("J2", second));
        let mut sinks = own(&[LOCK, QUEUE, POINTER, EMPTY, VACANT, NOTHING, LEFTOVER, LOGIN, LOGOUT, "old.refused", "old.done"]);
        for job in JOBS {
            seed.extend(["idle", "look", "unclaimed"].map(|what| of(job, what)));
            sinks.extend(["look", "unclaimed", "sees", "blind", "refused", "done", "gone"].map(|what| of(job, what)));
        }
        Proof::new(net, seed, sinks)
    }
}

fn both(a: &str, b: &str) -> [String; 2] {
    [a.to_owned(), b.to_owned()]
}

const USERS: [&str; 5] = ["old.uses", "J1.uses", "J1.orphan", "J2.uses", "J2.orphan"];

#[test]
fn one_share_has_one_user_through_a_move_a_loss_and_a_death_and_every_run_ends() {
    let world = World::new();
    for second in ["sees", "blind"] {
        let proof = World::proof_of(&world.0, second);
        proof.proven(Property::deadlock_free());
        proof.one_safe();
        for (i, one) in USERS.iter().enumerate() {
            for two in &USERS[i + 1..] {
                proof.proven(Property::mutual_exclusion(both(one, two).to_vec()));
            }
        }
        proof.forbidden(&[SECOND.to_owned()]);
        for row in ["disk.old", "disk.J1", "disk.J2"] {
            proof.forbidden(&both(POINTER, row));
        }
        proof.witness(&both("old.done", "J1.uses"), &["old.Release", "place/BeginAnew"]);
        proof.witness(&both(LOGOUT, "memory.J1"), &["Logout.memory.J1", "place/MakeAgain", "J1.uses.Enter.Restored.memory.gone"]);
    }
    let proof = World::proof_of(&world.0, "sees");
    proof.witness(&both("J1.killed", LOGOUT), &["J1.OwnerDies", "Logout.memory.J1"]);
    proof.witness(&[LOGOUT, VACANT, "J1.uses"].map(str::to_owned), &["Logout.memory.J1", "J2.WaitForMissing"]);
    World::proof_of(&world.0, "blind").witness(&both("J1.uses", "J2.refused"), &["place/RefuseUnseen"]);
}

#[test]
fn each_guard_taken_away_gives_the_share_to_two_or_strands_a_job() {
    let world = World::new();
    let caught = |step: &str, remove: &str, give: &[&str], second: &str, marked: &[String], ordered: &[&str]| {
        let mutant = rewrite_output(&world.0, step, remove, give);
        World::proof_of(&mutant, second).witness(marked, ordered);
    };
    // A queue in use is moved.
    caught("place/StayOnDisk", &cell("OnDisk"), &[&cell("New")], "sees", &both("old.uses", "J1.uses"), &["place/StayOnDisk"]);
    // A sandbox makes a queue of its own.
    caught("place/RefuseUnseen", &cell("Refused"), &[&cell("Restored")], "blind", &[SECOND.to_owned()], &["place/RefuseUnseen"]);
    // A lost queue is an empty one.
    caught("J2.WaitForMissing", "J2.idle", &["J2.uses"], "sees", &both("J1.uses", "J2.uses"), &["Logout.memory.J1", "place/MakeAgain"]);
    // The place is there again, without everybody.
    caught("J2.WaitInMemory", "J2.idle", &["J2.uses"], "sees", &both("J1.uses", "J2.uses"), &["place/FollowPointer"]);
    // The claim ends with the owner and not with its job.
    let mutant = rewrite_output(&world.0, "J1.OwnerDies", "J1.claimed", &["J1.unclaimed"]);
    World::proof_of(&mutant, "sees").witness(&both("J1.orphan", "J2.uses"), &["J1.OwnerDies", "Logout.memory.J1", "J2.GrantRestored"]);
    // A queue without everybody goes to the disk, where an older Borg takes it for a whole one.
    let mutant = rewrite_output(&world.0, "J2.WaitForMissing", POINTER, &[QUEUE]);
    let mutant = rewrite_output(&mutant, "J2.WaitForMissing", VACANT, &[EMPTY, NOTHING]);
    World::proof_of(&mutant, "sees").witness(&both("J1.uses", "old.uses"), &["J2.WaitForMissing", "old.Grant"]);
    // An older Borg takes a pointer for no queue.
    caught("old.Refuse", "old.refused", &["old.uses"], "sees", &both("J1.uses", "old.uses"), &["old.Refuse"]);
    // The place is made again where the pointer does not lead.
    caught("J2.GrantRestored", "memory.J2", &[SECOND, NOTHING], "sees", &both(SECOND, POINTER), &["place/MakeAgain", "J2.GrantRestored"]);
    // An owner does not come back.
    let mutant =
        world.0.map_transitions(|t| if t.name().contains(".Enter.") { step(t.name().to_owned(), &[NOTHING, VACANT], &[], &[LOCK]) } else { t.clone() });
    World::proof_of(&mutant, "sees").refuted(Property::deadlock_free());
}

#[test]
fn every_finding_has_one_answer_on_both_executors() {
    lint_names(PLACE.owned.net(), false);
    lint_arcs(PLACE.owned.net());
    for (found, expected) in [
        (Found::Kept, Residence::OnDisk),
        (Found::Clear, Residence::New),
        (Found::Reached, Residence::InMemory),
        (Found::Lost, Residence::Restored),
        (Found::Hidden, Residence::Refused),
    ] {
        assert_eq!(compare(&PLACE, &Arc::new(()), facts(found)), expected);
    }
    assert!(PLACE.run(&Arc::new(()), &[REACHED]).is_err(), "a place alone, without a pointer to it, is no queue");
}
