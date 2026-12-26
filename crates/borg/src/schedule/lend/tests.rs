use super::*;
use crate::schedule::{Capacity, Demand, Grant, Process};

impl Lender {
    /// It has just seen a machine on which nothing ran for a whole window, `jobs` included.
    /// `now` is what it finds about the limits it runs under when it looks again.
    pub(in crate::schedule) fn quiet(jobs: &[u64], allowed: CpuSet, now: fn() -> Manager) -> Option<Self> {
        let find = if now() == Manager::nowhere() { || Some(Manager::nowhere()) } else { || Some(Manager::elsewhere()) };
        let now = Instant::now();
        let window = WINDOW + Duration::from_secs(1);
        let point = |at, idle_us| Point { at, idle_us, jobs: jobs.iter().map(|&ticket| (ticket, Some((0, 0)))).collect() };
        // A thousand CPUs.
        let points = [point(now.checked_sub(window)?, 0), point(now, 4_000_000_000)].into();
        Some(Self { manager: Manager::nowhere(), find, scope: None, allowed, points })
    }
}

/// Sixteen CPUs, of which jobs may reserve fifteen.
fn limits() -> Limits {
    Limits { allowed: (0..16).collect(), shared_cpu: 15, capacity: Capacity { cpu: 15, memory_mib: 4096, available_mib: None }, ..Limits::default() }
}

fn owner(ticket: u64, cpu: u32) -> Row {
    let demand = Demand { cpu, memory_mib: 1024 };
    let child = Some(Process { pid: 1, birth: 1 });
    Row { ticket, phase: Phase::Running, request: demand, grant: Grant { base: demand, current: demand, ..Grant::default() }, child, ..Row::default() }
}

fn waiter(ticket: u64, cpu: u32) -> Row {
    Row { ticket, request: Demand { cpu, memory_mib: 1024 }, lend: Lend::May, ..Row::default() }
}

fn borrower(ticket: u64) -> Row {
    let mut row = waiter(ticket, 4);
    row.borrow();
    Row { phase: Phase::Running, child: Some(Process { pid: 1, birth: 1 }), ..row }
}

fn seen(idle: u64, waited: &[(u64, Option<u64>)]) -> Seen {
    Seen { idle, waited: waited.iter().copied().collect() }
}

fn old(_: &Row) -> bool {
    false
}

const YES: Idle = Idle { memory: true, cpus: true, calm: true, seen: true };

#[test]
fn half_of_what_is_asked_must_be_idle_beside_the_cpus_nobody_may_reserve() {
    let rows = [owner(1, 12), waiter(2, 6)];
    let idle = |idle| weigh(Some(&seen(idle, &[(1, Some(0))])), &rows, &limits(), 2, old);
    assert_eq!(idle(4000), YES);
    assert_eq!(idle(3999), Idle { cpus: false, ..YES });
    // A small job needs a whole one.
    let rows = [owner(1, 15), waiter(2, 1)];
    let idle = |idle| weigh(Some(&seen(idle, &[(1, Some(0))])), &rows, &limits(), 2, old);
    assert!(idle(2000).cpus && !idle(1999).cpus);
    // With every CPU to reserve, nothing keeps the machine itself going.
    let all = Limits { capacity: Capacity { cpu: 16, ..limits().capacity }, shared_cpu: 16, ..limits() };
    assert!(!weigh(Some(&seen(16_000, &[(1, Some(0))])), &rows, &all, 2, old).cpus);
}

#[test]
fn a_young_job_counts_as_if_it_used_its_whole_share() {
    let rows = [owner(1, 8), owner(2, 4), waiter(3, 6)];
    let seen = seen(9000, &[(1, Some(0)), (2, None)]);
    let idle = |young: u64| weigh(Some(&seen), &rows, &limits(), 3, move |row| row.ticket == young);
    // Nine idle, one kept: four of the young one leave four, eight leave none.
    assert_eq!(idle(2), YES);
    assert_eq!(idle(1), Idle { cpus: false, calm: false, ..YES });
}

#[test]
fn what_is_not_known_is_not_lent() {
    let rows = [owner(1, 12), waiter(2, 6)];
    assert_eq!(weigh(None, &rows, &limits(), 2, old), Idle { cpus: false, calm: false, ..YES });
    let unread = |waited: &[_]| weigh(Some(&seen(9000, waited)), &rows, &limits(), 2, old).calm;
    assert!(unread(&[(1, Some(0))]) && !unread(&[(1, None)]) && !unread(&[]));
}

