//! Real process cuts in a disposable cgroup v2 guest. An arrived marker identifies the owner
//! that crossed the boundary; assertions use the published queue, Linux state and CLI receipts.

use super::*;
use std::fs::{File, TryLockError};
use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};

const PEER_MIB: u64 = 192;
const CUT_MIB: u64 = 320;
const INITIAL_MIB: u64 = 384;

#[derive(Clone, Copy)]
enum Mode {
    Cpuset,
    MemoryOnly,
}

#[derive(Clone, Copy)]
enum Growth {
    Cpu,
    Ram,
}

impl Growth {
    fn target(self) -> (&'static str, u64) {
        match self {
            Self::Cpu => ("--cpu", 3),
            Self::Ram => ("--memory-mib", OPERATOR_MIB),
        }
    }

    fn caps(self, cut: bool) -> (u32, u64) {
        match (self, cut) {
            (Self::Cpu, false) => (4, LIVE_MEMORY_MIB),
            (Self::Cpu, true) => (3, LIVE_MEMORY_MIB),
            (Self::Ram, false) => (3, INITIAL_MIB),
            (Self::Ram, true) => (3, CUT_MIB),
        }
    }

    fn mode(self) -> Mode {
        match self {
            Self::Cpu => Mode::Cpuset,
            Self::Ram => Mode::MemoryOnly,
        }
    }

    fn demand(self) -> Value {
        match self {
            Self::Cpu => json!({"cpu": 3, "memory_mib": BASE_MIB}),
            Self::Ram => json!({"cpu": 2, "memory_mib": OPERATOR_MIB}),
        }
    }
}

const DECIDING: &str = "deciding";
const ISSUED: &str = "issued";
const MEMBERSHIP: &str = "membership";
const WRITTEN: &str = "written";
const CERTIFYING: &str = "certifying";

struct Fixture {
    b: Boxed,
    mode: Mode,
    origin: PathBuf,
    barriers: PathBuf,
}

impl Fixture {
    fn new(name: &str, mode: Mode, caps: (u32, u64)) -> Self {
        let b = Boxed::new(name);
        b.caps(caps.0, caps.1);
        let origin = cgroup_of(std::process::id());
        assert!(origin.ends_with("borg-origin"), "requires a private cgroup v2 guest: {origin:?}");
        let enabled = fs::read_to_string(origin.parent().unwrap().join("cgroup.subtree_control")).unwrap();
        let controllers = enabled.split_whitespace().collect::<Vec<_>>();
        for (name, needed) in [("memory", true), ("cpu", matches!(mode, Mode::Cpuset)), ("cpuset", matches!(mode, Mode::Cpuset))] {
            assert_eq!(controllers.contains(&name), needed, "wrong private controller mode: {controllers:?}");
        }
        assert!(cpu_ids(std::process::id()).len() >= 4, "needs four eligible lanes");
        let barriers = b.work().join("barriers");
        fs::create_dir(&barriers).unwrap();
        Self { b, mode, origin, barriers: barriers.canonicalize().unwrap() }
    }

    fn arm(&self, name: &str) {
        File::create_new(self.barriers.join(format!("{name}.arm"))).unwrap();
    }

    fn arrived(&self, tree: &Tree, name: &str) {
        let owner = Task::capture(tree.job.owner.id());
        let marker = self.barriers.join(format!("{name}.arrived"));
        observe(name, || {
            assert!(owner.live(), "owner died before {name}");
            let pid = fs::read_to_string(&marker).ok()?.trim().parse::<u32>().ok()?;
            assert_eq!(pid, owner.pid, "wrong process reached {name}");
            Some(())
        });
    }

    fn release(&self, name: &str) {
        File::create_new(self.barriers.join(format!("{name}.release"))).unwrap();
    }

    fn leaf(&self, label: &str, pid: u32) -> PathBuf {
        let lease = row(&self.b, label);
        if matches!(self.mode, Mode::Cpuset) {
            return private_leaf(pid, &lease, &self.origin);
        }
        assert_eq!(lease["phase"], "running");
        assert_eq!(lease["child"]["pid"], pid);
        assert_eq!(lease["grant"]["backend"], "cgroup+affinity", "need verified delegated memory control: {lease}");
        let leaf = cgroup_of(pid);
        assert_eq!(leaf, self.origin.parent().unwrap().join(format!("borg-{}-{}", lease["owner"]["pid"], lease["ticket"])));
        leaf
    }

    fn tree(&self, argv: &[&str]) -> Tree {
        let mut cmd = self.b.command(&["schedule", "run", "--label", "tree", "--memory-mib", "128", "--"]);
        cmd.env("BORG_TEST_BARRIER", &self.barriers).args(argv);
        let job = LiveJob::spawn(&self.b, "tree", cmd);
        let pids = [marker_pid(&self.b, "tree.leader"), marker_pid(&self.b, "tree.descendant")];
        let leaf = self.leaf("tree", pids[0]);
        let ticket = row(&self.b, "tree")["ticket"].as_u64().unwrap();
        let base_cpus = cpu_ids(pids[0]);
        assert_eq!(base_cpus.len(), 2);
        let tree = Tree { job, pids, leaf, ticket, base_cpus };
        self.kernel(&tree, &tree.base_cpus, BASE_MIB);
        tree
    }

