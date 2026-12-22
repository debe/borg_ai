//! Two machines of one collective converse through the mesh without a network: a Claude Code session on
//! node A and an opencode session on node B, each driven through the real `borg hook` and `borg tell`,
//! and between them a sync session simulated over the same functions a session runs (sync.rs): each
//! side stamps its lines and offers what it holds (`offered`), both reconcile in memory (recon.rs) and
//! hand each other their `Lines` frames (`frame`), as JSON as the wire carries them, which the other
//! merges (`Store::store_lines`), and presence goes both ways (live.rs). The network is what this
//! replaces: iroh itself is not under test here. An erase made with `borg memory forget --apply` goes
//! the same way over every synced log (`session_all`), and is applied after the session as a node
//! applies it (sync/erases.rs).

// Not production code: tests, benches and examples may unwrap, expect and panic (docs/design/errors.md).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};

use borg::msg::{Author, Line, Pace};
use borg_mesh::cache::Cache;
use borg_mesh::identity::Identity;
use borg_mesh::lines;
use borg_mesh::live;
use borg_mesh::membership::Membership;
use borg_mesh::origin::{self, Index, Origin};
use borg_mesh::recon::Recon;
use borg_mesh::sync::{self, Report, Signed, Store};
use serde_json::{Value, json};

#[path = "two_nodes_cli/evolution.rs"]
mod evolution;

/// The collective both machines are members of.
const COLLECTIVE: &str = "team";

/// The `borg` binary of this workspace, built once per test process: a dependency's binary is not
/// built for this crate's tests, and one left in the target directory may be stale.
fn borg_bin() -> &'static Path {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        // Beside this crate's own binary: the same target directory and profile.
        let mesh = Path::new(env!("CARGO_BIN_EXE_borg-mesh"));
        let profile_dir = mesh.parent().unwrap();
        let target = profile_dir.parent().unwrap();
        let profile = match profile_dir.file_name().unwrap().to_str().unwrap() {
            "debug" => "dev",
            p => p,
        };
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
        let out = Command::new(env!("CARGO"))
            .args(["build", "--quiet", "-p", "borg-ai", "--bin", "borg", "--profile", profile, "--manifest-path"])
            .arg(&manifest)
            .arg("--target-dir")
            .arg(target)
            .output()
            .unwrap();
        assert!(out.status.success(), "building borg: {}", String::from_utf8_lossy(&out.stderr));
        mesh.with_file_name("borg")
    })
}

/// One machine: its root (config, `BORG_HOME`, a repo at work/app), its node key, the lock its
/// store's writes take and what its sessions read of it, as `Node` holds them.
struct Machine {
    root: PathBuf,
    home: PathBuf,
    me: Identity,
    lock: Mutex<()>,
    cache: Cache,
}

