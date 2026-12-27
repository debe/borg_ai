use std::io::Read as _;
use std::os::unix::process::CommandExt as _;
use std::process::{Child, Command, Stdio};

use super::*;
use crate::schedule::platform::MIB;

/// The child ends when its input does, whatever becomes of the test.
struct Job {
    child: Child,
    leaf: Leaf,
}

impl Job {
    fn start(mut command: Command) -> Self {
        let child = command.process_group(0).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let leaf = Leaf::of(Process::current().unwrap(), run::identity(child.id()).unwrap());
        Self { child, leaf }
    }

    fn sh(script: &str) -> Self {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        Self::start(command)
    }

    /// Waits for one byte per process that is ready.
    fn ready(&mut self, processes: usize) {
        self.child.stdout.as_mut().unwrap().read_exact(&mut vec![0; processes]).unwrap();
    }

    fn end(mut self) {
        drop(self.child.stdin.take());
        self.child.wait().unwrap();
    }
}

/// One look, however often processes come and go meanwhile.
fn look(leaf: &mut Leaf) -> u64 {
    (0..50).find_map(|_| leaf.look()).unwrap()
}

/// The work is that of hundreds of processes at two levels, most of which live for less than the time between two looks.
#[test]
fn the_cpu_time_never_falls_and_is_in_the_end_what_the_kernel_says() {
    let mut job = Job::sh(
        "for i in 1 2 3 4 5 6 7 8; do /bin/sh -c 'for j in 1 2 3 4 5 6 7 8; do /usr/bin/true; done; n=0; while [ $n -lt 9000 ]; do n=$((n+1)); done'; done",
    );
    let (mut last, mut looks) = (0, 0);
    while run::identity(job.child.id()).is_ok() && listed(job.child.id()).is_some_and(|root| root.live) {
        let Some(used) = job.leaf.look() else { continue };
        assert!(used >= last, "{used} after {last}");
        (last, looks) = (used, looks + 1);
        std::thread::sleep(Duration::from_millis(3));
    }
    let used = look(&mut job.leaf);
    assert!(job.leaf.whole(), "nothing was lost in {looks} looks");
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: wait4 fills the struct for our own child, whose status nobody else asks for.
    assert_eq!(unsafe { libc::wait4(job.child.id().cast_signed(), std::ptr::null_mut(), 0, usage.as_mut_ptr()) }, job.child.id().cast_signed());
    // SAFETY: wait4 succeeded, so it is filled.
    let usage = unsafe { usage.assume_init() };
    let kernel =
        [usage.ru_utime, usage.ru_stime].map(|time| time.tv_sec.cast_unsigned() * 1_000_000 + u64::from(time.tv_usec.cast_unsigned())).iter().sum::<u64>();
    assert!(looks > 3 && kernel > 20_000, "{looks} looks at {kernel} us");
    // The two ways to ask round the time of each of the processes differently.
    assert!(kernel.abs_diff(used) < kernel / 50, "{used} us, {kernel} by the kernel");
    assert_eq!(look(&mut job.leaf), used, "it stays after the end");
}

#[test]
fn a_process_that_leaves_the_group_and_loses_its_parent_still_counts_once_it_was_seen() {
    // With job control each command in the background gets a group of its own.
    let mut job = Job::sh("exec 3<&0; /bin/sh -c 'set -m; { echo; read x; } <&3 & echo; read x; exit 0' <&3 & echo; read x; wait");
    job.ready(3);
    look(&mut job.leaf);
    let members = |leaf: &Leaf| leaf.members().unwrap().iter().map(|member| (member.listed.group, member.listed.parent)).collect::<Vec<_>>();
    let seen = members(&job.leaf);
    let root = job.child.id();
    assert_eq!((seen.len(), seen.iter().filter(|(group, _)| *group == root).count()), (3, 2), "{seen:?}");
    job.end();
}

const ROLE: &str = "BORG_TEST_MAPS";
const OWN: usize = 20;
const FILE: usize = 200;

/// What the test below starts: it maps a file and fills memory of its own. By itself it is no test.
#[test]
fn stand_in() {
    use std::io::Write as _;
    let Some(path) = std::env::var_os(ROLE) else { return };
    let file = std::fs::File::open(path).unwrap();
    // SAFETY: nobody changes the file while it is mapped.
    let mapped = unsafe { memmap2::Mmap::map(&file) }.unwrap();
    assert_eq!(mapped.iter().step_by(4096).map(|&byte| u64::from(byte)).sum::<u64>(), 0);
    let own: Vec<_> = (0..OWN << 20).map(|n| ((n * 31) >> 3) as u8).collect();
    std::io::stdout().write_all(b"\n@").unwrap();
    std::io::stdout().flush().unwrap();
    let _ = std::io::stdin().read(&mut [0]);
    std::hint::black_box((mapped, own));
}

#[test]
fn memory_of_their_own_adds_up_and_a_file_that_all_have_mapped_does_not() {
    let path = std::env::temp_dir().join(format!("borg-maps-{}", std::process::id()));
    std::fs::File::create(&path).unwrap().set_len((FILE as u64) << 20).unwrap();
    let mut command = Command::new("/bin/sh");
    let program = std::env::current_exe().unwrap();
    command
        .args(["-c", "exec 3<&0; for i in 1 2 3 4; do \"$0\" --exact schedule::leaf::darwin::tests::stand_in --nocapture <&3 & done; wait"])
        .arg(program)
        .env(ROLE, &path);
    let mut job = Job::start(command);
    let mut out = job.child.stdout.take().unwrap();
    for _ in 0..4 {
        let mut byte = [0];
        while byte != *b"@" {
            out.read_exact(&mut byte).unwrap();
        }
    }
    look(&mut job.leaf);
    let mib = job.leaf.seen().unwrap().memory.unwrap() / MIB;
    drop(job.child.stdin.take());
    std::io::copy(&mut out, &mut std::io::sink()).unwrap();
    job.child.wait().unwrap();
    std::fs::remove_file(&path).unwrap();
    assert!((4 * OWN as u64..FILE as u64).contains(&mib), "{mib} MiB");
}

#[test]
fn a_process_of_another_user_is_listed_but_hides_what_it_uses() {
    let launchd = listed(1).unwrap();
    assert!(launchd.live && launchd.parent == 0);
    assert!(birth(1).is_none() && usage(1).is_none());
    assert!(all().unwrap().iter().any(|process| process.pid == std::process::id()));
}