    fn quiet_tree(&self) -> Tree {
        self.tree(&["/bin/sh", "-c", TREE])
    }

    /// A one-lane job that was admitted and now stands before `step`. `prefix` wraps Borg itself.
    fn at_launch(&self, label: &str, step: &str, prefix: &[&str]) -> LiveJob {
        self.arm(step);
        let script = format!("echo $$ > {label}.pid; read -r line || :");
        let mut cmd = self.b.command(&["schedule", "run", "--label", label, "--cpu", "1", "--memory-mib", "64", "--", "/bin/sh", "-c", &script]);
        if let Some((tool, args)) = prefix.split_first() {
            let mut outer = Command::new(tool);
            outer.args(args).arg(cmd.get_program()).args(cmd.get_args()).current_dir(self.b.work());
            outer.env_clear().envs(cmd.get_envs().filter_map(|(name, value)| Some((name, value?))));
            cmd = outer;
        }
        cmd.env("BORG_TEST_BARRIER", &self.barriers);
        let job = LiveJob::spawn(&self.b, label, cmd);
        observe(step, || self.barriers.join(format!("{step}.arrived")).exists().then_some(()));
        job
    }

    fn hold_queue(&self) -> File {
        let queue = File::options().read(true).write(true).open(self.b.state("queue.json.lock")).unwrap();
        queue.lock().unwrap();
        queue
    }

    fn kernel(&self, tree: &Tree, mask: &[u64], mib: u64) {
        if matches!(self.mode, Mode::Cpuset) {
            tree.check_cpus(mask);
            let requested = fs::read_to_string(tree.leaf.join("cpuset.cpus")).unwrap();
            assert!(cpu_list(&requested).eq(mask.iter().copied()), "wrong requested cpuset: {requested}");
        } else {
            for pid in tree.pids {
                assert_eq!(cgroup_of(pid), tree.leaf);
                assert_eq!(cpu_ids(pid), mask);
            }
        }
        assert_eq!(memory(&tree.leaf, "memory.high"), mib * MIB);
    }

    fn finish(&self, tree: Tree) {
        tree.job.finish();
        assert!(!tree.leaf.exists(), "job leaf retained after a verified drain: {:?}", tree.leaf);
        assert!(self.b.rows().is_empty(), "charge retained after drain: {:?}", self.b.queue());
    }

    fn peer(&self) -> (LiveJob, u64) {
        let job = LiveJob::spawn(
            &self.b,
            "peer",
            self.b.command(&[
                "schedule",
                "run",
                "--label",
                "peer",
                "--cpu",
                "1",
                "--memory-mib",
                "192",
                "--",
                "/bin/sh",
                "-c",
                "echo $$ > peer.pid; read -r line || :",
            ]),
        );
        let pid = marker_pid(&self.b, "peer.pid");
        assert_eq!(memory(&self.leaf("peer", pid), "memory.high"), PEER_MIB * MIB);
        let ids = cpu_ids(pid);
        assert_eq!(ids.len(), 1);
        (job, ids[0])
    }

    fn status(&self, ticket: u64) -> Value {
        self.b.status()["running"].as_array().unwrap().iter().find(|job| job["ticket"] == ticket).unwrap().clone()
    }

    fn compete(&self, mib: u64, code: i32) {
        let marker = self.b.work().join("competitor.started");
        let cmd = self.b.command(&[
            "schedule",
            "run",
            "--cpu",
            "1",
            "--memory-mib",
            &mib.to_string(),
            "--wait-seconds",
            "0",
            "--",
            "/bin/sh",
            "-c",
            "echo started > competitor.started",
        ]);
        LiveJob::spawn(&self.b, "competitor", cmd).exit(code);
        if code == 0 {
            assert_eq!(fs::read_to_string(&marker).unwrap(), "started\n");
            fs::remove_file(marker).unwrap();
        } else {
            assert!(!marker.exists(), "conflicting work started despite refusal");
        }
    }
}

struct Resize {
    job: LiveJob,
    stdout: PathBuf,
    ticket: u64,
    revision: u64,
}

impl Resize {
    fn post(f: &Fixture, tree: &Tree, growth: Growth) -> Self {
        let (flag, target) = growth.target();
        let ticket = tree.ticket;
        let revision = row(&f.b, "tree")["revision"].as_u64().unwrap() + 1;
        let stdout = f.b.work().join("resize.stdout");
        let stderr = f.b.work().join("resize.stderr");
        let owner =
            f.b.command(&["schedule", "resize", &ticket.to_string(), flag, &target.to_string(), "--json"])
                .stdout(File::create(&stdout).unwrap())
                .stderr(File::create(&stderr).unwrap())
                .spawn()
                .unwrap();
        Self { job: LiveJob { owner, input: None, stderr }, stdout, ticket, revision }
    }

    /// Posted and undecided: the owner holds neither lock, and nothing is charged yet.
    fn posted(&self, f: &Fixture) {
        observe("request in the owner's mailbox", || (row(&f.b, "tree")["mailbox"]["revision"] == self.revision).then_some(()));
        assert!(row(&f.b, "tree")["pending"].is_null());
    }

