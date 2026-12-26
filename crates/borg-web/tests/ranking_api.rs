//! `/api/ranking` serves the same archive metadata as `/api/select` and the historical estimates from
//! borg `rank_view.rs`, computed once per change of the files it reads.

// Not production code: tests, benches and examples may unwrap, expect and panic (docs/design/errors.md).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use borg::collective::Share;
use borg_web::{App, Mind, router};
use serde_json::{Value, json};
use tower::ServiceExt;

async fn get(app: Arc<App>, url: &str) -> (StatusCode, Value) {
    let res = router(app).oneshot(Request::get(url).header("host", "127.0.0.1:7979").body(Body::empty()).unwrap()).await.unwrap();
    let status = res.status();
    let body = axum::body::to_bytes(res.into_body(), 1 << 24).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

fn app(minds: &[(&str, &Path)]) -> Arc<App> {
    let (_tx, stop) = tokio::sync::watch::channel(false);
    let minds = minds.iter().map(|(name, home)| Mind { name: (*name).into(), home: home.to_path_buf(), share: Share::Local }).collect();
    Arc::new(App { minds, first: "corp".into(), cwd: String::new(), stop, ranking: Default::default(), schedule: Default::default() })
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("borg-web-ranking-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A pool check with a remainder: six lessons E A C B D F, E and A the prefix, C a boundary and B a tail
/// draw, D and F not shown. Under `rank` a model's hash, the fill order is E A C B D F and baseline A B E
/// C D F, so the learned take set is {E, A} and baseline {A, B, D} at a budget of 100.
fn pool_line(session: &str, check: &str, ms: i64, rank: &str) -> String {
    let ids = ["E", "A", "C", "B", "D", "F"];
    let n = ids.len();
    let mut v = json!({
        "v": 1, "check": check, "session": session, "ms": ms, "idx": 0, "line": "a2", "model": "", "prompt_hash": "", "failed": false,
        "budget": 100, "prefix": 2, "s": 0.15, "tau": 1, "k": 1, "n_rem": 4, "pt": 0.5, "moves_from": null,
        "ids": ids, "ver": vec![""; n], "role": [1, 1, 2, 3, 0, 0], "pb": vec![Value::Null; n], "pi": [1.0, 1.0, 0.5, 0.25, 0.4, 0.0],
        "bm25q": [1.0, 9.0, 6.0, 8.0, 5.0, 4.0], "bm25f": vec![Value::Null; n], "cos": vec![Value::Null; n], "w": vec![1.0; n], "trust": vec![0.5; n],
        "act": vec![0.0; n], "q": vec![0.0; n], "cue": vec![Value::Null; n], "mv": vec![Value::Null; n], "rrf": vec![Value::Null; n],
        "flags": [2, 0, 0, 0, 0, 0], "grade": [3, 0, 2, 0, 0, 0], "tokens": [35, 40, 50, 30, 30, 60], "rank": rank, "moved": rank != "today",
        "fill": [0, 1, 2, 3, 4, 5]
    });
    if rank != "today" {
        v["today"] = json!([2, 0, 3, 1, 4, 5]);
    }
    v.to_string()
}

fn changed(session: &str, check: &str, lessons: &[&str]) -> String {
    json!({"kind": borg::outcome::CHANGED, "session": session, "check": check, "lessons": lessons, "ms": 1, "repo": "r"}).to_string()
}

/// Three baseline sessions, four learned-order sessions (C, E and B changed the work at each),
/// and optionally a non-prior archived model.
fn store(tag: &str, model: bool) -> PathBuf {
    let d = tmp(tag);
    let mut pools: Vec<String> = (0..3).map(|i| pool_line(&format!("s{i}"), &format!("t{i}"), 1_793_577_600_000 + i, "today")).collect();
    let mut outcomes = Vec::new();
    for i in 0..4 {
        let (s, c) = (format!("l{i}"), format!("c{i}"));
        pools.push(pool_line(&s, &c, 1_794_182_400_000 + i * 10_000, "0123456789abcdef"));
        outcomes.push(changed(&s, &c, &["C", "E", "B"]));
    }
    std::fs::write(d.join("pools.jsonl"), pools.join("\n") + "\n").unwrap();
    std::fs::write(d.join("outcomes.jsonl"), outcomes.join("\n") + "\n").unwrap();
    std::fs::write(d.join("lessons.jsonl"), "").unwrap();
    if model {
        let mut m = borg::rank::RankModel { lessons: [("E".to_string(), 2.0)].into(), ..borg::rank::RankModel::prior() };
        m.coef[3] = 0.5;
        m.hash = m.content_hash();
        borg::rank::write(&d, &m).unwrap();
    }
    d
}

/// The object's keys, sorted.
fn keys(v: &Value) -> Vec<&str> {
    let mut k: Vec<&str> = v.as_object().map(|o| o.keys().map(String::as_str).collect()).unwrap_or_default();
    k.sort_unstable();
    k
}

#[tokio::test]
async fn both_endpoints_report_an_inactive_archive_and_the_view_keeps_historical_estimates() {
    let corp = store("shape", true);
    let app = app(&[("corp", &corp)]);
    let (status, v) = get(app.clone(), "/api/ranking?c=corp").await;
    assert_eq!(status, StatusCode::OK, "{v}");
    assert_eq!(keys(&v), ["collective", "ranking", "ranking_refused", "view"]);
    assert_eq!((&v["collective"], &v["ranking_refused"]), (&json!("corp"), &Value::Null));
    // The ranking exactly as /api/select serves it, and the view exactly as borg computes it.
    let misses = Some(borg::pools::misses(&corp)).filter(|m| m.checks > 0);
    let want = borg::top::ranking(&corp, misses.as_ref()).unwrap();
    assert_eq!(v["ranking"], serde_json::to_value(&want).unwrap());
    assert_eq!(v["ranking"]["checks"], 4, "the learned-filled checks of the pool log's fold");
    let (status, select) = get(app.clone(), "/api/select?c=corp").await;
    assert_eq!(status, StatusCode::OK, "{select}");
    for ranking in [&v["ranking"], &select["selection"]["ranking"]] {
        assert_eq!(ranking["learned"], false);
        assert_eq!(ranking["because"], "learned ranking retired");
        assert_eq!(ranking["reverted"], false, "retirement is not a statistical revert");
    }
    assert_eq!(v["ranking"], select["selection"]["ranking"], "as /api/select serves it");
    assert_eq!(v["ranking_refused"], select["selection"]["ranking_refused"]);
    assert_eq!(v["view"], serde_json::to_value(borg::rank_view::view(&corp).unwrap()).unwrap());

    // The contract's fields, and nothing else.
    let view = &v["view"];
    assert_eq!(keys(view), ["checks", "cumulative", "factors", "lessons", "since_ms", "value", "weeks"]);
    assert_eq!(keys(&view["value"]), ["checks", "differed", "hi", "lo", "mean", "sessions", "today"]);
    // Each learned-filled check: logged {E, A} 1 (E changed), today {A, B, D} 4 (B at π 0.25).
    assert_eq!((&view["value"]["mean"], &view["value"]["today"], &view["value"]["checks"]), (&json!(-3.0), &json!(4.0), &json!(4)));
    assert_eq!(view["since_ms"], 1_794_182_400_000_i64);
    let cum = view["cumulative"].as_array().unwrap();
    assert_eq!(keys(&cum[0]), ["hi", "lo", "ms", "n", "v"]);
    assert_eq!((cum.len(), &cum[3]["v"], &cum[3]["n"]), (4, &json!(-12.0), &json!(4)));
    let weeks = view["weeks"].as_array().unwrap();
    assert_eq!(keys(&weeks[0]), ["checks", "learned", "sessions", "start_ms", "today", "used"]);
    assert_eq!(keys(&weeks[0]["used"]), ["hi", "lo", "mean"]);
    assert_eq!((weeks.len(), &weeks[0]["start_ms"], &weeks[1]["learned"]), (2, &json!(1_793_577_600_000_i64), &json!(4)));
    let factors = view["factors"].as_array().unwrap();
    assert_eq!(factors.iter().map(|f| f["name"].as_str().unwrap()).collect::<Vec<_>>(), borg::rank::NAMES);
    assert_eq!(keys(&factors[0]), ["learned", "name", "sd", "step", "today"]);
    let checks = view["checks"].as_array().unwrap();
    assert_eq!(keys(&checks[0]), ["budget", "check", "members", "moved", "ms", "session"]);
    assert_eq!((&checks[0]["check"], &checks[0]["budget"], &checks[0]["moved"]), (&json!("c0"), &json!(100), &json!(true)));
    let e = &checks[0]["members"][0];
    assert_eq!(keys(e), ["changed", "grade", "id", "in_learned", "in_today", "learned", "role", "today", "tokens"]);
    assert_eq!(*e, json!({"id": "E", "today": 2, "learned": 0, "tokens": 35, "role": 1, "grade": 3, "changed": true, "in_today": false, "in_learned": true}));
    let lessons = view["lessons"].as_array().unwrap();
    assert_eq!(keys(&lessons[0]), ["changed", "checks", "id", "into", "learned", "out", "shown", "today"]);
    assert_eq!(lessons.iter().map(|l| l["id"].as_str().unwrap()).collect::<Vec<_>>(), ["A", "B", "C", "D", "E", "F"]);
    // No question or text of a lesson: the page reads them from /api/lessons.
    assert!(!v.to_string().contains("question"));

    // Without `c`, the collective the page opens with; an unknown one is not found.
    let (status, v) = get(app.clone(), "/api/ranking").await;
    assert_eq!((status, &v["collective"]), (StatusCode::OK, &json!("corp")));
    let (status, _) = get(app, "/api/ranking?c=nope").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let _ = std::fs::remove_dir_all(&corp);
}

/// Without a model there is no archive or factor, while the pool log still supplies the estimate.
#[tokio::test]
async fn a_store_without_a_model_shows_its_pool_log_and_value_but_no_factor() {
    let corp = store("no-model", false);
    let (status, v) = get(app(&[("corp", &corp)]), "/api/ranking?c=corp").await;
    assert_eq!(status, StatusCode::OK, "{v}");
    assert_eq!((&v["ranking"], &v["view"]["factors"]), (&Value::Null, &json!([])));
    assert_eq!((&v["view"]["value"]["mean"], &v["view"]["value"]["checks"]), (&json!(-3.0), &json!(4)));
    assert_eq!(v["view"]["weeks"].as_array().map(Vec::len), Some(2));
    assert_eq!(v["view"]["checks"].as_array().map(Vec::len), Some(4));
    assert_eq!(v["view"], serde_json::to_value(borg::rank_view::view(&corp).unwrap()).unwrap());
    // A store with no pool log at all: an empty view.
    let empty = tmp("empty");
    let (status, v) = get(app(&[("corp", &empty)]), "/api/ranking").await;
    assert_eq!(status, StatusCode::OK, "{v}");
    assert_eq!(v["view"], json!({"value": null, "since_ms": null, "cumulative": [], "weeks": [], "factors": [], "checks": [], "lessons": []}));
    let _ = std::fs::remove_dir_all(&corp);
    let _ = std::fs::remove_dir_all(&empty);
}

/// An unsupported archive has a refusal reason on both endpoints. The log still supplies the estimate.
#[tokio::test]
async fn a_refused_model_file_says_why() {
    let corp = store("refused", true);
    let text = std::fs::read_to_string(borg::rank::path(&corp)).unwrap();
    assert!(text.contains(r#""v":1"#), "{text}");
    std::fs::write(borg::rank::path(&corp), text.replacen(r#""v":1"#, r#""v":2"#, 1)).unwrap();
    let app = app(&[("corp", &corp)]);
    let (status, v) = get(app.clone(), "/api/ranking?c=corp").await;
    assert_eq!(status, StatusCode::OK, "{v}");
    assert_eq!(v["ranking"], Value::Null);
    let why = v["ranking_refused"].as_str().unwrap();
    assert!(why.contains("version 2 (this binary reads 1)"), "{why}");
    let (_, select) = get(app, "/api/select?c=corp").await;
    assert_eq!(v["ranking_refused"], select["selection"]["ranking_refused"], "as /api/select serves it");
    assert_eq!((&v["view"]["factors"], &v["view"]["value"]["checks"]), (&json!([]), &json!(4)));
    assert_eq!(v["view"]["value"]["mean"], -3.0);
    assert_eq!(v["view"]["checks"].as_array().map(Vec::len), Some(4));
    let _ = std::fs::remove_dir_all(&corp);
}

/// GETs at once for a stale view compute it once: the others wait for that one and serve what it kept.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_gets_compute_the_view_once() {
    let corp = store("single-flight", true);
    let app = app(&[("corp", &corp)]);
    let all: Vec<_> = (0..8).map(|_| tokio::spawn(get(app.clone(), "/api/ranking?c=corp"))).collect();
    let mut bodies = Vec::new();
    for r in all {
        let (status, v) = r.await.unwrap();
        assert_eq!(status, StatusCode::OK, "{v}");
        bodies.push(v);
    }
    assert_eq!(app.ranking.computed(), 1);
    assert!(bodies.windows(2).all(|w| w[0] == w[1]), "every GET serves the one view");
    // A change of its files: again once for all of them.
    let mut f = std::fs::OpenOptions::new().append(true).open(corp.join("outcomes.jsonl")).unwrap();
    std::io::Write::write_all(&mut f, (changed("l0", "c0", &["A"]) + "\n").as_bytes()).unwrap();
    let all: Vec<_> = (0..8).map(|_| tokio::spawn(get(app.clone(), "/api/ranking?c=corp"))).collect();
    for r in all {
        assert_eq!(r.await.unwrap().0, StatusCode::OK);
    }
    assert_eq!(app.ranking.computed(), 2);
    let _ = std::fs::remove_dir_all(&corp);
}

/// Repeated GETs serve the kept view, per collective; a new pool line, a verdict, a change of the
/// lessons or the corrections, or removal of the archive recomputes it. The next GET serves that result.
#[tokio::test]
async fn the_view_is_computed_once_per_change_of_its_files() {
    let (corp, mine) = (store("cache-corp", true), store("cache-mine", false));
    let app = app(&[("corp", &corp), ("mine", &mine)]);
    let (_, first) = get(app.clone(), "/api/ranking?c=corp").await;
    let (_, again) = get(app.clone(), "/api/ranking?c=corp").await;
    assert_eq!((app.ranking.computed(), &again), (1, &first));
    // Another collective is its own entry.
    get(app.clone(), "/api/ranking?c=mine").await;
    get(app.clone(), "/api/ranking?c=mine").await;
    assert_eq!(app.ranking.computed(), 2);
    // A learned-filled check appended to the pool log.
    let mut f = std::fs::OpenOptions::new().append(true).open(corp.join("pools.jsonl")).unwrap();
    std::io::Write::write_all(&mut f, (pool_line("l9", "c9", 1_794_182_500_000, "0123456789abcdef") + "\n").as_bytes()).unwrap();
    let (_, grown) = get(app.clone(), "/api/ranking?c=corp").await;
    assert_eq!(app.ranking.computed(), 3);
    assert_eq!((grown["view"]["checks"].as_array().map(Vec::len), &grown["ranking"]["checks"]), (Some(5), &json!(5)));
    get(app.clone(), "/api/ranking?c=corp").await;
    assert_eq!(app.ranking.computed(), 3);
    // Its verdict, then the model.
    let mut f = std::fs::OpenOptions::new().append(true).open(corp.join("outcomes.jsonl")).unwrap();
    std::io::Write::write_all(&mut f, (changed("l9", "c9", &["E"]) + "\n").as_bytes()).unwrap();
    let (_, judged) = get(app.clone(), "/api/ranking?c=corp").await;
    assert_eq!(app.ranking.computed(), 4);
    assert_ne!(judged["view"]["value"], grown["view"]["value"]);
    // The lessons and the corrections, which cost a pool line logged without its members' tokens.
    std::fs::write(corp.join("lessons.jsonl"), "\n").unwrap();
    get(app.clone(), "/api/ranking?c=corp").await;
    assert_eq!(app.ranking.computed(), 5);
    std::fs::write(corp.join("episodes.jsonl"), "\n").unwrap();
    get(app.clone(), "/api/ranking?c=corp").await;
    assert_eq!(app.ranking.computed(), 6);
    // An erase deletes the model: no ranking and no factor; the log's value stays.
    std::fs::remove_file(borg::rank::path(&corp)).unwrap();
    let (_, gone) = get(app.clone(), "/api/ranking?c=corp").await;
    assert_eq!((app.ranking.computed(), &gone["ranking"], &gone["view"]["factors"]), (7, &Value::Null, &json!([])));
    assert_eq!(gone["view"]["value"], judged["view"]["value"]);
    let _ = std::fs::remove_dir_all(&corp);
    let _ = std::fs::remove_dir_all(&mine);
}
