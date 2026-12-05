//! The arms of the internal evaluation "facets" (not published) over query sets whose stores carry facets.
//!
//!   hs-facets rank-all <out.jsonl> <queries.jsonl>...   top 20 of every arm, and the product gate scores
//!
//! Arms: A (product ranking, facets removed), B (all fields, one document), F (question + facets, max),
//! F2 (best + 0.5 × second), FB (all fields + facets), FD (idf over documents), PF (product ranking with
//! facets: scope rule included). Gate rows: gA / gF = `prefilter::score` without / with facets.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use borg_search::{load, product, rank_b, rank_doc_idf, rank_groups, read_queries};

/// Experiment parameter: the depth every arm's ranking is recorded to (as hs.rs `TOP`).
const TOP: usize = 20;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let (Some("rank-all"), Some(out), Some(queries)) = (args.get(1).map(String::as_str), args.get(2), args.get(3..).filter(|q| !q.is_empty())) else {
        eprintln!("usage: hs-facets rank-all <out.jsonl> <queries.jsonl>...");
        return ExitCode::from(2);
    };
    match rank_all(Path::new(out), queries) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("hs-facets: {e}");
            ExitCode::FAILURE
        }
    }
}

fn rank_all(out: &Path, queries: &[String]) -> Result<(), FacetsError> {
    let mut f = std::fs::File::create(out).map_err(at(out))?;
    for qpath in queries {
        for q in read_queries(Path::new(qpath)) {
            let lessons = load(Path::new(&q.store), q.before_ms);
            let (a, ga) = product(Path::new(&q.store), q.before_ms, false, &q.query);
            let (pf, gf) = product(Path::new(&q.store), q.before_ms, true, &q.query);
            let arms = [
                ("A", a),
                ("B", rank_b(&lessons, &q.query)),
                ("F", rank_groups(&lessons, false, 0.0, &q.query)),
                ("F2", rank_groups(&lessons, false, 0.5, &q.query)),
                ("FB", rank_groups(&lessons, true, 0.0, &q.query)),
                ("FD", rank_doc_idf(&lessons, &q.query)),
                ("PF", pf),
            ];
            for (arm, ranked) in arms {
                let top: Vec<_> = ranked.iter().take(TOP).map(|(id, s)| serde_json::json!([id, s])).collect();
                writeln!(f, "{}", serde_json::json!({"query": q.id, "arm": arm, "n": lessons.len(), "top": top})).map_err(at(out))?;
            }
            writeln!(f, "{}", serde_json::json!({"query": q.id, "gate": {"A": ga, "F": gf}, "n": lessons.len()})).map_err(at(out))?;
        }
    }
    Ok(())
}

/// Why a run stopped.
#[derive(Debug, thiserror::Error)]
enum FacetsError {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

fn at(path: &Path) -> impl FnOnce(io::Error) -> FacetsError + '_ {
    move |source| FacetsError::Io { path: path.to_path_buf(), source }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unwritable_out_names_its_path() {
        let e = rank_all(Path::new("/nonexistent/dir/out.jsonl"), &[]).err().map(|e| e.to_string());
        assert!(e.is_some_and(|e| e.starts_with("/nonexistent/dir/out.jsonl: ")));
    }
}
