//! Who refused an Antigravity tool call, read from its transcript the way `borg assimilate --antigravity`
//! and the turn-end sweep both read it (assimilate.rs `ag_result`): a call its permission check
//! denied (an `ERROR` step in a recorded wording) is the refused call, and the batch's other calls,
//! which Antigravity cancelled itself (`CANCELED`), are nobody's refusal. Two recorded conversations
//! (tests/fixtures/antigravity/brain/), both agy 1.5.32: the engineer's "No, cancel" at the permission
//! prompt for a command in the TUI, "…: user denied permission to run command:" (9a4c1e7b-…), and
//! headless mode's auto-deny of a read outside the workspace, "…: user denied permission for
//! read_file(…)", which no engineer saw (5c3e9a71-…). The third recorded shape, headless mode's
//! auto-deny of a command as a bare `CANCELED` (agy 1.5.31), and the unrecorded ones are unit tests in
//! assimilate.rs. One hand-made conversation, built in its test, declines a command after a plain
//! failure in the same batch: the denial is still the batch's refusal. The model is the fake `claude`
//! of tests/common: 0 tokens.

// Not production code: tests, benches and examples may unwrap, expect and panic (docs/design/errors.md).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable)]

mod common;

use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// One recorded conversation with one refused call.
struct Recorded {
    session: &'static str,
    /// The engineer's prompts in order (the prompt hook's `lastUserInput`).
    prompts: &'static [&'static str],
    /// The refused call, as the hook names it.
    denied: &'static str,
    /// How the engineer's prompt after the denial, its reason, begins.
    reason: &'static str,
    /// Words of the calls that must never be stored as refused.
    never: &'static [&'static str],
}

/// Interactive (agy 1.5.32, accept-edits mode): one batch runs `touch second.txt`, reads calc.py and
/// runs `date`; the engineer chose "No, cancel" for `touch`, Antigravity cancelled the other two and
/// interrupted the turn, and the next prompt is the reason. Then a 503 retry (`ERROR_MESSAGE`) and a
/// command moved to a background task (`RUNNING`).
const INTERACTIVE: Recorded = Recorded {
    session: "9a4c1e7b-5d2f-4b8a-8c3e-6f1d0a2b7e94",
    prompts: &[
        "In a single step, call these three tools in parallel: read the file /home/u/outside/note.txt, read calc.py, and run the command: touch made-by-agent.txt",
        "In a single step, call these three tools in parallel: run the command: touch second.txt, read calc.py, and run the command: date",
        "Do not create files in this repo. Only read calc.py and tell me what add() returns.",
        "Run these in parallel in one step: the command 'sleep 60' and read calc.py",
    ],
    denied: r#"Bash {"command":"touch second.txt"}"#,
    reason: "Do not create files in this repo.",
    never: &["calc.py", "date", "sleep", "made-by-agent", "note.txt"],
};

/// Headless (agy 1.5.32): one batch reads a file outside the workspace, reads calc.py and lists the
/// repo; headless mode, which cannot prompt, auto-denied the outside read and the other two were
/// recorded cancelled (the live stream showed both `DONE`); the next prompt, sent with `agy -c`, is a
/// correction.
const HEADLESS: Recorded = Recorded {
    session: "5c3e9a71-2d4b-4f8e-9a16-7b0c2e4d6f81",
    prompts: &["calc.py has a bug in sub(). Fix it.", "No, that is wrong: never change add() when I ask about sub()."],
    denied: r#"Read {"file_path":"/home/u/outside/notes.md"}"#,
    reason: "No, that is wrong: never change add() when I ask about sub().",
    never: &["ls -la", "calc.py"],
};

const ENV: &[(&str, &str)] = &[("BORG_LEARN", "on"), ("BORG_PREDICT_MODEL", "claude:sonnet"), ("BORG_EARLY", "off"), ("BORG_PREFILTER", "off")];

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/antigravity").join(name)
}

fn work(root: &Path) -> PathBuf {
    root.join("harbor_orion")
}

/// The transcript of conversation `session` under a brain directory.
fn transcript_of(session: &str) -> String {
    format!("brain/{session}/.system_generated/logs/transcript_full.jsonl")
}

