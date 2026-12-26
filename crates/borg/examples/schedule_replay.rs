//! What sizing would have done to the jobs a scheduler directory remembers: counts only, and it writes nothing.
//! `cargo run -p borg-ai --example schedule_replay -- DIR`, where DIR holds `history.json` or `jobs.jsonl`.

use std::process::ExitCode;

fn main() -> ExitCode {
    let Some(dir) = std::env::args_os().nth(1) else {
        eprintln!("usage: schedule_replay DIR");
        return ExitCode::from(2);
    };
    match borg::schedule::bench::replay(dir.as_ref()) {
        Ok(report) => {
            print!("{report}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("schedule_replay: {e}");
            ExitCode::FAILURE
        }
    }
}
