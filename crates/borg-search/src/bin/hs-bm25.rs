//! Arms A and B (borg's BM25), no SeekStorm.
//!
//!   hs-bm25 rank-all <queries.jsonl> <out.jsonl>          top 20 of A and B for every query
//!   hs-bm25 query <lessons.jsonl> <before_ms> <query file> [a|b]
//!                                                         one hook-like query in a fresh process

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use borg_search::{load, rank_a, rank_b, read_queries};

/// Experiment parameter: the depth every arm's ranking is recorded to (as hs.rs `TOP`).
const TOP: usize = 20;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let a = |i: usize| args.get(i).map(String::as_str);
    let done = match (a(1), a(2), a(3), a(4)) {
        (Some("rank-all"), Some(queries), Some(out), _) => rank_all(Path::new(queries), Path::new(out)),
        (Some("query"), Some(lessons), Some(before), Some(file)) => query(Path::new(lessons), before, Path::new(file), a(5)),
        _ => {
            eprintln!("usage: hs-bm25 rank-all <queries.jsonl> <out.jsonl> | query <lessons> <before_ms> <query file> [a|b]");
            return ExitCode::from(2);
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("hs-bm25: {e}");
            ExitCode::FAILURE
        }
    }
}

fn query(lessons: &Path, before: &str, file: &Path, arm: Option<&str>) -> Result<(), Bm25Error> {
    let query = std::fs::read_to_string(file).map_err(at(file))?;
    let before: i64 = before.parse().map_err(|_| Bm25Error::BadArg { name: "before_ms", value: before.to_string() })?;
    let ranked = match arm {
        Some("b") => rank_b(&load(lessons, before), &query),
        _ => rank_a(lessons, before, &query),
    };
    let mut out = std::io::stdout().lock();
    for (id, s) in ranked.iter().take(TOP) {
        let _ = writeln!(out, "{id}\t{s:.4}");
    }
    Ok(())
}

fn rank_all(queries: &Path, out: &Path) -> Result<(), Bm25Error> {
    let mut f = std::fs::File::create(out).map_err(at(out))?;
    for q in read_queries(queries) {
        let lessons = load(Path::new(&q.store), q.before_ms);
        for (arm, ranked) in [("A", rank_a(Path::new(&q.store), q.before_ms, &q.query)), ("B", rank_b(&lessons, &q.query))] {
            let top: Vec<_> = ranked.iter().take(TOP).map(|(id, s)| serde_json::json!([id, s])).collect();
            let row = serde_json::json!({"query": q.id, "arm": arm, "n": lessons.len(), "top": top});
            writeln!(f, "{row}").map_err(at(out))?;
        }
    }
    Ok(())
}

/// Why a run stopped.
#[derive(Debug, thiserror::Error)]
enum Bm25Error {
    #[error("{name}: {value:?}")]
    BadArg { name: &'static str, value: String },
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

fn at(path: &Path) -> impl FnOnce(io::Error) -> Bm25Error + '_ {
    move |source| Bm25Error::Io { path: path.to_path_buf(), source }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_before_ms_is_an_error_not_a_panic() {
        let file = std::env::temp_dir().join(format!("hs-bm25-query-{}", std::process::id()));
        std::fs::write(&file, "q").unwrap();
        let e = query(Path::new("/nonexistent"), "soon", &file, None).err().map(|e| e.to_string());
        std::fs::remove_file(&file).unwrap();
        assert_eq!(e.as_deref(), Some("before_ms: \"soon\""));
    }

    #[test]
    fn unwritable_out_names_its_path() {
        let e = rank_all(Path::new("/nonexistent/q.jsonl"), Path::new("/nonexistent/dir/out.jsonl")).err().map(|e| e.to_string());
        assert!(e.is_some_and(|e| e.starts_with("/nonexistent/dir/out.jsonl: ")));
    }
}
