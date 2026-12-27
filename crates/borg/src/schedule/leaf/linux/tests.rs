use crate::schedule::seat::Seat;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

use super::*;
use crate::schedule::platform::MIB;
use crate::schedule::{Demand, run};

struct Root(PathBuf);

impl Root {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        loop {
            let root = std::env::temp_dir().join(format!("borg-schedule-leaf-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            match fs::create_dir(&root) {
                Ok(()) => return Self(root),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => (),
                Err(error) => panic!("create leaf fixture: {error}"),
            }
        }
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Fixture {
    root: Root,
    dir: PathBuf,
    leaf: Leaf,
}

impl Fixture {
    fn new() -> Self {
        let root = Root::new();
        let parent = Path::new("user.slice/delegated.service");
        fs::create_dir_all(root.path().join(parent)).unwrap();
        let parent = path::creation_from(File::open(root.path()).unwrap(), parent).unwrap();
        let name = path::name(this_process(), 7).unwrap();
        let dir = root.path().join("user.slice/delegated.service").join(name.to_str().unwrap());
        fs::create_dir(&dir).unwrap();
        let mut id = parent.id;
        id.inode = fs::metadata(&dir).unwrap().ino();
        let mut leaf = Leaf::reopen(parent.dir, name, &id).unwrap();
        leaf.writable = true;
        let fixture = Self { root, dir, leaf };
        fixture.set("cgroup.type", "domain\n");
        fixture.set("cgroup.events", "populated 0\nfrozen 0\n");
        fixture
    }

    fn set(&self, name: &str, value: &str) {
        fs::write(self.dir.join(name), value).unwrap();
    }

    fn actual_high(&self) -> String {
        fs::read_to_string(self.dir.join("memory.high")).unwrap()
    }

