//! Antigravity's recorded hook payloads (tests/fixtures/antigravity/, agy 1.5.31) through `borg hook
//! antigravity <event>`, the way its `hooks.json` runs them: the answers are Antigravity's own (always
//! one JSON object, exit 0), a turn's later model calls are no event, and the stop checks the drone's
//! last text from the transcript and continues once (never a cancelled turn). A message waiting is
//! shown only by the turn's first model call, whose answer carries it; each reply the engineer types is
//! one record (the transcript replay owns it); a command's exit status is its test outcome. The model
//! is the fake `claude` of tests/common: 0 tokens. `conformance_cli.rs` runs the Claude-shaped
//! harnesses' scenario; this is Antigravity's.

// Not production code: tests, benches and examples may unwrap, expect and panic (docs/design/errors.md).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable)]

mod common;

use std::io::Write as _;
use std::path::{Path, PathBuf};

use common::{command, setup, state};
use serde_json::{Value, json};

const SESSION: &str = "7f3d2c1a-8b4e-4a6f-9c2d-1e5b0a7c3f68";

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/antigravity").join(name)
}

/// The recorded payload `step`, its `{{…}}` filled in for a drone in `root`'s Orion repo.
fn payload(root: &Path, step: &str) -> Value {
    payload_of(root, step, SESSION, &root.join("transcript_full.jsonl"))
}

/// The recorded payload `step` of conversation `session`, whose transcript is `transcript`.
fn payload_of(root: &Path, step: &str, session: &str, transcript: &Path) -> Value {
    let text = std::fs::read_to_string(fixture(&format!("{step}.json"))).unwrap();
    let text = text
        .replace("{{session}}", session)
        .replace("{{cwd}}", &root.join("harbor_orion").display().to_string())
        .replace("{{transcript}}", &transcript.display().to_string());
    serde_json::from_str(&text).unwrap()
}

/// Recorded conversation `session`'s transcript where agy keeps it under `root`'s `$HOME`.
fn brain(root: &Path, session: &str) -> PathBuf {
    let rel = format!("brain/{session}/.system_generated/logs/transcript_full.jsonl");
    let t = root.join("home/.gemini/antigravity-cli").join(&rel);
    std::fs::create_dir_all(t.parent().unwrap()).unwrap();
    std::fs::copy(fixture(&rel), &t).unwrap();
    t
}

/// The lines of the store's episodes and correction candidates that hold `said`.
fn records(root: &Path, said: &str) -> usize {
    let store = root.join("store/collectives/corp");
    ["episodes.jsonl", "candidates.jsonl"].iter().map(|f| std::fs::read_to_string(store.join(f)).unwrap_or_default().matches(said).count()).sum()
}

/// `borg hook antigravity <event>` with `input` on stdin, `early` delivery on or off: (stdout, exit code).
fn hook(root: &Path, event: &str, input: &Value, early: bool) -> (String, i32) {
    hook_with(root, event, input, &[("BORG_PREDICT_MODEL", "claude:sonnet"), ("BORG_EARLY", if early { "on" } else { "off" }), ("BORG_PREFILTER", "off")])
}

