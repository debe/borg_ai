//! The offline check of the internal evaluation "vectors" (not published): what the consequence model would see at the Stop step.
//!
//!   hs-vectors rank <out.jsonl> <corpus root> <queries.jsonl>...
//!       per query: BM25's top 30 (the product's `select_scoped`, the query as its own scope text), the
//!       vector ranking (top 60), the Stop shortlist (`vectors::extend`: BM25 top 20 + vector top 10) and,
//!       descriptive, BM25 top 30 + vector top 10
//!   hs-vectors parity <queries.jsonl>...
//!       the fast Unigram tokenizer against `tokenizers` on every lesson and query text
//!
//! The model is `BORG_VECTOR_MODEL`. Each corpus (store, cut-off) is written to `<corpus root>/cNNN/`
//! without facets (the product generates none by default) and gets its own vector index there.

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use borg::{conscience, vectors};
use borg_search::read_queries;
use serde_json::Value;

/// Experiment parameter: BM25's share of the Stop shortlist the eval measured (the list
/// `vectors::extend` builds on).
const SHORT: usize = 20;
/// Experiment parameter: the wider BM25 list it is compared with (the product's `vectors::SHORTLIST`
/// when the eval ran).
const WIDE: usize = 30;
/// Experiment parameter: the depth the vector ranking is recorded to, past the shortlist's `DEFAULT_K`.
const VECTOR_TOP: usize = 60;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let done = match (args.get(1).map(String::as_str), args.get(2), args.get(3), args.get(4..).filter(|f| !f.is_empty())) {
        (Some("rank"), Some(out), Some(root), Some(files)) => rank(Path::new(out), Path::new(root), files),
        (Some("parity"), _, _, _) if args.len() >= 3 => parity(args.get(2..).unwrap_or_default()),
        _ => {
            eprintln!("usage: hs-vectors rank <out.jsonl> <corpus root> <queries.jsonl>... | parity <queries.jsonl>...");
            return ExitCode::from(2);
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("hs-vectors: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The store's lesson lines learned before `before_ms` (0: all), facets removed.
fn corpus_lines(store: &str, before_ms: i64) -> Vec<String> {
    std::fs::read_to_string(store)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|v| before_ms <= 0 || v["origin_ms"].as_i64().is_some_and(|o| o < before_ms))
        .map(|mut v| {
            if let Some(o) = v.as_object_mut() {
                o.remove("facets");
            }
            v.to_string()
        })
        .collect()
}

/// Every line of the query files, parsed, in file order (the rows `read_queries` reads).
fn raw_rows(files: &[String]) -> Result<Vec<Value>, VectorsBinError> {
    let mut rows = Vec::new();
    for f in files {
        let path = Path::new(f);
        for (i, l) in std::fs::read_to_string(path).map_err(at(path))?.lines().enumerate() {
            rows.push(serde_json::from_str(l).map_err(|source| VectorsBinError::Json { path: path.to_path_buf(), line: i + 1, source })?);
        }
    }
    Ok(rows)
}

/// The corpus directory `dir` with its lesson file and vector index, written and built.
fn corpus(dir: &Path, model: &Path, store: &str, before_ms: i64, n: usize) -> Result<PathBuf, VectorsBinError> {
    std::fs::create_dir_all(dir).map_err(at(dir))?;
    let path = dir.join("lessons.jsonl");
    std::fs::write(&path, corpus_lines(store, before_ms).join("\n") + "\n").map_err(at(&path))?;
    let t = std::time::Instant::now();
    let k = vectors::engine::update(&path, model, true).map_err(|e| VectorsBinError::Index { path: path.clone(), source: e.into() })?;
    eprintln!("corpus {n}: {k} lessons indexed in {:.2} s", t.elapsed().as_secs_f64());
    Ok(path)
}

fn rank(out: &Path, root: &Path, files: &[String]) -> Result<(), VectorsBinError> {
    let model = vectors::model_dir();
    let queries: Vec<_> = files.iter().flat_map(|f| read_queries(Path::new(f)).into_iter().map(move |q| (f.clone(), q))).collect();
    let raw = raw_rows(files)?;
    let mut corpora: BTreeMap<(String, i64), PathBuf> = BTreeMap::new();
    let mut f = std::fs::File::create(out).map_err(at(out))?;
    for (i, (file, q)) in queries.iter().enumerate() {
        let key = (q.store.clone(), q.before_ms);
        let lessons = match corpora.get(&key) {
            Some(path) => path.clone(),
            None => {
                let n = corpora.len();
                let path = corpus(&root.join(format!("c{n:03}")), &model, &q.store, q.before_ms, n)?;
                corpora.insert(key, path.clone());
                path
            }
        };
        let pool = conscience::load(&lessons, None);
        let bm: Vec<&conscience::Challenge> = conscience::select_scoped(&pool, &q.query, &q.query, WIDE);
        let t = std::time::Instant::now();
        // One embedder for the whole run (`query` loads and leaks one per call).
        let embedder = vectors::engine::Embedder::shared(&model).map_err(|e| VectorsBinError::Embedder { model: model.clone(), source: e.into() })?;
        let vec: Vec<String> = vectors::engine::query_scored(&embedder, &vectors::index_dir(&lessons), &model, &vectors::query_tail(&q.query), VECTOR_TOP)
            .map_err(|e| VectorsBinError::Query { id: q.id.clone(), source: e.into() })?
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        let short = vectors::extend(bm.iter().take(SHORT).copied().collect(), &vec, &pool, &q.query, vectors::DEFAULT_K);
        // descriptive: BM25 top 30 + the vector hits
        let wide = vectors::extend(bm.clone(), &vec, &pool, &q.query, vectors::DEFAULT_K);
        let ids = |v: &[&conscience::Challenge]| v.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
        let r = raw.get(i).ok_or_else(|| VectorsBinError::NoRow { id: q.id.clone() })?;
        let row = serde_json::json!({
            "query": q.id, "file": file, "n": pool.len(), "bm25": ids(&bm), "vector": vec, "stop": ids(&short), "stop30": ids(&wide), "vector_ms": ms,
            "kind": r["kind"], "cluster": r["cluster"], "relevant": r["relevant"], "source": r["source"],
        });
        writeln!(f, "{row}").map_err(at(out))?;
    }
    Ok(())
}

fn parity(files: &[String]) -> Result<(), VectorsBinError> {
    let model = vectors::model_dir();
    let mut texts: Vec<String> = Vec::new();
    let mut stores = std::collections::BTreeSet::new();
    for q in files.iter().flat_map(|f| read_queries(Path::new(f))) {
        texts.push(vectors::query_tail(&q.query));
        stores.insert(q.store.clone());
    }
    for s in stores {
        texts.extend(conscience::load_unweighted(Path::new(&s), None).iter().map(vectors::lesson_text));
    }
    let (same, n, first) = vectors::engine::parity(&model, &texts).map_err(|e| VectorsBinError::Parity { model: model.clone(), source: e.into() })?;
    println!("{}", serde_json::json!({"identical": same, "texts": n, "first_difference": first}));
    Ok(())
}

/// Why a run stopped. The product's vector errors are held boxed while their type changes.
#[derive(Debug, thiserror::Error)]
enum VectorsBinError {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{}:{line}: {source}", path.display())]
    Json {
        path: PathBuf,
        line: usize,
        #[source]
        source: serde_json::Error,
    },
    #[error("index {}: {source}", path.display())]
    Index {
        path: PathBuf,
        #[source]
        source: Box<vectors::engine::VectorsError>,
    },
    #[error("embedder {}: {source}", model.display())]
    Embedder {
        model: PathBuf,
        #[source]
        source: Box<vectors::engine::VectorsError>,
    },
    #[error("query {id}: {source}")]
    Query {
        id: String,
        #[source]
        source: Box<vectors::engine::VectorsError>,
    },
    #[error("parity {}: {source}", model.display())]
    Parity {
        model: PathBuf,
        #[source]
        source: Box<vectors::engine::VectorsError>,
    },
    /// The query files hold fewer JSON rows than queries read from them.
    #[error("query {id}: no row in the query files")]
    NoRow { id: String },
}

fn at(path: &Path) -> impl FnOnce(io::Error) -> VectorsBinError + '_ {
    move |source| VectorsBinError::Io { path: path.to_path_buf(), source }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bad_query_line_names_file_and_line() {
        let path = std::env::temp_dir().join(format!("hs-vectors-raw-{}.jsonl", std::process::id()));
        std::fs::write(&path, "{\"id\":\"a\"}\nnot json\n").unwrap();
        let e = raw_rows(&[path.to_string_lossy().into_owned()]).err();
        std::fs::remove_file(&path).unwrap();
        assert!(matches!(e, Some(VectorsBinError::Json { line: 2, .. })), "{e:?}");
    }

    #[test]
    fn a_missing_query_file_names_its_path() {
        let e = raw_rows(&["/nonexistent/q.jsonl".to_string()]).err().map(|e| e.to_string());
        assert!(e.is_some_and(|e| e.starts_with("/nonexistent/q.jsonl: ")));
    }
}
