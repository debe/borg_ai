//! Which queue is the one queue. `queue.json` in the state folder names the place, what is there completes it. Only a
//! queue that nobody needs any more moves, only a place that is gone for everybody is made again, and whoever cannot
//! see the place refuses. That nobody is given a share too early after a loss is not decided here but by the claims of
//! the living owners (claims.rs), which the admission net gets as a neighbour that is not covered.

use super::{Arc, Cell, LazyLock, Marks, Name, Rest, SubnetDef, definition, io, route};

#[cfg(test)]
mod proofs;

const WHERE: Name = "Where";
const KEPT: Name = "DiskQueueInUse";
const CLEAR: Name = "DiskQueueClear";
const POINTS: Name = "PointsToMemory";
const REACHED: Name = "PlaceReached";
const LOST: Name = "PlaceGone";
const HIDDEN: Name = "PlaceHidden";

const IN: Marks = &[KEPT, CLEAR, POINTS, REACHED, LOST, HIDDEN];
const OUT: &[Rest<Residence>] = &[
    Rest("OnDisk", Residence::OnDisk, &[]),
    Rest("New", Residence::New, &[]),
    Rest("InMemory", Residence::InMemory, &[]),
    Rest("Restored", Residence::Restored, &[]),
    Rest("Refused", Residence::Refused, &[]),
];

/// What a process sees under the queue's lock, or a view without it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::schedule) enum Found {
    /// A queue on the disk, with something in it.
    Kept,
    /// No queue, one of an earlier boot, or one that nobody needs anything of. Also a pointer that came with a copy of
    /// the state folder, once nobody needs the queue it leads to.
    Clear,
    Reached,
    /// A pointer of this boot, and at its place there is nothing for anybody.
    Lost,
    /// A pointer of this boot to a place this process cannot see, or to a queue that is not this user's or is still
    /// needed by the state folder that this one is a copy of.
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::schedule) enum Residence {
    OnDisk,
    /// In memory if that can be had, and then a pointer. Else on the disk.
    New,
    InMemory,
    /// In memory again, where the pointer leads, or on the disk instead of the pointer.
    Restored,
    Refused,
}

fn place_def() -> SubnetDef {
    let to = |name, exit, take: &[Name]| route::<()>(name, (WHERE, exit), take, &[]);
    let arcs = [
        to("StayOnDisk", "OnDisk", &[KEPT]),
        to("BeginAnew", "New", &[CLEAR]),
        to("FollowPointer", "InMemory", &[POINTS, REACHED]),
        to("MakeAgain", "Restored", &[POINTS, LOST]),
        to("RefuseUnseen", "Refused", &[POINTS, HIDDEN]),
    ];
    definition::<(), _>("Place", WHERE, IN, OUT, arcs)
}

static PLACE: LazyLock<Cell<(), Residence>> = LazyLock::new(|| Cell::compile(&place_def(), WHERE, IN, OUT));

pub(super) fn prepare() {
    LazyLock::force(&PLACE);
}

fn facts(found: Found) -> &'static [Name] {
    match found {
        Found::Kept => &[KEPT],
        Found::Clear => &[CLEAR],
        Found::Reached => &[POINTS, REACHED],
        Found::Lost => &[POINTS, LOST],
        Found::Hidden => &[POINTS, HIDDEN],
    }
}

pub(in crate::schedule) fn residence(found: Found) -> io::Result<Residence> {
    PLACE.run(&Arc::new(()), facts(found))
}
