//! A journal of 30 days for the benches: real files in a temporary directory, with their real I/O.

use std::io;
use std::path::{Path, PathBuf};

use super::recent::{Recent, Tail};
use super::{CpuBy, Extent, Held, KEEP_MS, Line, Outcome, PeakBy, Share, Text, VERSION, append as add, joined, wall_ms};

/// Method: 300 jobs a day, a busy machine's month.
const LINES: u64 = 9_000;

pub(in crate::schedule) struct Files(pub PathBuf);

impl Drop for Files {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn line(ticket: u64, ms: u64) -> Line<'static> {
    let share = Some(Share { cpu: 2, memory_mib: 1024 });
    let text = |text: &'static str| Some(Text(text.into()));
    Line {
        v: VERSION,
        ms,
        ticket: Some(ticket),
        session: text("0b7c1a52-3f4e-4d6a-9b8c-7d6e5f4a3b2c"),
        harness: text("claude"),
        repo: text("widgets"),
        label: text("integration"),
        program: text("gradlew"),
        queued_ms: Some(ms - 90_000),
        started_ms: Some(ms - 80_000),
        ended_ms: Some(ms - 60),
        released_ms: Some(ms - 1),
        asked: share,
        share,
        largest: share,
        smallest: None,
        cpu_ms: Some(120_000),
        busiest_milli: Some(1900),
        busiest_by: Some(CpuBy::Window),
        peak_mib: Some(900),
        peak_by: Some(PeakBy::Processes),
        held_back: Some(Held::Share),
        measured: Some(Extent::Whole),
        borrowed_ms: None,
        exit: Some(0),
        outcome: Outcome::Finished,
    }
}

/// A full journal and the time of its last line.
fn month(name: &str) -> io::Result<(Files, PathBuf, u64)> {
    let files = Files(std::env::temp_dir().join(format!("borg-bench-journal-{name}-{}", std::process::id())));
    std::fs::create_dir_all(&files.0)?;
    let path = files.0.join("jobs.jsonl");
    let now = fill(&path)?;
    Ok((files, path, now))
}

/// Writes a full journal to `path` and returns the time of its last line.
pub(in crate::schedule) fn fill(path: &Path) -> io::Result<u64> {
    let now = wall_ms()?;
    let mut bytes = Vec::new();
    for i in 1..=LINES {
        serde_json::to_writer(&mut bytes, &line(i, now - (LINES - i) * (KEEP_MS / LINES)))?;
        bytes.push(b'\n');
    }
    std::fs::write(path, bytes)?;
    Ok(now)
}

pub(in crate::schedule) fn append() -> io::Result<impl FnMut() -> u64> {
    let (files, path, now) = month("append")?;
    Ok(move || {
        let _files = &files;
        let line = serde_json::to_vec(&line(LINES, now)).unwrap_or_default();
        u64::from(add(&path, &joined([line.as_slice()].into_iter())).is_ok())
    })
}

pub(in crate::schedule) fn view(changed: bool) -> io::Result<impl FnMut() -> u64> {
    let (files, path, _) = month(if changed { "tail" } else { "unchanged" })?;
    let mut recent = Recent::at(Some(path));
    recent.refresh();
    Ok(move || {
        let _files = &files;
        if changed {
            recent.forget();
        }
        recent.refresh();
        if let Tail::Read(jobs) = &recent.tail { jobs.len() as u64 } else { 0 }
    })
}