#[test]
fn a_job_that_waits_for_cpus_stops_the_lending() {
    let rows = [owner(1, 12), borrower(2), waiter(3, 6)];
    let calm = |owner, loan| weigh(Some(&seen(9000, &[(1, Some(owner)), (2, Some(loan))])), &rows, &limits(), 3, old).calm;
    assert!(calm(PRESSED_PCT - 1, PRESSED_PCT - 1));
    assert!(!calm(PRESSED_PCT, 0) && !calm(0, PRESSED_PCT));
}

#[test]
fn the_next_borrower_waits_until_the_last_one_was_seen_for_a_whole_window() {
    let rows = [owner(1, 12), borrower(2), waiter(3, 6)];
    let seen = seen(9000, &[(1, Some(0)), (2, Some(0))]);
    assert_eq!(weigh(Some(&seen), &rows, &limits(), 3, old), YES);
    assert_eq!(weigh(Some(&seen), &rows, &limits(), 3, |row| row.ticket == 2), Idle { seen: false, ..YES });
}

#[test]
fn the_memory_of_everybody_before_it_in_line_stays_free() {
    let seen = seen(9000, &[(1, Some(0))]);
    // 4096 of which the owner has 1024: room for this one and two before it.
    let memory = |before: &[u64]| {
        let mut rows = vec![owner(1, 12), waiter(9, 6)];
        rows.extend(before.iter().map(|&mib| {
            let mut row = Row { lend: Lend::No, ..waiter(2, 15) };
            row.request.memory_mib = mib;
            row
        }));
        weigh(Some(&seen), &rows, &limits(), 9, old)
    };
    assert_eq!(memory(&[1024, 1024]), YES);
    assert_eq!(memory(&[1024, 1025]), Idle { memory: false, ..YES });
    // Who waits behind it does not matter.
    let rows = [owner(1, 12), waiter(2, 6), Row { request: Demand { cpu: 15, memory_mib: 4096 }, ..waiter(3, 15) }];
    assert_eq!(weigh(Some(&seen), &rows, &limits(), 2, old), YES);
}

#[test]
fn the_first_in_line_that_can_borrow_comes_first() {
    let seen = seen(5000, &[(1, Some(0))]);
    let first = |row: Row| weigh(Some(&seen), &[owner(1, 12), row, waiter(9, 4)], &limits(), 9, old).cpus;
    assert!(!first(waiter(2, 8)));
    // It is too large for what is idle, or it must not or cannot borrow.
    assert!(first(waiter(2, 9)));
    assert!(first(Row { lend: Lend::No, ..waiter(2, 8) }));
}

#[test]
fn only_a_job_that_holds_cpus_can_be_where_no_scope_gives_way_to_it() {
    let manager = Manager::nowhere();
    let mut row = owner(1, 4);
    assert_eq!(elsewhere(std::slice::from_ref(&row), &manager).count(), 1);
    assert_eq!(elsewhere(&[borrower(2), waiter(3, 4)], &manager).count(), 0);
    let allowed: CpuSet = (0..16).collect();
    let taken: CpuSet = (2..6).collect();
    row.grant.cpu_ids = taken;
    assert_eq!(open(std::slice::from_ref(&row), allowed, &manager), allowed.difference(&taken), "a borrower keeps off its CPUs");
    assert!(open(std::slice::from_ref(&row), taken, &manager).is_empty(), "it may use no others");
    row.leaf = Some(Manager::leaf());
    assert_eq!(open(std::slice::from_ref(&row), allowed, &manager), allowed);
    assert_eq!(elsewhere(std::slice::from_ref(&row), &manager).count(), 0);
}

/// A run that is short in one window and long in the other shows only the time between two looks.
#[test]
fn a_window_is_the_difference_of_two_looks_that_lie_far_enough_apart() {
    let mut lender = Lender::quiet(&[], CpuSet::default(), Manager::nowhere).unwrap();
    let start = Instant::now();
    let point = |ms: u64, idle_us, waited| Point { at: start + Duration::from_millis(ms), idle_us, jobs: [(1, waited)].into() };
    let window = u64::try_from(WINDOW.as_millis()).unwrap();
    lender.points = [point(0, 1_000_000, Some((0, 5000))), point(window - 1, 2_000_000, Some((0, 5000)))].into();
    assert!(lender.seen().is_none());
    lender.points.push_back(point(window, 1_000_000 + 4 * window * 1000, Some((0, 5000 + window * 100))));
    let seen = lender.seen().unwrap();
    assert_eq!((seen.idle, seen.waited[&1]), (4000, Some(10)));
    lender.points.push_back(point(window + 1, 0, None));
    assert!(lender.seen().is_none(), "a counter that went back says nothing");
}
