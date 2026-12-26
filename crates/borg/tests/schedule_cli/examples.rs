//! Execute the commands taught by the S-only install. The two suites depend on a real build
//! marker but not on each other; Borg sees exactly the same Gradle argv on both runs.

use super::*;
use std::os::unix::fs::PermissionsExt as _;

fn fixture(b: &Boxed, name: &str, commands: &str) {
    let p = b.work().join(name);
    fs::write(&p, format!("#!/bin/sh\nset -eu\n: \"${{BORG_SCHEDULE_TICKET:?}}\"\n{commands}\n")).unwrap();
    fs::set_permissions(p, fs::Permissions::from_mode(0o700)).unwrap();
}

fn submit(b: &Boxed, args: &[&str]) -> Command {
    let mut cmd = b.command(&["schedule", "run"]);
    cmd.args(args)
        .env("PATH", std::env::join_paths([b.work(), PathBuf::from("/usr/bin"), PathBuf::from("/bin")]).unwrap())
        .env("TEST_BINARY", std::env::current_exe().unwrap())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd
}

fn gradle(b: &Boxed, label: &str, mib: u64) -> Child {
    submit(b, &["--label", label, "--memory-mib", "16", "--", "./gradlew", "--no-daemon", "test"]).env("PRESSURE_MIB", mib.to_string()).spawn().unwrap()
}

fn check(child: Child) {
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{out:?}");
}

#[test]
fn ready_build_then_independent_suites_learn_without_lesson_automation() {
    if let Some(mib) = std::env::var_os("BORG_FIXTURE_TOUCH") {
        let n = mib.to_str().unwrap().parse::<usize>().unwrap();
        let mut bytes = vec![0u8; n * 1024 * 1024];
        for x in bytes.iter_mut().step_by(4096) {
            *x = 1;
        }
        std::hint::black_box(&bytes);
        fs::write(format!("touched-{n}"), b"private worker output").unwrap();
        return;
    }
    let b = Boxed::new("examples");
    let home = b.path("home");
    success(b.command(&[
        "setup",
        "--home",
        home.to_str().unwrap(),
        "--yes",
        "--harness",
        "claude",
        "--features",
        "scheduling",
        "--max-cpu",
        "2",
        "--max-memory-mib",
        "512",
    ]));
    assert!(!home.join(".config/borg/collectives.json").exists());
    let guide = fs::read_to_string(home.join(".claude/skills/borg/SKILL.md")).unwrap();
    for example in [
        "borg schedule run --label build -- cargo build",
        "borg schedule run --label integration -- ./gradlew --no-daemon test",
        "borg schedule run --label e2e -- npm run e2e",
    ] {
        assert!(guide.contains(example), "{example}");
    }
    fixture(&b, "cargo", "test \"$*\" = build; echo built > build.ok");
    fixture(&b, "npm", "test -f build.ok; test \"$*\" = 'run e2e'; echo ready > npm.ok");
    fixture(
        &b,
        "gradlew",
        r#"test -f build.ok
    test "$*" = '--no-daemon test'
    echo "$BORG_SCHEDULE_MEMORY_MIB" >> initial
    export BORG_FIXTURE_TOUCH="$PRESSURE_MIB"
    exec "$TEST_BINARY" --exact examples::ready_build_then_independent_suites_learn_without_lesson_automation"#,
    );
    success(submit(&b, &["--label", "build", "--", "cargo", "build"]));
    let first = gradle(&b, "integration", 32);
    let other = submit(&b, &["--label", "e2e", "--", "npm", "run", "e2e"]).spawn().unwrap();
    check(first);
    check(other);
    assert!(b.work().join("npm.ok").is_file() && b.work().join("touched-32").is_file());
    let estimate = || b.json(&["schedule", "estimate", "--memory-mib", "16", "--json", "--", "./gradlew", "--no-daemon", "test"]);
    let after_first = estimate();
    check(gradle(&b, "renamed", 64));
    let after_second = estimate();
    assert!(b.work().join("touched-64").is_file());
    let initial = fs::read_to_string(b.work().join("initial")).unwrap();
    assert_eq!(initial, format!("16\n{}\n", after_first["memory_mib"]));
    assert_eq!(after_first["samples"], 1);
    assert_eq!(after_second["samples"], 2);
    let first = after_first["memory_mib"].as_u64().unwrap();
    let second = after_second["memory_mib"].as_u64().unwrap();
    eprintln!("real touched memory: initial=16 MiB, after 32 MiB={first}, after 64 MiB={second}");
    assert!(first >= 32 && second >= 64 && second > first, "{after_first} -> {after_second}");
    assert_eq!(b.json(&["schedule", "estimate", "--json", "--", "npm", "run", "e2e"])["samples"], 1);
    let data = fs::read_to_string(b.state("history.json")).unwrap();
    for word in ["integration", "renamed", "gradlew", "--no-daemon", "PRESSURE_MIB", "private worker output", b.0.to_str().unwrap()] {
        assert!(!data.contains(word), "history leaked {word}");
    }
    assert!(b.rows().is_empty());
}
