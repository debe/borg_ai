//! Diagnostics project only operator fields. In particular, a profile digest and PID never become a
//! display name. Labels were validated again when decoding the snapshot. Who runs a job and what for
//! comes from its live process (describe.rs), one read per job; the lines cost O(jobs).

use std::io;
use std::time::Instant;

use serde_json::{Value, json};

use crate::clock::{ago, lasting};
use crate::top::{LABEL_CHARS, MESSAGE_CHARS, cut};

use super::describe::{Details, Reader};
use super::journal::Line;
use super::platform::BirthClock;
use super::queue::snapshot;
use super::sizing;
use super::used::{Now, Used, Watch};
use super::{Backend, Capacity, Demand, Phase, Row, Spec, Store, identity, limits, platform, run};

fn backend() -> Backend {
    #[cfg(target_os = "linux")]
    if platform::affinity(0).is_ok() {
        return Backend::Affinity;
    }
    Backend::Advisory
}

pub(super) fn estimate(store: &Store, spec: &Spec<'_>, json: bool) -> io::Result<()> {
    let capacity = limits()?.capacity;
    let keys = identity(spec)?;
    let (estimate, size) = sizing::now(store, (&keys.command, keys.kind.as_deref()), spec.hints, capacity)?;
    let d = size.given;
    let expected_ms = estimate.expected_ms;
    if json {
        println!(
            "{}",
            json!({
                "cpu":d.cpu, "memory_mib":d.memory_mib, "requested":size.asked(), "why":size.why(), "expected_ms":expected_ms, "samples":estimate.samples,
                "policy":estimate.policy, "feasible":estimate.feasible, "capacity":capacity, "backend":backend(), "io":estimate.io,
            })
        );
    } else {
        println!(
            "{} CPU {} MiB  {}  samples={} expected_ms={} feasible={}",
            d.cpu,
            d.memory_mib,
            json!(estimate.policy).as_str().unwrap_or_default(),
            estimate.samples,
            json!(expected_ms),
            estimate.feasible
        );
        println!("{}", size.why());
        show_capacity(capacity);
        println!("I/O peak_device_tps={} io_heavy={}", display(&json!(estimate.io.peak_device_tps)), display(&json!(estimate.io.io_heavy)));
    }
    Ok(())
}

fn show_capacity(c: Capacity) {
    println!("capacity: {} CPU {} MiB  available: {}", c.cpu, c.memory_mib, c.available_mib.map_or_else(|| "unavailable".to_owned(), |m| format!("{m} MiB")));
}

fn show_lent(cpu: u32) {
    if cpu > 0 {
        println!("lent: {cpu} CPU that other jobs have reserved and get back at once");
    }
}

fn show_missing(absent: Option<u64>) {
    if let Some(ticket) = absent {
        println!("the queue was lost and J{ticket} has a share but has not entered it again: no job starts until it does or ends");
    }
}

pub(super) fn demand(row: &Row) -> Demand {
    if row.phase == Phase::Waiting { row.request } else { row.grant.current }
}

fn project(row: &Row, details: &Details, io: Value, used: Option<&Used>, now: u64) -> Value {
    let d = demand(row);
    let mut v = json!({
        "ticket":row.ticket, "label":row.label, "cpu":d.cpu, "memory_mib":d.memory_mib, "bypasses":row.bypasses, "phase":row.phase,
        "asked":row.asked, "drone":details.drone, "session":details.session, "dir":details.dir.as_deref().map(|d| d.to_string_lossy()), "command":details.command,
    });
    if row.phase == Phase::Waiting {
        if row.io_hold_until.is_some_and(|end| end > now) {
            v["reason"] = json!("io_pressure");
        }
        return v;
    }
    let grant = &row.grant;
    v["borrows"] = json!(row.lend.borrows());
    v["backend"] = json!(grant.backend);
    v["cpu_ids"] = json!(grant.cpu_ids);
    v["base"] = json!(grant.base);
    v["charged"] = json!(row.charged());
    v["pending"] = json!(row.pending);
    v["live_cpu"] = json!(grant.live_cpu());
    v["live_memory"] = json!(grant.backend.live_memory());
    v["changes"] = json!(row.changes);
    v["last_change"] = json!(row.last_change);
    v["control_drift"] = json!(row.control_drift);
    v["io_stalled"] = json!(row.io_stalled);
    v["io"] = io;
    v["used"] = used_json(used.copied().unwrap_or_default());
    v
}

fn used_json(used: Used) -> Value {
    json!({"cpu_milli": used.cpu_milli, "memory_mib": used.memory_mib})
}

fn state(row: &Row) -> &'static str {
    match row.phase {
        Phase::Waiting => "waiting",
        Phase::Starting => "starting",
        Phase::Running if row.lend.borrows() => "borrows",
        Phase::Running => "running",
        // Its command has ended, and what it left behind has not.
        Phase::Draining => "left over",
    }
}

