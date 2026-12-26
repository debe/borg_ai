//! Opt-in kernel proofs. The caller supplies delegation; no fixture changes a shared controller.

#[path = "live/nested.rs"]
mod nested;
#[cfg(borg_scheduler_test)]
#[path = "live/races.rs"]
mod races;

use super::*;
use std::io::Write as _;
use std::process::ChildStdin;

/// Guard: covers the ten-second idle window plus slack for scheduling on a shared host.
const LIVE_LIMIT: Duration = Duration::from_secs(25);
/// Method: read kernel and lease evidence without consuming a supervisor's sampling cadence.
const LIVE_POLL: Duration = Duration::from_millis(50);
/// Baseline: full fixture pool, leaving one CPU for a loan over the two-lane cold grant.
const LIVE_CPUS: u32 = 3;
/// Guard: require enough effective, currently available memory for both jobs without testing OOM.
const LIVE_MEMORY_MIB: u64 = 512;
/// Baseline: initial `memory.high` and the floor to which the quiet tree can return.
const BASE_MIB: u64 = 128;
/// Baseline: an operator raise distinguishable from the automatic 25% raise.
const OPERATOR_MIB: u64 = 192;
/// Baseline: touch more than the soft threshold, while leaving room below the new threshold.
const TOUCH_MIB: u64 = 144;
/// Derived: 25% relief from the initial threshold.
const RELIEF_MIB: u64 = BASE_MIB * 5 / 4;
/// Derived: bytes in the CLI's memory unit.
const MIB: u64 = 1024 * 1024;
/// Baseline: twenty clean half-second intervals before returning memory.
const IDLE_WINDOW_MS: u64 = 10_000;

const TREE: &str = r#"
set -eu
exec 3<&0
/bin/sh -c 'echo "$$" > tree.descendant; read -r line || :' <&3 &
echo "$$" > tree.leader
wait
"#;

const WAITER: &str = r#"
set -eu
cat "$TREE_LEAF/cpuset.cpus.effective" > waiter.mask.tmp
mv waiter.mask.tmp waiter.mask
echo "$$" > waiter.pid
read -r line || :
"#;

const PRESSURE: &str = r#"
import mmap, os, select, sys
with open('pressure.pid', 'w') as marker:
    print(os.getpid(), file=marker)
if not sys.stdin.buffer.readline():
    sys.exit(0)
size = int(sys.argv[1])
with mmap.mmap(-1, size, flags=mmap.MAP_PRIVATE | mmap.MAP_ANONYMOUS) as memory:
    for offset in range(0, size, mmap.PAGESIZE):
        memory[offset] = 1
    # Keep the pages live and charge a scratch page each time until the supervisor relieves
    # pressure. This produces fresh kernel high events even if the first sample misses the fill.
    while not select.select([sys.stdin], [], [], 0.05)[0]:
        with mmap.mmap(-1, mmap.PAGESIZE, flags=mmap.MAP_PRIVATE | mmap.MAP_ANONYMOUS) as page:
            page[0] = 1
"#;

struct LiveJob {
    owner: Child,
    input: Option<ChildStdin>,
    stderr: PathBuf,
}

impl LiveJob {
    fn spawn(b: &Boxed, label: &str, mut command: Command) -> Self {
        let stderr = b.work().join(format!("{label}.stderr"));
        let mut owner = command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(fs::File::create(&stderr).unwrap()).spawn().unwrap();
        let input = owner.stdin.take();
        Self { owner, input, stderr }
    }

    fn signal(&mut self, signal: libc::c_int) {
        assert!(self.owner.try_wait().unwrap().is_none(), "schedule owner already exited");
        let pid = libc::pid_t::try_from(self.owner.id()).unwrap();
        // SAFETY: this is our own unreaped child, not a PID from fixture output.
        assert_eq!(unsafe { libc::kill(pid, signal) }, 0, "{}", std::io::Error::last_os_error());
    }

    fn pause(&mut self) {
        self.signal(libc::SIGSTOP);
        let owner = Task::capture(self.owner.id());
        observe("owner paused", || (owner.state() == Some(b'T')).then_some(()));
    }

    fn finish(mut self) -> String {
        drop(self.input.take());
        self.exit(0)
    }

    fn exit(mut self, code: i32) -> String {
        let status = observe("schedule owner exit", || self.owner.try_wait().unwrap());
        let stderr = fs::read_to_string(&self.stderr).unwrap();
        assert_eq!(status.code(), Some(code), "{status}: {stderr}");
        stderr
    }
}

impl Drop for LiveJob {
    fn drop(&mut self) {
        drop(self.input.take());
        if !matches!(self.owner.try_wait(), Ok(Some(_))) {
            // Do not signal a PID from a marker. The owner's watchdog stops its wrapped group.
            let _ = self.owner.kill();
            let _ = self.owner.wait();
        }
    }
}

fn observe<T>(event: &str, mut read: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + LIVE_LIMIT;
    loop {
        if let Some(value) = read() {
            return value;
        }
        assert!(Instant::now() < deadline, "did not observe {event}");
        std::thread::sleep(LIVE_POLL);
    }
}

