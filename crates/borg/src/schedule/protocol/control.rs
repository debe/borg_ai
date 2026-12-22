//! Which one adjustment a running job may make. Every rung carries an explicit fact and its
//! complement, so the arcs alone hold the precedence. How much to change stays arithmetic outside.

use super::{Arc, Cell, LazyLock, Marks, Name, Rest, SubnetDef, definition, discard, io, route};

#[cfg(test)]
mod proofs;

const DECIDE: Name = "Decide";
const RUNNING: Name = "Controllable";
const KEPT: Name = "LoansKept";
const FREE: Name = "NoRequestOpen";
const CALM: Name = "MemoryCalm";
const STEADY: Name = "WidthKept";
const DECIDED: Name = "Decided";

const BARRED: Name = "Barred";
const MAY_ACT: Name = "MayAct";
const RECALLED: Name = "RecallDue";
const NO_RECALL: Name = "NoRecallDue";
const ASKED: Name = "RequestFits";
const DENIED: Name = "RequestDenied";
const UNASKED: Name = "NoRequest";
const PRESSED: Name = "ReliefDue";
const UNPRESSED: Name = "NoReliefDue";
const HUNGRY: Name = "GrowthDue";
const FED: Name = "NoGrowthDue";
const IDLE: Name = "ReturnDue";
const BUSY: Name = "NoReturnDue";

const IN: Marks = &[BARRED, MAY_ACT, RECALLED, NO_RECALL, ASKED, DENIED, UNASKED, PRESSED, UNPRESSED, HUNGRY, FED, IDLE, BUSY];
const END: Marks = &[DECIDED];
const OUT: &[Rest<Choice>] = &[
    Rest("Inhibited", Choice::Inhibited, END),
    Rest("Recall", Choice::Recall, END),
    Rest("Operator", Choice::Operator, END),
    Rest("Denied", Choice::Denied, END),
    Rest("Relief", Choice::Relief, END),
    Rest("Growth", Choice::Growth, END),
    Rest("Return", Choice::Return, END),
    Rest("Hold", Choice::Hold, END),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::schedule) enum Choice {
    Inhibited,
    Recall,
    Operator,
    Denied,
    Relief,
    Growth,
    Return,
    Hold,
}

/// Each measured without regard to the others. `asked` is None without a request.
#[derive(Clone, Copy, Debug)]
pub(in crate::schedule) struct Wants {
    pub permitted: bool,
    pub recall: bool,
    pub asked: Option<bool>,
    pub relief: bool,
    pub growth: bool,
    pub idle: bool,
}

/// One running job's ticket and the revision its next change would follow.
type Turn = (u64, u64);

fn control_def() -> SubnetDef {
    let to = |name, from, exit, fact| route::<Turn>(name, (from, exit), &[fact], if IN_BETWEEN.contains(&exit) { &[] } else { END });
    let mut arcs = vec![
        to("Inhibit", DECIDE, "Inhibited", BARRED),
        to("Permit", DECIDE, RUNNING, MAY_ACT),
        to("RecallLoan", RUNNING, "Recall", RECALLED),
        to("KeepLoan", RUNNING, KEPT, NO_RECALL),
        to("FollowRequest", KEPT, "Operator", ASKED),
        to("DenyRequest", KEPT, "Denied", DENIED),
        to("NobodyAsked", KEPT, FREE, UNASKED),
        to("RelieveMemory", FREE, "Relief", PRESSED),
        to("SkipRelief", FREE, CALM, UNPRESSED),
        to("LendLane", CALM, "Growth", HUNGRY),
        to("SkipGrowth", CALM, STEADY, FED),
        to("ReturnIdle", STEADY, "Return", IDLE),
        to("KeepGrant", STEADY, "Hold", BUSY),
    ];
    arcs.extend(IN[2..].iter().map(|fact| discard(fact, DECIDED)));
    definition::<Turn, _>("Control", DECIDE, IN, OUT, arcs)
}

const IN_BETWEEN: Marks = &[RUNNING, KEPT, FREE, CALM, STEADY];

static CONTROL: LazyLock<Cell<Turn, Choice>> = LazyLock::new(|| Cell::compile(&control_def(), DECIDE, IN, OUT));

pub(super) fn prepare() {
    LazyLock::force(&CONTROL);
}

fn facts(wants: Wants) -> [Name; 6] {
    let one = |fact, yes, no| if fact { yes } else { no };
    [
        one(wants.permitted, MAY_ACT, BARRED),
        one(wants.recall, RECALLED, NO_RECALL),
        wants.asked.map_or(UNASKED, |fits| one(fits, ASKED, DENIED)),
        one(wants.relief, PRESSED, UNPRESSED),
        one(wants.growth, HUNGRY, FED),
        one(wants.idle, IDLE, BUSY),
    ]
}

pub(in crate::schedule) fn control(ticket: u64, revision: u64, wants: Wants) -> io::Result<Choice> {
    CONTROL.run(&Arc::new((ticket, revision)), &facts(wants))
}
