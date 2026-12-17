//! What a stop's questions look like per harness, through the binary (`borg hook <harness> …`): the
//! words each harness's model reads (opencode's ask for the fenced ```` ```borg ```` block, every other
//! harness's today's words, `Caps::declaration_fence`), at the stop and in a detached check's questions
//! at the next prompt; and the shape a Claude Code stop continues the turn with, decided by the version
//! its transcript names (`Harness::continue_stop`). The model is the fake `claude` of tests/common: 0
//! tokens.

// Not production code: tests, benches and examples may unwrap, expect and panic (docs/design/errors.md).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable)]

mod common;

use std::path::Path;
use std::time::{Duration, Instant};

use borg::harness;
use common::{borg_as, context, setup, state};
use serde_json::{Value, json};

const PROMPT: &str = "Tidy the budget handling of the Orion net";
const LAST: &str = "Done: the Orion net's budget place is reset.";
/// What opencode's questions ask for in place of today's "one line per question".
const FENCED: &str = "a code block fenced ```borg holding one line per question";

/// The hooks' environment: no early delivery (the stop asks the lesson), and off Claude Code the model
/// call through the fake `claude`.
fn env_of(harness: &str, extra: &[(&'static str, &'static str)]) -> Vec<(&'static str, &'static str)> {
    let mut env = vec![("BORG_PREFILTER", "off"), ("BORG_EARLY", "off")];
    if harness != "claude" {
        env.push(("BORG_PREDICT_MODEL", "claude:sonnet"));
    }
    env.extend_from_slice(extra);
    env
}

/// A turn on the lesson's point through `harness`, and its stop's answer (`stop` merged into the
/// event).
fn turn(root: &Path, harness: &str, session: &str, stop: &Value, env: &[(&str, &str)]) -> Value {
    let cwd = root.join("harbor_orion");
    borg_as(root, harness, "prompt", &json!({"session_id": session, "cwd": cwd, "prompt": PROMPT}), env);
    let edit = json!({"session_id": session, "cwd": cwd, "tool_name": "Edit", "tool_input": {"file_path": "/x/net.rs", "new_string": "reset arc"}});
    borg_as(root, harness, "post_tool", &edit, env);
    let mut ev = json!({"session_id": session, "cwd": cwd, "last_assistant_message": LAST, "stop_hook_active": false});
    ev.as_object_mut().unwrap().extend(stop.as_object().unwrap().clone());
    let out = borg_as(root, harness, "stop", &ev, env);
    serde_json::from_str(out.trim()).unwrap_or(Value::Null)
}

