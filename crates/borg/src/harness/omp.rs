//! omp (oh-my-pi): the TS extension `adapters/omp/borg.ts`, compiled in and copied to
//! `~/.omp/agent/extensions/borg.ts` (`$PI_CODING_AGENT_DIR/extensions`). The adapter translates omp's
//! events into borg's canonical ones and back, sends omp's pid, and gives borg the stop's budget
//! (`BUDGETS`, which borg's first answer tells it).
//!
//! On screen the adapter folds borg's text with omp's renderers (borg.ts "on screen"); two of them draw
//! only while one of omp's own settings is on (`RENDERER_SETTINGS`), which `borg doctor` asks omp
//! for: one `omp config get` per setting, O(1) each, cut off at `CONFIG_TIMEOUT`.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::Value;

use super::{Budgets, CONTEXT_GUARD, Caps, DroneWake, Harness, Level, Probe, Run, SubAgent, Transcript, Wiring};

pub const ADAPTER: &str = include_str!("../../assets/adapters/omp/borg.ts");

/// Protocol (omp's): how long omp waits for an extension's handler of any event but `session_shutdown`
/// before it gives up on it (aborting `session_stop`'s signal); no setting changes it. omp 18.13.1's
/// extensions runner (`EXTENSION_HANDLER_TIMEOUT_MS`, 30000), read 2026-10-28.
pub const HANDLER_LIMIT: Duration = Duration::from_secs(30);
/// Protocol (omp's): its limit for a `session_shutdown` handler (`SESSION_SHUTDOWN_HANDLER_TIMEOUT_MS`,
/// 2000, the same runner).
pub const SHUTDOWN_LIMIT: Duration = Duration::from_secs(2);
/// Guard: what the extension keeps of omp's limit for itself (spawning borg, reading its answer,
/// returning it to omp), so borg's answer arrives before omp gives up on the handler.
const STOP_MARGIN: Duration = Duration::from_secs(2);
/// Guard: the same at the session's end, where omp's limit leaves room for less.
const END_MARGIN: Duration = Duration::from_millis(500);

/// What the extension waits for each of borg's answers. Guards: the prompt's and a tool call's end are
/// file appends, cut off at 5 s so a hung borg never holds the engineer's turn; before a tool call borg
/// answers with a stat when nobody steers, cut off at 2 s. Derived: the stop and the end, omp's limits
/// less the margins.
pub const BUDGETS: Budgets = Budgets {
    prompt: Duration::from_secs(5),
    pre_tool: Duration::from_secs(2),
    post_tool: Duration::from_secs(5),
    stop: HANDLER_LIMIT.saturating_sub(STOP_MARGIN),
    end: SHUTDOWN_LIMIT.saturating_sub(END_MARGIN),
};

pub struct Omp;

impl Harness for Omp {
    fn name(&self) -> &'static str {
        "omp"
    }

    fn caps(&self) -> Caps {
        Caps {
            prompt_context: true,
            tool_context: true,
            // The channels exist (borg.ts); turning these on waits for an evaluation.
            early_delivery: false,
            question_dialog: false,
            transcript: Transcript::None,
            deny_capture: true,
            sends_pid: true,
            // The adapter names it too (`BORG_STOP_BUDGET_MS`), as borg's answer told it.
            stop_budget: Some(BUDGETS.stop),
            // omp injects a tool_result's additionalContext whole, as one developer message (18.13.1,
            // packages/agent/src/tool-context.ts), and before_agent_start's message whole: no limit.
            context_chars: CONTEXT_GUARD,
            session_env: Some("PI_SESSION_ID"),
            pid_env: None,
            drone_wake: DroneWake::Plugin,
            // borg.ts's renderers ("on screen"): the wake card's on every omp, the reply fold and the
            // refusal row behind omp's own settings (`RENDERER_SETTINGS`, which doctor reports).
            answer_fold: super::AnswerFold::Adapter,
            declaration_fence: false,
        }
    }

    fn wiring(&self) -> Wiring {
        Wiring::AdapterFile { source: ADAPTER }
    }

    fn budgets(&self) -> Option<Budgets> {
        Some(BUDGETS)
    }

    fn target(&self, home: &Path, var: &dyn Fn(&str) -> Option<PathBuf>) -> PathBuf {
        var("PI_CODING_AGENT_DIR").unwrap_or_else(|| home.join(".omp/agent")).join("extensions/borg.ts")
    }

    fn probe(&self) -> Probe {
        Probe { cli: "omp", tested: " (adapter tested with 18.8.5, 18.10.4, 18.15.0 and 19.7.0; a tool call's context needs 18.4.4 or newer)" }
    }

    /// Which of omp's renderer settings are on for the agent dir borg's adapter is installed in (the
    /// target's `extensions/..`), as omp itself answers `omp config get` there; only once the adapter is
    /// installed. Notes, never a failure: an off setting is omp's default.
    fn checks(&self, target: &Path) -> Vec<(Level, String)> {
        let Some(agent) = target.parent().and_then(Path::parent).filter(|_| target.is_file()) else { return Vec::new() };
        RENDERER_SETTINGS.iter().map(|s| s.check(setting(Path::new("omp"), agent, s.key, CONFIG_TIMEOUT))).collect()
    }

    /// Each session's task agents (`$PI_CODING_AGENT_DIR/sessions`, else `home/.omp/agent/sessions`).
    fn sub_runs(&self, home: &Path, session: Option<&str>, since: Option<i64>) -> Vec<Run> {
        session_runs(&sessions(home), session, since)
    }

    /// `<sessions>/<slug>/<ts>_<session>.jsonl` ([`session_file`]).
    fn session_log(&self, home: &Path, session: &str, _input: &Value) -> Option<PathBuf> {
        session_file(&sessions(home), session)
    }
}

