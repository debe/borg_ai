//! Per-user policy, real installs, confirmation races and repair. No test reaches the caller's HOME.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable)]

#[path = "evolution_cli/erase.rs"]
mod erase;
#[path = "evolution_cli/events.rs"]
mod events;

use std::fs;
use std::io::{Read, Write};
use std::os::fd::FromRawFd as _;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use serde_json::{Value, json};

const FILE: &str = ".config/borg/evolution.json";
const SKILL: &str = ".claude/skills/borg";

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        let home = std::env::temp_dir().join(format!("borg-evolution-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(&home).unwrap();
        Self(home)
    }
    fn path(&self, rel: &str) -> PathBuf {
        self.0.join(rel)
    }
    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_borg"));
        command
            .current_dir(&self.0)
            .args(args)
            .env_clear()
            .env("HOME", &self.0)
            .env("BORG_UPDATE_CHECK", "off")
            .env("PATH", "/usr/bin:/bin")
            .env("BORG_VECTORS", "off")
            .env("BORG_NOTIFY", "off")
            .env("BORG_BIN", env!("CARGO_BIN_EXE_borg"))
            .stdin(Stdio::null());
        command
    }
    fn run(&self, args: &[&str], code: i32) -> String {
        let out = self.command(args).output().unwrap();
        assert_eq!(out.status.code(), Some(code), "{args:?} {}", text(&out));
        text(&out)
    }
    fn policy(&self) -> Value {
        serde_json::from_slice(&fs::read(self.path(FILE)).unwrap()).unwrap()
    }
    fn empty(&self) {
        assert_eq!(fs::read_dir(&self.0).unwrap().count(), 0, "no writes, including lock files");
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn text(out: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
}

#[test]
fn a_preview_without_a_file_and_bad_options_never_write() {
    let home = Home::new("preview");
    let shown = home.run(&["evolution"], 0);
    assert!(shown.contains("messaging,learning,scheduling") && shown.contains("absent") && shown.contains("auto"));
    assert!(home.run(&["evolution", "--features", "none"], 0).contains("dry run"));
    assert!(home.run(&["install", "claude", "--features", "messaging"], 0).contains("dry run"));
    for flags in [
        &["--features", ""][..],
        &["--features", "none,messaging"],
        &["--features", "messaging,unknown"],
        &["--features", "learning,learning"],
        &["--features", "scheduling,scheduling"],
        &["--features", "none,scheduling"],
        &["--features", "none", "--features", "none"],
        &["--max-cpu", "0"],
        &["--max-cpu", "4294967296"],
        &["--max-memory-mib", "18446744073709551616"],
        &["--max-memory-mib", "1", "--max-memory-mib", "auto"],
        &["--max-cpu", "auto", "--max-cpu", "1"],
    ] {
        for command in [&["evolution", "--apply"][..], &["install", "claude", "--apply"], &["setup", "--yes"]] {
            home.run(&[command, flags].concat(), 2);
        }
    }
    let out = home.command(&["evolution", "--features", "none", "--apply"]).env_remove("HOME").output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out).contains("HOME"));
    home.empty();
}

#[test]
fn invalid_policy_does_not_turn_into_a_fresh_install() {
    let h = Home::new("corrupt");
    let dir = h.path(".config/borg");
    fs::create_dir_all(&dir).unwrap();
    let policy = h.path(FILE);
    for data in ["broken", r#"{"features":[],"max_cpu":0}"#, r#"{"features":[],"features":["learning"]}"#, r#"{"features":[],"extra":0}"#] {
        fs::write(&policy, data).unwrap();
        for args in [&["install", "claude", "--apply"][..], &["evolution", "--features", "messaging", "--apply"], &["setup", "--yes"], &["doctor"], &["status"]]
        {
            assert!(h.run(args, 1).contains("evolution.json"));
        }
        assert_eq!(fs::read_to_string(&policy).unwrap(), data);
    }
    fs::remove_file(&policy).unwrap();
    symlink("gone", &policy).unwrap();
    h.run(&["install", "claude", "--apply"], 1);
    assert!(!dir.join("gone").exists());
    fs::remove_file(&policy).unwrap();
    fs::create_dir(&policy).unwrap();
    h.run(&["evolution", "--features", "none", "--apply"], 1);
    assert!(policy.is_dir());
    assert!(!dir.join("evolution.lock").exists() && !h.path(".claude").exists() && !h.path(".local").exists());
}

