//! Where jobs lie on the time axis, in CSS pixels: rows of a group in lanes, the paths of their bars, the job
//! under the pointer, the ticks, and the CPUs reserved over time. A row is a few paths however many jobs it
//! has, so a day of thousands makes no more nodes than one of ten.

use std::fmt::Write as _;
use std::sync::Arc;

use super::groups::{By, tell_apart};
use super::{Bounds, Job, State, count};

/// Display: a lane and the bar in it, px.
pub const LANE: f64 = 19.0;
pub const BAR: f64 = 16.0;
/// Display: the shortest bar, px.
const LEAST: f64 = 3.0;
/// Display: colours by slot, `.d0` to `.d5` and `.d6` in index.html; the drones past them share the last, grey one.
pub const COLOURS: usize = 6;

/// A range of time drawn over a width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axis {
    pub from: f64,
    pub to: f64,
    pub width: f64,
}

impl Axis {
    pub fn x(self, ms: f64) -> f64 {
        ((ms - self.from) / (self.to - self.from).max(1.0) * self.width).clamp(0.0, self.width)
    }

    pub fn at(self, x: f64) -> f64 {
        self.from + x / self.width.max(1.0) * (self.to - self.from)
    }
}

/// A job's bar: it waits up to `run`, runs up to `left`, and what it left behind holds the share up to `end`.
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub job: Arc<Job>,
    pub lane: usize,
    pub wait: f64,
    pub run: f64,
    pub left: f64,
    pub end: f64,
}

/// The bars of one group.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: String,
    pub name: String,
    pub bars: Vec<Bar>,
    pub lanes: usize,
}

/// When a job began, started, ended its command and gave its share back, on the axis. None outside it.
fn times(job: &Job, now: f64) -> Option<[f64; 4]> {
    let end = if job.state.live() { now } else { job.released.or(job.ended).or(job.ms)? };
    let begin = job.queued.or(job.started).unwrap_or(end);
    let start = job.started.unwrap_or(end);
    // When a left over job's command ended is not recorded: striped as a whole.
    let left = if job.state == State::LeftOver { start } else { job.ended.unwrap_or(end) };
    let left = if job.outlived().is_none() && job.state != State::LeftOver { end } else { left };
    Some([begin, start.max(begin), left.max(start), end.max(left)])
}

fn bar(job: &Arc<Job>, axis: Axis, now: f64) -> Option<Bar> {
    let [begin, start, left, end] = times(job, now)?;
    if end < axis.from || begin > axis.to {
        return None;
    }
    let [wait, run, left, end] = [begin, start, left, end].map(|ms| axis.x(ms));
    // The shortest bar is drawn to the left of its end, so that it stays on the axis.
    let end = end.max(LEAST);
    let run = run.min(end - LEAST);
    Some(Bar { job: job.clone(), lane: 0, wait: wait.min(run), run, left: left.max(run), end })
}

/// The jobs in rows by group, a group with the most bars first. Within a row a bar takes the first lane that is free.
pub fn rows<'a>(jobs: impl IntoIterator<Item = &'a Arc<Job>>, by: By, axis: Axis, now: f64) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for bar in jobs.into_iter().filter_map(|job| bar(job, axis, now)) {
        let key = by.key(&bar.job);
        match rows.iter_mut().find(|row| row.key == key) {
            Some(row) => row.bars.push(bar),
            None => rows.push(Row { name: by.name(&bar.job), key, bars: vec![bar], lanes: 0 }),
        }
    }
    rows.iter_mut().for_each(pack);
    rows.sort_by(|a, b| b.bars.len().cmp(&a.bars.len()).then_with(|| a.key.cmp(&b.key)));
    tell_apart(rows.iter_mut().map(|row| (row.key.as_str(), &mut row.name)));
    rows
}

/// The jobs with a bar.
pub fn drawn(rows: &[Row]) -> Vec<Arc<Job>> {
    rows.iter().flat_map(|row| &row.bars).map(|bar| bar.job.clone()).collect()
}

fn pack(row: &mut Row) {
    row.bars.sort_by(|a, b| a.wait.total_cmp(&b.wait).then_with(|| a.job.ticket.cmp(&b.job.ticket)));
    let mut ends: Vec<f64> = Vec::new();
    for bar in &mut row.bars {
        // Display: 1 px between two bars.
        let lane = ends.iter().position(|end| end + 1.0 <= bar.wait).unwrap_or(ends.len());
        if lane == ends.len() {
            ends.push(0.0);
        }
        ends[lane] = bar.end;
        bar.lane = lane;
    }
    row.lanes = ends.len();
}