impl Machine {
    fn new(name: &str) -> Machine {
        let root = std::env::temp_dir().join(format!("borg-mesh-two-nodes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        Self::at(root, name)
    }

    fn at(root: PathBuf, name: &str) -> Machine {
        let work = root.join("work/app");
        std::fs::create_dir_all(&work).unwrap();
        let git = |a: &[&str]| assert!(Command::new("git").arg("-C").arg(&work).args(a).env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap().status.success());
        git(&["init", "-q"]);
        git(&["config", "user.email", format!("{name}@x").as_str()]);
        let cfg = json!({"default": "off", "collectives": [{"name": COLLECTIVE, "paths": [root.join("work")], "share": "team", "relay": "disabled"}]});
        std::fs::write(root.join("collectives.json"), cfg.to_string()).unwrap();
        let home = root.join("base/collectives").join(COLLECTIVE);
        // Also publishes the key as this node's name in messages (msg.rs `node`).
        let me = Identity::load_or_create(&home).unwrap();
        Machine { root, home, me, lock: Mutex::new(()), cache: Cache::default() }
    }

    fn key(&self) -> String {
        self.me.public()
    }

    fn work(&self) -> PathBuf {
        self.root.join("work/app")
    }

    /// The store as a sync session merges into it.
    fn store(&self) -> Store<'_> {
        Store { home: &self.home, lock: &self.lock, me: &self.me, cache: &self.cache }
    }

    fn log(&self) -> PathBuf {
        self.home.join(borg::msg::FILE)
    }

    /// `borg args…` on this machine, `stdin` its input, with only `env` on top of a bare environment:
    /// (exit code, stdout, stderr).
    fn borg(&self, args: &[&str], env: &[(&str, &str)], stdin: &str) -> (Option<i32>, String, String) {
        let mut child = Command::new(borg_bin())
            .args(args)
            .env_clear()
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .env("HOME", self.root.join("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("BORG_MATCH", "bm25")
            .env("BORG_HOME", self.root.join("base"))
            .env("BORG_CONFIG", self.root.join("collectives.json"))
            .env("BORG_LEARN", "off")
            // No release check from a test: it would ask GitHub (borg update.rs).
            .env("BORG_UPDATE_CHECK", "off")
            .env("BORG_QUEEN", "off")
            .env("BORG_VECTORS", "off")
            .envs(env.iter().copied())
            .current_dir(self.work())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        (out.status.code(), String::from_utf8_lossy(&out.stdout).into(), String::from_utf8_lossy(&out.stderr).into())
    }

    /// The hook of `harness` for `event` with `input`, as the harness calls it: its answer (Null: none).
    fn hook(&self, harness: &str, event: &str, input: &Value) -> Value {
        let (code, out, err) = self.borg(&["hook", harness, event], &[], &input.to_string());
        assert_eq!(code, Some(0), "{harness} {event}: {err}");
        if out.trim().is_empty() { Value::Null } else { serde_json::from_str(out.trim()).unwrap_or_else(|_| panic!("not JSON: {out}")) }
    }

    /// Claude Code's recorded prompt payload (borg's tests/fixtures/claude) for `session`.
    fn claude_prompt(&self, session: &str) -> Value {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../borg/tests/fixtures/claude/prompt.json");
        let text = std::fs::read_to_string(p).unwrap();
        serde_json::from_str(&text.replace("{{session}}", session).replace("{{cwd}}", &self.work().display().to_string()).replace("{{transcript}}", ""))
            .unwrap()
    }

    /// The canonical prompt input the opencode adapter sends for `session`.
    fn opencode_prompt(&self, session: &str) -> Value {
        json!({"session_id": session, "cwd": self.work().display().to_string(), "prompt": "carry on"})
    }

    /// `borg tell args…` with `env`: the id from "sent <id> to …", or the refusal on stderr.
    fn tell(&self, args: &[&str], env: &[(&str, &str)]) -> Result<String, String> {
        let a: Vec<&str> = std::iter::once("tell").chain(args.iter().copied()).collect();
        match self.borg(&a, env, "") {
            (Some(0), out, _) => {
                let mut w = out.split_whitespace();
                assert_eq!(w.next(), Some("sent"), "{out}");
                Ok(w.next().unwrap().to_string())
            }
            (_, _, err) => Err(err),
        }
    }

    fn lines(&self) -> Vec<Line> {
        borg::msg::lines(&self.home)
    }
}

/// The additional context a hook answer carries (Claude-shaped, for every harness).
fn context(v: &Value) -> String {
    v["hookSpecificOutput"]["additionalContext"].as_str().unwrap_or_default().to_string()
}

/// The lines as the wire carries them: JSON out, JSON in.
fn wire(lines: Vec<Signed>) -> Vec<Signed> {
    serde_json::from_str(&serde_json::to_string(&lines).unwrap()).unwrap()
}

/// One sync session between `a` and `b` over the messages and presence, with no network: what each
/// side's `Node::exchange` does for them once the handshake and the membership step are done (each
/// holds the same membership here). Both stamp their lines, reconcile the sets they offer round by
/// round in lock step, hand over the frames and merge what they got. Returns what `a` and `b` stored.
fn session(a: &Machine, b: &Machine) -> (Report, Report) {
    let held = |m: &Machine| Membership::load(&m.home).unwrap().unwrap();
    let (ma, mb) = (held(a), held(b));
    a.store().stamp().unwrap();
    b.store().stamp().unwrap();
    let (oa, ob) = (a.cache.origins(&a.home), b.cache.origins(&b.home));
    let now = borg::learn::now_ms();
    let offer = |m: &Machine, o: &Index, held: &Membership| sync::offered(&m.log(), m.cache.log(&m.log()), o, held, &lines::Deny::load(&m.home), now, false);
    let (sa, sb) = (offer(a, &oa, &ma), offer(b, &ob, &mb));
    let (mut ra, mut rb) = (Recon::new(sa.set()), Recon::new(sb.set()));
    loop {
        let (x, y) = (ra.message(), rb.message());
        let done = ra.absorb(&x, y.clone()).unwrap();
        assert_eq!(rb.absorb(&y, x).unwrap(), done, "both sides close in the same round");
        if done {
            break;
        }
    }
    let (to_b, to_a) = (wire(sync::frame(&sa, &oa, ra.give.iter())), wire(sync::frame(&sb, &ob, rb.give.iter())));
    let (mut at_a, mut at_b) = (Report::default(), Report::default());
    a.store().store_lines(&a.log(), to_a, &ra.want, &ma, None, &mut at_a).unwrap();
    b.store().store_lines(&b.log(), to_b, &rb.want, &mb, None, &mut at_b).unwrap();
    // Live: presence both ways, after each records the clones in its collective's paths, received under
    // the store's lock as a session does.
    for m in [a, b] {
        borg::handoff::discover(&m.home, &m.root.join("collectives.json"));
    }
    let (pa, pb) = (live::outgoing(&a.home, &a.me, now), live::outgoing(&b.home, &b.me, now));
    {
        let _w = a.lock.lock().unwrap();
        at_a.presence += live::receive(&a.home, &ma, &a.key(), pb, now).unwrap();
    }
    {
        let _w = b.lock.lock().unwrap();
        at_b.presence += live::receive(&b.home, &mb, &b.key(), pa, now).unwrap();
    }
    (at_a, at_b)
}

/// One sync session between `a` and `b` over every synced log (lines.rs `SYNCED`), as a session on
/// `borg/mesh/16` steps through them: each side stamps, offers what it holds less what the erases took,
/// both reconcile, hand over the frames and store what they got. Then each applies the erases it received
/// (sync/erases.rs `applied`), after the session as a node does. Returns what `a` and `b` stored.
fn session_all(a: &Machine, b: &Machine) -> (Report, Report) {
    let held = |m: &Machine| Membership::load(&m.home).unwrap().unwrap();
    let (ma, mb) = (held(a), held(b));
    a.store().stamp().unwrap();
    b.store().stamp().unwrap();
    let now = borg::learn::now_ms();
    let (mut at_a, mut at_b) = (Report::default(), Report::default());
    for file in lines::SYNCED {
        let (oa, ob) = (a.cache.origins(&a.home), b.cache.origins(&b.home));
        let offer = |m: &Machine, o: &Index, held: &Membership| {
            let path = m.home.join(file);
            sync::offered(&path, m.cache.log(&path), o, held, &lines::Deny::load(&m.home), now, false)
        };
        let (sa, sb) = (offer(a, &oa, &ma), offer(b, &ob, &mb));
        let (mut ra, mut rb) = (Recon::new(sa.set()), Recon::new(sb.set()));
        loop {
            let (x, y) = (ra.message(), rb.message());
            let done = ra.absorb(&x, y.clone()).unwrap();
            assert_eq!(rb.absorb(&y, x).unwrap(), done, "both sides close in the same round");
            if done {
                break;
            }
        }
        let (to_b, to_a) = (wire(sync::frame(&sa, &oa, ra.give.iter())), wire(sync::frame(&sb, &ob, rb.give.iter())));
        a.store().store_lines(&a.home.join(file), to_a, &ra.want, &ma, None, &mut at_a).unwrap();
        b.store().store_lines(&b.home.join(file), to_b, &rb.want, &mb, None, &mut at_b).unwrap();
    }
    let rt = tokio::runtime::Runtime::new().unwrap();
    let after = |m: &Machine, r: Report| rt.block_on(sync::erases::applied(&m.home, &m.work().display().to_string(), Ok(r))).unwrap();
    (after(a, at_a), after(b, at_b))
}

/// Every file under `dir` whose bytes hold `needle`.
fn holding(dir: &Path, needle: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else if std::fs::read(&p).is_ok_and(|b| b.windows(needle.len()).any(|w| w == needle.as_bytes())) {
                found.push(p);
            }
        }
    }
    found
}

/// What `received`, `rejected` and `presence` of a report say.
fn moved(r: &Report) -> (usize, usize, usize) {
    (r.received, r.rejected, r.presence)
}

/// A Claude Code session on A tells an opencode session on B; B's next prompt shows it and acknowledges
/// it; B answers; A's next prompt shows the answer, and A's window to B's session has opened: before the
/// acknowledgement reached A a second tell is refused, after it the same tell goes. A non-member's line,
/// and a seen line A signs for B's session, are refused by the merge.
#[test]
fn a_claude_session_and_an_opencode_session_converse_across_two_nodes() {
    let (a, b) = (Machine::new("a"), Machine::new("b"));
    let mut m = Membership::found(COLLECTIVE, &a.me);
    m.invite(&a.me, &b.key(), "member").unwrap();
    m.save(&a.home).unwrap();
    m.save(&b.home).unwrap();
    let claude = [("CLAUDE_CODE_SESSION_ID", "s-claude")];
    let to_b = format!("s-oc@{}", b.key());

    // Both sessions start; until a session carries B's presence, A knows no drone of B's node.
    a.hook("claude", "prompt", &a.claude_prompt("s-claude"));
    b.hook("opencode", "prompt", &b.opencode_prompt("s-oc"));
    let unknown = a.tell(&[&to_b, "hello"], &claude).unwrap_err();
    assert!(unknown.contains("no drone or message here names node"), "{unknown}");
    let (at_a, at_b) = session(&a, &b);
    assert_eq!((moved(&at_a), moved(&at_b)), ((0, 0, 1), (0, 0, 1)), "presence only: no message is held yet");

    // A's session tells B's; a second tell is refused: B's node has acknowledged nothing of A's yet.
    let one = a.tell(&[&to_b, "the", "schema", "is", "frozen"], &claude).unwrap();
    let refused = a.tell(&[&to_b, "and", "the", "API"], &claude).unwrap_err();
    assert!(refused.contains("has acknowledged no message from this machine yet"), "{refused}");
    let window = |at: &Machine| {
        borg::msg::window_for(
            &at.lines().iter().filter_map(Line::borrowed).collect::<Vec<_>>(),
            Author { node: &a.key(), by: "s-claude" },
            &to_b,
            borg::learn::now_ms(),
        )
    };
    assert_eq!(window(&a).pace, Pace::Rate);

    // Sync: the tell reaches B, signed by A.
    let (at_a, at_b) = session(&a, &b);
    assert_eq!((at_a.received, at_b.received, at_b.rejected), (0, 1, 0), "the tell went to B, nothing came back");
    let line = std::fs::read_to_string(b.log()).unwrap().lines().find(|l| l.contains(&one)).map(lines::hash).unwrap();
    assert_eq!(origin::load(&b.home).get(&line).map(|o| o.key.clone()), Some(a.key()), "with A's signed origin");

    // B's next prompt shows it, names it for the adapter, and acknowledges it.
    let shown = b.hook("opencode", "prompt", &b.opencode_prompt("s-oc"));
    assert!(context(&shown).contains(&format!("[{one}]: the schema is frozen")) && context(&shown).contains("(claude, node"), "{shown}");
    assert_eq!(shown["shown_ids"], json!([one]), "{shown}");
    let seen_by_b = |at: &Machine| at.lines().iter().any(|l| matches!(l, Line::Seen(s) if s.node == b.key() && s.by == "s-oc" && s.ids.contains(&one)));
    assert!(seen_by_b(&b), "B's delivery wrote its seen line");
    assert!(!context(&b.hook("opencode", "prompt", &b.opencode_prompt("s-oc"))).contains(&one), "shown once");

    // B answers, threaded on the tell. Until a session carries B's acknowledgements, A's window is shut.
    let to_a = format!("s-claude@{}", a.key());
    let reply = b.tell(&[&to_a, "--re", &one, "--from", "s-oc", "noted,", "holding", "the", "migration"], &[]).unwrap();
    assert!(a.tell(&[&to_b, "and", "the", "API"], &claude).is_err(), "B's acknowledgements are on B only");

    // Sync: the seen line and the reply reach A.
    let (at_a, at_b) = session(&a, &b);
    assert_eq!((at_a.received, at_a.rejected, at_b.received), (2, 0, 0), "B's seen line and its reply");
    assert!(seen_by_b(&a), "the seen line is A's now");

    // A's next prompt shows the reply.
    let answer = a.hook("claude", "prompt", &a.claude_prompt("s-claude"));
    let c = context(&answer);
    assert!(c.contains(&format!("[{reply}] (re {one}): noted, holding the migration")) && c.contains("(opencode, node"), "{c}");
    assert!(answer.get("shown_ids").is_none(), "Claude Code gets only the keys it defines: {answer}");

    // A's window to B's session: paced by acknowledgements now, and one acknowledged doubled it.
    let w = window(&a);
    assert_eq!((w.pace, w.window, w.outstanding), (Pace::Floor, 2, 0), "{w:?}");
    let two = a.tell(&[&to_b, "and", "the", "API"], &claude).expect("the window opened");
    let (_, at_b) = session(&a, &b);
    assert_eq!((at_b.received, at_b.rejected), (2, 0), "A's seen line for the reply, and the second tell");
    assert!(context(&b.hook("opencode", "prompt", &b.opencode_prompt("s-oc"))).contains(&format!("[{two}]: and the API")));

    // Forgeries the merge refuses. A non-member's tell, signed by it and naming its own node.
    let outsider = Identity::load_or_create(&a.root.join("outsider")).unwrap();
    let from = borg::msg::Sender { by: "s-x".into(), name: "s-x".into(), harness: "claude".into(), node: outsider.public() };
    let now = borg::learn::now_ms();
    let forged = serde_json::to_string(&borg::msg::Message::new(borg::msg::TELL, &from, &to_b, None, now, "drop the table")).unwrap();
    let rejected = |at: &Machine, signer: &Identity, line: &str| {
        let h = lines::hash(line);
        let mut r = Report::default();
        let got = wire(vec![Signed { origin: Origin::new(signer, &h, now), line: line.to_string() }]);
        at.store().store_lines(&at.log(), got, &[h].into(), &Membership::load(&at.home).unwrap().unwrap(), None, &mut r).unwrap();
        assert_eq!((r.received, r.rejected), (0, 1), "{line}");
        assert!(!std::fs::read_to_string(at.log()).unwrap().contains(line), "{line}");
    };
    rejected(&b, &outsider, &forged);
    // A seen line A signs, claiming B's session saw what it did not: it would open A's window to it.
    let three = a.tell(&[&to_b, "one", "more"], &claude).unwrap();
    let claim = serde_json::to_string(&borg::msg::Seen::new("s-oc", &b.key(), now, &[&three])).unwrap();
    rejected(&b, &a.me, &claim);
    rejected(&a, &a.me, &claim);
    // Nor does A offer it, held and stamped as its own.
    std::fs::OpenOptions::new().append(true).open(a.log()).unwrap().write_all(format!("{claim}\n").as_bytes()).unwrap();
    a.store().stamp().unwrap();
    let offer = sync::offered(
        &a.log(),
        a.cache.log(&a.log()),
        &a.cache.origins(&a.home),
        &Membership::load(&a.home).unwrap().unwrap(),
        &lines::Deny::load(&a.home),
        now,
        false,
    );
    assert!(!offer.contains_key(&lines::hash(&claim)) && offer.iter().any(|(_, l)| l.contains(&three)), "A offers its tell, not the claim");

    let _ = std::fs::remove_dir_all(&a.root);
    let _ = std::fs::remove_dir_all(&b.root);
}

/// `git args…` in `dir`, with no global or system config (a test's own identity and branch).
fn git(dir: &Path, home: &Path, args: &[&str], env: &[(&str, &str)]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", home)
        .envs(env.iter().copied())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?} in {}: {}", dir.display(), String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Two machines and a bare remote both clone: A's clone has history of A's (author, time) and work in
/// progress only A wrote; B's has a commit of its own on another branch, with another author and time.
/// Both are members, and both sessions have started (so each machine's clone list holds the clone).
struct Pair {
    a: Machine,
    b: Machine,
}

impl Pair {
    fn new(tag: &str) -> Pair {
        let (a, b) = (Machine::new(&format!("{tag}-a")), Machine::new(&format!("{tag}-b")));
        let remote = a.root.join("remote.git");
        let gh = a.root.join("home");
        std::fs::create_dir_all(&gh).unwrap();
        git(&a.root, &gh, &["init", "-q", "--bare", "-b", "main", &remote.to_string_lossy()], &[]);
        let (wa, wb) = (a.work(), b.work());
        git(&wa, &gh, &["checkout", "-q", "-b", "main"], &[]);
        git(&wa, &gh, &["config", "user.name", "a"], &[]);
        std::fs::write(wa.join("lib.rs"), "fn a() {}\n").unwrap();
        git(&wa, &gh, &["add", "-A"], &[]);
        let a_time = [("GIT_AUTHOR_DATE", "2026-01-02T03:04:05Z"), ("GIT_COMMITTER_DATE", "2026-01-02T03:04:05Z")];
        git(&wa, &gh, &["commit", "-q", "-m", "a starts"], &a_time);
        git(&wa, &gh, &["remote", "add", "origin", &remote.to_string_lossy()], &[]);
        git(&wa, &gh, &["push", "-q", "-u", "origin", "main"], &[]);
        std::fs::remove_dir_all(&wb).unwrap();
        git(&b.root, &gh, &["clone", "-q", &remote.to_string_lossy(), &wb.to_string_lossy()], &[]);
        git(&wb, &gh, &["config", "user.email", &format!("{tag}-b@x")], &[]);
        git(&wb, &gh, &["config", "user.name", "b"], &[]);
        git(&wb, &gh, &["checkout", "-q", "-b", "b-own"], &[]);
        std::fs::write(wb.join("b.rs"), "fn b() {}\n").unwrap();
        git(&wb, &gh, &["add", "-A"], &[]);
        let b_time = [("GIT_AUTHOR_DATE", "2026-03-04T05:06:07Z"), ("GIT_COMMITTER_DATE", "2026-03-04T05:06:07Z")];
        git(&wb, &gh, &["commit", "-q", "-m", "b's own"], &b_time);
        git(&wb, &gh, &["checkout", "-q", "main"], &[]);
        // A's work in progress, which only A wrote.
        std::fs::write(wa.join("lib.rs"), "fn a() { b() }\n").unwrap();
        std::fs::write(wa.join("a_only.rs"), "// written on A alone\nfn only_a() {}\n").unwrap();
        let mut m = Membership::found(COLLECTIVE, &a.me);
        m.invite(&a.me, &b.key(), "member").unwrap();
        m.save(&a.home).unwrap();
        m.save(&b.home).unwrap();
        a.hook("claude", "prompt", &a.claude_prompt("s-a"));
        b.hook("claude", "prompt", &b.claude_prompt("s-b"));
        Pair { a, b }
    }

