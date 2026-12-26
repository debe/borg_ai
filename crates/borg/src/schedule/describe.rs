//! Who runs a local job and what for, read from the process that queued it: the queue holds neither, and
//! a new field there would lock out the older borg processes that share it.
//!
//! **Who** is the drone whose harness set its session variable in the job's shell. A harness started in
//! another's shell inherits the outer one's variable, so several are told apart by the ancestors, or not
//! at all: a job never shows a drone borg guessed. **What** is the command (`command`), safe to show.
//! Nothing here fails a view: what cannot be read is None.
//!
//! Costs: O(jobs + drones) per frame. One process read per live job, between two reads of its start time;
//! only a job with several harnesses' variables also reads its ancestors (at most procs.rs `ANCESTRY`).

mod command;

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::{Process, Row, cli};
use crate::top::{Drone, SEP};
use crate::{harness, names, procs};

/// What the process behind one job says about it; None for each part it does not.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Details {
    /// The label of the drone running it (top.rs `Drone::unowned`), when borg knows its session.
    pub drone: Option<String>,
    pub session: Option<String>,
    pub harness: Option<&'static str>,
    pub dir: Option<PathBuf>,
    pub command: Option<String>,
}

impl Details {
    /// The drone, else the harness and the directory it runs in, else the directory; `-` for neither.
    /// A home directory is `~`: its name is mostly the engineer's.
    pub fn who(&self) -> String {
        if let Some(drone) = &self.drone {
            return drone.clone();
        }
        let parts: Vec<String> = self.dir.as_deref().map(place).into_iter().chain(self.harness.map(str::to_owned)).collect();
        if parts.is_empty() { "-".to_owned() } else { parts.join(SEP) }
    }

    /// The name of the directory it runs in, never its path.
    pub fn dir_name(&self) -> Option<String> {
        self.dir.as_deref().map(place)
    }

    /// The label the job was given, then its command; `-` without either.
    pub fn what(&self, label: Option<&str>) -> String {
        match (label, self.command.as_deref()) {
            (Some(label), Some(command)) => format!("{label}: {command}"),
            (one, other) => one.or(other).unwrap_or("-").to_owned(),
        }
    }
}

fn place(dir: &Path) -> String {
    if std::env::var_os("HOME").is_some_and(|home| Path::new(&home) == dir) {
        return "~".to_owned();
    }
    let name = names::clean(&dir.file_name().unwrap_or(dir.as_os_str()).to_string_lossy());
    if name.is_empty() { "?".to_owned() } else { name }
}

/// A session id with its harness; the id is empty for a harness that names only its pid.
pub(super) type Caller = (String, &'static str);

/// The session that started this very process, by the same rules as that of any job.
pub(super) fn own() -> Option<Caller> {
    let vars = Vars::new();
    let env: Vec<_> = vars.wanted().filter_map(|var| Some((var, std::env::var_os(var)?))).collect();
    vars.caller(&env, procs::ancestry)
}

/// The variables that name a session, each with its harness.
struct Vars {
    sessions: Vec<(&'static str, &'static str)>,
    pids: Vec<(&'static str, &'static str)>,
}

/// The drones of one frame by session, and the variables that name one.
pub(super) struct Reader<'a> {
    drones: HashMap<&'a str, &'a Drone>,
    vars: Vars,
}

impl<'a> Reader<'a> {
    /// Over the drones a view already gathered. A session two collectives know is the one seen last.
    pub fn new(drones: impl IntoIterator<Item = &'a Drone>) -> Self {
        let mut known: HashMap<&str, &Drone> = HashMap::new();
        for drone in drones.into_iter().filter(|d| d.node.is_empty()) {
            known
                .entry(drone.p.session.as_str())
                .and_modify(|seen| {
                    if seen.p.ms < drone.p.ms {
                        *seen = drone
                    }
                })
                .or_insert(drone);
        }
        Self { drones: known, vars: Vars::new() }
    }

    pub fn details(&self, row: &Row) -> Details {
        let wanted: Vec<&'static str> = self.vars.wanted().collect();
        let read = |pid| {
            let started = procs::started(pid, &wanted)?;
            let caller = self.vars.caller(&started.env, || procs::ancestry_of(pid));
            Some((started, caller))
        };
        let Some((started, caller)) = unchanged(row.owner, |pid| procs::stat(pid).map(|(_, _, birth)| birth), read) else { return Details::default() };
        let (session, harness) = caller.unzip();
        Details { drone: self.drone(session.as_deref()), session, harness, dir: started.cwd, command: wrapped(&started.argv) }
    }