/// Waits up to 20 s for `cond`; fails the test past it.
fn until(what: &str, cond: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !cond() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// The stop's questions ask opencode for the fenced block and every other harness, byte for byte, for
/// today's lines: the same text but for that one phrase.
#[test]
fn the_stop_asks_for_the_fence_on_opencode_alone() {
    let mut asked = Vec::new();
    for h in ["claude", "codex", "omp", "opencode"] {
        let root = setup(&format!("shape-fence-{h}"));
        let out = turn(&root, h, "f1", &json!({}), &env_of(h, &[]));
        let text = harness::continues(&out).unwrap_or_else(|| panic!("{h}: the stop asks: {out}")).to_string();
        assert!(text.contains("[Mdrain]"), "{h}: {text}");
        asked.push((h, text));
        let _ = std::fs::remove_dir_all(root);
    }
    let today = &asked[0].1;
    assert!(today.contains("End your final message with one line per question") && !today.contains("```"), "{today}");
    for (h, text) in &asked[1..3] {
        assert_eq!(text, today, "{h}: today's words, byte for byte");
    }
    assert_eq!(asked[3].1, today.replacen("one line per question", FENCED, 1), "opencode: the fence, and nothing else changed");
}

/// A detached check's questions, delivered with the next prompt, ask as the stop's do: opencode for the
/// fenced block, Claude Code for today's lines.
#[test]
fn a_detached_checks_questions_ask_for_the_fence_on_opencode_alone() {
    let mut asked = Vec::new();
    for h in ["claude", "opencode"] {
        let root = setup(&format!("shape-late-{h}"));
        let env = env_of(h, &[("BORG_ASYNC", "on")]);
        let out = turn(&root, h, "l1", &json!({}), &env);
        assert_eq!(harness::continues(&out), None, "{h}: the stop returns: {out}");
        until(&format!("{h}: the check's ask"), || state(&root, "l1", "queued").starts_with("live Mdrain @"));
        let cwd = root.join("harbor_orion");
        let next = borg_as(&root, h, "prompt", &json!({"session_id": "l1", "cwd": cwd, "prompt": "now the retries"}), &env);
        let text = context(&next);
        assert!(text.contains("[Mdrain]") && text.contains("End your next final message with"), "{h}: {next}");
        asked.push(text);
        let dir = root.join("store/collectives/corp/state");
        until(&format!("{h}: the check's end"), || {
            std::fs::read_dir(&dir).into_iter().flatten().flatten().all(|e| !e.file_name().to_string_lossy().starts_with("l1.job."))
        });
        let _ = std::fs::remove_dir_all(root);
    }
    assert!(asked[0].contains("with one line per question") && !asked[0].contains("```"), "{}", asked[0]);
    assert_eq!(asked[1], asked[0].replacen("one line per question", FENCED, 1));
}

/// A Claude Code transcript whose lines name `version` (none: lines that name none).
fn transcript(root: &Path, version: Option<&str>) -> std::path::PathBuf {
    let line = |kind: &str, text: &str| {
        let mut v = json!({"type": kind, "message": {"role": kind, "content": [{"type": "text", "text": text}]}});
        if let Some(s) = version {
            v["version"] = json!(s);
        }
        format!("{v}\n")
    };
    let t = root.join("versioned.jsonl");
    std::fs::write(&t, format!("{{\"type\":\"mode\",\"mode\":\"default\"}}\n{}{}", line("user", PROMPT), line("assistant", LAST))).unwrap();
    t
}

/// `borg hook claude stop` itself: a transcript of Claude Code 2.1.163 or later continues the turn
/// through the Stop's `additionalContext`, an older one (2.1.162 drops that text) or one that names no
/// version through the block; the questions are the same either way, and the turn's one round.
#[test]
fn a_claude_stop_continues_quietly_from_2_1_163_and_through_the_block_before() {
    for (version, quiet) in [(Some("2.1.350"), true), (Some("2.1.163"), true), (Some("2.1.162"), false), (None, false)] {
        let root = setup(&format!("shape-claude-{}", version.unwrap_or("none")));
        let t = transcript(&root, version);
        let out = turn(&root, "claude", "c1", &json!({"transcript_path": t}), &env_of("claude", &[]));
        let text = harness::continues(&out).unwrap_or_else(|| panic!("{version:?}: the stop asks: {out}"));
        assert!(text.contains("[Mdrain]") && text.starts_with("Before you finish"), "{version:?}: {text}");
        if quiet {
            assert_eq!(out, json!({"hookSpecificOutput": {"hookEventName": "Stop", "additionalContext": text}}), "{version:?}");
        } else {
            assert_eq!(out, json!({"decision": "block", "reason": text}), "{version:?}: the block, nothing else");
        }
        // Its next stop (`stop_hook_active`) is the round's end: nothing asked again.
        let again = borg_as(
            &root,
            "claude",
            "stop",
            &json!({"session_id": "c1", "cwd": root.join("harbor_orion"), "transcript_path": t, "last_assistant_message": LAST, "stop_hook_active": true}),
            &env_of("claude", &[]),
        );
        let again: Value = serde_json::from_str(again.trim()).unwrap_or(Value::Null);
        assert_eq!(harness::continues(&again), None, "{version:?}: one round: {again}");
        let _ = std::fs::remove_dir_all(root);
    }
}

/// Every other harness takes the block whatever a transcript says: the shape is Claude Code's alone.
#[test]
fn only_claude_code_answers_a_stop_in_its_quiet_shape() {
    for h in ["codex", "omp", "opencode"] {
        let root = setup(&format!("shape-other-{h}"));
        let t = transcript(&root, Some("2.1.350"));
        let out = turn(&root, h, "o1", &json!({"transcript_path": t}), &env_of(h, &[]));
        assert_eq!(out["decision"], "block", "{h}: {out}");
        assert!(out.get("hookSpecificOutput").is_none(), "{h}: {out}");
        let _ = std::fs::remove_dir_all(root);
    }
}
