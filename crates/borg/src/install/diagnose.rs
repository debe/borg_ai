//! The store-dependent parts of status and doctor. Inspecting installed guidance does not require a
//! collective, a model or an embedding index.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::collective::{self, Route};
use crate::learn;

use super::{Level, Targets, alias_hints, collective_checks, collectives, git_identities, orphans, store_emails};

/// Erase state survives automation and routing changes. Probe the existing store layout without
/// requiring a collective config or running any of the store setup or general mesh checks.
pub(super) fn erase_warnings() -> Vec<String> {
    let base = learn::home();
    if !base.is_dir() {
        return Vec::new();
    }
    let stores = named_stores(&base);
    let routes = std::cell::OnceCell::new();
    let now = learn::now_ms();
    let mut warnings = Vec::new();
    for home in std::iter::once(&base).chain(&stores) {
        let peers = crate::update::erase_lines(home, now);
        if peers.is_empty() && !home.join(crate::forget::PENDING).exists() {
            continue;
        }
        let routes = routes.get_or_init(|| erase_routes(&base));
        erase_messages(home, routes.get(home).map(String::as_str), peers, &mut warnings);
    }
    warnings
}

fn erase_messages(home: &Path, name: Option<&str>, peers: Vec<String>, warnings: &mut Vec<String>) {
    // Escape control characters and distinguish non-UTF-8 paths in the recovery instructions.
    let path = home.as_os_str().as_encoded_bytes().escape_ascii();
    if let Some(line) = crate::forget::stopped_line(home, name.unwrap_or("this store")) {
        warnings.push(match name {
            Some(name) => format!("collective {name}: {line}"),
            None => format!("store \"{path}\": restore routing to this store in collectives.json before retrying; {line}"),
        });
    }
    for line in peers {
        warnings.push(match name {
            Some(name) => format!("mesh {name}: {line}"),
            None => format!("mesh store \"{path}\": {line}"),
        });
    }
}

// A store's slug is not its routing name. No config routes only to the root store; a broken
// config routes nowhere. Don't require or even open a config unless there's an erase to report.
fn erase_routes(base: &Path) -> std::collections::BTreeMap<PathBuf, String> {
    let mut names = std::collections::BTreeMap::new();
    if collective::config_path().metadata().is_ok_and(|m| !m.is_file()) {
        return names;
    }
    match collective::load() {
        Ok(None) => {
            names.insert(base.to_owned(), "default".into());
        }
        Ok(Some(cfg)) => {
            for entry in cfg.collectives {
                if !entry.paths.is_empty() || (cfg.default != "off" && entry.name == cfg.default) {
                    names.insert(collective::store(base, &entry.name), entry.name.escape_debug().to_string());
                }
            }
        }
        Err(_) => {}
    }
    names
}

fn named_stores(base: &Path) -> Vec<PathBuf> {
    let mut stores: Vec<_> = std::fs::read_dir(base.join("collectives"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            // Collective store names are filesystem-safe slugs; do not print arbitrary filenames.
            if !name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) {
                return None;
            }
            let home = entry.path();
            home.is_dir().then_some(home)
        })
        .collect();
    stores.sort_unstable();
    stores
}

pub(super) fn stores(t: &Targets) -> Vec<(Level, String)> {
    let cfg = collective::load();
    let mut checks = collective_checks(&cfg, &learn::home());
    checks.push(crate::update::doctor_check(learn::now_ms()));
    if let Ok(cwd) = std::env::current_dir() {
        checks.extend(orphans::hive_worktree_checks(&cwd));
    }
    if let Ok(c) = &cfg {
        collective_health(t, c.as_ref(), &mut checks);
    }
    if t.env {
        checks.extend(crate::service::checks());
    }
    if t.features.learning {
        let spec = std::env::var("BORG_PREDICT_MODEL").ok();
        checks.push(match crate::runner::availability(spec.as_deref(), &crate::runner::on_path) {
            Ok(m) => (Level::Ok, m),
            Err(m) => (Level::Warn, m.to_string()),
        });
    }
    checks
}

fn collective_health(t: &Targets, cfg: Option<&collective::Config>, checks: &mut Vec<(Level, String)>) {
    let routes = collectives(cfg, &learn::home());
    checks.extend(crate::presence::mesh_checks(&routes));
    if t.features.messaging {
        for r in &routes {
            if let Route::Collective { home, .. } = r {
                checks.extend(crate::handoff::doctor(home).into_iter().map(|w| (Level::Warn, w)));
            }
        }
    }
    if t.features.learning {
        checks.extend(learning(cfg, &routes, &t.home));
    }
}

fn learning(cfg: Option<&collective::Config>, routes: &[Route], home: &Path) -> Vec<(Level, String)> {
    let mut checks = crate::vectors::doctor::checks(routes);
    checks.extend(crate::sweep::doctor(cfg, &learn::home(), home, learn::now_ms()));
    let cwd = std::env::current_dir().map(|d| d.display().to_string()).unwrap_or_default();
    checks.extend(crate::moves::doctor(cfg, &collective::root_of(&learn::home()), &learn::engineer(&cwd)));
    let emails: BTreeSet<String> = routes
        .iter()
        .filter_map(|r| match r {
            Route::Collective { home, .. } => Some(store_emails(home)),
            Route::Off => None,
        })
        .flatten()
        .collect();
    let aliases = cfg.map(collective::Config::aliases).unwrap_or_default();
    checks.extend(alias_hints(&emails, &git_identities(), &aliases).into_iter().map(|h| (Level::Warn, h)));
    checks
}

