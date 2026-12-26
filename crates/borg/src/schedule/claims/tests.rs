use super::*;

struct Dir(std::path::PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("borg-claims-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self) -> std::path::PathBuf {
        self.0.join("owners.lock")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn row(ticket: u64, phase: Phase) -> Row {
    Row { ticket, phase, ..Row::default() }
}

#[test]
fn only_a_granted_ticket_without_a_share_in_the_queue_is_absent() {
    let dir = Dir::new("absent");
    let path = dir.file();
    assert_eq!(Claims::open(&path).unwrap().absent(&[]).unwrap(), None, "nobody has ever claimed");
    assert!(!path.exists(), "a look creates nothing");
    let claims: Vec<_> = [2, 3, 9].map(|ticket| Claim::new(&path, ticket).unwrap()).into_iter().collect();
    let seen = Claims::open(&path).unwrap();
    assert_eq!((seen.absent(&[]).unwrap(), seen.highest().unwrap()), (None, 9), "who waits holds nothing");
    claims[1].granted().unwrap();
    claims[2].granted().unwrap();
    assert_eq!(seen.absent(&[row(9, Phase::Running)]).unwrap(), Some(3));
    assert_eq!(seen.absent(&[row(3, Phase::Waiting), row(9, Phase::Draining)]).unwrap(), Some(3), "its row does not say what it has");
    assert_eq!(seen.absent(&[row(3, Phase::Starting), row(9, Phase::Running)]).unwrap(), None);
    drop(claims);
    assert_eq!((seen.absent(&[]).unwrap(), seen.highest().unwrap()), (None, 0));
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 0, "a claim is no write");
}

#[test]
fn every_ticket_is_found_among_as_many_as_a_queue_holds() {
    let dir = Dir::new("many");
    let claims: Vec<_> = (1..=MAX_JOBS as u64).map(|n| Claim::new(&dir.file(), n * 2).unwrap()).collect();
    claims.iter().for_each(|claim| claim.granted().unwrap());
    let seen = Claims::open(&dir.file()).unwrap();
    let mut rows: Vec<_> = (1..=MAX_JOBS as u64).map(|n| row(n * 2, Phase::Running)).collect();
    assert_eq!((seen.absent(&rows).unwrap(), seen.highest().unwrap()), (None, MAX_JOBS as u64 * 2));
    rows.remove(MAX_JOBS / 2);
    assert_eq!(seen.absent(&rows).unwrap(), Some(MAX_JOBS as u64 + 2));
}

/// The owner is gone, its watchdog still kills the job.
#[test]
fn a_watchdog_keeps_the_claim_of_an_owner_that_is_gone() {
    use std::os::unix::process::CommandExt as _;
    let dir = Dir::new("watchdog");
    let claim = Claim::new(&dir.file(), 5).unwrap();
    claim.granted().unwrap();
    let mut job = std::process::Command::new("sleep").arg("600").process_group(0).spawn().unwrap();
    let copy = claim.copy().unwrap();
    let mut watchdog = crate::runner::Watchdog::start(job.id().cast_signed(), None, Some(&copy)).unwrap();
    drop(copy);
    // As the end of a process does it: closed, and not given back.
    let Claim { file, .. } = &*std::mem::ManuallyDrop::new(claim);
    // SAFETY: the claim is never dropped, so this is the only close of its descriptor.
    drop(unsafe { std::ptr::read(file) });
    let seen = Claims::open(&dir.file()).unwrap();
    assert_eq!(seen.absent(&[]).unwrap(), Some(5));
    watchdog.stop();
    assert_eq!(seen.absent(&[]).unwrap(), None);
    job.kill().unwrap();
    job.wait().unwrap();
}
