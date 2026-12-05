//! `borg memory forget` through the binary: the dry run, `--apply`, a run again, an id known nowhere,
//! a constraint's own id, routing through `--dir`, a directory of no collective, and the flags the
//! command refuses (forget.rs `main`, `memory_export.rs` `main`). Each process runs to its end.

// Not production code: tests, benches and examples may unwrap, expect and panic (docs/design/errors.md).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable)]

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::json;

/// The text the erased lesson holds, and the kept one's.
const SECRET: &str = "never print the vault code 7319";
const KEEP: &str = "run the migrations before the tests";

/// A temp root, removed when the test ends: `store/collectives/app` routed from `repo/`.
struct Root(PathBuf);

impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn lines(path: &Path, lines: &[serde_json::Value]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let text = lines.iter().fold(String::new(), |mut t, l| {
        let _ = writeln!(t, "{l}");
        t
    });
    std::fs::write(path, text).unwrap();
}

fn setup(name: &str) -> Root {
    let root = std::env::temp_dir().join(format!("borg-forget-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for d in ["repo", "home", "elsewhere"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    let store = root.join("store/collectives/app");
    lines(
        &store.join("lessons.jsonl"),
        &[
            json!({"id": "L1", "origin_ms": 1, "repo": "app", "question": SECRET, "episodes": ["e1"]}),
            json!({"id": "L2", "origin_ms": 2, "repo": "app", "question": KEEP, "episodes": ["e2"]}),
        ],
    );
    lines(
        &store.join("episodes.jsonl"),
        &[
            json!({"id": "e1", "ms": 1000, "repo": "app", "session": "s1", "correction": format!("no, {SECRET}")}),
            json!({"id": "e2", "ms": 2000, "repo": "app", "session": "s2", "correction": KEEP}),
        ],
    );
    // A constraint ratified from the kept lesson, asked about under its own id.
    lines(
        &store.join("constraints.jsonl"),
        &[json!({"id": "cabcdef12", "text": "keep the vault sealed 4411", "lesson": "L2", "repo": "app", "by": "ann@example.com", "ms": 7})],
    );
    std::fs::write(
        root.join("collectives.json"),
        json!({"default": "off", "collectives": [{"name": "app", "paths": [root.join("repo")], "share": "local"}]}).to_string(),
    )
    .unwrap();
    Root(root)
}

/// `borg <args>` run from `cwd`: (stdout, stderr, exit code).
fn borg(root: &Path, cwd: &Path, args: &[&str]) -> (String, String, i32) {
    borg_with(root, cwd, args, &[])
}

/// `borg` with the variables `env` set too.
fn borg_with(root: &Path, cwd: &Path, args: &[&str], env: &[(&str, &Path)]) -> (String, String, i32) {
    let out = Command::new(env!("CARGO_BIN_EXE_borg"))
        .args(args)
        .env_clear()
        .envs(env.iter().copied())
        .env("BORG_UPDATE_CHECK", "off")
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .env("HOME", root.join("home"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("BORG_HOME", root.join("store"))
        .env("BORG_CONFIG", root.join("collectives.json"))
        .current_dir(cwd)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code().unwrap_or(-1))
}

/// The files under `dir` whose bytes hold `needle`.
fn holding(dir: &Path, needle: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap().filter_map(Result::ok) {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else if std::fs::read(&p).is_ok_and(|b| b.windows(needle.len()).any(|w| w == needle.as_bytes())) {
                out.push(p);
            }
        }
    }
    out
}

#[test]
fn forget_dry_run_apply_and_run_again() {
    let root = setup("apply");
    let (repo, store) = (root.0.join("repo"), root.0.join("store/collectives/app"));
    let before = std::fs::read(store.join("lessons.jsonl")).unwrap();
    let (out, err, code) = borg(&root.0, &repo, &["memory", "forget", "L1"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("lessons: L1") && out.contains("episodes: e1") && out.contains("dry run: nothing changed"), "{out}");
    assert_eq!(std::fs::read(store.join("lessons.jsonl")).unwrap(), before, "the dry run changes nothing");

    let (out, err, code) = borg(&root.0, &repo, &["memory", "forget", "L1", "--apply"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("erased: this cannot be undone"), "{out}");
    assert_eq!(holding(&store, "vault code 7319"), Vec::<PathBuf>::new());
    assert!(!holding(&store, KEEP).is_empty(), "the other lesson stays");

    let (out, err, code) = borg(&root.0, &repo, &["memory", "forget", "L1", "--apply"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("nothing left to erase"), "{out}");
}

/// A `BORG_STATE` naming the store's own `state/` through a link to the store is that directory: the
/// erase holds the store's fence once and finishes, never "busy" waiting for itself.
#[test]
fn forget_with_borg_state_the_stores_state_through_a_link() {
    let root = setup("state-link");
    let (repo, store) = (root.0.join("repo"), root.0.join("store/collectives/app"));
    std::fs::create_dir_all(store.join("state")).unwrap();
    let alias = root.0.join("alias");
    std::os::unix::fs::symlink(&store, &alias).unwrap();
    let (out, err, code) = borg_with(&root.0, &repo, &["memory", "forget", "L1", "--apply"], &[("BORG_STATE", &alias.join("state"))]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("erased: this cannot be undone"), "{out}{err}");
    assert_eq!(holding(&store, "vault code 7319"), Vec::<PathBuf>::new());
}

#[test]
fn forget_a_constraint_by_its_own_id_through_dir() {
    let root = setup("constraint");
    let store = root.0.join("store/collectives/app");
    let dir = root.0.join("repo").display().to_string();
    // Run from outside the collective; `--dir` routes it.
    let (out, err, code) = borg(&root.0, &root.0.join("elsewhere"), &["memory", "forget", "cabcdef12", "--dir", &dir, "--apply"]);
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(holding(&store, "vault sealed 4411"), Vec::<PathBuf>::new());
    assert!(!holding(&store, KEEP).is_empty(), "the lesson it was ratified from stays");
}

#[test]
fn forget_refuses_what_it_cannot_do() {
    let root = setup("refuse");
    let repo = root.0.join("repo");
    let (out, _, code) = borg(&root.0, &repo, &["memory", "forget", "L404"]);
    assert_eq!(code, 1, "an id known nowhere: {out}");
    assert!(out.contains("not found: L404"), "{out}");
    let (_, err, code) = borg(&root.0, &root.0.join("elsewhere"), &["memory", "forget", "L1"]);
    assert_eq!(code, 1, "a directory of no collective: {err}");
    for args in [&["memory", "forget", "L1", "--json"][..], &["memory", "forget"], &["memory", "forget", "L1", "--note", "n"], &["memory", "export", "--apply"]]
    {
        let (_, err, code) = borg(&root.0, &repo, args);
        assert_eq!(code, 2, "{args:?}: {err}");
    }
    assert!(!holding(&root.0.join("store"), "vault code 7319").is_empty(), "nothing was erased");
}
