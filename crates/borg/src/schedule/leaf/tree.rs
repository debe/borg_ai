//! Which processes belong to a job where the kernel has no group for them, and the CPU time they used together. Pure
//! decisions over what the kernel lists; darwin.rs asks it.
//!
//! **Who belongs.** A process needs evidence: it is in the process group of the job's command, or its parent belongs to
//! the job, or it did at an earlier look and still is the same process. A number alone is no evidence: the kernel gives it
//! to the next one, and hides from us when a process of another user started. One that left the group and whose parent
//! ended before anybody looked is missed.
//!
//! **This is for measuring only.** The evidence is good enough for a sum, not to send anybody a signal.
//!
//! **A job inside a job** is run by a `borg` that belongs to the outer one. So its processes belong to both, and those of
//! the outer job never to the inner one.
//!
//! **CPU time** is what each process used and what its children used that ended and were waited for. The kernel adds a
//! process to its parent when that waits for it. So what a process had at the last look has to arrive at the
//! nearest ancestor that is still there, and what did not arrive was lost for the kernel but not for this sum: it is kept,
//! and marks the job as partly seen, as more may be missing. Nothing counts twice and the sum never falls. Other
//! children that nobody saw may hide such a loss, and one that nobody ever saw leaves no trace.

use std::collections::{BTreeMap, BTreeSet};

use crate::schedule::Process;

/// A process as the kernel lists it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Listed {
    pub pid: u32,
    pub parent: u32,
    pub group: u32,
    /// Not one that ended and waits for its parent to ask.
    pub live: bool,
    /// It lets a daemon outside the job do its work (daemon.rs).
    pub client: bool,
}

/// CPU time in the unit of the kernel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Time {
    pub own: u64,
    /// Of the children it waited for, and of theirs.
    pub children: u64,
}

impl Time {
    fn all(self) -> u64 {
        self.own.saturating_add(self.children)
    }
}

/// A process of the job.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Member {
    pub listed: Listed,
    /// Zero for one that the kernel does not tell about, such as a program with the rights of another user.
    pub birth: u64,
    /// None if the kernel does not tell.
    pub used: Option<Time>,
}

#[derive(Debug)]
pub(super) struct Tree {
    root: Process,
    /// The borg that runs the job. Its other child in the group is the watchdog.
    owner: u32,
    /// The members at the last look.
    known: BTreeMap<u32, Member>,
    /// Time that never arrived at a parent.
    lost: u64,
    total: u64,
    partial: bool,
    /// One of the members at the last look did not tell what it used.
    hidden: bool,
}

impl Tree {
    pub fn new(root: Process, owner: u32) -> Self {
        let first = Member { listed: Listed { pid: root.pid, parent: owner, group: root.pid, ..Listed::default() }, birth: root.birth, used: None };
        Self { root, owner, known: BTreeMap::from([(root.pid, first)]), lost: 0, total: 0, partial: false, hidden: false }
    }

    pub fn root(&self) -> Process {
        self.root
    }

    /// Whether some of the job could not be seen.
    pub fn partial(&self) -> bool {
        self.partial
    }

    /// The job's processes among `all`. `birth` is asked for the start time of those that may be.
    pub fn members(&self, all: &[Listed], birth: impl Fn(u32) -> Option<u64>) -> Vec<Member> {
        let mut below: BTreeMap<u32, Vec<&Listed>> = BTreeMap::new();
        for listed in all {
            below.entry(listed.parent).or_default().push(listed);
        }
        // Whoever has the number of the command by now may lead a group of the same number. The command itself hides its
        // start if it runs as another user: then it is the one whose parent is still its borg, which has not waited for it.
        // While nobody has the number, the group is still that of the command.
        let command = || all.iter().find(|listed| listed.pid == self.root.pid).is_none_or(|listed| listed.parent == self.owner);
        let grouped = birth(self.root.pid).map_or_else(command, |birth| birth == self.root.birth);
        let mut open: Vec<_> = all.iter().filter(|listed| grouped && self.in_group(listed) || self.seen_before(listed.pid, &birth)).collect();
        let (mut found, mut members) = (BTreeSet::new(), Vec::new());
        while let Some(&listed) = open.pop() {
            // The kernel and the first process belong to nobody, and everybody descends from them.
            if listed.pid <= 1 || !found.insert(listed.pid) {
                continue;
            }
            let birth = birth(listed.pid).or_else(|| Some(self.known.get(&listed.pid)?.birth)).unwrap_or(0);
            members.push(Member { listed, birth, used: None });
            open.extend(below.remove(&listed.pid).unwrap_or_default());
        }
        members
    }