    fn enter(&self, process: Process) {
        self.set("cgroup.procs", &format!("{}\n", process.pid));
        self.set("cgroup.events", "populated 1\nfrozen 0\n");
    }
}

fn this_process() -> Process {
    identity(std::process::id())
}

fn identity(pid: u32) -> Process {
    Process { pid, birth: crate::procs::stat(pid).unwrap().2 }
}

struct IdleChild(Child);

impl IdleChild {
    fn new() -> Self {
        Self(Command::new("/bin/cat").stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap())
    }
}

impl Drop for IdleChild {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        self.0.wait().unwrap();
    }
}

/// Issue against the supplied original; the actuator must still validate the actual files,
/// the pinned descriptor and both sides of the proposed grant immediately before writing.
fn apply(leaf: &mut Leaf, child: Process, grant: Grant, pending: Pending, last: Reading<'_>) -> io::Result<()> {
    use crate::schedule::{Phase, Store, protocol, store::TEST_BOOT};
    let root = Root::new();
    let store = Store::under(root.path(), TEST_BOOT.into());
    let queue = store.visible_queue()?;
    let row = Row { ticket: 7, owner: this_process(), child: Some(child), phase: Phase::Running, leaf: Some(leaf.id().clone()), grant, ..Row::default() };
    let claim = protocol::Claim::new(&queue.boot, &row, pending)?;
    let fence = crate::evolution::Guard::acquire(&root.path().join("evolution.json")).unwrap();
    let write = protocol::issue(&fence, &claim, true, true, protocol::Evidence::Original)?.unwrap();
    leaf.apply(write, last, &mut Attempt::default())
}

fn memory_change() -> (Grant, Pending) {
    let from = Demand { cpu: 2, memory_mib: 128 };
    let to = Demand { cpu: 2, memory_mib: 100 };
    let ids = [1, 3].into_iter().collect();
    let grant = Grant { base: to, current: from, base_ids: ids, cpu_ids: ids, backend: Backend::Cgroup, ..Grant::default() };
    let pending = Pending { revision: 1, from, to, cpu_ids: ids, reason: Reason::Operator };
    (grant, pending)
}

#[test]
fn a_reader_in_another_group_reopens_only_the_recorded_mount_parent_and_inode() {
    let fixture = Fixture::new();
    let id = fixture.leaf.id();
    let mount = File::open(fixture.root.path()).unwrap();
    let parent = path::lookup(&mount, Path::new("unrelated.service"), id).unwrap();
    let reader = Leaf::reopen(parent, fixture.leaf.name.clone(), id).unwrap();
    assert!(reader.empty());
    let mut wrong = id.clone();
    wrong.root += 1;
    assert_eq!(path::lookup(&mount, Path::new(""), &wrong).unwrap_err().kind(), ErrorKind::Unsupported);
    assert!(Leaf::reopen(reader.parent.try_clone().unwrap(), c"unrelated-name".to_owned(), id).is_err());
}

#[test]
fn sibling_migration_preserves_cpu_clamps_and_unrecognized_restrictions_fail_closed() {
    let fixture = Fixture::new();
    let dir = fixture.dir.parent().unwrap();
    let origin = dir.join("borg-origin");
    fs::create_dir(&origin).unwrap();
    let target = path::creation_from(File::open(dir).unwrap(), Path::new("borg-origin")).unwrap();
    assert_eq!(target.dir.metadata().unwrap().ino(), fs::metadata(dir).unwrap().ino());
    let source = target.origin.as_ref().unwrap();
    let mut buffer = String::new();
    fs::write(origin.join("cgroup.type"), "domain\n").unwrap();
    fs::write(origin.join("cpu.uclamp.max"), "80.00\n").unwrap();
    fixture.set("cpu.uclamp.max", "max\n");
    assert!(delegation::Policy::pristine(source, &fixture.leaf.dir, &mut buffer).is_err());
    fs::write(origin.join("cpu.uclamp.max"), "max\n").unwrap();
    fs::write(origin.join("cpuset.cpus.effective"), "1,3\n").unwrap();
    fixture.set("cpuset.cpus.effective", "1,3,5\n");
    assert!(delegation::Policy::pristine(source, &fixture.leaf.dir, &mut buffer).is_err());
    fixture.set("cpuset.cpus.effective", "1,3\n");
    assert!(delegation::Policy::pristine(source, &fixture.leaf.dir, &mut buffer).is_ok());
    fs::write(origin.join("unknown.bandwidth.max"), "1\n").unwrap();
    assert!(delegation::Policy::pristine(source, &fixture.leaf.dir, &mut buffer).is_err());
}

#[test]
fn launch_falls_back_before_changing_controls_if_the_origin_defaults_have_changed() {
    let mut fixture = Fixture::new();
    let origin = fixture.dir.parent().unwrap().join("borg-origin");
    fs::create_dir(&origin).unwrap();
    let process = IdleChild::new();
    let child = identity(process.0.id());
    fs::write(origin.join("cgroup.procs"), format!("{}\n", child.pid)).unwrap();
    fs::write(origin.join("cgroup.type"), "domain\n").unwrap();
    fs::write(origin.join("memory.high"), "100\n").unwrap();
    fixture.set("memory.high", "max\n");
    fixture.set("cgroup.procs", "");
    fixture.leaf.origin = Some(File::open(origin).unwrap());
    let (grant, _) = memory_change();
    assert_eq!(fixture.leaf.place(child, &grant, true).unwrap(), None);
    assert_eq!(fixture.actual_high(), "max\n");
    assert_eq!(fs::read_to_string(fixture.dir.join("cgroup.procs")).unwrap(), "");
}

#[test]
fn matching_visible_settings_cannot_authorize_a_move_when_policy_is_unknown() {
    let mut fixture = Fixture::new();
    let origin = fixture.dir.parent().unwrap().join("borg-origin");
    fs::create_dir(&origin).unwrap();
    let process = IdleChild::new();
    let child = identity(process.0.id());
    fs::write(origin.join("cgroup.procs"), format!("{}\n", child.pid)).unwrap();
    fs::write(origin.join("cgroup.type"), "domain\n").unwrap();
    fixture.leaf.origin = Some(File::open(origin).unwrap());
    fixture.set("cgroup.procs", "");
    let ids = platform::affinity(child.pid).unwrap().lowest(1);
    let current = Demand { cpu: 1, memory_mib: 128 };
    let grant = Grant { base: current, current, cpu_ids: ids, base_ids: ids, ..Grant::default() };
    assert!(fixture.leaf.pristine_sibling().unwrap().is_some());
    // A regular directory cannot supply a positive kernel policy readback.
    assert_eq!(fixture.leaf.place(child, &grant, true).unwrap(), None);
    assert_eq!(fs::read_to_string(fixture.dir.join("cgroup.procs")).unwrap(), "");
}

#[test]
fn only_the_intended_initial_controls_may_diverge_from_the_pristine_policy() {
    let fixture = Fixture::new();
    let origin = fixture.dir.parent().unwrap().join("borg-origin");
    fs::create_dir(&origin).unwrap();
    let changes = [
        ("memory.max", "max\n", "67108864\n"),
        ("cpu.max", "max 100000\n", "50000 100000\n"),
        ("cpuset.cpus", "\n", "3\n"),
        ("cpuset.cpus.effective", "1,3\n", "3\n"),
        ("memory.high", "max\n", "67108864\n"),
    ];
    fs::write(origin.join("cgroup.type"), "domain\n").unwrap();
    for (name, initial, _) in changes {
        fs::write(origin.join(name), initial).unwrap();
        fixture.set(name, initial);
    }
    let source = File::open(&origin).unwrap();
    let candidate = &fixture.leaf.dir;
    let mut buffer = String::new();
    let mut proof = delegation::Policy::pristine(&source, candidate, &mut buffer).unwrap();
    let ids = [1].into_iter().collect();
    assert!(proof.allow_controls(Some(&ids), Some(128 * MIB)));
    fixture.set("cpuset.cpus", "1\n");
    fixture.set("cpuset.cpus.effective", "1\n");
    fixture.set("memory.high", "134217728\n");
    assert!(proof.matches(&source, candidate, &mut buffer));
    for (name, initial, changed) in changes {
        fs::write(origin.join(name), changed).unwrap();
        assert!(!proof.matches(&source, candidate, &mut buffer), "changed origin {name}");
        fs::write(origin.join(name), initial).unwrap();
    }
    assert!(proof.matches(&source, candidate, &mut buffer));
    fixture.set("memory.high", "268435456\n");
    assert!(!proof.matches(&source, candidate, &mut buffer));
    fixture.set("memory.high", "134217728\n");
    fixture.set("unknown.bandwidth.max", "1\n");
    assert!(!proof.matches(&source, candidate, &mut buffer));
}

#[test]
fn sibling_controls_cannot_widen_even_a_matching_pristine_policy() {
    let fixture = Fixture::new();
    let origin = fixture.dir.parent().unwrap().join("borg-origin");
    fs::create_dir(&origin).unwrap();
    for (name, value) in [("cgroup.type", "domain\n"), ("cpuset.cpus", "\n"), ("cpuset.cpus.effective", "1\n"), ("memory.high", "67108864\n")] {
        fs::write(origin.join(name), value).unwrap();
        fixture.set(name, value);
    }
    let source = File::open(origin).unwrap();
    let candidate = &fixture.leaf.dir;
    let mut buffer = String::new();
    let mut proof = delegation::Policy::pristine(&source, candidate, &mut buffer).unwrap();
    assert!(!proof.allow_controls(Some(&[1, 3].into_iter().collect()), None));
    assert!(!proof.allow_controls(None, Some(32 * MIB)));
    assert!(proof.allow_controls(Some(&[1].into_iter().collect()), None));
    fixture.set("cpuset.cpus", "1\n");
    assert!(proof.matches(&source, candidate, &mut buffer));
}

#[test]
fn a_reservation_below_the_request_is_no_limit() {
    let fixture = Fixture::new();
    fixture.set("memory.high", "max\n");
    let (grant, _) = memory_change();
    assert_eq!(fixture.leaf.initialize_controls(&grant, false).unwrap(), (false, false));
    assert_eq!(fixture.actual_high(), "max\n");
}

#[test]
fn io_only_accounting_remains_usable_without_cpu_or_memory_controls() {
    let fixture = Fixture::new();
    fixture.set("io.pressure", "some avg10=0.00 total=75000\nfull avg10=0.00 total=0\n");
    let (grant, _) = memory_change();
    assert!(fixture.leaf.usable());
    assert_eq!(fixture.leaf.initialize_controls(&grant, true).unwrap(), (false, false));
    let mut buffer = String::from("stale sample");
    assert!(fixture.leaf.read("io.stat", &mut buffer).is_err());
    assert!(buffer.is_empty());
    fixture.leaf.read("io.pressure", &mut buffer).unwrap();
    assert!(buffer.contains("total=75000"));
    assert!(fixture.leaf.read("../cgroup.procs", &mut buffer).is_err());
    assert!(buffer.is_empty());
}

#[test]
fn both_cpu_readbacks_and_live_child_membership_must_match() {
    let fixture = Fixture::new();
    let child = this_process();
    let grant = Grant { backend: Backend::Cpuset, ..memory_change().0 };
    fixture.enter(child);
    fixture.set("cpuset.cpus", "1,3\n");
    fixture.set("cpuset.cpus.effective", "1\n");
    let confirms = |child| running(Some(&fixture.leaf), child, &grant) == Coverage::Exact;
    assert_eq!(running(Some(&fixture.leaf), child, &grant), Coverage::Contained);
    assert!(!confirms(child));
    fixture.set("cpuset.cpus.effective", "1,3\n");
    assert!(confirms(child));
    assert!(!confirms(Process { birth: child.birth.wrapping_add(1), ..child }));
    fixture.set("cgroup.procs", "");
    assert!(!confirms(child));
    assert!(controls::check_cpus(&grant.cpu_ids, [1, 5].into_iter().collect()).is_err());
}

#[test]
fn a_lost_loan_can_only_be_recalled_while_both_masks_still_cover_the_base() {
    let mut fixture = Fixture::new();
    let child = this_process();
    fixture.enter(child);
    let mut grant = Grant { backend: Backend::CgroupCpuset, ..memory_change().0 };
    grant.base = grant.current;
    grant.current.cpu += 1;
    grant.cpu_ids.insert(5);
    let recall = Pending { revision: 1, from: grant.current, to: grant.base, cpu_ids: grant.base_ids, reason: Reason::Waiting };
    fixture.set("memory.high", &(grant.current.memory_mib * MIB).to_string());
    fixture.set("cpuset.cpus", "1,3,5");
    fixture.set("cpuset.cpus.effective", "1,3");
    assert_eq!(running(Some(&fixture.leaf), child, &grant), Coverage::Recallable);
    let request = Pending { reason: Reason::Operator, ..recall };
    assert!(apply(&mut fixture.leaf, child, grant, request, (&Counters::default(), Instant::now())).is_err());
    for (cpus, effective) in [("1,3,5", "1,5"), ("1,5", "1,3"), ("1,3", "1,3,7")] {
        fixture.set("cpuset.cpus", cpus);
        fixture.set("cpuset.cpus.effective", effective);
        assert!(apply(&mut fixture.leaf, child, grant, recall, (&Counters::default(), Instant::now())).is_err());
        assert_eq!(fs::read_to_string(fixture.dir.join("cpuset.cpus")).unwrap(), cpus);
    }
}

#[test]
fn a_draining_descendants_fallback_mask_blocks_competing_grants_until_restored() {
    use crate::schedule::reconcile::{self, Controller};
    use crate::schedule::store::Wait;
    use crate::schedule::{Capacity, Lease, Limits, Phase, Store, queue};
    let fixture = Fixture::new();
    let process = this_process();
    let store = Store::under(&fixture.root.path().join("state"), crate::schedule::store::TEST_BOOT.into());
    let limits =
        Limits { allowed: [1, 3, 7].into_iter().collect(), shared_cpu: 3, capacity: Capacity { cpu: 3, memory_mib: 512, available_mib: None }, private: None };
    let grant = store
        .change(Wait::Admin, |q| {
            let mut row = Row {
                ticket: q.issue()?,
                owner: process,
                child: Some(process),
                phase: Phase::Running,
                profile: "a".repeat(64),
                leaf: Some(fixture.leaf.id().clone()),
                allowed: limits.allowed,
                request: Demand { cpu: 2, memory_mib: 128 },
                ..Row::default()
            };
            row.grant([1, 3].into_iter().collect());
            row.grant.backend = Backend::Cpuset;
            let grant = row.grant;
            q.rows.push(row);
            let ticket = q.issue()?;
            q.rows.push(Row {
                ticket,
                owner: process,
                allowed: limits.allowed,
                profile: "b".repeat(64),
                deadline: u64::MAX,
                request: Demand { cpu: 1, memory_mib: 32 },
                ..Row::default()
            });
            Ok((grant, true))
        })
        .unwrap();
    let lease = Lease::new(&store, Seat::new(1, process, None, None));
    let mut controller = Controller::new(&grant);
    reconcile::draining(&lease, false).unwrap();
    fixture.set("cgroup.events", "populated 1\n");
    fixture.set("cpuset.cpus", "1,3\n");
    let check = |controller: &mut Controller, mask: &str| {
        fixture.set("cpuset.cpus.effective", mask);
        let sample = reconcile::Tick {
            lease: &lease,
            child: process,
            elapsed: crate::schedule::run::TICK,
            sampled: Instant::now(),
            counters: Counters::default(),
            stalled: Some(false),
        };
        controller.check_drain(&sample, Some(&fixture.leaf), false).unwrap();
        let rows = store.visible().unwrap();
        assert_eq!(rows[0].phase, Phase::Draining);
        assert_eq!(rows[0].charged_ids(), grant.cpu_ids);
        queue::select(&rows, |_| Some(limits), 0)
    };
    let admitted = queue::Selection::Winner { ticket: 2, ids: [7].into_iter().collect() };
    assert_eq!(check(&mut controller, "1,3"), admitted);
    assert!(!controller.uncertain);
    assert_eq!(check(&mut controller, "1"), admitted, "a narrowed mask spends no unreserved CPU");
    assert!(controller.uncertain, "the width changed during the measured run");
    assert_eq!(check(&mut controller, "1,3"), admitted);
    assert!(controller.uncertain, "restored width does not repair a contaminated timing");
    assert!(controller.whole(), "a narrower mask still leaves every worker in the tree");
    assert_eq!(check(&mut controller, "7"), queue::Selection::Wait);
    assert!(controller.uncertain && !controller.whole());
    assert_eq!(check(&mut controller, ""), queue::Selection::Wait);
    assert_eq!(check(&mut controller, "1,3"), queue::Selection::Winner { ticket: 2, ids: [7].into_iter().collect() });
    assert!(!controller.whole(), "what ran outside meanwhile stays unmeasured");
}

#[test]
fn memory_charge_includes_pending_growth_and_return_and_is_checked_without_a_cpuset() {
    let fixture = Fixture::new();
    let (mut grant, returning) = memory_change();
    let growth = Pending { to: Demand { memory_mib: 192, ..grant.current }, ..returning };
    for backend in [Backend::Cgroup, Backend::CgroupAffinity, Backend::CgroupCpuset] {
        grant.backend = backend;
        fixture.set("cpuset.cpus", "1,3");
        fixture.set("cpuset.cpus.effective", "1,3");
        let coverage = |pending| fixture.leaf.coverage(&grant, pending);
        fixture.set("memory.high", &(128 * MIB).to_string());
        assert_eq!(coverage(None), Coverage::Exact);
        assert_eq!(coverage(Some(&returning)), Coverage::Contained);
        fixture.set("memory.high", &(192 * MIB).to_string());
        assert_eq!(coverage(Some(&growth)), Coverage::Contained);
        assert_eq!(coverage(Some(&returning)), Coverage::Drift);
        assert_eq!(coverage(None), Coverage::Drift);
        for value in [&(192 * MIB + 1).to_string(), "max", "unreadable"] {
            fixture.set("memory.high", value);
            assert_eq!(coverage(Some(&growth)), Coverage::Drift);
        }
        fs::remove_file(fixture.dir.join("memory.high")).unwrap();
        assert_eq!(coverage(None), Coverage::Drift);
    }
}

#[test]
fn memory_drift_during_drain_blocks_an_otherwise_affordable_launch_and_growth() {
    use crate::schedule::reconcile::{self, Controller, Tick};
    use crate::schedule::store::{TEST_BOOT, Wait};
    use crate::schedule::{Capacity, Lease, Limits, Phase, Store, Target, control, queue};
    let mut fixture = Fixture::new();
    let owner = this_process();
    let state = Store::under(&fixture.root.path().join("memory-drain"), TEST_BOOT.into());
    let limits =
        Limits { allowed: [1, 3, 7].into_iter().collect(), shared_cpu: 3, capacity: Capacity { cpu: 3, memory_mib: 512, available_mib: None }, private: None };
    let grant = state
        .change(Wait::Admin, |q| {
            let mut row = Row {
                ticket: q.issue()?,
                owner,
                child: Some(owner),
                phase: Phase::Running,
                profile: "a".repeat(64),
                leaf: Some(fixture.leaf.id().clone()),
                allowed: limits.allowed,
                request: Demand { cpu: 2, memory_mib: 128 },
                ..Row::default()
            };
            row.grant([1, 3].into_iter().collect());
            row.grant.backend = Backend::CgroupAffinity;
            let grant = row.grant;
            q.rows.push(row);
            Ok((grant, true))
        })
        .unwrap();
    let lease = Lease::new(&state, Seat::new(1, owner, None, None));
    reconcile::draining(&lease, false).unwrap();
    let mut controller = Controller::new(&grant);
    fixture.set("cgroup.events", "populated 1");
    for (mib, drift) in [(384, true), (128, false)] {
        fixture.set("memory.high", &(mib * MIB).to_string());
        let tick = Tick { lease: &lease, child: owner, elapsed: run::TICK, sampled: Instant::now(), counters: fixture.leaf.sample(), stalled: Some(false) };
        controller.check_drain(&tick, Some(&fixture.leaf), false).unwrap();
        let mut rows = state.visible().unwrap();
        let pool = queue::pool(&rows, &limits);
        assert_eq!(pool.drift, drift);
        assert_eq!(control::preflight(&grant, &pool, Target::MemoryMib(384), false, false).is_err(), drift);
        rows.push(Row { ticket: 2, allowed: limits.allowed, request: Demand { cpu: 1, memory_mib: 256 }, ..Row::default() });
        assert_eq!(queue::select(&rows, |_| Some(limits), 0) == queue::Selection::Wait, drift);
    }
}

#[test]
fn a_static_affinity_subset_keeps_the_full_charge_and_allows_memory_relief() {
    let process = IdleChild::new();
    let child = identity(process.0.id());
    let allowed = platform::affinity(child.pid).unwrap();
    let narrow = allowed.lowest(1);
    assert_eq!(platform::pin(child.pid, &narrow).unwrap(), Backend::Affinity);
    let extra = (0..CpuSet::MAX).find(|id| !narrow.iter().any(|n| n == *id)).unwrap();
    let ids = narrow.union(&[extra].into_iter().collect());
    let mut fixture = Fixture::new();
    fixture.enter(child);
    fixture.set("memory.high", &(128 * MIB).to_string());
    let mut grant = memory_change().0;
    grant.backend = Backend::CgroupAffinity;
    grant.cpu_ids = ids;
    grant.base_ids = ids;
    let pending = Pending { from: grant.current, to: Demand { cpu: 2, memory_mib: 160 }, cpu_ids: ids, reason: Reason::MemoryPressure, revision: 1 };
    assert_eq!(running(Some(&fixture.leaf), child, &grant), Coverage::Exact);
    let outside = Grant { cpu_ids: [extra].into_iter().collect(), ..grant };
    assert_eq!(running(Some(&fixture.leaf), child, &outside), Coverage::Escaped);
    apply(&mut fixture.leaf, child, grant, pending, (&Counters::default(), Instant::now())).unwrap();
    assert_eq!(running(Some(&fixture.leaf), child, &Grant { current: pending.to, ..grant }), Coverage::Exact);
    assert_eq!(platform::affinity(child.pid).unwrap(), narrow);
}

#[test]
fn reserve_return_rechecks_events_psi_usage_and_the_confirmed_old_threshold() {
    let mut fixture = Fixture::new();
    let child = this_process();
    fixture.enter(child);
    let (grant, pending) = memory_change();
    let last = Counters { high: Some(0), tree_high: Some(0), oom: Some(0), memory_some_us: Some(5), ..Counters::default() };
    let from = (grant.current.memory_mib * MIB).to_string();
    let to = (pending.to.memory_mib * MIB).to_string();
    let cases = [
        ("memory.pressure", "full total=5\n".to_owned()),
        ("memory.pressure", "some total=4\n".to_owned()),
        ("memory.pressure", "some total=50005\n".to_owned()),
        ("memory.peak", (80 * MIB + 1).to_string()),
        ("memory.events.local", "high 1\n".to_owned()),
        ("memory.events.local", "high ???\n".to_owned()),
        ("memory.events", "high 1\noom 0\noom_kill 0\n".to_owned()),
        ("memory.events", "high 0\noom 1\noom_kill 0\n".to_owned()),
        ("memory.events", "high 0\noom 0\noom_kill 1\n".to_owned()),
        ("memory.events", "high 0\noom 0\n".to_owned()),
        ("memory.current", (80 * MIB + 1).to_string()),
        ("memory.high", "999999999".to_owned()),
    ];
    for (name, unsafe_value) in cases {
        fixture.set("memory.high", &from);
        fixture.set("memory.current", &(80 * MIB).to_string());
        fixture.set("memory.peak", &(80 * MIB).to_string());
        fixture.set("memory.events", "high 0\noom 0\noom_kill 0\n");
        fixture.set("memory.events.local", "high 0\n");
        fixture.set("memory.pressure", "some total=5\n");
        fixture.set(name, &unsafe_value);
        let before = fixture.actual_high();
        assert!(
            apply(&mut fixture.leaf, child, grant, pending, (&last, Instant::now() - std::time::Duration::from_millis(50))).is_err(),
            "guard failed for {name}={unsafe_value}"
        );
        assert_eq!(fixture.actual_high(), before);
    }
    fixture.set("memory.high", &from);
    apply(&mut fixture.leaf, child, grant, pending, (&last, Instant::now() - std::time::Duration::from_millis(50))).unwrap();
    assert_eq!(fixture.actual_high(), to);
    assert_eq!(running(Some(&fixture.leaf), child, &Grant { current: pending.to, ..grant }), Coverage::Exact);
}

#[test]
fn a_stale_or_combined_transition_cannot_touch_either_control() {
    let mut fixture = Fixture::new();
    let child = this_process();
    fixture.enter(child);
    let (mut grant, pending) = memory_change();
    grant.backend = Backend::CgroupCpuset;
    fixture.set("memory.high", &(128 * MIB).to_string());
    fixture.set("cpuset.cpus", "1,3\n");
    fixture.set("cpuset.cpus.effective", "1,3\n");
    let stale = Pending { from: pending.to, to: pending.from, ..pending };
    let combined = Pending { to: Demand { cpu: 3, ..pending.to }, cpu_ids: [1, 3, 5].into_iter().collect(), ..pending };
    for invalid in [stale, combined] {
        assert!(apply(&mut fixture.leaf, child, grant, invalid, (&Counters::default(), Instant::now())).is_err());
    }
    assert_eq!(fixture.actual_high(), (128 * MIB).to_string());
    assert_eq!(fs::read_to_string(fixture.dir.join("cpuset.cpus")).unwrap(), "1,3\n");
}

#[test]
fn read_only_reopen_cannot_actuate_even_a_valid_transition() {
    let fixture = Fixture::new();
    let child = this_process();
    fixture.enter(child);
    let (mut grant, pending) = memory_change();
    let original = (pending.to.memory_mib * MIB).to_string();
    fixture.set("memory.high", &original);
    grant.current = pending.to;
    let growth = Pending { from: pending.to, to: pending.from, ..pending };
    let mut reader = Leaf::reopen(fixture.leaf.parent.try_clone().unwrap(), fixture.leaf.name.clone(), fixture.leaf.id()).unwrap();
    assert_eq!(running(Some(&reader), child, &grant), Coverage::Exact);
    assert!(apply(&mut reader, child, grant, growth, (&Counters::default(), Instant::now())).is_err());
    assert_eq!(fixture.actual_high(), original);
}

#[test]
fn a_replacement_at_the_generated_name_cannot_be_removed_or_sampled() {
    let fixture = Fixture::new();
    let detached = fixture.dir.with_extension("old");
    fs::rename(&fixture.dir, &detached).unwrap();
    fs::create_dir(&fixture.dir).unwrap();
    assert!(Leaf::reopen(fixture.leaf.parent.try_clone().unwrap(), fixture.leaf.name.clone(), fixture.leaf.id()).is_err());
    assert!(fixture.leaf.remove().is_err());
    assert!(fixture.dir.is_dir());
    assert!(detached.is_dir());
}

#[test]
fn proven_removed_leaf_does_not_hold_a_draining_grant() {
    let fixture = Fixture::new();
    fs::remove_dir_all(&fixture.dir).unwrap();
    assert!(fixture.leaf.empty());
    fixture.leaf.remove().unwrap();
    assert!(!fixture.dir.exists());
}

#[test]
#[ignore = "requires a private cgroup2 delegation with a distinct borg-origin subgroup"]
fn incomplete_membership_needs_the_actual_cgroup_and_live_birth() {
    let (_, origin) = platform::cgroup(0).unwrap();
    assert!(origin.ends_with("borg-origin"));
    let source = File::open(&origin).unwrap();
    let parent = File::open(origin.parent().unwrap()).unwrap();
    let process = IdleChild::new();
    let child = identity(process.0.id());
    let other = format!("{}\n", std::process::id());
    for listing in ["", other.as_str()] {
        assert!(belongs_to(&source, child, listing, false));
        assert!(!belongs_to(&parent, child, listing, false));
        assert!(belongs_to(&parent, child, listing, true));
        assert!(!belongs_to(&source, Process { birth: child.birth.wrapping_add(1), ..child }, listing, true));
    }
}

#[test]
fn malformed_or_missing_population_never_releases_the_lease() {
    let fixture = Fixture::new();
    for events in ["populated 1\n", "populated 0\npopulated 1\n", "populated 0 garbage\n", "frozen 0\n"] {
        fixture.set("cgroup.events", events);
        assert!(!fixture.leaf.empty());
    }
    fs::remove_file(fixture.dir.join("cgroup.events")).unwrap();
    assert!(!fixture.leaf.empty());
    fixture.set("cgroup.events", "populated 0\n");
    assert!(fixture.leaf.empty());
}

#[test]
fn absent_and_malformed_counters_do_not_erase_independent_evidence() {
    let mut fixture = Fixture::new();
    fixture.set("memory.peak", &(48 * MIB).to_string());
    fixture.set("memory.events", "max 37\noom 0\noom_kill 0\nhigh ???\n");
    fixture.set("cpu.stat", "system_usec 230\nusage_usec 314\n");
    fixture.set("cpu.pressure", "some avg10=0.00 total=41\nfull avg10=0.00 total=2\n");
    assert_eq!(
        fixture.leaf.sample(),
        Counters { peak_bytes: Some(48 * MIB), oom: Some(0), cpu_usage_us: Some(314), cpu_some_us: Some(41), ..Counters::default() }
    );
    fixture.set("cpu.pressure", "some total=41 total=42\n");
    assert_eq!(fixture.leaf.sample().cpu_some_us, None);
}

#[test]
fn a_nested_high_vetoes_clean_comparisons_but_never_sets_the_outer_memory_floor() {
    use crate::schedule::{Hints, job, model};
    let mut fixture = Fixture::new();
    fixture.set("memory.peak", &(100 * MIB).to_string());
    fixture.set("memory.events", "high 5\noom 0\noom_kill 0\n");
    fixture.set("memory.high", &(3840 * MIB).to_string());
    for local in ["high 0\n", "high ???\n", "high 1\n"] {
        fixture.set("memory.events.local", local);
        let sample = job::tests::completed(Backend::CgroupCpuset, fixture.leaf.sample());
        let outer = local == "high 1\n";
        assert_eq!(sample.high_mib, outer.then_some(3840));
        assert!(sample.caveats.memory_pressure);
        let mut profile = model::Profile::default();
        model::observe(&mut profile, sample);
        let forecast = model::estimate(&profile, sample.capacity, Hints { placement: true, memory_mib: Some(128), ..Hints::default() });
        assert_eq!(forecast.expected_ms, None);
        assert_eq!(forecast.demand.memory_mib, if outer { 4800 } else { 128 });
    }
}

#[test]
fn an_ancestor_oom_victim_sets_the_floor_even_when_the_wrapper_succeeds() {
    use crate::schedule::{Hints, job, model};
    let mut fixture = Fixture::new();
    fixture.set("memory.peak", &(3000 * MIB).to_string());
    fixture.set("memory.events", "high 0\noom 0\noom_kill 1\noom_group_kill 0\n");
    fixture.set("memory.high", &(3840 * MIB).to_string());
    let observation = job::tests::completed(Backend::CgroupAffinity, fixture.leaf.sample());
    assert_eq!((observation.exit, observation.oom_mib), (0, Some(3840)));
    let mut profile = model::Profile::default();
    model::observe(&mut profile, observation);
    assert_eq!(model::estimate(&profile, observation.capacity, Hints::default()).demand.memory_mib, 5760);
}

#[test]
#[ignore = "requires a private memory delegation and no other processes in borg-origin"]
fn descriptor_peaks_measure_a_smaller_later_burst_without_resetting_history() {
    let (_, origin) = platform::cgroup(0).unwrap();
    assert!(origin.ends_with("borg-origin"));
    let dir = File::open(origin).unwrap();
    let mut peaks = controls::Peaks::open(&dir).unwrap();
    let mut buffer = String::new();
    peaks.roll().unwrap();
    let mut burst = |mib| {
        let code = format!("data=bytearray({mib}*1024**2)");
        assert!(Command::new("/usr/bin/python3").args(["-I", "-S", "-c", &code]).status().unwrap().success());
        peaks.roll().unwrap()
    };
    let first = burst(40);
    let second = burst(12);
    let lifetime = controls::scalar(&dir, c"memory.peak", &mut buffer).unwrap();
    eprintln!("interval peaks {first}, {second} bytes; lifetime peak {lifetime}");
    assert!(second >= 12 * MIB && second < first && lifetime >= first);
}

#[test]
fn an_external_threshold_change_cannot_make_the_next_run_infeasible() {
    use crate::schedule::{Hints, job, model};
    let mut fixture = Fixture::new();
    fixture.set("memory.peak", &(480 * MIB).to_string());
    fixture.set("memory.high", &(512 * MIB).to_string());
    fixture.set("memory.events", "high 1\noom 0\noom_kill 0\n");
    fixture.set("memory.events.local", "high 1\n");
    let sample = job::tests::completed(Backend::CgroupCpuset, fixture.leaf.sample());
    assert_eq!((sample.high_mib, sample.pressure_unknown), (None, true));
    let mut profile = model::Profile::default();
    model::observe(&mut profile, sample);
    let forecast = model::estimate(&profile, crate::schedule::Capacity { memory_mib: 3840, ..sample.capacity }, Hints::default());
    assert!(forecast.feasible);
    assert_eq!(forecast.demand.memory_mib, 1024);
}

#[test]
fn an_existing_candidate_is_not_adopted() {
    let fixture = Fixture::new();
    let parent_dir = fixture.dir.parent().unwrap();
    fs::write(parent_dir.join("cgroup.type"), "domain\n").unwrap();
    fs::write(parent_dir.join("cgroup.procs"), "").unwrap();
    let parent = path::creation_from(File::open(parent_dir).unwrap(), Path::new("")).unwrap();
    assert!(Leaf::create_in(parent, fixture.leaf.name.clone()).unwrap().is_none());
    assert!(fixture.leaf.empty());
}

#[test]
fn groups_a_job_left_behind_go_innermost_first_and_only_if_empty() {
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.dir.join("a/b/c")).unwrap();
    fs::create_dir_all(fixture.dir.join("d")).unwrap();
    fixture.leaf.prune().unwrap();
    assert!(!fixture.dir.join("a").exists() && !fixture.dir.join("d").exists());
    fs::create_dir_all(fixture.dir.join("busy/inner")).unwrap();
    // On a plain filesystem a file keeps the directory as a process would keep the group.
    fs::write(fixture.dir.join("busy/inner/held"), "").unwrap();
    assert!(fixture.leaf.prune().is_err());
    assert!(fixture.dir.join("busy/inner/held").exists() && fixture.dir.join("cgroup.events").exists());
}

