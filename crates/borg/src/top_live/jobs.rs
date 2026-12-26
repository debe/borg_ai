//! The local jobs on `borg top`: a section of the live screen, a screen of their own (`j`), and the printed
//! one. Pure over the scheduler's `Board`; each is O(jobs) at most, and scrolling O(lines shown).

use super::keys::Scroll;
use super::{Ln, Size, St};
use crate::schedule::{Board, Meter, Past};
use crate::top::MESSAGE_CHARS;

/// Display: the columns of a resource bar where there is room, and the fewest that still say something.
const BAR: usize = 15;
const BAR_MIN: usize = 5;
/// Display: the columns between two resources on one line.
const GAP: usize = 4;
/// Display: the live screen gives the jobs one line in this many, and never fewer than `ROWS_MIN`.
const ROWS_SHARE: usize = 3;
const ROWS_MIN: usize = 3;
/// Display: the keys of the jobs-only screen, and with those that scroll, the longest that fits first.
const KEYS_BACK: &str = "j back  q quit";
const KEYS_SCROLL: [&str; 3] = ["↑/↓ PgUp/PgDn Home/End  j back  q quit", "↑/↓  j back  q quit", KEYS_BACK];

/// The columns of a bar when `meters` share a line of `w`; 0 when none worth showing fits.
fn bar_width(meters: &[Meter], w: usize) -> usize {
    let text: usize = meters.iter().map(|m| m.name.len() + m.text.chars().count() + 3).sum();
    let room = w.saturating_sub(text + GAP * meters.len().saturating_sub(1)) / meters.len().max(1);
    if room < BAR_MIN { 0 } else { room.min(BAR) }
}

/// The columns of `bar` to fill: none only for nothing reserved, all only for everything.
fn filled(reserved: u64, all: u64, bar: usize) -> usize {
    if reserved == 0 || bar == 0 {
        return 0;
    }
    if reserved >= all {
        return bar;
    }
    let part = u128::from(reserved) * bar as u128 / u128::from(all);
    usize::try_from(part).unwrap_or(bar).clamp(1, bar - 1)
}

fn meter(line: Ln, m: &Meter, bar: usize) -> Ln {
    let line = line.add(St::Bold, m.name);
    let line = match m.share.filter(|_| bar > 0) {
        Some((reserved, all)) => {
            let full = filled(reserved, all, bar);
            line.add(St::Plain, " ").add(St::Green, "█".repeat(full)).add(St::Dim, "░".repeat(bar - full))
        }
        None => line,
    };
    line.add(St::Plain, format!("  {}", m.text))
}

/// The resources on one line when their bars fit beside each other, else on a line each.
fn resources(meters: &[Meter], w: usize) -> Vec<Ln> {
    let beside = bar_width(meters, w);
    if beside > 0 {
        let line = meters.iter().enumerate().fold(Ln::default(), |line, (i, m)| {
            let line = if i > 0 { line.add(St::Plain, " ".repeat(GAP)) } else { line };
            meter(line, m, beside)
        });
        return vec![line];
    }
    let own = meters.iter().map(|m| bar_width(std::slice::from_ref(m), w)).min().unwrap_or(0);
    meters.iter().map(|m| meter(Ln::default(), m, own)).collect()
}

/// The count, then the resources.
fn head(jobs: &Board, w: usize) -> Vec<Ln> {
    let mut lines = vec![Ln::default().add(St::Bold, jobs.title.as_str())];
    lines.extend(jobs.meters.iter().flat_map(|meters| resources(meters, w)));
    lines
}

fn rows(lines: &[String]) -> impl Iterator<Item = Ln> + '_ {
    lines.iter().map(|job| Ln::default().add(St::Plain, job.as_str()))
}