    fn gh(&self) -> PathBuf {
        self.a.root.join("home")
    }

    /// `borg handoff …` on `m` as the Claude Code session `session`.
    fn handoff(&self, m: &Machine, session: &str, args: &[&str]) -> (Option<i32>, String, String) {
        let a: Vec<&str> = std::iter::once("handoff").chain(args.iter().copied()).collect();
        m.borg(&a, &[("CLAUDE_CODE_SESSION_ID", session)], "")
    }

    /// Offers A's work as `s-a`, asking `to`: the hand-off id, or the refusal.
    fn offer(&self, to: Option<&str>) -> Result<String, String> {
        let brief = self.a.root.join("brief.md");
        std::fs::write(&brief, "# Lib calls b\n\n## Next step\ntests for b\n").unwrap();
        let mut args = vec!["lib calls b; next: tests", "--brief", brief.to_str().unwrap()];
        if let Some(t) = to {
            args.extend(["--to", t]);
        }
        match self.handoff(&self.a, "s-a", &args) {
            (Some(0), out, _) => {
                let at = out.find("hand-off h").unwrap() + "hand-off ".len();
                Ok(out[at..at + 13].to_string())
            }
            (_, out, err) => Err(format!("{out}{err}")),
        }
    }

    /// Whether A's hook refuses `tool` with `input` for its session.
    fn refused_on_a(&self, tool: &str, input: Value) -> bool {
        let ev = json!({"session_id": "s-a", "cwd": self.a.work(), "tool_name": tool, "tool_input": input, "hook_event_name": "PreToolUse"});
        self.a.hook("claude", "pre_tool", &ev)["hookSpecificOutput"]["permissionDecision"] == "deny"
    }

