//! This machine's local jobs in the Cube: what its ring shows of them (ring.rs), and what the ticker, the panel and
//! the counters say. Pure, so it is tested natively. All texts a job brings go to the page or the canvas as text.

use std::sync::Arc;

use crate::jobs::replay::{Act, Event, Key, Look, Moment, Placed, Replay, Sums, key};
use crate::jobs::{Bounds, Job, Span, State, Used, cpu_text, lasting, memory, memory_text, waits_for, why};
use crate::ring::{Load, Loads, Seat, Stand};
use crate::scene::{Tone, ix};
use crate::util::trunc;

/// Display: a job's name on the canvas, characters.
const NAME: usize = 18;

/// What the counters say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Line {
    /// Scheduling is off, or nothing is known yet: no counters.
    #[default]
    Nothing,
    Known(Sums),
    /// Why nothing is said.
    Unknown(&'static str),
}

impl Line {
    pub fn of(look: &Look) -> Self {
        match look {
            Look::Nothing => Self::Nothing,
            Look::Known(moment) => Self::Known(moment.sums),
            Look::Unknown(why) => Self::Unknown(why),
        }
    }
}

/// A counter of what is reserved.
pub struct Tile {
    pub said: String,
    pub label: &'static str,
    /// The least reserved, of all there is.
    part: f64,
}