#[test]
fn selected_home_preserves_caps_and_other_keys_and_uninstall_keeps_policy() {
    let outside = Home::new("outside");
    let inside = Home::new("inside");
    let run = |args: &[&str]| {
        let out = outside.command(args).arg("--home").arg(&inside.0).env("CLAUDE_CONFIG_DIR", &outside.0).env("BORG_HOME", &outside.0).output().unwrap();
        assert!(out.status.success(), "{}", text(&out));
        text(&out)
    };
    run(&["install", "claude", "--features", "messaging", "--max-cpu", "3", "--max-memory-mib", "4321", "--apply"]);
    let saved = json!({"features":["messaging"],"max_cpu":3,"max_memory_mib":4321});
    assert_eq!(inside.policy(), saved);
    let p = inside.path(FILE);
    assert_eq!(p.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    assert!(inside.path(SKILL).join("references/handoff.md").is_file());
    assert!(!inside.path(SKILL).join("references/vectors.md").exists());
    assert!(!run(&["doctor"]).contains("vector model"));
    run(&["evolution", "--max-cpu", "auto", "--apply"]);
    assert_eq!(inside.policy(), json!({"features":["messaging"], "max_memory_mib":4321}));
    let backup = fs::read_dir(p.parent().unwrap()).unwrap().flatten().map(|e| e.path()).find(|p| p.to_string_lossy().contains("borg-backup")).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&fs::read(backup).unwrap()).unwrap(), saved);
    run(&["evolution", "--max-cpu", "3", "--apply"]);
    assert!(run(&["status"]).contains("max_cpu: 3"));
    run(&["uninstall", "claude", "--apply"]);
    assert!(!inside.path(SKILL).join("SKILL.md").exists());
    assert_eq!(inside.policy(), saved);
    outside.empty();
}

#[test]
fn aliased_selected_roots_allow_the_whole_guidance_lifecycle() {
    let h = Home::new("aliased-roots");
    let physical = h.path("physical");
    let alias = h.path("alias");
    fs::create_dir(&physical).unwrap();
    symlink(&physical, &alias).unwrap();
    let env_home = physical.join("via-env");
    fs::create_dir(&env_home).unwrap();
    let env_config = env_home.join("config-alias");
    symlink(physical.join("external-config"), &env_config).unwrap();
    fs::create_dir(physical.join("external-config")).unwrap();
    for (selector, root, config, harness) in [
        ("--home", alias.clone(), physical.join(".claude"), "claude"),
        ("HOME", alias.join("via-env"), env_home.join(".claude"), "claude"),
        ("CLAUDE_CONFIG_DIR", env_config, physical.join("external-config"), "claude"),
        ("XDG_CONFIG_HOME", alias.join("external-config"), physical.join("external-config/opencode"), "opencode"),
    ] {
        let run = |args: &[&str]| {
            let mut command = h.command(args);
            command.env("PATH", h.path("bin"));
            match selector {
                "--home" => command.arg(selector).arg(&root),
                "HOME" => command.env(selector, &root),
                _ => command.env("HOME", &env_home).env(selector, &root),
            };
            let out = command.output().unwrap();
            assert!(out.status.success(), "{selector} {args:?}: {}", text(&out));
            text(&out)
        };
        let skill = config.join("skills/borg/SKILL.md");
        let installed = |status: &str| status.lines().any(|line| line.trim_start().starts_with(harness) && line.contains("skill installed"));
        run(&["install", harness, "--features", "scheduling", "--apply"]);
        assert!(fs::read_to_string(&skill).unwrap().contains("borg schedule run"), "{selector}");
        assert!(installed(&run(&["status"])), "{selector}");
        assert!(run(&["doctor"]).contains(&format!("{harness}: borg skill installed")), "{selector}");
        run(&["evolution", "--features", "none", "--apply"]);
        assert!(!fs::read_to_string(&skill).unwrap().contains("borg schedule run"), "{selector}");
        assert!(installed(&run(&["status"])), "{selector}");
        run(&["uninstall", harness, "--apply"]);
        assert!(!skill.exists(), "{selector}");
    }
}