    fn in_group(&self, listed: &Listed) -> bool {
        listed.group == self.root.pid && (listed.pid == self.root.pid || listed.parent != self.owner)
    }

    /// One that hides its start time may be another one by now.
    fn seen_before(&self, pid: u32, birth: impl Fn(u32) -> Option<u64>) -> bool {
        self.known.get(&pid).is_some_and(|known| birth(pid) == Some(known.birth))
    }

    /// Whether the last look found nobody.
    pub fn vacant(&self) -> bool {
        self.known.is_empty()
    }

    /// Takes in one look, in which no member ended and was waited for while the times were read. Returns the CPU time
    /// of the job so far, or None while a member hides its own, and if one did when they were last there.
    pub fn take(&mut self, members: Vec<Member>) -> Option<u64> {
        if !members.is_empty() {
            self.hidden = members.iter().any(|member| member.used.is_none());
        }
        let mut now: BTreeMap<u32, Member> = members.into_iter().map(|member| (member.listed.pid, member)).collect();
        for (pid, member) in &mut now {
            self.partial |= member.used.is_none();
            member.used = member.used.or_else(|| self.known.get(pid).filter(|known| known.birth == member.birth)?.used);
        }
        self.settle(&now);
        let used = now.values().filter_map(|member| member.used).fold(self.lost, |sum, time| sum.saturating_add(time.all()));
        self.total = self.total.max(used);
        self.known = now;
        (!self.hidden).then_some(self.total)
    }

    /// Finds out where the time of those went that are gone.
    fn settle(&mut self, now: &BTreeMap<u32, Member>) {
        let mut due: BTreeMap<u32, u64> = BTreeMap::new();
        for member in self.known.values().filter(|known| !remains(known, now)) {
            let time = member.used.unwrap_or_default().all();
            if let Some(heir) = self.heir(member, now) {
                let sum = due.entry(heir).or_default();
                *sum = sum.saturating_add(time);
            } else {
                self.lost = self.lost.saturating_add(time);
                // One that had ended by the last look used nothing after it.
                self.partial |= member.listed.live;
            }
        }
        for (heir, due) in due {
            let children = |members: &BTreeMap<u32, Member>| members.get(&heir).and_then(|member| member.used).unwrap_or_default().children;
            let missing = due.saturating_sub(children(now).saturating_sub(children(&self.known)));
            self.lost = self.lost.saturating_add(missing);
            self.partial |= missing > 0;
        }
    }

    /// The nearest ancestor of one that is gone that is still there.
    fn heir(&self, gone: &Member, now: &BTreeMap<u32, Member>) -> Option<u32> {
        let mut at = gone;
        // Each step goes up by one, and nobody has more ancestors than there are members.
        for _ in 0..self.known.len() {
            at = self.known.get(&at.listed.parent)?;
            if remains(at, now) {
                return Some(at.listed.pid);
            }
        }
        None
    }
}