    /// The labels of all drones by session, for a view that names thousands of finished jobs.
    pub fn labels(&self) -> HashMap<&'a str, String> {
        self.drones.iter().map(|(&session, drone)| (session, drone.unowned())).collect()
    }

    /// The label of the drone running `session`, as it is called now.
    pub fn drone(&self, session: Option<&str>) -> Option<String> {
        self.drones.get(session?).map(|drone| drone.unowned())
    }
}

impl Vars {
    fn new() -> Self {
        Self { sessions: harness::session_vars(), pids: harness::pid_vars() }
    }

    fn wanted(&self) -> impl Iterator<Item = &'static str> {
        self.sessions.iter().chain(&self.pids).map(|(var, _)| *var)
    }

    /// The session that started a process with `env`: the only one named, else the one whose harness runs
    /// nearest among the ancestors. A harness that names only its pid competes too, so that what it runs
    /// is not taken for the outer one's. None is no session, or no telling which.
    fn caller(&self, env: &[(&'static str, OsString)], chain: impl FnOnce() -> Vec<String>) -> Option<Caller> {
        let value = |var: &str| env.iter().find(|(name, _)| *name == var)?.1.to_str().map(str::trim).filter(|v| !v.is_empty());
        let sessions = self.sessions.iter().filter_map(|&(var, name)| Some((value(var)?.to_owned(), name)));
        let pids = self.pids.iter().filter_map(|&(var, name)| value(var)?.parse::<u32>().ok().map(|_| (String::new(), name)));
        let mut named: Vec<Caller> = sessions.chain(pids).collect();
        let nearest = if named.len() > 1 { harness::innermost(&named, &chain()).cloned() } else { named.pop() };
        nearest.filter(|(session, _)| !session.is_empty())
    }
}

/// `read` of `process`, only when its pid named the same process before and after.
fn unchanged<T>(process: Process, birth: impl Fn(u32) -> Option<u64>, read: impl FnOnce(u32) -> Option<T>) -> Option<T> {
    let same = || birth(process.pid) == Some(process.birth);
    if !same() {
        return None;
    }
    read(process.pid).filter(|_| same())
}

/// The command a `borg schedule run` process was given; None for any other process.
fn wrapped(argv: &[OsString]) -> Option<String> {
    let (name, args) = argv.get(1..)?.split_first()?;
    if name != "schedule" {
        return None;
    }
    match cli::parse(args)? {
        cli::Command::Run(spec, _) => Some(command::text(spec.argv)),
        _ => None,
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;
    use std::process::{Child, Command, Stdio};

    use super::*;
    use crate::presence::{Presence, State};
    use crate::schedule::Phase;

    pub fn drone(session: &str, engineer: &str, repo: &str, harness: &str, number: &str, ms: i64) -> Drone {
        let p = Presence {
            session: session.into(),
            harness: harness.into(),
            engineer: engineer.into(),
            repo: repo.into(),
            collective: "c".into(),
            prompt: String::new(),
            files: Vec::new(),
            event: "prompt".into(),
            ms,
            started: 0,
            pid: None,
        };
        let designation = format!("{engineer}{SEP}{repo}{SEP}{harness}{number}");
        Drone { designation, number: 1, node: String::new(), host: String::new(), state: State::Working, paused: false, p }
    }

    fn env(vars: &[(&'static str, &str)]) -> Vec<(&'static str, OsString)> {
        vars.iter().map(|&(name, value)| (name, OsString::from(value))).collect()
    }

    fn chain(names: &[&str]) -> Vec<String> {
        names.iter().map(|&n| n.to_owned()).collect()
    }

    /// The variable of the harness called `name`: its session's, else its pid's.
    fn var(name: &str) -> &'static str {
        harness::session_vars().into_iter().chain(harness::pid_vars()).find(|(_, h)| *h == name).unwrap().0
    }

    /// A live process with the arguments, directory and environment of a queued job. The shell runs the
    /// script it finds under the name `schedule`, which waits until the job is dropped.
    struct Job {
        child: Child,
        dir: PathBuf,
    }

    impl Job {
        fn start(name: &str, args: &[&OsStr], vars: &[(&'static str, &str)]) -> Self {
            let root = std::env::temp_dir().canonicalize().unwrap().join(format!("borg-describe-{name}-{}", std::process::id()));
            let dir = root.join("widgets");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("schedule"), "echo\nread x\n").unwrap();
            let mut child = Command::new("/bin/sh")
                .args(["schedule", "run"])
                .args(args)
                .env_clear()
                .envs(vars.iter().copied())
                .current_dir(&dir)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            // It runs once it wrote its line: before that the pid may still show this test's own arguments.
            std::io::Read::read_exact(child.stdout.as_mut().unwrap(), &mut [0]).unwrap();
            Self { child, dir }
        }

        fn row(&self) -> Row {
            let pid = self.child.id();
            Row { ticket: 1, owner: Process { pid, birth: procs::stat(pid).unwrap().2 }, phase: Phase::Running, ..Row::default() }
        }

        fn end(&mut self) {
            drop(self.child.stdin.take());
            self.child.wait().unwrap();
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            self.end();
            let _ = std::fs::remove_dir_all(self.dir.parent().unwrap());
        }
    }

    fn args(list: &'static [&'static str]) -> Vec<&'static OsStr> {
        list.iter().map(OsStr::new).collect()
    }

    #[test]
    fn every_session_variable_names_its_drone_without_the_engineer() {
        for (var, name) in harness::session_vars() {
            let drones = [drone("s-1", "Ann Example", "widgets", name, " #2", 1), drone("s-2", "Ann Example", "gadgets", name, "", 1)];
            let mut job = Job::start(name, &args(&["--label", "api", "--", "/opt/bin/cargo", "test", "--token", "hunter2"]), &[(var, "s-1")]);
            let details = Reader::new(&drones).details(&job.row());
            assert_eq!(details.who(), format!("widgets · {name} #2"));
            assert_eq!(details.drone, Some(details.who()));
            assert_eq!((details.session.as_deref(), details.dir.as_deref()), (Some("s-1"), Some(job.dir.as_path())));
            assert_eq!(details.what(Some("api")), "api: cargo test --token [REDACTED]");
            assert_eq!(details.what(None), "cargo test --token [REDACTED]");

            // A session no drone has: its harness and the directory, not another drone.
            let unknown = Reader::new(&drones[1..]).details(&job.row());
            assert_eq!((unknown.drone.as_deref(), unknown.who()), (None, format!("widgets · {name}")));
            job.end();
        }
    }

    #[test]
    fn a_job_without_a_session_shows_its_directory_and_nobody() {
        let drones = [drone("s-1", "Ann Example", "widgets", "claude", "", 1)];
        let job = Job::start("plain", &args(&["--", "make"]), &[("USER", "ann")]);
        let details = Reader::new(&drones).details(&job.row());
        assert_eq!((details.who().as_str(), &details.drone, &details.session), ("widgets", &None, &None));
        let job = Job::start("pid", &args(&["--", "make"]), &[(var("opencode"), "4242")]);
        assert_eq!(Reader::new(&drones).details(&job.row()).who(), "widgets");
        // A home directory is named after its owner.
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        assert_eq!(Details { dir: Some(home), ..Details::default() }.who(), "~");
    }

    #[test]
    fn a_nested_harness_wins_in_both_nestings_and_an_unclear_one_names_nobody() {
        let vars = Vars::new();
        let both = env(&[(var("claude"), "outer-or-inner"), (var("omp"), "other")]);
        let caller = |env: &[(&'static str, OsString)], names: &[&str]| vars.caller(env, || chain(names)).map(|(session, _)| session);
        assert_eq!(caller(&both, &["bash", "omp", "bash", "claude", "init"]).as_deref(), Some("other"));
        assert_eq!(caller(&both, &["bash", "claude", "bash", "omp", "init"]).as_deref(), Some("outer-or-inner"));
        // One of them runs under another name, or neither is an ancestor any more.
        assert_eq!(caller(&both, &["bash", "node", "bash", "claude"]), None);
        assert_eq!(caller(&both, &[]), None);
        // A harness that names only its pid, inside another and around it.
        let pid = env(&[(var("claude"), "s"), (var("opencode"), "77")]);
        assert_eq!(caller(&pid, &["bash", "opencode", "bash", "claude"]), None);
        assert_eq!(caller(&pid, &["bash", "claude", "bash", "opencode"]).as_deref(), Some("s"));
        // Blank is not set.
        assert_eq!(caller(&env(&[(var("claude"), " s "), (var("omp"), " ")]), &[]).as_deref(), Some("s"));
    }

    /// Real processes named like the harnesses, one in the other: the drone is the inner one's, whichever it is.
    #[cfg(target_os = "linux")]
    #[test]
    fn real_nested_harnesses_name_the_inner_drone() {
        let root = std::env::temp_dir().join(format!("borg-describe-nested-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("schedule"), "echo $$\nread x\n").unwrap();
        for name in ["claude", "omp"] {
            std::os::unix::fs::symlink("/bin/sh", root.join(name)).unwrap();
        }
        let drones = [drone("a", "Ann Example", "widgets", "claude", "", 1), drone("b", "Ann Example", "widgets", "omp", "", 1)];
        for (outer, inner) in [("claude", "omp"), ("omp", "claude")] {
            // The command after each keeps its shell from being replaced by what it starts.
            let script = format!("./{inner} -c '/bin/sh schedule run -- make; :'; :");
            let mut child = Command::new(root.join(outer))
                .args(["-c", &script])
                .env_clear()
                .envs([(var("claude"), "a"), (var("omp"), "b")])
                .current_dir(&root)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut line = String::new();
            std::io::BufRead::read_line(&mut std::io::BufReader::new(child.stdout.as_mut().unwrap()), &mut line).unwrap();
            let pid = line.trim().parse().unwrap();
            let row = Row { owner: Process { pid, birth: procs::stat(pid).unwrap().2 }, ..Row::default() };
            let details = Reader::new(&drones).details(&row);
            drop(child.stdin.take());
            child.wait().unwrap();
            assert_eq!(details.who(), format!("widgets · {inner}"), "{inner} in {outer}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_dead_or_reused_process_is_not_described() {
        let mut job = Job::start("gone", &args(&["--", "make"]), &[(var("claude"), "s-1")]);
        let row = job.row();
        let reader = Reader::new(&[]);
        assert_eq!(reader.details(&row).command.as_deref(), Some("make"));
        let earlier = Row { owner: Process { birth: row.owner.birth - 1, ..row.owner }, ..Row::default() };
        assert_eq!(reader.details(&earlier), Details::default(), "the pid belongs to a later process");
        job.end();
        let gone = reader.details(&row);
        assert_eq!(gone, Details::default());
        assert_eq!((gone.who().as_str(), gone.what(None).as_str(), gone.what(Some("api")).as_str()), ("-", "-", "api"));
    }

    #[test]
    fn a_pid_reused_during_the_read_is_not_described() {
        let owner = Process { pid: 7, birth: 40 };
        let births = |list: [u64; 2]| {
            let seen = std::cell::Cell::new(0);
            move |_| {
                let at = seen.replace(seen.get() + 1);
                Some(list[at])
            }
        };
        assert_eq!(unchanged(owner, births([40, 40]), Some), Some(7));
        assert_eq!(unchanged(owner, births([40, 41]), Some), None);
        assert_eq!(unchanged(owner, births([41, 40]), Some), None);
    }

    #[test]
    fn only_a_schedule_run_has_a_command_and_any_bytes_do() {
        let odd = OsStr::from_bytes(b"\xff\x1b[2J");
        let job = Job::start("bytes", &[OsStr::new("--"), OsStr::new("tool"), odd], &[]);
        assert_eq!(Reader::new(&[]).details(&job.row()).command.as_deref(), Some("tool \u{fffd} [2J"));
        let of = |list: &[&str]| wrapped(&list.iter().map(OsString::from).collect::<Vec<_>>());
        assert_eq!(of(&["borg", "schedule", "run", "--cpu", "1", "--", "make", "all"]).as_deref(), Some("make all"));
        for other in [&["borg"][..], &[], &["borg", "schedule"], &["borg", "schedule", "status"], &["borg", "top"], &["vim", "run", "--", "x"]] {
            assert_eq!(of(other), None, "{other:?}");
        }
    }

    #[test]
    fn the_drone_seen_last_answers_for_a_session_of_two_collectives() {
        let mut remote = drone("s", "Bob", "elsewhere", "claude", "", 99);
        remote.node = "key".into();
        let drones = [drone("s", "Ann", "new", "claude", "", 5), drone("s", "Ann", "old", "claude", "", 3), remote];
        assert_eq!(Reader::new(&drones).drones["s"].unowned(), "new · claude");
        // An engineer who is called like a label keeps out of it.
        assert_eq!(drone("s", "widgets · claude", "widgets", "claude", " #3", 1).unowned(), "widgets · claude #3");
    }
}