#[test]
fn aliased_home_does_not_authorize_traversing_a_linked_skills_directory() {
    let h = Home::new("aliased-inner-link");
    let alias = h.path("alias");
    symlink(&h.0, &alias).unwrap();
    let run = |args: &[&str]| {
        let out = h.command(args).arg("--home").arg(&alias).env("PATH", h.path("bin")).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", text(&out));
        text(&out)
    };
    run(&["install", "claude", "--features", "scheduling", "--apply"]);
    let skills = h.path(".claude/skills");
    let outside = h.path("outside");
    fs::rename(&skills, &outside).unwrap();
    symlink(&outside, &skills).unwrap();
    let skill = outside.join("borg/SKILL.md");
    let original = fs::read(&skill).unwrap();
    for args in
        [&["install", "claude", "--features", "none", "--apply"][..], &["evolution", "--features", "messaging", "--apply"], &["uninstall", "claude", "--apply"]]
    {
        let said = run(args);
        assert!(said.contains(".claude/skills: left alone, a symlink (yours)"), "{said}");
        assert_eq!(fs::read(&skill).unwrap(), original);
        assert_eq!(fs::read_link(&skills).unwrap(), outside);
    }
    let status = run(&["status"]);
    assert!(status.lines().any(|line| line.contains("claude") && line.contains("is on a linked path")), "{status}");
}

#[test]
fn reconfiguration_is_skill_only_and_never_takes_over_a_foreign_edit_or_link() {
    let h = Home::new("guidance");
    let home = h.0.to_str().unwrap();
    for name in ["claude", "opencode"] {
        h.run(&["install", name, "--home", home, "--apply"], 0);
    }
    let settings = h.path(".claude/settings.json");
    let adapter = h.path(".config/opencode/plugins/borg.ts");
    let before = (fs::read(&settings).unwrap(), fs::read(&adapter).unwrap());
    let claude = h.path(SKILL);
    let oc = h.path(".config/opencode/skills/borg");
    let edited = oc.join("references/vectors.md");
    fs::write(&edited, "an engineer's text").unwrap();
    let out = h.run(&["evolution", "--features", "messaging", "--apply"], 0);
    assert!(out.contains("vectors.md") && out.contains("WARN"), "{out}");
    assert!(!claude.join("references/vectors.md").exists());
    assert_eq!(fs::read_to_string(&edited).unwrap(), "an engineer's text");
    assert_eq!(fs::read(claude.join("SKILL.md")).unwrap(), fs::read(oc.join("SKILL.md")).unwrap());
    assert!(h.run(&["status"], 0).contains("STALE"));
    let theirs = h.path("theirs");
    fs::rename(&claude, &theirs).unwrap();
    let skill = fs::read(theirs.join("SKILL.md")).unwrap();
    symlink(&theirs, &claude).unwrap();
    let out = h.run(&["evolution", "--features", "learning", "--apply"], 0);
    assert!(out.contains("symlink"), "{out}");
    assert_eq!(fs::read(claude.join("SKILL.md")).unwrap(), skill);
    assert_ne!(fs::read(oc.join("SKILL.md")).unwrap(), skill);
    assert_eq!(fs::read_to_string(&edited).unwrap(), "an engineer's text");
    assert_eq!((fs::read(settings).unwrap(), fs::read(adapter).unwrap()), before);
    assert!(!h.path(".codex").exists() && !h.path(".omp").exists());
}