#[test]
fn a_peer_in_transition_is_charged_not_adrift() {
    use crate::schedule::{Phase, Step};
    let me = this_process();
    let mut row = Row { ticket: 1, owner: me, child: Some(me), phase: Phase::Running, ..Row::default() };
    row.grant.backend = Backend::Advisory;
    let holds = |row: &Row| crate::schedule::leaf::charges_hold(&mut [row.clone()], None, &mut false);
    assert!(holds(&row));
    row.step = Some(Step::Issued);
    assert!(holds(&row));
    let limits = crate::schedule::limits().unwrap();
    assert!(crate::schedule::leaf::checked_pool(&mut [row.clone()], &limits, None, &mut false).drift, "no growth is decided beside it");
    row.control_drift = true;
    assert!(!holds(&row));
}

/// Between removing its group and its row, a finished job looks like one that lost its group.
#[test]
fn a_finished_peer_whose_group_is_gone_covers_its_charge() {
    let me = this_process();
    let mut row = Row { ticket: 1, owner: me, child: Some(me), phase: crate::schedule::Phase::Running, ..Row::default() };
    row.grant.backend = Backend::CgroupCpuset;
    let holds = |row: &Row| crate::schedule::leaf::charges_hold(&mut [row.clone()], None, &mut false);
    assert!(!holds(&row), "a live job without its group is adrift");
    row.child = Some(Process { birth: me.birth ^ 1, ..me });
    assert!(holds(&row));
}

