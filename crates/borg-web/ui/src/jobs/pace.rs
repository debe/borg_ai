//! When the page asks the server for local jobs, and for what. One request at a time, none while the page is hidden (the
//! view does not call then). A look at the machine is small, since it asks for the finished jobs only from
//! where the last list ended; the whole range is asked for again when jobs ended since.

/// Display: how often the use of live jobs is looked at, ms. It is an average since the look before.
const BUSY_MS: f64 = 5_000.0;
/// Display: with no live job only the load and the free memory change.
const IDLE_MS: f64 = 30_000.0;
/// Guard: the change stream may name the queue many times a second.
const EVENT_MS: f64 = 2_000.0;
/// Display: the first look has no use yet, since it compares two readings.
const SECOND_MS: f64 = 1_000.0;
/// Guard: the lists and sums of a range again, while jobs keep ending. For the most jobs listed it is about 0.6 MB, over 30 days up to 1.2 MB.
const RANGE_MS: f64 = 10_000.0;
const LONG_RANGE_MS: f64 = 60_000.0;
/// Display: a range that ends now moves on, so its oldest jobs leave the sums.
const SLIDE_MS: f64 = 300_000.0;
/// Guard: the pages of older jobs follow each other no closer than this.
const BACK_MS: f64 = 500.0;
/// Guard: a server that does not answer for this long counts as gone.
const PATIENCE_MS: f64 = 20_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// The machine now, and what ended since the list.
    Now,
    /// The range with its sums.
    Range,
    /// Older jobs for the Cube.
    Back,
}

/// What the page knows about its requests. Times are the browser's, ms.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pace {
    /// The request that runs, since when, and its number: an answer to an earlier one is dropped.
    running: Option<f64>,
    asked: Option<Ask>,
    number: u32,
    last: Option<f64>,
    looks: u32,
    /// When the range shown was asked for.
    range: Option<f64>,
    /// Something changed since the last request.
    changed: bool,
    /// The last request got no answer.
    failed: bool,
}

/// What the page shows, as far as the pace depends on it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shown {
    /// Live jobs.
    pub busy: bool,
    /// Jobs ended since the range was asked for.
    pub fresh: bool,
    /// The range is longer than a day.
    pub long: bool,
    /// The range ends in the past.
    pub fixed: bool,
    /// The Cube: no range is shown.
    pub bare: bool,
    /// The Cube has not all the older jobs yet.
    pub back: bool,
}

impl Pace {
    /// The change stream named the scheduler, or the page shows again.
    pub fn changed(&mut self) {
        self.changed = true;
    }

    /// Another range is wanted.
    pub fn range_changed(&mut self) {
        self.range = None;
    }

    /// Gives up a request without an answer. Whether there was one.
    pub fn give_up(&mut self, now: f64) -> bool {
        let late = self.running.is_some_and(|since| now - since > PATIENCE_MS);
        late && self.end(self.number, false)
    }

    /// What to ask for now, if anything.
    pub fn next(&self, now: f64, shown: Shown) -> Option<Ask> {
        if self.running.is_some() {
            return None;
        }
        let Some(last) = self.last else { return Some(Ask::Now) };
        if self.failed && now - last < if self.changed { EVENT_MS } else { BUSY_MS } {
            return None;
        }
        if self.range_due(now, shown) {
            return Some(Ask::Range);
        }
        if now - last >= self.wait(shown) {
            return Some(Ask::Now);
        }
        (shown.back && now - last >= BACK_MS).then_some(Ask::Back)
    }

    fn range_due(&self, now: f64, shown: Shown) -> bool {
        if shown.bare {
            return false;
        }
        let Some(at) = self.range else { return true };
        let again = if shown.long { LONG_RANGE_MS } else { RANGE_MS };
        !shown.fixed && now - at >= if shown.fresh { again } else { SLIDE_MS }
    }

    fn wait(&self, shown: Shown) -> f64 {
        match (self.changed, shown.busy) {
            _ if self.looks == 1 => SECOND_MS,
            (true, _) => EVENT_MS,
            (false, true) => BUSY_MS,
            (false, false) => IDLE_MS,
        }
    }

    /// A request goes out; its number.
    pub fn begin(&mut self, now: f64, ask: Ask) -> u32 {
        self.running = Some(now);
        self.last = Some(now);
        self.changed = false;
        self.asked = Some(ask);
        self.number = self.number.wrapping_add(1);
        match ask {
            Ask::Range => self.range = Some(now),
            Ask::Now => self.looks = self.looks.saturating_add(1),
            Ask::Back => {}
        }
        self.number
    }

