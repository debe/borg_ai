use std::fs;
use std::time::Duration;

use borg::msg::{Kind, Message, Sender};
use borg_mesh::sync::{Node, Place};
use tokio::runtime::{Builder, Runtime};

use super::*;

// HOME belongs to the whole process. Run each case in a fresh test process rather than changing the
// environment of any thread in a test runner shared with other mesh tests.
fn isolated(test: &str, check: impl FnOnce(&Path)) -> String {
    if let Some(home) = std::env::var_os("BORG_MESH_EVOLUTION_TEST_HOME") {
        check(Path::new(&home));
        return String::new();
    }
    let home = std::env::temp_dir().join(format!("borg-mesh-evolution-{test}-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("evolution::{test}"), "--nocapture"])
        .env_clear()
        .env("HOME", &home)
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("BORG_MESH_EVOLUTION_TEST_HOME", &home)
        .env("BORG_VECTOR_MODEL", home.join("model"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output();
    fs::remove_dir_all(&home).unwrap();
    let out = out.unwrap();
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success() && stdout.contains("running 1 test"), "{stdout}\n{stderr}");
    stderr.into_owned()
}

fn policy(home: &Path, features: &[&str]) {
    let path = home.join(".config/borg");
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("evolution.new"), json!({"features": features}).to_string()).unwrap();
    fs::rename(path.join("evolution.new"), path.join("evolution.json")).unwrap();
}

fn team(home: &Path) -> (Machine, Machine) {
    let (a, b) = (Machine::at(home.join("alice"), "alice"), Machine::at(home.join("bob"), "bob"));
    let mut m = Membership::found(COLLECTIVE, &a.me);
    m.invite(&a.me, &b.key(), "member").unwrap();
    m.save(&a.home).unwrap();
    m.save(&b.home).unwrap();
    (a, b)
}

fn runtime() -> Runtime {
    Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap()
}

async fn bound(m: &Machine) -> Node {
    let place = Place { config: m.root.join("collectives.json"), base: m.root.join("base"), dir: m.work().display().to_string(), collective: None };
    Node::bind(&place, "127.0.0.1:0".parse().unwrap()).await.unwrap()
}

async fn round(listener: &Node, dialler: &Node) -> Report {
    let ticket = listener.ticket();
    let (served, dialled) = tokio::time::timeout(Duration::from_secs(5), async { tokio::join!(listener.accept(), dialler.sync(&ticket)) }).await.unwrap();
    served.unwrap();
    dialled.unwrap()
}

fn from_alice(a: &Machine, b: &Machine, kind: Kind, session: &str, body: &str) -> Message {
    let sender = Sender { by: "engineer:alice@x".into(), name: "Alice".into(), harness: "terminal".into(), node: a.key() };
    let now = borg::learn::now_ms();
    let message = Message::new(kind, &sender, &format!("{session}@{}", b.key()), None, now, body);
    borg::msg::send(&a.home, message, now).unwrap()
}

#[test]
fn veto_receipt_and_replay_require_messaging_and_learning() {
    let _ = isolated("veto_receipt_and_replay_require_messaging_and_learning", |home| {
        let (a, b) = team(home);
        let now = borg::learn::now_ms();
        let outcomes = (0..3)
            .map(|i| json!({"kind":"asked", "session":format!("bob-{i}"), "lessons":["L1"], "ms":now, "repo":"test"}).to_string() + "\n")
            .collect::<String>();
        fs::write(b.home.join("outcomes.jsonl"), outcomes).unwrap();
        let episodes = b.home.join("episodes.jsonl");
        let count = || fs::read_to_string(&episodes).unwrap_or_default().lines().count();
        runtime().block_on(async {
            let (alice, bob) = (bound(&a).await, bound(&b).await);
            for (i, features) in [&["messaging"][..], &["learning"][..], &[]].into_iter().enumerate() {
                policy(home, features);
                let m = from_alice(&a, &b, Kind::Veto, &format!("bob-{i}"), "never cache the stale result");
                assert_eq!(round(&alice, &bob).await.steered, 1, "authenticated veto was admitted");
                let marker = b.home.join("messages/vetoed").join(borg::presence::safe(&m.id));
                assert_eq!(count(), i, "receipt created no episode for {features:?}");
                assert!(!marker.exists(), "receipt did not claim the veto");
                bob.enforce().unwrap();
                assert_eq!(count(), i, "replay created no episode for {features:?}");
                assert!(!marker.exists(), "replay did not claim the veto");

                policy(home, &["messaging", "learning"]);
                bob.enforce().unwrap();
                assert_eq!(count(), i + 1, "replaying the held veto works with both enabled");
                assert!(marker.exists());
                bob.enforce().unwrap();
                assert_eq!(count(), i + 1, "the next replay does not duplicate it");
            }
            alice.close().await;
            bob.close().await;
        });
    });
}

#[test]
fn clone_discovery_and_own_presence_require_messaging() {
    let _ = isolated("clone_discovery_and_own_presence_require_messaging", |home| {
        let (a, b) = team(home);
        let now = borg::learn::now_ms();
        let input = json!({"session_id":"alice", "cwd":a.work(), "prompt":"inspect the fixture"});
        let p = borg::presence::update(None, COLLECTIVE, "claude", "prompt", &input, now, |_| ("alice@x".into(), "app".into()));
        borg::presence::write(&a.home, &p).unwrap();
        let clones = a.home.join("handoff/clones.json");
        let exchange = || {
            // Drop this runtime before looking at clones; dropping waits for its blocking discovery.
            runtime().block_on(async {
                let (alice, bob) = (bound(&a).await, bound(&b).await);
                let count = round(&alice, &bob).await.presence;
                alice.close().await;
                bob.close().await;
                count
            })
        };
        policy(home, &["learning"]);
        assert_eq!(exchange(), 0);
        assert!(borg::presence::remote(&b.home, now).is_empty());
        assert!(!clones.exists(), "the configured repository was not scanned");

        policy(home, &["messaging"]);
        assert_eq!(exchange(), 1);
        assert_eq!(borg::presence::remote(&b.home, borg::learn::now_ms())[0].p.session, "alice");
        let records: Value = serde_json::from_slice(&fs::read(clones).unwrap()).unwrap();
        assert!(records.get(a.work().join(".git").canonicalize().unwrap().to_str().unwrap()).is_some(), "{records}");
    });
}

fn unavailable_model(home: &Path) {
    let model = home.join("model");
    fs::create_dir(&model).unwrap();
    for (file, _) in borg::vectors::MODEL_FILES {
        fs::write(model.join(file), "invalid test model; no real embedding").unwrap();
    }
    assert!(borg::vectors::enabled() && borg::vectors::model_present(&model));
}

#[test]
fn lesson_replication_does_not_enter_the_vector_index_without_learning() {
    let _ = isolated("lesson_replication_does_not_enter_the_vector_index_without_learning", |home| {
        unavailable_model(home);
        let (a, b) = team(home);
        let lessons = a.home.join("lessons.jsonl");
        let lock = b.home.join("vectors.lock");
        policy(home, &["messaging"]);
        fs::write(&lessons, "{\"id\":\"L1\",\"question\":\"Use a database transaction?\",\"version\":1}\n").unwrap();
        runtime().block_on(async {
            let (alice, bob) = (bound(&a).await, bound(&b).await);
            assert_eq!(round(&alice, &bob).await.lessons, 1);
            assert!(!lock.exists(), "the sync never entered the index update");

            policy(home, &["learning"]);
            let second = "{\"id\":\"L2\",\"question\":\"Check the affected row count?\",\"version\":1}";
            writeln!(fs::OpenOptions::new().append(true).open(&lessons).unwrap(), "{second}").unwrap();
            assert_eq!(round(&alice, &bob).await.lessons, 1);
            assert!(lock.exists(), "with learning on, the same sync enters the update before the fixture model fails to load");
            alice.close().await;
            bob.close().await;
        });
    });
}

#[test]
fn scheduling_only_still_replicates_data_and_erases_unsafe_vectors() {
    let stderr = isolated("scheduling_only_still_replicates_data_and_erases_unsafe_vectors", |home| {
        unavailable_model(home);
        policy(home, &["scheduling"]);
        let (a, b) = team(home);
        let lessons = [
            json!({"id":"L1", "question":"Erase peer fixture phrase", "version":1}),
            json!({"id":"L2", "question":"Erase local fixture phrase", "version":1}),
            json!({"id":"L3", "question":"Keep this lesson", "version":1}),
        ];
        fs::write(a.home.join("lessons.jsonl"), lessons.into_iter().map(|l| l.to_string() + "\n").collect::<String>()).unwrap();
        let tell = from_alice(&a, &b, Kind::Tell, "bob", "a manual tell in a scheduling-only setup");
        runtime().block_on(async {
            let (alice, bob) = (bound(&a).await, bound(&b).await);
            assert_eq!(round(&alice, &bob).await.lessons, 3);
            assert!(b.lines().iter().filter_map(Line::message).any(|msg| msg == &tell), "the manual tell still replicated");

            // Bob's index would still expose both erased lessons after the log was cleaned. Bob also
            // has an interrupted local erase, which the mesh resumes alongside Alice's received erase.
            let index = b.home.join("vectors");
            fs::create_dir(&index).unwrap();
            fs::write(index.join("borg-vectors.json"), r#"{"lessons":{"L1":"hash","L2":"hash"}}"#).unwrap();
            let now = borg::learn::now_ms();
            let pending =
                borg::forget::Record { kind: "erase", ms: now, by: "bob@x".into(), lessons: vec!["L2".into()], team: vec!["L2".into()], ..Default::default() };
            let pending_file = b.home.join(borg::forget::PENDING);
            fs::write(&pending_file, serde_json::to_string(&pending).unwrap()).unwrap();
            borg::forget::apply(&a.home, &["L1"], "alice@x", now).unwrap();
            assert_eq!(round(&alice, &bob).await.erased, 2);
            assert!(holding(&b.home, "fixture phrase").is_empty(), "both erases removed the lesson text");
            assert!(fs::read_to_string(b.home.join("lessons.jsonl")).unwrap().contains("Keep this lesson"));
            assert!(!pending_file.exists() && borg::forget::Erased::read(&b.home).unapplied().is_empty());
            assert!(!index.exists(), "erasure dropped the index naming erased lessons");
            round(&alice, &bob).await;
            assert!(holding(&a.home, "Erase local fixture phrase").is_empty(), "Bob's completed local erase reached Alice");
            alice.close().await;
            bob.close().await;
        });
    });
    assert!(!stderr.contains("borg vectors: index not updated"), "erasure must not try to rebuild the index: {stderr}");
}