/// A job may sort its workers into groups of its own.
#[test]
fn the_processes_of_a_job_are_those_of_all_its_groups() {
    let fixture = Fixture::new();
    fixture.set("cgroup.procs", "11\n12\n");
    for (group, pids) in [("a", "13\n"), ("a/deep", "14\n15\n"), ("b", "")] {
        fs::create_dir(fixture.dir.join(group)).unwrap();
        fs::write(fixture.dir.join(group).join("cgroup.procs"), pids).unwrap();
    }
    fs::create_dir(fixture.dir.join("gone")).unwrap();
    let mut seen = Vec::new();
    members::each(&fixture.leaf.dir, &mut String::new(), |pid| seen.push(pid)).unwrap();
    seen.sort_unstable();
    assert_eq!(seen, [11, 12, 13, 14, 15]);
}

#[test]
fn resident_memory_counts_every_process_and_one_that_is_gone_as_nothing() {
    let fixture = Fixture::new();
    let me = std::process::id();
    let statm = fs::read_to_string("/proc/self/statm").unwrap();
    let pages: u64 = statm.split(' ').nth(1).unwrap().parse().unwrap();
    let shared: u64 = statm.split(' ').nth(2).unwrap().parse().unwrap();
    fixture.set("cgroup.procs", &format!("{me}\n"));
    let one = fixture.leaf.resident_bytes(&mut Share::default()).unwrap();
    assert!(one >= pages * 4096 / 2, "{one} bytes, {pages} pages");
    fixture.set("cgroup.procs", &format!("{me}\n{me}\n4194305\n"));
    let two = fixture.leaf.resident_bytes(&mut Share::default()).unwrap();
    // No process can have the last number. Other tests of this process change its size meanwhile.
    assert!(two > one && two < one * 2 - shared * 4096 / 2, "{one} and {two} bytes, {shared} pages shared");
    fixture.set("cgroup.procs", "4194305\n");
    assert_eq!(fixture.leaf.resident_bytes(&mut Share::default()), None, "nobody left is not a job without memory");
    fixture.set("memory.current", "4096\n");
    fixture.set("cpu.stat", "usage_usec 1500\nuser_usec 1000\n");
    assert_eq!((fixture.leaf.memory_bytes(&mut Share::default()), fixture.leaf.cpu_used_us()), (Some(4096), Some(1500)));
}

