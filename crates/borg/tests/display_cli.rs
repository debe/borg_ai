//! `borg hook claude display` (harness/display.rs) through the binary: a message's batches fold on the
//! screen into one summary, nothing of borg's store is touched on the way, and anything unreadable shows
//! as it is. Then `borg install` and `borg doctor` against a `claude` of each side of the hook's minimum.

// Not production code: tests, benches and examples may unwrap, expect and panic (docs/design/errors.md).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable)]

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

fn root(name: &str) -> PathBuf {
    let r = std::env::temp_dir().join(format!("borg-display-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&r);
    std::fs::create_dir_all(r.join("home")).unwrap();
    std::fs::create_dir_all(r.join("bin")).unwrap();
    r
}

/// borg with a clean environment: HOME under `root`, PATH only `root/bin`, `stdin` on its stdin.
fn borg(root: &Path, args: &[&str], stdin: &str) -> (String, i32) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_borg"))
        .args(args)
        .env_clear()
        .env("PATH", root.join("bin"))
        .env("HOME", root.join("home"))
        .env("BORG_UPDATE_CHECK", "off")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    let out = c.wait_with_output().unwrap();
    (String::from_utf8_lossy(&out.stdout).into_owned(), out.status.code().unwrap_or(-1))
}

/// A `claude` on PATH that names `version`.
fn claude_at(root: &Path, version: &str) {
    let f = root.join("bin/claude");
    std::fs::write(&f, format!("#!/bin/sh\necho '{version} (Claude Code)'\n")).unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn batch(id: &str, delta: &str, last: bool, cwd: &Path) -> String {
    json!({"session_id": "s1", "hook_event_name": "MessageDisplay", "message_id": id, "index": 0, "final": last, "delta": delta, "cwd": cwd}).to_string()
}

/// `borg hook <harness> display` on `stdin`: its answer. The hook fails open with exit 0, so any other exit
/// fails the test here: an empty answer means it ran and left the batch as it is.
fn display(root: &Path, harness: &str, stdin: &str) -> String {
    let (answer, code) = borg(root, &["hook", harness, "display"], stdin);
    assert_eq!(code, 0, "hook {harness} display: {stdin:?}");
    answer
}

/// The screen of one message: each batch as the hook answers it, else as it came.
fn screen(root: &Path, id: &str, batches: &[&str]) -> String {
    let mut out = String::new();
    for (i, d) in batches.iter().enumerate() {
        let answer = display(root, "claude", &batch(id, d, i + 1 == batches.len(), &root.join("home")));
        match answer.trim() {
            "" => out.push_str(d),
            a => out.push_str(serde_json::from_str::<Value>(a).unwrap()["hookSpecificOutput"]["displayContent"].as_str().unwrap()),
        }
    }
    out
}

#[test]
fn a_messages_declarations_fold_into_one_line_and_borgs_store_is_never_touched() {
    let r = root("fold");
    let batches = ["Checked both questions.\n", "\nThe flag flips once.\n", "\nL0a1b2c3d-17: skip\n", "q9f8e7d6c: applies\nI0a1b2c3d4e5f: skip\n", ""];
    assert_eq!(screen(&r, "m1", &batches), "Checked both questions.\n\nThe flag flips once.\n\nborg · 3 answered (1 applies)");
    // The count lived in the routed collective's state (no config: the default collective's store), and
    // went with the final batch; no presence, stats or lessons were written.
    let store = r.join("home/.local/share/borg");
    let files: Vec<PathBuf> = walk(&store);
    assert_eq!(files, Vec::<PathBuf>::new(), "{files:?}");
    assert!(store.join("state/display").is_dir(), "the count's directory");
    // Prose: no answer at all.
    assert_eq!(display(&r, "claude", &batch("m2", "Done.\n", false, &r)), "");
}

#[test]
fn anything_unreadable_and_any_harness_without_the_hook_show_the_batch_as_it_is() {
    let r = root("open");
    let decl = batch("m1", "L0a1b2c3d-17: skip\n", true, &r.join("home"));
    for stdin in ["", "not json", "{}", r#"{"delta": "L0a1b2c3d-17: skip\n", "final": true}"#] {
        assert_eq!(display(&r, "claude", stdin), "", "{stdin:?}");
    }
    for h in ["codex", "omp", "opencode", "nope"] {
        assert_eq!(display(&r, h, &decl), "", "{h}");
    }
    // An off repo leaves no trace.
    let cfg = r.join("home/.config/borg/collectives.json");
    std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
    std::fs::write(&cfg, json!({"default": "off", "collectives": []}).to_string()).unwrap();
    assert_eq!(display(&r, "claude", &decl), "", "off");
    assert!(!r.join("home/.local/share/borg").exists());
}

/// `borg install` writes the display hook for a Claude Code that has it, leaves it out of an older one
/// (whose settings warning would greet every start), and doctor names an entry its CLI cannot run.
#[test]
fn install_and_doctor_follow_the_claude_code_on_path() {
    let r = root("install");
    let home = r.join("home");
    let settings = home.join(".claude/settings.json");
    let bin = r.join("bin/borg");
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_borg"), &bin).unwrap();
    let install = |r: &Path| borg(r, &["install", "claude", "--apply", "--home", home.to_str().unwrap()], "");
    claude_at(&r, "2.1.350");
    assert_eq!(install(&r).1, 0);
    let wired: Value = serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    let cmd = wired["hooks"]["MessageDisplay"][0]["hooks"][0]["command"].as_str().unwrap();
    assert!(cmd.ends_with(" hook claude display"), "{cmd}");
    claude_at(&r, "2.1.150");
    let (doctor, _) = borg(&r, &["doctor", "--home", home.to_str().unwrap()], "");
    assert!(doctor.contains("WARN claude: hook display needs claude 2.1.152 or later, this one is 2.1.150"), "{doctor}");
    assert_eq!(install(&r).1, 0);
    assert!(!std::fs::read_to_string(&settings).unwrap().contains("MessageDisplay"), "taken out on the older one");
    let (doctor, _) = borg(&r, &["doctor", "--home", home.to_str().unwrap()], "");
    assert!(!doctor.contains("hook display") && !doctor.contains("missing for display"), "{doctor}");
    claude_at(&r, "2.1.152");
    let (doctor, _) = borg(&r, &["doctor", "--home", home.to_str().unwrap()], "");
    assert!(doctor.contains("WARN claude: hooks missing for display, which claude 2.1.152 has"), "{doctor}");
}

fn walk(d: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() { out.extend(walk(&p)) } else { out.push(p) }
    }
    out.sort();
    out
}