fn marker_pid(b: &Boxed, marker: &str) -> u32 {
    let path = b.work().join(marker);
    observe(marker, || {
        let bytes = fs::read_to_string(&path).ok()?;
        bytes.strip_suffix('\n')?.parse().ok()
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Task {
    pid: u32,
    birth: u64,
}

impl Task {
    fn read(pid: u32) -> Option<(Self, u8)> {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let mut fields = stat.rsplit_once(") ")?.1.split_ascii_whitespace();
        let state = *fields.next()?.as_bytes().first()?;
        let birth = fields.nth(18)?.parse().ok()?;
        Some((Self { pid, birth }, state))
    }

    fn capture(pid: u32) -> Self {
        Self::read(pid).unwrap_or_else(|| panic!("lost fixture task {pid}")).0
    }

    fn state(self) -> Option<u8> {
        let (current, state) = Self::read(self.pid)?;
        (current == self).then_some(state)
    }

    fn live(self) -> bool {
        self.state().is_some_and(|state| !matches!(state, b'Z' | b'X' | b'x'))
    }
}

fn cgroup_of(pid: u32) -> PathBuf {
    let memberships = fs::read_to_string(format!("/proc/{pid}/cgroup")).unwrap();
    let scope = memberships.lines().find_map(|line| line.strip_prefix("0::/")).expect("requires unified cgroup2");
    Path::new("/sys/fs/cgroup").join(scope)
}

fn require_delegation(b: &Boxed) -> PathBuf {
    let origin = cgroup_of(std::process::id());
    assert!(origin.ends_with("borg-origin"), "run in the private DelegateSubgroup=borg-origin service");
    let parent = origin.parent().unwrap();
    let controllers = fs::read_to_string(parent.join("cgroup.subtree_control")).unwrap();
    for controller in ["memory", "cpuset"] {
        assert!(controllers.split_whitespace().any(|name| name == controller), "private delegation needs {controller} enabled");
    }
    for pressure in ["cpu.pressure", "memory.pressure"] {
        assert!(fs::read_to_string(origin.join(pressure)).unwrap().starts_with("some "), "requires Linux PSI at {pressure}");
    }
    let estimate = b.json(&["schedule", "estimate", "--json", "--", "/usr/bin/true"]);
    let capacity = &estimate["capacity"];
    assert_eq!(capacity["cpu"], LIVE_CPUS, "requires at least three eligible CPU lanes: {capacity}");
    assert_eq!(capacity["available_mib"], LIVE_MEMORY_MIB, "requires at least 512 MiB currently available: {capacity}");
    origin
}

fn row(b: &Boxed, label: &str) -> Value {
    b.rows().into_iter().find(|row| row["label"] == label).unwrap_or_else(|| panic!("lost {label} lease"))
}

fn private_leaf(leader: u32, row: &Value, origin: &Path) -> PathBuf {
    assert_eq!(row["phase"], "running");
    assert_eq!(row["child"]["pid"], leader);
    assert_eq!(row["grant"]["backend"], "cgroup+cpuset", "need verified cgroup memory and cpuset control: {row}");
    let leaf = cgroup_of(leader);
    let name = format!("borg-{}-{}", row["owner"]["pid"], row["ticket"]);
    assert_eq!(leaf, origin.parent().unwrap().join(name));
    leaf
}

fn memory(leaf: &Path, file: &str) -> u64 {
    fs::read_to_string(leaf.join(file)).unwrap().trim().parse().unwrap()
}

fn cpu_list(list: &str) -> impl Iterator<Item = u64> + '_ {
    list.trim().split(',').flat_map(|part| {
        let (lo, hi) = part.split_once('-').unwrap_or((part, part));
        lo.parse::<u64>().unwrap()..=hi.parse::<u64>().unwrap()
    })
}

fn cpu_ids(pid: u32) -> Vec<u64> {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
    let list = status.lines().find_map(|line| line.strip_prefix("Cpus_allowed_list:")).unwrap();
    cpu_list(list).collect()
}

fn request_resize(b: &Boxed, ticket: u64, flag: &str, target: u64) -> (Output, Value) {
    let out = b.command(&["schedule", "resize", &ticket.to_string(), flag, &target.to_string(), "--json"]).output().unwrap();
    let receipt: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("missing resize receipt: {e}: {out:?}"));
    assert_eq!(receipt["ticket"], ticket);
    (out, receipt)
}

fn applied(b: &Boxed, ticket: u64, flag: &str, target: u64) -> Value {
    let (out, receipt) = request_resize(b, ticket, flag, target);
    assert!(out.status.success(), "{receipt}: {}", err(&out));
    assert_eq!(receipt["result"], "applied");
    receipt
}

struct Tree {
    job: LiveJob,
    pids: [u32; 2],
    leaf: PathBuf,
    ticket: u64,
    base_cpus: Vec<u64>,
}

impl Tree {
    fn spawn(b: &Boxed, origin: &Path) -> Self {
        let job =
            LiveJob::spawn(b, "tree", b.command(&["schedule", "run", "--label", "tree", "--memory-mib", &BASE_MIB.to_string(), "--", "/bin/sh", "-c", TREE]));
        let pids = [marker_pid(b, "tree.leader"), marker_pid(b, "tree.descendant")];
        let lease = row(b, "tree");
        let leaf = private_leaf(pids[0], &lease, origin);
        let ticket = lease["ticket"].as_u64().unwrap();
        let base_cpus = cpu_ids(pids[0]);
        assert_eq!(base_cpus.len(), 2);
        assert_eq!(lease["grant"]["base"]["cpu"], 2);
        let tree = Self { job, pids, leaf, ticket, base_cpus };
        tree.check_cpus(&tree.base_cpus);
        assert_eq!(memory(&tree.leaf, "memory.high"), BASE_MIB * MIB);
        tree
    }

    fn check_cpus(&self, expected: &[u64]) {
        let mask = fs::read_to_string(self.leaf.join("cpuset.cpus.effective")).unwrap();
        assert_eq!(cpu_list(&mask).collect::<Vec<_>>(), expected);
        for pid in self.pids {
            assert_eq!(cgroup_of(pid), self.leaf);
            assert_eq!(cpu_ids(pid), expected);
        }
    }

    fn resize(&self, b: &Boxed) -> u64 {
        let cpu = u64::from(LIVE_CPUS);
        assert_eq!(applied(b, self.ticket, "--cpu", cpu)["cpu"], cpu);
        let expanded = cpu_ids(self.pids[0]);
        assert_eq!(expanded.len() as u64, cpu);
        assert!(self.base_cpus.iter().all(|id| expanded.contains(id)));
        self.check_cpus(&expanded);
        assert_eq!(applied(b, self.ticket, "--memory-mib", OPERATOR_MIB)["memory_mib"], OPERATOR_MIB);
        assert_eq!(memory(&self.leaf, "memory.high"), OPERATOR_MIB * MIB);
        self.check_cpus(&expanded);
        let at = row(b, "tree")["last_change"]["elapsed_ms"].as_u64().unwrap();
        let (out, receipt) = request_resize(b, self.ticket, "--memory-mib", BASE_MIB);
        assert_eq!(out.status.code(), Some(125), "{receipt}: {}", err(&out));
        assert_eq!(receipt["result"], "refused");
        assert_eq!(receipt["reason"], "unsafe");
        assert_eq!(memory(&self.leaf, "memory.high"), OPERATOR_MIB * MIB);
        at
    }

    fn yield_cpu(&self, b: &Boxed, origin: &Path) {
        let mut cmd =
            b.command(&["schedule", "run", "--label", "waiter", "--cpu", "1", "--memory-mib", "16", "--wait-seconds", "25", "--", "/bin/sh", "-c", WAITER]);
        cmd.env("TREE_LEAF", &self.leaf);
        let waiter = LiveJob::spawn(b, "waiter", cmd);
        let pid = marker_pid(b, "waiter.pid");
        let leaf = private_leaf(pid, &row(b, "waiter"), origin);
        // The waiter read this in its first command, before this observer could see its marker.
        let at_launch = fs::read_to_string(b.work().join("waiter.mask")).unwrap();
        assert_eq!(cpu_list(&at_launch).collect::<Vec<_>>(), self.base_cpus);
        assert_eq!(row(b, "tree")["last_change"]["reason"], "waiting", "the queued waiter must trigger the CPU recall, not an idle return");
        self.check_cpus(&self.base_cpus);
        let waiter_cpus = cpu_ids(pid);
        assert_eq!(waiter_cpus.len(), 1);
        assert!(!self.base_cpus.contains(&waiter_cpus[0]));
        waiter.finish();
        assert!(!leaf.try_exists().unwrap(), "waiter leaf was not removed: {leaf:?}");
    }

    fn await_return(self, b: &Boxed, raised_at: u64) {
        assert!(memory(&self.leaf, "memory.current") < 100 * MIB, "quiet shell tree must use less than 100 MiB");
        let change = observe("idle memory return", || {
            let lease = row(b, "tree");
            (lease["last_change"]["reason"] == "idle" && lease["grant"]["current"]["memory_mib"] == BASE_MIB).then(|| lease["last_change"].clone())
        });
        assert!(change["elapsed_ms"].as_u64().unwrap() >= raised_at + IDLE_WINDOW_MS, "returned memory before 20 clean intervals: {change}");
        assert_eq!(memory(&self.leaf, "memory.high"), BASE_MIB * MIB);
        self.check_cpus(&self.base_cpus);
        self.job.finish();
        assert!(!self.leaf.try_exists().unwrap(), "tree leaf was not removed: {:?}", self.leaf);
    }
}

fn pressure_relief(b: &Boxed, origin: &Path) {
    let mut worker = LiveJob::spawn(
        b,
        "pressure",
        b.command(&[
            "schedule",
            "run",
            "--label",
            "pressure",
            "--memory-mib",
            &BASE_MIB.to_string(),
            "--",
            "/usr/bin/python3",
            "-I",
            "-S",
            "-c",
            PRESSURE,
            &(TOUCH_MIB * MIB).to_string(),
        ]),
    );
    let pid = marker_pid(b, "pressure.pid");
    let leaf = private_leaf(pid, &row(b, "pressure"), origin);
    assert_eq!(memory(&leaf, "memory.high"), BASE_MIB * MIB);
    worker.input.as_mut().unwrap().write_all(b"touch\n").unwrap();
    observe("automatic memory relief after a memory.high event", || {
        let lease = row(b, "pressure");
        (lease["last_change"]["reason"] == "memory_pressure" && lease["grant"]["current"]["memory_mib"] == RELIEF_MIB).then_some(())
    });
    assert_eq!(memory(&leaf, "memory.high"), RELIEF_MIB * MIB);
    let events = fs::read_to_string(leaf.join("memory.events")).unwrap();
    let high: u64 = events.lines().find_map(|line| line.strip_prefix("high ")).unwrap().parse().unwrap();
    assert!(high > 0, "relief must follow a real memory.high event: {events}");
    assert!(events.lines().any(|line| line == "oom 0"), "fixture must not trigger OOM: {events}");
    assert_eq!(cgroup_of(pid), leaf);
    worker.finish();
    assert!(!leaf.try_exists().unwrap(), "pressure leaf was not removed: {leaf:?}");
}

pub(super) fn delegated_live_resize() {
    let b = Boxed::new("delegated-live");
    b.caps(LIVE_CPUS, LIVE_MEMORY_MIB);
    let origin = require_delegation(&b);
    assert!(Path::new("/usr/bin/python3").is_file(), "live memory pressure fixture requires /usr/bin/python3");
    let tree = Tree::spawn(&b, &origin);
    let raised_at = tree.resize(&b);
    tree.yield_cpu(&b, &origin);
    tree.await_return(&b, raised_at);
    pressure_relief(&b, &origin);
    assert!(b.rows().is_empty());
}

/// Pause the supervisor in drain. Another process must not rely on a lagging drift flag.
#[test]
#[ignore = "requires an isolated delegated memory controller with verified sibling placement"]
fn a_memory_only_drain_protects_competing_admission_before_the_next_owner_tick() {
    let b = Boxed::new("private-drain");
    b.caps(2, LIVE_MEMORY_MIB);
    let script = "exec 3<&0; /bin/sh -c 'trap \"\" TERM; echo $$ > drain.worker; read -r line || :' <&3 & exit 0";
    let mut job =
        LiveJob::spawn(&b, "drain", b.command(&["schedule", "run", "--label", "drain", "--cpu", "1", "--memory-mib", "128", "--", "/bin/sh", "-c", script]));
    let worker = marker_pid(&b, "drain.worker");
    let lease = observe("leader to enter drain", || {
        let lease = row(&b, "drain");
        (lease["phase"] == "draining").then_some(lease)
    });
    assert_eq!(lease["grant"]["backend"], "cgroup+affinity");
    let leaf = cgroup_of(worker);
    let origin = cgroup_of(std::process::id());
    assert!(origin.ends_with("borg-origin"));
    assert_eq!(leaf, origin.parent().unwrap().join(format!("borg-{}-{}", job.owner.id(), lease["ticket"])));
    assert_eq!(memory(&leaf, "memory.high"), BASE_MIB * MIB);
    job.pause();
    let contender = || b.command(&["schedule", "run", "--cpu", "1", "--memory-mib", "256", "--wait-seconds", "0", "--", "/usr/bin/true"]);
    success(contender());
    let peer = LiveJob::spawn(
        &b,
        "peer",
        b.command(&["schedule", "run", "--label", "peer", "--cpu", "1", "--memory-mib", "128", "--", "/bin/sh", "-c", "echo $$ > peer.pid; read -r line || :"]),
    );
    marker_pid(&b, "peer.pid");
    let peer_row = row(&b, "peer");
    let ticket = peer_row["ticket"].as_u64().unwrap();
    fs::write(leaf.join("memory.high"), (384 * MIB).to_string()).unwrap();
    assert_eq!(row(&b, "drain")["control_drift"], false);
    let (out, receipt) = request_resize(&b, ticket, "--memory-mib", OPERATOR_MIB);
    assert_eq!(out.status.code(), Some(125), "{receipt}: {}", err(&out));
    assert_eq!(receipt["reason"], "busy");
    assert_eq!(row(&b, "peer")["revision"], peer_row["revision"], "refuse before posting a revision");
    fs::write(leaf.join("memory.high"), (BASE_MIB * MIB).to_string()).unwrap();
    applied(&b, ticket, "--memory-mib", OPERATOR_MIB);
    peer.finish();
    fs::write(leaf.join("memory.high"), (384 * MIB).to_string()).unwrap();
    let refused = contender().output().unwrap();
    assert_eq!(refused.status.code(), Some(125), "{}", err(&refused));
    fs::write(leaf.join("memory.high"), (BASE_MIB * MIB).to_string()).unwrap();
    success(contender());
    job.signal(libc::SIGCONT);
    job.finish();
    assert!(!leaf.try_exists().unwrap());
}

const WIDEN_AFFINITY: &str = r#"
import os, sys, time
with open('wide.pid', 'w') as out: print(os.getpid(), file=out)
while not os.path.exists('widen'): time.sleep(0.01)
os.sched_setaffinity(0, map(int, sys.argv[1].split(',')))
if os.fork() == 0:
    with open('worker.pid', 'w') as out: print(os.getpid(), file=out)
    sys.stdin.buffer.readline()
else:
    while not os.path.exists('exit'): time.sleep(0.01)
"#;

struct WideTree {
    job: LiveJob,
    leader: Task,
    wide_mask: [u64; 2],
}

impl WideTree {
    fn spawn(b: &Boxed) -> Self {
        b.caps(2, LIVE_MEMORY_MIB);
        let original = cpu_ids(std::process::id());
        let [first, second, ..] = original.as_slice() else { panic!("requires two eligible CPU lanes") };
        let wide_mask = [*first, *second];
        let mask = format!("{first},{second}");
        let job = LiveJob::spawn(
            b,
            "wide",
            b.command(&[
                "schedule",
                "run",
                "--label",
                "wide",
                "--cpu",
                "1",
                "--memory-mib",
                "64",
                "--",
                "/usr/bin/python3",
                "-I",
                "-S",
                "-c",
                WIDEN_AFFINITY,
                &mask,
            ]),
        );
        let leader = Task::capture(marker_pid(b, "wide.pid"));
        let lease = row(b, "wide");
        assert_eq!(lease["child"], json!({"pid": leader.pid, "birth": leader.birth}));
        assert!(matches!(lease["grant"]["backend"].as_str(), Some("affinity" | "cgroup+affinity")), "need static affinity: {lease}");
        assert_eq!(cpu_ids(leader.pid), wide_mask[..1]);
        Self { job, leader, wide_mask }
    }

    fn widen(&self, b: &Boxed) -> Task {
        fs::write(b.work().join("widen"), "").unwrap();
        let worker = Task::capture(marker_pid(b, "worker.pid"));
        self.check_worker(worker);
        assert_eq!(cpu_ids(self.leader.pid), self.wide_mask);
        worker
    }

    fn check_worker(&self, worker: Task) {
        assert!(worker.live(), "the same worker must survive and still occupy both CPU lanes");
        assert_eq!(cpu_ids(worker.pid), self.wide_mask);
    }
}

fn contender(b: &Boxed, wait: &str, expected: i32) {
    let marker = b.work().join("contender.started");
    let out = b
        .command(&["schedule", "run", "--cpu", "1", "--memory-mib", "64", "--wait-seconds", wait, "--", "/bin/sh", "-c", "echo started > contender.started"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(expected), "{out:?}");
    if expected == 0 {
        assert_eq!(fs::read_to_string(&marker).unwrap(), "started\n");
        fs::remove_file(marker).unwrap();
    } else {
        assert!(err(&out).contains("timed out waiting for capacity"), "{out:?}");
        assert!(!marker.exists(), "a refused contender must not start");
    }
}

#[test]
#[ignore = "requires a static Linux affinity backend, Python and two allowed CPUs"]
fn an_escaped_workers_affinity_stays_charged_after_the_leader_exits() {
    let b = Boxed::new("escaped-mask");
    let tree = WideTree::spawn(&b);
    let worker = tree.widen(&b);
    observe("leader's affinity violation", || row(&b, "wide")["control_drift"].as_bool().filter(|v| *v));
    fs::write(b.work().join("exit"), "").unwrap();
    observe("draining", || (row(&b, "wide")["phase"] == "draining").then_some(()));
    contender(&b, "1", 125);
    tree.check_worker(worker);
    tree.job.finish();
    contender(&b, "0", 0);
}

#[test]
#[ignore = "requires a static Linux affinity backend, Python and two allowed CPUs"]
fn a_competitor_observed_affinity_escape_stays_charged_through_drain() {
    let b = Boxed::new("competitor-observed-mask");
    let mut tree = WideTree::spawn(&b);
    tree.job.pause();
    contender(&b, "0", 0);
    let worker = tree.widen(&b);
    let before = b.queue();
    assert_eq!(row(&b, "wide")["control_drift"], false);
    contender(&b, "0", 125);
    let after = b.queue();
    assert_eq!(after["next"], before["next"]);
    assert_eq!(after["cadence"], before["cadence"]);
    assert_eq!(row(&b, "wide")["control_drift"], true);

    fs::write(b.work().join("exit"), "").unwrap();
    observe("leader exit while the owner is paused", || (tree.leader.state() == Some(b'Z')).then_some(()));
    assert_eq!(row(&b, "wide")["phase"], "running");
    tree.check_worker(worker);
    contender(&b, "0", 125);
    tree.job.signal(libc::SIGCONT);
    observe("draining", || (row(&b, "wide")["phase"] == "draining").then_some(()));
    contender(&b, "0", 125);
    tree.check_worker(worker);
    tree.job.finish();
    assert!(!worker.live());
    assert!(b.rows().is_empty());
    contender(&b, "0", 0);
}

#[test]
#[ignore = "requires private delegated memory with static affinity, Python and two allowed CPUs"]
fn a_refused_resize_also_fences_an_escape_for_other_owners() {
    let b = Boxed::new("resize-observed-mask");
    let mut tree = WideTree::spawn(&b);
    tree.job.pause();
    let before = row(&b, "wide");
    assert_eq!(before["grant"]["backend"], "cgroup+affinity");
    let worker = tree.widen(&b);
    let (out, receipt) = request_resize(&b, before["ticket"].as_u64().unwrap(), "--memory-mib", BASE_MIB);
    assert_eq!((out.status.code(), receipt["reason"].as_str()), (Some(125), Some("busy")));
    assert_eq!(row(&b, "wide")["revision"], before["revision"]);
    fs::write(b.work().join("exit"), "").unwrap();
    observe("leader exit after rejected resize", || (tree.leader.state() == Some(b'Z')).then_some(()));
    contender(&b, "0", 125);
    tree.check_worker(worker);
    tree.job.signal(libc::SIGCONT);
    tree.job.finish();
    contender(&b, "0", 0);
}

const LEAVE_LEAF: &str = r#"
import os, signal, sys

def note(name):
    with open(name, 'w') as marker: print(os.getpid(), file=marker)

signal.signal(signal.SIGTERM, lambda *_: note('term.pid'))
note('escape.pid')
if sys.stdin.buffer.readline():
    with open(sys.argv[1] + '/cgroup.procs', 'w') as group: group.write('0\n')
    note('moved.pid')
    sys.stdin.buffer.readline()
"#;

fn read_calls(pid: u32) -> u64 {
    let io = fs::read_to_string(format!("/proc/{pid}/io")).unwrap();
    io.lines().find_map(|line| line.strip_prefix("syscr: ")).unwrap().parse().unwrap()
}

fn await_grace_sample(job: &LiveJob, leader: Task) {
    let owner = Task::capture(job.owner.id());
    let previous = read_calls(owner.pid);
    // Once TERM has been forwarded, the live leader makes the rest of the grace loop idle
    // between counter reads. Require a new read pass and a sleeping owner before probing.
    observe("owner sampled the still-live leader during cancellation", || {
        assert!(leader.live(), "leader exited before the grace-period probe");
        (read_calls(owner.pid) > previous && owner.state() == Some(b'S')).then_some(())
    });
}

#[test]
#[ignore = "requires an isolated delegated cpuset and memory hierarchy, Python and three allowed CPUs"]
fn a_cpuset_escape_stays_charged_during_cancellation_grace() {
    let b = Boxed::new("cpuset-grace");
    b.caps(LIVE_CPUS, LIVE_MEMORY_MIB);
    let origin = require_delegation(&b);
    let mut cmd = b.command(&["schedule", "run", "--label", "escape", "--memory-mib", "128", "--", "/usr/bin/python3", "-I", "-S", "-c", LEAVE_LEAF]);
    cmd.arg(&origin);
    let mut job = LiveJob::spawn(&b, "escape", cmd);
    let leader = Task::capture(marker_pid(&b, "escape.pid"));
    let lease = row(&b, "escape");
    let leaf = private_leaf(leader.pid, &lease, &origin);
    assert_eq!(lease["child"]["birth"], leader.birth);
    assert_eq!(lease["grant"]["current"]["cpu"], 2);
    contender(&b, "0", 0); // A genuine spare lane while the same job is contained.

    // Let the fixture move itself with PID 0; never write a PID from the marker to cgroup.procs.
    job.input.as_mut().unwrap().write_all(b"move\n").unwrap();
    assert_eq!(marker_pid(&b, "moved.pid"), leader.pid);
    assert!(leader.live());
    assert_eq!(cgroup_of(leader.pid), origin);
    assert!(fs::read_to_string(leaf.join("cgroup.procs")).unwrap().is_empty());
    observe("owner detected escape", || (row(&b, "escape")["control_drift"] == true).then_some(()));
    job.signal(libc::SIGTERM);
    assert_eq!(marker_pid(&b, "term.pid"), leader.pid);
    contender(&b, "0", 125);
    await_grace_sample(&job, leader);
    assert_eq!(row(&b, "escape")["control_drift"], true, "cancellation must not clear live escape evidence");
    contender(&b, "0", 125);
    assert!(leader.live(), "the refusal must occur before escalation and leader exit");
    assert_eq!(row(&b, "escape")["phase"], "running");

    job.exit(128 + libc::SIGKILL);
    assert!(!leader.live());
    assert!(!leaf.try_exists().unwrap());
    assert!(b.rows().is_empty());
    contender(&b, "0", 0);
}

#[test]
#[ignore = "requires private delegated cpuset and memory control"]
fn covered_live_narrowing_allows_recall_but_not_an_unchanged_receipt() {
    let b = Boxed::new("reduced-loan");
    b.caps(LIVE_CPUS, LIVE_MEMORY_MIB);
    let origin = require_delegation(&b);
    let tree = Tree::spawn(&b, &origin);
    applied(&b, tree.ticket, "--cpu", 3);
    let narrowed = format!("{},{}", tree.base_cpus[0], tree.base_cpus[1]);
    fs::write(tree.leaf.join("cpuset.cpus"), narrowed).unwrap();
    let (out, receipt) = request_resize(&b, tree.ticket, "--cpu", 3);
    assert_eq!(out.status.code(), Some(125), "{receipt}");
    assert_eq!(receipt["result"], "refused");
    assert_eq!(row(&b, "tree")["control_drift"], false);
    tree.yield_cpu(&b, &origin);
    tree.job.finish();
}

fn capacity_refused((out, receipt): (Output, Value), revision: u64) {
    assert_eq!(out.status.code(), Some(125), "{receipt}: {}", err(&out));
    assert_eq!(receipt["result"], "refused");
    assert_eq!(receipt["reason"], "capacity");
    assert_eq!(receipt["revision"], revision);
    assert_eq!(receipt["cpu"], 2);
    assert_eq!(receipt["memory_mib"], BASE_MIB);
}

fn untouched_grant(b: &Boxed, tree: &Tree, before: &Value, revision: u64) {
    let after = row(b, "tree");
    for field in ["grant", "changes", "last_change"] {
        assert_eq!(after[field], before[field], "refusal touched {field}: {after}");
    }
    assert_eq!(after["revision"], revision);
    assert!(after["mailbox"].is_null() && after["pending"].is_null(), "left a speculative charge: {after}");
    tree.check_cpus(&tree.base_cpus);
    assert_eq!(memory(&tree.leaf, "memory.high"), BASE_MIB * MIB);
}

fn check_quota_growth(b: &Boxed, tree: &mut Tree, file: &Path, restricted: &str, target: (&str, u64)) {
    let before = row(b, "tree");
    let posted = before["revision"].as_u64().unwrap() + 1;
    let ticket = tree.ticket;
    let (flag, width) = target;
    tree.job.pause();
    let reply = std::thread::scope(|scope| {
        let request = scope.spawn(|| request_resize(b, ticket, flag, width));
        let staged = observe("resize posted before the quota reduction", || {
            let lease = row(b, "tree");
            (lease["mailbox"]["revision"] == posted || request.is_finished()).then_some(lease)
        });
        assert_eq!(staged["mailbox"]["revision"], posted, "growth must fit before the quota is reduced");
        fs::write(file, restricted).unwrap();
        tree.job.signal(libc::SIGCONT);
        request.join().unwrap()
    });
    capacity_refused(reply, posted);
    untouched_grant(b, tree, &before, posted);

    // With the tighter quota already present, the caller must refuse before posting a revision.
    capacity_refused(request_resize(b, ticket, flag, width), posted);
    untouched_grant(b, tree, &before, posted);
}

#[test]
#[ignore = "requires private CPU, memory and cpuset controllers"]
fn a_temporary_leaf_quota_change_breaks_comparisons_even_when_restored() {
    // Baselines: the reduced quotas still cover the initial grant but not the requested growth.
    const LEAF_MEMORY_LIMIT_MIB: u64 = 256;
    const GROWTH_TARGET_MIB: u64 = 384;
    let memory_limit = (LEAF_MEMORY_LIMIT_MIB * MIB).to_string();
    let cases = [("cpu.max", "200000 100000", ("--cpu", u64::from(LIVE_CPUS))), ("memory.max", memory_limit.as_str(), ("--memory-mib", GROWTH_TARGET_MIB))];
    for (name, restricted, target) in cases {
        let b = Boxed::new(name);
        b.caps(LIVE_CPUS, LIVE_MEMORY_MIB);
        let origin = require_delegation(&b);
        let mut tree = Tree::spawn(&b, &origin);
        let file = tree.leaf.join(name);
        let original = fs::read_to_string(&file).unwrap();
        check_quota_growth(&b, &mut tree, &file, restricted, target);
        // The owner must have sampled the tighter quota before it can answer this request.
        let (out, receipt) = request_resize(&b, tree.ticket, "--cpu", 2);
        assert!(out.status.success() && receipt["result"] == "unchanged", "{receipt}");
        fs::write(file, original).unwrap();
        tree.job.finish();
        assert!(!tree.leaf.try_exists().unwrap());
        let data: Value = serde_json::from_slice(&fs::read(b.state("history.json")).unwrap()).unwrap();
        let profile = &data["profiles"].as_object().unwrap().values().next().unwrap()["profile"];
        let sample = &profile["recent"][0];
        assert_eq!(sample["stability"], "capacity_changed", "{name}: {sample}");
        assert_eq!(sample["quality"], "cgroup", "a tree that stayed whole still teaches memory: {sample}");
        assert!(sample["peak_mib"].as_u64().unwrap() > 0);
    }
}

// Only the command's new, private leaf is delegated further. The leader remains inside
// that hierarchy, so the outer grant still applies while the worker hits its own limit.
const NESTED_HIGH: &str = r#"
import os, sys
from pathlib import Path
job = Path('/sys/fs/cgroup') / Path('/proc/self/cgroup').read_text().strip().split('::/', 1)[1]
assert job.name == 'borg-%d-%s' % (os.getppid(), os.environ['BORG_SCHEDULE_TICKET'])
child = job / 'worker'
child.mkdir()
(child / 'cgroup.procs').write_text('0')
try:
    (job / 'cgroup.subtree_control').write_text('+memory')
    (child / 'memory.high').write_text(str(64 * 1024**2))
    # Just over the limit: the kernel slows a worker down by how far it exceeds it.
    pages = bytearray(66 * 1024**2)
    Path('nested.pid').write_text(str(os.getpid()) + '\n')
    sys.stdin.buffer.readline()
finally:
    (job / 'cgroup.subtree_control').write_text('-memory')
    (job / 'cgroup.procs').write_text('0')
    child.rmdir()
"#;

#[test]
#[ignore = "requires private re-delegable memory, hierarchical events, cpuset and Python"]
fn a_nested_worker_throttle_does_not_inflate_the_outer_limit() {
    let b = Boxed::new("nested-high");
    b.caps(LIVE_CPUS, LIVE_MEMORY_MIB);
    let origin = require_delegation(&b);
    let args = ["/usr/bin/python3", "-I", "-S", "-c", NESTED_HIGH];
    let mut cmd = b.command(&["schedule", "run", "--label", "nested", "--memory-mib", "448", "--"]);
    cmd.args(args);
    let job = LiveJob::spawn(&b, "nested", cmd);
    let pid = marker_pid(&b, "nested.pid");
    let lease = row(&b, "nested");
    let ticket = lease["ticket"].as_u64().unwrap();
    let leaf = origin.parent().unwrap().join(format!("borg-{}-{ticket}", job.owner.id()));
    assert_eq!(cgroup_of(pid), leaf.join("worker"));
    let high =
        |name: &str| -> u64 { fs::read_to_string(leaf.join(name)).unwrap().lines().find_map(|line| line.strip_prefix("high ")).unwrap().parse().unwrap() };
    let local = high("memory.events.local");
    let tree = high("memory.events");
    eprintln!("job high={local}, tree high={tree}");
    assert!(tree > 0 && local == 0);
    // A round trip ensures the owner sampled the nested event while the worker was present.
    let (out, reply) = request_resize(&b, ticket, "--cpu", 2);
    assert!(out.status.success() && reply["result"] == "unchanged", "{reply}");
    assert_eq!(memory(&leaf, "memory.high"), 448 * MIB);
    job.finish();
    assert!(!leaf.try_exists().unwrap());
    let data: Value = serde_json::from_slice(&fs::read(b.state("history.json")).unwrap()).unwrap();
    let sample = &data["profiles"].as_object().unwrap().values().next().unwrap()["profile"]["recent"][0];
    assert_eq!(sample["caveats"]["memory_pressure"], true);
    assert!(sample["high_mib"].is_null());
    let mut estimate = b.command(&["schedule", "estimate", "--json", "--memory-mib", "448", "--"]);
    estimate.args(args);
    let next: Value = serde_json::from_slice(&success(estimate).stdout).unwrap();
    assert_eq!(next["samples"], 1);
    assert_eq!(next["memory_mib"], 448);
    assert_eq!(next["feasible"], true);
}

const PACKAGE: &str = "borg_schedule_io_fixture";

fn tool(name: &str) -> PathBuf {
    if let Ok(out) = Command::new("rustup").args(["which", name]).output()
        && out.status.success()
    {
        let path = PathBuf::from(OsString::from_vec(out.stdout.strip_suffix(b"\n").unwrap_or(&out.stdout).to_vec()));
        assert!(path.is_absolute() && path.is_file(), "rustup which {name} did not return an absolute executable: {path:?}");
        return path;
    }
    let path = std::env::var_os("PATH").expect("Rust toolchain needs rustup or installed executables on PATH");
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|path| path.is_absolute() && path.is_file())
        .unwrap_or_else(|| panic!("could not resolve an absolute path for {name}"))
}

fn build_workspace() -> Boxed {
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    fs::create_dir_all(&target).unwrap();
    let mut template = target.join("borg-cold-io-XXXXXX").into_os_string().into_vec();
    template.push(0);
    // SAFETY: this is a writable, NUL-terminated mkdtemp template inside the worktree target.
    assert!(!unsafe { libc::mkdtemp(template.as_mut_ptr().cast()) }.is_null());
    template.pop();
    let workspace = Boxed(PathBuf::from(OsString::from_vec(template)));
    // cargo new can add a member to its enclosing workspace. Give it a disposable one, never Borg's.
    fs::write(workspace.path("Cargo.toml"), "[workspace]\nresolver = \"3\"\n").unwrap();
    workspace
}

struct RustBuild {
    workspace: Boxed,
    cargo: PathBuf,
    rustc: PathBuf,
    home: PathBuf,
}

impl RustBuild {
    fn new(b: &Boxed, cargo: PathBuf, rustc: PathBuf) -> Self {
        let home = b.path("cargo-home");
        fs::create_dir(&home).unwrap();
        let fixture = Self { workspace: build_workspace(), cargo, rustc, home };
        let mut command = Command::new(&fixture.cargo);
        command
            .env_clear()
            .env("HOME", b.path("home"))
            .env("PATH", "/usr/bin:/bin")
            .env("USER", "borg-fixture")
            .env("CARGO_HOME", b.path("scaffold-cargo-home"))
            .env("RUSTC", &fixture.rustc)
            .current_dir(&fixture.workspace.0)
            .args(["new", "--lib", "--vcs", "none", PACKAGE]);
        success(command);
        fixture
    }

    fn scoped(&self, b: &Boxed, args: &[&str]) -> Command {
        let mut cmd = b.command(args);
        cmd.current_dir(self.workspace.path(PACKAGE)).arg(&self.cargo).args(["build", "--offline"]);
        cmd.env("CARGO_HOME", &self.home).env("CARGO_TARGET_DIR", self.workspace.path("build")).env("RUSTC", &self.rustc);
        cmd
    }

    fn artifact(&self) -> PathBuf {
        self.workspace.path("build/debug/libborg_schedule_io_fixture.rlib")
    }

    fn run(&self, b: &Boxed, phase: &str, samples: u64) {
        let job = LiveJob::spawn(b, phase, self.scoped(b, &["schedule", "run", "--label", "rust-build", "--"]));
        // The CLI's one sampling interval runs concurrently with the build. A short job can finish
        // before the second snapshot; its exit report then supplies any available per-job evidence.
        let status = b.status();
        assert!(status["io"].is_object(), "status must report host I/O (nullable counters): {status}");
        let running = status["running"].as_array().unwrap().iter().find(|r| r["label"] == "rust-build");
        let job_io = running.map_or(&Value::Null, |row| &row["io"]);
        eprintln!("{phase} status: host I/O {}, job I/O {job_io}", status["io"]);
        let completion = job.finish();
        eprintln!("{phase} completion:\n{completion}");
        assert!(
            completion.lines().any(|line| line.contains(" I/O peak_dev_tps=") && line.contains(" stall_pct=")),
            "successful {phase} build must report completion I/O, even when unavailable"
        );
        let estimate = success(self.scoped(b, &["schedule", "estimate", "--json", "--"]));
        let estimate: Value = serde_json::from_slice(&estimate.stdout).unwrap();
        assert_eq!(estimate["samples"], samples, "both runs must train the same exact-argv profile");
    }
}

pub(super) fn cold_rust_io() {
    // Resolve real toolchain binaries before giving any subprocess a private HOME and Cargo home.
    let (cargo, rustc) = (tool("cargo"), tool("rustc"));
    let b = Boxed::new("cold-rust-io");
    b.caps(2, LIVE_MEMORY_MIB);
    let build = RustBuild::new(&b, cargo, rustc);
    let artifact = build.artifact();
    assert!(!build.workspace.path("build").try_exists().unwrap(), "cold build starts with no target directory");
    build.run(&b, "cold", 1);
    let cold = fs::metadata(&artifact).unwrap();
    assert!(cold.is_file() && cold.len() > 0);
    build.run(&b, "warm", 2);
    let warm = fs::metadata(&artifact).unwrap();
    assert_eq!(cold.ino(), warm.ino(), "warm Cargo build replaced the artifact");
    assert_eq!(cold.modified().unwrap(), warm.modified().unwrap(), "warm Cargo build rewrote the artifact");
    assert!(b.rows().is_empty());
}
