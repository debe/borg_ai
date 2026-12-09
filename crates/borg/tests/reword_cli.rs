//! `borg memory reword` through the binary, on a copy of a store (`--store`), with the fake `claude` of
//! tests/common: the dry run lists the flagged lesson alone, states T and the training window, runs the
//! replay's stage 1 (0 tokens) and asks nothing; with no channel the replay judges (this store holds no
//! replayable delivery), `--apply` asks nothing and writes nothing and says why; a store keeps the cutoff
//! its lines record; `BORG_REWORD=off` writes nothing. On a store whose window holds a replayable
//! delivery, the real replay judges its channel, `--apply` asks once and writes the scored line, and a
//! second run asks nothing. No real model call. The choice rule's branches are tested with a fake
//! replay in variants.rs.

// Not production code: tests, benches and examples may unwrap, expect and panic (docs/design/errors.md).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable)]

mod common;

use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde_json::{Value, json};

const BROAD_Q: &str = "Is the budget place drained with an explicit consumer?";

/// A copy of a store: `Lbroad` (1 arisen of 10 verdicts before the cutoff, one more not arisen after
/// it) and `Lfine` (9 of 10), so θ̄ = 0.5 and only `Lbroad` is flagged; placebo results of `Lbroad`
/// that would make it look applied are left out.
fn store(root: &Path) -> PathBuf {
    let dir = root.join("copy");
    std::fs::create_dir_all(&dir).unwrap();
    let lessons = [
        json!({"id": "Lbroad", "origin_ms": 1, "version": 1, "question": BROAD_Q, "consequence": "the budget leaks", "episodes": ["E1"]}),
        json!({"id": "Lfine", "origin_ms": 2, "version": 1, "question": "Is the websocket send lock held across an await?", "consequence": "senders stall"}),
    ];
    std::fs::write(dir.join("lessons.jsonl"), lessons.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
    let episode = json!({"id": "E1", "ms": 1, "repo": "app", "session": "s0", "task": "t", "agent": "I reset the budget", "rejected_tool": null, "correction": "no, drain it with a consumer"});
    std::fs::write(dir.join("episodes.jsonl"), format!("{episode}\n")).unwrap();
    let verdict = |kind: &str, id: &str, ms: i64, channel: &str, reason: &str| {
        json!({"kind": kind, "session": format!("s{ms}"), "lessons": [id], "ms": ms, "repo": "app", "channel": channel, "reasons": [reason], "judge": 3})
            .to_string()
    };
    let mut log = vec![verdict("asked_then_changed", "Lbroad", 10, "stop", "the agent reset a budget in a retry loop")];
    log.extend((0..9).map(|i| verdict("asked_not_arisen", "Lbroad", 20 + i, "early", &format!("only docs were edited, case {i}"))));
    log.extend((0..9).map(|i| verdict("asked_then_changed", "Lfine", 40 + i, "stop", "the lock was released first")));
    log.push(verdict("asked_not_arisen", "Lfine", 50, "stop", "no websocket code"));
    log.extend((0..5).map(|i| verdict("asked_then_changed", "Lbroad", 60 + i, "placebo", "placebo noise")));
    log.push(verdict("asked_not_arisen", "Lbroad", 500, "stop", "after the cutoff, never read"));
    std::fs::write(dir.join("outcomes.jsonl"), log.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
    dir
}

fn reword(root: &Path, args: &[&str], env: &[(&str, &str)]) -> (String, Option<i32>) {
    let (out, _, code) = reword_err(root, args, env);
    (out, code)
}

/// `reword` with its stderr.
fn reword_err(root: &Path, args: &[&str], env: &[(&str, &str)]) -> (String, String, Option<i32>) {
    let state = root.join("state");
    let mut all: Vec<(&str, &str)> = vec![("BORG_LEARN_MODEL", "claude:"), ("BORG_STATE", state.to_str().unwrap())];
    all.extend_from_slice(env);
    let mut full = vec!["memory", "reword"];
    full.extend_from_slice(args);
    let out = common::command(root, &full, &all).stderr(Stdio::piped()).output().unwrap();
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code())
}

fn variants(dir: &Path) -> Vec<Value> {
    std::fs::read_to_string(dir.join("variants.jsonl")).unwrap_or_default().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

#[test]
fn a_dry_run_lists_the_flagged_lesson_and_without_a_judged_channel_nothing_is_asked() {
    let root = common::setup("reword");
    let dir = store(&root);
    let copy = dir.to_str().unwrap();
    let (out, code) = reword(&root, &["--store", copy, "--before", "400"], &[]);
    assert_eq!(code, Some(0), "{out}");
    let day = 86_400_000_i64;
    assert!(out.contains("T = 400 (--before)") && out.contains(&format!("training window [{}, 400) (28 days)", 400 - 28 * day)), "{out}");
    assert!(out.contains("θ̄ = 0.500 (arisen 10, not arisen 10)"), "{out}");
    let flagged: Vec<&str> = out.lines().filter(|l| l.starts_with("  L")).collect();
    assert_eq!(flagged.len(), 1, "{out}");
    assert!(flagged[0].starts_with("  Lbroad  a 1 n 9  P 0.99"), "{out}");
    assert!(out.contains("judged channels (identity-replay fidelity ≥ 0.80 in the window): none"), "{out}");
    assert!(out.contains("nothing is asked: no channel reaches fidelity 0.80"), "{out}");
    assert!(out.contains("flagged (P(θ < θ̄) ≥ 0.95): 1 of 2 lessons: 0 settled for their wording, 1 no evidence, 0 to ask"), "{out}");
    assert!(out.contains("0 model calls") && out.contains("Dry run: nothing written"), "{out}");
    assert!(variants(&dir).is_empty() && common::prompts(&root).is_empty(), "a dry run asks and writes nothing");

    // --apply: still no judged channel, so no call and no line; the lesson is looked at again next run.
    let (out, code) = reword(&root, &["--store", copy, "--before", "400", "--apply"], &[]);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("chosen for 0 of 0 asked lessons") && out.contains("$0.0000"), "{out}");
    assert!(variants(&dir).is_empty() && common::prompts(&root).is_empty() && !dir.join("variants.jsonl").exists(), "{out}");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn borg_reword_off_writes_nothing() {
    let root = common::setup("reword-off");
    let dir = store(&root);
    let (out, code) = reword(&root, &["--store", dir.to_str().unwrap(), "--apply"], &[("BORG_REWORD", "off")]);
    assert_eq!(code, Some(0));
    assert!(out.contains("off (BORG_REWORD=off)"), "{out}");
    assert!(variants(&dir).is_empty() && common::prompts(&root).is_empty() && !dir.join("variants.jsonl").exists());
    let _ = std::fs::remove_dir_all(root);
}

/// Without `--before` and without lines, T is the moment of the run, and the dry run says so.
#[test]
fn without_before_the_cutoff_is_now() {
    let root = common::setup("reword-now");
    let dir = store(&root);
    let start = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let (out, code) = reword(&root, &["--store", dir.to_str().unwrap()], &[]);
    let end = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    assert_eq!(code, Some(0), "{out}");
    let t: i64 = out.split("T = ").nth(1).and_then(|s| s.split(' ').next()).and_then(|s| s.parse().ok()).unwrap();
    assert!((start..=end).contains(&t) && out.contains(&format!("T = {t} (now)")), "{out}");
    assert!(out.contains("θ̄ = 0.476 (arisen 10, not arisen 11)"), "every verdict before now: {out}");
    let _ = std::fs::remove_dir_all(root);
}

/// A store keeps the cutoff its lines record: the dry run takes it (and says so), and a `--before` that
/// differs is refused before anything is asked.
#[test]
fn a_store_keeps_the_cutoff_its_lines_record() {
    let root = common::setup("reword-keep");
    let dir = store(&root);
    let copy = dir.to_str().unwrap();
    let kept = json!({"id": "Lother", "base": "Lother@v1#00aa", "ms": 1, "model": "m", "usd": 0.02, "before": 500, "copied": false, "attempt": 2, "void": "kept",
        "candidates": [{"direction": "narrow", "question": "Before a deploy, has x been considered?", "facets": [], "consequence": "c", "why": "w",
            "score": {"never": {"n": 2, "a": 2, "b": 2}, "up": {"n": 1, "a": 1, "b": 1}, "extra_b": 0, "lost_b": 0}}]});
    std::fs::write(dir.join("variants.jsonl"), format!("{kept}\n")).unwrap();
    let (dry, code) = reword(&root, &["--store", copy], &[]);
    assert_eq!(code, Some(0), "{dry}");
    assert!(dry.contains("T = 500 (the cutoff this store's earlier runs recorded in variants.jsonl)"), "{dry}");
    assert!(dry.contains("θ̄ = 0.500 (arisen 10, not arisen 10)") && dry.contains("1 kept apart"), "{dry}");

    let state = root.join("state");
    let env = [("BORG_LEARN_MODEL", "claude:"), ("BORG_STATE", state.to_str().unwrap())];
    let refused = common::command(&root, &["memory", "reword", "--store", copy, "--before", "400", "--apply"], &env).stderr(Stdio::piped()).output().unwrap();
    let err = String::from_utf8_lossy(&refused.stderr);
    assert_eq!(refused.status.code(), Some(1), "{err}");
    assert!(err.contains("--before 400 is not the cutoff 500") && err.contains("a store keeps the cutoff its first rewrite recorded"), "{err}");
    assert_eq!((common::prompts(&root).len(), variants(&dir).len()), (0, 1));
    let _ = std::fs::remove_dir_all(root);
}

const WORDS: &str = "alpha bravo charlie delta echo foxtrot golf hotel india juliet kilo lima mike november oscar papa quebec romeo sierra tango";

/// A live check of `L1` the replay reproduces: its session, its id, its verdict, its time and the work
/// its state file holds before the check.
struct Check<'a> {
    session: &'a str,
    id: &'a str,
    verdict: &'a str,
    ms: i64,
    work: &'a str,
}

/// A copy of a store whose window holds replayable live deliveries of `L1` (the shape of
/// wording_replay.rs's test `store`): per check of `checks`, its records (graded, asked, the verdict),
/// its pool row (`L1`, `L2`, `L3` eligible) and its session's state file cut at `#borg-checking @<id>`,
/// so the identity replay reproduces each and the live channel is judged. Nine "never came up"
/// verdicts of `L1` and `L2`'s eighteen of twenty "came up" ones, all after the checks and outside any
/// check, flag `L1` alone.
fn replayable(root: &Path, question: &str, checks: &[Check]) -> PathBuf {
    let dir = root.join("replayable");
    std::fs::create_dir_all(dir.join("state")).unwrap();
    let lesson = |id: &str, q: &str| json!({"id": id, "origin_ms": 1000, "version": 1, "question": q, "consequence": "", "scope": []});
    let lessons = [lesson("L1", question), lesson("L2", "unrelated filler about cooking pasta recipes"), lesson("L3", "gardening tomatoes watering schedule")];
    std::fs::write(dir.join("lessons.jsonl"), lessons.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
    let all = borg::conscience::load_unweighted(&dir.join("lessons.jsonl"), None);
    let ver = |id: &str| all.iter().find(|c| c.id == id).unwrap().ver();
    let verdict = |kind: &str, id: &str, ms: i64| {
        json!({"kind": kind, "session": "s-2", "lessons": [id], "ms": ms, "repo": "app", "channel": "stop", "reasons": [format!("case {ms}")], "judge": 3})
            .to_string()
    };
    let (mut log, mut pools) = (Vec::new(), Vec::new());
    for c in checks {
        let record = |kind: &str, ms: i64| {
            json!({"kind": kind, "session": c.session, "lessons": ["L1"], "ms": ms, "repo": "", "channel": "live", "check": c.id, "judge": 3,
                "dur_ms": if kind == "graded" { 100 } else { 0 }})
            .to_string()
        };
        log.extend([record("graded", c.ms), record("asked", c.ms + 200), record(c.verdict, c.ms + 300)]);
        pools.push(json!({
            "v": 1, "check": c.id, "session": c.session, "ms": c.ms, "failed": false, "budget": 12000, "s": 0.15,
            "ids": ["L1", "L2", "L3"], "ver": [ver("L1"), ver("L2"), ver("L3")], "role": [1, 1, 1],
            "w": [1.0, 1.0, 1.0], "trust": [0.5, 0.5, 0.5], "flags": [0, 0, 0],
        }));
        std::fs::write(dir.join(format!("state/{}.ctx", c.session)), format!("prompt about the work\nwork: {}\n#borg-checking @{}\n", c.work, c.id)).unwrap();
        std::fs::write(dir.join(format!("state/{}.edits", c.session)), format!("#borg-proposal {} done with the work\n", c.id)).unwrap();
    }
    log.extend((0..9).map(|i| verdict("asked_not_arisen", "L1", 6000 + i)));
    log.extend((0..18).map(|i| verdict("asked_then_changed", "L2", 7000 + i)));
    log.extend((0..2).map(|i| verdict("asked_not_arisen", "L2", 7100 + i)));
    std::fs::write(dir.join("outcomes.jsonl"), log.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
    std::fs::write(dir.join("pools.jsonl"), pools.iter().map(|p| format!("{p}\n")).collect::<String>()).unwrap();
    dir
}

/// The fake model's answer: `candidates`, at $0.05.
fn answer(root: &Path, candidates: &[Value]) {
    let answer = json!({"structured_output": {"candidates": candidates}, "total_cost_usd": 0.05});
    std::fs::write(root.join("answer.json"), answer.to_string()).unwrap();
}

/// End to end through the real replay: stage 1 judges the live channel and finds `L1`'s replayable
/// "came up" delivery, so the dry run has one lesson to ask; `--apply` asks the fake model once, scores
/// its candidates in the replay and writes one line with every candidate scored (the candidate drops
/// the words the delivery matched on, so it loses the "came up" delivery and A is kept); a second
/// `--apply` asks nothing.
#[test]
fn a_replayable_delivery_is_asked_scored_and_settled_once() {
    let root = common::setup("reword-replay");
    let dir = replayable(&root, &format!("{WORDS}?"), &[Check { session: "s-1", id: "C1", verdict: "asked_then_changed", ms: 5000, work: WORDS }]);
    let copy = dir.to_str().unwrap();
    let (dry, code) = reword(&root, &["--store", copy, "--before", "10000"], &[]);
    assert_eq!(code, Some(0), "{dry}");
    assert!(dry.contains("judged channels (identity-replay fidelity ≥ 0.80 in the window): live 1.000 (1/1)"), "{dry}");
    assert!(dry.contains("flagged (P(θ < θ̄) ≥ 0.95): 1 of 3 lessons: 0 settled for their wording, 0 no evidence, 1 to ask"), "{dry}");
    assert!(dry.contains("asking them is 1 model calls") && variants(&dir).is_empty() && common::prompts(&root).is_empty(), "{dry}");

    answer(
        &root,
        &[json!({"direction": "narrow", "question": "Is the zulu yankee xray whiskey handled?", "facets": ["zulu"], "consequence": "", "why": "only zulu"})],
    );
    let (out, code) = reword(&root, &["--store", copy, "--before", "10000", "--apply"], &[]);
    assert_eq!(code, Some(0), "{out}");
    assert_eq!(common::prompts(&root).len(), 1, "{out}");
    let lines = variants(&dir);
    assert_eq!(lines.len(), 1, "{out}");
    let line = &lines[0];
    assert_eq!((line["id"].as_str(), line["before"].as_i64()), (Some("L1"), Some(10_000)), "{line}");
    assert_eq!(line["candidates"].as_array().map(Vec::len), Some(1), "{line}");
    assert_eq!(line["a"]["up"]["a"].as_u64(), Some(1), "the stored wording reaches its came-up delivery: {line}");
    assert_eq!(line["candidates"][0]["score"]["up"]["b"].as_u64(), Some(0), "the candidate misses it: {line}");
    assert_eq!(line["void"], "kept", "{line}");
    assert!(out.contains("kept the stored wording for 1 (no candidate won)") && out.contains("for 0 of 1 lessons with a scored line"), "{out}");

    let (again, code) = reword(&root, &["--store", copy, "--before", "10000", "--apply"], &[]);
    assert_eq!(code, Some(0), "{again}");
    assert!(again.contains("1 settled for their wording, 0 no evidence, 0 to ask") && again.contains("chosen for 0 of 0 asked lessons"), "{again}");
    assert_eq!((common::prompts(&root).len(), variants(&dir).len()), (1, 1), "the second run asks and writes nothing");
    let _ = std::fs::remove_dir_all(root);
}

/// The words of `L1`'s question in the scenario a candidate wins: the half the candidate keeps and the
/// part it drops, and the words of the "came up" work no stored wording holds, which the candidate takes.
const KEPT: &str = "alpha bravo charlie delta echo foxtrot golf hotel india juliet";
const DROPPED: &str = "kilo lima mike november oscar papa quebec romeo sierra tango uniform victor whiskey xray yankee zulu amber cobalt indigo scarlet";
const NEW: &str = "pelican heron falcon osprey condor kestrel buzzard harrier merlin plover";

/// End to end through the real replay, to the winning branch: `L1` came up at the live check `C1`, whose
/// work holds every word of its question and the words `NEW`, and never came up at the live check `C2`,
/// whose work matches it only through the words `DROPPED`. The candidate keeps `KEPT`, drops `DROPPED`
/// and takes `NEW`: the replay reaches `C1` with it and not `C2`, so it loses no "came up" delivery and
/// cuts the "never" one, and it is chosen. The prompt carries the words stage 1 found `C1` matched on,
/// nothing fails, and a second run asks nothing.
#[test]
fn a_candidate_that_keeps_the_came_up_words_and_drops_the_never_ones_is_chosen() {
    let root = common::setup("reword-win");
    let question = format!("{KEPT} {DROPPED}?");
    let up_work = format!("{KEPT} {DROPPED} {NEW}");
    let checks = [
        Check { session: "s-1", id: "C1", verdict: "asked_then_changed", ms: 5000, work: &up_work },
        Check { session: "s-3", id: "C2", verdict: "asked_not_arisen", ms: 5500, work: DROPPED },
    ];
    let dir = replayable(&root, &question, &checks);
    let copy = dir.to_str().unwrap();
    let (dry, code) = reword(&root, &["--store", copy, "--before", "10000"], &[]);
    assert_eq!(code, Some(0), "{dry}");
    assert!(dry.contains("judged channels (identity-replay fidelity ≥ 0.80 in the window): live 1.000 (2/2)"), "both checks reproduce: {dry}");
    assert!(dry.contains("1 of 3 lessons: 0 settled for their wording, 0 no evidence, 1 to ask"), "{dry}");

    let candidate = format!("{KEPT} {NEW}?");
    answer(&root, &[json!({"direction": "narrow", "question": candidate, "facets": [], "consequence": "", "why": "the terms of the work where it came up"})]);
    let (out, err, code) = reword_err(&root, &["--store", copy, "--before", "10000", "--apply"], &[]);
    assert_eq!(code, Some(0), "{out}\n{err}");
    assert!(err.trim().is_empty(), "no failure: {err}");
    assert!(out.contains("chosen for 1 of 1 asked lessons (narrow 1, broaden 0, re-term 0)") && !out.contains("failed"), "{out}");
    assert!(out.contains("level probe (never delivered early; reported, never chosen): it cuts never without losing up for 0 of 1 lessons"), "{out}");

    // The prompt holds the words stage 1 found the "came up" delivery matched on: words of the question
    // C1's work held.
    let prompts = common::prompts(&root);
    assert_eq!(prompts.len(), 1, "{out}");
    let matched: Vec<&str> =
        prompts[0].split("(every candidate must keep them)\n").nth(1).and_then(|s| s.split('\n').next()).map(|l| l.split(", ").collect()).unwrap_or_default();
    let held: Vec<&str> = KEPT.split(' ').chain(DROPPED.split(' ')).collect();
    assert!(!matched.is_empty() && matched.iter().all(|w| held.contains(w)), "{matched:?}: {}", prompts[0]);

    let lines = variants(&dir);
    assert_eq!(lines.len(), 1, "{out}");
    let line = &lines[0];
    assert_eq!((line["id"].as_str(), line["chosen"].as_u64(), line["direction"].as_str()), (Some("L1"), Some(0), Some("narrow")), "{line}");
    assert_eq!((line["question"].as_str(), line["void"].is_null(), line["before"].as_i64()), (Some(candidate.as_str()), true, Some(10_000)), "{line}");
    assert_eq!((&line["a"]["up"]["a"], &line["a"]["never"]["a"]), (&json!(1), &json!(1)), "A reaches both deliveries: {line}");
    let score = &line["candidates"][0]["score"];
    assert_eq!((&score["up"]["lost"], &score["never"]["lost"], &score["extra_b"]), (&json!(0), &json!(1), &json!(0)), "{line}");

    let (again, code) = reword(&root, &["--store", copy, "--before", "10000", "--apply"], &[]);
    assert_eq!(code, Some(0), "{again}");
    assert!(again.contains("1 settled for their wording, 0 no evidence, 0 to ask") && again.contains("chosen for 0 of 0 asked lessons"), "{again}");
    assert_eq!((common::prompts(&root).len(), variants(&dir).len()), (1, 1), "the second run asks and writes nothing");
    let _ = std::fs::remove_dir_all(root);
}
