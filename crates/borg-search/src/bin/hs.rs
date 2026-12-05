//! SeekStorm arms (C lexical, D vector, E hybrid) for the internal evaluation "hybrid-search" (not published).
//!
//!   hs rank-all <out.jsonl> <index root> <queries.jsonl>...   top 20 of every SeekStorm arm for every query
//!   hs build <lessons.jsonl> <before_ms> <index dir> <lex|model name>
//!                                                             build a persisted index, print seconds
//!   hs query <index dir> <lex|vec|hyb> <query file>           one hook-like query in a fresh process
//!
//! Models are directories under HS_MODELS (default ~/.local/share/borg/eval/hybrid-search/models).

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use borg_search::seek::{self, Embedder, Mode, SeekError};
use borg_search::{load, read_queries};

/// Experiment parameter: the depth every arm's ranking is recorded to, so the eval's recall@k reads
/// any k up to it.
const TOP: usize = 20;
const MODELS: [(&str, &str); 2] = [("8", "potion-base-8M"), ("ML", "potion-multilingual-128M")];
const USAGE: &str = "usage: hs rank-all <out> <index root> <queries>... | build <lessons> <before_ms> <dir> <lex|model> | query <dir> <lex|vec|hyb> <file>";

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let a = |i: usize| args.get(i).map(String::as_str);
    let done = match (a(1), a(2), a(3), a(4)) {
        (Some("rank-all"), Some(out), Some(root), _) => rank_all(Path::new(out), Path::new(root), args.get(4..).unwrap_or_default()).await,
        (Some("build"), Some(lessons), Some(before), Some(dir)) => match a(5) {
            Some(model) => build(Path::new(lessons), before, Path::new(dir), model).await,
            None => return usage(),
        },
        (Some("query"), Some(dir), Some(mode), Some(file)) => query(Path::new(dir), mode, Path::new(file)).await,
        _ => return usage(),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("hs: {e}");
            ExitCode::FAILURE
        }
    }
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

async fn build(lessons: &Path, before: &str, dir: &Path, model: &str) -> Result<(), HsError> {
    let before = before.parse().map_err(|_| HsError::BadArg { name: "before_ms", value: before.to_string() })?;
    let lessons = load(lessons, before);
    let model = if model == "lex" { None } else { Some(seek::model_dir(model)?) };
    let t = Instant::now();
    seek::build(&lessons, dir, model.as_deref()).await.map_err(HsError::Build)?;
    println!("{} lessons {:.3} s", lessons.len(), t.elapsed().as_secs_f64());
    Ok(())
}

async fn query(dir: &Path, mode: &str, file: &Path) -> Result<(), HsError> {
    let mode: Mode = mode.parse()?;
    let query = std::fs::read_to_string(file).map_err(at(file))?;
    let (index, ids) = seek::open(dir).await.map_err(HsError::Open)?;
    let hits = seek::search(&index, &query, mode, None, TOP).await;
    let mut out = std::io::stdout().lock();
    for (d, s) in hits {
        let _ = writeln!(out, "{}\t{s:.4}", ids.get(d).map(String::as_str).unwrap_or("?"));
    }
    Ok(())
}