/// What is drawn of a row: a path each, empty where nothing is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paths {
    /// By colour: waiting and running.
    pub colours: Vec<(usize, String, String)>,
    pub left: String,
    /// A frame and a cross for jobs that failed.
    pub failed: String,
}

fn rect(path: &mut String, x0: f64, x1: f64, lane: usize) {
    if x1 - x0 > 0.2 {
        // Writing to a String cannot fail.
        _ = write!(path, "M{x0:.1} {:.0}H{x1:.1}v{BAR}H{x0:.1}z", lane as f64 * LANE);
    }
}

fn cross(path: &mut String, bar: &Bar) {
    let (x, y) = (bar.end - 5.0, bar.lane as f64 * LANE + BAR / 2.0);
    _ = write!(path, "M{:.1} {:.0}l6 6m0 -6l-6 6", x - 3.0, y - 3.0);
}

pub fn paths(row: &Row, lanes: usize, slot: impl Fn(&Job) -> usize) -> Paths {
    let mut paths = Paths::default();
    for bar in row.bars.iter().filter(|bar| bar.lane < lanes) {
        let slot = slot(&bar.job);
        let at = paths.colours.iter().position(|(known, ..)| *known == slot).unwrap_or_else(|| {
            paths.colours.push((slot, String::new(), String::new()));
            paths.colours.len() - 1
        });
        let (_, wait, run) = &mut paths.colours[at];
        rect(wait, bar.wait, bar.run, bar.lane);
        // A job that never started has no running part.
        rect(if bar.job.started.is_some() { run } else { wait }, bar.run, bar.end, bar.lane);
        rect(&mut paths.left, bar.left, bar.end, bar.lane);
        if bar.job.state == State::Failed {
            rect(&mut paths.failed, bar.run + 1.0, bar.end - 1.0, bar.lane);
            cross(&mut paths.failed, bar);
        }
    }
    paths
}

/// The job at a place in a row: the one there, or the nearest a few pixels away.
pub fn hit(row: &Row, x: f64, y: f64) -> Option<&Arc<Job>> {
    // Display: half of a 24 px target around the shortest bar.
    const NEAR: f64 = 10.0;
    let away = |bar: &Bar| (bar.wait - x).max(x - bar.end).max(0.0);
    let lane = |bar: &&Bar| (bar.lane as f64 * LANE..(bar.lane + 1) as f64 * LANE).contains(&y);
    row.bars.iter().filter(lane).filter(|bar| away(bar) <= NEAR).min_by(|a, b| away(a).total_cmp(&away(b))).map(|bar| &bar.job)
}

/// Labels that fit into their bar: x, lane and text.
pub fn labels(row: &Row, lanes: usize) -> Vec<(f64, usize, String)> {
    // Display: about 6.6 px per letter of the 11 px bold mono face, and room at both ends.
    let fits = |bar: &&Bar| bar.lane < lanes && bar.left - bar.run >= bar.job.what().chars().count() as f64 * 6.6 + 18.0;
    row.bars.iter().filter(|bar| bar.job.started.is_some()).filter(fits).map(|bar| (bar.run, bar.lane, bar.job.what().to_owned())).collect()
}

/// Round local times on the axis, at most `most`. `offset` is what to add to a Unix time for the local one, ms.
pub fn ticks(axis: Axis, most: usize, offset: f64) -> Vec<f64> {
    // Method: steps of a clock, in minutes.
    const STEPS: [f64; 12] = [1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 180.0, 240.0, 360.0, 720.0];
    let span = axis.to - axis.from;
    let step = STEPS.into_iter().map(|m| m * 60_000.0).find(|step| span / step <= most as f64).unwrap_or(1440.0 * 60_000.0);
    let first = ((axis.from + offset) / step).ceil() * step - offset;
    std::iter::successors(Some(first), |at| Some(at + step)).take_while(|at| *at <= axis.to).take(most + 1).collect()
}

/// The CPUs reserved over time: by colour, the average of each of `n` equal parts of the axis.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub slots: Vec<Vec<f64>>,
    /// Jobs left out, since their share or their times are not known.
    pub unknown: usize,
    /// Jobs whose share changed while they ran. When is not on record: they count with the fewest CPUs they held.
    pub varied: usize,
}

