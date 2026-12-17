//! A harness started in another's shell, through the binary: Antigravity run from a Claude Code
//! session's shell inherits `CLAUDE_CODE_SESSION_ID` beside its own `ANTIGRAVITY_CONVERSATION_ID`, and
//! the outer session's hook may have run last. `borg tell` (msg.rs `caller`) and `borg listen`
//! (listen.rs `caller`) take the session whose harness process runs nearest (harness/mod.rs
//! `innermost` over procs.rs `ancestry`); when the inner harness shows under another name, the
//! session whose hook touched its presence last. Each harness process is a `/bin/sh` symlinked under
//! that command name. The walk sees the test's real ancestors too: run inside an Antigravity CLI
//! session, the real `agy` above the test is a harness process of its own, and the second test can
//! fail. No model call.
//!
//! Linux only: on macOS `/bin/sh` re-executes bash, so each process is named `bash` and the walk finds
//! no harness. The unit tests of `innermost` (harness/mod.rs) and `pick` (msg.rs) run everywhere.

#![cfg(target_os = "linux")]
// Not production code: tests, benches and examples may unwrap, expect and panic (docs/design/errors.md).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

const CLAUDE: &str = "c1";
const ANTIGRAVITY: &str = "0b1e7a52-0000-4000-8000-0000000000a1";

fn setup(name: &str) -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("borg-nested-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let work = root.join("work/app");
    std::fs::create_dir_all(&work).unwrap();
    let git = |a: &[&str]| assert!(Command::new("git").arg("-C").arg(&work).args(a).env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap().status.success());
    git(&["init", "-q"]);
    git(&["config", "user.email", "alice@x"]);
    let cfg = json!({"default": "off", "collectives": [{"name": "corp", "paths": [root.join("work")], "share": "local"}]});
    std::fs::write(root.join("collectives.json"), cfg.to_string()).unwrap();
    (root, work)
}

/// `exe args…` in `cwd`, with only `env` on top of a bare test environment (no outer session id).
fn command(exe: &Path, root: &Path, cwd: &Path, args: &[&str], env: &[(&str, &str)]) -> Command {
    let mut c = Command::new(exe);
    c.args(args)
        .env_clear()
        .env("BORG_ASYNC", "off")
        .env("BORG_UPDATE_CHECK", "off")
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .env("HOME", root.join("home"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("BORG_MATCH", "bm25")
        .env("BORG_HOME", root.join("base"))
        .env("BORG_CONFIG", root.join("collectives.json"))
        .env("BORG_LEARN", "off")
        .env("BORG_QUEEN", "off")
        .env("BORG_VECTORS", "off")
        .env("BORG_TEST_HARNESS", "1")
        .envs(env.iter().copied())
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    c
}

/// `c` run with `stdin`: (stdout, stderr, exit code).
fn run(mut c: Command, stdin: &str) -> (String, String, Option<i32>) {
    let mut child = c.spawn().unwrap();
    child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    (String::from_utf8_lossy(&out.stdout).into(), String::from_utf8_lossy(&out.stderr).into(), out.status.code())
}

/// The hook of `harness` for `event` with its recorded payload `step` of `session` (tests/fixtures):
/// the session's presence is touched now.
fn hook(root: &Path, work: &Path, harness: &str, event: &str, session: &str) {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(harness).join(format!("{event}.json"));
    let text = std::fs::read_to_string(p).unwrap();
    let text = text.replace("{{session}}", session).replace("{{cwd}}", &work.display().to_string()).replace("{{transcript}}", "");
    let (_, err, code) = run(command(Path::new(env!("CARGO_BIN_EXE_borg")), root, root, &["hook", harness, event], &[]), &text);
    assert_eq!(code, Some(0), "{harness} {event}: {err}");
}

/// `borg args…` run by the shells named `chain`, outermost first (each a `/bin/sh` under that command
/// name), with both sessions' variables set: (stdout, stderr, exit code).
fn nested(root: &Path, work: &Path, chain: &[&str], args: &[&str]) -> (String, String, Option<i32>) {
    let bin = root.join("proc");
    std::fs::create_dir_all(&bin).unwrap();
    for name in chain {
        let _ = std::os::unix::fs::symlink("/bin/sh", bin.join(name));
    }
    let quoted: Vec<String> = args.iter().map(|a| format!("'{a}'")).collect();
    let mut script = format!("'{}' {}; true", env!("CARGO_BIN_EXE_borg"), quoted.join(" "));
    for name in chain.iter().skip(1).rev() {
        // `; true`: no shell execs its last command away, so every name stays in the chain.
        script = format!("'{}' -c \"{}\"; true", bin.join(name).display(), script.replace('"', "\\\""));
    }
    let env = [("CLAUDE_CODE_SESSION_ID", CLAUDE), ("ANTIGRAVITY_CONVERSATION_ID", ANTIGRAVITY)];
    let mut sh = command(&bin.join(chain[0]), root, work, &["-c"], &env);
    sh.arg(script);
    run(sh, "")
}

/// The sending session of every `tell` in the collective's messages log.
fn senders(root: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(root.join("base/collectives/corp/messages.jsonl")).unwrap_or_default();
    text.lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|v| v["kind"] == "tell")
        .map(|v| v["by"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Antigravity's CLI (`agy`) runs inside Claude Code, whose hook touched last: the walk names the
/// inner Antigravity session, for the sender of a tell and for the session `borg listen` answers.
#[test]
fn antigravity_inside_claude_code_is_the_caller_though_claude_code_touched_last() {
    let (root, work) = setup("walk");
    hook(&root, &work, "antigravity", "prompt", ANTIGRAVITY);
    hook(&root, &work, "claude", "prompt", CLAUDE);
    let (_, err, code) = nested(&root, &work, &["claude", "agy"], &["tell", "engineer", "the build is green"]);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(senders(&root), vec![ANTIGRAVITY.to_string()], "the inner session sent it");
    let (out, err, code) = nested(&root, &work, &["claude", "agy"], &["listen"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(out.contains("Nothing can wake this session while it is idle"), "Antigravity's answer, not Claude Code's: {out}");
    let _ = std::fs::remove_dir_all(&root);
}

/// The inner harness shows under another name (an interpreter running it): only the outer harness is
/// an ancestor, which proves nothing, so the session whose hook touched last is the caller, here the
/// inner one, never the outer by default.
#[test]
fn with_an_unrecognised_inner_process_the_last_hook_touch_decides() {
    let (root, work) = setup("unseen");
    hook(&root, &work, "claude", "prompt", CLAUDE);
    hook(&root, &work, "antigravity", "prompt", ANTIGRAVITY);
    let (_, err, code) = nested(&root, &work, &["claude", "python3.12"], &["tell", "engineer", "the build is green"]);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(senders(&root), vec![ANTIGRAVITY.to_string()], "the last hook touch, Antigravity's");
    let (out, err, code) = nested(&root, &work, &["claude", "python3.12"], &["listen"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(out.contains("Nothing can wake this session while it is idle"), "Antigravity's answer, not Claude Code's: {out}");
    let _ = std::fs::remove_dir_all(&root);
}