    fn pending(&self, f: &Fixture, step: &str, growth: Growth) -> Value {
        let current = row(&f.b, "tree");
        assert_eq!(current["ticket"], self.ticket);
        assert_eq!(current["step"], step, "wrong published step: {current}");
        let pending = &current["pending"];
        assert_eq!(pending["revision"], self.revision);
        assert_eq!(pending["from"], json!({"cpu": 2, "memory_mib": BASE_MIB}));
        assert_eq!(pending["to"], growth.demand());
        assert_eq!(pending["reason"], "operator");
        pending.clone()
    }

    fn receipt(self, result: &str) -> Value {
        let code = if result == "applied" { 0 } else { 125 };
        let stderr = self.job.exit(code);
        let bytes = fs::read(self.stdout).unwrap();
        let receipt: Value = serde_json::from_slice(&bytes).unwrap_or_else(|error| panic!("missing resize receipt: {error}: {stderr}"));
        assert_eq!(receipt["ticket"], self.ticket);
        assert_eq!(receipt["revision"], self.revision);
        assert_eq!(receipt["result"], result, "{receipt}: {stderr}");
        assert!(!matches!(receipt["reason"].as_str(), Some("timeout" | "state")), "need a committed receipt, not a local fallback: {receipt}");
        if result == "unconfirmed" {
            assert!(receipt["cpu"].is_null() && receipt["memory_mib"].is_null(), "uncertain receipt invented a grant: {receipt}");
        }
        receipt
    }
}

fn assert_capacity_refusal(receipt: &Value) {
    assert_eq!(receipt["reason"], "capacity", "{receipt}");
    assert_eq!(receipt["cpu"], 2);
    assert_eq!(receipt["memory_mib"], BASE_MIB);
}

fn charged_mask(side: &Value) -> Vec<u64> {
    side["cpu_ids"].as_array().unwrap().iter().map(|id| id.as_u64().unwrap()).collect()
}

fn cut_before_decision(growth: Growth, peer_drains: bool) {
    let f = Fixture::new(if peer_drains { "dispatch-peer-drains" } else { "dispatch-peer-remains" }, growth.mode(), growth.caps(false));
    let tree = f.quiet_tree();
    let (peer, peer_id) = f.peer();
    f.arm(DECIDING);
    let resize = Resize::post(&f, &tree, growth);
    f.arrived(&tree, DECIDING);
    resize.posted(&f);
    f.kernel(&tree, &tree.base_cpus, BASE_MIB);
    let caps = growth.caps(true);
    f.b.caps(caps.0, caps.1);
    let mut peer = Some(peer);
    if peer_drains {
        peer.take().unwrap().finish();
        assert_eq!(f.b.rows().len(), 1, "peer charge was not retired before the decision");
    }
    f.release(DECIDING);
    let original = json!({"cpu": 2, "memory_mib": BASE_MIB});
    if peer_drains {
        let receipt = resize.receipt("applied");
        let target = growth.demand();
        assert_eq!((&receipt["cpu"], &receipt["memory_mib"]), (&target["cpu"], &target["memory_mib"]));
        let mask = charged_mask(&row(&f.b, "tree")["grant"]);
        f.kernel(&tree, &mask, receipt["memory_mib"].as_u64().unwrap());
        assert_eq!(f.status(tree.ticket)["charged"], target);
    } else {
        assert_capacity_refusal(&resize.receipt("refused"));
        f.kernel(&tree, &tree.base_cpus, BASE_MIB);
        let status = f.status(tree.ticket);
        assert!(status["pending"].is_null(), "refusal left a speculative charge: {status}");
        assert_eq!(status["charged"], original);
        assert!(cpu_ids(tree.pids[0]).iter().all(|id| *id != peer_id), "refused growth reached a charged ID");
        assert_eq!(f.b.rows().len(), 2, "cap reduction evicted the peer");
        peer.unwrap().finish();
    }
    f.finish(tree);
}

fn cut_before_certification(growth: Growth) {
    let f = Fixture::new("certification-cut", growth.mode(), growth.caps(false));
    let tree = f.quiet_tree();
    let (peer, _) = f.peer();
    f.arm(WRITTEN);
    f.arm(CERTIFYING);
    let resize = Resize::post(&f, &tree, growth);
    f.arrived(&tree, WRITTEN);
    let pending = resize.pending(&f, ISSUED, growth);
    let mask = charged_mask(&pending);
    let raised_mib = pending["to"]["memory_mib"].as_u64().unwrap();
    f.kernel(&tree, &mask, raised_mib);
    f.release(WRITTEN);
    f.arrived(&tree, CERTIFYING);
    let caps = growth.caps(true);
    f.b.caps(caps.0, caps.1);
    f.arm(ISSUED); // Only the subsequent recall can reach this arm.
    let revision = resize.revision;
    f.release(CERTIFYING);
    resize.receipt("unconfirmed");
    f.arrived(&tree, ISSUED);
    let recall = row(&f.b, "tree")["pending"].clone();
    let recall_rev = recall["revision"].as_u64().unwrap();
    assert!(recall_rev > revision, "the excess must be recalled under a fresh revision: {recall}");
    assert_eq!(recall["from"], pending["to"], "the installed target was never accounted for: {recall}");
    assert_eq!(recall["to"], pending["from"]);
    assert_eq!(recall["reason"], "budget");
    assert_eq!(f.status(tree.ticket)["charged"], pending["to"], "do not release the installed excess before recall certification");
    f.kernel(&tree, &mask, raised_mib);
    f.release(ISSUED);
    observe("budget recall certified", || {
        let lease = row(&f.b, "tree");
        (lease["last_change"]["revision"] == recall_rev && lease["pending"].is_null()).then_some(())
    });
    f.kernel(&tree, &tree.base_cpus, BASE_MIB);
    assert_eq!(f.status(tree.ticket)["charged"], pending["from"]);
    peer.finish();
    f.finish(tree);
}