pub fn held<'a>(jobs: impl IntoIterator<Item = &'a Arc<Job>>, axis: Axis, now: f64, n: usize, slot: impl Fn(&Job) -> usize) -> Held {
    let mut held = Held { slots: vec![vec![0.0; n]; COLOURS + 1], unknown: 0, varied: 0 };
    let part = (axis.to - axis.from).max(1.0) / n.max(1) as f64;
    for job in jobs {
        let end = if job.state.live() { Some(now) } else { job.released };
        // One that never started holds nothing, and one that borrows reserves no CPU.
        let Some(start) = job.held_from() else { continue };
        let (Some(end), Some(Bounds { cpu, .. })) = (end, job.bounds) else {
            held.unknown += 1;
            continue;
        };
        held.varied += usize::from(cpu.varied() && !job.borrows);
        let cpu = job.reserved.as_ref().map_or(cpu.least, |reserved| reserved.cpu.min(cpu.least));
        let sums = &mut held.slots[slot(job).min(COLOURS)];
        fill(sums, ((start - axis.from) / part, (end - axis.from) / part), f64::from(cpu));
    }
    held
}

/// Adds `value` to the parts from `a` to `b`, in units of parts, to each as much as it covers of it.
fn fill(sums: &mut [f64], (a, b): (f64, f64), value: f64) {
    let (a, b) = (a.max(0.0), b.min(sums.len() as f64));
    if b <= a {
        return;
    }
    // Checked: between 0 and the number of parts.
    let first = a as usize;
    for (i, sum) in sums.iter_mut().enumerate().skip(first).take_while(|(i, _)| (*i as f64) < b) {
        let covered = b.min(i as f64 + 1.0) - a.max(i as f64);
        *sum += value * covered;
    }
}

impl Held {
    /// Each colour as one path of steps on top of those before it, for a box of `width` by `height` that is
    /// `most` high. None for a colour without a job.
    pub fn areas(&self, width: f64, height: f64, most: f64) -> Vec<(usize, String)> {
        let n = self.slots.first().map_or(0, Vec::len);
        let mut base = vec![0.0; n];
        let mut areas = Vec::new();
        for (slot, sums) in self.slots.iter().enumerate().filter(|(_, sums)| sums.iter().any(|v| *v > 0.0)) {
            let top: Vec<f64> = base.iter().zip(sums).map(|(a, b)| a + b).collect();
            areas.push((slot, area(&base, &top, width, |v| height - (v / most.max(1.0)).min(1.0) * height)));
            base = top;
        }
        areas
    }

    /// What makes the sums lower than what was reserved; `queue` says whether the jobs of now are known.
    pub fn lacks(&self, queue: bool) -> Option<String> {
        let unknown = (self.unknown > 0).then(|| format!("{} left out, share or times not known", count(self.unknown, "job")));
        let varied = (self.varied > 0).then(|| format!("{} whose share changed, counted with the fewest CPUs held", count(self.varied, "job")));
        let live = (!queue).then(|| "without the jobs that run now".to_owned());
        let all: Vec<_> = [live, unknown, varied].into_iter().flatten().collect();
        (!all.is_empty()).then(|| all.join(" · "))
    }

    pub fn total(&self, part: usize) -> f64 {
        self.slots.iter().filter_map(|sums| sums.get(part)).sum()
    }
}

/// The parts where `top` lies above `base`, each run of them a closed outline.
fn area(base: &[f64], top: &[f64], width: f64, y: impl Fn(f64) -> f64) -> String {
    let step = width / base.len().max(1) as f64;
    let mut path = String::new();
    let mut from = 0;
    while let Some(start) = (from..top.len()).find(|&i| top[i] > base[i]) {
        let end = (start..top.len()).find(|&i| top[i] <= base[i]).unwrap_or(top.len());
        _ = write!(path, "M{:.1} {:.1}", start as f64 * step, y(base[start]));
        for (i, v) in top.iter().enumerate().take(end).skip(start) {
            _ = write!(path, "V{:.1}H{:.1}", y(*v), (i + 1) as f64 * step);
        }
        for i in (start..end).rev() {
            _ = write!(path, "V{:.1}H{:.1}", y(base[i]), i as f64 * step);
        }
        path.push('z');
        from = end;
    }
    path
}

#[cfg(test)]
mod tests {
    use super::super::tests::{LIVE, finished, ran};
    use super::super::{Share, parse};
    use super::*;

    const AXIS: Axis = Axis { from: 0.0, to: 1000.0, width: 1000.0 };