fn remains(known: &Member, now: &BTreeMap<u32, Member>) -> bool {
    now.get(&known.listed.pid).is_some_and(|member| member.birth == known.birth)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWNER: u32 = 10;
    const ROOT: Process = Process { pid: 20, birth: 200 };

    fn listed(pid: u32, parent: u32, group: u32) -> Listed {
        Listed { pid, parent, group, live: true, client: false }
    }

    /// Everybody was born at ten times the number.
    fn pids(tree: &Tree, all: &[Listed]) -> Vec<u32> {
        let mut pids: Vec<_> = tree.members(all, |pid| Some(u64::from(pid) * 10)).iter().map(|member| member.listed.pid).collect();
        pids.sort_unstable();
        pids
    }

    fn member((pid, parent): (u32, u32), own: u64, children: u64) -> Member {
        Member { listed: listed(pid, parent, 20), birth: u64::from(pid) * 10, used: Some(Time { own, children }) }
    }

    fn ended(member: Member) -> Member {
        Member { listed: Listed { live: false, ..member.listed }, ..member }
    }

    const TOP: (u32, u32) = (20, OWNER);

    #[test]
    fn a_process_belongs_by_its_group_by_its_parent_or_because_it_did_before() {
        let mut tree = Tree::new(ROOT, OWNER);
        let all = [
            listed(1, 0, 1),
            listed(OWNER, 1, OWNER),
            listed(20, OWNER, 20),
            // In the group, though its parent is gone.
            listed(21, 1, 20),
            // In a group of its own, and its child in another one.
            listed(22, 20, 22),
            listed(23, 22, 23),
            // The watchdog, and strangers.
            listed(24, OWNER, 20),
            listed(30, 1, 30),
            listed(31, OWNER, 31),
        ];
        assert_eq!(pids(&tree, &all), [20, 21, 22, 23]);

        // Its parent ends, and it has left the group long ago: only the earlier look tells.
        let orphan = [listed(1, 0, 1), listed(23, 1, 23), listed(25, 23, 25), listed(30, 1, 30)];
        assert_eq!(pids(&tree, &orphan), [0; 0]);
        tree.take(tree.members(&all, |pid| Some(u64::from(pid) * 10)));
        assert_eq!(pids(&tree, &orphan), [23, 25]);
    }

    #[test]
    fn a_number_that_another_process_has_by_now_is_no_evidence() {
        let mut tree = Tree::new(ROOT, OWNER);
        tree.take(vec![member(TOP, 0, 0), member((21, 20), 0, 0)]);
        let all = [listed(20, 1, 20), listed(21, 1, 21), listed(22, 21, 21), listed(26, 20, 20)];
        assert!(tree.members(&all, |pid| Some(u64::from(pid) * 10 + 1)).is_empty());
        // Nor is one that hides when it started, whether it has the number of the command or of another one.
        assert!(tree.members(&all, |_| None).is_empty());
        // Unless its parent is still the borg of the job.
        let command = [listed(20, OWNER, 20), listed(24, 20, 24), all[1]];
        assert_eq!(tree.members(&command, |_| None).iter().map(|member| member.listed.pid).collect::<BTreeSet<_>>(), BTreeSet::from([20, 24]));
    }

    /// The command starts a program with the rights of another user, which hides its start, and that one a third.
    #[test]
    fn a_child_of_a_member_belongs_though_it_hides_its_start_and_the_first_process_never_does() {
        let hides = |hidden: u32| move |pid: u32| (pid != hidden).then_some(u64::from(pid) * 10);
        let tree = Tree::new(ROOT, OWNER);
        let all = [listed(1, 0, 1), listed(20, OWNER, 20), listed(21, 20, 21), listed(22, 21, 21), listed(30, 1, 30)];
        let found: BTreeMap<_, _> = tree.members(&all, hides(21)).iter().map(|member| (member.listed.pid, member.birth)).collect();
        assert_eq!(found, BTreeMap::from([(20, 200), (21, 0), (22, 220)]));

        for root in [0, 1] {
            let tree = Tree::new(Process { pid: root, birth: 0 }, OWNER);
            assert!(tree.members(&all, hides(root)).is_empty() && tree.members(&all, |_| Some(0)).is_empty());
        }
    }

    /// 21 is the borg of the inner job, 22 its command and 23 its watchdog.
    #[test]
    fn a_job_inside_a_job_belongs_to_the_outer_one_and_knows_nothing_of_it() {
        let all = [listed(1, 0, 1), listed(20, OWNER, 20), listed(21, 20, 20), listed(22, 21, 22), listed(23, 21, 22)];
        assert_eq!(pids(&Tree::new(ROOT, OWNER), &all), [20, 21, 22, 23]);
        assert_eq!(pids(&Tree::new(Process { pid: 22, birth: 220 }, 21), &all), [22]);
    }

    #[test]
    fn a_time_that_moves_to_the_parent_counts_once() {
        let mut tree = Tree::new(ROOT, OWNER);
        assert_eq!(tree.take(vec![member(TOP, 5, 0), member((21, 20), 100, 0), member((22, 21), 40, 0)]), Some(145));
        // The inner one ended and was waited for, after 10 more.
        assert_eq!(tree.take(vec![member(TOP, 5, 0), member((21, 20), 101, 50)]), Some(156));
        // Both levels at once, together with a child nobody saw.
        assert_eq!(tree.take(vec![member(TOP, 6, 170)]), Some(176));
        assert!(!tree.partial());
    }

    #[test]
    fn a_whole_branch_that_ended_arrives_at_the_one_that_is_left() {
        let mut tree = Tree::new(ROOT, OWNER);
        tree.take(vec![member(TOP, 0, 0), member((21, 20), 10, 0), member((22, 21), 20, 0), member((23, 22), 30, 0)]);
        assert_eq!((tree.take(vec![member(TOP, 0, 60)]), tree.partial()), (Some(60), false));
    }

    #[test]
    fn time_that_arrives_nowhere_is_kept_and_the_job_is_partly_seen() {
        let mut tree = Tree::new(ROOT, OWNER);
        tree.take(vec![member(TOP, 5, 0), member((21, 20), 100, 0), member((22, 1), 40, 0)]);
        // The parent waited for its own child only; the other one had no parent in the job.
        assert_eq!((tree.take(vec![member(TOP, 5, 100)]), tree.partial()), (Some(145), true));

        let mut tree = Tree::new(ROOT, OWNER);
        tree.take(vec![member(TOP, 5, 0), member((21, 20), 100, 0)]);
        assert_eq!((tree.take(vec![member(TOP, 7, 30)]), tree.partial()), (Some(107), true), "30 arrived, 70 did not");
        assert_eq!(tree.take(vec![member(TOP, 7, 90)]), Some(167), "whatever comes later counts on top");
    }

    /// Who had ended at the last look has used nothing since, so nothing is missing: that is how a command ends.
    #[test]
    fn the_last_time_of_a_process_that_had_ended_is_all_of_it() {
        let mut tree = Tree::new(ROOT, OWNER);
        tree.take(vec![member(TOP, 5, 60)]);
        assert_eq!(tree.take(vec![ended(member(TOP, 9, 60))]), Some(69));
        assert_eq!((tree.take(Vec::new()), tree.partial()), (Some(69), false));
        assert_eq!(tree.take(Vec::new()), Some(69));

        let mut tree = Tree::new(ROOT, OWNER);
        tree.take(vec![member(TOP, 5, 60)]);
        assert_eq!((tree.take(Vec::new()), tree.partial()), (Some(65), true), "its end was not seen");
    }

    #[test]
    fn a_process_that_hides_its_time_leaves_what_was_known_and_marks_the_job() {
        let mut tree = Tree::new(ROOT, OWNER);
        tree.take(vec![member(TOP, 5, 0), member((21, 20), 100, 0)]);
        let hidden = Member { used: None, ..member((21, 20), 0, 0) };
        assert_eq!((tree.take(vec![member(TOP, 5, 0), hidden]), tree.partial()), (None, true));
        assert_eq!(tree.take(vec![member(TOP, 5, 130)]), Some(135), "and it still counts once");

        // The command itself does, to its end.
        let mut tree = Tree::new(ROOT, OWNER);
        assert_eq!(tree.take(vec![member(TOP, 1, 0)]), Some(1));
        let hidden = Member { used: None, ..member(TOP, 0, 0) };
        assert_eq!([vec![hidden], vec![ended(hidden)], Vec::new()].map(|members| tree.take(members)), [None; 3]);
        assert!(tree.vacant() && tree.partial());
    }

    #[test]
    fn a_new_process_with_an_old_number_does_not_take_over_its_time() {
        let mut tree = Tree::new(ROOT, OWNER);
        tree.take(vec![member(TOP, 5, 0), member((21, 20), 100, 0)]);
        let other = Member { birth: 999, ..member((21, 20), 3, 0) };
        assert_eq!((tree.take(vec![member(TOP, 5, 100), other]), tree.partial()), (Some(108), false));
    }
}