#[test]
#[ignore = "requires a private cgroup v2 guest with cpuset, cpu and memory delegated"]
fn cpu_cap_rechecked_at_decision_and_certification() {
    cut_before_decision(Growth::Cpu, false);
    cut_before_decision(Growth::Cpu, true);
    cut_before_certification(Growth::Cpu);
}

#[test]
#[ignore = "requires a private cgroup v2 guest with only memory delegated"]
fn ram_cap_rechecked_at_decision_and_certification() {
    cut_before_decision(Growth::Ram, false);
    cut_before_decision(Growth::Ram, true);
    cut_before_certification(Growth::Ram);
}

fn assert_unlocked(path: &Path) {
    let file = File::open(path).unwrap();
    observe("queue lock released at kernel boundary", || match file.try_lock() {
        Ok(()) => Some(()),
        Err(TryLockError::WouldBlock) => None,
        Err(TryLockError::Error(error)) => panic!("could not probe {path:?}: {error}"),
    });
}

fn blocked_on_policy(pid: u32, inode: u64) -> bool {
    fs::read_to_string("/proc/locks").unwrap().lines().any(|line| {
        let mut columns = line.split_whitespace().skip(1);
        columns.next() == Some("->")
            && columns.nth(3).and_then(|owner| owner.parse().ok()) == Some(pid)
            && columns.next().and_then(|device| device.rsplit_once(':')?.1.parse().ok()) == Some(inode)
    })
}

fn publisher_during_write(publisher: &[&str]) {
    let name = publisher[0];
    let f = Fixture::new(name, Mode::MemoryOnly, (3, LIVE_MEMORY_MIB));
    let tree = f.quiet_tree();
    let policy = f.b.path(FILE);
    let inode = fs::metadata(policy.with_extension("lock")).unwrap().ino();
    let original = fs::read(&policy).unwrap();
    let queue_lock = f.b.state("queue.json.lock");
    f.arm(ISSUED);
    f.arm(WRITTEN);
    let resize = Resize::post(&f, &tree, Growth::Ram);
    f.arrived(&tree, ISSUED);
    resize.pending(&f, ISSUED, Growth::Ram);
    assert_unlocked(&queue_lock);
    f.kernel(&tree, &tree.base_cpus, BASE_MIB);

    let foreign_home = f.b.path("publisher-home");
    fs::create_dir(&foreign_home).unwrap();
    let mut cmd = f.b.command(publisher);
    cmd.env("HOME", &foreign_home).env("BORG_BIN", BIN).args(["--features", "none", "--max-memory-mib", "384", "--home"]).arg(f.b.path("home"));
    let mut writer = LiveJob::spawn(&f.b, name, cmd);
    let pid = writer.owner.id();
    observe("publisher sleeping on the scheduler's policy inode", || {
        assert!(writer.owner.try_wait().unwrap().is_none(), "{name} exited before lock release: {}", fs::read_to_string(&writer.stderr).unwrap());
        blocked_on_policy(pid, inode).then_some(())
    });
    assert_eq!(fs::read(&policy).unwrap(), original);
    f.release(ISSUED);
    f.arrived(&tree, WRITTEN);
    f.kernel(&tree, &tree.base_cpus, OPERATOR_MIB);
    assert_unlocked(&queue_lock);
    assert!(blocked_on_policy(pid, inode), "{name} obtained E before the owner finished dispatch");
    assert_eq!(fs::read(&policy).unwrap(), original);
    f.release(WRITTEN);
    writer.exit(0);
    let updated: Value = serde_json::from_slice(&fs::read(policy).unwrap()).unwrap();
    assert_eq!(updated["max_memory_mib"], INITIAL_MIB, "{name} did not publish after dispatch");
    assert!(fs::read_dir(foreign_home).unwrap().next().is_none(), "publisher ignored --home");
    resize.receipt("applied");
    assert_eq!(f.status(tree.ticket)["charged"], Growth::Ram.demand());
    f.finish(tree);
}

#[test]
#[ignore = "requires a private cgroup v2 guest with only memory delegated, procfs lock evidence, and offline install helpers"]
fn policy_publishers_share_dispatch_lock_without_holding_queue() {
    for args in [&["evolution", "--apply"][..], &["install", "claude", "--apply"], &["setup", "--yes", "--no-vectors", "--harness", "claude"]] {
        publisher_during_write(args);
    }
}