#[test]
fn a_partial_failure_is_visible_and_an_identical_retry_repairs_it() {
    let h = Home::new("repair");
    h.run(&["install", "claude", "--home", h.0.to_str().unwrap(), "--features", "none", "--apply"], 0);
    let blocked = h.path(SKILL).join("references/vectors.md");
    fs::create_dir(&blocked).unwrap();
    let args = ["evolution", "--features", "learning", "--apply"];
    let failure = h.run(&args, 1);
    assert!(failure.contains("vectors.md"), "{failure}");
    assert_eq!(h.policy(), json!({"features":["learning"]}));
    fs::remove_dir(&blocked).unwrap();
    h.run(&args, 0);
    assert!(blocked.is_file());
    assert!(!h.run(&args, 0).contains("wrote "));
    assert!(!h.run(&["status"], 0).contains("STALE"));
}

fn dialog(h: &Home, extra: &[&str], answer: impl Fn(&str) -> &'static str) -> (i32, String) {
    let (mut master, mut slave) = (-1, -1);
    // SAFETY: both out-pointers are writable, the optional parameters are null.
    assert_eq!(unsafe { libc::openpty(&raw mut master, &raw mut slave, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) }, 0);
    // SAFETY: successful openpty returned two new fds; ownership is transferred once for each.
    let (mut input, terminal) = unsafe { (fs::File::from_raw_fd(master), fs::File::from_raw_fd(slave)) };
    let mut child = h
        .command(&["setup", "--no-vectors", "--harness", "claude", "--home"])
        .arg(&h.0)
        .args(extra)
        .stdin(terminal)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let mut output = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = output.read(&mut buf) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let (mut transcript, mut cursor) = (String::new(), 0);
    loop {
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(b) => transcript.push_str(&String::from_utf8_lossy(&b)),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(e) => panic!("{e}: {transcript}"),
        }
        while let Some(i) = transcript[cursor..].find("]: ") {
            let end = cursor + i + 3;
            writeln!(input, "{}", answer(&transcript[cursor..end])).unwrap();
            cursor = end;
        }
    }
    (child.wait().unwrap().code().unwrap(), transcript)
}

#[test]
fn setup_retries_and_decline_precedes_the_first_write() {
    let h = Home::new("decline");
    let wrong = std::cell::Cell::new(true);
    let (code, output) = dialog(&h, &[], |prompt| {
        if prompt.contains("Features (") {
            if wrong.replace(false) { "messages" } else { "none" }
        } else if prompt.contains("Do all of this?") {
            "n"
        } else {
            ""
        }
    });
    assert_eq!(code, 0, "{output}");
    assert!(output.contains("unknown feature") && output.contains("features: none") && output.contains("nothing written"), "{output}");
    h.empty();
    let out = h.run(&["setup", "--yes", "--features", "none", "--harness", "claude", "--home", h.0.to_str().unwrap()], 0);
    assert!(h.path(SKILL).join("SKILL.md").is_file());
    assert!(!h.path(".config/borg/collectives.json").exists() && !h.path(".local").exists());
    assert!(!out.contains("vector model") && !out.contains("Import corrections") && !out.contains("mesh init"), "{out}");
}