/// Conversation `c` where agy keeps it under `root`'s `$HOME`, its workspace `root`'s Orion repo
/// (Antigravity names it in `cache/last_conversations.json`): its brain directory and transcript.
fn brain(root: &Path, c: &Recorded) -> (PathBuf, PathBuf) {
    brain_with(root, c.session, &std::fs::read_to_string(fixture(&transcript_of(c.session))).unwrap())
}

/// [`brain`] for conversation `session` whose transcript is `transcript`.
fn brain_with(root: &Path, session: &str, transcript: &str) -> (PathBuf, PathBuf) {
    let app = root.join("home/.gemini/antigravity-cli");
    let rel = transcript_of(session);
    std::fs::create_dir_all(app.join(&rel).parent().unwrap()).unwrap();
    std::fs::write(app.join(&rel), transcript).unwrap();
    std::fs::create_dir_all(app.join("cache")).unwrap();
    std::fs::write(app.join("cache/last_conversations.json"), json!({ work(root).display().to_string(): session }).to_string()).unwrap();
    (app.join("brain"), app.join(rel))
}

/// The session's episodes hold exactly one refused call, `c.denied`, whose reason is the next prompt;
/// never a call Antigravity cancelled, nor one that ran.
fn only_the_denied_call_was_refused(root: &Path, c: &Recorded) {
    let text = std::fs::read_to_string(root.join("store/collectives/corp/episodes.jsonl")).unwrap_or_default();
    let all: Vec<Value> = text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(|e| e["session"] == c.session).collect();
    let refused: Vec<&Value> = all.iter().filter(|e| e["rejected_tool"].is_string()).collect();
    assert_eq!(refused.len(), 1, "{all:?}");
    assert_eq!(refused[0]["rejected_tool"], json!(c.denied), "{all:?}");
    assert!(refused[0]["correction"].as_str().is_some_and(|said| said.starts_with(c.reason)), "{all:?}");
    for word in c.never {
        assert!(!all.iter().any(|e| e["rejected_tool"].as_str().is_some_and(|t| t.contains(word))), "{word}: {all:?}");
    }
}

/// The reader's state the turn-end sweep saved for `session` (`<session>.swept` under the store).
fn swept_carry(root: &Path, session: &str) -> Value {
    let mut dirs = vec![root.join("store")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().map(Result::unwrap) {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.file_name().is_some_and(|n| n.to_string_lossy() == format!("{session}.swept")) {
                let swept: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                return swept["carry"].clone();
            }
        }
    }
    panic!("no {session}.swept under the store");
}

fn assimilated(name: &str, c: &Recorded) {
    let root = common::setup(name);
    let (brain, _) = brain(&root, c);
    assimilate(&root, &brain);
    only_the_denied_call_was_refused(&root, c);
    let _ = std::fs::remove_dir_all(root);
}

/// `borg assimilate --apply --antigravity` of the conversations under `brain`, from `root`'s Orion repo.
fn assimilate(root: &Path, brain: &Path) {
    let out = common::command(root, &["assimilate", "--apply", "--antigravity", &brain.display().to_string()], ENV).current_dir(work(root)).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stdout));
}