#[test]
#[ignore = "requires a private cgroup v2 guest with cpuset, cpu and memory delegated"]
fn waiter_cannot_reuse_cpu_before_recall_certifies() {
    let f = Fixture::new("waiter-recall", Mode::Cpuset, (3, LIVE_MEMORY_MIB));
    let tree = f.quiet_tree();
    applied(&f.b, tree.ticket, "--cpu", 3);
    let expanded = cpu_ids(tree.pids[0]);
    let loan = *expanded.iter().find(|id| !tree.base_cpus.contains(id)).unwrap();
    f.kernel(&tree, &expanded, BASE_MIB);
    f.arm(CERTIFYING);
    let mut cmd =
        f.b.command(&["schedule", "run", "--label", "waiter", "--cpu", "1", "--memory-mib", "16", "--wait-seconds", "25", "--", "/bin/sh", "-c", WAITER]);
    cmd.env("TREE_LEAF", &tree.leaf);
    let waiter = LiveJob::spawn(&f.b, "waiter", cmd);
    f.arrived(&tree, CERTIFYING);
    let pending = row(&f.b, "tree")["pending"].clone();
    assert_eq!(pending["reason"], "waiting");
    let status = f.status(tree.ticket);
    assert_eq!(status["charged"]["cpu"], 3, "kernel readback alone must not release the charge");
    assert_eq!(row(&f.b, "waiter")["phase"], "waiting");
    assert!(!f.b.work().join("waiter.pid").exists());
    f.kernel(&tree, &tree.base_cpus, BASE_MIB);
    f.release(CERTIFYING);
    let pid = marker_pid(&f.b, "waiter.pid");
    assert_eq!(cpu_ids(pid), [loan]);
    let at_launch = fs::read_to_string(f.b.work().join("waiter.mask")).unwrap();
    assert!(cpu_list(&at_launch).eq(tree.base_cpus.iter().copied()), "waiter's first command observed an overlapping grant");
    assert_eq!(row(&f.b, "tree")["last_change"]["revision"], pending["revision"]);
    waiter.finish();
    f.finish(tree);
}

#[test]
#[ignore = "requires a private cgroup v2 guest with cpuset, cpu and memory delegated"]
fn private_limits_rechecked_after_publication() {
    let memory_limit = (160 * MIB).to_string();
    for (name, restricted, growth) in [("cpu.max", "200000 100000", Growth::Cpu), ("memory.max", memory_limit.as_str(), Growth::Ram)] {
        let f = Fixture::new(name, Mode::Cpuset, (4, LIVE_MEMORY_MIB));
        let tree = f.quiet_tree();
        f.arm(ISSUED);
        let resize = Resize::post(&f, &tree, growth);
        f.arrived(&tree, ISSUED);
        resize.pending(&f, ISSUED, growth);
        let limit = tree.leaf.join(name);
        let original = fs::read_to_string(&limit).unwrap();
        fs::write(&limit, restricted).unwrap();
        assert_eq!(fs::read_to_string(&limit).unwrap().trim(), restricted);
        f.release(ISSUED);
        assert_capacity_refusal(&resize.receipt("refused"));
        f.kernel(&tree, &tree.base_cpus, BASE_MIB);
        assert!(f.status(tree.ticket)["pending"].is_null());
        fs::write(limit, original).unwrap();
        let (flag, target) = growth.target();
        applied(&f.b, tree.ticket, flag, target);
        f.finish(tree);
    }
}

/// Pin the watchdog rather than racing its immediate response to owner death. We resume it
/// even when an assertion fails, leaving the normal group-and-leaf cleanup in charge.
/// Linux wakes the stopped members of a group its last outside parent orphans (SIGHUP, SIGCONT),
/// so owner death alone would resume it. `anchor`, our own child in that group, prevents this.
struct PausedWatchdog {
    fd: OwnedFd,
    task: Task,
    anchor: std::process::Child,
}

impl PausedWatchdog {
    fn of(tree: &Tree) -> Self {
        let owner = tree.job.owner.id();
        let children = fs::read_to_string(format!("/proc/{owner}/task/{owner}/children")).unwrap();
        let children = children.split_whitespace().map(|pid| pid.parse::<u32>().unwrap()).collect::<Vec<_>>();
        assert_eq!(children.len(), 2, "expected wrapped leader and its watchdog: {children:?}");
        assert!(children.contains(&tree.pids[0]));
        let pid = children.into_iter().find(|pid| *pid != tree.pids[0]).unwrap();
        let task = Task::capture(pid);
        // SAFETY: Linux pidfd_open takes the PID of a verified direct child of our live owner and flags=0.
        let raw = unsafe { libc::syscall(libc::SYS_pidfd_open, libc::pid_t::try_from(pid).unwrap(), 0) };
        assert!(raw >= 0, "pidfd_open: {}", std::io::Error::last_os_error());
        // SAFETY: success returned a new descriptor, transferred to its sole owner here.
        let fd = unsafe { OwnedFd::from_raw_fd(i32::try_from(raw).unwrap()) };
        let group = i32::try_from(tree.pids[0]).unwrap();
        let anchor = Command::new("/bin/cat").process_group(group).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        let guard = Self { fd, task, anchor };
        assert!(task.live());
        assert_eq!(guard.signal(libc::SIGSTOP), 0, "could not freeze live watchdog");
        observe("watchdog pinned and stopped", || (task.state() == Some(b'T')).then_some(()));
        guard
    }

    fn signal(&self, signal: libc::c_int) -> libc::c_long {
        // SAFETY: the live fd pins the original target. A null siginfo and flags=0 send an ordinary signal.
        unsafe { libc::syscall(libc::SYS_pidfd_send_signal, self.fd.as_raw_fd(), signal, std::ptr::null::<libc::siginfo_t>(), 0) }
    }
}

