//! One gated helper, one GO. Placement, budget and supervision are independent facts, all needed at
//! once. The answer keeps the policy fence borrowed until the byte is sent or dropped.

use super::{Arc, CLAIM, Cell, FENCE, LazyLock, Marks, Name, POOL, Rest, SubnetDef, definition, io, route};
use crate::evolution::Guard;
use crate::schedule::{CpuSet, Demand, LeafId, Process, Row};

#[cfg(test)]
mod proofs;

const GATED: Name = "Gated";
const PLACED: Name = "Placed";
const ADRIFT: Name = "NotPlaced";
const ROOM: Name = "Room";
const CUT: Name = "Withdrawn";
const WATCHED: Name = "Supervised";
const STOP: Name = "Stop";
const STEADY: Name = "PlacementHolds";
const COVERED: Name = "PlacementAndBudgetHold";
const ASTRAY: Name = "PlacementFailed";
const DENIED: Name = "PlacementOrBudgetFailed";
const GO: Name = "Go";
const WITHHELD: Name = "Withheld";
const SENDING: Name = "Sending";

const IN: Marks = &[POOL, FENCE, CLAIM, PLACED, ADRIFT, ROOM, CUT, WATCHED, STOP];
/// Withholding returns the fence. The claim always stays: only a proven drain gives it back.
const OUT: &[Rest<bool>] = &[Rest(GO, true, &[POOL, CLAIM, SENDING]), Rest(WITHHELD, false, &[POOL, CLAIM, FENCE])];

type Helper = (u64, Process, Process, Option<LeafId>, Demand, CpuSet);

/// Independent facts, read under E then Q immediately before the decision.
#[derive(Clone, Copy)]
pub(in crate::schedule) struct Ready {
    pub placed: bool,
    pub room: bool,
    pub supervised: bool,
}

/// Permission to open the gate once. Neither cloneable nor stored.
pub(in crate::schedule) struct Go<'e> {
    _fence: &'e Guard,
}

fn launch_def() -> SubnetDef {
    let hold: Marks = &[POOL, CLAIM, FENCE];
    let to = |name, from, exit, fact, give| route::<Helper>(name, (from, exit), &[POOL, CLAIM, FENCE, fact], give);
    let arcs = [
        to("CheckPlacement", GATED, STEADY, PLACED, hold),
        to("RejectPlacement", GATED, ASTRAY, ADRIFT, hold),
        to("CheckBudget", STEADY, COVERED, ROOM, hold),
        to("RejectBudget", STEADY, DENIED, CUT, hold),
        to("NoteBudget", ASTRAY, DENIED, ROOM, hold),
        to("NoteCut", ASTRAY, DENIED, CUT, hold),
        to("Start", COVERED, GO, WATCHED, &[POOL, CLAIM, SENDING]),
        to("InhibitOnStop", COVERED, WITHHELD, STOP, hold),
        to("Withhold", DENIED, WITHHELD, WATCHED, hold),
        to("WithholdOnStop", DENIED, WITHHELD, STOP, hold),
    ];
    definition::<Helper, _>("Launch", GATED, IN, OUT, arcs)
}

static LAUNCH: LazyLock<Cell<Helper, bool>> = LazyLock::new(|| Cell::compile(&launch_def(), GATED, IN, OUT));

pub(super) fn prepare() {
    LazyLock::force(&LAUNCH);
}

fn facts(ready: Ready) -> [Name; 6] {
    let one = |fact, yes, no| if fact { yes } else { no };
    [POOL, FENCE, CLAIM, one(ready.placed, PLACED, ADRIFT), one(ready.room, ROOM, CUT), one(ready.supervised, WATCHED, STOP)]
}

pub(in crate::schedule) fn launch<'e>(fence: &'e Guard, row: &Row, child: Process, ready: Ready) -> io::Result<Option<Go<'e>>> {
    let helper = Arc::new((row.ticket, row.owner, child, row.leaf.clone(), row.charged(), row.charged_ids()));
    Ok(LAUNCH.run(&helper, &facts(ready))?.then_some(Go { _fence: fence }))
}
