//! Neither the leader's exit nor the owner's implies worker loss. Whoever retires a claim, its owner
//! or a later process, must account for both populations.

use super::{Arc, Cell, LazyLock, Marks, POOL, Rest, SubnetDef, definition, io, route};
use crate::schedule::{CpuSet, Demand, Process, Row};

type Holding = (u64, Process, Option<Process>, Demand, CpuSet);
pub(super) const GROUP: &str = "GroupHeld";
pub(super) const TREE: &str = "TreeHeld";
pub(super) const EMPTY_GROUP: &str = "GroupDrained";
pub(super) const EMPTY_TREE: &str = "TreeDrained";
pub(super) const ENTRY: &str = "Retiring";
pub(super) const RETAIN: &str = "RetainClaim";
pub(super) const RELEASE: &str = "ReturnClaim";
const IN: Marks = &[POOL, GROUP, EMPTY_GROUP, TREE, EMPTY_TREE];
const OUT: &[Rest<bool>] = &[Rest(RETAIN, false, &[POOL]), Rest(RELEASE, true, &[POOL])];

pub(super) fn recovery() -> SubnetDef {
    definition::<Holding, _>(
        "Recovery",
        ENTRY,
        IN,
        OUT,
        [
            route::<Holding>("StillPopulated", (ENTRY, RETAIN), &[POOL, GROUP, TREE], &[POOL]),
            route::<Holding>("StillGrouped", (ENTRY, RETAIN), &[POOL, GROUP, EMPTY_TREE], &[POOL]),
            route::<Holding>("StillInTree", (ENTRY, RETAIN), &[POOL, EMPTY_GROUP, TREE], &[POOL]),
            route::<Holding>("BothDrained", (ENTRY, RELEASE), &[POOL, EMPTY_GROUP, EMPTY_TREE], &[POOL]),
        ],
    )
}

static RECOVERY: LazyLock<Cell<Holding, bool>> = LazyLock::new(|| Cell::compile(&recovery(), ENTRY, IN, OUT));

pub(super) fn prepare() {
    LazyLock::force(&RECOVERY);
}

pub(in crate::schedule) fn recover(row: &Row, group: bool, tree: bool) -> io::Result<bool> {
    let held = Arc::new((row.ticket, row.owner, row.child, row.charged(), row.charged_ids()));
    RECOVERY.run(&held, &[POOL, if group { GROUP } else { EMPTY_GROUP }, if tree { TREE } else { EMPTY_TREE }])
}

#[cfg(test)]
#[test]
fn recovery_needs_both_proofs_on_both_executors() {
    let held = Arc::new((1, Process::current().unwrap(), None, Demand { cpu: 1, memory_mib: 64 }, [67].into_iter().collect()));
    for group in [GROUP, EMPTY_GROUP] {
        for tree in [TREE, EMPTY_TREE] {
            let returned = super::tests::compare(&RECOVERY, &held, &[POOL, group, tree]);
            assert_eq!(returned, group == EMPTY_GROUP && tree == EMPTY_TREE);
        }
    }
}
