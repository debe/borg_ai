//! borg: a shared memory for coding agents.
//!
//! The command line. Every command, its help rows and its completions come from one table
//! (completions.rs); `borg help` lists them and `borg debug help` the evaluation tools. Hooks run
//! `borg hook <harness> <event>` with the harness's event on stdin; every harness speaks one canonical,
//! Claude-shaped event and gets Claude-shaped output, adapters translate both ways. The environment
//! variables are in docs/configuration.md.
//!
//! Hooks always fail open: any error lets the drone continue untouched.

use std::io::Read;

use borg::{collective, conscience, expert, harness, install, learn, outcome, prefilter};
use serde_json::{Value, json};

/// The search facets (facets.rs) of the lessons a learn run appended to `store` after byte `from`: one
/// model call each, the new wording of a merge included (a merge clears the old facets).
fn facets_for_written(store: &std::path::Path, from: u64) {
    let ids = borg::facets::appended_ids(store, from);
    if ids.is_empty() || !borg::facets::enabled() {
        return;
    }
    let r = borg::facets::fill(store, Some(&ids), true, &|prompt: &str, schema: &Value| learn::ask_model(prompt, schema), borg::runner::JOBS, learn::now_ms());
    if r.written > 0 || !r.failed.is_empty() {
        println!(
            "facets written for {} lessons (${:.4}){}",
            r.written,
            r.cost_usd,
            if r.failed.is_empty() { String::new() } else { format!("; {} failed, `borg facets --apply` retries", r.failed.len()) }
        );
    }
}

/// The retrieval cues (cues.rs) of the lessons a learn run appended to `store` after byte `from`: one
/// model call each, a merge's new wording included; logged as a shadow score only (pools.rs).
fn cues_for_written(store: &std::path::Path, from: u64) {
    let ids = borg::facets::appended_ids(store, from);
    if ids.is_empty() || !borg::cues::enabled() || !learn::learning() {
        return;
    }
    let ask = |prompt: &str, schema: &Value| learn::ask_model_for("cues", prompt, schema);
    let r = borg::cues::fill(store, Some(&ids), true, &ask, borg::runner::JOBS, learn::now_ms());
    if r.written > 0 {
        println!("cues written for {} lessons (${:.4})", r.written, r.cost_usd);
    }
    if !r.failed.is_empty() {
        eprintln!("borg learn: no cues for {} lessons, `borg cues --apply` retries", r.failed.len());
    }
}

/// Whether `stream` is a terminal (bold headings only there, and never with NO_COLOR).
fn atty(stream: impl std::io::IsTerminal) -> bool {
    std::env::var_os("NO_COLOR").is_none() && stream.is_terminal()
}

/// `borg help` (`debug`: `borg debug help`): the table's commands by group, one line per help row.
/// `HARNESS` stands for the harnesses' names (harness/mod.rs `ALL`).
fn help(color: bool, debug: bool) -> String {
    use borg::completions::{Command, DEBUG, GROUPS};
    let bold = |t: &str| if color { format!("\x1b[1m{t}\x1b[0m") } else { t.to_string() };
    let names = harness::names("|");
    let line = |c: &Command, args: &str| format!("{} {args}", c.name).trim_end().replace("HARNESS", &names);
    let groups: Vec<(&str, &[Command])> = if debug { vec![("Debugging and evaluation", DEBUG)] } else { GROUPS.to_vec() };
    let width = groups.iter().flat_map(|(_, cmds)| cmds.iter().flat_map(|c| c.help.iter().map(|(args, _)| line(c, args).chars().count()))).max().unwrap_or(0);
    let (title, usage) = match debug {
        true => ("borg debug: evaluation and debugging tools, not for everyday use", "borg debug <command> [options]"),
        false => ("borg: a shared memory for coding agents", "borg <command> [options]"),
    };
    let mut out = format!("{}\n\n{} {usage}\n", bold(title), bold("Usage:"));
    for (group, cmds) in &groups {
        out.push_str(&format!("\n{}\n", bold(group)));
        for c in *cmds {
            for (args, what) in c.help {
                out.push_str(&format!("  {:<width$}  {what}\n", line(c, args)));
            }
        }
    }
    out.push('\n');
    if !debug {
        out.push_str("Evaluation and debugging tools: borg debug help\n");
    }
    out.push_str("More: docs/commands.md, or https://github.com/debe/borg_ai\n");
    out
}

