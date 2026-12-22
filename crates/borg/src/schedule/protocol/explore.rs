//! Which width a submission's decision slot buys. A profile has one exploration permit, held by a
//! probe or by the reference run that refreshes the comparison. The slot itself is reserved outside.

use super::{Arc, Cell, LazyLock, Marks, Name, Rest, SubnetDef, definition, discard, io, route};
use crate::schedule::Demand;

#[cfg(test)]
mod proofs;

const SLOT: Name = "Slot";
const DUE: Name = "ReferenceKnown";
const SETTLE: Name = "UseWhatIsKnown";
const DECIDED: Name = "Decided";

const COLD: Name = "ReferenceMissing";
const WARM: Name = "ReferenceMeasured";
const REFRESH: Name = "RefreshSlot";
const PROBE: Name = "ProbeSlot";
const PLAIN: Name = "PlainSlot";
const PERMIT: Name = "ExplorationPermit";
const TAKEN: Name = "PermitTaken";
const OPEN: Name = "NeighborOpen";
const SHUT: Name = "NoNeighborOpen";
const GAIN: Name = "NeighborPays";
const LOSS: Name = "NoNeighborPays";
const HELD: Name = "PermitHeld";

const IN: Marks = &[COLD, WARM, REFRESH, PROBE, PLAIN, OPEN, SHUT, GAIN, LOSS, PERMIT, TAKEN];
const KEPT: Marks = &[DECIDED, PERMIT];
const GONE: Marks = &[DECIDED, TAKEN];
const HOLDS: Marks = &[DECIDED, HELD];
const OUT: &[Rest<Width>] = &[
    Rest("Reference", Width::Reference, KEPT),
    Rest("Reference", Width::Reference, GONE),
    Rest("HeldReference", Width::HeldReference, HOLDS),
    Rest("Neighbor", Width::Neighbor, HOLDS),
    Rest("Learned", Width::Learned, KEPT),
    Rest("Learned", Width::Learned, GONE),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::schedule) enum Width {
    Reference,
    HeldReference,
    Neighbor,
    Learned,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::schedule) enum Due {
    Refresh,
    Probe,
    Nothing,
}

#[derive(Clone, Copy, Debug)]
pub(in crate::schedule) struct Known {
    /// Enough comparable runs at the reference width, which also has room for its memory.
    pub reference: bool,
    pub due: Due,
    /// No other live job of this profile holds the permit.
    pub permit: bool,
    pub neighbor: bool,
    pub gain: bool,
}

/// The capacity the comparison belongs to and the slot's phase.
type Slot = (Demand, u8);

fn explore_def() -> SubnetDef {
    let to = |name, from, exit, take: &[Name], give| route::<Slot>(name, (from, exit), take, give);
    const NONE: Marks = &[];
    let mut arcs = vec![
        to("StayCold", SLOT, "Reference", &[COLD], &[DECIDED]),
        to("Compare", SLOT, DUE, &[WARM], NONE),
        to("RefreshReference", DUE, "HeldReference", &[REFRESH, PERMIT], HOLDS),
        to("RefreshBesideHolder", DUE, "Reference", &[REFRESH, TAKEN], GONE),
        to("TryNeighbor", DUE, "Neighbor", &[PROBE, PERMIT, OPEN], HOLDS),
        to("NothingToTry", DUE, SETTLE, &[PROBE, PERMIT, SHUT], &[PERMIT]),
        to("ProbeBesideHolder", DUE, "Reference", &[PROBE, TAKEN], GONE),
        to("PlainDecision", DUE, SETTLE, &[PLAIN], NONE),
        to("UseGain", SETTLE, "Learned", &[GAIN], &[DECIDED]),
        to("NoGain", SETTLE, "Reference", &[LOSS], &[DECIDED]),
    ];
    arcs.extend([REFRESH, PROBE, PLAIN, OPEN, SHUT, GAIN, LOSS].map(|fact| discard(fact, DECIDED)));
    definition::<Slot, _>("Explore", SLOT, IN, OUT, arcs)
}

static EXPLORE: LazyLock<Cell<Slot, Width>> = LazyLock::new(|| Cell::compile(&explore_def(), SLOT, IN, OUT));

pub(super) fn prepare() {
    LazyLock::force(&EXPLORE);
}

fn facts(known: Known) -> [Name; 5] {
    let one = |fact, yes, no| if fact { yes } else { no };
    let due = match known.due {
        Due::Refresh => REFRESH,
        Due::Probe => PROBE,
        Due::Nothing => PLAIN,
    };
    [one(known.reference, WARM, COLD), due, one(known.permit, PERMIT, TAKEN), one(known.neighbor, OPEN, SHUT), one(known.gain, GAIN, LOSS)]
}

pub(in crate::schedule) fn explore(total: Demand, phase: u8, known: Known) -> io::Result<Width> {
    EXPLORE.run(&Arc::new((total, phase)), &facts(known))
}
