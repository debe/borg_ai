//! What `borg setup` writes, through the binary, when the engineer's files are not as simple as a fresh
//! HOME (install/writes.rs): a file edited while `borg setup` waits for its confirmation keeps the edit
//! (Claude's settings, Antigravity's hooks.json, the collectives config), its backup holds the bytes
//! that were on disk, and the write planned again on that edit says so; a skill directory that became
//! a symlink meanwhile is left alone with the planner's reason.
//!
//! No model call.

// Not production code: tests, benches and examples may unwrap, expect and panic (docs/design/errors.md).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable)]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("borg-install-files-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("home")).unwrap();
    std::fs::create_dir_all(d.join("src")).unwrap();
    d
}

/// `borg args…` with a clean environment: nothing of the caller's config leaks in, and no harness CLI
/// on PATH (doctor would ask each for its version).
fn command(root: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_borg"));
    c.args(args)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", root.join("home"))
        .env("BORG_BIN", env!("CARGO_BIN_EXE_borg"))
        .env("BORG_UPDATE_CHECK", "off")
        .env("BORG_PREDICT_MODEL", "off")
        .env("NO_COLOR", "1")
        .current_dir(root);
    c
}

/// A pseudo-terminal: (master, slave). `borg setup` asks only on a terminal. `openpty` is declared by
/// libc for Linux and macOS alike (CI runs both); `ptsname_r` is not on macOS.
fn pty() -> (std::fs::File, std::fs::File) {
    use std::os::fd::FromRawFd;
    let (mut m, mut s): (libc::c_int, libc::c_int) = (-1, -1);
    // SAFETY: openpty writes two descriptors into the two c_ints it is given; the name, termios and
    // winsize pointers may be null (no name is written, default terminal settings).
    let ok = unsafe { libc::openpty(&raw mut m, &raw mut s, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
    assert!(ok == 0 && m >= 0 && s >= 0, "openpty");
    // SAFETY: m and s are fresh descriptors openpty opened for this process alone; each is owned by
    // exactly one File from here on.
    unsafe { (std::fs::File::from_raw_fd(m), std::fs::File::from_raw_fd(s)) }
}

/// `borg setup` on a terminal: every question answered with its default, and at "Do all of this?"
/// `meanwhile` runs (the engineer edits while setup waits) before the yes. Setup's whole output.
fn setup_editing_meanwhile(root: &Path, args: &[&str], meanwhile: impl FnOnce()) -> String {
    let (mut master, slave) = pty();
    let mut child = command(root, args).stdin(Stdio::from(slave)).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().unwrap();
    let mut out = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut b = [0u8; 4096];
        while let Ok(n) = out.read(&mut b) {
            if n == 0 || tx.send(b[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let (mut seen, mut asked, mut meanwhile) = (String::new(), 0, Some(meanwhile));
    let start = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(b) => seen.push_str(&String::from_utf8_lossy(&b)),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => assert!(start.elapsed() < Duration::from_secs(120), "setup hangs: {seen}"),
        }
        while let Some(at) = seen[asked..].find("]: ").map(|i| asked + i + 3) {
            let question = &seen[asked..at];
            let answer = match meanwhile.take_if(|_| question.contains("Do all of this?")) {
                Some(edit) => {
                    edit();
                    "y\n"
                }
                None => "\n",
            };
            master.write_all(answer.as_bytes()).unwrap();
            asked = at;
        }
    }
    assert!(child.wait().unwrap().success(), "{seen}");
    assert!(meanwhile.is_none(), "setup never asked for the confirmation: {seen}");
    seen
}

/// The backups borg wrote beside `file`, their text.
fn backups(file: &Path) -> Vec<String> {
    let name = file.file_name().unwrap().to_string_lossy().into_owned();
    let mut out: Vec<String> = std::fs::read_dir(file.parent().unwrap())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(&format!("{name}.borg-backup-")))
        .map(|e| std::fs::read_to_string(e.path()).unwrap())
        .collect();
    out.sort();
    out
}

/// Setup plans, shows the plan and waits; the engineer edits two of the files it will write; setup
/// writes. Every edit stays, borg's wiring goes in beside it, and each backup is what was on disk.
#[test]
fn files_edited_while_setup_waits_keep_the_edit_and_their_backup_is_the_bytes_on_disk() {
    let root = tmp("setup");
    let home = root.join("home");
    let (settings, hooks) = (home.join(".claude/settings.json"), home.join(".gemini/config/hooks.json"));
    for f in [&settings, &hooks] {
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    }
    std::fs::write(&settings, "{\"model\": \"opus\"}\n").unwrap();
    std::fs::write(&hooks, "{\"mine\": {\"Stop\": [{\"type\": \"command\", \"command\": \"notify\"}]}}\n").unwrap();
    let (s2, h2) = (
        "{\"model\": \"sonnet\", \"edited\": true}\n",
        "{\"mine\": {\"Stop\": [{\"type\": \"command\", \"command\": \"notify\"}]}, \"theirs\": {\"Stop\": []}}\n",
    );
    let h = home.display().to_string();
    let private = root.join("src").display().to_string();
    let args = ["setup", "--home", &h, "--no-vectors", "--harness", "claude,antigravity", "--private", &private];
    let out = setup_editing_meanwhile(&root, &args, || {
        std::fs::write(&settings, s2).unwrap();
        std::fs::write(&hooks, h2).unwrap();
    });
    let claude: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    assert_eq!((&claude["model"], &claude["edited"]), (&"sonnet".into(), &true.into()), "{claude}");
    assert!(claude["hooks"]["Stop"].to_string().contains("hook claude stop"), "{claude}");
    let gemini: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&hooks).unwrap()).unwrap();
    assert!(gemini.get("theirs").is_some() && gemini.get("mine").is_some() && gemini.get("borg").is_some(), "{gemini}");
    assert_eq!(backups(&settings), vec![s2.to_string()], "{out}");
    let replanned = |f: &Path| format!("{} changed since the plan: planned again on its new text and wrote it (backup", f.display());
    for f in [&settings, &hooks] {
        assert!(out.contains(&replanned(f)), "a write that differs from the plan shown says so: {}: {out}", f.display());
    }
    assert_eq!(backups(&hooks), vec![h2.to_string()]);
    let _ = std::fs::remove_dir_all(&root);
}

