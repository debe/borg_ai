//! What a job that is over may still do. A stop signal, or a command that ended before its workers,
//! gives them one grace to end. Whatever is left is then ended by force, again and again, so that no
//! job keeps its share for longer than two graces, the passes that see them end, and what the kernel needs.

use super::{Arc, Cell, LazyLock, Marks, Name, Rest, SubnetDef, definition, io, route};

#[cfg(test)]
mod proofs;

const OVER: Name = "Over";
const FRESH: Name = "NotAsked";
const ASKED: Name = "Asked";
const STOP: Name = "StopSignal";
const LEFT: Name = "LeftBehind";
const EARLY: Name = "InGrace";
const DUE: Name = "GraceOver";

const IN: Marks = &[FRESH, ASKED, STOP, LEFT, EARLY, DUE];
const OUT: &[Rest<Push>] = &[Rest("Wait", Push::Wait, &[]), Rest("Ask", Push::Ask, &[]), Rest("Force", Push::Force, &[])];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::schedule) enum Push {
    Wait,
    Ask,
    Force,
}

#[derive(Clone, Copy, Debug)]
pub(in crate::schedule) struct Over {
    /// The processes were asked to end, or already forced to.
    pub asked: bool,
    /// Someone stopped the job. Otherwise its command ended and left processes behind.
    pub stopped: bool,
    /// One grace passed since the last push, or since the command ended if there was none.
    pub due: bool,
}

fn ending_def() -> SubnetDef {
    let to = |name, from, exit, take: &[Name]| route::<u64>(name, (from, exit), take, &[]);
    let arcs = [
        to("HearStop", OVER, "Stopping", &[FRESH, STOP]),
        to("FindLeftovers", OVER, "Outlived", &[FRESH, LEFT]),
        to("AwaitStop", OVER, "Pushed", &[ASKED, STOP]),
        to("AwaitLeftovers", OVER, "Pushed", &[ASKED, LEFT]),
        to("PassOnStop", "Stopping", "Ask", &[EARLY]),
        to("PassOnLateStop", "Stopping", "Ask", &[DUE]),
        to("LetThemFinish", "Outlived", "Wait", &[EARLY]),
        to("AskLeftovers", "Outlived", "Ask", &[DUE]),
        to("GiveGrace", "Pushed", "Wait", &[EARLY]),
        to("EndByForce", "Pushed", "Force", &[DUE]),
    ];
    definition::<u64, _>("Ending", OVER, IN, OUT, arcs)
}

static ENDING: LazyLock<Cell<u64, Push>> = LazyLock::new(|| Cell::compile(&ending_def(), OVER, IN, OUT));

pub(super) fn prepare() {
    LazyLock::force(&ENDING);
}

fn facts(over: Over) -> [Name; 3] {
    let one = |fact, yes, no| if fact { yes } else { no };
    [one(over.asked, ASKED, FRESH), one(over.stopped, STOP, LEFT), one(over.due, DUE, EARLY)]
}

pub(in crate::schedule) fn ending(ticket: u64, over: Over) -> io::Result<Push> {
    ENDING.run(&Arc::new(ticket), &facts(over))
}