/// How long a job has waited, or run: since its owner, or its child, started.
fn lasted(row: &Row, clock: Option<BirthClock>) -> String {
    let since = if row.phase == Phase::Waiting { Some(row.owner) } else { row.child };
    clock.zip(since).map_or_else(|| "-".to_owned(), |(clock, process)| lasting(clock.since_ms(process.birth)))
}

/// A grant as a person reads it: `16 MB`, `1.5 GB`.
pub(super) fn memory(mib: u64) -> String {
    // Derived: 1,024 MiB per GiB.
    if mib < 1024 {
        return format!("{mib} MB");
    }
    let tenths = (mib.saturating_mul(10) + 512) / 1024;
    format!("{}.{} GB", tenths / 10, tenths % 10)
}

/// Thousandths of a CPU as a person reads them: `1.2`.
pub(super) fn cpus(milli: u32) -> String {
    let tenths = (u64::from(milli) + 50) / 100;
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// One line per job: `J29 running   4m12s  2 CPU  1.0 GB  <who>  <what>`. With `now` a running one also says
/// what it uses, `2 CPU, uses 1.2  1.0 GB, uses 300 MB`, or `-` if that is not known.
pub(super) fn lines(jobs: &[(&Row, Details)], now: Option<&Now>) -> Vec<String> {
    let clock = BirthClock::read().ok();
    let cells = |(row, details): &(&Row, Details)| {
        let d = demand(row);
        let used = now.and_then(|now| now.jobs.get(&row.ticket));
        let uses = |text: Option<String>| format!(", uses {}", text.as_deref().unwrap_or("-"));
        let cells = Cells {
            ticket: format!("J{}", row.ticket),
            state: state(row).to_owned(),
            time: lasted(row, clock),
            cpu: d.cpu.to_string(),
            cpu_used: used.map(|used| uses(used.cpu_milli.map(cpus))).unwrap_or_default(),
            memory: memory(d.memory_mib),
            memory_used: used.map(|used| uses(used.memory_mib.map(memory))).unwrap_or_default(),
            who: details.who(),
        };
        (cells, details.what(row.label.as_deref()))
    };
    table(&jobs.iter().map(cells).collect::<Vec<_>>())
}

/// One line per finished job, in the columns of [`lines`]: `J27 failed (3) 12s ago  1m02s  2 CPU  ...`. The time
/// is the command's own, the share the largest it had, and `-` is what nobody knows or never was.
pub(super) fn finished(jobs: &[Line<'_>], reader: &Reader<'_>, now: i64) -> Vec<String> {
    let now = u64::try_from(now).unwrap_or_default();
    let or_dash = |text: Option<String>| text.unwrap_or_else(|| "-".to_owned());
    let cells = |job: &Line<'_>| {
        let age = i64::try_from(now.saturating_sub(job.ms)).unwrap_or(i64::MAX);
        let cells = Cells {
            ticket: or_dash(job.ticket.map(|n| format!("J{n}"))),
            state: format!("{} {} ago", job.ended_as(), ago(age)),
            time: or_dash(job.ran_ms().map(lasting)),
            cpu: or_dash(job.largest.map(|d| d.cpu.to_string())),
            memory: or_dash(job.largest.map(|d| memory(d.memory_mib))),
            who: job.who(reader),
            ..Cells::default()
        };
        (cells, job.what())
    };
    table(&jobs.iter().map(cells).collect::<Vec<_>>())
}

/// The columns of a job. An empty `_used` in every row takes no room.
#[derive(Default)]
struct Cells {
    ticket: String,
    state: String,
    time: String,
    cpu: String,
    cpu_used: String,
    memory: String,
    memory_used: String,
    who: String,
}

/// The cells in columns as wide as these rows need, then what for. A long drone name pushes only its own line.
fn table(rows: &[(Cells, String)]) -> Vec<String> {
    let wide = |cell: fn(&Cells) -> &String| rows.iter().map(|(cells, _)| cell(cells).chars().count()).max().unwrap_or(0);
    let (ticket_w, cpu_w, memory_w) = (wide(|c| &c.ticket), wide(|c| &c.cpu), wide(|c| &c.memory));
    let (cpu_used_w, memory_used_w) = (wide(|c| &c.cpu_used), wide(|c| &c.memory_used));
    // Display: the common state and duration, so that a second more does not move the columns.
    let (state_w, time_w, who_w) = (wide(|c| &c.state).max(7), wide(|c| &c.time).max(6), wide(|c| &c.who).min(LABEL_CHARS));
    let line = |(cells, what): &(Cells, String)| {
        let Cells { ticket, state, time, cpu, cpu_used, memory, memory_used, who } = cells;
        let what = cut(what, MESSAGE_CHARS);
        let share = format!("{cpu:>cpu_w$} CPU{cpu_used:<cpu_used_w$}  {memory:>memory_w$}{memory_used:<memory_used_w$}");
        format!("{ticket:<ticket_w$} {state:<state_w$}  {time:>time_w$}  {share}  {who:<who_w$}  {what}")
    };
    rows.iter().map(line).collect()
}

fn display(value: &Value) -> String {
    if value.is_null() { "unavailable".to_owned() } else { value.to_string() }
}

fn show_io(source: &str, io: &Value) {
    println!("  {source}: stall_pct={}", display(&io["stall_pct"]));
    let Some(devices) = io["devices"].as_array().filter(|ds| !ds.is_empty()) else {
        println!("    devices unavailable");
        return;
    };
    for d in devices {
        println!(
            "    {} read_tps={} write_tps={} tps={}",
            d["device"].as_str().unwrap_or("-"),
            display(&d["read_tps"]),
            display(&d["write_tps"]),
            display(&d["tps"])
        );
    }
}

pub(super) fn status(store: &Store, json: bool) -> io::Result<()> {
    let capacity = limits()?.capacity;
    let (mut watch, begun) = (Watch::default(), Instant::now());
    let rows = store.visible()?;
    watch.look(begun, &rows);
    let scan = super::io::Scan::begin(&rows);
    std::thread::sleep(run::TICK);
    let begun = Instant::now();
    let queue = store.visible_queue()?;
    let rows = queue.rows;
    let used = watch.look(begun, &rows);
    let (host, mut jobs) = scan.finish(&rows);
    let now = platform::now_ms()?;
    // An idle machine has no job to name a drone for.
    let drones = if rows.is_empty() { Vec::new() } else { crate::top::everywhere(crate::learn::now_ms()) };
    let reader = Reader::new(&drones);
    let described: Vec<_> = rows.iter().map(|row| (row, reader.details(row))).collect();
    if json {
        let mut waiting = Vec::new();
        let mut running = Vec::new();
        for (row, details) in &described {
            let io = jobs.remove(&row.ticket).unwrap_or_default();
            let dest = if row.phase == Phase::Waiting { &mut waiting } else { &mut running };
            dest.push(project(row, details, io, used.jobs.get(&row.ticket), now));
        }
        let all = snapshot(&rows);
        let (cpu, memory_mib) = all.reserved();
        let reserved = json!({"cpu":cpu, "memory_mib":memory_mib});
        println!(
            "{}",
            json!({"capacity":capacity, "backend":backend(), "reserved":reserved, "lent":all.lent(), "missing":queue.absent, "used":used_json(used.total), "waiting":waiting, "running":running, "io":host})
        );
        return Ok(());
    }
    show_capacity(capacity);
    show_missing(queue.absent);
    show_lent(snapshot(&rows).lent());
    show_io("host non-rotational devices", &host);
    for (row, line) in rows.iter().zip(lines(&described, None)) {
        println!("{line}");
        show_job(row, &jobs.remove(&row.ticket).unwrap_or_default(), now);
    }
    Ok(())
}

fn show_job(row: &Row, io: &Value, now: u64) {
    if row.phase == Phase::Waiting {
        if row.io_hold_until.is_some_and(|end| end > now) {
            println!("  io_pressure");
        }
        return;
    }
    println!("  backend={} changes={} pending={} control_drift={}", json!(row.grant.backend), row.changes, row.pending.is_some(), row.control_drift);
    show_io("job accounted requests", io);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::Process;

    #[test]
    fn lines_share_their_columns_and_cut_a_long_command() {
        let job = |ticket, phase, cpu, memory_mib, label: Option<&str>| {
            let request = Demand { cpu, memory_mib };
            // Just started, so that its time fits the usual column.
            let owner = Process::current().unwrap();
            let mut row = Row { ticket, owner, phase, request, label: label.map(str::to_owned), ..Row::default() };
            row.grant.current = request;
            row
        };
        let who = |name: &str, command: &str| Details { drone: Some(name.into()), command: Some(command.into()), ..Details::default() };
        let long = "x".repeat(MESSAGE_CHARS + 1);
        let rows = [job(9, Phase::Running, 2, 1024, None), job(10, Phase::Waiting, 12, 16, Some("api")), job(11, Phase::Draining, 1, 51_200, None)];
        let shown = lines(&[(&rows[0], who("widgets · claude #2", "make")), (&rows[1], Details::default()), (&rows[2], who(&long, &long))], None);
        assert!(shown[0].starts_with("J9  running         -   2 CPU   1.0 GB  widgets · claude #2 "), "{shown:#?}");
        assert!(shown[1].starts_with("J10 waiting ") && shown[1].ends_with(" 12 CPU    16 MB  -                                     api"), "{shown:#?}");
        assert!(shown[0].ends_with("  make") && shown[2].contains(" 1 CPU  50.0 GB  xxx"), "{shown:#?}");
        let share = |line: &String| line.find(" CPU").unwrap();
        assert!(shown.iter().all(|line| share(line) == share(&shown[0])), "every state leaves the columns in place: {shown:#?}");
        assert!(shown[2].ends_with("x…") && !shown[2].ends_with(&long), "{shown:#?}");
        assert!(lines(&[(&rows[0], Details::default())], None)[0].starts_with("J9 running       -  2 CPU"));
        let used = |cpu_milli, memory_mib| Used { cpu_milli, memory_mib };
        let now = Now { jobs: [(9, used(Some(1249), Some(300))), (11, used(None, None))].into(), total: Used::default() };
        let shown = lines(&rows.each_ref().map(|row| (row, Details::default())), Some(&now));
        assert_eq!(shown[0], "J9  running         -   2 CPU, uses 1.2   1.0 GB, uses 300 MB  -  -");
        assert!(shown[1].ends_with("  12 CPU              16 MB               -  api"), "a waiting job uses nothing yet: {shown:#?}");
        assert_eq!(shown[2], "J11 left over       -   1 CPU, uses -    50.0 GB, uses -       -  -");
        assert_eq!([cpus(0), cpus(49), cpus(50), cpus(12_960)], ["0.0", "0.0", "0.1", "13.0"]);
        assert_eq!([memory(1023), memory(1500), memory(1_048_576)], ["1023 MB", "1.5 GB", "1024.0 GB"]);
    }

    #[test]
    fn a_waiting_job_counts_from_its_owner_and_a_running_one_from_its_child() {
        let me = Process::current().unwrap();
        let clock = BirthClock::read().unwrap();
        let ancient = Process { birth: 1, ..me };
        let row = |phase| Row { phase, owner: ancient, child: Some(me), ..Row::default() };
        assert_eq!(lasted(&row(Phase::Waiting), Some(clock)), lasting(clock.since_ms(1)));
        assert_eq!(lasted(&row(Phase::Running), Some(clock)), lasting(clock.since_ms(me.birth)));
        assert_ne!(clock.since_ms(1), clock.since_ms(me.birth));
        assert_eq!((lasted(&Row { child: None, ..row(Phase::Starting) }, Some(clock)), lasted(&row(Phase::Waiting), None)), ("-".into(), "-".into()));
    }

    #[test]
    fn a_finished_job_says_how_it_ended_and_nothing_borg_does_not_know() {
        let line = |json: &str| {
            let (now, json) = (100_000, format!(r#"{{"v":1,{json}}}"#));
            let job: Line<'_> = serde_json::from_str(&json).unwrap();
            finished(&[job], &Reader::new(&[]), now).remove(0)
        };
        let ran = r#""ticket":7,"started_ms":1000,"ended_ms":63000,"released_ms":63100,"largest":{"cpu":2,"memory_mib":1024}"#;
        let who = r#""session":"s","harness":"claude","repo":"widgets","program":"sh""#;
        let shown = line(&format!(r#""ms":88000,{ran},{who},"label":"api","exit":0,"outcome":"finished""#));
        assert_eq!(shown, "J7 finished 12s ago   1m02s  2 CPU  1.0 GB  widgets · claude  api: sh");
        let of = |rest: &str| line(&format!(r#""ms":99000,"program":"sh",{rest}"#));
        assert_eq!(of(r#""outcome":"refused""#), "- refused 1s ago       -  - CPU  -  -  sh");
        for (rest, word) in [
            (r#""exit":3,"outcome":"finished""#, "failed (3)"),
            (r#""outcome":"finished""#, "lost"),
            (r#""exit":130,"outcome":"cancelled""#, "cancelled"),
            (r#""outcome":"timed_out""#, "timed out"),
            (r#""exit":127,"outcome":"not_started""#, "not started"),
        ] {
            assert!(of(rest).starts_with(&format!("- {word} 1s ago ")), "{}", of(rest));
        }
        let held = of(r#""ended_ms":1000,"released_ms":63000,"exit":0,"outcome":"finished""#);
        assert!(held.ends_with("  [share held 1m02s longer] sh"), "{held}");
        assert!(of(r#""ended_ms":1000,"exit":0,"outcome":"finished""#).ends_with("  [share not confirmed free] sh"));
        // A damaged or foreign line cannot draw on the terminal, nor a clock that was ahead break the age.
        let odd = line(r#""ms":900000,"repo":"a\u001b[2Jb","program":"x\ny","outcome":"refused""#);
        assert_eq!(odd, "- refused 0s ago       -  - CPU  -  a [2Jb  x y");
    }
}