impl Drop for PausedWatchdog {
    fn drop(&mut self) {
        let _ = self.signal(libc::SIGCONT);
        // Closes its stdin, then reaps it: a zombie would keep the group, and so the charge, alive.
        let _ = self.anchor.wait();
    }
}

#[test]
#[ignore = "requires a private cgroup v2 guest with only memory delegated and pidfd support"]
fn owner_death_preserves_issued_charge_on_both_sides_of_syscall() {
    for (cut, installed) in [(ISSUED, BASE_MIB), (WRITTEN, OPERATOR_MIB)] {
        let f = Fixture::new(cut, Mode::MemoryOnly, (3, CUT_MIB));
        let mut tree = f.quiet_tree();
        f.compete(PEER_MIB, 0);
        f.arm(cut);
        let resize = Resize::post(&f, &tree, Growth::Ram);
        f.arrived(&tree, cut);
        resize.pending(&f, ISSUED, Growth::Ram);
        f.kernel(&tree, &tree.base_cpus, installed);
        let tasks = tree.pids.map(Task::capture);
        let watchdog = PausedWatchdog::of(&tree);
        tree.job.signal(libc::SIGKILL);
        let status = observe("SIGKILL reaped the owner", || tree.job.owner.try_wait().unwrap());
        assert_eq!(status.signal(), Some(libc::SIGKILL));
        assert_eq!(f.status(tree.ticket)["charged"], Growth::Ram.demand());
        f.compete(PEER_MIB, 125); // 128+192 would fit; 192+192 must remain unavailable.
        assert!(tasks.iter().all(|task| task.live()), "negative witness must precede actual drain");
        f.kernel(&tree, &tree.base_cpus, installed); // A contender must never replay the persisted command.
        let watchdog_task = watchdog.task;
        drop(watchdog);
        observe("watchdog drained both wrapped tasks", || (!watchdog_task.live() && tasks.iter().all(|task| !task.live())).then_some(()));
        f.compete(PEER_MIB, 0);
        resize.receipt("unconfirmed");
        assert!(f.b.rows().is_empty());
        assert!(!tree.leaf.exists());
    }
}

const CANCEL_TREE: &str = r#"
import os, signal, sys

def note(name):
    with open(name, 'w') as f: print(os.getpid(), file=f)

signal.signal(signal.SIGTERM, lambda *_: note('term.pid'))
if os.fork() == 0:
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
    note('tree.descendant')
else:
    note('tree.leader')
sys.stdin.buffer.readline()
"#;

#[test]
#[ignore = "requires a private cgroup v2 guest with only memory delegated and /usr/bin/python3"]
fn cancellation_never_certifies_an_issued_change() {
    for (cut, installed) in [(ISSUED, BASE_MIB), (CERTIFYING, OPERATOR_MIB)] {
        let f = Fixture::new(cut, Mode::MemoryOnly, (3, CUT_MIB));
        let mut tree = f.tree(&["/usr/bin/python3", "-I", "-S", "-c", CANCEL_TREE]);
        let leader = Task::capture(tree.pids[0]);
        f.arm(cut);
        let resize = Resize::post(&f, &tree, Growth::Ram);
        f.arrived(&tree, cut);
        f.kernel(&tree, &tree.base_cpus, installed);
        tree.job.signal(libc::SIGTERM);
        f.release(cut);
        assert_eq!(marker_pid(&f.b, "term.pid"), leader.pid);
        assert!(leader.live(), "kernel witness must be inside cancellation grace");
        f.kernel(&tree, &tree.base_cpus, installed);
        f.compete(PEER_MIB, 125);
        assert!(leader.live(), "negative witness must precede actual drain");
        f.finish(tree);
        resize.receipt("unconfirmed");
        f.compete(PEER_MIB, 0);
    }
}

const ESCAPE_TREE: &str = r#"
import os, signal, sys, time

def note(name):
    with open(name, 'w') as f: print(os.getpid(), file=f)

def await_file(name):
    while not os.path.exists(name): time.sleep(0.01)

def move(target):
    with open(target + '/cgroup.procs', 'w') as out: out.write('0\n')

with open('/proc/self/cgroup') as f:
    leaf = '/sys/fs/cgroup' + f.read().strip().removeprefix('0::')
origin, mask = sys.argv[1:]
if os.fork() == 0:
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
    note('tree.descendant')
    await_file('escape.go')
    move(origin)
    os.sched_setaffinity(0, map(int, mask.split(',')))
    note('escape.worker')
    sys.stdin.buffer.readline()
else:
    note('tree.leader')
    await_file('escape.go')
    move(origin)
    note('escape.leader')
    await_file('escape.return')
    move(leaf)
    note('escape.returned')
    await_file('escape.exit')
"#;