/// Its mask cannot be read and it is in no group any more, as with one that escaped. But it did not.
#[test]
fn a_child_that_has_just_ended_did_not_escape() {
    let fixture = Fixture::new();
    let mut child = Command::new("cat").stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
    let process = identity(child.id());
    let grant = Grant { backend: Backend::Affinity, cpu_ids: platform::affinity(process.pid).unwrap(), ..Grant::default() };
    assert_eq!(running(None, process, &grant), Coverage::Exact);
    assert_eq!(placement(Some(&fixture.leaf), process, &grant), Coverage::Escaped);
    drop(child.stdin.take());
    child.wait().unwrap();
    assert_eq!(running(None, process, &grant), Coverage::Ended);
    let elsewhere = Grant { backend: Backend::Cgroup, ..grant };
    assert_eq!(placement(Some(&fixture.leaf), process, &elsewhere), Coverage::Ended);
}

#[test]
fn every_thread_and_process_of_a_job_gets_its_cpus_and_no_others() {
    let f = Fixture::new();
    let allowed = platform::affinity(0).unwrap();
    let Some(first) = allowed.iter().next() else { panic!("no CPU") };
    let one: CpuSet = [first].into_iter().collect();
    let mut child = Command::new("sh").args(["-c", "sleep 60 & echo $!; read x; kill $!"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut line = String::new();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(child.stdout.take().unwrap()), &mut line).unwrap();
    let below: u32 = line.trim().parse().unwrap();
    // One of them is gone already.
    let mut ended = Command::new("true").spawn().unwrap();
    ended.wait().unwrap();
    f.set("cgroup.procs", &format!("{}\n{below}\n{}\n", child.id(), ended.id()));
    let got = f.leaf.confine(&one);
    let masks = [child.id(), below].map(|pid| platform::affinity(pid).unwrap());
    f.set("cgroup.procs", &format!("{}\n{below}\n", child.id()));
    let settled = f.leaf.confine(&allowed);
    let back = [child.id(), below].map(|pid| platform::affinity(pid).unwrap());
    drop(child.stdin.take());
    child.wait().unwrap();
    assert_eq!(masks, [one, one]);
    // A process that is listed and never there may have left others, so it is not taken for done.
    assert!(got.is_err());
    settled.unwrap();
    assert_eq!(back, [allowed, allowed]);
}