/// While setup waits for its confirmation, the engineer links Claude Code's borg skill directory into
/// a checkout of their own (`ln -s`) and adds a collective of theirs to the collectives config. Setup
/// writes no skill file through the link and says why with the planner's own words, never "needs
/// nothing now"; the config keeps their collective beside setup's, and its line says it was planned
/// again.
#[test]
fn a_file_linked_or_edited_while_setup_waits_is_planned_again_and_reported_so() {
    let root = tmp("setup-linked");
    let home = root.join("home");
    let (skill, theirs) = (home.join(".claude/skills/borg"), root.join("dot/borg-skill"));
    let config = home.join(".config/borg/collectives.json");
    let mine = format!(
        "{{\"default\": \"off\", \"collectives\": [{{\"name\": \"mine\", \"paths\": [\"{}\"], \"share\": \"local\"}}]}}\n",
        root.join("other").display()
    );
    let (h, private) = (home.display().to_string(), root.join("src").display().to_string());
    let args = ["setup", "--home", &h, "--no-vectors", "--harness", "claude", "--private", &private];
    let out = setup_editing_meanwhile(&root, &args, || {
        std::fs::create_dir_all(&theirs).unwrap();
        std::fs::create_dir_all(skill.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&theirs, &skill).unwrap();
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        std::fs::write(&config, &mine).unwrap();
    });
    assert_eq!(std::fs::read_dir(&theirs).unwrap().count(), 0, "nothing written through the link: {out}");
    let why = format!("{} changed since the plan; planned again: {}: left alone, a symlink (yours)", skill.join("SKILL.md").display(), skill.display());
    assert!(out.contains(&why) && !out.contains("needs nothing now"), "the planner's reason, not 'needs nothing': {out}");
    let cfg = std::fs::read_to_string(&config).unwrap();
    assert!(cfg.contains("\"mine\"") && cfg.contains("\"private\""), "the edit stays, setup's collective added: {cfg}");
    assert!(out.contains(&format!("{} changed since the plan: planned again on its new text and wrote it", config.display())), "{out}");
    assert_eq!(backups(&config), vec![mine]);
    let _ = std::fs::remove_dir_all(&root);
}
