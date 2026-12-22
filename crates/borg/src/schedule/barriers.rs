//! Compiled only into the opt-in Linux process-test binary, never into ordinary builds.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub(super) fn at(name: &str) -> io::Result<()> {
    let Some(dir) = std::env::var_os("BORG_TEST_BARRIER") else { return Ok(()) };
    let base = PathBuf::from(dir).join(name);
    match fs::remove_file(base.with_extension("arm")) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        other => other?,
    }
    fs::write(base.with_extension("arrived"), std::process::id().to_string())?;
    let release = base.with_extension("release");
    let start = Instant::now();
    while !release.try_exists()? {
        if start.elapsed() >= Duration::from_secs(20) {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "test barrier timed out"));
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    Ok(())
}
