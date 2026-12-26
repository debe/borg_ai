//! Answers about the finished jobs that were given and still hold, so that a page that asks again costs no
//! second sum over a month of jobs.
//!
//! An answer is made of the jobs in its range, what their drones are called and the machine's calendar. The
//! calendar is that of the process's start (clock.rs `local`). The other two are the [`Basis`]: when it is another
//! one, all answers go. A range that ends now moves with every look, so an answer is kept with the times it holds
//! for ([`Span`]): another range that holds the same jobs has the same answer.
//!
//! Memory: at most [`KEPT`] answers, each as long as its JSON: about 0.6 MB for the most jobs one lists, and with a month
//! of sums for the most groups about 1.2 MB, so 5 MB for all.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use serde_json::value::RawValue;

use super::Range;
use crate::schedule::journal::{Name, Record};

/// Guard: the open tab asks in turns for its whole range and for what ended since. Two pages at once are served without a
/// sum.
pub(super) const KEPT: usize = 4;

/// The ranges that hold exactly the jobs of one range: each end may move up to the next job, not past it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Span {
    /// The latest end of a job before the range, and the earliest end in it.
    from: (Option<u64>, u64),
    /// The latest end of a job in the range, and the earliest one after it.
    to: (Option<u64>, u64),
}

impl Span {
    pub fn of(range: Range, times: impl Iterator<Item = u64>) -> Self {
        let mut span = Self { from: (None, u64::MAX), to: (None, u64::MAX) };
        for ms in times {
            if ms < range.from_ms {
                span.from.0 = span.from.0.max(Some(ms));
            } else if ms < range.to_ms {
                span.from.1 = span.from.1.min(ms);
                span.to.0 = span.to.0.max(Some(ms));
            } else {
                span.to.1 = span.to.1.min(ms);
            }
        }
        span
    }

    pub fn holds(self, range: Range) -> bool {
        self.from.0.is_none_or(|before| before < range.from_ms)
            && range.from_ms <= self.from.1
            && self.to.0.is_none_or(|last| last < range.to_ms)
            && range.to_ms <= self.to.1
    }
}

/// What every answer goes by, besides its range.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Basis {
    /// Of the file's content (ledger.rs `version`).
    pub version: u64,
    /// The jobs whose lines are not in the file yet.
    pub waiting: Vec<Record>,
    /// What the drone of a session is called.
    pub labels: HashMap<String, Name>,
}

#[derive(Default)]
pub(super) struct Answers {
    basis: Basis,
    /// The one asked for last is the first.
    kept: VecDeque<(Span, Arc<RawValue>)>,
}

impl Answers {
    /// The basis from now on. Another one than before ends all answers.
    pub fn stand_on(&mut self, basis: Basis) {
        if self.basis != basis {
            self.kept.clear();
            self.basis = basis;
        }
    }

    pub fn basis(&self) -> &Basis {
        &self.basis
    }

    pub fn find(&mut self, range: Range) -> Option<Arc<RawValue>> {
        let at = self.kept.iter().position(|(span, _)| span.holds(range))?;
        let found = self.kept.remove(at)?;
        let answer = found.1.clone();
        self.kept.push_front(found);
        Some(answer)
    }

    pub fn keep(&mut self, span: Span, answer: Arc<RawValue>) {
        self.kept.truncate(KEPT - 1);
        self.kept.push_front((span, answer));
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.kept.len()
    }
}