/// Every corpus (store, cut-off) gets a lexical index and one index per model under `root`, built once.
async fn rank_all(out: &Path, root: &Path, query_files: &[String]) -> Result<(), HsError> {
    let queries: Vec<_> = query_files.iter().flat_map(|f| read_queries(Path::new(f))).collect();
    let mut corpora: BTreeMap<(String, i64), Vec<usize>> = BTreeMap::new();
    for (i, q) in queries.iter().enumerate() {
        corpora.entry((q.store.clone(), q.before_ms)).or_default().push(i);
    }
    let mut embedders: Vec<(&str, Embedder)> = Vec::with_capacity(MODELS.len());
    let mut model_dirs: Vec<PathBuf> = Vec::with_capacity(MODELS.len());
    for (k, m) in MODELS {
        let dir = seek::model_dir(m)?;
        embedders.push((k, Embedder::load(&dir)?));
        model_dirs.push(dir);
    }
    let mut f = std::fs::File::create(out).map_err(at(out))?;
    let builds_path = out.with_extension("builds.jsonl");
    let mut builds = std::fs::File::create(&builds_path).map_err(at(&builds_path))?;
    for (c, ((store, before), members)) in corpora.iter().enumerate() {
        let lessons = load(Path::new(store), *before);
        let dir = root.join(format!("c{c:03}"));
        let mut variants: Vec<(&str, PathBuf, Option<&Embedder>, Option<&Path>)> = vec![("lex", dir.join("lex"), None, None)];
        for ((k, e), model) in embedders.iter().zip(&model_dirs) {
            variants.push((k, dir.join(format!("m{k}")), Some(e), Some(model)));
        }
        for (name, path, emb, model) in &variants {
            let t = Instant::now();
            seek::build(&lessons, path, *model).await.map_err(HsError::Build)?;
            let secs = t.elapsed().as_secs_f64();
            writeln!(builds, "{}", serde_json::json!({"corpus": c, "store": store, "before_ms": before, "variant": name, "n": lessons.len(), "build_s": secs}))
                .map_err(at(&builds_path))?;
            let (index, ids) = seek::open(path).await.map_err(HsError::Open)?;
            // the sidecar's order is the index's doc ids
            for d in [0, lessons.len() / 2, lessons.len().saturating_sub(1)] {
                if !lessons.is_empty() {
                    let stored = seek::stored_id(&index, d).await;
                    if stored.as_deref() != ids.get(d).map(String::as_str) {
                        return Err(HsError::DocOrder { doc: d, stored, sidecar: ids.get(d).cloned() });
                    }
                }
            }
            let arms: Vec<(String, Mode, bool)> = if *name == "lex" {
                vec![("C".into(), Mode::Lexical, false)]
            } else {
                vec![
                    (format!("D{name}"), Mode::Vector, false),
                    (format!("E{name}"), Mode::Hybrid, false),
                    (format!("D{name}f"), Mode::Vector, true),
                    (format!("E{name}f"), Mode::Hybrid, true),
                ]
            };
            for &i in members {
                let Some(q) = queries.get(i) else { continue };
                for (arm, mode, full) in &arms {
                    let vector = if *full { emb.map(|e| e.embed(&q.query)) } else { None };
                    let hits = seek::search(&index, &q.query, *mode, vector, TOP).await;
                    let top = hits
                        .iter()
                        .map(|(d, s)| ids.get(*d).map(|id| serde_json::json!([id, s])).ok_or(HsError::UnknownDoc { doc: *d }))
                        .collect::<Result<Vec<_>, _>>()?;
                    writeln!(f, "{}", serde_json::json!({"query": q.id, "arm": arm, "n": lessons.len(), "top": top})).map_err(at(out))?;
                }
            }
            seekstorm::index::Close::close(&index).await;
        }
        eprintln!("corpus {c}: {} lessons, {} queries", lessons.len(), members.len());
    }
    Ok(())
}

/// Why a run stopped.
#[derive(Debug, thiserror::Error)]
enum HsError {
    #[error("{name}: {value:?}")]
    BadArg { name: &'static str, value: String },
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("build: {0}")]
    Build(#[source] SeekError),
    #[error("open: {0}")]
    Open(#[source] SeekError),
    #[error(transparent)]
    Seek(#[from] SeekError),
    /// The index and its id sidecar disagree on a document's id.
    #[error("doc id order: doc {doc} is {stored:?} in the index, {sidecar:?} in the sidecar")]
    DocOrder { doc: usize, stored: Option<String>, sidecar: Option<String> },
    #[error("doc {doc} has no id in the sidecar")]
    UnknownDoc { doc: usize },
}

fn at(path: &Path) -> impl FnOnce(io::Error) -> HsError + '_ {
    move |source| HsError::Io { path: path.to_path_buf(), source }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block_on<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(f)
    }

    #[test]
    fn bad_arguments_are_errors_not_panics() {
        let e = block_on(build(Path::new("/nonexistent"), "soon", Path::new("/nonexistent/ix"), "lex")).err().map(|e| e.to_string());
        assert_eq!(e.as_deref(), Some("before_ms: \"soon\""));
        let e = block_on(query(Path::new("/nonexistent/ix"), "fast", Path::new("/nonexistent/q"))).err().map(|e| e.to_string());
        assert_eq!(e.as_deref(), Some("mode: lex | vec | hyb, not \"fast\""));
    }
}
