//! Memory control for an ordinary user in a real user service. The coordinator stays outside.
//! Only the transient service made for one job is ever changed.

use super::*;

/// How each unsuitable service differs from a dedicated one.
const PREPARE: &str = r#"
group=/sys/fs/cgroup$(cut -d: -f3 /proc/self/cgroup)
case $1 in
shared) sleep 60 & ;;
divided) mkdir "$group/neighbour" || exit 99 ;;
neighbour) mkdir "${group%/*}/neighbour" || exit 99 ;;
unnamed) export SYSTEMD_EXEC_PID=1 ;;
esac
shift
exec "$@"
"#;
/// Lists what is left once Borg is gone, while the service manager still keeps the service.
const AFTER: &str = r#"
group=/sys/fs/cgroup$(cut -d: -f3 /proc/self/cgroup)/
service=${group%.service/*}.service
find "$service" -type d > after.tmp
sed 's/^/shared:/' "$service/cgroup.subtree_control" >> after.tmp
mv after.tmp after
"#;
const HOLD: &str = "echo $$ > nested.pid; read -r line || :";

/// `plain` is the documented command: the service manager starts Borg itself.
fn service(b: &Boxed, kind: &str) -> LiveJob {
    service_with(b, kind, HOLD)
}

fn service_with(b: &Boxed, kind: &str, script: &str) -> LiveJob {
    let job = b.command(&["schedule", "run", "--label", "nested", "--cpu", "1", "--memory-mib", "64", "--", "/bin/sh", "-c", script]);
    let after = b.work().join("after.sh");
    fs::write(&after, AFTER).unwrap();
    let mut run = Command::new("systemd-run");
    run.args(["--user", "--wait", "--pipe", "--collect", "--quiet", "--expand-environment=no", "-p"]);
    run.arg(if kind == "renamed" { "DelegateSubgroup=other" } else { "DelegateSubgroup=borg-origin" });
    if kind == "forced" {
        run.args(["-p", "RestartForceExitStatus=77"]);
    }
    if kind == "restarting" {
        run.args(["-p", "Restart=on-abnormal"]);
    }
    run.args(["-p", if kind == "uncontrolled" { "Delegate=pids" } else { "Delegate=memory" }]);
    run.arg(format!("--working-directory={}", b.work().display())).arg("-p").arg(format!("ExecStopPost=/bin/sh {}", after.display()));
    for (name, value) in job.get_envs() {
        run.arg(format!("--setenv={}={}", name.to_str().unwrap(), value.unwrap().to_str().unwrap()));
    }
    if kind != "plain" {
        run.args(["/bin/sh", "-c", PREPARE, "prepare", kind]);
    }
    run.arg(job.get_program()).args(job.get_args());
    LiveJob::spawn(b, "nested", run)
}

fn owner(b: &Boxed) -> u32 {
    u32::try_from(row(b, "nested")["owner"]["pid"].as_u64().unwrap()).unwrap()
}

fn left_behind(b: &Boxed) -> Vec<String> {
    let list = observe("service to end", || fs::read_to_string(b.work().join("after")).ok().filter(|text| text.ends_with('\n')));
    list.lines()
        .filter_map(|dir| dir.rsplit('/').next())
        .filter(|name| name.starts_with("shared:") && name.len() > 7 || name.starts_with("borg-") && *name != "borg-origin")
        .map(str::to_owned)
        .collect()
}

#[test]
#[ignore = "requires a systemd user manager with a memory controller and Linux 6.16"]
fn an_ordinary_user_controls_memory_below_the_inherited_group() {
    let b = Boxed::new("nested-live");
    let job = service(&b, "plain");
    let leader = marker_pid(&b, "nested.pid");
    let (lease, leaf) = (row(&b, "nested"), cgroup_of(leader));
    assert_eq!(lease["grant"]["backend"], "cgroup+affinity", "{lease}");
    let origin = leaf.parent().unwrap();
    assert!(origin.ends_with("borg-origin"), "the job left the inherited group: {leaf:?}");
    assert_eq!(cgroup_of(owner(&b)), origin.join(format!("borg-{}-owner", owner(&b))));
    assert_eq!(fs::read_to_string(origin.join("cgroup.procs")).unwrap(), "");
    assert_eq!(memory(&leaf, "memory.high"), 64 * MIB);
    applied(&b, lease["ticket"].as_u64().unwrap(), "--memory-mib", 96);
    assert_eq!(memory(&leaf, "memory.high"), 96 * MIB);
    assert_eq!(cgroup_of(leader), leaf);
    let log = job.finish();
    assert!(!log.contains("unconfirmed"), "{log}");
    assert_eq!(left_behind(&b), Vec::<String>::new());
    assert!(b.rows().is_empty());
}

#[test]
#[ignore = "requires a systemd user manager with a memory controller and Linux 6.16"]
fn cancellation_restores_the_group_and_owner_death_leaves_no_worker_or_charge() {
    for signal in [libc::SIGTERM, libc::SIGKILL] {
        let b = Boxed::new(&format!("nested-stop-{signal}"));
        let job = service(&b, "plain");
        let leader = marker_pid(&b, "nested.pid");
        let leaf = cgroup_of(leader);
        let pid = libc::pid_t::try_from(owner(&b)).unwrap();
        // SAFETY: the live owner of this test's own service, just read from its lease.
        assert_eq!(unsafe { libc::kill(pid, signal) }, 0);
        // `systemd-run` reports a service that a signal killed as 255.
        job.exit(if signal == libc::SIGTERM { 143 } else { 255 });
        observe("job group to disappear", || (!leaf.exists()).then_some(()));
        if signal == libc::SIGTERM {
            assert_eq!(left_behind(&b), Vec::<String>::new());
        }
        success(b.command(&["schedule", "run", "--wait-seconds", "0", "--", "/usr/bin/true"]));
        assert!(b.rows().is_empty(), "{:?}", b.queue());
    }
}

#[test]
#[ignore = "requires a systemd user manager with a memory controller"]
fn a_service_that_is_not_dedicated_keeps_static_placement_and_moves_nobody() {
    for kind in ["shared", "neighbour", "divided", "unnamed", "uncontrolled", "renamed", "restarting", "forced"] {
        let b = Boxed::new(&format!("nested-{kind}"));
        let job = service(&b, kind);
        marker_pid(&b, "nested.pid");
        let lease = row(&b, "nested");
        assert_eq!(lease["grant"]["backend"], "affinity", "{kind}: {lease}");
        let group = if kind == "renamed" { "other" } else { "borg-origin" };
        assert!(cgroup_of(owner(&b)).ends_with(group), "{kind}: the owner moved");
        job.finish();
        assert_eq!(left_behind(&b), Vec::<String>::new());
    }
}

fn sample(b: &Boxed) -> Value {
    let data: Value = serde_json::from_slice(&fs::read(b.state("history.json")).unwrap()).unwrap();
    data["profiles"].as_object().unwrap().values().next().unwrap()["profile"].clone()
}

#[test]
#[ignore = "requires a systemd user manager with a memory controller and Linux 6.16"]
fn groups_the_job_left_behind_are_removed_with_its_own() {
    let b = Boxed::new("nested-leftover");
    let job = service_with(&b, "plain", "mkdir -p /sys/fs/cgroup$(cut -d: -f3 /proc/self/cgroup)/one/two && echo $$ > nested.pid; read -r line || :");
    let leaf = cgroup_of(marker_pid(&b, "nested.pid"));
    assert!(leaf.join("one/two").is_dir());
    let log = job.finish();
    assert!(!log.contains("unconfirmed"), "{log}");
    assert_eq!(left_behind(&b), Vec::<String>::new());
    assert!(b.rows().is_empty());
    assert_eq!(sample(&b)["recent"][0]["quality"], "cgroup");
}

#[test]
#[ignore = "requires a systemd user manager with a memory controller and Linux 6.16"]
fn a_worker_that_outlives_the_leader_outside_the_tree_teaches_no_lower_need() {
    let b = Boxed::new("nested-stray");
    let script = "systemd-run --user --scope --quiet /bin/sh -c 'echo $$ > nested.pid; sleep 2' & while [ ! -e nested.pid ]; do sleep 0.05; done";
    let job = service_with(&b, "plain", script);
    job.finish();
    let profile = sample(&b);
    assert_eq!((&profile["recent"][0]["quality"], &profile["memory"]["clean"]), (&json!("rusage"), &json!(0)), "{profile}");
}
