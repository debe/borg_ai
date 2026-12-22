#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const CHECK: &str = r#"{"structured_output":{"moves":[],"applies":[{"id":"Mdrain","why":"reset arcs drop the token","grade":3}]},"total_cost_usd":0.01}"#;
const LESSON: &str = r#"{"structured_output":{"is_lesson":true,"question":"Is the backoff jittered?","situations":["retries"],"consequence":"clients synchronize","same_as":"","area":"protocol-correctness","supersedes":[],"reach":"team","invariant":""}}"#;
const TRANSCRIPT: &str = include_str!("../fixtures/claude/transcripts/-home-dev-work-relay/7f3c2a10-5b6d-4e8f-9a01-23456789abcd.jsonl");
const TRANSCRIPT_ID: &str = "7f3c2a10-5b6d-4e8f-9a01-23456789abcd";

struct Boxed(PathBuf);

impl Drop for Boxed {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Boxed {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("borg-evolution-events-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let b = Self(root);
        for path in [b.work(), b.store(), b.0.join("bin"), b.0.join("home/.config/borg")] {
            std::fs::create_dir_all(path).unwrap();
        }
        b.put("collectives.json", &json!({"default":"off","collectives":[{"name":"corp","paths":[b.work()],"share":"local"}]}).to_string());
        b.executable(
            "bin/claude",
            r#"#!/bin/sh
if [ "$1" = --version ]; then echo '2.1.350 (Claude Code)'; exit 0; fi
cat > /dev/null
printf '%s\n' "${BORG_AUTOMATIC_LEARN-unmarked}" >> "$BOX/model-origin"
while [ -d "$BOX" ] && [ -f "$BOX/hold-model" ] && [ ! -f "$BOX/release" ]; do sleep 0.02; done
cat "$BOX/reply"
"#,
        );
        b.put("reply", CHECK);
        b.put("store/collectives/corp/lessons.jsonl", "{\"id\":\"Mdrain\",\"origin_ms\":1,\"question\":\"Does the Orion net drain the budget place instead of adding a reset arc?\",\"consequence\":\"the budget token is dropped\"}\n");
        b
    }

    fn work(&self) -> PathBuf {
        self.0.join("work")
    }
    fn store(&self) -> PathBuf {
        self.0.join("store/collectives/corp")
    }
    fn state(&self, session: &str, ext: &str) -> PathBuf {
        self.store().join(format!("state/{session}.{ext}"))
    }

    fn put(&self, path: &str, text: &str) {
        std::fs::write(self.0.join(path), text).unwrap();
    }

    fn executable(&self, path: &str, text: &str) {
        self.put(path, text);
        std::fs::set_permissions(self.0.join(path), std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn select(&self, names: &[&str]) {
        self.put("home/.config/borg/next.json", &json!({"features":names}).to_string());
        std::fs::rename(self.0.join("home/.config/borg/next.json"), self.0.join("home/.config/borg/evolution.json")).unwrap();
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_borg"));
        c.args(args)
            .current_dir(self.work())
            .env_clear()
            .env("HOME", self.0.join("home"))
            .env("BOX", &self.0)
            .env("PATH", format!("{}:/usr/bin:/bin", self.0.join("bin").display()))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("BORG_HOME", self.0.join("store"))
            .env("BORG_CONFIG", self.0.join("collectives.json"))
            .env("BORG_UPDATE_CHECK", "off")
            .env("BORG_QUEEN", "off")
            .env("BORG_EARLY", "off")
            .env("BORG_PREFILTER", "off")
            .env("BORG_VECTORS", "off")
            .env("BORG_CUES", "off")
            .env("BORG_SELECT", "fixed")
            .env("BORG_STOP_ATTENTION", "off")
            .env("BORG_ASYNC", "off")
            .env("BORG_REVIEW_FIX", "off")
            .env("BORG_CORRECTION_GATE", "regex")
            .env("BORG_LEARN_MODEL", "claude:")
            .env("BORG_PREDICT_MODEL", "claude:")
            .env("BORG_TEST_HARNESS", "1");
        c
    }

    fn hook(&self, harness: &str, event: &str, session: &str, extra: Value, env: &[(&str, &str)]) -> String {
        let mut v = json!({"session_id": session, "cwd": self.work()});
        v.as_object_mut().unwrap().extend(extra.as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())));
        let mut command = self.command(&["hook", harness, event]);
        let out = with_input(command.envs(env.iter().copied()), &v.to_string()).wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{harness} {event}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    }