#[test]
#[ignore = "requires a private cgroup v2 guest with only memory delegated and /usr/bin/python3"]
fn refused_write_preserves_a_temporary_membership_escape() {
    let f = Fixture::new("escape-refusal", Mode::MemoryOnly, (3, LIVE_MEMORY_MIB));
    let origin = f.origin.to_str().unwrap();
    let mask = cpu_ids(std::process::id()).iter().map(u64::to_string).collect::<Vec<_>>().join(",");
    let tree = f.tree(&["/usr/bin/python3", "-I", "-S", "-c", ESCAPE_TREE, origin, &mask]);
    let [leader, worker] = tree.pids.map(Task::capture);
    f.compete(64, 0); // A spare lane exists before the escape.
    f.arm(MEMBERSHIP);
    f.arm(CERTIFYING);
    let resize = Resize::post(&f, &tree, Growth::Ram);
    f.arrived(&tree, MEMBERSHIP);
    resize.pending(&f, ISSUED, Growth::Ram);
    fs::write(f.b.work().join("escape.go"), "").unwrap();
    assert_eq!(marker_pid(&f.b, "escape.leader"), leader.pid);
    assert_eq!(marker_pid(&f.b, "escape.worker"), worker.pid);
    assert_eq!(cgroup_of(leader.pid), f.origin);
    assert_eq!(cgroup_of(worker.pid), f.origin);
    f.release(MEMBERSHIP);
    f.arrived(&tree, CERTIFYING);
    assert_eq!(memory(&tree.leaf, "memory.high"), BASE_MIB * MIB, "membership refusal sent a write");
    fs::write(f.b.work().join("escape.return"), "").unwrap();
    assert_eq!(marker_pid(&f.b, "escape.returned"), leader.pid);
    assert_eq!(cgroup_of(leader.pid), tree.leaf);
    assert_eq!(cpu_ids(leader.pid), tree.base_cpus);
    f.release(CERTIFYING);
    // Refused if not-sent is known; unconfirmed is also valid under ambiguous escaped ownership.
    let result = observe("membership refusal published", || {
        let file = fs::read(&resize.stdout).unwrap();
        let receipt = serde_json::from_slice::<Value>(&file).ok()?;
        receipt["result"].as_str().map(str::to_owned)
    });
    assert!(matches!(result.as_str(), "refused" | "unconfirmed"), "escaped owner reported {result}");
    resize.receipt(&result);
    assert_eq!(row(&f.b, "tree")["escaped"], true, "clean leader readback erased final-check escape evidence");
    fs::write(f.b.work().join("escape.exit"), "").unwrap();
    observe("clean leader exited; supervisor is draining", || (row(&f.b, "tree")["phase"] == "draining" && !leader.live()).then_some(()));
    assert!(worker.live());
    assert_eq!(cpu_ids(worker.pid), cpu_ids(std::process::id()), "surviving worker can still use the competing lane");
    f.compete(64, 125);
    assert!(worker.live());
    let ended = row(&f.b, "tree");
    assert_eq!(ended["escaped"], true);
    f.finish(tree);
    assert!(!worker.live());
    // The whole way from the observed escape to the stored lesson: this peak may never lower a floor.
    let history: Value = serde_json::from_slice(&fs::read(f.b.state("history.json")).unwrap()).unwrap();
    let profile = &history["profiles"][ended["profile"].as_str().unwrap()]["profile"];
    assert_eq!(profile["recent"][0]["quality"], "rusage", "{profile}");
    assert_eq!(profile["memory"]["clean"], 0, "{profile}");
    f.compete(64, 0);
}

const LAUNCHING: &str = "launching";

/// The peer already holds its charge. A resize next to it must not cost it its start.
#[test]
#[ignore = "requires a disposable cgroup v2 guest with a private memory controller"]
fn a_granted_job_starts_beside_an_unsettled_resize() {
    let f = Fixture::new("launch-beside", Mode::MemoryOnly, (3, LIVE_MEMORY_MIB));
    let tree = f.quiet_tree();
    f.arm(LAUNCHING);
    let script = "echo $$ > beside.pid; read -r line || :";
    let mut cmd = f.b.command(&["schedule", "run", "--label", "beside", "--cpu", "1", "--memory-mib", "64", "--", "/bin/sh", "-c", script]);
    cmd.env("BORG_TEST_BARRIER", &f.barriers);
    let beside = LiveJob::spawn(&f.b, "beside", cmd);
    observe("granted job at its launch", || f.barriers.join("launching.arrived").exists().then_some(()));
    f.arm(CERTIFYING);
    let resize = Resize::post(&f, &tree, Growth::Ram);
    f.arrived(&tree, CERTIFYING);
    resize.pending(&f, "issued", Growth::Ram);
    f.release(LAUNCHING);
    marker_pid(&f.b, "beside.pid");
    resize.pending(&f, "issued", Growth::Ram);
    f.release(CERTIFYING);
    resize.receipt("applied");
    beside.finish();
    f.finish(tree);
}

/// Longer than the bound for reports and teardown. The job has its resources and must outwait it at
/// every step before its command runs.
#[test]
#[ignore = "requires a disposable cgroup v2 guest with a private memory controller"]
fn a_granted_job_outwaits_a_busy_queue() {
    for step in ["pinning", "placing", LAUNCHING] {
        let f = Fixture::new(&format!("busy-{step}"), Mode::MemoryOnly, (3, LIVE_MEMORY_MIB));
        let job = f.at_launch("patient", step, &[]);
        let queue = f.hold_queue();
        f.release(step);
        std::thread::sleep(Duration::from_secs(3));
        assert!(!f.b.work().join("patient.pid").exists(), "started without the queue");
        drop(queue);
        marker_pid(&f.b, "patient.pid");
        let log = job.finish();
        assert_eq!(log.matches("waiting for the scheduler queue").count(), 1, "{log}");
    }
}

