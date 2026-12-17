//! The idle-session judge: a session of a harness with no session end (Antigravity) that went quiet
//! with a delivery still open gets the session-end judge in its own store, from any `borg learn` and
//! from `borg assimilate --apply`, once and never settled unjudged (learn.rs `idle_stores`, `judge_in`).
//! Antigravity's recorded hook payloads (tests/fixtures/antigravity/) against the fake model of
//! tests/common: no test makes a real model call.

// Not production code: tests, benches and examples may unwrap, expect and panic (docs/design/errors.md).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable)]

mod common;

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

/// The conversation left idle: its recorded transcript (tests/fixtures/antigravity/brain/).
const SESSION: &str = "7f3d2c1a-8b4e-4a6f-9c2d-1e5b0a7c3f68";

/// Stats and outcomes are recorded while learning is on; the model is the fake `claude`, no early
/// delivery, so the stop's check is what delivers.
const ENV: &[(&str, &str)] = &[("BORG_LEARN", "on"), ("BORG_PREDICT_MODEL", "claude:sonnet"), ("BORG_EARLY", "off"), ("BORG_PREFILTER", "off")];

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/antigravity").join(name)
}

fn work(root: &Path) -> PathBuf {
    root.join("harbor_orion")
}

/// The recorded payload `step` of conversation `session`, whose transcript is `transcript`, its `{{…}}`
/// filled in for a drone in `root`'s Orion repo.
fn payload(root: &Path, step: &str, session: &str, transcript: &Path) -> Value {
    let text = std::fs::read_to_string(fixture(&format!("{step}.json"))).unwrap();
    let text =
        text.replace("{{session}}", session).replace("{{cwd}}", &work(root).display().to_string()).replace("{{transcript}}", &transcript.display().to_string());
    serde_json::from_str(&text).unwrap()
}

