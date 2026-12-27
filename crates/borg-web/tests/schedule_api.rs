//! `/api/schedule` and the change stream's `schedule` view, in process, over a machine in a temporary home:
//! real processes as jobs, a queue in the scheduler's own format, and drones of two collectives.

// Not production code: tests, benches and examples may unwrap, expect and panic (docs/design/errors.md).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable)]

use std::io::Read as _;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, BodyDataStream};
use axum::http::{Request, StatusCode};
use borg::collective::Share;
use borg::schedule::Monitor;
use borg::schedule::bench::fixture::{self, Job};
use borg::{evolution, learn, presence};
use borg_web::{App, Mind, router};
use futures_util::StreamExt as _;
use serde_json::{Value, json};
use tower::ServiceExt as _;

/// In an argument, a directory and a variable of every job here.
const MARKER: &str = "hunter2";
const STATE: &str = ".local/state/borg/schedule";
const POLICY: &str = ".config/borg/evolution.json";

struct Machine {
    root: PathBuf,
    app: Arc<App>,
    /// Ends the event streams when it goes.
    _stop: tokio::sync::watch::Sender<bool>,
    jobs: Vec<Child>,
}

impl Drop for Machine {
    fn drop(&mut self) {
        for job in &mut self.jobs {
            drop(job.stdin.take());
            let _ = job.wait();
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Machine {
    /// Two collectives, `corp` and `mine`, and no scheduler state yet.
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!("borg-web-schedule-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for dir in [STATE, ".config/borg", "corp", "mine"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        let (stopping, stop) = tokio::sync::watch::channel(false);
        let minds = ["corp", "mine"].map(|name| Mind { name: name.into(), home: root.join(name), share: Share::Local }).into();
        let schedule = Monitor::new(Some(root.clone()));
        let app = Arc::new(App { minds, first: "corp".into(), cwd: String::new(), stop, ranking: Default::default(), schedule });
        Self { root, app, _stop: stopping, jobs: Vec::new() }
    }

    fn write(&self, file: &str, text: &str) {
        std::fs::write(self.root.join(file), text).unwrap();
    }

    fn finished(&self, lines: &[Value]) {
        self.write(&format!("{STATE}/jobs.jsonl"), &lines.iter().map(|line| format!("{line}\n")).collect::<String>());
    }

    fn drone(&self, collective: &str, session: &str, repo: &str) {
        let event = json!({"session_id": session, "cwd": format!("/work/{repo}"), "prompt": "go"});
        let home = self.root.join(collective);
        presence::touch((&home, collective), ("claude", "prompt"), &event, learn::now_ms(), evolution::Features::default()).unwrap();
    }

    /// A process that looks like a `borg schedule run` of `session`: the shell runs the script it finds under
    /// the name `schedule`, which waits until the job is dropped.
    fn start(&mut self, session: &str) {
        // In a repository `toolbox`, as far as borg looks for one.
        let repo = self.root.join(MARKER).join("toolbox");
        let dir = repo.join("workshop");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("schedule"), "echo\nread x\n").unwrap();
        let program = dir.join("cargo");
        let mut child = Command::new("/bin/sh")
            .args(["schedule", "run", "--"])
            .arg(program)
            .args(["test", "--token", MARKER])
            .env_clear()
            .envs([("CLAUDE_CODE_SESSION_ID", session), ("SECRET", MARKER)])
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        // It runs once it wrote its line: before that the pid may still show this test's own arguments.
        child.stdout.as_mut().unwrap().read_exact(&mut [0]).unwrap();
        self.jobs.push(child);
    }

    /// The queue holds the first `n` jobs, all but the last one running.
    fn queue(&self, n: usize) {
        let jobs: Vec<_> = self.jobs[..n].iter().enumerate().map(|(i, job)| Job { pid: job.id(), label: Some("api"), running: i + 1 < n }).collect();
        fixture::queue(&self.root, &jobs).unwrap();
    }

    async fn get(&self, query: &str) -> (StatusCode, String) {
        get(&self.app, query, "127.0.0.1:7979").await
    }

    async fn view(&self) -> Value {
        let (status, body) = self.get("").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        serde_json::from_str(&body).unwrap()
    }
}

async fn get(app: &Arc<App>, query: &str, host: &str) -> (StatusCode, String) {
    let request = Request::get(format!("/api/schedule{query}")).header("host", host).body(Body::empty()).unwrap();
    let response = router(app.clone()).oneshot(request).await.unwrap();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), 1 << 24).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

fn now() -> u64 {
    u64::try_from(learn::now_ms()).unwrap()
}

#[tokio::test]
async fn jobs_of_every_collective_show_their_own_drone_and_nothing_private() {
    let mut m = Machine::new("drones");
    // The same repo and harness in both collectives, and a second drone in one of them.
    for (collective, session, repo) in [("corp", "s-1", "widgets"), ("corp", "s-2", "widgets"), ("mine", "s-3", "gadgets")] {
        m.drone(collective, session, repo);
    }
    let sessions = ["s-3", "s-2", "s-gone", "s-1"];
    sessions.iter().for_each(|session| m.start(session));
    m.queue(4);
    let end = |session: &str, ms: u64| json!({"v":1, "ms":ms, "session":session, "harness":"claude", "repo":"widgets", "program":"sh", "exit":0, "outcome":"finished"});
    m.finished(&[end("s-3", now() - 3_000), end("s-gone", now() - 2_000), end("s-2", now() - 1_000)]);

    let (status, body) = m.get("").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let view: Value = serde_json::from_str(&body).unwrap();
    // What `borg top` calls them.
    let names: Vec<String> = [("corp", "s-1"), ("corp", "s-2"), ("mine", "s-3")]
        .map(|(collective, session)| {
            let drones = borg::top::drones(&m.root.join(collective), false, learn::now_ms());
            drones.iter().find(|d| d.p.session == session).unwrap().unowned()
        })
        .into();
    assert!(names[0] != names[1] && names[2].starts_with("gadgets"), "{names:?}");
    let jobs = view["queue"]["jobs"].as_array().unwrap();
    let drones: Vec<_> = jobs.iter().map(|job| job["drone"].as_str()).collect();
    assert_eq!(drones, [Some(names[2].as_str()), Some(names[1].as_str()), None, Some(names[0].as_str())], "{view}");
    assert_eq!(jobs.iter().map(|job| job["session"].as_str().unwrap()).collect::<Vec<_>>(), sessions);
    for job in jobs {
        assert_eq!((&job["command"], &job["dir"], &job["label"]), (&json!("cargo test --token [REDACTED]"), &json!("workshop"), &json!("api")));
        assert_eq!((&job["repo"], &job["harness"], &job["cpu"], &job["memory_mib"]), (&json!("toolbox"), &json!("claude"), &json!(1), &json!(16)));
        assert!(job["queued_ms"].as_u64().is_some_and(|ms| ms <= now()), "{job}");
    }
    assert_eq!((&jobs[3]["phase"], &jobs[3]["started_ms"], &jobs[3]["reserved"]), (&json!("waiting"), &Value::Null, &Value::Null));
    assert_eq!(view["queue"]["reserved"], json!({"cpu":3, "cpu_ids":[0, 1, 2], "memory_mib":48}));
    let used: Vec<_> = jobs[..3].iter().map(|job| &job["used"]).collect();
    if cfg!(target_os = "macos") {
        // Each process says what memory it has. How busy it is takes a second look.
        let each: Vec<_> = used.iter().map(|used| used["memory_mib"].as_u64().unwrap()).collect();
        assert!(each.iter().all(|&mib| mib > 0) && used.iter().all(|used| used.get("cpu_milli").is_none()), "{view}");
        assert_eq!(view["queue"]["used"], json!({"memory_mib": each.iter().sum::<u64>()}));
    } else {
        // These jobs have no cgroup, so nobody knows what they use: absent, not 0, in the total too.
        assert_eq!((used, &view["queue"]["used"]), (vec![&json!({}); 3], &json!({})));
    }
    assert_eq!(jobs[3].get("used"), None, "a waiting job uses nothing");
    assert!(view["now_ms"].as_u64().is_some_and(|ms| ms <= now() && ms >= jobs[0]["queued_ms"].as_u64().unwrap()), "{view}");
    let past: Vec<_> = view["history"]["jobs"].as_array().unwrap().iter().map(|job| job["drone"].as_str()).collect();
    assert_eq!(past, [Some(names[1].as_str()), None, Some(names[2].as_str())], "newest first");

    let root = m.root.to_str().unwrap();
    for private in [MARKER, root, "SECRET", "Ann"] {
        assert!(!body.contains(private), "{private}: {body}");
    }
}

#[tokio::test]
async fn a_bad_time_is_refused_and_a_missing_one_means_the_last_day() {
    let m = Machine::new("range");
    let (day, now) = (86_400_000, now());
    m.finished(&[1, 2, 3].map(|i| json!({"v":1, "ms":now - day * (3 - i) - 60_000, "ticket":i, "outcome":"finished"})));
    let tickets = |body: &str| -> Vec<u64> {
        let view: Value = serde_json::from_str(body).unwrap();
        view["history"]["jobs"].as_array().unwrap().iter().map(|job| job["ticket"].as_u64().unwrap()).collect()
    };
    for (query, seen) in [
        (String::new(), vec![3]),
        (format!("?from={}&to={now}", now - 30 * day), vec![3, 2, 1]),
        (format!("?to={}", now - day), vec![2]),
        (format!("?from={}", now - 2 * day), vec![3, 2]),
    ] {
        let (status, body) = m.get(&query).await;
        assert_eq!((status, tickets(&body)), (StatusCode::OK, seen), "{query}");
    }
    let spans = format!("?from={}&to={now}", now - 30 * day - 1);
    for (query, why) in [
        ("?from=yesterday", "from"),
        ("?from=", "from"),
        ("?to=-1", "to"),
        ("?from=1.5", "from"),
        ("?from=2&to=1", "before"),
        ("?from=1&to=1", "before"),
        ("?from=99999999999999998&to=99999999999999999", "at most"),
        ("?from=1&from=2", "from"),
        ("?form=1", "form"),
        ("?c=corp", "`c`"),
        (spans.as_str(), "30 days"),
    ] {
        let (status, body) = m.get(query).await;
        assert!(status == StatusCode::BAD_REQUEST && body.contains(why), "{query}: {status} {body}");
    }
}

/// The full command of a live job is in the answer and has to end with the job. The other views hold what can be erased.
#[tokio::test]
async fn no_browser_keeps_an_answer_on_its_disk() {
    let m = Machine::new("cache");
    let views = ["lessons", "memory", "messages", "feed", "drones", "queen", "handoffs", "learning", "select", "ranking", "mesh", "stats", "collectives"];
    for view in ["schedule", "schedule?from=1&to=2", "schedule?to=x"].into_iter().chain(views) {
        let request = Request::get(format!("/api/{view}")).header("host", "127.0.0.1").body(Body::empty()).unwrap();
        let response = router(m.app.clone()).oneshot(request).await.unwrap();
        assert_ne!(response.status(), StatusCode::NOT_FOUND, "{view}");
        assert_eq!(response.headers().get("cache-control").map(|value| value.as_bytes()), Some(&b"no-store"[..]), "{view}");
    }
}

#[tokio::test]
async fn only_a_loopback_host_is_answered() {
    let m = Machine::new("host");
    for (host, status) in
        [("127.0.0.1:7979", StatusCode::OK), ("localhost", StatusCode::OK), ("evil.example:7979", StatusCode::FORBIDDEN), ("", StatusCode::FORBIDDEN)]
    {
        let (got, body) = get(&m.app, "", host).await;
        assert_eq!(got, status, "{host}");
        assert_eq!(body.contains("queue"), status == StatusCode::OK, "{host}: {body}");
    }
}

#[tokio::test]
async fn the_page_can_tell_the_states_apart() {
    let mut m = Machine::new("states");
    let state = |view: &Value| (view["scheduling"].clone(), view["queue"]["state"].clone(), view["history"]["state"].clone());
    let is = |scheduling: &str, queue: &str, history: &str| (json!(scheduling), json!(queue), json!(history));
    m.write(POLICY, r#"{"features":["scheduling"]}"#);
    assert_eq!(state(&m.view().await), is("on", "ok", "empty"));
    m.finished(&[json!({"v":1, "ms":5, "outcome":"finished"})]);
    m.start("s-1");
    m.queue(1);
    let view = m.view().await;
    assert_eq!((state(&view), &view["history"]["since_ms"]), (is("on", "ok", "ok"), &json!(5)));
    m.write(POLICY, r#"{"features":["learning"]}"#);
    let off = m.view().await;
    assert_eq!((state(&off), off["queue"]["jobs"].as_array().unwrap().len()), (is("off", "ok", "ok"), 1));
    let journal = m.root.join(STATE).join("jobs.jsonl");
    std::fs::remove_file(&journal).unwrap();
    std::fs::create_dir(&journal).unwrap();
    let view = m.view().await;
    assert_eq!((state(&view), view["queue"]["jobs"].as_array().unwrap().len()), (is("off", "ok", "unreadable"), 1));
    std::fs::remove_dir(&journal).unwrap();
    m.finished(&[json!({"v":1, "ms":5, "outcome":"finished"})]);
    m.write(&format!("{STATE}/queue.json"), "{}");
    let damaged = m.view().await;
    assert_eq!((state(&damaged), &damaged["queue"]["reason"]), (is("off", "unreadable", "ok"), &json!("damaged")));
}

/// The page in a sandbox: the queue is in memory it does not see.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_queue_out_of_reach_is_not_a_damaged_one() {
    let m = Machine::new("reach");
    let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap();
    let memory = json!({"device":1, "root":1, "user":1, "folder":"0".repeat(32)});
    m.write(&format!("{STATE}/queue.json"), &json!({"version":"in memory", "boot":boot.trim(), "next":1, "memory":memory}).to_string());
    assert_eq!(m.view().await["queue"], json!({"state":"unreadable", "reason":"unreachable"}));
}

/// The next change event of the stream; None when `wait` passes on the paused clock without one.
async fn change(stream: &mut BodyDataStream, wait: Duration) -> Option<Vec<String>> {
    let next = async {
        loop {
            let bytes = stream.next().await.expect("the stream goes on").unwrap();
            let text = String::from_utf8(bytes.to_vec()).unwrap();
            if let Some(data) = text.lines().find_map(|line| line.strip_prefix("data: ")) {
                let event: Value = serde_json::from_str(data).unwrap();
                return serde_json::from_value(event["changed"].clone()).unwrap();
            }
        }
    };
    tokio::time::timeout(wait, next).await.ok()
}

/// The clock is paused: a wait passes at once when nothing is left to do, so no pace of the machine matters.
#[tokio::test(start_paused = true)]
async fn the_change_stream_names_the_view_for_a_page_of_any_collective() {
    let mut m = Machine::new("events");
    m.start("s-1");
    let minute = Duration::from_secs(60);
    for collective in ["corp", "mine"] {
        for file in ["queue.json", "jobs.jsonl"] {
            let _ = std::fs::remove_file(m.root.join(STATE).join(file));
        }
        let request = Request::get(format!("/api/events?c={collective}")).header("host", "127.0.0.1").body(Body::empty()).unwrap();
        let mut stream = router(m.app.clone()).oneshot(request).await.unwrap().into_body().into_data_stream();
        assert_eq!(change(&mut stream, minute).await, None, "an idle machine");
        m.queue(1);
        assert_eq!(change(&mut stream, minute).await, Some(vec!["schedule".into()]), "the queue");
        m.finished(&[json!({"v":1, "ms":5, "outcome":"finished"})]);
        assert_eq!(change(&mut stream, minute).await, Some(vec!["schedule".into()]), "the history");
        assert!(m.view().await["queue"]["jobs"][0]["ticket"].is_u64());
        assert_eq!(change(&mut stream, minute).await, None, "a look changes nothing");
        // Another length each time: the system's clock for file times may stand still in between.
        m.write(POLICY, if collective == "corp" { r#"{"features":[]}"# } else { r#"{"features":["learning"]}"# });
        assert_eq!(change(&mut stream, minute).await, Some(vec!["schedule".into()]), "the settings");
    }
}

/// Eight pages at once are served from one copy of the history, each with all of it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn parallel_requests_agree() {
    let m = Machine::new("parallel");
    fixture::month(&m.root).unwrap();
    let to = now() + 1;
    let query = format!("?from={}&to={to}", to - 29 * 86_400_000);
    let all = futures_util::future::join_all((0..8).map(|_| m.get(&query))).await;
    let history = |body: &str| serde_json::from_str::<Value>(body).unwrap()["history"].clone();
    let first = history(&all[0].1);
    assert!(first["totals"]["jobs"].as_u64().unwrap() > 8_000 && first["truncated"] == true, "{}", first["totals"]);
    assert!(all.iter().all(|(status, body)| *status == StatusCode::OK && history(body) == first));
}