impl Tile {
    /// `labels` for a number that is known, and for one that may have been more.
    fn new(said: String, labels: [&'static str; 2], held: Span<u64>, of: u64) -> Self {
        #[allow(clippy::cast_precision_loss, reason = "a part of a bar's width")]
        let part = if of == 0 { 0.0 } else { (held.least as f64 / of as f64).min(1.0) };
        Self { said, label: labels[usize::from(held.varied())], part }
    }

    /// Of its bar, as CSS.
    pub fn width(&self) -> String {
        format!("width:{:.0}%", self.part * 100.0)
    }
}

pub fn cpus(sums: Sums) -> Tile {
    let Span { least, most, open } = sums.cpu;
    let held = Span { least: least.into(), most: most.into(), open };
    Tile::new(format!("{least} of {}", sums.of_cpu), ["CPUs reserved", "CPUs or more reserved"], held, sums.of_cpu.into())
}

pub fn mib(sums: Sums) -> Tile {
    Tile::new(memory(sums.memory_mib.least), ["memory reserved", "memory or more reserved"], sums.memory_mib, sums.of_mib)
}

/// The first `count` places nobody has, each given once.
fn free(taken: &mut [bool], count: usize) -> Vec<u32> {
    let mut found = Vec::new();
    for (i, taken) in taken.iter_mut().enumerate().filter(|(_, taken)| !**taken).take(count) {
        *taken = true;
        found.push(ix(i));
    }
    found
}

/// The ring for the jobs of a moment; `session` finds a drone. A job whose CPUs are not all known by number, as on a
/// machine that does not bind jobs to CPUs, gets as many free places, and then no place says a number.
pub fn loads(moment: &Moment, session: impl Fn(&str) -> Option<u32>) -> Loads {
    let place = |id: &u32| moment.ids.binary_search(id).ok();
    let mut taken = vec![false; moment.ids.len()];
    let known: Vec<Vec<u32>> = moment.jobs.iter().map(|job| job.cpus.iter().filter_map(place).map(ix).collect()).collect();
    let others: Vec<u32> = moment.taken.iter().filter_map(place).map(ix).collect();
    for i in known.iter().flatten().chain(&others) {
        taken[*i as usize] = true;
    }
    let mut exact = moment.exact;
    let mut add = |mut seats: Vec<u32>, cpu: usize| {
        if cpu > seats.len() {
            exact = false;
            seats.extend(free(&mut taken, cpu - seats.len()));
        }
        seats
    };
    let jobs: Vec<Load> = moment.jobs.iter().zip(known).map(|(job, seats)| load(job, add(seats, held(job)), &session)).collect();
    let of_jobs: usize = jobs.iter().map(|job| job.seats.len()).sum();
    let others = add(others, (moment.sums.cpu.most as usize).saturating_sub(of_jobs));
    Loads { cpus: moment.ids.iter().map(|id| exact.then_some(*id)).collect(), taken: others, spare: moment.spare, unsure: moment.sums.cpu.open, jobs }
}

/// The places it may have, all of them: none of these is a free one for sure.
fn held(job: &Placed) -> usize {
    if matches!(job.stand, Stand::Holds | Stand::LeftOver) { job.cpu.most as usize } else { 0 }
}

fn load(job: &Placed, seats: Vec<u32>, session: &impl Fn(&str) -> Option<u32>) -> Load {
    Load {
        stand: job.stand,
        tone: Tone::job(job.slot),
        session: job.job.session.as_deref().and_then(session),
        seats,
        #[allow(clippy::cast_possible_truncation, reason = "a number of CPUs")]
        used: job.used.map(|used| used as f32),
        name: trunc(job.job.what(), NAME),
    }
}

/// The badge of an event and its colour.
pub fn badge(event: &Event) -> (&'static str, &'static str) {
    match event.act {
        Act::Queued => ("queued", "job"),
        Act::Started => ("started", "job"),
        Act::Ended if event.failed() => (event.job.state.label().1, "veto"),
        Act::Ended => ("finished", "job"),
    }
}

/// The colour of an event's ring on the canvas.
pub fn tone(event: &Event) -> Tone {
    match event.act {
        Act::Ended if event.failed() => Tone::Red,
        Act::Ended => Tone::Bright,
        _ => Tone::job(event.slot),
    }
}

/// What the ticker says of an event.
pub fn line(event: &Event) -> String {
    let job = &event.job;
    let mut said = format!("{} · {}", job.who(), trunc(job.what(), 60));
    let mut add = |text: String| {
        said.push_str(": ");
        said.push_str(&text);
    };
    match event.act {
        Act::Queued => {}
        Act::Started => add(job.share.map_or_else(|| "share not known".to_owned(), |share| format!("{} CPU", share.cpu))),
        Act::Ended => {
            let ran = job.ran(0.0).map_or_else(|| "never started".to_owned(), |ms| format!("ran {}", lasting(ms)));
            add(match job.exit {
                Some(code) if event.failed() => format!("{ran}, exit code {code}"),
                _ => ran,
            });
        }
    }
    said
}

pub type Facts = Vec<(&'static str, String)>;

/// A job in the panel; the first two facts are the hover's: whose it is and how long.
pub struct About {
    pub job: Arc<Job>,
    pub title: String,
    pub facts: Facts,
}

/// What is known of a job at `at`; `live` says that this is now.
pub fn about(replay: &Replay, moment: Option<&Moment>, wanted: &Key, at: f64, live: bool) -> Option<About> {
    let placed = moment.and_then(|moment| moment.jobs.iter().find(|placed| key(&placed.job) == *wanted));
    let job = placed.map(|placed| &placed.job).or_else(|| replay.find(wanted))?.clone();
    let mut facts = vec![("Drone", job.who()), stands(&job, placed, at)];
    let machine = replay.machine().filter(|_| live).map(Arc::as_ref);
    facts.extend(machine.and_then(|machine| waits_for(&job, machine)).map(|why| ("Why", why)));
    let known = if live { Known::Whole } else { Known::of(&job, placed, at) };
    let (cpu, memory) = known.amounts(&job).unzip();
    facts.extend(cpu.map(|cpu| ("CPU", cpu)));
    facts.extend(moment.zip(placed).and_then(|(moment, placed)| on(moment, placed)).map(|ids| ("On CPUs", ids)));
    facts.extend(memory.map(|memory| ("Memory", memory)));
    let notes = if matches!(known, Known::Whole | Known::Share) { why(&job) } else { Vec::new() };
    facts.extend((!notes.is_empty()).then(|| ("Note", notes.join(" "))));
    Some(About { title: job.what().to_owned(), job, facts })
}

/// What of a job's CPUs and memory belongs to the time shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Known {
    /// It was not there yet.
    Nothing,
    /// It waited: what it asked for.
    Request,
    /// It ran and still runs: what it held. The queue has only its use of now.
    Share,
    /// All of it: this is now, or the job is over and its record is about the whole run.
    Whole,
}

impl Known {
    /// Of an earlier time.
    fn of(job: &Job, placed: Option<&Placed>, at: f64) -> Self {
        match placed.map(|placed| placed.stand) {
            Some(Stand::Waits) => Self::Request,
            None if is_ahead(job, at) => Self::Nothing,
            _ if job.state.live() => Self::Share,
            _ => Self::Whole,
        }
    }