    fn jobs(of: &[(u64, u64)]) -> Vec<Arc<Job>> {
        (1..).zip(of).map(|(ticket, &(start, end))| Arc::new(ran(ticket, start, end, 2, 1))).collect()
    }

    #[test]
    fn jobs_at_the_same_time_take_lanes_and_a_free_one_is_taken_again() {
        let rows = rows(&jobs(&[(100, 300), (200, 500), (400, 600)]), By::Repo, AXIS, 1000.0);
        let lanes: Vec<_> = rows[0].bars.iter().map(|bar| (bar.job.ticket.unwrap(), bar.lane)).collect();
        assert_eq!((rows.len(), rows[0].lanes, lanes), (1, 2, vec![(1, 0), (2, 1), (3, 0)]));
        assert_eq!((rows[0].bars[0].wait, rows[0].bars[0].run, rows[0].bars[0].end), (90.0, 100.0, 300.0));
    }

    /// The edges of the axis cut a bar; what lies outside has none; the shortest one can still be seen.
    #[test]
    fn bars_stay_on_the_axis() {
        let axis = Axis { from: 1000.0, to: 2000.0, width: 100.0 };
        let rows = rows(&jobs(&[(1, 900), (500, 1500), (1999, 2000), (2500, 2600)]), By::Repo, axis, 2600.0);
        let bars: Vec<_> = rows[0].bars.iter().map(|bar| (bar.job.ticket.unwrap(), bar.run, bar.end)).collect();
        assert_eq!(bars, [(2, 0.0, 50.0), (3, 97.0, 100.0)]);
    }