    /// Whether the answer to `number`, `good` or none, still counts. A range without one is asked for again.
    pub fn end(&mut self, number: u32, good: bool) -> bool {
        let counts = self.running.is_some() && number == self.number;
        if counts {
            self.running = None;
            self.failed = !good;
            if !good && self.asked == Some(Ask::Range) {
                self.range = None;
            }
        }
        counts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The requests of a minute, a look each second as the page takes it.
    fn minute(pace: &mut Pace, from: u32, shown: Shown, events: bool) -> (usize, usize) {
        let mut asked = Vec::new();
        for s in from..from + 60 {
            let now = f64::from(s) * 1000.0;
            if events {
                pace.changed();
            }
            if let Some(ask) = pace.next(now, shown) {
                let number = pace.begin(now, ask);
                assert!(pace.end(number, true));
                asked.push(ask);
            }
        }
        (asked.iter().filter(|a| **a == Ask::Now).count(), asked.iter().filter(|a| **a == Ask::Range).count())
    }

    #[test]
    fn a_minute_asks_a_bounded_number_of_times() {
        let mut pace = Pace::default();
        minute(&mut pace, 0, Shown::default(), false);
        assert_eq!(minute(&mut pace, 60, Shown::default(), false), (2, 0), "idle");
        assert_eq!(minute(&mut pace, 120, Shown { busy: true, ..Shown::default() }, false), (12, 0), "jobs run");
        let (now, range) = minute(&mut pace, 180, Shown { busy: true, fresh: true, ..Shown::default() }, true);
        assert!(now <= 30 && range <= 6, "jobs start and end all the time: {now} {range}");
        assert!(minute(&mut pace, 240, Shown { busy: true, fresh: true, long: true, ..Shown::default() }, false).1 <= 1);
    }

    fn step(pace: &mut Pace, now: f64, good: bool) -> Option<Ask> {
        let ask = pace.next(now, Shown::default())?;
        let number = pace.begin(now, ask);
        assert!(pace.end(number, good));
        Some(ask)
    }

    #[test]
    fn the_first_look_is_followed_by_the_range_and_a_second_look() {
        let mut pace = Pace::default();
        let asked = [0.0, 1.0, 2.0, 1001.0, 2002.0].map(|now| step(&mut pace, now, true));
        assert_eq!(asked, [Some(Ask::Now), Some(Ask::Range), None, Some(Ask::Now), None]);
        pace.range_changed();
        assert_eq!(step(&mut pace, 2003.0, true), Some(Ask::Range), "another range is asked for at once");
    }

    #[test]
    fn a_server_that_is_gone_is_asked_every_few_seconds() {
        let mut pace = Pace::default();
        assert_eq!([0.0, 1.0].map(|now| step(&mut pace, now, now < 1.0)), [Some(Ask::Now), Some(Ask::Range)]);
        assert_eq!([1000.0, 5001.0, 6000.0, 10_001.0].map(|now| step(&mut pace, now, now > 9e3)), [None, Some(Ask::Range), None, Some(Ask::Range)]);
        assert_eq!(step(&mut pace, 11_002.0, true), Some(Ask::Now), "back: the second look");
    }

    #[test]
    fn one_request_at_a_time_and_a_late_answer_is_dropped() {
        let mut pace = Pace::default();
        let first = pace.begin(0.0, Ask::Now);
        assert_eq!(pace.next(9_000.0, Shown::default()), None);
        assert!(!pace.give_up(20_000.0) && pace.give_up(20_001.0) && !pace.give_up(20_002.0));
        assert!(!pace.end(first, true), "given up");
        let second = pace.begin(21_000.0, Ask::Now);
        assert!(!pace.end(first, true) && pace.end(second, true));
    }

    /// The Cube asks for no range, and for older jobs only while some are missing.
    #[test]
    fn the_cube_asks_for_the_machine_and_then_for_older_jobs() {
        let mut pace = Pace::default();
        let (cube, whole) = (Shown { bare: true, back: true, ..Shown::default() }, Shown { bare: true, ..Shown::default() });
        let mut step = |now: f64, shown: Shown| {
            let ask = pace.next(now, shown)?;
            let number = pace.begin(now, ask);
            pace.end(number, true).then_some(ask)
        };
        assert_eq!([0.0, 1.0, 500.0, 1000.0, 1500.0].map(|now| step(now, cube)), [Some(Ask::Now), None, Some(Ask::Back), Some(Ask::Back), Some(Ask::Back)]);
        assert_eq!([2499.0, 2500.0].map(|now| step(now, whole)), [None, Some(Ask::Now)]);
    }

    #[test]
    fn a_range_in_the_past_is_asked_for_once() {
        let mut pace = Pace::default();
        let shown = Shown { fixed: true, fresh: true, ..Shown::default() };
        assert_eq!(minute(&mut pace, 0, shown, false).1, 1);
        assert_eq!(minute(&mut pace, 600, shown, false).1, 0);
    }
}