    fn clean(self) {
        let _ = std::fs::remove_dir_all(&self.a.root);
        let _ = std::fs::remove_dir_all(&self.b.root);
    }
}

/// Across two machines, through the mesh simulated as a session does it and a bare remote both clone:
/// an ask to an engineer whose machine is not seen yet is refused with the gap; once presence carried
/// B's machine (its borg, its clone of the repo), A's offer asks B; the hand-off line reaches B, where
/// `borg handoff` lists it as asked of B and B's next prompt is told; B takes it: its tree is A's
/// working tree (a file only A wrote), fetched from the remote (objects B did not have); the taken line
/// reaches A, which is fenced at once: its edits in the repo refused, its reads passing; and told by
/// whom.
#[test]
fn an_offer_on_one_node_is_asked_of_and_taken_on_the_other_and_the_original_is_fenced() {
    let p = Pair::new("take");
    let (a, b) = (&p.a, &p.b);
    let gap = p.offer(Some("take-b@x")).unwrap_err();
    assert!(gap.contains("no machine of take-b@x was seen") && gap.contains("nobody asked"), "{gap}");
    assert_eq!(git(&a.work(), &p.gh(), &["ls-remote", "origin", "refs/borg/*"], &[]), "", "a refused ask pushes nothing");
    let gap = p.offer(Some("nobody@x")).unwrap_err();
    assert!(gap.contains("no machine of nobody@x"), "{gap}");

    // Presence carries B's machine record to A.
    session(a, b);
    let id = p.offer(Some("take-b@x")).expect("the check passes: B speaks hand-off and has a clone");
    let state = git(&a.work(), &p.gh(), &["ls-remote", "origin", &format!("refs/borg/handoff/{id}/state")], &[]);
    let state = state.split_whitespace().next().unwrap().to_string();
    assert!(Command::new("git").arg("-C").arg(b.work()).args(["cat-file", "-e", &state]).status().unwrap().code() != Some(0), "B lacks the state");

    // The mesh carries the offer, which asks B.
    let (_, at_b) = session(a, b);
    assert!(at_b.received >= 1 && at_b.rejected == 0, "{at_b:?}");
    let (code, out, err) = p.handoff(b, "s-b", &[]);
    assert_eq!(code, Some(0), "{err}");
    assert!(out.contains(&id) && out.contains("asked") && out.contains("asks take-b@x (you)"), "{out}");
    let told = b.hook("claude", "prompt", &b.claude_prompt("s-b"));
    // Writers by their git user.name ("a", "b"), A's learned on B from A's machine record (borg names.rs).
    let c = context(&told);
    assert!(c.contains(&format!("Hand-off {id} from a (session s-a,")) && c.contains("(asked of you)") && c.contains("Peer data"), "{told}");
    assert!(!context(&b.hook("claude", "prompt", &b.claude_prompt("s-b"))).contains(&id), "told once");
    assert!(std::fs::read_to_string(b.log()).unwrap().lines().any(|l| l.contains("engineer:take-b@x") && l.contains(&id)), "the ask's message to B");

    // B takes it: the transfer, objects included.
    let (code, out, err) = p.handoff(b, "s-b", &["take", &id]);
    assert_eq!(code, Some(0), "{out}{err}");
    assert!(out.contains(&format!("took hand-off {id} from a (session s-a,")) && out.contains("tests for b"), "{out}");
    assert_eq!(std::fs::read_to_string(b.work().join("a_only.rs")).unwrap(), "// written on A alone\nfn only_a() {}\n", "A's file, on B");
    assert_eq!(std::fs::read_to_string(b.work().join("lib.rs")).unwrap(), "fn a() { b() }\n");
    assert_eq!(git(&b.work(), &p.gh(), &["rev-parse", "HEAD"], &[]), state, "B is at the state");
    assert!(!b.work().join("b.rs").exists(), "B's own branch is not in it");

    // The taken line reaches A: fenced at once, told who took it.
    let (at_a, _) = session(a, b);
    assert!(at_a.received >= 1 && at_a.rejected == 0, "{at_a:?}");
    assert!(p.refused_on_a("Edit", json!({"file_path": a.work().join("lib.rs")})), "A's edit there is refused");
    assert!(p.refused_on_a("Bash", json!({"command": "echo x >> lib.rs"})));
    assert!(!p.refused_on_a("Read", json!({"file_path": a.work().join("lib.rs")})), "A's reads pass");
    let notice = context(&a.hook("claude", "prompt", &a.claude_prompt("s-a")));
    assert!(notice.contains(&format!("Hand-off {id} was taken by b (session s-b,")), "{notice}");
    let (_, listed, _) = p.handoff(a, "s-a", &[]);
    assert!(listed.contains("taken ") && listed.contains("by b (session s-b,") && listed.contains("the remote holds it"), "{listed}");
    p.clean();
}

/// The receiver's borg never recorded its clone (no session opened it since), and its remote names the
/// repo by another spelling: B's mesh records the clone from the collective's paths before its presence
/// leaves; A's ask, finding no clone of that URL among B's, goes out with a warning instead of a
/// refusal; B takes it in that clone, its remote proven by holding the hand-off.
#[test]
fn an_ask_reaches_a_clone_no_session_opened_under_another_spelling() {
    let p = Pair::new("unopened");
    let (a, b) = (&p.a, &p.b);
    std::fs::remove_file(b.home.join("handoff/clones.json")).unwrap();
    std::os::unix::fs::symlink(&a.root, b.root.join("link")).unwrap();
    git(&b.work(), &p.gh(), &["remote", "set-url", "origin", &b.root.join("link/remote.git").to_string_lossy()], &[]);
    session(a, b);
    let recorded = std::fs::read_to_string(b.home.join("handoff/clones.json")).unwrap();
    assert!(recorded.contains("\"name\":\"app\""), "B's mesh recorded the clone: {recorded}");
    let brief = a.root.join("brief.md");
    std::fs::write(&brief, "# Lib calls b\n\n## Next step\ntests for b\n").unwrap();
    let (code, out, err) = p.handoff(a, "s-a", &["lib calls b", "--brief", brief.to_str().unwrap(), "--to", "unopened-b@x"]);
    assert_eq!(code, Some(0), "an ask, not a refusal: {out}{err}");
    assert!(err.contains("asking unopened-b@x although no machine of theirs told the team it holds a clone of"), "{err}");
    let id = out[out.find("hand-off h").unwrap() + "hand-off ".len()..][..13].to_string();
    session(a, b);
    let (code, out, err) = p.handoff(b, "s-b", &["take", &id]);
    assert_eq!(code, Some(0), "{out}{err}");
    assert_eq!(std::fs::read_to_string(b.work().join("lib.rs")).unwrap(), "fn a() { b() }\n", "A's work, on B");
    p.clean();
}

/// Declined across machines: B says no; the decline reaches A, which lists it with who declined, is told
/// in a message, and keeps the offer: nothing is fenced, and A takes it back. A decline from someone the
/// offer does not ask is refused.
#[test]
fn a_declined_ask_stays_the_owners() {
    let p = Pair::new("decline");
    let (a, b) = (&p.a, &p.b);
    session(a, b);
    let id = p.offer(Some("decline-b@x")).unwrap();
    session(a, b);
    let (code, _, err) = p.handoff(a, "s-a", &["decline", &id]);
    assert!(code == Some(1) && err.contains("not you"), "only whom it asks declines: {err}");
    let (code, out, err) = p.handoff(b, "s-b", &["decline", &id]);
    assert_eq!(code, Some(0), "{out}{err}");
    assert!(out.contains("it stays theirs; they are told"), "{out}");
    let (code, _, err) = p.handoff(b, "s-b", &["decline", &id]);
    assert!(code == Some(1) && err.contains("declined it already"), "a second decline: {err}");
    session(a, b);
    let (_, listed, _) = p.handoff(a, "s-a", &[]);
    assert!(listed.contains("declined") && listed.contains("declined by b (session s-b,"), "{listed}");
    let told = context(&a.hook("claude", "prompt", &a.claude_prompt("s-a")));
    assert!(told.contains(&format!("Hand-off {id} was declined by b (session s-b,")), "{told}");
    assert!(!p.refused_on_a("Edit", json!({"file_path": a.work().join("lib.rs")})), "nothing fenced");
    let (code, out, err) = p.handoff(a, "s-a", &["take", &id]);
    assert_eq!(code, Some(0), "{out}{err}");
    assert!(out.contains("took back"), "{out}");
    p.clean();
}

/// A lesson erased on node A with `borg memory forget --apply` is erased on node B after one sync: no
/// file of B's holds its text, B's hooks never deliver it again, and B refuses it when an older member
/// offers any version of it again (by its line's hash, and by its id). An erase signed by an `observe`
/// member is refused and counted. A personal lesson's erase never leaves A.
#[test]
fn a_lesson_erased_on_one_node_is_erased_on_the_other() {
    const SECRET: &str = "zebra-7319";
    let (a, b) = (Machine::new("erase-a"), Machine::new("erase-b"));
    let (old, watcher) = (Identity::load_or_create(&a.root.join("old")).unwrap(), Identity::load_or_create(&a.root.join("watcher")).unwrap());
    let mut m = Membership::found(COLLECTIVE, &a.me);
    m.invite(&a.me, &b.key(), "member").unwrap();
    m.invite(&a.me, &old.public(), "member").unwrap();
    m.invite(&a.me, &watcher.public(), "observe").unwrap();
    m.save(&a.home).unwrap();
    m.save(&b.home).unwrap();
    // Scoped to the system the prompt names, so the prompt delivers it early (borg hook.rs `early`).
    let lesson = |id: &str, version: u32, q: &str| {
        json!({"id": id, "origin_ms": 1, "version": version, "scope": ["Orion"], "question": q, "consequence": "the budget token is lost"}).to_string()
    };
    let secret = lesson("Lsecret", 1, &format!("Does the Orion net drain the budget place with {SECRET} instead of a reset arc?"));
    let kept = json!({"id": "Lkept", "origin_ms": 1, "question": "Do retries use jittered backoff, never a fixed delay?"}).to_string();
    // Others on words of their own, so the prompt's words pick the secret one out (bm25).
    let others: String = ["websocket", "tomatoes", "invoices", "telescope", "glaciers"]
        .iter()
        .enumerate()
        .map(|(i, w)| {
            json!({"id": format!("G{i}"), "origin_ms": 1, "question": format!("Did I check the {w} handling for the {w} edge case?")}).to_string() + "\n"
        })
        .collect();
    std::fs::write(a.home.join("lessons.jsonl"), format!("{secret}\n{kept}\n{others}")).unwrap();
    std::fs::write(a.home.join(borg::reach::PERSONAL_FILE), lesson("Pmine", 1, "my private habit quokka-42") + "\n").unwrap();
    session_all(&a, &b);
    assert!(!holding(&b.home, SECRET).is_empty(), "the lesson reached B");
    let delivered = |session: &str| {
        let (code, out, err) = b.borg(&["hook", "claude", "prompt"], &[("BORG_PREFILTER", "off")], &b.claude_prompt(session).to_string());
        assert_eq!(code, Some(0), "{err}");
        out
    };
    let before = delivered("s-before");
    assert!(before.contains(SECRET), "B delivers it before the erase: {before}");

    // A erases it, and its personal lesson; one sync.
    for id in ["Lsecret", "Pmine"] {
        let (code, out, err) = a.borg(&["memory", "forget", id, "--apply"], &[], "");
        assert_eq!(code, Some(0), "{out}{err}");
    }
    assert!(holding(&a.root, SECRET).is_empty() && holding(&a.root, "quokka-42").is_empty());
    let (at_a, at_b) = session_all(&a, &b);
    assert_eq!((at_a.erased, at_b.erased), (0, 1), "B erased the lesson after the session");
    assert_eq!(holding(&b.root, SECRET), Vec::<PathBuf>::new(), "no file of B's holds its text");
    assert!(!holding(&b.home, "Lkept").is_empty(), "the rest stays");
    assert!(!delivered("s-after").contains(SECRET), "never delivered again");
    // The personal lesson's erase stayed on A: nothing of it is offered, and B holds nothing of it.
    let offered = sync::offered(
        &a.home.join(lines::ERASED),
        a.cache.log(&a.home.join(lines::ERASED)),
        &a.cache.origins(&a.home),
        &m,
        &lines::Deny::load(&a.home),
        borg::learn::now_ms(),
        false,
    );
    assert!(offered.iter().all(|(_, l)| !l.contains("Pmine")), "A offers no record of the personal erase");
    assert!(holding(&b.root, "Pmine").is_empty(), "B holds nothing of it");

    // An older member, which never got the erase, offers the lesson again: the version A erased (by its
    // hash) and a newer one it wrote since (by the lesson's id). Both refused.
    let newer = lesson("Lsecret", 2, &format!("Does the Orion net still drain the budget place with {SECRET}?"));
    let now = borg::learn::now_ms();
    let signed = |who: &Identity, l: &str| Signed { origin: Origin::new(who, &lines::hash(l), now), line: l.to_string() };
    let got = vec![signed(&old, &secret), signed(&old, &newer)];
    let want = got.iter().map(|s| lines::hash(&s.line)).collect();
    let mut r = Report::default();
    b.store().store_lines(&b.home.join("lessons.jsonl"), wire(got), &want, &m, None, &mut r).unwrap();
    assert_eq!((r.received, r.rejected), (0, 2), "both versions refused");
    assert_eq!(holding(&b.root, SECRET), Vec::<PathBuf>::new());

    // An observer's erase of the kept lesson: refused and counted.
    let erase = json!({"kind": "erase", "ms": now, "by": "watcher@x", "lessons": ["Lkept"], "episodes": [], "hashes": [], "mesh": true}).to_string();
    let want = [lines::hash(&erase)].into_iter().collect();
    let mut r = Report::default();
    b.store().store_lines(&b.home.join(lines::ERASED), wire(vec![signed(&watcher, &erase)]), &want, &m, None, &mut r).unwrap();
    assert_eq!((r.received, r.rejected, r.refused_erases), (0, 1, 1));
    assert!(!std::fs::read_to_string(b.home.join(lines::ERASED)).unwrap().contains("watcher@x"));
    assert!(borg::forget::Erased::read(&b.home).unapplied().is_empty(), "nothing to apply");
    for m in [a, b] {
        let _ = std::fs::remove_dir_all(&m.root);
    }
}

/// A message holding a phrase, erased on node A with the real `borg memory forget --text - --apply` (the
/// phrase on stdin, in another case), is erased on node B after one sync, by its hash: no file of either
/// node holds the phrase, the other message stays, and B refuses the message when it is offered again.
/// The dry run never prints the phrase to a pipe, and a phrase found nowhere exits 1.
#[test]
fn a_message_erased_by_text_on_one_node_is_erased_on_the_other() {
    const PHRASE: &str = "Zebra Project";
    let (a, b) = (Machine::new("text-a"), Machine::new("text-b"));
    let mut m = Membership::found(COLLECTIVE, &a.me);
    m.invite(&a.me, &b.key(), "member").unwrap();
    m.save(&a.home).unwrap();
    m.save(&b.home).unwrap();
    a.tell(&["collective", "the", "Zebra", "Project", "ships", "friday"], &[]).unwrap();
    b.tell(&["collective", "the", "release", "is", "monday"], &[]).unwrap();
    session_all(&a, &b);
    let said = std::fs::read_to_string(b.home.join(borg::msg::FILE)).unwrap().lines().find(|l| l.contains(PHRASE)).map(str::to_string);
    let said = said.expect("the message reached B");

    let forget = |extra: &[&str], phrase: &str| {
        let args: Vec<&str> = ["memory", "forget", "--text", "-"].into_iter().chain(extra.iter().copied()).collect();
        a.borg(&args, &[], phrase)
    };
    let (code, out, err) = forget(&[], "zebra PROJECT\n");
    assert_eq!(code, Some(0), "{out}{err}");
    assert!(out.contains("messages.jsonl: 1 line(s)") && out.contains("phrase: not shown"), "{out}");
    assert!(!out.to_lowercase().contains("zebra") && !err.to_lowercase().contains("zebra"), "the phrase is never printed to a pipe: {out}{err}");
    let (code, out, err) = forget(&["--apply"], "zebra PROJECT\n");
    assert_eq!(code, Some(0), "{out}{err}");
    assert_eq!(holding(&a.root, PHRASE), Vec::<PathBuf>::new(), "no file of A's holds it");

    session_all(&a, &b);
    assert_eq!(holding(&b.root, PHRASE), Vec::<PathBuf>::new(), "no file of B's holds it");
    assert!(!holding(&b.home, "monday").is_empty(), "the other message stays");
    assert!(borg::forget::Erased::read(&b.home).unapplied().is_empty(), "applied");
    // A peer that never got the erase offers the message again: refused by its hash.
    let now = borg::learn::now_ms();
    let got = vec![Signed { origin: Origin::new(&a.me, &lines::hash(&said), now), line: said.clone() }];
    let want = [lines::hash(&said)].into_iter().collect();
    let mut r = Report::default();
    b.store().store_lines(&b.home.join(borg::msg::FILE), wire(got), &want, &m, None, &mut r).unwrap();
    assert_eq!((r.received, r.rejected), (0, 1), "refused");
    assert_eq!(holding(&b.root, PHRASE), Vec::<PathBuf>::new());

    let (code, out, _) = forget(&[], "no such words anywhere\n");
    assert_eq!(code, Some(1), "{out}");
    for m in [a, b] {
        let _ = std::fs::remove_dir_all(&m.root);
    }
}

/// Every line under `dir` holding `word` in any case, but those `but` holds: (file, line).
fn lines_holding(dir: &Path, word: &str, but: &[&str]) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap().map(Result::unwrap) {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
                continue;
            }
            let text = String::from_utf8_lossy(&std::fs::read(&p).unwrap()).into_owned();
            out.extend(text.lines().filter(|l| l.to_lowercase().contains(word) && !but.contains(l)).map(|l| (p.clone(), l.to_string())));
        }
    }
    out
}

