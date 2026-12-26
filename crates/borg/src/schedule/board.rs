//! The local jobs as `borg top` shows them (top_live/jobs.rs draws them): how many, what they reserve of
//! what the scheduler may hand out, and a line each.
//!
//! The numbers are the scheduler's own: capacity and available memory as `borg schedule status` prints
//! them, the reservations as admission counts them (queue.rs `snapshot`), so a draining job still holds
//! its share. Reads the same leases as status, never its slow I/O sample.
//!
//! Costs: O(jobs + drones). The queue and the policy are read once, each live job's process at most once.

use std::time::Instant;

use super::describe::Reader;
use super::queue::{Snapshot, snapshot};
use super::used::{Now, Used, Watch};
use super::view::{cpus, memory};
use super::{Capacity, Phase, Row, Store, limits, platform, view};
use crate::top::Drone;

/// What the jobs reserve and use of one resource.
pub(crate) struct Meter {
    pub name: &'static str,
    /// Reserved and in all, when both are known.
    pub share: Option<(u64, u64)>,
    /// The same as text, with `-` for what is not known.
    pub text: String,
}

pub(crate) struct Board {
    pub title: String,
    /// CPU and memory; None when the queue cannot be read.
    pub meters: Option<[Meter; 2]>,
    /// A line per job, in queue order.
    pub lines: Vec<String>,
}

impl Board {
    /// Whether the collectives' screen has jobs to show, or that they cannot be read.
    pub fn has_news(&self) -> bool {
        !self.lines.is_empty() || self.meters.is_none()
    }
}

/// The jobs of this machine now, named after `drones`, which the screen gathered anyway. What they use is
/// counted since the last look of `watch`.
#[must_use]
pub(crate) fn board<'a>(drones: impl IntoIterator<Item = &'a Drone>, watch: &mut Watch) -> Board {
    let begun = Instant::now();
    let (rows, absent) = match Store::open().and_then(|state| state.visible_queue()) {
        Ok(queue) => (queue.rows, queue.absent),
        Err(e) => return Board { title: fault(&e).into(), meters: None, lines: Vec::new() },
    };
    let reader = Reader::new(drones);
    let jobs: Vec<_> = rows.iter().map(|row| (row, reader.details(row))).collect();
    let capacity = limits().ok().map(|limits| limits.capacity);
    let now: Now = watch.look(begun, &rows);
    let meters = meters(&snapshot(&rows), now.total, capacity, platform::load());
    Board { title: title(&rows, absent), meters: Some(meters), lines: view::lines(&jobs, Some(&now)) }
}

fn fault(error: &std::io::Error) -> &'static str {
    if super::place::unreachable(error) { "LOCAL JOBS unavailable: the queue cannot be used from here" } else { "LOCAL JOBS unavailable" }
}

/// The jobs by the state their lines show; the three less common ones only when a job is in them.
fn title(rows: &[Row], absent: Option<u64>) -> String {
    let count = |phase| rows.iter().filter(|row| row.phase == phase).count();
    let borrow = rows.iter().filter(|row| row.phase == Phase::Running && row.lend.borrows()).count();
    let mut title = format!("LOCAL JOBS  {} running  {} waiting", count(Phase::Running) - borrow, count(Phase::Waiting));
    for (n, name) in [(borrow, "borrows"), (count(Phase::Starting), "starting"), (count(Phase::Draining), "left over")] {
        if n > 0 {
            title.push_str(&format!("  {n} {name}"));
        }
    }
    if let Some(ticket) = absent {
        title.push_str(&format!("  J{ticket} missing"));
    }
    title
}

