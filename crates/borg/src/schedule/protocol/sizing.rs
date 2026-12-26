//! Whether a run gets less memory than it asked for. Enough runs that needed less allow it, and the turn of the command
//! decides the rest: four smaller shares, then the request again.
//! The turn is one token that moves on with each smaller share, so no fifth one can follow without a full one.
//!
//! How much less is arithmetic (sizing.rs `Plan`), which no arc can say: its bounds are tested over all shares.

use super::{Arc, Cell, LazyLock, Marks, Name, Rest, SubnetDef, definition, io, route};
use crate::schedule::store::invalid;

#[cfg(test)]
mod proofs;

const RUN: Name = "Run";
const MAY: Name = "MayShrink";

const LITTLE: Name = "TooFewRuns";
const REACHED: Name = "NeedReachesRequest";
const BELOW: Name = "NeedBelowRequest";
const TURN: [Name; TURNS] = ["Turn1", "Turn2", "Turn3", "Turn4", "Turn5"];

/// Method: every fifth share that would be smaller is the full request instead: how a need shows that the
/// smaller share hides.
pub(in crate::schedule) const TURNS: usize = 5;

const IN: Marks = &[LITTLE, REACHED, BELOW, TURN[0], TURN[1], TURN[2], TURN[3], TURN[4]];
const OUT: &[Rest<Sizing>] = &[
    Rest("Unknown", Sizing::Unknown, &[]),
    Rest("Needed", Sizing::Needed, &[]),
    Rest("Refreshed", Sizing::Refresh, &[TURN[0]]),
    Rest("Sized", Sizing::Less(Spent(1)), &[TURN[1]]),
    Rest("Sized", Sizing::Less(Spent(2)), &[TURN[2]]),
    Rest("Sized", Sizing::Less(Spent(3)), &[TURN[3]]),
    Rest("Sized", Sizing::Less(Spent(4)), &[TURN[4]]),
];

/// How many smaller shares a command had since its last full one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::schedule) struct Spent(u8);

impl Spent {
    /// The one that gets the full request.
    pub const FULL: Self = Self(4);

    pub fn new(spent: u8) -> Option<Self> {
        (usize::from(spent) < TURNS).then_some(Self(spent))
    }

    pub fn spent(self) -> u8 {
        self.0
    }
}

const _: () = assert!(Spent::FULL.0 as usize + 1 == TURNS);

/// Which share a run gets, and why. All but `Less` are the request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::schedule) enum Sizing {
    /// Too few runs to go by.
    Unknown,
    /// Earlier runs needed all of it.
    Needed,
    /// It is the turn of a full one. The next has the first turn again.
    Refresh,
    /// The smaller share, and whose turn is next.
    Less(Spent),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::schedule) enum Need {
    Unknown,
    Reached,
    Below,
}

impl Need {
    /// Only then is a turn needed, and spent.
    pub fn shrinks(self) -> bool {
        self == Self::Below
    }

    fn fact(self) -> Name {
        match self {
            Self::Unknown => LITTLE,
            Self::Reached => REACHED,
            Self::Below => BELOW,
        }
    }
}

fn sizing_def() -> SubnetDef {
    let to = |name, from, exit, take: &[Name], give| route::<()>(name, (from, exit), take, give);
    let arcs = [
        to("CountRequest", RUN, "Unknown", &[LITTLE], &[]),
        to("NeedAll", RUN, "Needed", &[REACHED], &[]),
        to("SeeLess", RUN, MAY, &[BELOW], &[]),
        to("ShrinkFirst", MAY, "Sized", &[TURN[0]], &[TURN[1]]),
        to("ShrinkSecond", MAY, "Sized", &[TURN[1]], &[TURN[2]]),
        to("ShrinkThird", MAY, "Sized", &[TURN[2]], &[TURN[3]]),
        to("ShrinkFourth", MAY, "Sized", &[TURN[3]], &[TURN[4]]),
        to("Refresh", MAY, "Refreshed", &[TURN[4]], &[TURN[0]]),
    ];
    definition::<(), _>("Sizing", RUN, IN, OUT, arcs)
}

static SIZING: LazyLock<Cell<(), Sizing>> = LazyLock::new(|| Cell::compile(&sizing_def(), RUN, IN, OUT));

/// Decides one run. It takes `turn` exactly if the share [shrinks](Need::shrinks).
pub(in crate::schedule) fn size(need: Need, turn: Option<Spent>) -> io::Result<Sizing> {
    if need.shrinks() != turn.is_some() {
        return Err(invalid("a turn without a smaller share, or the other way round"));
    }
    let turn = turn.and_then(|turn| TURN.get(usize::from(turn.0)).copied());
    SIZING.run(&Arc::new(()), &[need.fact()].into_iter().chain(turn).collect::<Vec<_>>())
}