/// Four lanes are visible to the first job, which leaves one free. The second one sees them all.
#[test]
#[ignore = "requires a disposable cgroup v2 guest with a private memory controller"]
fn a_later_grant_under_wider_limits_takes_nothing_from_an_admitted_job() {
    let f = Fixture::new("launch-wider", Mode::MemoryOnly, (3, LIVE_MEMORY_MIB));
    fs::remove_file(f.b.path("home/.config/borg/evolution.json")).unwrap();
    let lanes = cpu_ids(std::process::id());
    let narrow = format!("{},{}", lanes[0], lanes[1]);
    let first = f.at_launch("narrow", LAUNCHING, &["/usr/bin/taskset", "-c", &narrow]);
    let script = "echo $$ > wide.pid; read -r line || :";
    let wide = f.b.command(&["schedule", "run", "--label", "wide", "--cpu", "1", "--memory-mib", "64", "--", "/bin/sh", "-c", script]);
    let wide = LiveJob::spawn(&f.b, "wide", wide);
    assert_eq!(cpu_ids(marker_pid(&f.b, "wide.pid")), [lanes[1]], "must take the lane the first job left free");
    f.release(LAUNCHING);
    assert_eq!(cpu_ids(marker_pid(&f.b, "narrow.pid")), [lanes[0]]);
    first.finish();
    wide.finish();
}

#[test]
#[ignore = "requires a disposable cgroup v2 guest with a private memory controller and /usr/bin/python3"]
fn a_job_does_not_start_beside_a_neighbour_seen_outside_its_reservation() {
    let f = Fixture::new("launch-escape", Mode::MemoryOnly, (3, LIVE_MEMORY_MIB));
    let mask = cpu_ids(std::process::id()).iter().map(u64::to_string).collect::<Vec<_>>().join(",");
    let tree = f.tree(&["/usr/bin/python3", "-I", "-S", "-c", ESCAPE_TREE, f.origin.to_str().unwrap(), &mask]);
    let job = f.at_launch("late", LAUNCHING, &[]);
    fs::write(f.b.work().join("escape.go"), "").unwrap();
    marker_pid(&f.b, "escape.leader");
    marker_pid(&f.b, "escape.worker");
    f.release(LAUNCHING);
    let log = job.exit(125);
    assert!(log.contains("neighbour's placement"), "{log}");
    assert!(!f.b.work().join("late.pid").exists());
    assert_eq!(row(&f.b, "tree")["escaped"], true);
    fs::write(f.b.work().join("escape.return"), "").unwrap();
    marker_pid(&f.b, "escape.returned");
    fs::write(f.b.work().join("escape.exit"), "").unwrap();
    f.finish(tree);
}

const LEAVE_TREE: &str = r#"
    exec 3<&0
    /bin/sh -c 'trap "" TERM; echo $$ > tree.descendant; read -r line || :' <&3 &
    echo $$ > tree.leader
    while [ ! -e leader.exit ]; do sleep 0.02; done
"#;

/// The only try to certify meets a busy queue, then the leader exits and a worker stays.
#[test]
#[ignore = "requires a disposable cgroup v2 guest with a private memory controller"]
fn a_draining_job_with_an_uncertified_change_lets_fitting_jobs_start() {
    let f = Fixture::new("drain-issued", Mode::MemoryOnly, (3, LIVE_MEMORY_MIB));
    let tree = f.tree(&["/bin/sh", "-c", LEAVE_TREE]);
    let [leader, worker] = tree.pids.map(Task::capture);
    f.arm(CERTIFYING);
    let resize = Resize::post(&f, &tree, Growth::Ram);
    f.arrived(&tree, CERTIFYING);
    let queue = f.hold_queue();
    fs::write(f.b.work().join("leader.exit"), "").unwrap();
    observe("leader gone", || (!leader.live()).then_some(()));
    f.release(CERTIFYING);
    std::thread::sleep(Duration::from_millis(300));
    drop(queue);
    observe("owner drains", || (row(&f.b, "tree")["phase"] == "draining").then_some(()));
    observe("change given up", || (row(&f.b, "tree")["step"] != ISSUED).then_some(()));
    assert_eq!(row(&f.b, "tree")["pending"]["to"], Growth::Ram.demand(), "the larger charge stays");
    f.compete(64, 0);
    f.compete(LIVE_MEMORY_MIB - OPERATOR_MIB + 1, 125);
    assert!(worker.live());
    f.finish(tree);
    resize.receipt("unconfirmed");
}

#[test]
#[ignore = "requires a disposable cgroup v2 guest with a private memory controller"]
fn a_stop_signal_ends_an_admitted_job_that_waits_for_the_queue() {
    for step in ["pinning", "placing", LAUNCHING] {
        let f = Fixture::new(&format!("stop-{step}"), Mode::MemoryOnly, (3, LIVE_MEMORY_MIB));
        let mut job = f.at_launch("stopped", step, &[]);
        let queue = f.hold_queue();
        f.release(step);
        std::thread::sleep(Duration::from_millis(300));
        job.signal(libc::SIGTERM);
        job.exit(128 + libc::SIGTERM);
        assert!(!f.b.work().join("stopped.pid").exists());
        drop(queue);
        f.compete(64, 0);
        assert!(f.b.rows().is_empty(), "the next owner recovers the charge");
    }
}