fn meters(jobs: &Snapshot, used: Used, capacity: Option<Capacity>, load: Option<f64>) -> [Meter; 2] {
    let or_dash = |text: Option<String>| text.unwrap_or_else(|| "-".to_owned());
    let (cpu, mib) = jobs.reserved();
    let (all, total) = (capacity.map(|c| c.cpu), capacity.map(|c| c.memory_mib));
    let lent = Some(jobs.lent()).filter(|&cpu| cpu > 0).map(|cpu| format!(" · {cpu} lent")).unwrap_or_default();
    let available = capacity.and_then(|c| c.available_mib);
    [
        Meter {
            name: "CPU",
            share: all.map(|all| (cpu.into(), all.into())),
            text: format!(
                "{cpu} of {} reserved{lent} · {} used · load {}",
                or_dash(all.map(|n| n.to_string())),
                or_dash(used.cpu_milli.map(cpus)),
                or_dash(load.map(|l| format!("{l:.1}")))
            ),
        },
        Meter {
            name: "MEM",
            share: mib.zip(total),
            text: format!(
                "{} of {} reserved · {} used · {} available",
                or_dash(mib.map(memory)),
                or_dash(total.map(memory)),
                or_dash(used.memory_mib.map(memory)),
                or_dash(available.map(memory))
            ),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::{CpuSet, Demand, Pending, Reason};

    fn job(phase: Phase, cpu: u32, memory_mib: u64) -> Row {
        let request = Demand { cpu, memory_mib };
        let mut row = Row { phase, request, ..Row::default() };
        row.grant.current = request;
        row
    }

    #[test]
    fn a_job_that_left_processes_behind_or_grows_holds_its_share_and_a_waiting_one_none() {
        let mut growing = job(Phase::Running, 2, 1024);
        let to = Demand { cpu: 3, memory_mib: 2048 };
        growing.pending = Some(Pending { revision: 1, from: growing.grant.current, to, cpu_ids: CpuSet::default(), reason: Reason::Operator });
        let rows = [growing, job(Phase::Draining, 4, 1024), job(Phase::Starting, 1, 512), job(Phase::Waiting, 8, 9000)];
        let capacity = Capacity { cpu: 15, memory_mib: 51_200, available_mib: Some(30_720) };
        let [cpu, mem] = meters(&snapshot(&rows), Used { cpu_milli: Some(4100), memory_mib: Some(700) }, Some(capacity), Some(7.72));
        assert_eq!((cpu.share, cpu.text.as_str()), (Some((8, 15)), "8 of 15 reserved · 4.1 used · load 7.7"));
        assert_eq!((mem.share, mem.text.as_str()), (Some((3584, 51_200)), "3.5 GB of 50.0 GB reserved · 700 MB used · 30.0 GB available"));
        assert_eq!(title(&rows, None), "LOCAL JOBS  1 running  1 waiting  1 starting  1 left over");
        assert_eq!(title(&rows[..1], Some(3)), "LOCAL JOBS  1 running  0 waiting  J3 missing");
        // What a borrower uses is reserved by others already.
        let mut borrower = job(Phase::Running, 6, 1024);
        borrower.borrow();
        let rows = [job(Phase::Running, 12, 1024), borrower];
        let [cpu, mem] = meters(&snapshot(&rows), Used { cpu_milli: Some(9000), memory_mib: None }, Some(capacity), None);
        assert_eq!((cpu.share, cpu.text.as_str()), (Some((12, 15)), "12 of 15 reserved · 6 lent · 9.0 used · load -"));
        assert_eq!(mem.share, Some((2048, 51_200)));
        assert_eq!(title(&rows, None), "LOCAL JOBS  1 running  0 waiting  1 borrows");
        assert_eq!(view::lines(&[(&rows[1], super::super::describe::Details::default())], None), ["J0 borrows       -  6 CPU  1.0 GB  -  -"]);
    }

    #[test]
    fn what_is_not_known_is_a_dash_and_never_zero() {
        let [cpu, mem] = meters(&snapshot(&[job(Phase::Running, 2, 1024)]), Used::default(), None, None);
        assert_eq!((cpu.share, cpu.text.as_str()), (None, "2 of - reserved · - used · load -"));
        assert_eq!((mem.share, mem.text.as_str()), (None, "1.0 GB of - reserved · - used · - available"));
        let huge = [job(Phase::Running, 1, u64::MAX), job(Phase::Running, 1, 1)];
        let known = Capacity { cpu: 4, memory_mib: 1024, available_mib: None };
        let [_, mem] = meters(&snapshot(&huge), Used::default(), Some(known), None);
        assert_eq!((mem.share, mem.text.as_str()), (None, "- of 1.0 GB reserved · - used · - available"), "a sum past the counter is no number");
    }
}