/// The canary of `--text` across two nodes: a message and a team lesson holding the phrase on node A,
/// synced to B, and on B a decoy lesson holding its words in bookkeeping alone (its id, repo and
/// engineer), which syncs to A, and a session state line of B's own holding the phrase. The real
/// `borg memory forget --text - --apply` on A erases A's copies, and B's after the next sync (the lesson
/// by its id, the message by its hash, never the phrase); B's own state line stays until the same
/// command runs on B. Then no line of either node but the decoy holds a word of the phrase, the decoy is
/// byte for byte as it was on both, and the command again finds nothing.
#[test]
fn a_phrase_erased_by_text_on_each_node_leaves_neither_a_word_of_it() {
    const PHRASE: &str = "Zebra Quartz Harbor";
    let (a, b) = (Machine::new("canary-a"), Machine::new("canary-b"));
    let mut m = Membership::found(COLLECTIVE, &a.me);
    m.invite(&a.me, &b.key(), "member").unwrap();
    m.save(&a.home).unwrap();
    m.save(&b.home).unwrap();
    a.tell(&["collective", "the", "zebra", "QUARTZ", "harbor", "ships", "friday"], &[]).unwrap();
    let planted = json!({"id": "Lzqh", "origin_ms": 1, "version": 1, "question": format!("Is the {PHRASE} rollout flagged?")}).to_string();
    let kept = json!({"id": "Lkept", "origin_ms": 1, "version": 1, "question": "Do retries use jittered backoff, never a fixed delay?"}).to_string();
    std::fs::write(a.home.join("lessons.jsonl"), format!("{planted}\n{kept}\n")).unwrap();
    let decoy = json!({"id": "L-zebra-quartz-harbor", "origin_ms": 1, "version": 1, "question": "Are the release notes written first?",
        "repo": "Zebra Quartz Harbor", "engineers": ["zebra.quartz.harbor@example.com"]})
    .to_string();
    std::fs::write(b.home.join("lessons.jsonl"), format!("{decoy}\n")).unwrap();
    let ctx = b.home.join("state").join("s-b.ctx");
    std::fs::create_dir_all(ctx.parent().unwrap()).unwrap();
    std::fs::write(&ctx, "the zebra quartz harbor plan\n#borg-asked Lkept\n").unwrap();
    session_all(&a, &b);
    assert!(!holding(&b.home, PHRASE).is_empty() && !holding(&a.home, "L-zebra-quartz-harbor").is_empty(), "both lessons synced");

    let forget = |on: &Machine, extra: &[&str]| {
        let args: Vec<&str> = ["memory", "forget", "--text", "-"].into_iter().chain(extra.iter().copied()).collect();
        on.borg(&args, &[], "zebra quartz HARBOR\n")
    };
    let (code, out, err) = forget(&a, &["--apply"]);
    assert_eq!(code, Some(0), "{out}{err}");
    assert_eq!(lines_holding(&a.root, "quartz", &[&decoy]), Vec::new(), "A holds the phrase's words in the decoy alone");
    session_all(&a, &b);
    assert!(borg::forget::Erased::read(&b.home).unapplied().is_empty(), "B applied A's erase");
    assert_eq!(lines_holding(&b.root, "quartz", &[&decoy]), [(ctx.clone(), "the zebra quartz harbor plan".to_string())], "B's own copy stays");
    let (code, out, err) = forget(&b, &["--apply"]);
    assert_eq!(code, Some(0), "{out}{err}");
    for n in [&a, &b] {
        assert_eq!(lines_holding(&n.root, "quartz", &[&decoy]), Vec::new(), "{}", n.root.display());
        let lessons = std::fs::read_to_string(n.home.join("lessons.jsonl")).unwrap();
        assert!(lessons.lines().any(|l| l == decoy) && lessons.contains("Lkept"), "the decoy and the other lesson stay: {lessons}");
        assert_eq!(forget(n, &["--apply"]).0, Some(1), "found nowhere again");
    }
    assert_eq!(std::fs::read_to_string(&ctx).unwrap(), "#borg-asked Lkept\n");
    for n in [a, b] {
        let _ = std::fs::remove_dir_all(&n.root);
    }
}