/// `borg [debug] <command> … --help` (or `-h`): that command's rows of the help, so asking how a
/// command works never runs it. None when no argument asks, for a command not in `cmds`, and for `mesh`
/// and `web`, whose own binaries answer `--help`.
fn command_help<'a>(mut cmds: impl Iterator<Item = &'a borg::completions::Command>, args: &[&str], prefix: &str) -> Option<String> {
    let [name, rest @ ..] = args else { return None };
    if !rest.iter().any(|a| matches!(*a, "--help" | "-h")) || matches!(*name, "mesh" | "web") {
        return None;
    }
    let c = cmds.find(|c| c.name == *name)?;
    let names = harness::names("|");
    Some(
        c.help
            .iter()
            .map(|(args, what)| format!("usage: {prefix}{}\n  {what}\n", format!("{} {args}", c.name).trim_end().replace("HARNESS", &names)))
            .collect(),
    )
}

/// Runs `borg-<part>` (beside this borg, else on PATH) in place of this process.
fn exec(part: &str, args: &[&str]) -> ! {
    use std::os::unix::process::CommandExt;
    let bin = format!("borg-{part}");
    let err = std::process::Command::new(borg::install::sibling(part).unwrap_or_else(|| bin.clone().into())).args(args).exec();
    eprintln!("borg {part}: cannot run {bin} ({err}); cargo install {bin} --locked");
    std::process::exit(1);
}

/// `borg collective [DIR]`: which collective a directory belongs to (default: the current one), and
/// whether it may sync. Routing compares path text, so a relative argument ("." or "../x") is made
/// absolute first, as hooks' cwd is.
fn collective_cmd(rest: &[&str]) {
    let dir = rest.first().map_or_else(|| std::env::current_dir().unwrap_or_default(), std::path::PathBuf::from);
    let cwd = std::path::absolute(&dir).unwrap_or(dir).display().to_string();
    match collective::load() {
        Err(e) => println!("off (invalid config: {e})"),
        Ok(cfg) => match &collective::route(cfg.as_ref(), &cwd, &learn::home()) {
            collective::Route::Off => println!("off: {cwd} belongs to no collective; hooks do nothing here"),
            r @ collective::Route::Collective { name, home, share } => {
                println!("{name} ({share:?}, may sync: {}) store {}", collective::may_sync(r), home.display());
            }
        },
    }
}

/// The challenges of the state file `path` (before the time `rest` may name) as a drone gets them, the
/// absorbed ones withheld (absorb.rs), and stdin.
fn challenges_and_stdin(path: &str, rest: &[&str]) -> (Vec<conscience::Challenge>, String) {
    let before = rest.first().and_then(|v| v.parse().ok());
    let mut challenges = conscience::load(path.as_ref(), before);
    borg::absorb::withhold_beside(path.as_ref(), &mut challenges, before);
    let mut context = String::new();
    let _ = std::io::stdin().read_to_string(&mut context);
    (challenges, context)
}