/// The jobs between the `above` lines already on a screen of `size` and the collectives: as many as their
/// share of it holds, then how many more there are. A line saying "+1 more" would take the place of that
/// one, so it is shown instead. A short window gives up the resources first, then jobs, which it counts.
pub(super) fn section(jobs: &Board, above: usize, size: Size) -> Vec<Ln> {
    let (w, h) = size;
    let n = jobs.lines.len();
    let left = h.saturating_sub(above);
    // The title and the line counting the rest keep their place.
    let room = (h / ROWS_SHARE).max(ROWS_MIN).min(left.saturating_sub(2));
    let shown = if n <= room + 1 { n } else { room };
    let mut lines = head(jobs, w);
    lines.truncate(left.saturating_sub(shown + usize::from(n > shown)).max(1));
    lines.extend(rows(&jobs.lines).take(shown));
    if n > shown {
        lines.push(Ln::default().add(St::Dim, format!("+{} more  j all jobs", n - shown)));
    }
    lines
}

/// Every job as text, as wide as it is: nothing without one.
pub(crate) fn printed(jobs: &Board) -> Vec<String> {
    if !jobs.has_news() {
        return Vec::new();
    }
    head(jobs, MESSAGE_CHARS).into_iter().chain(rows(&jobs.lines)).map(|line| line.render(usize::MAX, false)).collect()
}

/// What the jobs-only screen scrolls through: the live jobs, then the finished ones.
fn list<'a>(jobs: &'a Board, past: &'a Past) -> Vec<(St, &'a str)> {
    let (finished, unreadable) = match past {
        Past::Missing => (&[][..], None),
        Past::Unreadable => (&[][..], Some((St::Yellow, "finished jobs cannot be read: jobs.jsonl"))),
        Past::Shown(lines) => (lines.as_slice(), None),
    };
    let live = jobs.lines.iter().map(|job| (St::Plain, job.as_str()));
    live.chain(finished.iter().map(|job| (St::Dim, job.as_str()))).chain(unreadable).collect()
}

/// Where the jobs-only screen stands. `screen` keeps it within the jobs there are.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Place {
    /// The first job shown.
    top: usize,
    /// How many the last frame had room for: a page.
    page: usize,
}

impl Place {
    pub fn scroll(&mut self, by: Scroll) {
        self.top = match by {
            Scroll::Up => self.top.saturating_sub(1),
            Scroll::Down => self.top.saturating_add(1),
            Scroll::PageUp => self.top.saturating_sub(self.page),
            Scroll::PageDown => self.top.saturating_add(self.page),
            Scroll::Home => 0,
            Scroll::End => usize::MAX,
        };
    }

    /// All jobs on a screen of their own, then the finished ones, dimmed, in the same list. `error` (what
    /// keeps the collectives from showing) comes first and the keys last. A short window gives up the lines above the jobs before the jobs, then the keys.
    pub fn screen(&mut self, jobs: &Board, past: &Past, error: Option<&str>, size: Size, color: bool) -> Vec<String> {
        let (w, h) = size;
        let list = list(jobs, past);
        let n = list.len();
        let foot = usize::from(h > 1);
        let mut lines: Vec<Ln> = error.map(|e| Ln::default().add(St::Yellow, e)).into_iter().chain(head(jobs, w)).collect();
        lines.truncate(h.saturating_sub(1 + foot));
        self.page = h.saturating_sub(lines.len() + foot);
        self.top = self.top.min(n.saturating_sub(self.page));
        lines.extend(list.iter().skip(self.top).take(self.page).map(|&(style, job)| Ln::default().add(style, job)));
        if n == 0 && jobs.meters.is_some() {
            let none = if *past == Past::Missing { "no local jobs, and none recorded yet" } else { "no local jobs" };
            lines.push(Ln::default().add(St::Dim, none));
        }
        if foot > 0 {
            lines.push(self.keys(n, w));
        }
        lines.iter().map(|line| line.render(w, color)).collect()
    }

