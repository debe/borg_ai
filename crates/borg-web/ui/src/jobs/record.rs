//! The finished jobs of a stretch of time without a gap, up to the last answer: what the Cube plays again. Every
//! answer that meets the stretch makes it longer, whatever it was asked for, so nothing is asked for twice.

use std::sync::Arc;

use super::{Job, Past};

/// Guard: the finished jobs held, about 6 MB: a week of a machine that runs one a minute. What is older is let go.
const MOST: usize = 10_000;

/// Every job that ended from `from` on, before `to`.
#[derive(Clone, Debug, Default)]
pub struct Record {
    /// By their end, the oldest first.
    jobs: Vec<Arc<Job>>,
    from: f64,
    to: f64,
    /// Older jobs were let go, so none are asked for.
    full: bool,
}

fn same(a: &Job, b: &Job) -> bool {
    (a.ticket, a.ms, a.queued) == (b.ticket, b.ms, b.queued)
}

impl Record {
    pub fn jobs(&self) -> &[Arc<Job>] {
        &self.jobs
    }

    /// The time it holds; None before the first answer.
    pub fn span(&self) -> Option<(f64, f64)> {
        (self.from < self.to).then_some((self.from, self.to))
    }

    /// The older part still to be asked for, back to `start`.
    pub fn wants(&self, start: f64) -> Option<(f64, f64)> {
        self.span().filter(|(from, _)| !self.full && *from > start).map(|(from, _)| (start, from))
    }

    /// Takes in an answer; whether anything changed that a view of the jobs shows.
    pub fn take(&mut self, answer: &Past) -> bool {
        // More ended than it lists: of the oldest listed millisecond some may be missing.
        let from = answer.complete_from().map_or(answer.from, |edge| edge + 1.0);
        let whole = answer.jobs.iter().rev().filter(|job| job.ms.is_some_and(|ms| ms >= from));
        match self.span() {
            // It lies before the stretch, with a gap between them.
            Some(_) if answer.to < self.from => return false,
            Some((_, to)) if from <= to => {
                let new: Vec<_> = whole.filter(|job| !self.holds(job)).cloned().collect();
                let longer = from < self.from;
                (self.from, self.to) = (self.from.min(from), self.to.max(answer.to));
                if new.is_empty() {
                    return longer;
                }
                self.jobs.extend(new);
                self.jobs.sort_by(|a, b| end(a).total_cmp(&end(b)));
            }
            // The first one, or so many ended that it does not reach back to the stretch.
            _ => *self = Self { jobs: whole.cloned().collect(), from, to: answer.to, full: false },
        }
        self.trim();
        true
    }

    fn holds(&self, job: &Job) -> bool {
        let at = self.jobs.partition_point(|known| end(known) < end(job));
        self.jobs[at..].iter().take_while(|known| known.ms == job.ms).any(|known| same(known, job))
    }

    fn trim(&mut self) {
        let over = self.jobs.len().saturating_sub(MOST);
        if over > 0 {
            self.from = end(&self.jobs[over - 1]) + 1.0;
            self.full = true;
            let from = self.from;
            self.jobs.retain(|job| end(job) >= from);
        }
    }
}

fn end(job: &Job) -> f64 {
    job.ms.unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::super::tests::ran;
    use super::*;

    /// The newest `most` jobs that end in `from..to`, one every ten milliseconds, as the server answers.
    fn answer(from: u64, to: u64, most: usize) -> Past {
        let mut jobs: Vec<_> = (from.div_ceil(10)..to.div_ceil(10)).rev().map(|n| Arc::new(ran(n, 1, n * 10, 1, 1))).collect();
        let omitted = jobs.len().saturating_sub(most);
        jobs.truncate(most);
        Past { from: from as f64, to: to as f64, jobs, omitted, ..Past::default() }
    }

    fn ends(record: &Record) -> Vec<u64> {
        record.jobs().iter().map(|job| job.ticket.unwrap()).collect()
    }

    #[test]
    fn answers_that_meet_make_one_stretch_without_doubles() {
        let mut record = Record::default();
        assert_eq!((record.span(), record.wants(0.0)), (None, None), "nothing is asked for before the first answer");
        assert!(record.take(&answer(100, 150, 9)));
        assert!(
            !record.take(&answer(120, 160, 9).jobs.split_off(1).into_iter().fold(Past { from: 120.0, to: 151.0, ..Past::default() }, |mut past, job| {
                past.jobs.push(job);
                past
            })),
            "all of it is known"
        );
        assert!(record.take(&answer(140, 180, 9)));
        assert_eq!((ends(&record), record.span()), ((10..18).collect(), Some((100.0, 180.0))));
        assert_eq!(record.wants(50.0), Some((50.0, 100.0)));
        assert!(record.take(&answer(50, 100, 9)));
        assert_eq!((ends(&record), record.wants(50.0)), ((5..18).collect(), None));
        assert!(!record.take(&answer(10, 30, 9)), "with a gap between them it is of no use");
        assert_eq!(record.span(), Some((50.0, 180.0)));
    }

    #[test]
    fn an_answer_that_leaves_jobs_out_holds_only_from_its_oldest_on() {
        let mut record = Record::default();
        record.take(&answer(0, 200, 5));
        assert_eq!((ends(&record), record.wants(0.0)), (vec![16, 17, 18, 19], Some((0.0, 151.0))), "15 may have had company");
        record.take(&answer(0, 151, 5));
        assert_eq!(ends(&record)[0], 12);
        // The page was hidden while more jobs ended than one answer lists.
        record.take(&answer(190, 900, 5));
        assert_eq!((ends(&record), record.span()), (vec![86, 87, 88, 89], Some((851.0, 900.0))));
    }

    #[test]
    fn the_oldest_are_let_go_and_not_asked_for_again() {
        let mut record = Record::default();
        let all = MOST as u64 * 10 + 50;
        record.take(&answer(0, all, usize::MAX));
        assert_eq!((record.jobs().len(), ends(&record)[0], record.wants(0.0)), (MOST, 5, None));
    }
}