/// `borg learn [--session ID]`.
fn learn_cmd(rest: &[&str]) {
    if !borg::evolution::learning_allowed() {
        return;
    }
    borg::stats::set_purpose("learn");
    let session = rest.iter().position(|a| *a == "--session").and_then(|i| rest.get(i + 1)).copied();
    let Some(others) = collect_evidence(session) else { return };
    let here = learn::home();
    if let Some(s) = session
        && borg::evolution::learning_allowed()
    {
        let _ = learn::judge_in(&here, s);
    }
    for home in &others {
        if learn_store(home, session).is_none() {
            return;
        }
    }
    let Some((new, merged, waiting)) = learn_store(&here, session) else { return };
    println!("{new} new lessons, {merged} merged into existing ones");
    if waiting > 0 {
        eprintln!("borg learn: {waiting} episodes still pending (the model gave no answer, or an erase came during the call), re-run `borg learn` later");
    }
}

// A child of a hook may finish its current transaction. It must not start another phase once disabled.
fn learning_phase() -> Option<()> {
    borg::evolution::learning_allowed().then_some(())
}

fn collect_evidence(session: Option<&str>) -> Option<Vec<std::path::PathBuf>> {
    // Unless BORG_REVIEW_FIX=off: the ended session's review → fix findings (its harness's sub-agent
    // runs) become episodes first, each in the store its repo routes to; a store other than this one
    // is learned here too, for this session.
    // Unless BORG_TRANSCRIPT_CAPTURE=off (sweep.rs): the ended session's whole transcript, and every
    // session's left idle since its last sweep, add the corrections and answers no hook captured.
    if !learn::learning() {
        return Some(Vec::new());
    }
    let Ok(cfg) = collective::load() else { return Some(Vec::new()) };
    let here = learn::home();
    let root = collective::root_of(&here);
    let mut homes = std::collections::BTreeSet::new();
    if let Some(s) = session
        && borg::review_fix::on()
    {
        homes.extend(borg::review_fix::record_session(&borg::review_fix::home_dir(), s, cfg.as_ref(), &root).1);
    }
    // The stores `borg correct` recorded this session's corrections into (moves.rs).
    learning_phase()?;
    if let Some(s) = session {
        homes.extend(borg::moves::corrected_homes(s));
    }
    sweep_evidence(session, cfg.as_ref(), &root, &mut homes)?;
    // Idle sessions are judged in the stores that will settle them (`learn::idle_stores`).
    learning_phase()?;
    homes.extend(learn::idle_stores(cfg.as_ref(), &root, learn::now_ms()));
    homes.remove(&here);
    Some(homes.into_iter().collect())
}

fn sweep_evidence(
    session: Option<&str>,
    cfg: Option<&collective::Config>,
    root: &std::path::Path,
    homes: &mut std::collections::BTreeSet<std::path::PathBuf>,
) -> Option<()> {
    if borg::sweep::on() {
        if let Some(s) = session {
            learning_phase()?;
            homes.extend(borg::sweep::session_end(s, cfg, root));
        }
        learning_phase()?;
        homes.extend(borg::sweep::idle(cfg, root, learn::now_ms()));
    }
    Some(())
}

/// Learn one store's waiting episodes, then its facets, vectors and today's counts.
fn learn_store(home: &std::path::Path, session: Option<&str>) -> Option<(usize, usize, usize)> {
    learning_phase()?;
    let store = home.join("lessons.jsonl");
    let from = borg::facets::len_of(&store);
    let got = learn::learn_in_reporting(home, session, &learn::ask_claude);
    learning_phase()?;
    facets_for_written(&store, from);
    learning_phase()?;
    cues_for_written(&store, from);
    learning_phase()?;
    borg::vectors::refresh(&store);
    // Session end runs this in the background: publish today's counts (stats.rs) and the redacted
    // outcomes (outcome.rs `publish`) for the mesh.
    learning_phase()?;
    borg::stats::rollup(home);
    learning_phase()?;
    borg::outcome::publish(home);
    learning_phase()?;
    // The selection policy's fit (select/summary.rs `refit`), after the session's lessons settled so its
    // deliveries count; never in a hook, which reads the fit cached here. A store with no outcomes has
    // nothing to fit.
    if borg::outcome::path_beside(&store).exists() {
        let _ = borg::select::summary::refit(&store);
    }
    // The store's ranking (rank.rs `refresh`), from its pool log and the verdicts beside it, likewise
    // never in a hook, which reads the model saved here.
    learning_phase()?;
    borg::rank::refresh(home);
    Some(got)
}

