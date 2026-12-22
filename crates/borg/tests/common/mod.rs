//! Shared by the CLI tests that drive the hooks against a fake model: a store, a collectives config and
//! a fake `claude` on PATH that saves each prompt and predicts `Mdrain` at grade 3 (or answers with
//! `answer.json` when a test writes one). No test makes a real model call.
#![allow(dead_code)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

/// The fakes' answer to `claude --version` (what `borg install` and `borg doctor` ask): a Claude Code
/// that has every hook borg installs, and no prompt saved for it.
const VERSION: &str = "[ \"$1\" = --version ] && { echo '2.1.350 (Claude Code)'; exit 0; }\n";

/// A Orion repo (`harbor_orion`, system orion), a store with: a Orion-scoped lesson, an Beacon-scoped
/// one (another system), one scoped to a name the work never mentions, an old lesson superseded by a
/// newer one, and six generic ones.
pub fn setup(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("borg-whole-store-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let store = root.join("store/collectives/corp");
    std::fs::create_dir_all(&store).unwrap();
    for d in ["harbor_orion", "home", "bin", "prompts"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    let mut lessons = vec![
        json!({"id": "Mdrain", "origin_ms": 1, "scope": ["Orion"], "question": "Does the Orion net drain the budget place with an explicit consumer instead of a reset arc?", "consequence": "a reset arc drops the budget token"}),
        json!({"id": "Pbeacon", "origin_ms": 2, "scope": ["Beacon"], "question": "Is the Beacon replay judged by exactly the named model?", "consequence": "the judge drifts"}),
        json!({"id": "Zother", "origin_ms": 3, "scope": ["Zephyrpipe"], "question": "Does the Zephyrpipe export keep its schema version?", "consequence": "consumers break"}),
        json!({"id": "Old", "origin_ms": 4, "question": "Do retries use a fixed delay?", "consequence": "thundering herd"}),
        json!({"id": "New", "origin_ms": 5, "source": "queen", "supersedes": ["Old"], "question": "Do retries use jittered backoff, never a fixed delay?", "consequence": "thundering herd"}),
    ];
    for (i, w) in ["websocket", "tomatoes", "invoices", "telescope", "glaciers", "harpsichord"].iter().enumerate() {
        lessons.push(json!({"id": format!("G{i}"), "origin_ms": 10 + i, "question": format!("Did I check the {w} handling for the {w} edge case and the {w} limits?"), "consequence": format!("{w} breaks")}));
    }
    std::fs::write(store.join("lessons.jsonl"), lessons.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
    std::fs::write(
        root.join("collectives.json"),
        json!({"default": "off", "collectives": [{"name": "corp", "paths": [root.join("harbor_orion")], "share": "local"}]}).to_string(),
    )
    .unwrap();
    let fake = root.join("bin/claude");
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\n{VERSION}p=$(cat)\nn=$(( $(ls {d} | wc -l) ))\nprintf '%s' \"$p\" > {d}/$n.txt\nif [ -f {a} ]; then cat {a}; else echo '{{\"structured_output\":{{\"moves\":[],\"applies\":[{{\"id\":\"Mdrain\",\"why\":\"w\",\"grade\":3}}]}},\"total_cost_usd\":0.05}}'; fi\n",
            d = root.join("prompts").display(),
            a = root.join("answer.json").display()
        ),
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    root
}

/// An archived ranking that puts `setup`'s oldest generic lesson first when it matches the work.
pub fn g0_first() -> borg::rank::RankModel {
    let mut m = borg::rank::RankModel { lessons: [("G0".into(), 20.0)].into(), ..borg::rank::RankModel::prior() };
    m.hash = m.content_hash();
    m
}

/// Replaces `setup`'s fake `claude` with one that blocks: it reads and saves its prompt as the plain
/// fake does (from stdin), writes `started`, and answers only once `release` exists in `root` (or `root`
/// is gone), with `answer.json` when there is one. A detached check's model call stays open until the
/// test lets it go (`release`).
pub fn blocking_fake(root: &Path) {
    let fake = root.join("bin/claude");
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\n{VERSION}p=$(cat)\nn=$(( $(ls {d} | wc -l) ))\nprintf '%s' \"$p\" > {d}/$n.txt\ntouch {r}/started\nwhile [ ! -f {r}/release ] && [ -d {r} ]; do sleep 0.05; done\nif [ -f {a} ]; then cat {a}; else echo '{{\"structured_output\":{{\"moves\":[],\"applies\":[{{\"id\":\"Mdrain\",\"why\":\"w\",\"grade\":3}}]}},\"total_cost_usd\":0.05}}'; fi\n",
            d = root.join("prompts").display(),
            r = root.display(),
            a = root.join("answer.json").display()
        ),
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Lets a `blocking_fake` answer.
pub fn release(root: &Path) {
    std::fs::write(root.join("release"), "").unwrap();
}

pub fn borg(root: &Path, event: &str, input: &Value, env: &[(&str, &str)]) -> String {
    borg_as(root, "claude", event, input, env)
}

/// `borg` as the hook of `harness` (claude, omp, opencode). Off Claude Code, pass
/// `BORG_PREDICT_MODEL=claude:…`: the model call would otherwise go through that harness's real CLI.
/// A hook always exits 0 (it fails open), so any other exit, a panic's included, fails the test here:
/// an empty output always means the hook ran and had nothing to say.
pub fn borg_as(root: &Path, harness: &str, event: &str, input: &Value, env: &[(&str, &str)]) -> String {
    let mut c = command(root, &["hook", harness, event], env);
    let mut child = c.spawn().unwrap();
    child.stdin.take().unwrap().write_all(input.to_string().as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(out.status.success(), "hook {harness} {event} exited {:?}: {stdout}", out.status);
    stdout
}

/// `borg args…` in the test environment the hooks run in (`borg_as`), with `env` on top: stdin and
/// stdout piped, stderr null.
pub fn command(root: &Path, args: &[&str], env: &[(&str, &str)]) -> Command {
    let path = format!("{}:{}", root.join("bin").display(), std::env::var("PATH").unwrap_or_default());
    let mut c = Command::new(env!("CARGO_BIN_EXE_borg"));
    c.args(args)
        .env_clear()
        .env("BORG_UPDATE_CHECK", "off")
        .env("PATH", path)
        .env("HOME", root.join("home"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("BORG_HOME", root.join("store"))
        .env("BORG_CONFIG", root.join("collectives.json"))
        .env("BORG_QUEEN", "off")
        .env("BORG_LEARN", "off")
        .env("BORG_VECTORS", "off")
        // The fake `claude` alone answers: an answer it fails would otherwise fall through to the next
        // model CLI on PATH (runner.rs `pick`), a real call. Off Claude Code a test passes its own.
        .env("BORG_PREDICT_MODEL", "claude:")
        // These tests pin delivery, the fixed rule's (select.rs `Policy::Fixed`, not the default), so a
        // BORG_SELECT of the shell running them changes nothing; select_cli.rs and attention_cli.rs pass
        // their own.
        .env("BORG_SELECT", "fixed")
        .env("BORG_STOP_ATTENTION", "off")
        // The stop's own check and its block (check_async.rs `on`): these tests pin what a stop asks;
        // async_cli.rs passes `BORG_ASYNC=on` for the detached check.
        .env("BORG_ASYNC", "off")
        .envs(env.iter().copied())
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    c
}

/// One turn: a prompt, the given tool calls, then the Stop with `last`. Returns the Stop's output.
pub fn turn(root: &Path, session: &str, prompt: &str, tools: &[(&str, Value)], last: &str, env: &[(&str, &str)]) -> String {
    turn_as(root, "claude", session, prompt, tools, last, env)
}

/// `turn` through the hooks of `harness` (see `borg_as`).
pub fn turn_as(root: &Path, harness: &str, session: &str, prompt: &str, tools: &[(&str, Value)], last: &str, env: &[(&str, &str)]) -> String {
    let cwd = root.join("harbor_orion");
    borg_as(root, harness, "prompt", &json!({"session_id": session, "cwd": cwd, "prompt": prompt}), env);
    for (tool, input) in tools {
        borg_as(root, harness, "post_tool", &json!({"session_id": session, "cwd": cwd, "tool_name": tool, "tool_input": input}), env);
    }
    borg_as(root, harness, "stop", &json!({"session_id": session, "cwd": cwd, "last_assistant_message": last, "stop_hook_active": false}), env)
}

/// The prompts the fake model received, in order.
pub fn prompts(root: &Path) -> Vec<String> {
    let dir = root.join("prompts");
    let n = std::fs::read_dir(&dir).unwrap().count();
    (0..n).map(|i| std::fs::read_to_string(dir.join(format!("{i}.txt"))).unwrap()).collect()
}

pub fn state(root: &Path, session: &str, ext: &str) -> String {
    std::fs::read_to_string(root.join(format!("store/collectives/corp/state/{session}.{ext}"))).unwrap_or_default()
}

/// The fake model's next answers: `applies` as (id, grade) pairs.
pub fn answer(root: &Path, applies: &[(&str, u8)]) {
    let a: Vec<Value> = applies.iter().map(|(id, g)| json!({"id": id, "why": "w", "grade": g})).collect();
    let out = json!({"structured_output": {"moves": [], "applies": a}, "total_cost_usd": 0.05});
    std::fs::write(root.join("answer.json"), out.to_string()).unwrap();
}

/// The text a hook's output `out` continues the turn with, in any shape the harness writes
/// (`borg::harness::continues`: a block, Claude Code's Stop `additionalContext`); None when it lets the
/// turn end or is no JSON. Every test that asks "was this stop the turn's round" asks this, never a
/// shape of its own.
pub fn round(out: &str) -> Option<String> {
    let v: Value = serde_json::from_str(out.trim()).ok()?;
    borg::harness::continues(&v).map(str::to_string)
}

/// Whether the hook's output `out` lets the turn end, as an answer: nothing at all (the hook ran and had
/// nothing to say; `borg_as` fails a hook that did not exit 0), or JSON that continues no round. Text
/// that is no JSON is no answer, so it is false. Every "no round" check asks this, not
/// `round(..).is_none()`, which a garbled answer would pass.
pub fn no_round(out: &str) -> bool {
    let out = out.trim();
    out.is_empty() || serde_json::from_str::<Value>(out).is_ok_and(|v| borg::harness::continues(&v).is_none())
}

pub fn context(out: &str) -> String {
    serde_json::from_str::<Value>(out).ok().and_then(|v| v["hookSpecificOutput"]["additionalContext"].as_str().map(String::from)).unwrap_or_default()
}
