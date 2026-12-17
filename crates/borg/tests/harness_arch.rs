//! The harness abstraction's gates that need no tools (docs/harnesses.md, scripts/arch.sh prints the
//! rest): outside `src/harness/` no code branches on a harness's name (M1; the deferred files in
//! [`M1_DEFERRED`] aside), and `harness::ALL` is the one table of harness names (M2). Every harness module
//! is in it, and docs/harnesses.md names every answer key only an adapter gets.

// Not production code: tests, benches and examples may unwrap, expect and panic (docs/design/errors.md).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable)]

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use regex::Regex;

fn src() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(rust_files(&p));
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
    out.sort();
    out
}

/// `path`'s lines before its unit tests, numbered from 1.
fn code_lines(path: &Path) -> Vec<(usize, String)> {
    let text = std::fs::read_to_string(path).unwrap();
    text.lines().take_while(|l| !l.starts_with("#[cfg(test)]")).enumerate().map(|(i, l)| (i + 1, l.to_string())).collect()
}

fn outside_harness() -> Vec<PathBuf> {
    rust_files(&src()).into_iter().filter(|p| !p.starts_with(src().join("harness"))).collect()
}

const NAMES: &str = "claude|omp|opencode|codex|antigravity|sim";
const VARIANTS: &str = "Claude|Omp|Opencode|Codex|Antigravity|Sim";

/// Files that still branch per harness, each a follow-up of its own (docs/harnesses.md): borg's model
/// runners (runner.rs, `Runner::Claude => …`) and the import of other agents' history (assimilate*.rs,
/// `Source::Claude => …`). M1 does not count them; scripts/arch.sh reports their branches apart.
const M1_DEFERRED: &[&str] = &["runner.rs", "assimilate.rs", "assimilate_dir.rs"];