/// `borg hook antigravity <event>` with `input` on stdin and `env`: (stdout, exit code), the exit asserted 0.
fn hook_with(root: &Path, event: &str, input: &Value, env: &[(&str, &str)]) -> (String, i32) {
    let mut c = command(root, &["hook", "antigravity", event], env);
    let mut child = c.spawn().unwrap();
    child.stdin.take().unwrap().write_all(input.to_string().as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    // Every Antigravity hook fails open with exit 0 (harness/antigravity.rs), so a crash fails here,
    // for every caller, the ones that read only the answer's effects too.
    assert_eq!(out.status.code(), Some(0), "{event}: a hook always exits 0: {}", String::from_utf8_lossy(&out.stderr));
    (String::from_utf8_lossy(&out.stdout).into_owned(), out.status.code().unwrap_or(-1))
}

/// The answer to `input` sent as `event` (early delivery off): one JSON object on one line, exit 0.
fn answer(root: &Path, event: &str, input: &Value) -> Value {
    answer_early(root, event, input, false)
}

fn answer_early(root: &Path, event: &str, input: &Value, early: bool) -> Value {
    let (out, code) = hook(root, event, input, early);
    assert_eq!(code, 0, "{event}: always exit 0");
    assert!(out.ends_with('\n') && out.trim().lines().count() == 1, "{event}: one line: {out:?}");
    let v: Value = serde_json::from_str(out.trim()).unwrap_or_else(|_| panic!("{event}: not JSON: {out}"));
    assert!(v.is_object() && v.get("hookSpecificOutput").is_none() && v.get("shown_ids").is_none(), "{event}: Antigravity's own keys: {v}");
    v
}

#[test]
fn a_turn_of_recorded_payloads_answers_in_antigravitys_terms_and_continues_once() {
    let root = setup("antigravity-turn");
    std::fs::copy(fixture(&format!("brain/{SESSION}/.system_generated/logs/transcript_full.jsonl")), root.join("transcript_full.jsonl")).unwrap();
    assert_eq!(answer(&root, "start", &payload(&root, "start")), json!({}));
    assert_eq!(answer(&root, "prompt", &payload(&root, "prompt")), json!({}), "no early delivery here, no message");
    assert_eq!(state(&root, SESSION, "lastprompt"), "Tidy the budget handling of the Orion net");
    // The turn's later model calls are no event: their prompt is not captured, nothing is delivered.
    let mut again = payload(&root, "prompt_again");
    again["lastUserInput"] = json!("this is no new prompt");
    assert_eq!(answer(&root, "prompt", &again), json!({}));
    assert_eq!(state(&root, SESSION, "lastprompt"), "Tidy the budget handling of the Orion net");
    for (event, step) in [("pre_tool", "pre_tool"), ("post_tool", "read"), ("post_tool", "edit"), ("post_tool", "bash")] {
        assert_eq!(answer(&root, event, &payload(&root, step)), json!({}), "{step}");
    }
    assert!(state(&root, SESSION, "turn").contains("calc.py"), "the edit is the turn's work: {}", state(&root, SESSION, "turn"));
    // The stop reads the drone's last text from the transcript, asks the (fake) model, and continues.
    let stop = answer(&root, "stop", &payload(&root, "stop"));
    assert_eq!(stop["decision"], "continue", "{stop}");
    assert!(stop["reason"].as_str().unwrap().contains("drain the budget place"), "{stop}");
    let asked = common::prompts(&root).join("\n");
    assert!(asked.contains("Fixed `add()`"), "the transcript's last text is the plan the model checks");
    // The continued turn's stop (`continuationActive`) is the second round: no block again.
    assert_eq!(answer(&root, "stop", &payload(&root, "stop_again")), json!({}));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn context_at_a_prompt_is_an_injected_step_and_a_refusal_before_a_tool_call_antigravitys_deny() {
    let root = setup("antigravity-deny");
    // The prompt names Orion: its lesson is delivered at once, as a system message the model reads.
    let prompt = answer_early(&root, "prompt", &payload(&root, "prompt"), true);
    let said = prompt["injectSteps"][0]["systemMessage"]["systemMessage"].as_str().unwrap_or_default();
    assert!(said.starts_with("[borg] ") && said.contains("drain the budget place"), "{prompt}");
    let dir = root.join("harbor_orion").display().to_string();
    let out = command(&root, &["pause", SESSION, "--dir", &dir], &[]).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stdout));
    let deny = answer(&root, "pre_tool", &payload(&root, "pre_tool"));
    assert_eq!(deny["decision"], "deny", "{deny}");
    assert!(deny["reason"].as_str().unwrap().starts_with("[borg]"), "{deny}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn each_reply_the_engineer_types_is_one_record_whichever_of_hook_and_transcript_sees_it() {
    let root = setup("antigravity-once");
    let learn = [("BORG_LEARN", "on"), ("BORG_PREDICT_MODEL", "claude:sonnet"), ("BORG_EARLY", "off"), ("BORG_PREFILTER", "off")];
    // A reply to a cancelled call (the fix) and an answer to the drone's question (the ask): each turn
    // is its task's prompt, the reply's prompt, and the stop whose turn-end sweep reads the transcript.
    let cases = [
        ("7f3d2c1a-8b4e-4a6f-9c2d-1e5b0a7c3f68", "calc.py has a bug in add(). Fix it", "Go on: fix the bug in calc.py add()"),
        ("0e1f2a3b-4c5d-4e6f-8a9b-0c1d2e3f4a5b", "Add retries to the relay client", "make it configurable, default 3"),
    ];
    for (session, task, reply) in cases {
        let t = brain(&root, session);
        for said in [task, reply] {
            let mut p = payload_of(&root, "prompt", session, &t);
            p["lastUserInput"] = json!(said);
            let (_, code) = hook_with(&root, "prompt", &p, &learn);
            assert_eq!(code, 0);
        }
        let (_, code) = hook_with(&root, "stop", &payload_of(&root, "stop", session, &t), &learn);
        assert_eq!(code, 0);
        assert_eq!(records(&root, reply), 1, "{session}: one record of {reply:?}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_waiting_message_is_shown_only_by_the_answer_that_carries_it() {
    let root = setup("antigravity-message");
    // The turn starts; then a message comes for the drone while it works.
    assert_eq!(answer(&root, "prompt", &payload(&root, "prompt")), json!({}));
    let dir = root.join("harbor_orion");
    let mut tell = command(&root, &["tell", SESSION, "rebase", "on", "main", "first"], &[]);
    let out = tell.current_dir(&dir).stderr(std::process::Stdio::piped()).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    // A later model call of the turn answers nothing, so it shows nothing: the message still waits.
    assert_eq!(answer(&root, "prompt", &payload(&root, "prompt_again")), json!({}));
    let first = answer(&root, "prompt", &payload(&root, "prompt"));
    let said = first["injectSteps"][0]["systemMessage"]["systemMessage"].as_str().unwrap_or_default();
    assert!(said.contains("rebase on main first"), "the turn's first call carries it: {first}");
    // Shown once: a later turn's first call does not carry it again.
    let next = answer(&root, "prompt", &payload(&root, "prompt"));
    assert!(!next.to_string().contains("rebase on main first"), "{next}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_failed_command_is_a_failed_test_run_and_a_cancelled_turn_is_never_continued() {
    let root = setup("antigravity-exit");
    let learn = [("BORG_LEARN", "on"), ("BORG_PREDICT_MODEL", "claude:sonnet"), ("BORG_EARLY", "off"), ("BORG_PREFILTER", "off")];
    hook_with(&root, "prompt", &payload(&root, "prompt"), &learn);
    // `make test` failed with no words a test runner prints: Antigravity's exit status tells it.
    let mut run = payload(&root, "bash");
    run["toolCall"]["args"]["CommandLine"] = json!("make test");
    run["result"] = json!("Command exited with code 2.\n\nCommand output:\nmake: *** [Makefile:3: test] Error 2\r\n");
    assert_eq!(hook_with(&root, "post_tool", &run, &learn), ("{}\n".to_string(), 0));
    assert!(state(&root, SESSION, "tests").starts_with("fail "), "{}", state(&root, SESSION, "tests"));
    run["result"] = json!("Command exited with code 0.\n\nCommand output:\nok\r\n");
    hook_with(&root, "post_tool", &run, &learn);
    assert!(state(&root, SESSION, "tests").lines().nth(1).is_some_and(|l| l.starts_with("pass ")), "{}", state(&root, SESSION, "tests"));
    // The engineer cancelled: the (fake) model's questions would block, but the turn is not continued.
    let mut cancelled = payload(&root, "stop");
    cancelled["terminationReason"] = json!("USER_CANCELED");
    assert_eq!(answer(&root, "stop", &cancelled), json!({}));
    let _ = std::fs::remove_dir_all(&root);
}

/// Antigravity's `Stop` carries no last message: the stop's check reads the drone's last text from the
/// transcript (`last_text`, at normalise).
#[test]
fn the_stops_check_reads_the_transcripts_last_text() {
    let root = setup("antigravity-check");
    let t = brain(&root, SESSION);
    let env = [("BORG_PREDICT_MODEL", "claude:sonnet"), ("BORG_EARLY", "off"), ("BORG_PREFILTER", "off")];
    hook_with(&root, "prompt", &payload_of(&root, "prompt", SESSION, &t), &env);
    hook_with(&root, "post_tool", &payload_of(&root, "edit", SESSION, &t), &env);
    assert!(common::prompts(&root).is_empty(), "no model call before the stop");
    let (_, code) = hook_with(&root, "stop", &payload_of(&root, "stop", SESSION, &t), &env);
    assert_eq!(code, 0);
    let asked = common::prompts(&root).join("\n");
    assert!(asked.contains("Fixed `add()`"), "the drone's last text is what the stop's check reads: {asked}");
    let _ = std::fs::remove_dir_all(&root);
}