    /// A job that runs now has no bar on a day that is over.
    #[test]
    fn only_jobs_with_a_bar_are_named_as_drawn() {
        let (machine, _) = parse(LIVE).unwrap();
        let day = Axis { from: 0.0, to: 9_000.0, width: 100.0 };
        let named = drawn(&rows(&machine.queue.jobs, By::Drone, day, 100_000.0));
        assert_eq!(named.iter().map(|job| job.ticket.unwrap()).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn a_row_is_a_few_paths_and_finds_the_job_under_the_pointer() {
        let mut all = jobs(&[(100, 300), (200, 500)]);
        all.push(Arc::new(finished(
            r#"{"ms":900,"ticket":7,"repo":"shop","queued_ms":600,"started_ms":700,"ended_ms":800,"released_ms":900,"exit":2,"outcome":"finished"}"#,
        )));
        // 200 ms are no left over time worth a mark; seconds are.
        let slow = Axis { from: 0.0, to: 1e6, width: 1000.0 };
        all.push(Arc::new(finished(
            r#"{"ms":900000,"ticket":8,"repo":"shop","started_ms":100000,"ended_ms":500000,"released_ms":900000,"exit":0,"outcome":"finished"}"#,
        )));
        let row = &rows(&all[..3], By::Repo, AXIS, 1000.0)[0];
        let paths = paths(row, 9, |_| 0);
        assert_eq!((paths.colours.len(), paths.left.as_str()), (1, ""));
        assert!(paths.failed.contains("M701.0 0H899.0") && paths.colours[0].1.contains("M600.0 0H700.0"), "{paths:?}");
        assert_eq!(hit(row, 250.0, 5.0).unwrap().ticket, Some(1));
        assert_eq!(hit(row, 250.0, LANE + 1.0).unwrap().ticket, Some(2));
        assert!(hit(row, 550.0, 5.0).is_none());
        let row = &rows(&all[3..], By::Repo, slow, 1e6)[0];
        assert_eq!(super::paths(row, 9, |_| 0).left, "M500.0 0H900.0v16H500.0z");
        assert_eq!(super::paths(row, 0, |_| 0), Paths::default(), "a lane that is not shown is not drawn");
    }

    #[test]
    fn a_label_is_drawn_only_where_it_fits() {
        let rows = rows(&jobs(&[(100, 200), (300, 320)]), By::Repo, AXIS, 1000.0);
        assert_eq!(labels(&rows[0], 9), [(100.0, 0, "unit".to_owned())]);
    }

    #[test]
    fn ticks_are_round_local_times() {
        let hour = 3_600_000.0;
        let axis = Axis { from: 0.25 * hour, to: 1.25 * hour, width: 900.0 };
        assert_eq!(ticks(axis, 5, 0.0), [0.25, 0.5, 0.75, 1.0, 1.25].map(|h| h * hour));
        // A zone half an hour ahead: its full hours.
        let day = Axis { from: 0.0, to: 24.0 * hour, width: 900.0 };
        assert_eq!(ticks(day, 4, 0.5 * hour), [5.5, 11.5, 17.5, 23.5].map(|h| h * hour));
        assert!(ticks(Axis { from: 0.0, to: 40.0 * 24.0 * hour, width: 1.0 }, 6, 0.0).len() <= 7);
    }

    #[test]
    fn reserved_cpus_are_averaged_over_each_part_and_stacked() {
        let mut all = jobs(&[(0, 500), (250, 1000)]);
        all.push(Arc::new(finished(r#"{"ms":900,"started_ms":1,"outcome":"finished"}"#)));
        let held = held(&all, AXIS, 1000.0, 2, |job| usize::from(job.ticket == Some(2)));
        assert_eq!((held.slots[0].clone(), held.slots[1].clone(), held.unknown), (vec![2.0, 0.0], vec![1.0, 2.0], 1));
        assert_eq!((held.total(0), held.total(1)), (3.0, 2.0));
        let areas = held.areas(100.0, 40.0, 4.0);
        assert_eq!(areas[0], (0, "M0.0 40.0V20.0H50.0V40.0H0.0z".to_owned()), "a gap ends the outline");
        assert_eq!(areas[1], (1, "M0.0 20.0V10.0H50.0V20.0H100.0V40.0H50.0V20.0H0.0z".to_owned()));
    }

    /// The chart is never said to be whole when it is not.
    #[test]
    fn what_a_sum_lacks_is_said() {
        let mut changed = ran(1, 0, 1000, 8, 1);
        changed.bounds.as_mut().unwrap().cpu.least = 2;
        let held = held(&[Arc::new(changed), Arc::new(ran(2, 0, 1000, 1, 1))], AXIS, 1000.0, 1, |_| 0);
        assert_eq!((held.total(0), held.varied), (3.0, 1));
        assert!(held.lacks(true).unwrap().starts_with("1 job whose share changed"));
        assert!(held.lacks(false).unwrap().starts_with("without the jobs that run now · 1 job"));
        assert_eq!(Held { slots: Vec::new(), unknown: 0, varied: 0 }.lacks(true), None);
    }

    #[test]
    fn a_borrowed_cpu_is_not_a_reserved_one() {
        let ended = finished(
            r#"{"ms":1000,"started_ms":0,"ended_ms":1000,"released_ms":1000,"share":{"cpu":2,"memory_mib":1},"borrowed_ms":500,"outcome":"finished"}"#,
        );
        let live = finished(r#"{"phase":"running","started_ms":0,"cpu":3,"memory_mib":1,"borrows":true,"reserved":{"cpu":0,"cpu_ids":[],"memory_mib":1}}"#);
        let held = held(&[Arc::new(ended), Arc::new(live)], AXIS, 1000.0, 2, |_| 0);
        assert_eq!((held.slots[0].clone(), held.unknown), (vec![0.0, 2.0], 0));
    }

    #[test]
    fn live_jobs_reach_up_to_now() {
        let (machine, _) = parse(LIVE).unwrap();
        let axis = Axis { from: 0.0, to: 100_000.0, width: 100.0 };
        let rows = rows(&machine.queue.jobs, By::Job, axis, 100_000.0);
        let bar = |ticket| rows.iter().flat_map(|row| &row.bars).find(|bar| bar.job.ticket == Some(ticket)).unwrap();
        assert_eq!((bar(1).run, bar(1).left, bar(1).end), (20.0, 100.0, 100.0));
        assert_eq!((bar(3).wait, bar(3).run, bar(3).end), (40.0, 97.0, 100.0), "waiting: no running part is drawn");
        assert_eq!(bar(2).left, bar(2).run, "left over: striped as a whole");
        assert_eq!(held(&machine.queue.jobs, axis, 100_000.0, 1, |_| 9).slots[COLOURS], [10.0 * 0.8 + 4.0 * 0.999_98]);
        assert_eq!(machine.queue.jobs[1].share, Some(Share { cpu: 4, memory_mib: 6144 }));
    }

    /// The most the server lists, in one row: no node per job.
    #[test]
    fn a_thousand_jobs_are_still_a_few_paths() {
        let many: Vec<_> = (0..1000).map(|i| (i, i + 40)).collect();
        let all = jobs(&many);
        let rows = rows(&all, By::Drone, AXIS, 1000.0);
        assert!(rows.iter().all(|row| paths(row, usize::MAX, |_| 0).colours.len() == 1));
    }
}