#[test]
fn m1_no_code_outside_the_harness_modules_branches_on_a_harness_name() {
    // A comparison or match arm on a name, or on an enum variant named after a harness (any enum's).
    let branch = Regex::new(&format!(r#""({NAMES})"\s*(=>|\||==)|(==|!=)\s*"({NAMES})"|\b\w+::({VARIANTS})\s*=>|(==|!=)\s*\w+::({VARIANTS})\b"#)).unwrap();
    let mut found = Vec::new();
    for f in outside_harness().into_iter().filter(|f| !M1_DEFERRED.iter().any(|d| f.ends_with(d))) {
        let text = std::fs::read_to_string(&f).unwrap();
        for (i, l) in text.lines().enumerate() {
            if branch.is_match(l) {
                found.push(format!("{}:{}: {}", f.display(), i + 1, l.trim()));
            }
        }
    }
    assert!(found.is_empty(), "ask the harness's Caps, wiring or methods instead (src/harness/mod.rs):\n{}", found.join("\n"));
    // The regex sees what it is meant to: a branch on another enum's variant, in a deferred file.
    let runner = std::fs::read_to_string(src().join("runner.rs")).unwrap();
    assert!(runner.lines().any(|l| branch.is_match(l)), "runner.rs branches per runner today");
}

/// Model runners (runner.rs, borg's own model calls through a CLI) are not harnesses yet: folding
/// them into the trait is a follow-up (docs/harnesses.md).
const NOT_HARNESS_TABLES: &[&str] = &["runner.rs"];

#[test]
fn m2_all_is_the_one_table_of_harness_names() {
    // A row of a name table (a variant or type mapped to a harness's name), or a list of names.
    let row = Regex::new(&format!(r#"=>\s*"({NAMES})"\s*,?\s*$"#)).unwrap();
    let name = Regex::new(&format!(r#""({NAMES})""#)).unwrap();
    let list = |l: &str| name.captures_iter(l).map(|c| c[1].to_string()).collect::<std::collections::BTreeSet<_>>().len() >= 2;
    let mut tables = Vec::new();
    for f in outside_harness() {
        let rows = code_lines(&f).into_iter().filter(|(_, l)| row.is_match(l) || list(l)).count();
        let file = f.file_name().unwrap().to_string_lossy().into_owned();
        if rows > 0 && !NOT_HARNESS_TABLES.contains(&file.as_str()) {
            tables.push(format!("{} ({rows} rows)", f.display()));
        }
    }
    assert!(tables.is_empty(), "harness names live in harness::ALL only:\n{}", tables.join("\n"));
    let enums: Vec<String> =
        rust_files(&src()).into_iter().filter(|f| code_lines(f).iter().any(|(_, l)| l.contains("enum Harness"))).map(|f| f.display().to_string()).collect();
    assert!(enums.is_empty(), "no harness enum beside the trait: {enums:?}");
}

#[test]
fn every_harness_module_is_registered_in_all() {
    let dir = src().join("harness");
    let all = std::fs::read_to_string(dir.join("mod.rs")).unwrap();
    let all = all.lines().find(|l| l.starts_with("pub static ALL")).expect("pub static ALL in harness/mod.rs").to_string();
    let imp = Regex::new(r"impl Harness for (\w+)").unwrap();
    let mut modules = 0;
    for f in rust_files(&dir) {
        let text = std::fs::read_to_string(&f).unwrap();
        for c in imp.captures_iter(&text) {
            let module = f.file_stem().unwrap().to_string_lossy();
            assert!(all.contains(&format!("&{module}::{}", &c[1])), "{} implements Harness but is not in ALL: {all}", f.display());
            modules += 1;
        }
    }
    assert_eq!(modules, borg::harness::ALL.len(), "one module per harness");
}

/// The answer keys only an adapter gets (harness/mod.rs `for_harness`, `Harness::answer`'s default,
/// takes them out for a `CommandHooks` harness, which parses the answer itself) are each named in
/// docs/harnesses.md, so the page that says what an adapter reads from borg's answer keeps up with what
/// borg sends.
#[test]
fn docs_name_every_answer_key_only_an_adapter_gets() {
    let registry = std::fs::read_to_string(src().join("harness/mod.rs")).unwrap();
    let body: Vec<&str> = registry.lines().skip_while(|l| !l.starts_with("pub fn for_harness(")).take_while(|l| *l != "}").collect();
    let key = Regex::new(r#"shift_remove\("(\w+)"\)"#).unwrap();
    let keys: Vec<String> = body.iter().flat_map(|l| key.captures_iter(l).map(|c| c[1].to_string())).collect();
    assert!(!keys.is_empty(), "harness/mod.rs `for_harness` removes no key this test can read: follow it");
    let doc = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/harnesses.md")).unwrap();
    let missing: Vec<&String> = keys.iter().filter(|k| !doc.contains(&format!("`\"{k}\"`"))).collect();
    assert!(missing.is_empty(), "docs/harnesses.md does not name {missing:?}, sent to adapters only (harness/mod.rs `for_harness`)");
}

/// The files that spell a stop answer's shape on purpose: `stop_shape_cli.rs` pins each harness's shape,
/// and this file holds the patterns that find the others.
const SHAPE_PINS: &[&str] = &["stop_shape_cli.rs", "harness_arch.rs"];

/// Whether a call's argument `arg` is a command's output (`out`, `r.out`, `stdout`).
fn is_output(arg: &str) -> bool {
    Regex::new(r"\b(out|stdout)\b").unwrap().is_match(arg)
}

/// The functions in `text` that return a `Value` parsed from a command's output (a test's own `hook`
/// that answers JSON): what they return is an answer as much as a `from_str(out)` is.
fn output_fns(text: &str) -> HashSet<String> {
    let head = Regex::new(r"^\s*(?:pub\s+)?fn\s+(\w+)\(.*->\s*(?:Option<)?(?:serde_json::)?Value>?\s*\{").unwrap();
    let mut found = HashSet::new();
    let mut current: Option<String> = None;
    for l in text.lines() {
        if let Some(c) = head.captures(l) {
            current = Some(c[1].to_string());
        } else if l == "}" {
            current = None;
        }
        if l.contains("from_str") && is_output(l) {
            found.extend(current.clone());
        }
    }
    found
}

/// The names `text` binds to an answer, line by line: a `let` of `serde_json::from_str` over a command's
/// output or of an [`output_fns`] call marks its name, any other `let` of the name clears it. Each line
/// comes with the names marked once it is read.
fn answers_by_line(text: &str) -> Vec<HashSet<String>> {
    let binding = Regex::new(r"let\s+(?:mut\s+)?(\w+)\s*(?::[^=]+)?=\s*(.*)$").unwrap();
    let call = Regex::new(r"^&?(\w+)\(").unwrap();
    let fns = output_fns(text);
    let mut marked = HashSet::new();
    let mut out = Vec::new();
    for l in text.lines() {
        if let Some(c) = binding.captures(l) {
            let rhs = &c[2];
            let parsed = rhs.contains("serde_json::from_str") && is_output(rhs);
            let returned = call.captures(rhs).is_some_and(|f| fns.contains(&f[1]));
            if parsed || returned {
                marked.insert(c[1].to_string());
            } else {
                marked.remove(&c[1]);
            }
        }
        out.push(marked.clone());
    }
    out
}

/// The code lines of `text` (comments aside) that read a stop answer by its shape: the block's literal, a top-level
/// `reason` or `decision` of an answer ([`answers_by_line`], or a parse read in place), or a
/// `round(..).is_none()`, which a garbled answer passes.
fn shape_reads(text: &str) -> Vec<(usize, String)> {
    let literal = Regex::new(r#"decision\\?"\s*:\s*\\?"block|contains\(\s*"(?:\\")?(?:block|decision)(?:\\")?"\s*\)"#).unwrap();
    let key = Regex::new(r#"\b(\w+)(?:\[|\.get\()\s*"(?:reason|decision)"\s*[\])]"#).unwrap();
    let in_place = Regex::new(r#"from_str[^;]*\b(?:out|stdout)\b[^;]*\)\s*(?:\.unwrap\(\))?\s*\[\s*"(?:reason|decision)""#).unwrap();
    let negative = Regex::new(r"\bround\(.*\)\.is_none\(\)").unwrap();
    let marked = answers_by_line(text);
    let mut found = Vec::new();
    for ((i, l), names) in text.lines().enumerate().zip(&marked).filter(|((_, l), _)| !l.trim_start().starts_with("//")) {
        let read = key.captures_iter(l).any(|c| names.contains(&c[1]));
        if read || literal.is_match(l) || in_place.is_match(l) || negative.is_match(l) {
            found.push((i + 1, l.trim().to_string()));
        }
    }
    found
}

/// A stop that continues the turn has one shape per harness (a block; Claude Code's Stop
/// `additionalContext` from 2.1.163), so a test asks `borg::harness::continues` whether and with what
/// the turn goes on (tests/common `round`, and `no_round` for "it ends": nothing, or JSON with no
/// round, from a hook that exited 0). Only [`SHAPE_PINS`] spell a shape. A test that read the block's
/// `reason` would pass today on a transcript that names no version and break on one that names 2.1.163.
#[test]
fn no_test_reads_a_stop_answer_by_its_shape() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut found = Vec::new();
    for f in rust_files(&tests).into_iter().filter(|f| !SHAPE_PINS.iter().any(|p| f.ends_with(p))) {
        let text = std::fs::read_to_string(&f).unwrap();
        found.extend(shape_reads(&text).into_iter().map(|(n, l)| format!("{}:{n}: {l}", f.display())));
    }
    assert!(found.is_empty(), "read a stop answer through tests/common `round`/`no_round` or `borg::harness::continues`:\n{}", found.join("\n"));
    // The patterns see what they are meant to, and leave a record's own `reason` alone.
    let shaped = "let v: Value = serde_json::from_str(out.trim()).unwrap();\nlet r = v[\"reason\"].as_str();\n\
                  assert!(round(&out).is_none());\nlet w = hook(&root);\nw.get(\"decision\");\nlet n = serde_json::from_str::<Value>(&out).unwrap()[\"reason\"];\n";
    let with_hook = format!("fn hook(root: &Path) -> Option<Value> {{\n    serde_json::from_str(out.trim()).ok()\n}}\n{shaped}");
    assert_eq!(shape_reads(&with_hook).into_iter().map(|(n, _)| n).collect::<Vec<_>>(), [5, 6, 8, 9], "{with_hook}");
    let records = "let route = log.iter().find(|o| o[\"kind\"] == \"route\").unwrap();\nroute[\"reason\"].as_str();\n\
                   let v: Value = serde_json::from_str(out.trim()).unwrap();\nlet v = records(&root)[0].clone();\nv[\"reason\"].as_str();\n";
    assert!(shape_reads(records).is_empty(), "{:?}", shape_reads(records));
}

/// One function of a test file: its name, its `fn` line and its last line (0-based). A function runs
/// to the line before the next `fn`, so a closure, and a helper's own `#[test]` attribute, belong to the
/// function before them.
struct Span {
    name: String,
    first: usize,
    last: usize,
}

fn spans(lines: &[&str]) -> Vec<Span> {
    let head = Regex::new(r"^\s*(?:pub(?:\([^)]*\))?\s+)?fn\s+(\w+)").unwrap();
    let mut out: Vec<Span> = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if let Some(c) = head.captures(l) {
            if let Some(prev) = out.last_mut() {
                prev.last = i - 1;
            }
            out.push(Span { name: c[1].to_string(), first: i, last: lines.len() - 1 });
        }
    }
    out
}

/// Whether one of `span`'s lines asserts an exit: `assert` with `.status`, `.success()`, `.code()` or a
/// `code`.
fn asserts_exit(lines: &[&str], span: &Span) -> bool {
    let exit = Regex::new(r"\.status\b|\.success\(\)|\.code\(\)|\bcode\b").unwrap();
    lines[span.first..=span.last].iter().any(|l| l.contains("assert") && exit.is_match(l))
}

/// The hook runs of a test file and what they go through: the lines that spell a `["hook", …]` argument,
/// the `let` arrays among them and the closures that assert nothing on their line. A function that returns
/// the running `Child` of a run hands it, and the exit, on: each line that calls it is the run instead.
struct Runs {
    lines: Vec<usize>,
    arrays: Vec<String>,
    closures: Vec<String>,
}

fn runs(lines: &[&str], spans: &[Span]) -> Runs {
    let hook = Regex::new(r#"\[\s*"hook"\s*,"#).unwrap();
    let named = Regex::new(r"^\s*let\s+(\w+)\s*=\s*(\[|(?:move\s*)?\|)").unwrap();
    let mut r = Runs { lines: Vec::new(), arrays: Vec::new(), closures: Vec::new() };
    for (i, l) in lines.iter().enumerate().filter(|(_, l)| hook.is_match(l)) {
        r.lines.push(i);
        match named.captures(l) {
            Some(c) if &c[2] == "[" => r.arrays.push(c[1].to_string()),
            Some(c) if !l.contains("assert") => r.closures.push(c[1].to_string()),
            _ => {}
        }
    }
    for s in spans.iter().filter(|s| lines[s.first].contains("-> Child")) {
        let inside = |i: &usize| (s.first..=s.last).contains(i);
        if r.lines.iter().any(inside) {
            let call = Regex::new(&format!(r"\b{}\(", s.name)).unwrap();
            r.lines.retain(|i| !inside(i));
            r.lines.extend((0..lines.len()).filter(|&i| i != s.first && call.is_match(lines[i])));
        }
    }
    r
}

/// Whether the hook run on line `i` reaches an assertion of its exit: in the function it is written in,
/// or in a function of the file that the line calls.
fn run_checked(lines: &[&str], spans: &[Span], i: usize) -> bool {
    let call = Regex::new(r"(\w+)\(").unwrap();
    let within = spans.iter().rev().find(|s| s.first <= i).is_some_and(|s| asserts_exit(lines, s));
    within || call.captures_iter(lines[i]).any(|c| spans.iter().any(|s| s.name == c[1] && asserts_exit(lines, s)))
}

/// Whether line `l` takes the result of a hook run (`["hook", …]`, one of `r`'s arrays, or a call of one of
/// its closures), and so the exit with it.
fn takes_a_run(l: &str, r: &Runs) -> bool {
    let word = |n: &String| Regex::new(&format!(r"\b{n}\b")).unwrap().is_match(l);
    let called = |n: &String| Regex::new(&format!(r"\b{n}\(")).unwrap().is_match(l);
    Regex::new(r#"\[\s*"hook"\s*,"#).unwrap().is_match(l) || r.arrays.iter().any(word) || r.closures.iter().any(called)
}

/// The code lines of a test file (comments blanked) where a hook's exit goes unchecked, which an empty
/// output from a crashed hook would pass for "nothing to say":
/// - a hook run (see [`runs`]) that no assertion of an exit reaches ([`run_checked`]);
/// - a `let (…, _)` that binds a hook run's result and drops its last element, where the runners in these
///   tests that return a tuple put the exit;
/// - a statement that drops a hook run's whole result through a closure of the file.
///
/// O(lines × (runs + arrays + closures)) per file.
fn unchecked_hook_runs(text: &str) -> Vec<(usize, String)> {
    let lines: Vec<&str> = text.lines().map(|l| if l.trim_start().starts_with("//") { "" } else { l }).collect();
    let spans = spans(&lines);
    let r = runs(&lines, &spans);
    let dropped = Regex::new(r"^\s*let\s+\([^)]*,\s*_\s*\)\s*=").unwrap();
    let discarded = Regex::new(r"^\s*(\w+)\(.*\);\s*$").unwrap();
    let mut found: Vec<usize> = r.lines.iter().copied().filter(|&i| !run_checked(&lines, &spans, i)).collect();
    for (i, l) in lines.iter().enumerate() {
        let through_closure = discarded.captures(l).is_some_and(|c| r.closures.iter().any(|n| *n == c[1]));
        if (dropped.is_match(l) && takes_a_run(l, &r)) || through_closure {
            found.push(i);
        }
    }
    found.sort_unstable();
    found.dedup();
    found.into_iter().map(|i| (i + 1, lines[i].trim().to_string())).collect()
}

/// A hook fails open with exit 0, so a test that drops its exit passes an empty output from a crash (a
/// panic, exit 101) for "nothing to say", and a "no round" check through it proves nothing. Every hook
/// run under `crates/borg/tests` reaches an assertion of its exit (`tests/common`'s `borg_as` holds one),
/// and no binding drops it.
#[test]
fn every_hook_run_in_the_tests_checks_its_exit() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut found = Vec::new();
    for f in rust_files(&tests).into_iter().filter(|f| !f.ends_with("harness_arch.rs")) {
        let text = std::fs::read_to_string(&f).unwrap();
        found.extend(unchecked_hook_runs(&text).into_iter().map(|(n, l)| format!("{}:{n}: {l}", f.display())));
    }
    assert!(found.is_empty(), "assert the hook's exit where it runs (tests/common `borg_as`):\n{}", found.join("\n"));
    // The rules see what they are meant to, and leave a checked run alone.
    let crashed = "fn borg(root: &Path, event: &str) -> String {\n    c.args([\"hook\", \"claude\", event]);\n    \
                   String::from_utf8_lossy(&child.wait_with_output().unwrap().stdout).into()\n}\n";
    assert_eq!(lines_of(crashed), [2], "a runner that drops the exit");
    let checked = "fn borg(root: &Path, event: &str) -> String {\n    c.args([\"hook\", \"claude\", event]);\n    \
                   let out = child.wait_with_output().unwrap();\n    assert!(out.status.success());\n    stdout\n}\n\
                   fn t() {\n    assert_eq!(borg(&root, \"stop\").trim(), \"\");\n}\n";
    assert_eq!(lines_of(checked), Vec::<usize>::new(), "a runner that asserts it");
    let generic = "fn borg(args: &[&str]) -> (String, Option<i32>) {\n    (out, code)\n}\nfn t() {\n    \
                   let hook = [\"hook\", \"claude\", \"stop\"];\n    let (out, code) = borg(&hook);\n    assert_eq!(code, Some(0));\n    \
                   let (again, _) = borg(&hook);\n    let event = |e| borg(&[\"hook\", \"claude\", e]);\n    event(\"prompt\");\n}\n";
    assert_eq!(lines_of(generic), [8, 10], "a dropped exit, by binding or by statement");
    let handed = "fn waiter() -> Child {\n    command(&[\"hook\", \"claude\", \"wait\"]).spawn().unwrap()\n}\n\
                  fn t() {\n    let out = waiter().wait_with_output().unwrap();\n    assert_eq!(out.status.code(), Some(2));\n}\n\
                  fn u() {\n    waiter().wait().unwrap();\n}\n";
    assert_eq!(lines_of(handed), [9], "a running hook handed to a caller that drops its exit");
}

fn lines_of(text: &str) -> Vec<usize> {
    unchecked_hook_runs(text).into_iter().map(|(n, _)| n).collect()
}
