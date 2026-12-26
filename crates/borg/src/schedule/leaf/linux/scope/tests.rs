use std::io::Read as _;

use super::*;
use crate::schedule::leaf::linux::path;

impl Manager {
    /// One that makes no scope. Only [`Manager::leaf`] is below it.
    pub(in crate::schedule) fn nowhere() -> Self {
        Self { dir: PathBuf::from("/nonexistent"), device: 1, inode: 7, pids: u64::MAX }
    }

    /// The same with another limit on the number of processes.
    pub(in crate::schedule) fn elsewhere() -> Self {
        Self { pids: 1, ..Self::nowhere() }
    }

    pub(in crate::schedule) fn leaf() -> LeafId {
        LeafId { device: 1, root: 1, parents: vec![1, 7], inode: 9 }
    }
}

/// The limits that end in `.max` or `.high`, as a group without any of them shows them.
const OPEN: [(&str, &str); 9] = [
    ("cpu.max", "max 100000"),
    ("cpu.uclamp.max", "max"),
    ("memory.max", "max"),
    ("memory.high", "max"),
    ("memory.swap.max", "max"),
    ("memory.swap.high", "max"),
    ("memory.zswap.max", "max"),
    ("io.max", ""),
    ("rdma.max", "mlx4_0 hca_handle=max hca_object=max"),
];

/// A folder that looks like a group without limits.
struct Group(PathBuf);

impl Group {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("borg-scope-{}-{name}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for (file, free) in FREE.into_iter().chain(OPEN).chain([(PIDS, "max")]) {
            fs::write(dir.join(file), format!("{free}\n")).unwrap();
        }
        Self(dir)
    }

    fn with(&self, file: &str, value: &str) -> Option<u64> {
        let before = fs::read(self.0.join(file)).ok();
        fs::write(self.0.join(file), value).unwrap();
        let most = unlimited(std::iter::once(self.0.as_path()));
        match before {
            Some(before) => fs::write(self.0.join(file), before).unwrap(),
            None => fs::remove_file(self.0.join(file)).unwrap(),
        }
        most
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn nothing_is_lent_below_any_limit_the_scope_would_leave() {
    let (one, two) = (Group::new("one"), Group::new("two"));
    let groups = || [one.0.as_path(), two.0.as_path()].into_iter();
    assert_eq!(unlimited(groups()), Some(u64::MAX));
    let named = [
        ("cpu.weight", "50"),
        ("cpu.idle", "1"),
        ("cpuset.cpus", "0-3"),
        ("cpuset.mems", "0"),
        ("memory.zswap.writeback", "0"),
        ("io.weight", "default 10"),
        ("io.bfq.weight", "default 100\n8:16 10"),
        ("io.latency", "8:16 target=100"),
        ("io.prio.class", "idle"),
        ("cgroup.max.depth", "1"),
        ("cgroup.max.descendants", "0"),
        ("cgroup.freeze", "1"),
    ];
    assert_eq!(named.map(|(file, _)| file), FREE.map(|(file, _)| file));
    let ending = [
        ("cpu.max", "200000 100000"),
        ("cpu.uclamp.max", "50.00"),
        ("memory.max", "1073741824"),
        ("memory.high", "1073741824"),
        ("memory.swap.max", "0"),
        ("memory.swap.high", "1048576"),
        ("memory.zswap.max", "0"),
        ("io.max", "8:0 rbps=1048576 wbps=max riops=max wiops=max"),
        ("rdma.max", "mlx4_0 hca_handle=max hca_object=max\nmlx5_0 hca_handle=max hca_object=5"),
        // One that this list does not know.
        ("later.max", "res_a 7"),
    ];
    for (file, limit) in named.into_iter().chain(ending) {
        assert_eq!(two.with(file, limit), None, "{file}");
    }
    assert_eq!(two.with("misc.max", "res_a max\nres_b max"), Some(u64::MAX));
    // A number of processes is one the scope can be held to.
    assert_eq!(two.with(PIDS, "500"), Some(500));
    assert_eq!(two.with(PIDS, "?"), None);
    // Without a controller there is no file, and no limit.
    for (file, _) in FREE.into_iter().chain(OPEN) {
        fs::remove_file(one.0.join(file)).unwrap();
    }
    assert_eq!(unlimited(groups()), Some(u64::MAX));
    // One that cannot be read says nothing.
    fs::create_dir(one.0.join("cpu.max")).unwrap();
    assert_eq!(unlimited(groups()), None);
}

fn gone(what: &str, mut done: impl FnMut() -> bool) {
    let asked = Instant::now();
    while !done() {
        assert!(asked.elapsed() < Duration::from_secs(60), "{what}");
        std::thread::sleep(LOOK);
    }
}

#[test]
fn a_scope_gives_way_until_it_is_told_otherwise_and_ends_with_all_in_it() {
    let Some(manager) = Manager::find() else { return eprintln!("not checked: nothing can be lent here") };
    let Some(scope) = Scope::make(&manager, 7) else { return eprintln!("not checked: no service manager answers") };
    let path = platform::cgroup(scope.guard()).unwrap().1;
    assert_eq!(path.parent(), Some(manager.dir.as_path()));
    // It writes what it reads until its input ends, and nobody ends that here.
    let mut job = Command::new("cat").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    scope.take_in(job.id()).unwrap();
    assert_eq!(platform::cgroup(job.id()).unwrap().1, path);
    assert!(manager.holds(&path::creation_parent(scope.guard()).unwrap().id));
    let shows = |file: &str| fs::read_to_string(path.join(file)).unwrap().trim().to_owned();
    let all = || (shows("cpu.idle"), shows("cpu.weight"), shows("cpu.max"));
    let own = ("0".to_owned(), "100".to_owned(), "max 100000".to_owned());
    assert_eq!(shows("cpu.idle"), "1");
    scope.hold(Pace::Idle).unwrap();
    assert_eq!((shows("cpu.idle"), shows("cpu.max")), ("1".into(), own.2.clone()));
    scope.hold(Pace::Barely).unwrap();
    assert_eq!((shows("cpu.idle"), shows("cpu.max")), ("1".into(), "1000 100000".into()));
    scope.hold(Pace::Share).unwrap();
    assert_eq!(all(), own);
    // The service manager may write its own values again.
    for (file, value) in [("cpu.idle", "1"), ("cpu.weight", "50"), ("cpu.max", "5000 100000")] {
        fs::write(path.join(file), value).unwrap();
        scope.hold(Pace::Share).unwrap();
        assert_eq!(all(), own, "{file}");
    }
    scope.hold(Pace::Barely).unwrap();
    scope.hold(Pace::Idle).unwrap();
    assert_eq!((shows("cpu.idle"), shows("cpu.max")), ("1".into(), own.2));
    drop(scope);
    assert!(!job.wait().unwrap().success());
    assert_eq!(job.stdout.take().unwrap().read(&mut [0]).unwrap(), 0);
    gone("the empty scope is taken away", || !path.exists());
}

#[test]
fn a_name_that_is_taken_makes_no_scope_and_leaves_the_other_alone() {
    let Some(manager) = Manager::find() else { return eprintln!("not checked: nothing can be lent here") };
    let Some(first) = Scope::make(&manager, 8) else { return eprintln!("not checked: no service manager answers") };
    assert!(Scope::make(&manager, 8).is_none());
    // The guard of the second one knew the same path. It must not end a scope it is not in.
    assert!(platform::cgroup(first.guard()).is_some());
}