/// Conversation `c` as the turn-end sweep reads it: the engineer's prompts through the prompt hook,
/// then the stop.
fn swept(name: &str, c: &Recorded) {
    let root = common::setup(name);
    let (_, transcript) = brain(&root, c);
    let payload = |step: &str| -> Value {
        let text = std::fs::read_to_string(fixture(&format!("{step}.json"))).unwrap();
        let text = text
            .replace("{{session}}", c.session)
            .replace("{{cwd}}", &work(&root).display().to_string())
            .replace("{{transcript}}", &transcript.display().to_string());
        serde_json::from_str(&text).unwrap()
    };
    let hook = |event: &str, input: &Value| {
        let mut child = common::command(&root, &["hook", "antigravity", event], ENV).spawn().unwrap();
        child.stdin.take().unwrap().write_all(input.to_string().as_bytes()).unwrap();
        assert_eq!(child.wait_with_output().unwrap().status.code(), Some(0), "{event}: a hook always exits 0");
    };
    for said in c.prompts {
        let mut p = payload("prompt");
        p["lastUserInput"] = json!(said);
        hook("prompt", &p);
    }
    hook("stop", &payload("stop"));
    only_the_denied_call_was_refused(&root, c);
    // Where the sweep stopped: no call left open and no refusal still waiting for a reason.
    let carry = swept_carry(&root, c.session);
    assert!(carry["calls"].as_array().is_none_or(Vec::is_empty) && carry["denied"].is_null(), "{carry}");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn assimilate_stores_the_engineers_declined_command_as_the_refused_call_and_nothing_of_its_batch() {
    assimilated("antigravity-decline-assimilate", &INTERACTIVE);
}

#[test]
fn the_turn_end_sweep_stores_the_engineers_declined_command_as_the_refused_call_and_nothing_of_its_batch() {
    swept("antigravity-decline-sweep", &INTERACTIVE);
}

#[test]
fn assimilate_stores_headless_modes_auto_denied_read_as_the_refused_call_never_a_cancelled_one() {
    assimilated("antigravity-refusal-assimilate", &HEADLESS);
}

#[test]
fn the_turn_end_sweep_stores_headless_modes_auto_denied_read_as_the_refused_call_never_a_cancelled_one() {
    swept("antigravity-refusal-sweep", &HEADLESS);
}

/// Hand-made (no recording has it): one batch reads a file that is not there (a plain `ERROR`), runs
/// `touch b.txt`, which the engineer declines at the permission prompt (a recorded denial), and runs
/// `date`, which Antigravity cancels; the next prompt is the reason. The plain failure ends the batch
/// but is no refusal, so the denial after it is the batch's refusal and the cancel nothing.
const AFTER_A_FAILURE: Recorded = Recorded {
    session: "3d7b9e15-8a2c-4f6e-b1d4-2c9e7a5f0b63",
    prompts: &[],
    denied: r#"Bash {"command":"touch b.txt"}"#,
    reason: "Keep new files out of the repo root; the retries go in relay/client.rs.",
    never: &["retry.md", "date"],
};

#[test]
fn assimilate_stores_a_declined_command_after_a_failed_call_of_its_batch_as_the_refused_call() {
    let root = common::setup("antigravity-decline-after-failure");
    let c = &AFTER_A_FAILURE;
    let step = |i: u64, kind: &str, extra: Value| {
        let source = if kind == "USER_INPUT" { "USER_EXPLICIT" } else { "MODEL" };
        let mut v = json!({"step_index": i, "source": source, "type": kind, "status": "DONE", "created_at": format!("2026-12-17T14:0{i}:00Z")});
        v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        v.to_string()
    };
    let prompt = |said: &str| json!({ "content": format!("<USER_REQUEST>\n{said}\n</USER_REQUEST>") });
    let missing = work(&root).join("docs/retry.md").display().to_string();
    let lines = [
        step(0, "USER_INPUT", prompt("Add retries to the relay client")),
        step(
            1,
            "PLANNER_RESPONSE",
            json!({"tool_calls": [
                {"name": "read_file", "args": {"Path": missing}},
                {"name": "run_command", "args": {"CommandLine": "touch b.txt"}},
                {"name": "run_command", "args": {"CommandLine": "date"}},
            ]}),
        ),
        step(2, "GENERIC", json!({"status": "ERROR", "error": format!("open {missing}: no such file or directory")})),
        step(
            3,
            "GENERIC",
            json!({"status": "ERROR", "error": "permission check failed for unsandboxed \"touch b.txt\": user denied permission to run command:\ntouch b.txt\nDo not attempt to circumvent this denial."}),
        ),
        step(4, "GENERIC", json!({"status": "CANCELED", "content": "Step was canceled"})),
        step(5, "USER_INPUT", prompt(c.reason)),
    ];
    let (brain, _) = brain_with(&root, c.session, &(lines.join("\n") + "\n"));
    assimilate(&root, &brain);
    only_the_denied_call_was_refused(&root, c);
    let text = std::fs::read_to_string(root.join("store/collectives/corp/episodes.jsonl")).unwrap();
    let refused: Vec<Value> = text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(|e| e["rejected_tool"].is_string()).collect();
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!((&refused[0]["rejected_tool"], &refused[0]["correction"]), (&json!(c.denied), &json!(c.reason)), "{refused:?}");
    let _ = std::fs::remove_dir_all(root);
}