/// `borg hook antigravity <event>` with `input` on stdin: its answer, the exit asserted 0.
fn hook(root: &Path, event: &str, input: &Value) -> String {
    let mut child = common::command(root, &["hook", "antigravity", event], ENV).spawn().unwrap();
    child.stdin.take().unwrap().write_all(input.to_string().as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{event}: a hook always exits 0");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// `c` run in the repo: its exit code.
fn run(mut c: Command, root: &Path) -> Option<i32> {
    c.current_dir(work(root)).output().unwrap().status.code()
}

/// The records of the corp store's `file`, each line as JSON.
fn records(root: &Path, file: &str) -> Vec<Value> {
    let text = std::fs::read_to_string(root.join("store/collectives/corp").join(file)).unwrap_or_default();
    text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// Antigravity conversation [`SESSION`] of the named collective: one turn whose stop's check delivers
/// the Orion lesson, and no end event ever comes (Antigravity has none). Then two days quiet (its
/// records and its state file), and the fake model's next answer is the session-end judge's verdict. The
/// model calls so far.
fn idle_antigravity_session(root: &Path) -> usize {
    let t = root.join("transcript_full.jsonl");
    std::fs::copy(fixture(&format!("brain/{SESSION}/.system_generated/logs/transcript_full.jsonl")), &t).unwrap();
    hook(root, "prompt", &payload(root, "prompt", SESSION, &t));
    hook(root, "post_tool", &payload(root, "edit", SESSION, &t));
    let stop: Value = serde_json::from_str(hook(root, "stop", &payload(root, "stop", SESSION, &t)).trim()).unwrap();
    assert!(stop["reason"].as_str().is_some_and(|r| r.contains("drain the budget place")), "the stop delivers the lesson: {stop}");
    let corp = root.join("store/collectives/corp");
    for f in ["outcomes.jsonl", "episodes.jsonl"] {
        let aged: String = records(root, f)
            .into_iter()
            .map(|mut v| {
                if let Some(ms) = v["ms"].as_i64() {
                    v["ms"] = json!(ms - 2 * 86_400_000);
                }
                format!("{v}\n")
            })
            .collect();
        if !aged.is_empty() {
            std::fs::write(corp.join(f), aged).unwrap();
        }
    }
    let then = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 86_400);
    std::fs::File::options().append(true).open(corp.join(format!("state/{SESSION}.ctx"))).unwrap().set_modified(then).unwrap();
    let verdict = json!({"structured_output": {"resolved": [{"id": "Mdrain", "verdict": "changed", "reason": "the consumer drains it"}]}});
    std::fs::write(root.join("answer.json"), verdict.to_string()).unwrap();
    common::prompts(root).len()
}

/// The idle session was judged once, at its end, in its own store, among the model's prompts since
/// `calls`; nothing went to the root store.
fn judged_once_in_its_store(root: &Path, calls: usize) {
    let judges: Vec<String> = common::prompts(root).split_off(calls).into_iter().filter(|p| p.contains("## The session's work")).collect();
    assert_eq!(judges.len(), 1, "one session-end judge call");
    assert!(judges[0].contains("[Mdrain] lesson"), "{}", judges[0]);
    let judged = records(root, "outcomes.jsonl").into_iter().find(|o| o["kind"] == "asked_then_changed" && o["lessons"] == json!(["Mdrain"]));
    assert_eq!(judged.map(|o| o["at"].clone()), Some(json!("end")), "judged at its end, in its store: {:?}", records(root, "outcomes.jsonl"));
    assert!(!root.join("store/outcomes.jsonl").exists(), "nothing written to the root store");
}

/// Once idle, a `borg learn` run by hand from the root store gives the session's open deliveries the
/// session-end judge in their own store, with that store's lessons and state, before it settles them,
/// never settles them unjudged; and only once.
#[test]
fn an_idle_antigravity_session_is_judged_in_its_own_store_by_any_learn() {
    let root = common::setup("idle-judge-learn");
    let calls = idle_antigravity_session(&root);
    assert_eq!(run(common::command(&root, &["learn"], ENV), &root), Some(0));
    judged_once_in_its_store(&root, calls);
    // Once: a second learn judges nothing again.
    run(common::command(&root, &["learn"], ENV), &root);
    judged_once_in_its_store(&root, calls);
    let _ = std::fs::remove_dir_all(root);
}

/// The same idle session, settled by `borg assimilate --apply` (as `borg setup`'s import runs it) when it
/// learns the collective an imported Antigravity conversation routes to: judged in its store first, as
/// any settle of it is, never settled unjudged.
#[test]
fn an_idle_antigravity_session_is_judged_when_assimilate_settles_it() {
    let root = common::setup("idle-judge-assimilate");
    let calls = idle_antigravity_session(&root);
    // Another conversation of the collective, with the engineer's answer and prompts, for the import to
    // learn: Antigravity names its workspace in `cache/last_conversations.json`.
    let imported = "0e1f2a3b-4c5d-4e6f-8a9b-0c1d2e3f4a5b";
    let app = root.join("home/.gemini/antigravity-cli");
    let rel = format!("brain/{imported}/.system_generated/logs/transcript_full.jsonl");
    std::fs::create_dir_all(app.join(&rel).parent().unwrap()).unwrap();
    std::fs::copy(fixture(&rel), app.join(&rel)).unwrap();
    std::fs::create_dir_all(app.join("cache")).unwrap();
    std::fs::write(app.join("cache/last_conversations.json"), json!({ work(&root).display().to_string(): imported }).to_string()).unwrap();
    let brain = app.join("brain").display().to_string();
    assert_eq!(run(common::command(&root, &["assimilate", "--apply", "--antigravity", &brain], ENV), &root), Some(0));
    let learned = ["episodes.jsonl", "candidates.jsonl"].iter().flat_map(|f| records(&root, f)).any(|e| e["session"] == imported);
    assert!(learned, "the import learned corp");
    judged_once_in_its_store(&root, calls);
    let _ = std::fs::remove_dir_all(root);
}