pub(super) fn status_routes(features: crate::evolution::Features) -> Vec<Route> {
    let base = learn::home();
    let cfg = match collective::load() {
        Ok(cfg) => cfg,
        Err(e) => {
            println!("COLLECTIVES CONFIG INVALID: {e}\n  every repo routes OFF: borg captures and asks nothing until it is fixed (borg doctor)");
            // Nothing is routed anywhere; listing stores would suggest otherwise.
            return Vec::new();
        }
    };
    match &cfg {
        None => println!("config: {} (absent: every repo is in collective \"default\")", collective::config_path().display()),
        Some(c) => println!("config: {} (default: {}, off: {:?})", collective::config_path().display(), c.default, c.off),
    }
    let routes = collectives(cfg.as_ref(), &base);
    for r in &routes {
        let Route::Collective { name, home, share } = r else { continue };
        println!("\ncollective {name} ({share:?}, may sync: {})", collective::may_sync(r));
        println!("  store        {}", home.display());
        if let Some(l) = crate::forget::stopped_line(home, name) {
            println!("  erase        {l}");
        }
        if features.learning {
            print_learning_status(home);
        }
    }
    routes
}

fn human(ms: i64) -> String {
    let s = super::utc(ms);
    format!("{}-{}-{} {}:{}:{} UTC", &s[0..4], &s[4..6], &s[6..8], &s[9..11], &s[11..13], &s[13..15])
}

fn print_learning_status(home: &Path) {
    let s = super::stats(home);
    println!("  lessons      {}", s.lessons);
    // Held outside borg (absorb.rs), and of them the ones a correction merged into since.
    let (absorbed, recurred) = crate::memory_export::summary(home);
    println!("  absorbed     {absorbed}, recurred {recurred}");
    println!("  episodes     {}", s.episodes);
    println!("  outcomes     {}", s.outcomes);
    println!("  queen open   {}", crate::queen::open(home).len());
    println!("  trust        {}", crate::trust::summary(home));
    println!("  last capture {}", s.last_capture_ms.map_or_else(|| "never".into(), human));
    // Corrections and answers per source: the hooks' live capture and each harness's transcript (sweep.rs).
    let sources: Vec<String> = crate::sweep::sources(home).into_iter().map(|(k, (n, ms))| format!("{k} {n} (last {})", human(ms))).collect();
    println!("  captures     {}", if sources.is_empty() { "none yet".to_string() } else { sources.join("; ") });
    turns(home);
    let selection = crate::top::selection(&home.join("lessons.jsonl"), crate::select::policy());
    // The judge's effective length per model: the session-end judge's budget (judge_length.rs).
    for (i, l) in selection.judge.iter().enumerate() {
        println!("  {:<12} {}", if i == 0 { "judge length" } else { "" }, crate::top::judge_length_line(l));
    }
    println!("  selection    {}", crate::top::selection_line(&selection));
    println!("  ranking      {}", crate::top::ranking_line(selection.ranking.as_ref(), selection.ranking_refused.as_deref()));
    match s.last_asked {
        None => println!("  last asked   never"),
        Some((ms, ids)) => {
            println!("  last asked   {}", human(ms));
            for l in ids {
                println!("               {l}");
            }
        }
    }
}

fn turns(home: &Path) {
    let g = crate::prefilter::tally(&home.join("state"));
    println!("  stop gate    {} turn ends skipped at 0 tokens, {} asked the model (${:.2} so far)", g.skipped, g.asked, g.cost);
    let model = std::env::var("BORG_PREDICT_MODEL").unwrap_or_default();
    let line = crate::top::async_line(
        &crate::stats::async_tally(&crate::stats::live(home)),
        crate::check_async::on(),
        crate::check_async::call_limit_in(home, &model, &std::env::var("BORG_HARNESS").unwrap_or_default()),
        crate::whole::line_format().name(),
    );
    println!("  turn check   {line}");
    if g.live_checks > 0 {
        println!("  live checks  {} during the turn before 0.7.6, {} lessons read (${:.2})", g.live_checks, g.live_lessons, g.live_cost);
    }
    println!(
        "  cost         {} extra rounds (Stop blocks, {} questions, ~{} tokens); {} free deliveries ({} lessons, ~{} tokens, no extra round)",
        g.rounds,
        g.questions,
        g.block_chars / crate::whole::CHARS_PER_TOKEN,
        g.free,
        g.free_lessons,
        g.free_chars / crate::whole::CHARS_PER_TOKEN
    );
    if g.late > 0 {
        println!(
            "  questions    {} asked after their turn ({} in a wake, ~{} tokens, no extra round)",
            g.late_questions,
            g.late_woken,
            g.late_chars / crate::whole::CHARS_PER_TOKEN
        );
    }
    println!(
        "  judge        {} model calls also judged {} asked lessons ({} settled; ~{} prompt tokens added, no extra call)",
        g.judge_calls,
        g.judged,
        g.judge_resolved,
        g.judge_chars / crate::whole::CHARS_PER_TOKEN
    );
}