#[test]
fn every_selection_refreshes_a_real_install_and_reapplying_the_default_restores_the_original_bytes() {
    let h = Home::new("all-features");
    let home = h.0.to_str().unwrap();
    h.run(&["install", "claude", "--home", home, "--apply"], 0);
    let skill = h.path(SKILL).join("SKILL.md");
    let original = fs::read(&skill).unwrap();
    let hooks = fs::read(h.path(".claude/settings.json")).unwrap();
    for bits in [0, 1, 2, 3, 4, 5, 6, 7] {
        let names: Vec<_> =
            ["messaging", "learning", "scheduling"].into_iter().enumerate().filter_map(|(i, name)| (bits & (1 << i) != 0).then_some(name)).collect();
        let list = if names.is_empty() { "none".into() } else { names.join(",") };
        let args = ["evolution", "--features", &list, "--home", home, "--apply"];
        h.run(&args, 0);
        assert_eq!(h.policy()["features"], json!(names));
        let guide = fs::read_to_string(&skill).unwrap();
        for (mask, word) in [(1, "borg tell"), (2, "borg learn"), (4, "borg schedule run")] {
            assert_eq!(guide.contains(word), bits & mask != 0, "{list}: {word}");
        }
        assert!(!h.run(&args, 0).contains("wrote "));
        assert!(!h.run(&["status", "--home", home], 0).contains("STALE"));
        assert_eq!(fs::read(h.path(".claude/settings.json")).unwrap(), hooks);
    }
    assert_eq!(fs::read(skill).unwrap(), original);
}

#[test]
fn scheduling_can_be_selected_interactively_before_detection_without_selecting_a_collective() {
    let h = Home::new("schedule-setup");
    let (code, text) = dialog(&h, &[], |question| if question.contains("Features (") { "scheduling" } else { "" });
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("messaging,learning,scheduling"));
    assert_eq!(h.policy()["features"], json!(["scheduling"]));
    assert!(!h.path(".config/borg/collectives.json").exists() && !h.path(".local").exists());
    let guide = fs::read_to_string(h.path(SKILL).join("SKILL.md")).unwrap();
    assert!(guide.contains("borg schedule run --label build -- cargo build"));
    assert!(!guide.contains("borg tell") && !guide.contains("borg learn"));
}

/// What a user who only presses Enter gets, one who saved a selection before scheduling was on, and a broken file.
#[test]
fn scheduling_is_on_unless_a_selection_says_otherwise() {
    let guide = |h: &Home| fs::read_to_string(h.path(SKILL).join("SKILL.md")).unwrap();
    let new = Home::new("default-on");
    let (code, text) = dialog(&new, &[], |_| "");
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("Features (messaging,learning,scheduling or none) [messaging,learning,scheduling]: "), "{text}");
    assert!(!new.path(FILE).exists() && guide(&new).contains("borg schedule run"));

    let old = Home::new("saved-off");
    let saved = r#"{"features":["messaging","learning"],"max_cpu":3}"#;
    fs::create_dir_all(old.path(".config/borg")).unwrap();
    fs::write(old.path(FILE), saved).unwrap();
    let home = old.0.to_str().unwrap();
    old.run(&["setup", "--yes", "--no-vectors", "--harness", "claude", "--home", home], 0);
    old.run(&["install", "claude", "--apply", "--home", home], 0);
    assert!(old.run(&["evolution"], 0).contains("features: messaging,learning  "));
    assert_eq!(fs::read_to_string(old.path(FILE)).unwrap(), saved);
    assert!(!guide(&old).contains("borg schedule run"));
}

#[test]
fn setup_conflict_preserves_the_newer_selection_and_skips_every_dependent_write() {
    let h = Home::new("concurrent");
    let (code, output) = dialog(&h, &["--features", "messaging", "--private", h.0.to_str().unwrap()], |prompt| {
        if prompt.contains("Do all of this?") {
            assert!(!h.path(".config/borg/evolution.lock").exists());
            h.run(&["evolution", "--max-cpu", "4", "--apply"], 0);
            "y"
        } else {
            ""
        }
    });
    assert_eq!(code, 1, "{output}");
    assert_eq!(h.policy()["max_cpu"], 4);
    assert_eq!(h.policy()["features"], json!(["messaging", "learning", "scheduling"]));
    assert!(!h.path(".config/borg/collectives.json").exists());
    assert!(!h.path(".claude").exists());
}
