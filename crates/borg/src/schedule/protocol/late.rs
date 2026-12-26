//! Whether records that are on their way into a replaced file are in it (schedule/late.rs). Both who writes and who
//! reads ask this, after a writer died as well as beside a living one, so both must get the same answer.

use super::{Arc, Cell, LazyLock, Marks, Name, Rest, SubnetDef, definition, io, route};

#[cfg(test)]
mod proofs;

const NAMED: Name = "Named";
const READY: Name = "DraftReady";
const MOVED: Name = "DraftMoved";

const IN: Marks = &[READY, MOVED];
const OUT: &[Rest<bool>] = &[Rest("StillWait", false, &[]), Rest("Arrived", true, &[])];

fn late_def() -> SubnetDef {
    let to = |name, exit, take: &[Name]| route::<()>(name, (NAMED, exit), take, &[]);
    definition::<(), _>("Late", NAMED, IN, OUT, [to("KeepRecords", "StillWait", &[READY]), to("DropRecords", "Arrived", &[MOVED])])
}

static LATE: LazyLock<Cell<(), bool>> = LazyLock::new(|| Cell::compile(&late_def(), NAMED, IN, OUT));

fn fact(ready: bool) -> Name {
    if ready { READY } else { MOVED }
}

/// Whether the records that an intent names are in the file. `ready` says that the draft with them is still beside it.
pub(in crate::schedule) fn arrived(ready: bool) -> io::Result<bool> {
    LATE.run(&Arc::new(()), &[fact(ready)])
}