    /// Which jobs show, when not all do, and as many keys as `w` has room for: the way back goes last.
    fn keys(&self, n: usize, w: usize) -> Ln {
        if n <= self.page {
            return Ln::default().add(St::Dim, KEYS_BACK);
        }
        let last = (self.top + self.page).min(n);
        let at = Ln::default().add(St::Bold, format!("{}-{last} of {n}  ", self.top + 1));
        let room = w.saturating_sub(at.len());
        let keys = KEYS_SCROLL.into_iter().find(|keys| keys.chars().count() <= room).unwrap_or("j back");
        at.add(St::Dim, keys)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// `n` jobs on 8 CPUs, 6 of them reserved, and 32 GB, 4 of them reserved.
    pub fn board(n: usize) -> Board {
        let meter = |name, share, text: &str| Meter { name, share: Some(share), text: text.into() };
        Board {
            title: format!("LOCAL JOBS  {n} running  0 waiting"),
            meters: Some([meter("CPU", (6, 8), "6 of 8 reserved · load 7.7"), meter("MEM", (4096, 32_768), "4.0 GB of 32.0 GB reserved · 20.0 GB available")]),
            lines: (1..=n).map(|i| format!("J{i} running  4m12s  2 CPU  1.0 GB  widgets · claude  {}", "make test ".repeat(6))).collect(),
        }
    }

    fn collapsed(n: usize, size: Size) -> Vec<String> {
        crate::top_live::frame(&[], (None, Some(&board(n))), 0, size, false).0
    }

    /// The tickets of the job lines among `lines`.
    fn tickets(lines: &[String]) -> Vec<usize> {
        lines.iter().filter_map(|l| l.strip_prefix('J')?.split(' ').next()?.trim_end_matches('…').parse().ok()).collect()
    }

    fn upto(n: usize) -> Vec<usize> {
        (1..=n).collect()
    }

    #[test]
    fn the_screen_gives_the_jobs_a_third_and_counts_the_rest() {
        assert_eq!(collapsed(0, (100, 30)), crate::top_live::frame(&[], (None, None), 0, (100, 30), false).0, "no jobs: no bars, no key");
        for (n, h, shown) in [(1, 30, 1), (3, 30, 3), (11, 30, 11), (14, 30, 10), (256, 30, 10), (256, 60, 20), (14, 9, 3), (4, 9, 4), (5, 9, 3), (5, 6, 3)] {
            let lines = collapsed(n, (120, h));
            assert_eq!(tickets(&lines), upto(shown), "{n} jobs in {h} lines: {lines:#?}");
            let more = lines.iter().filter(|l| l.contains(" more")).collect::<Vec<_>>();
            let expected = if n > shown { vec![format!("+{} more  j all jobs", n - shown)] } else { vec![] };
            assert_eq!(more, expected.iter().collect::<Vec<_>>(), "{n} jobs in {h} lines");
            assert!(lines[0].ends_with("j all jobs  q quit") && lines[1].starts_with("LOCAL JOBS  "), "{lines:#?}");
        }
    }

    #[test]
    fn a_short_window_gives_up_the_bars_before_the_jobs() {
        let bars = |n, h| collapsed(n, (120, h)).iter().filter(|l| l.starts_with("CPU ")).count();
        assert_eq!([bars(5, 7), bars(5, 6), bars(3, 6), bars(3, 5), bars(1, 4)], [1, 0, 1, 0, 1]);
    }

    #[test]
    fn jobs_a_short_window_leaves_out_are_counted_under_a_notice_or_an_error_too() {
        for w in [120, 90] {
            for (n, h) in [4, 5, 14, 256].into_iter().flat_map(|n| (4..24).map(move |h| (n, h))) {
                let b = board(n);
                let plain = collapsed(n, (w, h));
                let noticed = crate::top_live::frame(&[], (Some("borg 9.0.0 is released"), Some(&b)), 0, (w, h), false).0;
                let failed = crate::top_live::error_frame("borg top: broken", Some(&b), (w, h), false);
                for lines in [&plain, &noticed, &failed] {
                    let shown = tickets(lines).len();
                    let more = format!("+{} more  j all jobs", n - shown);
                    assert!(lines.len() <= h && (shown == n || lines.contains(&more)), "{n} jobs in {w}x{h}: {lines:#?}");
                    assert_ne!(n - shown, 1, "{lines:#?}");
                    assert!(shown >= ROWS_MIN || !lines.iter().any(|l| l.starts_with("CPU ")), "bars go before jobs: {lines:#?}");
                }
                assert!(h < 7 || tickets(&noticed).len() >= ROWS_MIN, "{noticed:#?}");
            }
        }
    }

    #[test]
    fn a_narrow_window_keeps_the_way_back_and_drops_the_scroll_keys() {
        let foot = |n, w| Place::default().screen(&board(n), &Past::Missing, None, (w, 10), false).pop().unwrap();
        assert_eq!(foot(14, 49), "1-6 of 14  ↑/↓ PgUp/PgDn Home/End  j back  q quit");
        assert_eq!([foot(14, 48), foot(14, 30)], ["1-6 of 14  ↑/↓  j back  q quit"; 2]);
        assert_eq!([foot(14, 29), foot(14, 25)], ["1-6 of 14  j back  q quit"; 2]);
        assert_eq!([foot(14, 24), foot(14, 17)], ["1-6 of 14  j back"; 2]);
        assert_eq!(foot(3, 14), "j back  q quit");
    }

    #[test]
    fn bars_shrink_then_drop_and_no_line_is_wider_than_the_window() {
        let shown = |w| resources(board(1).meters.as_ref().unwrap(), w).iter().map(|l| l.render(w, false)).collect::<Vec<_>>();
        let bars = |w| shown(w).iter().map(|l| l.chars().filter(|c| "█░".contains(*c)).count()).collect::<Vec<_>>();
        assert_eq!(shown(120), ["CPU ███████████░░░░  6 of 8 reserved · load 7.7    MEM █░░░░░░░░░░░░░░  4.0 GB of 32.0 GB reserved · 20.0 GB available"]);
        assert_eq!((bars(98), bars(97)), (vec![10], vec![15, 15]), "beside each other, then on a line each");
        assert_eq!((bars(60), bars(57), bars(56)), (vec![8, 8], vec![5, 5], vec![0, 0]));
        assert_eq!(shown(56)[0], "CPU  6 of 8 reserved · load 7.7");
        for w in 0..130 {
            for h in [1, 2, 3, 5, 24] {
                let (section, alone) = (collapsed(14, (w, h)), Place::default().screen(&board(14), &Past::Missing, Some("borg top: broken"), (w, h), false));
                for lines in [&section, &alone] {
                    assert!(lines.len() <= h && lines.iter().all(|l| l.chars().count() <= w), "{w}x{h}: {lines:#?}");
                }
            }
        }
    }

    #[test]
    fn a_bar_is_empty_or_full_only_when_the_resource_is() {
        assert_eq!([filled(0, 8, 10), filled(1, 800, 10), filled(799, 800, 10), filled(8, 8, 10), filled(9, 8, 10), filled(1, 0, 10)], [0, 1, 9, 10, 10, 10]);
        let unknown = Meter { name: "CPU", share: None, text: "2 of - reserved · load -".into() };
        assert_eq!(meter(Ln::default(), &unknown, 9).render(80, false), "CPU  2 of - reserved · load -");
    }

    #[test]
    fn the_jobs_screen_reaches_every_job_and_says_where_it_is() {
        for n in [0, 1, 3, 14, 256] {
            for h in [1, 2, 3, 4, 10, 24] {
                let (mut place, mut seen) = (Place::default(), Vec::new());
                for _ in 0..=n {
                    let lines = place.screen(&board(n), &Past::Missing, None, (120, h), false);
                    let shown = tickets(&lines);
                    if n > shown.len() && h > 1 {
                        let (first, last) = (shown[0], shown[shown.len() - 1]);
                        assert!(lines[h - 1].starts_with(&format!("{first}-{last} of {n}  ↑/↓ ")), "{n} in {h}: {lines:#?}");
                    }
                    assert!(h == 1 || lines.last().unwrap().ends_with("j back  q quit"), "{lines:#?}");
                    seen.extend(shown);
                    place.scroll(Scroll::PageDown);
                }
                seen.sort_unstable();
                seen.dedup();
                assert_eq!(seen, upto(n), "{n} jobs in {h} lines");
            }
        }
        let empty = Place::default().screen(&board(0), &Past::Missing, None, (120, 24), false);
        assert_eq!(empty[2..], ["no local jobs, and none recorded yet", "j back  q quit"]);
    }

    #[test]
    fn scrolling_stops_at_both_ends_and_follows_a_shorter_list_or_a_larger_window() {
        let mut place = Place::default();
        // 14 lines: the count, the resources and the keys leave 11 jobs.
        let mut at = |n, h, by: &[Scroll]| {
            by.iter().for_each(|&by| place.scroll(by));
            let shown = tickets(&place.screen(&board(n), &Past::Missing, None, (120, h), false));
            (shown.first().copied(), shown.len())
        };
        assert_eq!(at(37, 14, &[Scroll::Up]), (Some(1), 11));
        assert_eq!(at(37, 14, &[Scroll::Down, Scroll::Down]), (Some(3), 11));
        assert_eq!(at(37, 14, &[Scroll::PageDown]), (Some(14), 11));
        assert_eq!(at(37, 14, &[Scroll::PageUp, Scroll::Up]), (Some(2), 11));
        assert_eq!(at(37, 14, &[Scroll::End]), (Some(27), 11));
        assert_eq!(at(37, 14, &[Scroll::Down]), (Some(27), 11), "nothing past the last");
        assert_eq!(at(37, 14, &[Scroll::Up]), (Some(26), 11), "and the way back starts at once");
        assert_eq!(at(20, 14, &[]), (Some(10), 11), "jobs ended");
        assert_eq!(at(20, 21, &[]), (Some(3), 18), "the window grew");
        assert_eq!(at(5, 21, &[]), (Some(1), 5));
        assert_eq!(at(37, 14, &[Scroll::End, Scroll::Home]), (Some(1), 11));
    }

    #[test]
    fn a_queue_that_cannot_be_read_says_so_on_every_screen() {
        let broken = Board { title: "LOCAL JOBS unavailable".into(), meters: None, lines: Vec::new() };
        assert_eq!(printed(&broken), ["LOCAL JOBS unavailable"]);
        assert_eq!(crate::top_live::frame(&[], (None, Some(&broken)), 0, (80, 24), false).0[1], "LOCAL JOBS unavailable");
        assert_eq!(Place::default().screen(&broken, &Past::Missing, None, (80, 24), false), ["LOCAL JOBS unavailable", "j back  q quit"]);
        assert!(printed(&board(0)).is_empty());
        assert_eq!(printed(&board(256)).len(), 258, "the printed screen leaves none out");
    }

    /// The finished jobs, dimmed, continue the live ones: one list, one position, the same head.
    #[test]
    fn finished_jobs_scroll_below_the_live_ones() {
        let past = Past::Shown((1..=5).rev().map(|i| format!("F{i} finished 1m ago")).collect());
        let mut place = Place::default();
        let first = place.screen(&board(2), &past, None, (120, 7), false);
        assert_eq!(first[..2], Place::default().screen(&board(2), &Past::Missing, None, (120, 7), false)[..2], "counts and bars are the live jobs'");
        assert!(first[2].starts_with("J1 ") && first[3].starts_with("J2 "), "{first:#?}");
        assert_eq!(first[4..6], ["F5 finished 1m ago", "F4 finished 1m ago"]);
        assert!(first[6].starts_with("1-4 of 7  "), "{first:#?}");
        place.scroll(Scroll::End);
        let last = place.screen(&board(2), &past, None, (120, 7), true);
        assert_eq!(last[5], "\x1b[2mF1 finished 1m ago\x1b[0m");
        assert!(last[6].contains("4-7 of 7"), "{last:#?}");

        let alone = Place::default().screen(&board(0), &past, None, (120, 24), false);
        assert_eq!(alone[2..4], ["F5 finished 1m ago", "F4 finished 1m ago"]);
        assert_eq!(alone.len(), 8, "{alone:#?}");
    }

    #[test]
    fn missing_unreadable_and_empty_finished_jobs_differ() {
        let shown = |n, past: Past| Place::default().screen(&board(n), &past, None, (120, 24), false)[2..].to_vec();
        assert_eq!(shown(0, Past::Shown(Vec::new())), ["no local jobs", "j back  q quit"]);
        assert_eq!(shown(0, Past::Missing), ["no local jobs, and none recorded yet", "j back  q quit"]);
        assert_eq!(shown(0, Past::Unreadable), ["finished jobs cannot be read: jobs.jsonl", "j back  q quit"]);
        let live = shown(1, Past::Unreadable);
        assert!(live[0].starts_with("J1 ") && live[1].starts_with("finished jobs cannot"), "{live:#?}");
    }
}