// ---------------------------------------------------------------- renderer settings

/// One of omp's settings an extension's renderer draws behind: off by default, and no extension can
/// switch it on (omp's settings.ts, `extensionRenderers.*`).
struct RendererSetting {
    key: &'static str,
    /// Protocol (omp's): the first release with the setting and its API, read in omp's source at the tag.
    since: &'static str,
    /// What the screen shows while it is on, and while it is off.
    on: &'static str,
    off: &'static str,
}

/// The settings borg.ts's renderers need: the reply fold (`registerAssistantTextRenderer`, v18.14.0)
/// and the refusal row (`registerTranscriptPresenter`, v18.17.0). The wake card's renderer needs none.
const RENDERER_SETTINGS: [RendererSetting; 2] = [
    RendererSetting {
        key: "extensionRenderers.assistantText",
        since: "18.14.0",
        on: "the agent's declaration lines fold into one borg row",
        off: "the agent's declaration lines show as written",
    },
    RendererSetting {
        key: "extensionRenderers.transcriptPresenters",
        since: "18.17.0",
        on: "a tool call borg refused shows as one row",
        off: "a tool call borg refused shows as omp's full error card",
    },
];

/// Guard: how long doctor waits for one `omp config get` (about 0.2 s measured on omp 19.7.0), so a
/// hung omp never holds `borg doctor`.
const CONFIG_TIMEOUT: Duration = Duration::from_secs(3);

impl RendererSetting {
    /// Doctor's note on what omp answered for this setting.
    fn check(&self, got: Result<bool, SettingError>) -> (Level, String) {
        let RendererSetting { key, since, on, off } = self;
        let note = match got {
            Ok(true) => format!("omp: {key} is on: {on}"),
            Ok(false) => format!("omp: {key} is off (omp's default), so {off}; `omp config set {key} true` turns it on (an extension cannot)"),
            Err(SettingError::Unknown) => format!("omp: this omp has no {key} (omp {since} or newer), so {off}"),
            Err(e) => format!("omp: could not ask omp for {key} ({e}); {off} unless it is on"),
        };
        (Level::Ok, note)
    }
}