    /// The CPUs and the memory in words.
    fn amounts(self, job: &Job) -> Option<(String, String)> {
        match self {
            Self::Nothing => None,
            Self::Request => {
                let asks = Job { share: None, borrows: false, used: Used::default(), ..job.clone() };
                Some((cpu_text(&asks), memory_text(&asks)))
            }
            Self::Share => Some(held_then(job)),
            Self::Whole => Some((cpu_text(job), memory_text(job))),
        }
    }
}

/// What a job that still runs held at an earlier time.
fn held_then(job: &Job) -> (String, String) {
    let Some(Bounds { cpu, memory_mib }) = job.bounds else { return ("share not known".to_owned(), "share not known".to_owned()) };
    let borrows = if job.borrows { "borrows " } else { "" };
    let (cpu, mib) = (cpu.text(|cpu| cpu.to_string()), memory_mib.text(memory));
    (format!("{borrows}{cpu} CPU, use not on record"), format!("{mib}, use not on record"))
}

/// Whether `at` is before the job came.
fn is_ahead(job: &Job, at: f64) -> bool {
    job.queued.or(job.started).is_some_and(|from| from > at)
}

/// How a job stood at `at`, and for how long.
fn stands(job: &Job, placed: Option<&Placed>, at: f64) -> (&'static str, String) {
    let since = |from: Option<f64>| from.map_or_else(|| "not known".to_owned(), |from| lasting((at - from).max(0.0)));
    match placed.map(|placed| placed.stand) {
        Some(Stand::Waits) => ("Waits", since(job.queued)),
        Some(Stand::Holds | Stand::Borrows) => ("Runs", since(job.started)),
        Some(Stand::LeftOver) => {
            ("Left over", job.ended.map_or_else(|| "its command ended".to_owned(), |ms| format!("its command ended {} before", lasting(at - ms))))
        }
        None if is_ahead(job, at) => ("Then", "not there yet".to_owned()),
        // The jobs of this time are not known, and how long this one takes is not either.
        None if job.state.live() => ("Then", "not known".to_owned()),
        None => {
            let word = job.state.label().1;
            let code = job.exit.filter(|_| job.state == State::Failed).map(|code| format!(" with exit code {code}")).unwrap_or_default();
            ("Ran", format!("{} · {word}{code}", job.ran(0.0).map_or_else(|| "never".to_owned(), lasting)))
        }
    }
}

/// The numbers of a job's CPUs. Of an earlier time they are not on record.
fn on(moment: &Moment, placed: &Placed) -> Option<String> {
    if !moment.exact {
        return (held(placed) > 0).then(|| "which ones is not on record".to_owned());
    }
    let ids: Vec<String> = placed.cpus.iter().map(u32::to_string).collect();
    (!ids.is_empty()).then(|| ids.join(", "))
}

/// This machine's CPUs as a whole.
pub fn whole(moment: &Moment) -> Facts {
    let sums = moment.sums;
    let mut facts = vec![
        ("Reserved", format!("{} of {} CPU", sums.cpu.text(|cpu| cpu.to_string()), sums.of_cpu)),
        ("Memory", format!("{} of {}", sums.memory_mib.text(memory), memory(sums.of_mib))),
        ("Jobs", format!("{} running, {} waiting", sums.running, sums.waiting)),
    ];
    if sums.lent > 0 {
        facts.push(("Borrowed", format!("{} CPU more, whichever are idle", sums.lent)));
    }
    if sums.left > 0 {
        facts.push(("Left over", format!("{} ended, processes left", sums.left)));
    }
    if moment.spare > 0 {
        facts.push(("Kept free", format!("{} CPU, for everything else", moment.spare)));
    }
    facts
}

/// What a place without a known job is called.
pub fn seat(seat: &Seat) -> String {
    let name = seat.cpu.map_or_else(|| "A CPU".to_owned(), |id| format!("CPU {id}"));
    let state = match (seat.free, seat.spare) {
        (true, true) => "Borg leaves one free",
        (true, false) if seat.unsure => "free, unless a job held more than is on record",
        (true, false) => "free",
        (false, _) => "reserved, by which job is not known",
    };
    format!("{name} · {state}")
}

/// A job in the list of the machine's jobs.
pub fn entry(placed: &Placed) -> String {
    let word = match placed.stand {
        Stand::Waits => "waits",
        Stand::Holds => "runs",
        Stand::Borrows => "borrows CPUs",
        Stand::LeftOver => "left over",
    };
    format!("{} · {} · {word}", placed.job.what(), placed.job.who())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::parse;
    use crate::jobs::replay::key;
    use crate::jobs::tests::{LIVE, finished, ran};

    fn placed(ticket: u64, stand: Stand, cpus: &[u32], cpu: u32) -> Placed {
        let job = Job { session: Some(format!("s-{ticket}")), label: Some("build".into()), ..ran(ticket, 1000, 5000, cpu, 1) };
        Placed { job: Arc::new(job), stand, slot: 2, cpus: cpus.to_vec(), cpu: Span::just(cpu), memory_mib: Span::just(8), used: Some(0.5) }
    }

    fn moment(ids: &[u32], jobs: Vec<Placed>) -> Moment {
        let cpu = jobs.iter().filter(|job| job.stand == Stand::Holds).map(|job| job.cpu).sum();
        Moment { jobs, ids: ids.to_vec(), exact: true, spare: 1, sums: Sums { cpu, of_cpu: 3, ..Sums::default() }, ..Moment::default() }
    }

    fn seats(moment: &Moment) -> (Vec<Vec<u32>>, Vec<u32>, Vec<Option<u32>>) {
        let loads = loads(moment, |id| (id == "s-1").then_some(7));
        assert_eq!(loads.jobs.first().map(|job| (job.session, job.tone)), Some((Some(7), Tone::Job2)));
        (loads.jobs.into_iter().map(|job| job.seats).collect(), loads.taken, loads.cpus)
    }

    #[test]
    fn a_job_sits_on_the_places_of_its_cpus() {
        let now = moment(&[0, 1, 8, 9], vec![placed(1, Stand::Holds, &[1, 8], 2), placed(2, Stand::Waits, &[], 0), placed(3, Stand::Borrows, &[], 2)]);
        assert_eq!(seats(&now), (vec![vec![1, 2], vec![], vec![]], vec![], vec![Some(0), Some(1), Some(8), Some(9)]));
    }

    /// Never a free place for a reserved CPU, and no number that is a guess.
    #[test]
    fn what_is_reserved_without_a_known_cpu_takes_a_place_without_a_number() {
        let mut now = moment(&[0, 1, 2, 3], vec![placed(1, Stand::Holds, &[1], 2)]);
        assert_eq!(seats(&now), (vec![vec![1, 0]], vec![], vec![None; 4]));
        now.jobs[0].cpu = Span::just(1);
        now.taken = vec![3];
        assert_eq!(seats(&now), (vec![vec![1]], vec![3], vec![Some(0), Some(1), Some(2), Some(3)]));
        now.sums.cpu = Span::just(3);
        assert_eq!(seats(&now).1, [3, 0], "the queue says that one more is reserved");
        now.sums.cpu = Span::just(99);
        assert_eq!(seats(&now).1.len(), 3, "no more than there are");
    }

    #[test]
    fn the_ticker_says_whose_job_what_and_how_it_went() {
        let job = finished(
            r#"{"ms":9000,"ticket":4,"drone":"One · shop","label":"tests","started_ms":1000,"ended_ms":9000,"released_ms":9000,"share":{"cpu":2,"memory_mib":1},"exit":3,"outcome":"finished"}"#,
        );
        let mut event = Event::of(Arc::new(job));
        let said = [Act::Queued, Act::Started, Act::Ended].map(|act| {
            event.act = act;
            (badge(&event).0, line(&event))
        });
        assert_eq!(
            said.each_ref().map(|(badge, line)| (*badge, line.as_str())),
            [("queued", "One · shop · tests"), ("started", "One · shop · tests: 2 CPU"), ("failed", "One · shop · tests: ran 8s, exit code 3")]
        );
        assert_eq!((badge(&event).1, tone(&event)), ("veto", Tone::Red));
    }

    #[test]
    fn a_job_is_told_by_whose_it_is_and_how_long() {
        let now = moment(&[0, 1, 8], vec![placed(1, Stand::Holds, &[1, 8], 2), placed(2, Stand::LeftOver, &[0], 1)]);
        let replay = Replay::default();
        let said = |moment: &Moment, ticket: u64| about(&replay, Some(moment), &(Some(ticket), Some(format!("s-{ticket}"))), 4000.0, false).unwrap();
        let job = said(&now, 1);
        assert_eq!((job.title.as_str(), job.facts[1].clone()), ("build", ("Runs", "3s".to_owned())));
        assert!(job.facts.contains(&("On CPUs", "1, 8".to_owned())), "{:?}", job.facts);
        let then = Moment { exact: false, ..now };
        assert!(said(&then, 1).facts.contains(&("On CPUs", "which ones is not on record".to_owned())));
        let mut later = Replay::default();
        let mut record = crate::jobs::record::Record::default();
        record.take(&crate::jobs::Past { to: 9000.0, jobs: vec![Arc::new(ran(7, 1000, 5000, 1, 1))], ..Default::default() });
        later.take(None, &record, |_| 0);
        let at = |ms: f64| about(&later, None, &(Some(7), Some("s-7".into())), ms, false).unwrap().facts[1].clone();
        assert_eq!([at(10.0), at(8000.0)], [("Then", "not there yet".to_owned()), ("Ran", "4s · finished".to_owned())]);
        assert!(about(&replay, Some(&then), &(Some(9), None), 0.0, false).is_none());
    }

    /// The queue has the use of now only, and a share that was changed since.
    #[test]
    fn a_replay_says_nothing_of_a_live_job_that_is_only_true_now() {
        let raised = LIVE
            .replace(r#""cpu":10,"memory_mib":8192,"reserved""#, r#""cpu":10,"memory_mib":8192,"asked":{"cpu":4,"memory_mib":8192},"reserved""#)
            .replace(r#""smallest":{"cpu":10,"#, r#""smallest":{"cpu":4,"#);
        let (machine, _) = parse(&raised).unwrap();
        let job = key(&machine.queue.jobs[0]);
        let mut record = crate::jobs::record::Record::default();
        record.take(&crate::jobs::Past { from: 5000.0, to: 100_000.0, jobs: vec![Arc::new(ran(9, 12_000, 40_000, 1, 1))], ..Default::default() });
        let mut replay = Replay::default();
        replay.take(Some(Arc::new(machine)), &record, |_| 0);
        let facts = |wanted: &Key, at: Option<f64>| {
            let look = replay.look(at);
            let moment = if let Look::Known(moment) = &look { Some(moment) } else { None };
            let about = about(&replay, moment, wanted, at.unwrap_or(100_000.0), at.is_none()).unwrap();
            about.facts.into_iter().skip(1).filter(|(name, _)| *name != "On CPUs").collect::<Facts>()
        };
        let texts = |facts: &Facts| facts.iter().map(|(name, text)| format!("{name}: {text}")).collect::<Vec<_>>();
        assert_eq!(texts(&facts(&job, Some(15_000.0))), ["Waits: 5s", "CPU: asked 4 CPU", "Memory: asked 8.0 GB"]);
        let ran = texts(&facts(&job, Some(30_000.0)));
        assert_eq!(ran[..3], ["Runs: 10s", "CPU: 4 to 10 CPU, use not on record", "Memory: 8.0 GB, use not on record"]);
        assert_eq!(texts(&facts(&job, Some(7000.0))), ["Then: not there yet"]);
        assert_eq!(texts(&facts(&job, None))[1], "CPU: asked 4 CPU, got 10 CPU, uses 0.3");
        // Nothing is loaded of this time, and the job was there.
        let left = (Some(2), None);
        assert_eq!(texts(&facts(&left, Some(1000.0)))[..2], ["Then: not known", "CPU: 4 CPU, use not on record"]);
        // A job that is over: its record is about the whole run, but not while it waited.
        let over = (Some(9), Some("s-9".to_owned()));
        assert_eq!(texts(&facts(&over, Some(11_995.0)))[1], "CPU: asked 1 CPU");
        assert_eq!(texts(&facts(&over, Some(20_000.0)))[..2], ["Runs: 8s", "CPU: 1 CPU, use not known"]);
    }

    /// More can be borrowed than is reserved, so none is a part of the other.
    #[test]
    fn the_machine_says_what_is_reserved_and_what_is_borrowed_on_top() {
        let mut now = moment(&[0, 1, 2, 3], vec![placed(1, Stand::Holds, &[1], 1)]);
        assert_eq!(whole(&now)[0], ("Reserved", "1 of 3 CPU".to_owned()));
        assert!(whole(&now).iter().all(|(name, _)| *name != "Borrowed"));
        (now.sums.lent, now.sums.cpu, now.sums.memory_mib) = (12, Span { least: 1, most: 3, open: false }, Span { least: 1024, most: 4096, open: false });
        assert_eq!((cpus(now.sums).said.as_str(), cpus(now.sums).label, cpus(now.sums).width()), ("1 of 3", "CPUs or more reserved", "width:33%".into()));
        assert_eq!((mib(now.sums).said.as_str(), mib(now.sums).label, mib(now.sums).width()), ("1.0 GB", "memory or more reserved", "width:0%".into()));
        now.sums.of_mib = 2048;
        let known = Sums { cpu: Span::just(3), memory_mib: Span::just(4096), ..now.sums };
        assert_eq!((cpus(known).label, mib(known).label, mib(known).width()), ("CPUs reserved", "memory reserved", "width:100%".into()));
        let facts = whole(&now);
        assert_eq!([&facts[0].1, &facts[1].1], ["1 to 3 of 3 CPU", "1.0 GB to 4.0 GB of 2.0 GB"]);
        assert!(facts.contains(&("Borrowed", "12 CPU more, whichever are idle".to_owned())), "{facts:?}");
    }

    #[test]
    fn a_free_cpu_says_so() {
        let seat = |free, spare, cpu| super::seat(&Seat { at: 0, job: None, free, spare, unsure: false, cpu });
        assert_eq!([seat(true, false, Some(5)), seat(true, true, None)], ["CPU 5 · free", "A CPU · Borg leaves one free"]);
        assert!(seat(false, false, None).contains("not known"));
        // A job held more CPUs at some time, and nobody wrote down how many.
        let mut then = moment(&[0, 1, 2], vec![placed(1, Stand::Holds, &[0], 1)]);
        assert!(!loads(&then, |_| None).unsure);
        then.sums.cpu.open = true;
        assert!(loads(&then, |_| None).unsure);
        let unsure = super::seat(&Seat { at: 0, job: None, free: true, spare: false, unsure: true, cpu: None });
        assert_eq!(unsure, "A CPU · free, unless a job held more than is on record");
    }
}
