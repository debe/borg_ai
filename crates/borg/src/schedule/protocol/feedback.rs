//! What one completion may teach. The owner's last counters only count together with the locked
//! release, which also carries what a peer saw. Memory and CPU evidence qualify separately.

use super::{Arc, Cell, LazyLock, Marks, Name, Rest, SubnetDef, definition, io, route};

#[cfg(test)]
mod proofs;

const DONE: Name = "Completion";
const INSIDE: Name = "TreeKnown";
const OUTSIDE: Name = "TreeInDoubt";
const JOINED: Name = "PeakIsWhole";
const PARTIAL: Name = "PeakIsPartial";

const WHOLE: Name = "StayedInTree";
const GAP: Name = "TreeUnconfirmed";
const SETTLED: Name = "ReleasedClean";
const DOUBT: Name = "ReleaseInDoubt";
const COUNTED: Name = "TreeCounted";
const UNCOUNTED: Name = "TreeUncounted";
const STABLE: Name = "WidthComparable";
const UNSTABLE: Name = "WidthIncomparable";

const IN: Marks = &[WHOLE, GAP, SETTLED, DOUBT, COUNTED, UNCOUNTED, STABLE, UNSTABLE];
const OUT: &[Rest<Lesson>] = &[
    Rest("MemoryAndWidth", Lesson { memory: true, width: true }, &[]),
    Rest("MemoryOnly", Lesson { memory: true, width: false }, &[]),
    Rest("WidthOnly", Lesson { memory: false, width: true }, &[]),
    Rest("UpwardOnly", Lesson { memory: false, width: false }, &[]),
];

/// Without `memory` a peak may only raise the floor. Without `width` the timing is not compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::schedule) struct Lesson {
    pub memory: bool,
    pub width: bool,
}

#[derive(Clone, Copy, Debug)]
pub(in crate::schedule) struct Ended {
    /// No check saw a worker outside the job's own tree, with no change left unresolved.
    pub whole: bool,
    /// The locked release found the row undisputed and both populations gone.
    pub settled: bool,
    pub counted: bool,
    pub stable: bool,
}

fn feedback_def() -> SubnetDef {
    let to = |name, from, exit, fact| route::<u64>(name, (from, exit), &[fact], &[]);
    let arcs = [
        to("TrustTree", DONE, INSIDE, WHOLE),
        to("DoubtTree", DONE, OUTSIDE, GAP),
        to("JoinRelease", INSIDE, "Joined", SETTLED),
        to("DoubtRelease", INSIDE, "Disputed", DOUBT),
        to("DoubtRemains", OUTSIDE, "Disputed", SETTLED),
        to("DoubtTwice", OUTSIDE, "Disputed", DOUBT),
        to("CountTree", "Joined", JOINED, COUNTED),
        to("MissCounters", "Joined", PARTIAL, UNCOUNTED),
        to("LearnBoth", JOINED, "MemoryAndWidth", STABLE),
        to("LearnMemory", JOINED, "MemoryOnly", UNSTABLE),
        to("LearnWidth", PARTIAL, "WidthOnly", STABLE),
        to("LearnNeither", PARTIAL, "UpwardOnly", UNSTABLE),
        to("IgnoreCount", "Disputed", "Limited", COUNTED),
        to("IgnoreNoCount", "Disputed", "Limited", UNCOUNTED),
        to("IgnoreWidth", "Limited", "UpwardOnly", STABLE),
        to("IgnoreNoWidth", "Limited", "UpwardOnly", UNSTABLE),
    ];
    definition::<u64, _>("Feedback", DONE, IN, OUT, arcs)
}

static FEEDBACK: LazyLock<Cell<u64, Lesson>> = LazyLock::new(|| Cell::compile(&feedback_def(), DONE, IN, OUT));

fn facts(ended: Ended) -> [Name; 4] {
    let one = |fact, yes, no| if fact { yes } else { no };
    [one(ended.whole, WHOLE, GAP), one(ended.settled, SETTLED, DOUBT), one(ended.counted, COUNTED, UNCOUNTED), one(ended.stable, STABLE, UNSTABLE)]
}

/// Runs once per job, after its release and outside every lock.
pub(in crate::schedule) fn feedback(ticket: u64, ended: Ended) -> io::Result<Lesson> {
    FEEDBACK.run(&Arc::new(ticket), &facts(ended))
}