/// Why omp did not say a setting's value.
#[derive(Debug, thiserror::Error)]
enum SettingError {
    #[error("cannot run omp: {0}")]
    Spawn(#[source] std::io::Error),
    #[error("no answer within {ms} ms")]
    NoAnswer { ms: u128 },
    /// An omp older than the setting: `Unknown setting: <key>`, exit 1 (omp's config-cli.ts).
    #[error("this omp has no such setting")]
    Unknown,
    #[error("omp config get exited with {0}")]
    Failed(ExitStatus),
    #[error("unreadable answer: {0}")]
    Parse(#[source] serde_json::Error),
}

/// `omp config get <key> --json`'s answer (`{key, value, type, description}`): its value, the rest skipped.
#[derive(Deserialize)]
struct Got {
    value: bool,
}

/// The value omp's `cli` gives `key` for the agent dir `agent` (`PI_CODING_AGENT_DIR`), within `within`.
fn setting(cli: &Path, agent: &Path, key: &str, within: Duration) -> Result<bool, SettingError> {
    let child = Command::new(cli)
        .args(["config", "get", key, "--json"])
        .env("PI_CODING_AGENT_DIR", agent)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(SettingError::Spawn)?;
    let (status, out) = exited(child, within)?;
    if status.success() {
        return serde_json::from_slice::<Got>(&out.stdout).map(|g| g.value).map_err(SettingError::Parse);
    }
    let unknown = String::from_utf8_lossy(&out.stderr).contains("Unknown setting");
    Err(if unknown { SettingError::Unknown } else { SettingError::Failed(status) })
}

/// `child`'s exit and output once it exits within `within` (its few hundred bytes fit the pipes), else
/// it is killed. Polled every 20 ms.
fn exited(mut child: Child, within: Duration) -> Result<(ExitStatus, std::process::Output), SettingError> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(SettingError::Spawn)? {
            return Ok((status, child.wait_with_output().map_err(SettingError::Spawn)?));
        }
        if start.elapsed() >= within {
            let _ = child.kill();
            let _ = child.wait();
            return Err(SettingError::NoAnswer { ms: within.as_millis() });
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

// ---------------------------------------------------------------- transcripts

/// Where omp keeps its sessions, `<sessions>/<slug>/<ts>_<id>.jsonl`: `$PI_CODING_AGENT_DIR/sessions`,
/// else `home/.omp/agent/sessions`.
pub fn sessions(home: &Path) -> PathBuf {
    super::env_dir("PI_CODING_AGENT_DIR").unwrap_or_else(|| home.join(".omp/agent")).join("sessions")
}

/// Main session `id`'s file under `sessions`: a `<slug>/<ts>_<id>.jsonl` whose session record names `id`.
pub fn session_file(sessions: &Path, id: &str) -> Option<PathBuf> {
    let suffix = format!("_{id}.jsonl");
    let named = |f: &PathBuf| f.file_name().is_some_and(|n| n.to_string_lossy().ends_with(&suffix));
    // The session record is among the header lines: a few lines read per candidate.
    let records = |f: &PathBuf| session_record(f).is_some_and(|v| v["id"] == id);
    read_dir(sessions).into_iter().filter(|p| p.is_dir()).flat_map(|slug| read_dir(&slug)).filter(|f| f.is_file() && named(f)).find(records)
}

// ---------------------------------------------------------------- sub-agent sessions

/// One run per main session that has sub-agents, oldest first: of `session` only when given, from
/// sessions that started at or after `since`. A main session is `<slug>/<ts>_<id>.jsonl`, its
/// sub-agents' sessions `<slug>/<ts>_<id>/<Task>.jsonl` (theirs nested one directory deeper, named
/// `<Task>.<Sub>.jsonl`).
pub fn session_runs(sessions: &Path, session: Option<&str>, since: Option<i64>) -> Vec<Run> {
    let mut runs = Vec::new();
    for slug in read_dir(sessions).into_iter().filter(|p| p.is_dir()) {
        for dir in read_dir(&slug).into_iter().filter(|p| p.is_dir()) {
            let name = dir.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let suffix = name.split_once('_').map_or(name.as_str(), |x| x.1);
            // The dir name's suffix picks the candidates, so session end reads one main file, not all.
            if session.is_some_and(|s| s != suffix) {
                continue;
            }
            // The main file's session record names the id the adapter passes, and confirms it.
            let main = read_lines(&dir.with_extension("jsonl"));
            let id = main.iter().find(|v| v["type"] == "session").and_then(|v| v["id"].as_str()).map_or_else(|| suffix.to_string(), String::from);
            if session.is_some_and(|s| s != id) {
                continue;
            }
            let mut agents: Vec<SubAgent> = jsonl_under(&dir).iter().map(|f| sub_agent(f)).collect();
            if agents.is_empty() {
                continue;
            }
            agents.sort_by_key(|a| a.started);
            let title = main.iter().find_map(|v| (v["type"] == "title").then(|| v["title"].as_str()).flatten()).unwrap_or_default().to_string();
            let started = main.iter().find(|v| v["type"] == "session").map_or(agents[0].started, |v| ts(&v["timestamp"]));
            if since.is_none_or(|s| started >= s) {
                runs.push(Run { id: name, session: id, name: title, started, agents, loose: false });
            }
        }
    }
    runs.sort_by_key(|r| r.started);
    runs
}

fn read_dir(p: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(p).into_iter().flatten().filter_map(|e| e.ok().map(|e| e.path())).collect();
    v.sort();
    v
}

/// An omp session file's session record: among its header records, before the first entry of the
/// session's tree (an entry names its `parentId`). omp writes a `title` record before it once a
/// session has a title, so it need not be the first line.
pub fn session_record(p: &Path) -> Option<Value> {
    use std::io::BufRead;
    let lines = std::io::BufReader::new(std::fs::File::open(p).ok()?).lines().map_while(Result::ok);
    let records = lines.filter_map(|l| serde_json::from_str::<Value>(&l).ok());
    records.take_while(|v| v.get("parentId").is_none()).find(|v| v["type"] == "session")
}

fn read_lines(p: &Path) -> Vec<Value> {
    std::fs::read_to_string(p).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// The `*.jsonl` files under `dir`, at any depth.
fn jsonl_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in read_dir(dir) {
        if p.is_dir() {
            out.extend(jsonl_under(&p));
        } else if p.extension().is_some_and(|x| x == "jsonl") {
            out.push(p);
        }
    }
    out
}

fn ts(v: &Value) -> i64 {
    v.as_str().map_or(0, borg_trace::parse_ts)
}

/// One sub-agent's session file: its label is the file's stem, its kind and prompt `session_init`'s
/// `agent` and `task`, its work every tool call's arguments and its text, its output what it
/// yielded ([`yielded`]).
fn sub_agent(path: &Path) -> SubAgent {
    let label = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut a = SubAgent { label, ..Default::default() };
    let mut accepted = Vec::new();
    let mut called = Vec::new();
    for v in read_lines(path) {
        match v["type"].as_str() {
            Some("session") if a.cwd.is_empty() => {
                a.cwd = v["cwd"].as_str().unwrap_or_default().to_string();
                a.started = ts(&v["timestamp"]);
            }
            Some("session_init") => {
                a.kind = v["agent"].as_str().unwrap_or_default().to_string();
                a.prompt = v["task"].as_str().unwrap_or_default().to_string();
                a.started = ts(&v["timestamp"]).max(a.started);
            }
            Some("message") => message(&mut a, &mut called, &mut accepted, &v["message"]),
            _ => {}
        }
    }
    // A transcript without results (an older omp) has its calls; a call wraps its data in `result`.
    let unwrap = |c: Value| match c.get("result") {
        Some(r) if r.is_object() => r.clone(),
        _ => c,
    };
    a.output = yielded(if accepted.is_empty() { called.into_iter().map(unwrap).collect() } else { accepted });
    a
}

/// One message of a sub-agent's session: an assistant's tool calls and texts are its work (its
/// `yield` calls kept in `called`), a `yield` result omp accepted goes to `accepted` (a call that
/// failed its schema is retried, and only the retry counts).
fn message(a: &mut SubAgent, called: &mut Vec<Value>, accepted: &mut Vec<Value>, m: &Value) {
    match m["role"].as_str() {
        Some("assistant") => {
            for b in m["content"].as_array().into_iter().flatten() {
                match b["type"].as_str() {
                    Some("toolCall") if b["name"] == "yield" => called.push(b["arguments"].clone()),
                    Some("toolCall") => a.called(&b["arguments"]),
                    Some("text") => a.said(b["text"].as_str().unwrap_or_default()),
                    _ => {}
                }
            }
        }
        Some("toolResult") if m["toolName"] == "yield" && m["isError"] != true && m["details"]["status"] == "success" => {
            accepted.extend(m["details"].as_object().map(|d| Value::Object(d.clone())));
        }
        _ => {}
    }
}

/// One output from an agent's yields (`{type?, data}` each): a reviewer yields its findings one call
/// each (`type: ["findings"]`), as one array, or inside one object (`{overall_correctness,
/// explanation, findings}`); every finding is gathered into the last object's `findings`. Any other
/// agent's output is its last data.
fn yielded(calls: Vec<Value>) -> Option<Value> {
    let mut findings: Vec<Value> = Vec::new();
    let mut last: Option<Value> = None;
    for c in calls {
        let data = c.get("data").cloned().unwrap_or(Value::Null);
        let typed = c["type"].as_array().is_some_and(|t| t.iter().any(|x| x == "findings"));
        match data {
            Value::Array(items) if typed => findings.extend(items),
            Value::Object(_) if typed || data.get("title").is_some() && data.get("findings").is_none() => findings.push(data),
            Value::Object(mut o) => {
                findings.extend(o.remove("findings").and_then(|f| f.as_array().cloned()).unwrap_or_default());
                last = Some(Value::Object(o));
            }
            Value::Null => {}
            d => last = Some(d),
        }
    }
    if findings.is_empty() {
        return last;
    }
    let mut out = match last {
        Some(Value::Object(o)) => o,
        _ => serde_json::Map::new(),
    };
    out.insert("findings".into(), Value::Array(findings));
    Some(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An executable `omp` stand-in in a new `dir` running `body` (sh); [`ask`] tries a busy one (another
    /// test's fork holding it open for writing) again.
    fn fake_omp(dir: &Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::create_dir_all(dir).unwrap();
        let p = dir.join("omp");
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    fn ask(cli: &Path, agent: &Path, within: Duration) -> Result<bool, SettingError> {
        for _ in 0..50 {
            match setting(cli, agent, "extensionRenderers.assistantText", within) {
                Err(SettingError::Spawn(e)) if e.raw_os_error() == Some(libc::ETXTBSY) => std::thread::sleep(Duration::from_millis(20)),
                got => return got,
            }
        }
        panic!("the fake stayed busy")
    }

    #[test]
    fn doctor_reads_a_renderer_setting_as_omp_answers_it_for_the_installed_agent_dir() {
        let root = std::env::temp_dir().join(format!("borg-omp-setting-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let agent = root.join("agent");
        // omp 19.7.0's answer, for exactly these arguments and this agent dir.
        let answer = r#"{"key": "extensionRenderers.assistantText", "value": true, "type": "boolean", "description": "Let extensions change how assistant replies are drawn"}"#;
        let cli = fake_omp(
            &root,
            &format!(
                "[ \"$*\" = 'config get extensionRenderers.assistantText --json' ] && [ \"$PI_CODING_AGENT_DIR\" = '{}' ] && echo '{answer}' && exit 0\necho '{{\"value\": false}}'",
                agent.display()
            ),
        );
        assert!(ask(&cli, &agent, CONFIG_TIMEOUT).unwrap(), "the agent dir and the key reach omp");
        assert!(!ask(&cli, &root, CONFIG_TIMEOUT).unwrap(), "another agent dir, another answer");
        // An omp older than the setting (omp's config-cli.ts: stderr, exit 1).
        let old = fake_omp(
            &root.join("old"),
            "echo 'Unknown setting: extensionRenderers.assistantText' >&2\necho \"\nRun 'omp config list' to see available keys\" >&2\nexit 1",
        );
        assert!(matches!(ask(&old, &agent, CONFIG_TIMEOUT), Err(SettingError::Unknown)));
        let broken = fake_omp(&root.join("broken"), "echo 'segfault' >&2\nexit 2");
        assert!(matches!(ask(&broken, &agent, CONFIG_TIMEOUT), Err(SettingError::Failed(_))));
        let garbled = fake_omp(&root.join("garbled"), "echo '{\"value\": \"yes\"}'");
        assert!(matches!(ask(&garbled, &agent, CONFIG_TIMEOUT), Err(SettingError::Parse(_))), "a value that is no boolean is no answer");
        let hung = fake_omp(&root.join("hung"), "exec sleep 30");
        let t0 = Instant::now();
        assert!(matches!(ask(&hung, &agent, Duration::from_millis(200)), Err(SettingError::NoAnswer { ms: 200 })));
        assert!(t0.elapsed() < Duration::from_secs(5), "a hung omp is cut off");
        assert!(matches!(ask(&root.join("missing/omp"), &agent, CONFIG_TIMEOUT), Err(SettingError::Spawn(_))));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn doctor_notes_each_renderer_setting_never_as_a_failure_and_says_what_the_screen_shows() {
        let [text, presenter] = &RENDERER_SETTINGS;
        assert_eq!(
            text.check(Ok(true)),
            (Level::Ok, "omp: extensionRenderers.assistantText is on: the agent's declaration lines fold into one borg row".into())
        );
        assert_eq!(
            text.check(Ok(false)).1,
            "omp: extensionRenderers.assistantText is off (omp's default), so the agent's declaration lines show as written; `omp config set extensionRenderers.assistantText true` turns it on (an extension cannot)"
        );
        assert_eq!(
            presenter.check(Err(SettingError::Unknown)).1,
            "omp: this omp has no extensionRenderers.transcriptPresenters (omp 18.17.0 or newer), so a tool call borg refused shows as omp's full error card"
        );
        let (level, note) = presenter.check(Err(SettingError::NoAnswer { ms: 3000 }));
        assert_eq!(
            (level, note.as_str()),
            (
                Level::Ok,
                "omp: could not ask omp for extensionRenderers.transcriptPresenters (no answer within 3000 ms); a tool call borg refused shows as omp's full error card unless it is on"
            )
        );
        // Nothing to say where the adapter is not installed: omp is never asked.
        let absent = std::env::temp_dir().join(format!("borg-omp-none-{}/extensions/borg.ts", std::process::id()));
        assert_eq!(Omp.checks(&absent), Vec::<(Level, String)>::new());
    }

    #[test]
    fn a_sessions_task_agents_are_one_run_nested_ones_included() {
        let sessions = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/review_fix/omp/sessions"));
        let runs = session_runs(sessions, Some("01a0a00d-0000-7000-8000-000000000002"), None);
        assert_eq!(runs.len(), 1);
        let r = &runs[0];
        assert_eq!(
            (r.id.as_str(), r.started),
            ("2026-09-15T08-00-00-000Z_01a0a00d-0000-7000-8000-000000000002", borg_trace::parse_ts("2026-09-15T08:00:00.000Z"))
        );
        let rows: Vec<(&str, &str, &str)> = r.agents.iter().map(|a| (a.label.as_str(), a.kind.as_str(), a.prompt.as_str())).collect();
        assert_eq!(
            rows,
            [("FinalReview.Scout", "scout", "Find the client code."), ("FinalReview", "reviewer", "Review the network client.")],
            "in start order"
        );
        assert_eq!(r.agents[0].output, Some(serde_json::json!({"summary": "client in src/net"})), "another agent's output is its last data");
        assert!(session_runs(sessions, None, Some(borg_trace::parse_ts("2026-09-15T00:00:00Z"))).len() == 1, "since");
    }

    #[test]
    fn one_session_reads_only_the_main_file_its_dir_name_points_to() {
        let root = std::env::temp_dir().join(format!("borg-omp-suffix-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let slug = root.join("-w-app");
        // `T1_aaa`'s main file claims `bbb`: a dir whose suffix is not the session is never read.
        for (dir, id) in [("T1_aaa", "bbb"), ("T2_bbb", "bbb")] {
            std::fs::create_dir_all(slug.join(dir)).unwrap();
            let rec = serde_json::json!({"type": "session", "id": id, "timestamp": "2026-09-15T08:00:00.000Z", "cwd": "/w/app"});
            std::fs::write(slug.join(format!("{dir}.jsonl")), format!("{rec}\n")).unwrap();
            std::fs::write(slug.join(dir).join("Build.jsonl"), format!("{rec}\n")).unwrap();
        }
        let ids = |s: &str| session_runs(&root, Some(s), None).into_iter().map(|r| r.id).collect::<Vec<_>>();
        assert_eq!(ids("bbb"), ["T2_bbb"]);
        assert!(ids("aaa").is_empty(), "the main file confirms the id");
        assert_eq!(session_runs(&root, None, None).len(), 2, "a full scan reads every one");
        let _ = std::fs::remove_dir_all(root);
    }

    /// omp (18.14+) writes a `title` record before the session record once a session has a title:
    /// the session's transcript is still found, so the turn-end, session-end and idle sweeps read it.
    #[test]
    fn a_titled_session_file_is_found_by_its_session_record() {
        let root = std::env::temp_dir().join(format!("borg-omp-title-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let slug = root.join("-w-app");
        std::fs::create_dir_all(&slug).unwrap();
        let id = "01a1a0b8-4278-7400-b3df-ccfbc05cfc17";
        let file = slug.join(format!("2026-11-03T09-23-12-632Z_{id}.jsonl"));
        let lines = [
            serde_json::json!({"type": "title", "v": 1, "title": "Port it", "source": "auto", "pad": "    "}),
            serde_json::json!({"type": "session", "version": 3, "id": id, "timestamp": "2026-11-03T09:23:12.632Z", "cwd": "/w/app"}),
            serde_json::json!({"type": "model_change", "id": "bf8d7273", "parentId": null}),
        ];
        std::fs::write(&file, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
        assert_eq!(session_file(&root, id), Some(file.clone()));
        assert_eq!(session_record(&file).unwrap()["cwd"], "/w/app");
        // A session record past the first tree entry is no header: not this file's record.
        let late = slug.join("2026-11-03T10-00-00-000Z_late.jsonl");
        let rec = serde_json::json!({"type": "session", "id": "late"});
        std::fs::write(&late, format!("{}\n{rec}\n", lines[2])).unwrap();
        assert_eq!(session_file(&root, "late"), None);
        let _ = std::fs::remove_dir_all(root);
    }
}