/// Each lesson's memory (memory.rs) from the outcomes beside it, as JSON lines; with --session,
/// that session's view (its clock tick and usefulness sample).
fn memory_cmd(path: &str, rest: &[&str]) {
    let session = rest.iter().position(|a| *a == "--session").and_then(|i| rest.get(i + 1)).copied();
    let path = std::path::Path::new(path);
    let lessons = conscience::load_unweighted(path, None);
    let outcomes = outcome::read_team(path);
    let memory = borg::memory::derive(&outcomes, &lessons, session);
    let weights = outcome::weights(&outcomes);
    for c in &lessons {
        let m = &memory[&c.id];
        println!(
            "{}",
            json!({"id": c.id, "activation": m.activation, "changed": m.changed, "ignored": m.ignored, "corrected": m.corrected,
                "vetoed": m.vetoed, "regretted": m.regretted, "tested": m.tested, "mean": m.mean(), "weight": m.weight(&c.id, session), "consolidated": m.consolidated, "dormant": m.dormant,
                "outcome_weight": weights.get(&c.id).copied().unwrap_or(1.0)})
        );
    }
}

/// R1 offline: `{"asked": [ids], "before": text, "edits": text, "final": text, "min_new": n}` on
/// stdin -> `{"changed", "ignored"}`.
fn resolve_cmd(path: &str) {
    let mut raw = String::new();
    let _ = std::io::stdin().read_to_string(&mut raw);
    let v: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
    let all = conscience::load_unweighted(path.as_ref(), None);
    let ids: Vec<&str> = v["asked"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let asked: Vec<&conscience::Challenge> = ids.iter().filter_map(|i| all.iter().find(|c| c.id == *i)).collect();
    let min = v["min_new"].as_u64().map_or(borg::memory::NOVEL_WORDS, |n| usize::try_from(n).unwrap_or(usize::MAX));
    let s = |k: &str| v[k].as_str().unwrap_or_default();
    let (changed, ignored) = borg::memory::resolve(&asked, &all, s("before"), s("edits"), s("final"), min);
    println!("{}", json!({"changed": changed, "ignored": ignored}));
}

/// `borg debug <command>`: the evaluation and debugging tools (completions.rs `DEBUG`).
fn debug_cmd(args: &[&str]) {
    if let Some(h) = command_help(borg::completions::DEBUG.iter(), args, "borg debug ") {
        print!("{h}");
        return;
    }
    match args {
        // The Stop gate's score for a state file + final message on stdin.
        ["prefilter", path, rest @ ..] => {
            let (challenges, context) = challenges_and_stdin(path, rest);
            println!("{}", prefilter::features(&challenges, &context));
        }
        ["memory", path, rest @ ..] => memory_cmd(path, rest),
        ["resolve", path] => resolve_cmd(path),
        ["recall", path, rest @ ..] => {
            let (challenges, context) = challenges_and_stdin(path, rest);
            for (score, c) in conscience::rank(&challenges, &conscience::work_text(&context)) {
                println!("{} {score:.3}", c.id);
            }
        }
        ["expert", repo, rest @ ..] => std::process::exit(expert::main(repo, rest)),
        ["vectors", rest @ ..] if rest.contains(&"--query") => std::process::exit(borg::vectors::main(rest)),
        ["ope", rest @ ..] => std::process::exit(borg::ope::main(rest)),
        ["select", rest @ ..] => std::process::exit(borg::select::replay::main(rest)),
        ["wording", rest @ ..] => std::process::exit(borg::wording_replay::main(rest)),
        [] | ["help" | "-h" | "--help"] => print!("{}", help(atty(std::io::stdout()), true)),
        _ => {
            eprint!("{}", help(atty(std::io::stderr()), true));
            std::process::exit(2);
        }
    }
}

/// `borg hook <harness> <event>`: the answer written to stdout as one line, as the harness reads it
/// (hook.rs `main`, `Harness::answer`). Fails open, exit 0: a panic in `respond` gives the harness its
/// own empty answer (hook.rs `read_back`: Antigravity's `{}`, nothing elsewhere), a panic anywhere else
/// answers nothing, each with its message kept off stderr (the harness's to read), and a closed pipe is
/// ignored.
fn hook_cmd(name: &str, event: &str) {
    use std::io::Write as _;
    std::panic::set_hook(Box::new(|_| {}));
    let answer = std::panic::catch_unwind(|| borg::hook::main(name, event)).unwrap_or_default();
    if let Some(out) = &answer.stdout {
        let _ = writeln!(std::io::stdout(), "{out}");
    }
}

fn main() {
    let raw: Vec<_> = std::env::args_os().skip(1).collect();
    if let Some((name, rest)) = raw.split_first()
        && name == "schedule"
    {
        std::process::exit(borg::schedule::main(rest));
    }
    let Some(args): Option<Vec<_>> = raw.iter().map(|s| s.to_str()).collect() else {
        eprintln!("borg: expected UTF-8 command arguments");
        std::process::exit(2);
    };
    // A stop's check, detached (check_async.rs): started by the stop hook with its job file, never a
    // command of the table (`borg check` alone stays unknown).
    if let ["check", "--job", job] = args.as_slice() {
        std::process::exit(borg::check_async::main(job));
    }
    // A batch of the drone's text before its harness draws it (harness/display.rs): on every batch of
    // every reply, so before anything else, and it never reaches `hook::main` (no store, presence,
    // stats or lock). Exits 0 whatever happens: the batch then shows as it is.
    if let ["hook", name, "display"] = args.as_slice() {
        harness::display::main(name);
        return;
    }
    // The table is the CLI: a word it does not name is no command, whatever an arm below would take.
    if let Some(cmd) = args.first().filter(|c| !borg::completions::known(c)) {
        eprintln!("borg: unknown command {cmd} (borg help lists them)");
        std::process::exit(2);
    }
    if let Some(h) = command_help(borg::completions::commands(), &args, "borg ") {
        print!("{h}");
        return;
    }
    dispatch(&args);
}

fn dispatch(args: &[&str]) {
    match args {
        // The harness's event on stdin (hook.rs); an unknown harness fails open, like any hook error.
        ["hook", name, event] => hook_cmd(name, event),
        ["collective", rest @ ..] => collective_cmd(rest),
        // The mesh is its own binary (crates/borg-mesh): the networking stack stays out of the hook.
        ["mesh", rest @ ..] => exec("mesh", rest),
        // The live page (crates/borg-web): its web stack stays out of the hook binary too.
        ["web", rest @ ..] => exec("web", rest),
        _ => learning_commands(args),
    }
}

fn learning_commands(args: &[&str]) {
    match args {
        ["learn", rest @ ..] => learn_cmd(rest),
        ["vectors", rest @ ..] if rest.contains(&"--query") => {
            eprintln!("borg vectors: unknown flag --query (borg debug vectors --query)");
            std::process::exit(2);
        }
        ["vectors", rest @ ..] => std::process::exit(borg::vectors::main(rest)),
        ["debug", rest @ ..] => debug_cmd(rest),
        // `borg memory export|absorb|release|forget|reword` (memory_export.rs, forget.rs, variants.rs); `borg debug memory` is the memory view.
        ["memory", rest @ ..] => std::process::exit(borg::memory_export::main(rest)),
        _ => setup_commands(args),
    }
}

fn setup_commands(args: &[&str]) {
    match args {
        ["setup", rest @ ..] => std::process::exit(borg::install::setup::main(rest)),
        ["completions", rest @ ..] => std::process::exit(borg::completions::main(rest)),
        // Crossing a collective boundary, on the engineer's word only (moves.rs).
        ["move", rest @ ..] => std::process::exit(borg::moves::main_move(rest)),
        ["correct", rest @ ..] => std::process::exit(borg::moves::main_correct(rest)),
        ["reach", rest @ ..] => {
            borg::stats::set_purpose("reach");
            std::process::exit(borg::reach::main(rest))
        }
        _ => import_commands(args),
    }
}

fn import_commands(args: &[&str]) {
    match args {
        ["assimilate", rest @ ..] if rest.contains(&"--from-dir") => {
            borg::stats::set_purpose("assimilate");
            std::process::exit(borg::assimilate_dir::main(rest, &|prompt: &str, schema: &Value| learn::ask_model(prompt, schema)))
        }
        ["cues", rest @ ..] => {
            borg::stats::set_purpose("cues");
            std::process::exit(borg::cues::main(rest, &|prompt: &str, schema: &Value| learn::ask_model(prompt, schema)))
        }
        ["facets", rest @ ..] => {
            borg::stats::set_purpose("facets");
            std::process::exit(borg::facets::main(rest, &|prompt: &str, schema: &Value| learn::ask_model(prompt, schema)))
        }
        ["assimilate", rest @ ..] => {
            borg::stats::set_purpose("assimilate");
            std::process::exit(borg::assimilate::main(rest, &learn::ask_claude))
        }
        _ => decision_commands(args),
    }
}

fn decision_commands(args: &[&str]) {
    match args {
        ["queen", rest @ ..] => std::process::exit(borg::queen::main(rest)),
        ["notes", rest @ ..] => std::process::exit(borg::notes::main(rest, Some(borg::notes::regress_learn::after_notes))),
        ["regress", rest @ ..] => std::process::exit(borg::notes::regress_cli::main(rest)),
        ["review-fix", rest @ ..] => {
            borg::stats::set_purpose("learn");
            std::process::exit(borg::review_fix::main(rest, &learn::ask_claude))
        }
        ["trust", rest @ ..] => std::process::exit(borg::trust::main(rest)),
        _ => team_commands(args),
    }
}

fn team_commands(args: &[&str]) {
    match args {
        ["top", rest @ ..] => std::process::exit(borg::top::main(rest)),
        ["no", rest @ ..] => std::process::exit(borg::veto::main(rest)),
        [cmd @ ("tell" | "ask" | "pause" | "resume" | "inbox"), rest @ ..] => std::process::exit(borg::msg::main(cmd, rest)),
        ["listen", rest @ ..] => std::process::exit(borg::listen::main(rest)),
        ["handoff", rest @ ..] => std::process::exit(borg::handoff::main(rest)),
        ["why", rest @ ..] => std::process::exit(borg::why::main(rest)),
        _ => system_commands(args),
    }
}

fn system_commands(args: &[&str]) {
    match args {
        [cmd @ ("evolution" | "install" | "uninstall" | "status" | "doctor"), rest @ ..] => std::process::exit(install::main(cmd, rest)),
        // A newer release, and installing it (update.rs); the prompt hook runs `--check --quiet` daily.
        ["update", rest @ ..] => std::process::exit(borg::update::main(rest)),
        // The mesh daemons and borg web as services of the machine's manager (service.rs).
        ["service", rest @ ..] => std::process::exit(borg::service::main(rest)),
        ["version" | "--version" | "-V"] => println!("borg {}", env!("CARGO_PKG_VERSION")),
        [] | ["help" | "-h" | "--help"] => print!("{}", help(atty(std::io::stdout()), false)),
        _ => {
            eprint!("{}", help(atty(std::io::stderr()), false));
            std::process::exit(2);
        }
    }
}
