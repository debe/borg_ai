//! Diagnostics project only operator fields. In particular, a profile digest and PID never become a
//! display name. Labels were validated again when decoding the snapshot.

use std::io;

use serde_json::{Value, json};

use super::{Backend, Capacity, Demand, Phase, Row, Spec, Store, history, identity, limits, platform, run};

fn backend() -> Backend {
    #[cfg(target_os = "linux")]
    if platform::affinity(0).is_ok() {
        return Backend::Affinity;
    }
    Backend::Advisory
}

pub(super) fn estimate(store: &Store, spec: &Spec<'_>, json: bool) -> io::Result<()> {
    let capacity = limits()?.capacity;
    let key = identity(spec)?;
    let queue = store.visible_queue()?;
    let profile = history::profile(store, &key);
    let (estimate, _) = queue.forecast(&key, &profile, capacity, spec.hints)?;
    let d = estimate.demand;
    if json {
        println!(
            "{}",
            json!({
                "cpu":d.cpu, "memory_mib":d.memory_mib, "expected_ms":estimate.expected_ms, "samples":estimate.samples,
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
            json!(estimate.expected_ms),
            estimate.feasible
        );
        show_capacity(capacity);
        println!("I/O peak_device_tps={} io_heavy={}", display(&json!(estimate.io.peak_device_tps)), display(&json!(estimate.io.io_heavy)));
    }
    Ok(())
}

fn show_capacity(c: Capacity) {
    println!("capacity: {} CPU {} MiB  available: {}", c.cpu, c.memory_mib, c.available_mib.map_or_else(|| "unavailable".to_owned(), |m| format!("{m} MiB")));
}

fn demand(row: &Row) -> Demand {
    if row.phase == Phase::Waiting { row.request } else { row.grant.current }
}

fn project(row: &Row, io: Value, now: u64) -> Value {
    let d = demand(row);
    let mut v = json!({"ticket":row.ticket, "label":row.label, "cpu":d.cpu, "memory_mib":d.memory_mib, "bypasses":row.bypasses, "phase":row.phase});
    if row.phase == Phase::Waiting {
        if row.io_hold_until.is_some_and(|end| end > now) {
            v["reason"] = json!("io_pressure");
        }
        return v;
    }
    let grant = &row.grant;
    v["backend"] = json!(grant.backend);
    v["cpu_ids"] = json!(grant.cpu_ids);
    v["base"] = json!(grant.base);
    v["charged"] = json!(row.charged());
    v["pending"] = json!(row.pending);
    v["live_cpu"] = json!(grant.backend.live_cpu() && !grant.fixed_cpu);
    v["live_memory"] = json!(grant.backend.live_memory());
    v["changes"] = json!(row.changes);
    v["last_change"] = json!(row.last_change);
    v["control_drift"] = json!(row.control_drift);
    v["io_stalled"] = json!(row.io_stalled);
    v["io"] = io;
    v
}

pub(super) fn line(row: &Row) -> String {
    let state = match row.phase {
        Phase::Waiting => "waiting",
        Phase::Starting => "starting",
        Phase::Running => "running",
        Phase::Draining => "draining",
    };
    let d = demand(row);
    format!("J{} {state} {} CPU {} MiB {}", row.ticket, d.cpu, d.memory_mib, row.label.as_deref().unwrap_or("-"))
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
    let scan = super::io::Scan::begin(&store.visible()?);
    std::thread::sleep(run::TICK);
    let rows = store.visible()?;
    let (host, mut jobs) = scan.finish(&rows);
    let now = platform::now_ms()?;
    let mut waiting = Vec::new();
    let mut running = Vec::new();
    if !json {
        show_capacity(capacity);
        show_io("host non-rotational devices", &host);
    }
    for row in &rows {
        let io = jobs.remove(&row.ticket).unwrap_or_default();
        if json {
            let dest = if row.phase == Phase::Waiting { &mut waiting } else { &mut running };
            dest.push(project(row, io, now));
        } else {
            show_job(row, &io, now);
        }
    }
    if json {
        println!("{}", json!({"capacity":capacity, "backend":backend(), "waiting":waiting, "running":running,"io":host}));
    }
    Ok(())
}

fn show_job(row: &Row, io: &Value, now: u64) {
    println!("{}", line(row));
    if row.phase == Phase::Waiting {
        if row.io_hold_until.is_some_and(|end| end > now) {
            println!("  io_pressure");
        }
        return;
    }
    println!("  backend={} changes={} pending={} control_drift={}", json!(row.grant.backend), row.changes, row.pending.is_some(), row.control_drift);
    show_io("job accounted requests", io);
}