    fn prompt(&self, session: &str, prompt: &str) -> String {
        self.hook("omp", "prompt", session, json!({"prompt":prompt}), &[])
    }

    fn cli(&self, args: &[&str]) -> String {
        stdout(self.command(args).output().unwrap())
    }

    fn episodes(&self) -> Vec<Value> {
        read(self.store().join("episodes.jsonl")).lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    fn models(&self) -> String {
        read(self.0.join("model-origin"))
    }

    fn git(&self, args: &[&str]) -> Output {
        Command::new("/usr/bin/git")
            .args(args)
            .current_dir(self.work())
            .env_clear()
            .env("HOME", self.0.join("home"))
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap()
    }

    fn init_git(&self) {
        for args in [
            &["init", "-q"][..],
            &["config", "user.name", "Ann Fixture"],
            &["config", "user.email", "ann@example.test"],
            &["commit", "-qm", "base", "--allow-empty"],
        ] {
            stdout(self.git(args));
        }
        stdout(self.git(&["remote", "add", "origin", "https://example.test/team/work.git"]));
    }
}

fn with_input(command: &mut Command, input: &str) -> Child {
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    if let Err(e) = child.stdin.take().unwrap().write_all(input.as_bytes()) {
        assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe);
    }
    child
}

fn stdout(out: Output) -> String {
    assert!(out.status.success(), "{:?}: {}", out.status, String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

fn read(path: impl AsRef<Path>) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

fn until(what: &str, mut ready: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(8);
    while !ready() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn context(text: &str) -> String {
    if text.trim().is_empty() {
        return String::new();
    }
    serde_json::from_str::<Value>(text).unwrap()["hookSpecificOutput"]["additionalContext"].as_str().unwrap_or_default().into()
}

fn edit(file: &Path) -> Value {
    json!({"tool_name":"Edit","tool_input":{"file_path":file,"new_string":"reset arc"}})
}

fn features(bits: usize) -> Vec<&'static str> {
    ["messaging", "learning", "scheduling"].into_iter().enumerate().filter_map(|(i, name)| (bits & (1 << i) != 0).then_some(name)).collect()
}

fn end(b: &Boxed, session: &str, env: &[(&str, &str)]) -> String {
    b.hook("claude", "end", session, json!({"last_assistant_message":"I changed the Orion net."}), env)
}

#[test]
fn prompt_tool_stop_and_end_have_independent_effects() {
    for bits in 0..8 {
        exercise_events(bits);
    }
}

fn exercise_events(bits: usize) {
    let (m, l) = (bits & 1 != 0, bits & 2 != 0);
    let b = Boxed::new(&format!("matrix-{bits}"));
    let home = b.0.join("home");
    b.cli(&["install", "omp", "--home", home.to_str().unwrap(), "--features", "messaging", "--apply"]);
    let omp = borg::harness::by_name("omp").unwrap();
    assert!(borg::install::Targets::under(&home).path(omp).is_file());
    b.prompt("receiver", "I am ready");
    b.init_git();
    // The feature selection is not a collective route or a precondition for manual tell.
    if bits != 1 {
        b.select(&features(bits));
    }
    b.cli(&["tell", "receiver", "peer item is ready"]);
    b.put("store/update.json", &json!({"checked_ms":borg::learn::now_ms(),"latest":"999.0.0"}).to_string());
    let first = b.hook("omp", "prompt", "receiver", json!({"prompt":"Fix the Orion net budget"}), &[("BORG_UPDATE_CHECK", "on")]);
    assert_eq!(context(&first).contains("peer item is ready"), m, "{bits}: {first}");
    assert_eq!(context(&first).contains("999.0.0"), m || l, "{bits}: {first}");
    assert!(!b.prompt("receiver", "Fix the Orion net budget").contains("peer item is ready"));
    b.hook("omp", "post_tool", "receiver", edit(&b.work().join("src.rs")), &[]);
    assert_eq!(b.state("receiver", "wrote").exists(), m, "{bits}");
    assert_eq!(b.state("receiver", "edits").exists(), l, "{bits}");
    assert_eq!(b.state("receiver", "active").exists(), l, "{bits}");
    b.hook(
        "claude",
        "post_tool_failure",
        "receiver",
        json!({"tool_name":"Bash","tool_input":{"command":"cargo test -p orion"},"error":"test result: FAILED"}),
        &[],
    );
    assert_eq!(read(b.state("receiver", "tests")).starts_with("fail "), l, "{bits}");
    b.prompt("fresh", "Also check the budget");
    assert_eq!(b.state("fresh", "head").exists(), m || l, "{bits}");
    assert_eq!(b.store().join("presence/fresh.json").exists(), m || l, "{bits}");
    assert_eq!(b.store().join("handoff/clones.json").exists(), m, "{bits}");
    let stop = b.hook("omp", "stop", "receiver", json!({"last_assistant_message":"I inserted a reset arc in the Orion net."}), &[]);
    assert_eq!(borg::harness::continues(&serde_json::from_str(&stop).unwrap_or(Value::Null)).is_some(), l, "{bits}: {stop}");
    assert_eq!(b.models().lines().count(), usize::from(l), "{bits}");
    assert_eq!(b.store().join("listen/fresh.json").exists(), m, "{bits}");
    end(&b, "receiver", &[("BORG_LEARN_MODEL", "off"), ("BORG_PREDICT_MODEL", "off")]);
    let outcome = read(b.store().join("outcomes.jsonl"));
    assert_eq!(
        outcome.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).any(|v| v["kind"] == "ended" && v["session"] == "receiver"),
        l,
        "{bits}: {outcome}"
    );
    assert!(!b.store().join("listen/receiver.json").exists(), "end cleans opt-in");
    if !m {
        b.select(&["messaging"]);
        assert!(b.prompt("receiver", "back for another turn").contains("peer item is ready"), "disabled hooks never ACKed it");
    }
}

#[test]
fn an_existing_session_registers_its_clone_on_the_first_messaging_hook() {
    let b = Boxed::new("late-messaging");
    b.init_git();
    // Discovery only scans explicit paths. This clone routes by the default instead.
    b.put("collectives.json", &json!({"default":"corp","collectives":[{"name":"corp","paths":[b.0.join("elsewhere")],"share":"local"}]}).to_string());
    b.select(&["learning"]);
    b.prompt("resumed", "Inspect the changes");
    let before = borg::presence::read(&b.store(), "resumed").unwrap();
    assert!(borg::handoff::machine(&b.store()).clones.is_empty());
    b.select(&["messaging"]);
    b.hook("omp", "post_tool", "resumed", edit(&b.work().join("src.rs")), &[]);
    let machine = borg::handoff::machine(&b.store());
    assert!(machine.clones.iter().any(|c| c.name == "work" && !c.url.is_empty()), "{machine:?}");
    assert_eq!(borg::presence::read(&b.store(), "resumed").unwrap().started, before.started);
}

#[test]
fn disabling_automation_still_retires_a_session_on_a_live_server() {
    for (name, features) in [("off", &[][..]), ("scheduler", &["scheduling"][..])] {
        let b = Boxed::new(name);
        b.init_git();
        b.select(&["messaging"]);
        let pid = std::process::id();
        for session in ["deleted", "open"] {
            b.hook("opencode", "prompt", session, json!({"prompt":"Check this repo", "pid":pid}), &[]);
        }
        b.select(features);
        for session in ["deleted", "unknown"] {
            b.hook("opencode", "end", session, json!({"pid":pid}), &[]);
        }
        let deleted = borg::presence::read(&b.store(), "deleted").unwrap();
        assert_eq!(deleted.pid, Some(pid));
        assert_eq!(borg::presence::state(&deleted, borg::learn::now_ms(), |_| true), borg::presence::State::Ended);
        assert!(borg::presence::read(&b.store(), "unknown").is_none());
        let sent: Vec<Value> = serde_json::from_str(&b.cli(&["tell", "Ann Fixture", "--json", "still there?"])).unwrap();
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert!(sent[0]["to"].as_str().unwrap().starts_with("open@"));
        assert!(b.episodes().is_empty() && b.models().is_empty());
    }
}

/// A wordless denial waits for the engineer's next prompt only while learning stays on: what is said
/// after it was off and on again is about something else.
#[test]
fn turning_learning_off_drops_a_pending_denial() {
    for (off, event) in [(&[][..], "post_tool"), (&["scheduling"], "end"), (&["messaging"], "post_tool"), (&["messaging"], "prompt"), (&["learning"], "")] {
        let b = Boxed::new(&format!("denial-{}-{event}", off.join("")));
        let deny = json!({"tool_name":"Bash","tool_input":{"command":"rm -r out"},"error":"The user doesn't want to proceed with this tool use. The tool use was rejected (eg. if it was a file edit, the new_string was NOT written to the file). STOP what you are doing and wait for the user to tell you how to proceed."});
        b.prompt("s", "Clean the output directory");
        b.hook("claude", "post_tool_failure", "s", deny, &[]);
        assert!(b.state("s", "denied").exists(), "{off:?}: the premise");
        b.select(off);
        if !event.is_empty() {
            b.hook("claude", event, "s", json!({"prompt":"go on","tool_name":"Bash","tool_input":{"command":"ls"}}), &[]);
        }
        b.select(&["learning"]);
        b.prompt("s", "Please add a readme file");
        let blamed = b.episodes().iter().any(|e| e["rejected_tool"].as_str().is_some_and(|t| t.contains("rm -r out")));
        assert_eq!(blamed, event.is_empty(), "{off:?} {event}: {:?}", b.episodes());
    }
}

#[test]
fn veto_context_credit_and_ownership_are_independent() {
    for bits in 0..8 {
        exercise_steering(bits);
    }
}

fn exercise_steering(bits: usize) {
    let (m, l) = (bits & 1 != 0, bits & 2 != 0);
    let b = Boxed::new(&format!("fences-{bits}"));
    b.select(&["messaging"]);
    b.prompt("paused", "Confirm the plan");
    b.cli(&["pause", "paused", "Wait for the operator"]);
    b.select(&features(bits));
    let path = b.work().join("src.rs");
    let pause = b.hook("claude", "pre_tool", "paused", edit(&path), &[]);
    assert_eq!(pause.contains("is paused"), m, "{bits}: {pause}");
    std::fs::create_dir_all(b.store().join("handoff")).unwrap();
    let fence = |s: &str| json!({"id":"H123","session":s,"root":b.work(),"claim":"123abc","say":"ownership belongs to the taker"});
    std::fs::write(b.store().join("handoff/fences.jsonl"), format!("{}\n{}\n", fence("owner"), fence("paused"))).unwrap();
    let owned = b.hook("claude", "pre_tool", "owner", edit(&path), &[]);
    assert!(owned.contains("ownership belongs to the taker") && owned.contains("deny"), "{bits}: {owned}");
    let both = b.hook("claude", "pre_tool", "paused", edit(&path), &[]);
    assert!(both.contains(if m { "is paused" } else { "ownership belongs to the taker" }), "{bits}: {both}");
    let read = b.hook("claude", "pre_tool", "owner", json!({"tool_name":"Read","tool_input":{"file_path":path}}), &[]);
    assert!(read.trim().is_empty(), "{bits}: {read}");
    let veto = context(&b.prompt("vetoer", "borg no: do not hand-edit a migration"));
    assert_eq!(veto.contains("do not hand-edit a migration"), m, "{bits}: {veto}");
    let episodes = b.episodes();
    assert_eq!(episodes.iter().filter(|e| e["kind"] == "veto" && e["session"] == "vetoer").count(), usize::from(l), "{bits}: {episodes:?}");
}

#[test]
fn no_context_and_subagent_events_leave_peer_data_unread() {
    let b = Boxed::new("context");
    b.select(&["messaging"]);
    b.prompt("receiver", "Ready to go");
    b.cli(&["tell", "receiver", "check exactly once"]);
    let dropped = b.hook("omp", "prompt", "receiver", json!({"prompt":"continue","context":false,"budgets":true}), &[]);
    let v: Value = serde_json::from_str(&dropped).unwrap();
    assert!(v["budgets"]["stop_ms"].is_number() && v["hookSpecificOutput"].is_null(), "{dropped}");
    let agent = b.hook("omp", "post_tool", "receiver", json!({"tool_name":"Read","agent_id":"sub"}), &[]);
    assert!(!agent.contains("check exactly once"), "{agent}");
    assert!(b.prompt("receiver", "continue").contains("check exactly once"));
    assert!(!b.prompt("receiver", "continue").contains("check exactly once"));
}

#[test]
fn invalid_policy_and_off_routing_preserve_native_responses() {
    let b = Boxed::new("native");
    b.put("home/.config/borg/evolution.json", r#"{"features":["learning","unknown"]}"#);
    let ag = include_str!("../fixtures/antigravity/prompt.json")
        .replace("{{session}}", "native")
        .replace("{{cwd}}", b.work().to_str().unwrap())
        .replace("{{transcript}}", "");
    assert_eq!(stdout(with_input(&mut b.command(&["hook", "antigravity", "prompt"]), &ag).wait_with_output().unwrap()).trim(), "{}");
    assert!(b.hook("claude", "prompt", "native", json!({"prompt":"continue"}), &[]).is_empty());
    let out = b.hook("omp", "prompt", "native", json!({"prompt":"continue","budgets":true}), &[]);
    assert!(serde_json::from_str::<Value>(&out).unwrap()["budgets"]["stop_ms"].is_number(), "{out}");
    assert_eq!(std::fs::read_dir(b.store()).unwrap().count(), 1, "only the fixture lesson, no automation");
    b.select(&["messaging", "learning"]);
    let out = b.hook("omp", "prompt", "off-route", json!({"prompt":"continue","cwd":b.0,"budgets":true}), &[]);
    assert!(out.is_empty() && !b.state("off-route", "ctx").exists(), "off remains untraced: {out}");
}

#[test]
fn messaging_does_not_consult_an_expert_even_when_the_manifest_and_plan_match() {
    let b = Boxed::new("expert");
    let expert = b.0.join("expert");
    std::fs::create_dir(&expert).unwrap();
    b.put("work/Cargo.toml", "[dependencies]\nflowlib = \"1.0.0\"\n");
    b.put(
        "collectives.json",
        &json!({"default":"off","collectives":[{
            "name":"corp","paths":[b.work()],"share":"local",
            "experts":[{"name":"flowlib","repo":expert,"match":["flowlib"],"drone":true}]
        }]})
        .to_string(),
    );
    b.executable(
        "bin/git",
        r#"#!/bin/sh
if [ "$1" = -C ] && [ "$2" = "$BOX/expert" ]; then touch "$BOX/expert-called"; fi
exec /usr/bin/git "$@"
"#,
    );
    let stop = || b.hook("omp", "stop", "expert", json!({"last_assistant_message":"Use flowlib for the retry loop."}), &[("BORG_PREDICT_MODEL", "off")]);
    b.select(&["messaging"]);
    stop();
    assert!(!b.0.join("expert-called").exists());
    b.select(&["learning"]);
    stop();
    assert!(b.0.join("expert-called").exists(), "the configured dependency is eligible for consultation");
}

#[test]
fn display_tallies_only_when_learning_is_selected() {
    let b = Boxed::new("display");
    let delta = json!({"session_id":"viewer","hook_event_name":"MessageDisplay","message_id":"m1","index":0,"final":true,"delta":"L0a1b2c3d-17: skip\n","cwd":b.work()});
    let shown = || stdout(with_input(&mut b.command(&["hook", "claude", "display"]), &delta.to_string()).wait_with_output().unwrap());
    b.select(&["messaging"]);
    assert!(shown().is_empty());
    assert!(!b.store().join("state/display").exists());
    b.select(&["learning"]);
    assert!(shown().contains("1 answered"));
}

#[test]
fn enabling_learning_catches_the_transcript_up_and_legacy_opt_outs_still_hold() {
    let b = Boxed::new("catchup");
    b.put("transcript.jsonl", &TRANSCRIPT.replace("/home/dev/work/relay", b.work().to_str().unwrap()));
    let stop = |extra| b.hook("claude", "stop", TRANSCRIPT_ID, json!({"transcript_path":b.0.join("transcript.jsonl")}), extra);
    b.select(&["messaging"]);
    stop(&[("BORG_CRITIC", "generic")]);
    assert!(b.episodes().is_empty() && !b.state(TRANSCRIPT_ID, "swept").exists());
    b.select(&["learning"]);
    stop(&[("BORG_CRITIC", "generic"), ("BORG_TRANSCRIPT_CAPTURE", "off")]);
    assert!(b.episodes().is_empty() && !b.state(TRANSCRIPT_ID, "swept").exists());
    for _ in 0..2 {
        stop(&[("BORG_CRITIC", "generic")]);
    }
    let ids: Vec<_> = b.episodes().into_iter().map(|e| e["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(ids, ["7f3c2a10-Ttoolu_01RelayEdit", "7f3c2a10-Ttoolu_01RelayAsk", "7f3c2a10-Ttoolu_01RelayPlace"]);
    b.hook("claude", "prompt", "legacy", json!({"prompt":"borg no: do not spend a model call"}), &[("BORG_LEARN", "off")]);
    assert_eq!(b.episodes().len(), 3);
    b.hook("claude", "prompt", "legacy", json!({"prompt":"borg no: do not spend a model call"}), &[("BORG_VETO", "off")]);
    assert!(b.episodes().iter().all(|e| e["kind"] != "veto"));
}

#[test]
fn switching_off_during_direct_end_learning_keeps_the_episode_for_a_manual_session_run() {
    let b = Boxed::new("direct-end");
    b.select(&["learning"]);
    b.put("reply", LESSON);
    b.put("hold-model", "");
    b.prompt("direct", "borg no: apply jitter rather than a fixed delay");
    assert_eq!(b.episodes().len(), 1);
    end(&b, "direct", &[]);
    until("the direct learn child calling the model", || b.models() == "1\n");
    b.select(&["messaging"]);
    b.put("release", "");
    let lock = b.store().join("lessons.jsonl.lock");
    until("the automatic learning transaction to release its claim", || {
        std::fs::OpenOptions::new().write(true).open(&lock).is_ok_and(|f| f.try_lock().is_ok())
    });
    assert!(!read(b.store().join("lessons.jsonl")).contains("Is the backoff jittered?"));
    let manual = b.command(&["learn", "--session", "direct"]).env("BORG_HOME", b.store()).env("BORG_HARNESS", "claude").output().unwrap();
    assert!(stdout(manual).contains("1 new lessons"));
    assert_eq!(b.models(), "1\nunmarked\n");
    assert!(read(b.store().join("lessons.jsonl")).contains("Is the backoff jittered?"));
}

#[test]
fn git_end_attaches_before_its_marked_learn_child() {
    let b = Boxed::new("git-end");
    b.init_git();
    b.select(&["learning"]);
    b.prompt("landed", "borg no: apply jitter rather than a fixed delay");
    stdout(b.git(&["commit", "-qm", "fix: retry with jitter", "--allow-empty"]));
    b.put("reply", LESSON);
    b.put("hold-model", "");
    end(&b, "landed", &[]);
    until("the learn child after attach", || b.models() == "1\n");
    let note = stdout(b.git(&["notes", "--ref=refs/notes/borg", "show", "HEAD"]));
    assert!(note.contains("session landed"), "{note}");
    b.select(&[]);
    b.put("release", "");
    let lock = b.store().join("lessons.jsonl.lock");
    until("the automatic learning transaction to release its claim", || {
        std::fs::OpenOptions::new().write(true).open(&lock).is_ok_and(|f| f.try_lock().is_ok())
    });
    assert!(!read(b.store().join("lessons.jsonl")).contains("Is the backoff jittered?"));
}

#[test]
fn disabling_learning_between_notes_discovery_and_publication_keeps_manual_attach_available() {
    let b = Boxed::new("notes-discovery");
    b.init_git();
    b.select(&["learning"]);
    b.prompt("landed", "borg no: apply jitter rather than a fixed delay");
    stdout(b.git(&["commit", "-qm", "fix: retry with jitter", "--allow-empty"]));
    b.executable(
        "bin/git",
        r#"#!/bin/sh
if [ "$3" = rev-list ] && [ "${BORG_AUTOMATIC_LEARN-}" = 1 ]; then
    touch "$BOX/discovering"
    while [ -d "$BOX" ] && [ ! -f "$BOX/release" ]; do sleep 0.02; done
fi
exec /usr/bin/git "$@"
"#,
    );
    let args = ["notes", "attach", "--session", "landed", "--then-learn"];
    let mut child = b.command(&args).env("BORG_AUTOMATIC_LEARN", "1").spawn().unwrap();
    until("notes discovering its landed commit", || b.0.join("discovering").exists());
    b.select(&["messaging"]);
    b.put("release", "");
    assert!(child.wait().unwrap().success());
    assert!(!b.git(&["notes", "--ref=refs/notes/borg", "show", "HEAD"]).status.success());
    assert!(b.models().is_empty());
    assert!(b.cli(&args[..4]).contains("1 note(s)"));
    assert!(stdout(b.git(&["notes", "--ref=refs/notes/borg", "show", "HEAD"])).contains("session landed"));
}
