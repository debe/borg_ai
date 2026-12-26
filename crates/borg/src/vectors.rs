//! Vector recall for the Stop step (internal evaluation "vectors", not published).
//!
//! Word matching (BM25) shortlists the lessons the consequence model reads at a turn end. It misses lessons
//! that share no rare word with the work: paraphrased or abstract ones, German work against English
//! lessons, renamed identifiers. Vectors add those, and only those:
//!
//! - **Where:** only on the Stop path, after the free gate passed and right before the consequence model
//!   call (seconds), where loading the embedder is small next to it. Prompt, early delivery and the free
//!   gate stay BM25 only.
//! - **How:** no rank fusion. The shortlist is BM25's top `SHORTLIST` (30), plus up to `k` vector hits
//!   not already in it, under the same scope rule and done set (`extend`). The model decides relevance;
//!   vectors only add recall. R3b's widening stays BM25-based. With the whole-store pool (whole.rs) the
//!   shortlist only orders the fill when the pool overflows its budget.
//! - **Shadow:** a detached check also logs every eligible lesson's cosine to the work (`scored`,
//!   pools.rs `cos`), and whether the shortlist would hold it, even when the pool fits. Logged only:
//!   it never changes what the model is shown.
//! - **One embedder per process:** `engine::Embedder::shared` loads the model once and keeps it while
//!   the model's files are unchanged; queries (`engine::query_scored`, which keeps each hit's score) and
//!   index updates use it.
//! - **Index:** an embedded SeekStorm vector index per store (`<store>/vectors/`), one vector per lesson
//!   (question + situations + consequence), updated after `borg learn` / `borg assimilate --apply`, after a
//!   mesh sync brings new lessons or quarantines a revoked member's, and by `borg vectors --rebuild`; a
//!   missing index is built by the first update. A lesson without a vector is simply BM25-only.
//! - **Model:** Model2Vec potion-multilingual-128M from a local directory (`BORG_VECTOR_MODEL`), fetched
//!   once by `borg vectors --fetch`; never downloaded inside a hook. The embedding matrix is mapped, not
//!   read: a query touches only the rows of its own tokens.
//! - **Fail open:** no model, no index, a locked index or any error = BM25 only. On by default:
//!   `borg doctor` warns about a missing model or index (doctor.rs); `BORG_VECTORS=off` disables it; a lean
//!   build (`--no-default-features`) never has it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::conscience::{self, Challenge, Names};
use crate::trust;

pub mod doctor;
pub mod model;
#[cfg(feature = "vectors")]
mod unigram;

pub use model::{MODEL_FILES, MODEL_REPO, MODEL_REVISION, enabled, index_dir, model_dir, model_present};

/// Vector hits added to the shortlist at most (`BORG_VECTOR_K`). Baseline: the internal evaluation
/// "vectors" setting; with the whole-store pool (whole.rs) the shortlist only orders what fills the
/// budget when the pool overflows.
pub const DEFAULT_K: usize = 10;

/// BM25 lessons the Stop's consequence model sees before vector additions. Baseline: top 30 found as
/// much as a top 20 plus vectors (internal evaluation "vectors"); with the whole-store pool it is the
/// overflow order's head (whole.rs `select`).
pub const SHORTLIST: usize = 30;

/// Vector hits fetched beyond `k` + the shortlist (`shortlist`). Guard: done, out-of-scope and
/// BM25-listed hits are dropped after the search, so a search of exactly `k` could come back short.
pub const OVER_FETCH: usize = 30;

/// SeekStorm's segment number bits of the index (2^11 segments). Method: SeekStorm's own default for an
/// index of this size; borg-search's evaluation builds its indexes with the same layout.
pub const SEGMENT_BITS: usize = 11;

/// How many vector hits the Stop step adds at most (`BORG_VECTOR_K`, default `DEFAULT_K`).
pub fn k() -> usize {
    std::env::var("BORG_VECTOR_K").ok().and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_K)
}

/// The text a lesson is embedded from: question, situations, consequence.
pub fn lesson_text(c: &Challenge) -> String {
    format!("{}\n{}\n{}", c.question, c.situations.join("\n"), c.consequence)
}

/// The Stop shortlist: `bm25` (BM25's top `SHORTLIST`, as `select_scoped` returns it) and then, in vector order,
/// up to `k` lessons of `ranked` (lesson ids, best first) that `bm25` lacks. Each added lesson must be in
/// `pool` (the lessons not done this session), in scope for `scope_text` (`rank_scoped`'s rule), not
/// superseded and not dormant (a dormant lesson needs a strong word match, which a vector hit is not).
pub fn extend<'a>(bm25: Vec<&'a Challenge>, ranked: &[String], pool: &'a [Challenge], scope_text: &str, k: usize) -> Vec<&'a Challenge> {
    if k == 0 || ranked.is_empty() {
        return bm25;
    }
    extend_in(bm25, ranked, pool, &Names::of(scope_text), &trust::successors(pool), k)
}

/// `extend` from what the caller holds that no lesson's wording changes: `have` is
/// `Names::of(scope_text)`, `successors` is `trust::successors(pool)` (conscience.rs `rank_raw_in`).
pub fn extend_in<'a>(
    bm25: Vec<&'a Challenge>,
    ranked: &[String],
    pool: &'a [Challenge],
    have: &Names,
    successors: &std::collections::HashMap<String, String>,
    k: usize,
) -> Vec<&'a Challenge> {
    if k == 0 || ranked.is_empty() {
        return bm25;
    }
    let mut seen: HashSet<&str> = bm25.iter().map(|c| c.id.as_str()).collect();
    let mut out = bm25;
    let mut added = 0;
    for id in ranked {
        if added == k {
            break;
        }
        let Some(c) = pool.iter().find(|c| &c.id == id) else { continue };
        if seen.contains(c.id.as_str()) || !conscience::in_scope(c, have) || c.dormant || successors.contains_key(&c.id) {
            continue;
        }
        seen.insert(c.id.as_str());
        out.push(c);
        added += 1;
    }
    out
}

/// The Stop step's shortlist for the lessons file `lessons`: BM25's top `n` over `context` (scoped by
/// `scope_text`) extended by the vector index's hits (`extend`). Without vectors (off, no model, no index,
/// any error) it is exactly BM25's top `n`. Also returns how many lessons the vectors added.
pub fn shortlist<'a>(lessons: &Path, pool: &'a [Challenge], context: &str, scope_text: &str, n: usize) -> (Vec<&'a Challenge>, usize) {
    shortlist_in(lessons, pool, &conscience::rank_scoped(pool, context, scope_text), context, scope_text, n)
}

/// `shortlist` from the BM25 ranking the caller holds: `ranked` is `rank_scoped(pool, context,
/// scope_text)` (hook.rs `pool` ranks the pool once for the fill and the shortlist).
pub fn shortlist_in<'a>(
    lessons: &Path,
    pool: &'a [Challenge],
    ranked: &[(f64, &'a Challenge)],
    context: &str,
    scope_text: &str,
    n: usize,
) -> (Vec<&'a Challenge>, usize) {
    let k = k();
    if !enabled() || k == 0 {
        return (top(ranked, n), 0);
    }
    // Ask for more than `k`: done, out-of-scope and BM25-listed hits are dropped after the search.
    let vector = recall(lessons, &query_tail(context), k + n + OVER_FETCH);
    shortlist_ranked(pool, ranked, scope_text, n, &vector)
}

/// `shortlist` with the vector index's hits given (`ranked`, lesson ids best first; empty: BM25 alone).
pub fn shortlist_from<'a>(pool: &'a [Challenge], context: &str, scope_text: &str, n: usize, ranked: &[String]) -> (Vec<&'a Challenge>, usize) {
    shortlist_ranked(pool, &conscience::rank_scoped(pool, context, scope_text), scope_text, n, ranked)
}

/// `shortlist_from` from the BM25 ranking the caller holds: `ranked` is `rank_scoped(pool, context,
/// scope_text)`, `vector` the vector index's hits (lesson ids, best first).
pub fn shortlist_ranked<'a>(
    pool: &'a [Challenge],
    ranked: &[(f64, &'a Challenge)],
    scope_text: &str,
    n: usize,
    vector: &[String],
) -> (Vec<&'a Challenge>, usize) {
    extended(ranked, n, |bm25, k| extend(bm25, vector, pool, scope_text, k))
}

/// `shortlist_ranked` from what the caller holds that no lesson's wording changes (`extend_in`).
pub fn shortlist_ranked_in<'a>(
    pool: &'a [Challenge],
    ranked: &[(f64, &'a Challenge)],
    have: &Names,
    successors: &std::collections::HashMap<String, String>,
    n: usize,
    vector: &[String],
) -> (Vec<&'a Challenge>, usize) {
    extended(ranked, n, |bm25, k| extend_in(bm25, vector, pool, have, successors, k))
}

/// `ranked`'s top `n` extended by `extend` (up to `k` vector hits; none with vectors off), and how many
/// it added.
fn extended<'a>(
    ranked: &[(f64, &'a Challenge)],
    n: usize,
    extend: impl FnOnce(Vec<&'a Challenge>, usize) -> Vec<&'a Challenge>,
) -> (Vec<&'a Challenge>, usize) {
    let bm25 = top(ranked, n);
    let before = bm25.len();
    let out = extend(bm25, if enabled() { k() } else { 0 });
    let added = out.len() - before;
    (out, added)
}

/// The first `n` lessons of `ranked` (`conscience::select_scoped` of the ranking it holds).
fn top<'a>(ranked: &[(f64, &'a Challenge)], n: usize) -> Vec<&'a Challenge> {
    ranked.iter().take(n).map(|(_, c)| *c).collect()
}

/// What the consequence model reads of the work (predict.rs `prompt`): the last `TAIL` characters.
pub fn query_tail(context: &str) -> String {
    let chars: Vec<char> = context.chars().collect();
    chars[chars.len().saturating_sub(crate::predict::TAIL)..].iter().collect()
}

/// The ids of the lessons nearest to `text`, best first, at most `n`; empty whenever vectors are not
/// available (fail open: no model, no index, the index being written, any error or panic).
pub fn recall(lessons: &Path, text: &str, n: usize) -> Vec<String> {
    scored(lessons, text, n).unwrap_or_default().into_iter().map(|(id, _)| id).collect()
}

/// The lessons nearest to `text` with their cosine to it, best first, at most `n`; None whenever
/// vectors are not available (fail open, as `recall`). The embedder is the process's one
/// (`engine::Embedder::shared`): a check that calls this twice loads it once.
pub fn scored(lessons: &Path, text: &str, n: usize) -> Option<Vec<(String, f32)>> {
    #[cfg(feature = "vectors")]
    {
        if !enabled() {
            return None;
        }
        let (index, model) = (index_dir(lessons), model_dir());
        if !index.join(engine::MANIFEST).is_file() || !model_present(&model) {
            return None;
        }
        let text = text.to_string();
        std::panic::catch_unwind(move || engine::Embedder::shared(&model).and_then(|e| engine::query_scored(&e, &index, &model, &text, n)).ok()).ok().flatten()
    }
    #[cfg(not(feature = "vectors"))]
    {
        let _ = (lessons, text, n);
        None
    }
}

/// Bring the index of `lessons` up to date after lessons were written (`borg learn`, `borg assimilate
/// --apply`, a mesh sync), building it if it is missing (the first lesson after `--fetch` needs no
/// `--rebuild`). Quiet and fail-open: without the model or with vectors off it does nothing; an error is
/// one line on stderr. Returns the number of lessons embedded.
pub fn refresh(lessons: &Path) -> usize {
    #[cfg(feature = "vectors")]
    {
        if !enabled() || !lessons.is_file() || !model_present(&model_dir()) {
            return 0;
        }
        let lessons = lessons.to_path_buf();
        match std::panic::catch_unwind(move || engine::update(&lessons, &model_dir(), false)) {
            Ok(Ok(n)) => n,
            Ok(Err(e)) => {
                eprintln!("borg vectors: index not updated ({e}); `borg vectors --rebuild` retries");
                0
            }
            Err(_) => 0,
        }
    }
    #[cfg(not(feature = "vectors"))]
    {
        let _ = lessons;
        0
    }
}

/// Whether the vector index of `lessons` holds a vector of a lesson `erased` names: its manifest's ids
/// (forget.rs). False without an index.
pub fn names_any(lessons: &Path, erased: &impl Fn(&str) -> bool) -> bool {
    #[derive(serde::Deserialize)]
    struct Ids<'a> {
        #[serde(default, borrow)]
        lessons: Option<crate::jsonl::Members<'a>>,
    }
    let Ok(text) = std::fs::read_to_string(index_dir(lessons).join(model::MANIFEST)) else { return false };
    serde_json::from_str::<Ids>(&text).is_ok_and(|m| m.lessons.is_some_and(|k| k.0.iter().any(|(id, _)| erased(id))))
}

/// Removes the vector index of `lessons` when its manifest names a lesson `erased` names ([`names_any`]),
/// and a rebuild's unfinished one, deciding under the index's write lock (`borg memory forget`,
/// forget.rs): a rebuild in flight, which loaded the lessons before an erase and writes their vectors
/// after it, is waited for and its manifest read, so an erased lesson's vector never stays. Whether it
/// removed the index; a missing index is built by the next `refresh`.
///
/// # Errors
/// When the lock cannot be taken or the index cannot be removed.
pub fn drop_index_naming(lessons: &Path, erased: &impl Fn(&str) -> bool) -> std::io::Result<bool> {
    let index = index_dir(lessons);
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(index.with_file_name("vectors.lock"))?;
    lock.lock()?;
    let named = names_any(lessons, erased);
    let gone = if named { vec![index.with_file_name("vectors.new"), index] } else { vec![index.with_file_name("vectors.new")] };
    for dir in gone {
        match std::fs::remove_dir_all(&dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(named)
}

#[cfg(feature = "vectors")]
const USAGE: &str = "usage: borg vectors [--store LESSONS.jsonl] [--rebuild] | borg vectors --fetch";

/// `borg vectors`: status of the model and the store's index; `--rebuild` (re)builds the index;
/// `--fetch` downloads the model (pinned revision, sha256 checked); `--query` (reached only as
/// `borg debug vectors --query`) prints the Stop step's shortlist for a context on stdin (offline
/// checks, latency). The exit code.
pub fn main(args: &[&str]) -> i32 {
    let flag = |f: &str| args.iter().position(|a| *a == f).and_then(|i| args.get(i + 1)).copied();
    // Without --store: the collective the current directory routes to (as the hooks do).
    let store = flag("--store").map(PathBuf::from).unwrap_or_else(|| {
        let cwd = std::env::current_dir().map(|d| d.display().to_string()).unwrap_or_default();
        let base = crate::learn::home();
        match crate::collective::load().ok().flatten() {
            Some(cfg) => match crate::collective::route(Some(&cfg), &cwd, &base) {
                crate::collective::Route::Collective { home, .. } => home.join("lessons.jsonl"),
                crate::collective::Route::Off => base.join("lessons.jsonl"),
            },
            None => base.join("lessons.jsonl"),
        }
    });
    #[cfg(not(feature = "vectors"))]
    {
        let _ = store;
        eprintln!("borg vectors: this borg is a lean build (--no-default-features); reinstall without that flag: cargo install borg-ai --locked --force");
        1
    }
    #[cfg(feature = "vectors")]
    {
        if args.contains(&"--fetch") {
            return fetch(std::env::var("BORG_VECTOR_URL").ok().as_deref());
        }
        if args.contains(&"--query") {
            use std::io::Read;
            let mut context = String::new();
            let _ = std::io::stdin().read_to_string(&mut context);
            let mut pool = conscience::load(&store, None);
            crate::absorb::withhold_beside(&store, &mut pool, None);
            let scope_text = flag("--scope").map(str::to_string).unwrap_or_else(|| context.clone());
            let t = std::time::Instant::now();
            let (list, added) = shortlist(&store, &pool, &context, &scope_text, SHORTLIST);
            for (i, c) in list.iter().enumerate() {
                println!("{}\t{}", c.id, if i >= list.len() - added { "vector" } else { "bm25" });
            }
            eprintln!("{} bm25 + {added} vector in {:.1} ms", list.len() - added, t.elapsed().as_secs_f64() * 1000.0);
            return 0;
        }
        if args.iter().any(|a| a.starts_with("--") && !["--store", "--rebuild", "--scope"].contains(a)) {
            eprintln!("{USAGE}");
            return 2;
        }
        let model = model_dir();
        if !model_present(&model) {
            println!("model: missing at {} (`borg vectors --fetch`); the Stop step uses BM25 only", model.display());
            return i32::from(args.contains(&"--rebuild"));
        }
        println!("model: {}", model.display());
        if !enabled() {
            println!("vectors: off (BORG_VECTORS=off)");
        }
        if args.contains(&"--rebuild") {
            let t = std::time::Instant::now();
            return match engine::update(&store, &model, true) {
                Ok(n) => {
                    println!("index rebuilt: {n} lessons embedded in {:.2} s ({})", t.elapsed().as_secs_f64(), index_dir(&store).display());
                    0
                }
                Err(e) => {
                    eprintln!("borg vectors --rebuild: {e}");
                    1
                }
            };
        }
        match engine::status(&store, &model) {
            Ok(s) => println!("{s}"),
            Err(e) => println!("index: {e}"),
        }
        0
    }
}

/// `borg vectors --fetch` from `mirror` (a base URL serving the model's files; None: Hugging Face at
/// the pinned revision). `main` passes `BORG_VECTOR_URL`; setup passes the mirror it asked for. The
/// exit code.
pub fn fetch(mirror: Option<&str>) -> i32 {
    #[cfg(not(feature = "vectors"))]
    {
        let _ = mirror;
        eprintln!("borg vectors: this borg is a lean build (--no-default-features); reinstall without that flag: cargo install borg-ai --locked --force");
        1
    }
    #[cfg(feature = "vectors")]
    {
        match engine::fetch(&model_dir(), mirror) {
            Ok(()) => {
                println!("model ready at {}", model_dir().display());
                0
            }
            Err(e) => {
                eprintln!("borg vectors --fetch: {e}");
                1
            }
        }
    }
}

#[cfg(feature = "vectors")]
pub mod engine {
    //! The embedder (Model2Vec on a mapped model file) and the SeekStorm index.

    use std::collections::BTreeMap;
    use std::fs::File;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};

    use seekstorm::commit::Commit;
    use seekstorm::index::{
        AccessType, Close, Clustering, Document, DocumentCompression, FieldType, FrequentwordType, IndexDocuments, IndexMetaObject, LexicalSimilarity,
        NgramSet, SchemaField, StemmerType, StopwordType, TokenizerType, create_index, open_index,
    };
    use seekstorm::search::{QueryRewriting, QueryType, ResultType, Search, SearchMode};
    use seekstorm::vector::{Embedding, Inference, Precision, Quantization};
    use seekstorm::vector_similarity::{AnnMode, VectorSimilarity};
    use serde::{Deserialize, Serialize};
    use serde_json::Value;

    pub use super::model::MANIFEST;
    use super::model::identity;
    use super::{MODEL_FILES, MODEL_REPO, MODEL_REVISION, lesson_text};
    use crate::conscience;
    use crate::follow::Mark;

    #[derive(Serialize, Deserialize, Default)]
    struct Manifest {
        /// The model's identity (`identity`); another model's vectors are not comparable.
        model: String,
        dims: usize,
        /// Lesson id -> hash of the text its vector was made from.
        lessons: BTreeMap<String, String>,
    }

    /// A Model2Vec static model: tokenizer + embedding matrix, mean pooling, normalised. The matrix stays
    /// in the mapped file; only the rows of a text's tokens are read.
    pub struct Embedder {
        tokenizer: Tok,
        map: memmap2::Mmap,
        embeddings: Tensor,
        weights: Option<Tensor>,
        mapping: Option<Tensor>,
        unk: Option<u32>,
        normalize: bool,
    }

    #[allow(clippy::large_enum_variant)] // one per process
    enum Tok {
        /// Unigram models (potion-multilingual-128M): the fast path (unigram.rs).
        Fast(super::unigram::Unigram),
        Full(tokenizers::Tokenizer),
    }

    struct Tensor {
        dtype: safetensors::Dtype,
        shape: Vec<usize>,
        start: usize,
    }

    impl Embedder {
        /// The embedder of the model in `dir`.
        ///
        /// # Errors
        ///
        /// `TokenizerFile`/`Tokenizer` when `tokenizer.json` cannot be read or parsed, `ModelFile` and
        /// `Safetensors` when `model.safetensors` cannot be opened, mapped or read, `NoEmbeddings` or
        /// `UnsupportedEmbeddings` when it holds no usable embedding matrix.
        pub fn load(dir: &Path) -> Result<Embedder, VectorsError> {
            let json = std::fs::read_to_string(dir.join("tokenizer.json")).map_err(VectorsError::TokenizerFile)?;
            let tokenizer = match super::unigram::Unigram::parse(&json) {
                Some(u) => Tok::Fast(u),
                None => Tok::Full(json.parse().map_err(VectorsError::Tokenizer)?),
            };
            let file = File::open(dir.join("model.safetensors")).map_err(VectorsError::ModelFile)?;
            // SAFETY: `Mmap::map` is unsafe because the mapping aliases the file: a write to it through
            // another handle would change bytes behind `&[u8]`, and a truncation would make reads SIGBUS.
            // Borg never writes `model.safetensors` in place: `fetch` downloads into `.part` and renames it
            // over the old file, so a mapping keeps the old inode intact. Only an outside in-place rewrite
            // or truncation of the model breaks this, which borg does not guard against. Every read goes
            // through `self.map.get(range)` (`value`), so a corrupt header cannot read past the mapping.
            let map = unsafe { memmap2::Mmap::map(&file) }.map_err(VectorsError::ModelFile)?;
            let (header, meta) = safetensors::SafeTensors::read_metadata(&map).map_err(VectorsError::Safetensors)?;
            let tensor = |name: &str| meta.info(name).map(|i| Tensor { dtype: i.dtype, shape: i.shape.clone(), start: 8 + header + i.data_offsets.0 });
            let embeddings = tensor("embeddings").or_else(|| tensor("0")).or_else(|| tensor("embedding.weight")).ok_or(VectorsError::NoEmbeddings)?;
            if embeddings.shape.len() != 2 || size(embeddings.dtype).is_none() {
                return Err(VectorsError::UnsupportedEmbeddings);
            }
            let config: Value = std::fs::read(dir.join("config.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
            let unk = match &tokenizer {
                Tok::Full(t) => match t.get_model() {
                    tokenizers::ModelWrapper::WordPiece(m) => t.token_to_id(&m.unk_token),
                    tokenizers::ModelWrapper::WordLevel(m) => t.token_to_id(&m.unk_token),
                    tokenizers::ModelWrapper::BPE(m) => m.unk_token.as_deref().and_then(|u| t.token_to_id(u)),
                    tokenizers::ModelWrapper::Unigram(_) => None,
                },
                // As model2vec-rs: a Unigram model names no unk token, and no token is dropped.
                Tok::Fast(_) => None,
            };
            Ok(Embedder {
                tokenizer,
                embeddings,
                weights: tensor("weights"),
                mapping: tensor("mapping"),
                map,
                unk,
                normalize: config["normalize"].as_bool().unwrap_or(true),
            })
        }

        /// The text's token ids (no special tokens).
        pub fn ids(&self, text: &str) -> Option<Vec<u32>> {
            match &self.tokenizer {
                Tok::Fast(u) => u.ids(text),
                Tok::Full(t) => t.encode_fast(text, false).ok().map(|e| e.get_ids().to_vec()),
            }
        }

        pub fn dims(&self) -> usize {
            self.embeddings.shape[1]
        }

        fn value(&self, t: &Tensor, i: usize) -> Option<f64> {
            let w = size(t.dtype)?;
            let b = self.map.get(t.start + i * w..t.start + (i + 1) * w)?;
            Some(match t.dtype {
                safetensors::Dtype::F64 => f64::from_le_bytes(b.try_into().ok()?),
                safetensors::Dtype::F32 => f32::from_le_bytes(b.try_into().ok()?) as f64,
                safetensors::Dtype::F16 => half::f16::from_le_bytes(b.try_into().ok()?).to_f64(),
                safetensors::Dtype::I8 => b[0] as i8 as f64,
                safetensors::Dtype::I32 => i32::from_le_bytes(b.try_into().ok()?) as f64,
                safetensors::Dtype::I64 => i64::from_le_bytes(b.try_into().ok()?) as f64,
                _ => return None,
            })
        }

        /// Model2Vec's `encode` without the 512-token cut: mean of the token rows (each scaled by its
        /// weight, if the model has weights), normalised.
        pub fn embed(&self, text: &str) -> Vec<f32> {
            let (rows, dims) = (self.embeddings.shape[0], self.dims());
            let mut sum = vec![0.0f64; dims];
            let Some(ids) = self.ids(text) else { return vec![0.0; dims] };
            let mut n = 0usize;
            for id in ids {
                if Some(id) == self.unk {
                    continue;
                }
                let tok = id as usize;
                let row = self.mapping.as_ref().and_then(|m| self.value(m, tok)).map_or(tok, |r| r as usize);
                if row >= rows {
                    continue;
                }
                let scale = self.weights.as_ref().and_then(|w| self.value(w, tok)).unwrap_or(1.0);
                for (d, s) in sum.iter_mut().enumerate() {
                    *s += self.value(&self.embeddings, row * dims + d).unwrap_or(0.0) * scale;
                }
                n += 1;
            }
            let mut v: Vec<f32> = sum.into_iter().map(|s| (s / n.max(1) as f64) as f32).collect();
            if self.normalize {
                let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-12);
                v.iter_mut().for_each(|x| *x /= norm);
            }
            v
        }
    }

    fn size(d: safetensors::Dtype) -> Option<usize> {
        use safetensors::Dtype::*;
        match d {
            F64 | I64 => Some(8),
            F32 | I32 => Some(4),
            F16 => Some(2),
            I8 => Some(1),
            _ => None,
        }
    }

    /// FNV-1a over the lesson text: whether a lesson's vector is current.
    fn hash(text: &str) -> String {
        let mut h: u64 = 0xcbf29ce484222325;
        for b in text.bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        format!("{h:016x}")
    }

    fn ms(d: std::time::Duration) -> f64 {
        d.as_secs_f64() * 1000.0
    }

    /// Stdout goes to /dev/null while it lives. SeekStorm prints status lines (commits) to stdout, which
    /// is the hook's answer channel; it cannot be muted on an opened index.
    /// One redirection at a time: two overlapping ones would save and restore each other's /dev/null,
    /// leaving stdout muted for good (threads in one process, as in the test harness).
    static QUIET: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// The original stdout (a CLOEXEC duplicate, closed on drop) while stdout points at /dev/null.
    struct Quiet(Option<std::os::fd::OwnedFd>, #[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

    impl Quiet {
        fn new() -> Quiet {
            use std::io::Write;
            use std::os::fd::{AsFd, AsRawFd};
            let guard = QUIET.lock().unwrap_or_else(|e| e.into_inner());
            let _ = std::io::stdout().flush();
            let saved = std::io::stdout().as_fd().try_clone_to_owned();
            // Write mode: a read-only descriptor on 1 would make every `println!` fail.
            let null = std::fs::OpenOptions::new().write(true).open("/dev/null");
            let (Ok(saved), Ok(null)) = (saved, null) else { return Quiet(None, guard) };
            // SAFETY: both descriptors are open for the whole call (`null` is a live `File`, 1 is the
            // process's stdout). dup2 swaps fd 1 atomically: it is never closed in between, so no other
            // open can take number 1, and no `OwnedFd` owns fd 1 (std's stdout only borrows it), so no
            // owner sees its descriptor replaced. `null` is closed when it drops; fd 1 keeps the file.
            if unsafe { libc::dup2(null.as_raw_fd(), 1) } < 0 {
                return Quiet(None, guard);
            }
            Quiet(Some(saved), guard)
        }
    }

    impl Drop for Quiet {
        fn drop(&mut self) {
            use std::io::Write;
            use std::os::fd::AsRawFd;
            let _ = std::io::stdout().flush();
            if let Some(saved) = self.0.take() {
                // SAFETY: `saved` is the open duplicate of the original stdout made in `new`, alive until
                // the end of this block; dup2 swaps it onto fd 1 atomically, which no `OwnedFd` owns (see
                // `new`). `saved` itself is closed when it drops right after.
                unsafe { libc::dup2(saved.as_raw_fd(), 1) };
            }
        }
    }

    fn runtime() -> Result<tokio::runtime::Runtime, VectorsError> {
        tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(VectorsError::Runtime)
    }

    /// An advisory lock beside the index (`vectors.lock`): exclusive while writing, shared while reading.
    struct Lock(#[allow(dead_code)] File);

    /// None when the lock is held elsewhere (`wait` false) or cannot be taken. Released when the file
    /// closes (std's `File::lock` family: flock(2) on Linux and macOS).
    fn lock(index: &Path, exclusive: bool, wait: bool) -> Option<Lock> {
        let path = index.with_file_name("vectors.lock");
        let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path).ok()?;
        let locked = match (exclusive, wait) {
            (true, true) => f.lock().is_ok(),
            (false, true) => f.lock_shared().is_ok(),
            (true, false) => f.try_lock().is_ok(),
            (false, false) => f.try_lock_shared().is_ok(),
        };
        locked.then_some(Lock(f))
    }

    #[cfg(test)]
    #[test]
    fn readers_share_the_lock_and_a_writer_waits_for_none_of_them() {
        let dir = std::env::temp_dir().join(format!("borg-vectors-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let index = dir.join("index");
        let a = lock(&index, false, false).expect("a reader");
        let b = lock(&index, false, false).expect("readers share it");
        assert!(lock(&index, true, false).is_none(), "no writer while readers hold it");
        drop((a, b));
        // Waits: a process another test is just starting holds a copy of the readers' files until its exec.
        let w = lock(&index, true, true).expect("a writer once they are gone");
        assert!(lock(&index, false, false).is_none(), "no reader while a writer holds it");
        drop(w);
        assert!(lock(&index, false, true).is_some(), "a waiting reader gets a free lock");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(test)]
    #[test]
    fn the_schema_is_the_one_the_index_was_always_built_with() {
        let old: Vec<SchemaField> = serde_json::from_str(
            r#"[{"field":"vector","field_type":"Json","store":false,"index_lexical":false,"index_vector":true},
                {"field":"id","field_type":"Text","store":true,"index_lexical":false,"index_vector":false}]"#,
        )
        .unwrap();
        assert_eq!(serde_json::to_value(schema()).unwrap(), serde_json::to_value(old).unwrap());
    }

    #[cfg(test)]
    #[test]
    fn errors_keep_the_text_borg_vectors_printed() {
        let dir = std::env::temp_dir().join(format!("borg-vectors-errors-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let load = Embedder::load(&dir).err().unwrap();
        assert!(matches!(load, VectorsError::TokenizerFile(_)) && load.to_string().starts_with("tokenizer: "), "{load}");
        let lessons = dir.join("lessons.jsonl");
        let status = status(&lessons, &dir).unwrap_err();
        assert_eq!(status.to_string(), format!("none at {} (`borg vectors --rebuild`)", super::index_dir(&lessons).display()));
        let parity = parity(&dir, &[]).unwrap_err();
        assert!(matches!(&parity, VectorsError::Io { path, .. } if path.ends_with("tokenizer.json")), "{parity:?}");
        let download = VectorsError::Download { name: "model.safetensors", got: "".into(), want: "abc" };
        assert_eq!(download.to_string(), "model.safetensors: download failed or sha256 mismatch (got , want abc)");
        let _ = std::fs::remove_dir_all(dir);
    }

    fn read_manifest(index: &Path) -> Option<Manifest> {
        serde_json::from_str(&std::fs::read_to_string(index.join(MANIFEST)).ok()?).ok()
    }

    /// The query: embed `text`, search the index, map hits to lesson ids (stored with each vector),
    /// best first. It loads the embedder for this one call and leaks it (`mem::forget`: a hook process
    /// ends right after, and freeing the vocabulary would only cost time): never call it in a loop, or
    /// twice in a process; `query_scored` with `Embedder::shared` loads it once.
    ///
    /// # Errors
    ///
    /// As `Embedder::load` and `query_scored`.
    pub fn query(index: &Path, model: &Path, text: &str, n: usize) -> Result<Vec<String>, VectorsError> {
        let t = std::time::Instant::now();
        let embedder = Embedder::load(model)?;
        let loaded = t.elapsed();
        let hits = query_scored(&embedder, index, model, text, n);
        std::mem::forget(embedder);
        if std::env::var_os("BORG_VECTORS_TRACE").is_some() {
            eprintln!("vectors: load {:.1} ms", ms(loaded));
        }
        Ok(hits?.into_iter().map(|(id, _)| id).collect())
    }

    /// The stat of each file a model directory's embedder comes from (`MODEL_FILES`) and of its
    /// `REVISION`: unchanged, the loaded embedder is the model's.
    type Marks = [Mark; 4];

    /// The embedders `Embedder::shared` loaded: one per model directory, with the marks it was loaded under.
    static LOADED: Mutex<Vec<(PathBuf, Marks, Arc<Embedder>)>> = Mutex::new(Vec::new());

    fn marks(dir: &Path) -> Marks {
        let [a, b, c] = MODEL_FILES.map(|(name, _)| Mark::at(&dir.join(name)));
        [a, b, c, Mark::at(&dir.join("REVISION"))]
    }

    impl Embedder {
        /// The process's embedder for the model in `dir`, loaded on first use and kept while the stats of
        /// its files and `REVISION` are unchanged (four stats per call, no read): a detached check's
        /// shortlist and its logged cosines, and every index update of a long-running process (the mesh
        /// daemon's sessions, `update`), share one load. A changed model (`fetch` renames new files in) is
        /// loaded again and replaces the old one, which is freed when its last user lets go of it. The stats
        /// are taken before the load, so a file replaced during it is loaded again at the next call.
        ///
        /// # Errors
        ///
        /// As `Embedder::load`, when the model is not loaded yet or changed.
        pub fn shared(dir: &Path) -> Result<Arc<Embedder>, VectorsError> {
            let marks = marks(dir);
            let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((_, _, e)) = loaded.iter().find(|(d, m, _)| d == dir && *m == marks) {
                return Ok(Arc::clone(e));
            }
            let e = Arc::new(Embedder::load(dir)?);
            loaded.retain(|(d, _, _)| d != dir);
            loaded.push((dir.to_path_buf(), marks, Arc::clone(&e)));
            Ok(e)
        }
    }

    /// The embedder `Embedder::shared` holds for `dir`, as it is: neither loaded nor checked.
    #[cfg(test)]
    pub(super) fn loaded(dir: &Path) -> Option<Arc<Embedder>> {
        LOADED.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(d, _, _)| d == dir).map(|(_, _, e)| Arc::clone(e))
    }

    /// `query` with a loaded `embedder` (`Embedder::shared`): the hits with their scores, the dot
    /// product of normalised vectors (the cosine), best first, at most `n`; ids once each.
    ///
    /// # Errors
    ///
    /// `IndexBusy` while an update holds the index longer than the wait, `NoManifest` and `OtherModel`
    /// when the index is missing or another model's, `Runtime` and `Index` when the search cannot run.
    pub fn query_scored(embedder: &Embedder, index: &Path, model: &Path, text: &str, n: usize) -> Result<Vec<(String, f32)>, VectorsError> {
        // A write (after `borg learn`) takes well under a second: wait briefly rather than give up.
        let _lock = (0..15)
            .find_map(|i| {
                if i > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                lock(index, false, false)
            })
            .ok_or(VectorsError::IndexBusy)?;
        let manifest = read_manifest(index).ok_or(VectorsError::NoManifest)?;
        if manifest.model != identity(model) {
            return Err(VectorsError::OtherModel);
        }
        let t = std::time::Instant::now();
        let v = embedder.embed(text);
        let embedded = t.elapsed();
        let _quiet = Quiet::new();
        runtime()?.block_on(async {
            let idx = open_index(index).await.map_err(at_index(index))?;
            let r = idx
                .search(
                    String::new(),
                    Some(Embedding::F32(v)),
                    QueryType::Union,
                    SearchMode::Vector { similarity_threshold: None, ann_mode: AnnMode::All },
                    false,
                    0,
                    n,
                    ResultType::Topk,
                    false,
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                    QueryRewriting::SearchOnly,
                )
                .await;
            let fields = std::collections::HashSet::from(["id".to_string()]);
            let mut hits: Vec<(String, f32)> = Vec::new();
            for hit in &r.results {
                let doc = idx.read().await.get_document(hit.doc_id, false, &None, &fields, &[]).await;
                if let Some(id) = doc.ok().and_then(|d| d.get("id").and_then(Value::as_str).map(str::to_string))
                    && !hits.iter().any(|(x, _)| *x == id)
                {
                    hits.push((id, hit.score));
                }
            }
            idx.close().await;
            if std::env::var_os("BORG_VECTORS_TRACE").is_some() {
                eprintln!("vectors: embed {:.1} ms, index {:.1} ms", ms(embedded), ms(t.elapsed() - embedded));
            }
            Ok(hits)
        })
    }

    /// Bring the index of `lessons` up to date: new lessons are added; a changed or removed lesson, a model
    /// change or `rebuild` rebuilds it (into a fresh directory, swapped in under the lock). The number of
    /// lessons embedded. The model is the process's (`Embedder::shared`), loaded only when there is
    /// something to embed.
    ///
    /// # Errors
    ///
    /// `Lock` when the index cannot be locked, `Embedder::load`'s errors, `Io` when the index directory or
    /// its manifest cannot be written, `Index` when SeekStorm cannot create or open the index.
    pub fn update(lessons: &Path, model: &Path, rebuild: bool) -> Result<usize, VectorsError> {
        let index = super::index_dir(lessons);
        let _lock = lock(&index, true, true).ok_or(VectorsError::Lock)?;
        let current: Vec<conscience::Challenge> = conscience::load_unweighted(lessons, None);
        let wanted: BTreeMap<String, String> = current.iter().map(|c| (c.id.clone(), hash(&lesson_text(c)))).collect();
        let old = read_manifest(&index).filter(|_| !rebuild && super::model::built_with(lessons, model) == Some(true));
        let (fresh, mut manifest) = match old {
            Some(m) if m.lessons.iter().all(|(id, h)| wanted.get(id) == Some(h)) => (false, m),
            _ => (true, Manifest { model: identity(model), ..Default::default() }),
        };
        let add: Vec<&conscience::Challenge> = current.iter().filter(|c| !manifest.lessons.contains_key(&c.id)).collect();
        if add.is_empty() && !fresh {
            return Ok(0);
        }
        let embedder = Embedder::shared(model)?;
        manifest.dims = embedder.dims();
        let docs: Vec<Document> = add
            .iter()
            .map(|c| {
                let v: Vec<Value> = embedder.embed(&lesson_text(c)).into_iter().map(|x| Value::from(x as f64)).collect();
                Document::from([("vector".to_string(), Value::Array(v)), ("id".to_string(), Value::String(c.id.clone()))])
            })
            .collect();
        let target = if fresh { index.with_file_name("vectors.new") } else { index.clone() };
        let _quiet = Quiet::new();
        runtime()?.block_on(async {
            let idx = if fresh {
                let _ = std::fs::remove_dir_all(&target);
                std::fs::create_dir_all(&target).map_err(at(&target))?;
                create_index(&target, meta(manifest.dims), &schema(), &Vec::new(), crate::vectors::SEGMENT_BITS, true, Some(1))
                    .await
                    .map_err(at_index(&target))?
            } else {
                open_index(&target).await.map_err(at_index(&target))?
            };
            idx.index_documents(docs).await;
            idx.commit().await;
            idx.close().await;
            Ok::<(), VectorsError>(())
        })?;
        for c in &add {
            manifest.lessons.insert(c.id.clone(), wanted[&c.id].clone());
        }
        let manifest_path = target.join(MANIFEST);
        std::fs::write(&manifest_path, serde_json::to_string(&manifest)?).map_err(at(&manifest_path))?;
        if fresh {
            let _ = std::fs::remove_dir_all(&index);
            std::fs::rename(&target, &index).map_err(at(&index))?;
        }
        Ok(add.len())
    }

    /// The vector field (indexed, not stored) and the lesson id (stored, not indexed).
    fn schema() -> Vec<SchemaField> {
        let field = |name: &str, store, index_vector, field_type| {
            SchemaField::new(name.into(), store, false, index_vector, field_type, false, false, 1.0, false, false)
        };
        vec![field("vector", false, true, FieldType::Json), field("id", true, false, FieldType::Text)]
    }

    fn meta(dims: usize) -> IndexMetaObject {
        IndexMetaObject {
            id: 0,
            name: "borg-lesson-vectors".into(),
            lexical_similarity: LexicalSimilarity::Bm25f,
            tokenizer: TokenizerType::UnicodeAlphanumeric,
            stemmer: StemmerType::None,
            stop_words: StopwordType::None,
            frequent_words: FrequentwordType::None,
            ngram_indexing: NgramSet::SingleTerm as u8,
            document_compression: DocumentCompression::Snappy,
            access_type: AccessType::Mmap,
            spelling_correction: None,
            query_completion: None,
            clustering: Clustering::None,
            // Vectors come normalised from the embedder: dot product = cosine.
            inference: Inference::External { dimensions: dims, precision: Precision::F32, quantization: Quantization::None, similarity: VectorSimilarity::Dot },
        }
    }

    /// One line per fact: the index's size and how many lessons lack a current vector.
    ///
    /// # Errors
    ///
    /// `NoIndex` when the store has no index (no manifest).
    pub fn status(lessons: &Path, model: &Path) -> Result<String, VectorsError> {
        let index = super::index_dir(lessons);
        let Some(m) = read_manifest(&index) else { return Err(VectorsError::NoIndex(index)) };
        let current = conscience::load_unweighted(lessons, None);
        let stale = current.iter().filter(|c| m.lessons.get(&c.id) != Some(&hash(&lesson_text(c)))).count();
        let other = if super::model::built_with(lessons, model) == Some(false) { " (built with another model: `borg vectors --rebuild`)" } else { "" };
        Ok(format!("index: {} lessons with vectors, {stale} of {} without a current one{other} ({})", m.lessons.len(), current.len(), index.display()))
    }

    /// The offline check of the fast Unigram path (unigram.rs): the token ids of each text against
    /// `tokenizers` itself. (texts with identical ids, texts compared, the first text that differs)
    ///
    /// # Errors
    ///
    /// `Io` when `tokenizer.json` cannot be read, `NotUnigram` when it is no Unigram model, `Tokens` when
    /// `tokenizers` cannot parse it or encode a text.
    pub fn parity(model: &Path, texts: &[String]) -> Result<(usize, usize, Option<String>), VectorsError> {
        let path = model.join("tokenizer.json");
        let json = std::fs::read_to_string(&path).map_err(at(&path))?;
        let fast = super::unigram::Unigram::parse(&json).ok_or(VectorsError::NotUnigram)?;
        let full: tokenizers::Tokenizer = json.parse().map_err(VectorsError::Tokens)?;
        let (mut same, mut first) = (0, None);
        for t in texts {
            let want = full.encode_fast(t.as_str(), false).map_err(VectorsError::Tokens)?.get_ids().to_vec();
            if fast.ids(t).as_deref() == Some(want.as_slice()) {
                same += 1;
            } else if first.is_none() {
                first = Some(t.clone());
            }
        }
        Ok((same, texts.len(), first))
    }

    /// Download the model's files at the pinned revision into `dir`, each checked against its sha256
    /// before it replaces anything (curl; never called by a hook).
    /// `base` is a mirror serving the same files (`BORG_VECTOR_URL`); None: Hugging Face.
    ///
    /// # Errors
    ///
    /// `Io` when `dir` or a file in it cannot be written, `Curl` when curl cannot run, `Download` when a
    /// file did not arrive or its sha256 differs.
    pub fn fetch(dir: &Path, base: Option<&str>) -> Result<(), VectorsError> {
        std::fs::create_dir_all(dir).map_err(at(dir))?;
        let base = base.map_or_else(|| format!("https://huggingface.co/{MODEL_REPO}/resolve/{MODEL_REVISION}"), str::to_string);
        for (name, sha) in MODEL_FILES {
            let path = dir.join(name);
            let part = dir.join(format!("{name}.part"));
            if crate::update::sha256_file(&path).as_deref() == Some(sha) {
                continue;
            }
            eprintln!("fetching {name}");
            let ok = std::process::Command::new("curl")
                .args(["-fL", "--retry", "3", "-o"])
                .arg(&part)
                .arg(format!("{base}/{name}"))
                .status()
                .map_err(VectorsError::Curl)?
                .success();
            let got = crate::update::sha256_file(&part);
            if !ok || got.as_deref() != Some(sha) {
                let _ = std::fs::remove_file(&part);
                return Err(VectorsError::Download { name, got: got.unwrap_or_default().into(), want: sha });
            }
            std::fs::rename(&part, &path).map_err(at(&path))?;
        }
        let revision = dir.join("REVISION");
        std::fs::write(&revision, MODEL_REVISION).map_err(at(&revision))?;
        Ok(())
    }

    /// Why the embedder, the index or the model download failed. The text is the one these steps printed
    /// before they had a type: `borg vectors` prints it after its own prefix.
    #[derive(Debug, thiserror::Error)]
    pub enum VectorsError {
        /// `tokenizer.json` cannot be read.
        #[error("tokenizer: {0}")]
        TokenizerFile(#[source] std::io::Error),
        /// `tokenizer.json` is no tokenizer `tokenizers` reads.
        #[error("tokenizer: {0}")]
        Tokenizer(#[source] tokenizers::Error),
        /// `model.safetensors` cannot be opened or mapped.
        #[error("model: {0}")]
        ModelFile(#[source] std::io::Error),
        /// `model.safetensors` has no readable header.
        #[error("model: {0}")]
        Safetensors(#[source] safetensors::SafeTensorError),
        #[error("model: no embeddings tensor")]
        NoEmbeddings,
        #[error("model: unsupported embeddings tensor")]
        UnsupportedEmbeddings,
        /// The async runtime SeekStorm runs on cannot start.
        #[error("{0}")]
        Runtime(#[source] std::io::Error),
        /// An update holds the index's lock longer than a query waits.
        #[error("index is being written")]
        IndexBusy,
        #[error("cannot lock the index")]
        Lock,
        #[error("no manifest")]
        NoManifest,
        #[error("index was built with another model")]
        OtherModel,
        /// The store has no index yet.
        #[error("none at {} (`borg vectors --rebuild`)", .0.display())]
        NoIndex(PathBuf),
        /// SeekStorm cannot create or open the index in `dir`; `message` is its own text.
        #[error("{message}")]
        Index { dir: Box<Path>, message: String },
        /// A file or directory of the index or the model cannot be read or written.
        #[error("{source}")]
        Io { path: Box<Path>, source: std::io::Error },
        /// The manifest cannot be serialised.
        #[error("{0}")]
        Manifest(#[from] serde_json::Error),
        #[error("not a Unigram tokenizer")]
        NotUnigram,
        /// `tokenizers` cannot parse the tokenizer or encode a text (the offline parity check).
        #[error("{0}")]
        Tokens(#[source] tokenizers::Error),
        /// curl cannot run.
        #[error("curl: {0}")]
        Curl(#[source] std::io::Error),
        /// A model file did not download, or its sha256 is not the pinned one.
        #[error("{name}: download failed or sha256 mismatch (got {got}, want {want})")]
        Download { name: &'static str, got: Box<str>, want: &'static str },
    }

    /// `Io` for `path`.
    fn at(path: &Path) -> impl FnOnce(std::io::Error) -> VectorsError + '_ {
        move |source| VectorsError::Io { path: path.into(), source }
    }

    /// `Index` for SeekStorm's error text about the index in `dir`.
    fn at_index(dir: &Path) -> impl FnOnce(String) -> VectorsError + '_ {
        move |message| VectorsError::Index { dir: dir.into(), message }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lesson(id: &str, text: &str) -> Challenge {
        Challenge { id: id.into(), question: text.into(), situations: vec![text.into()], consequence: text.into(), ..Default::default() }
    }

    fn ids(v: &[&Challenge]) -> Vec<String> {
        v.iter().map(|c| c.id.clone()).collect()
    }

    fn ranked(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    /// A rebuild in flight during an erase (it holds the index's lock, loaded the erased lesson before
    /// and writes its manifest after the erase planned): the erase waits for it, reads the manifest it
    /// wrote, and removes the index. An index naming no erased lesson stays.
    #[test]
    fn an_erase_drops_the_index_a_rebuild_in_flight_writes_with_the_erased_lesson() {
        let store = std::env::temp_dir().join(format!("borg-vectors-erase-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&store);
        std::fs::create_dir_all(&store).unwrap();
        let lessons = store.join("lessons.jsonl");
        let index = index_dir(&lessons);
        let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(index.with_file_name("vectors.lock")).unwrap();
        lock.lock().unwrap();
        assert!(!names_any(&lessons, &|id| id == "Lsec"), "planned: no index names it yet");
        let erase = {
            let lessons = lessons.clone();
            std::thread::spawn(move || drop_index_naming(&lessons, &|id| id == "Lsec").unwrap())
        };
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!erase.is_finished(), "the erase waits for the rebuild");
        std::fs::create_dir_all(&index).unwrap();
        std::fs::write(index.join(model::MANIFEST), r#"{"lessons":{"Lkeep":1,"Lsec":2}}"#).unwrap();
        drop(lock);
        assert!(erase.join().unwrap(), "dropped");
        assert!(!index.exists());
        std::fs::create_dir_all(&index).unwrap();
        std::fs::write(index.join(model::MANIFEST), r#"{"lessons":{"Lkeep":1}}"#).unwrap();
        assert!(!drop_index_naming(&lessons, &|id| id == "Lsec").unwrap());
        assert!(index.join(model::MANIFEST).exists(), "an index without an erased lesson stays");
        let _ = std::fs::remove_dir_all(store);
    }

    #[test]
    fn extend_appends_vector_hits_after_bm25_once_each_up_to_k() {
        let pool = vec![lesson("a", "x"), lesson("b", "x"), lesson("c", "x"), lesson("d", "x")];
        let bm25 = vec![&pool[0], &pool[1]];
        let r = ranked(&["b", "c", "gone", "d", "c"]);
        assert_eq!(ids(&extend(bm25.clone(), &r, &pool, "", 1)), ["a", "b", "c"]);
        assert_eq!(ids(&extend(bm25.clone(), &r, &pool, "", 10)), ["a", "b", "c", "d"]);
        assert_eq!(ids(&extend(bm25.clone(), &r, &pool, "", 0)), ["a", "b"]);
        assert_eq!(ids(&extend(bm25, &[], &pool, "", 10)), ["a", "b"]);
    }

    #[test]
    fn extend_keeps_the_scope_rule_and_drops_done_dormant_and_superseded() {
        let mut scoped = lesson("scoped", "x");
        scoped.scope = vec!["Orion".into()];
        let mut dormant = lesson("dormant", "x");
        dormant.dormant = true;
        let old = lesson("old", "x");
        let mut new = lesson("new", "x");
        new.supersedes = vec!["old".into()];
        // "done" is not in the pool: the Stop step passes only the lessons not done this session.
        let pool = vec![scoped, dormant, old, new, lesson("free", "x")];
        let r = ranked(&["done", "scoped", "dormant", "old", "new", "free"]);
        assert_eq!(ids(&extend(vec![], &r, &pool, "work in the payment service", 10)), ["new", "free"]);
        assert_eq!(ids(&extend(vec![], &r, &pool, "edit OrionConfig.java", 10)), ["scoped", "new", "free"]);
    }

    #[test]
    fn shortlist_without_an_index_is_bm25_alone() {
        let dir = std::env::temp_dir().join(format!("borg-vectors-none-{}", std::process::id()));
        let pool = vec![lesson("a", "deadlock in the pool"), lesson("b", "retry budget")];
        let (list, added) = shortlist(&dir.join("lessons.jsonl"), &pool, "a deadlock", "a deadlock", 20);
        assert_eq!((ids(&list), added), (vec!["a".to_string()], 0));
        assert!(recall(&dir.join("lessons.jsonl"), "a deadlock", 10).is_empty());
    }

    #[test]
    fn query_tail_keeps_what_the_model_reads() {
        let long = "x".repeat(crate::predict::TAIL + 5) + "end";
        let t = query_tail(&long);
        assert_eq!(t.chars().count(), crate::predict::TAIL);
        assert!(t.ends_with("end"));
    }

    /// A tiny Model2Vec model: German and English words for the same thing share a row.
    #[cfg(feature = "vectors")]
    fn fake_model(dir: &Path) {
        let words = [
            ("<unk>", [0.0f32, 0.0, 0.0, 0.0]),
            ("\u{2581}deadlock", [1.0, 0.0, 0.0, 0.0]),
            ("\u{2581}verklemmung", [1.0, 0.0, 0.0, 0.0]),
            ("\u{2581}retry", [0.0, 1.0, 0.0, 0.0]),
            ("\u{2581}wiederholung", [0.0, 1.0, 0.0, 0.0]),
            ("\u{2581}cache", [0.0, 0.0, 1.0, 0.0]),
            ("\u{2581}orion", [0.0, 0.0, 0.0, 1.0]),
            ("\u{2581}", [0.0, 0.0, 0.0, 0.0]),
        ];
        std::fs::create_dir_all(dir).unwrap();
        let vocab: Vec<serde_json::Value> = words.iter().map(|(w, _)| serde_json::json!([w, -1.0])).collect();
        let tok = serde_json::json!({"normalizer": null,
            "pre_tokenizer": {"type": "Metaspace", "replacement": "\u{2581}", "prepend_scheme": "always", "split": false},
            "model": {"type": "Unigram", "unk_id": 0, "byte_fallback": false, "vocab": vocab}});
        std::fs::write(dir.join("tokenizer.json"), tok.to_string()).unwrap();
        std::fs::write(dir.join("config.json"), r#"{"normalize": true}"#).unwrap();
        let bytes: Vec<u8> = words.iter().flat_map(|(_, v)| v.iter().flat_map(|x| x.to_le_bytes())).collect();
        let view = safetensors::tensor::TensorView::new(safetensors::Dtype::F32, vec![words.len(), 4], &bytes).unwrap();
        std::fs::write(dir.join("model.safetensors"), safetensors::serialize([("embeddings", view)], &None).unwrap()).unwrap();
    }

    #[cfg(feature = "vectors")]
    fn write_lessons(path: &Path, lessons: &[(&str, &str)]) {
        let lines: Vec<String> = lessons
            .iter()
            .enumerate()
            .map(|(i, (id, t))| serde_json::json!({"id": id, "origin_ms": i, "question": t, "situations": [t], "consequence": t}).to_string())
            .collect();
        std::fs::write(path, lines.join("\n") + "\n").unwrap();
    }

    /// `borg doctor`'s lines for a given model directory (no environment read).
    #[cfg(feature = "vectors")]
    #[test]
    fn doctor_warns_about_a_missing_model_or_index_with_its_fix() {
        use crate::collective::{Route, Share};
        use crate::harness::Level;
        let levels = |v: &[(Level, String)]| v.iter().map(|(l, _)| *l).collect::<Vec<_>>();
        let root = std::env::temp_dir().join(format!("borg-vectors-doctor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (model, team) = (root.join("model"), root.join("team"));
        let route = |name: &str, home: PathBuf| Route::Collective { name: name.into(), home, share: Share::Local };
        let routes = vec![route("team", team.clone()), route("empty", root.join("empty")), Route::Off];
        let none = doctor::against(&routes, &root.join("no-model"));
        assert_eq!(levels(&none), [Level::Warn]);
        assert!(none[0].1.contains("borg vectors --fetch"), "{none:?}");

        fake_model(&model);
        std::fs::create_dir_all(&team).unwrap();
        let lessons = team.join("lessons.jsonl");
        write_lessons(&lessons, &[("dl", "deadlock")]);
        let missing = doctor::against(&routes, &model);
        assert_eq!(levels(&missing), [Level::Ok, Level::Warn], "only a store with lessons needs an index: {missing:?}");
        assert!(missing[1].1.contains(&format!("borg vectors --rebuild --store {}", lessons.display())), "{missing:?}");
        engine::update(&lessons, &model, false).unwrap();
        assert_eq!(levels(&doctor::against(&routes, &model)), [Level::Ok]);
        std::fs::write(model.join("REVISION"), "another").unwrap();
        let other = doctor::against(&routes, &model);
        assert!(levels(&other) == [Level::Ok, Level::Warn] && other[1].1.contains("another model"), "{other:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Index updates share the process's embedder (`engine::Embedder::shared`): loaded by the first update
    /// that embeds, kept by the next and by queries, loaded again once a model file is renamed over or the
    /// revision changes, and the replaced one freed, not kept for the process's life.
    #[cfg(feature = "vectors")]
    #[test]
    fn updates_share_one_embedder_until_the_model_changes() {
        use std::sync::Arc;
        let root = std::env::temp_dir().join(format!("borg-vectors-shared-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (model, store) = (root.join("model"), root.join("store"));
        fake_model(&model);
        std::fs::create_dir_all(&store).unwrap();
        let lessons = store.join("lessons.jsonl");
        write_lessons(&lessons, &[("dl", "deadlock")]);
        assert!(engine::loaded(&model).is_none());
        assert_eq!(engine::update(&lessons, &model, false).unwrap(), 1);
        let first = engine::loaded(&model).expect("the update loaded the shared embedder");
        write_lessons(&lessons, &[("dl", "deadlock"), ("rt", "retry")]);
        assert_eq!(engine::update(&lessons, &model, false).unwrap(), 1);
        assert!(Arc::ptr_eq(&first, &engine::loaded(&model).unwrap()), "the next update loaded nothing");
        assert!(Arc::ptr_eq(&first, &engine::Embedder::shared(&model).unwrap()), "nor does a query");

        // A fetched model: the new file renamed over the old one (`fetch`).
        let part = model.join("model.safetensors.part");
        std::fs::copy(model.join("model.safetensors"), &part).unwrap();
        std::fs::rename(&part, model.join("model.safetensors")).unwrap();
        assert_eq!(engine::update(&lessons, &model, false).unwrap(), 0);
        assert!(Arc::ptr_eq(&first, &engine::loaded(&model).unwrap()), "nothing to embed: no load");
        write_lessons(&lessons, &[("dl", "deadlock"), ("rt", "retry"), ("ca", "cache")]);
        assert_eq!(engine::update(&lessons, &model, false).unwrap(), 1);
        let second = engine::loaded(&model).unwrap();
        assert!(!Arc::ptr_eq(&first, &second), "the changed model was loaded again");
        assert_eq!(Arc::strong_count(&first), 1, "and replaced: only this test still holds the old one");
        drop(first);

        std::fs::write(model.join("REVISION"), "another").unwrap();
        assert_eq!(engine::update(&lessons, &model, false).unwrap(), 3, "another model's index is rebuilt");
        assert!(!Arc::ptr_eq(&second, &engine::loaded(&model).unwrap()), "with the model loaded again");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// One test for everything that reads the environment (BORG_VECTOR_MODEL, BORG_VECTORS), so no two
    /// tests race on it.
    #[cfg(feature = "vectors")]
    #[test]
    fn index_recalls_across_languages_updates_incrementally_and_fails_open() {
        let root = std::env::temp_dir().join(format!("borg-vectors-e2e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (model, store) = (root.join("model"), root.join("store"));
        fake_model(&model);
        std::fs::create_dir_all(&store).unwrap();
        let lessons = store.join("lessons.jsonl");
        write_lessons(&lessons, &[("dl", "deadlock"), ("rt", "retry"), ("ca", "cache")]);
        // SAFETY: set_var/remove_var are unsafe because another thread may read the environment at the
        // same time. libtest runs tests on threads, but every std reader (`std::env::var*`, which is how
        // `model_dir` and `enabled` read these) takes std's environment lock, as do these writes, so no
        // std read sees a torn environment; only this test writes these two variables. What stays
        // unexcluded: a `getenv` from outside std (a C library, e.g. curl or the resolver) on another test
        // thread at that moment. No test in this crate calls one while this runs, which is a convention,
        // not a guarantee. The same holds for every env write below.
        unsafe {
            std::env::set_var("BORG_VECTOR_MODEL", &model);
            std::env::remove_var("BORG_VECTORS");
        }
        assert_eq!(doctor::hint(), None, "the model is there");
        assert_eq!(refresh(&lessons), 3, "no index yet: the first refresh builds it");
        assert_eq!(refresh(&lessons), 0, "nothing new, nothing embedded");
        // German work, English lessons: BM25 finds nothing, the vectors find the deadlock lesson.
        let pool = conscience::load(&lessons, None);
        assert!(conscience::select_scoped(&pool, "verklemmung", "verklemmung", 20).is_empty());
        assert_eq!(recall(&lessons, "verklemmung", 1), ["dl"]);
        let (list, added) = shortlist(&lessons, &pool, "verklemmung wiederholung", "", 20);
        assert_eq!(added, 3);
        let top2: HashSet<String> = ids(&list[..2]).into_iter().collect();
        assert_eq!(top2, HashSet::from(["dl".to_string(), "rt".to_string()]));
        // A new lesson is added; a changed one rebuilds; both are found.
        write_lessons(&lessons, &[("dl", "deadlock"), ("rt", "retry"), ("ca", "cache"), ("mv", "orion")]);
        assert_eq!(refresh(&lessons), 1);
        assert_eq!(recall(&lessons, "orion", 1), ["mv"]);
        write_lessons(&lessons, &[("dl", "cache"), ("rt", "retry"), ("ca", "deadlock"), ("mv", "orion")]);
        assert_eq!(refresh(&lessons), 4, "a changed lesson rebuilds the index");
        assert_eq!(recall(&lessons, "verklemmung", 1), ["ca"]);
        // BORG_VECTORS=off: BM25 only.
        // SAFETY: as at the first write above (std readers serialized; non-std getenv not excluded).
        unsafe { std::env::set_var("BORG_VECTORS", "off") };
        assert!(recall(&lessons, "verklemmung", 5).is_empty());
        let (list, added) = shortlist(&lessons, &pool, "verklemmung", "", 20);
        assert_eq!((list.len(), added), (0, 0));
        let off = doctor::checks(&[]);
        assert!(off.len() == 1 && off[0].0 == crate::harness::Level::Ok && off[0].1.contains("off"), "{off:?}");
        // SAFETY: as at the first write above (std readers serialized; non-std getenv not excluded).
        unsafe { std::env::set_var("BORG_VECTOR_MODEL", root.join("no-model")) };
        assert_eq!(doctor::hint(), None, "off by choice: no hint");
        // SAFETY: as at the first write above (std readers serialized; non-std getenv not excluded).
        unsafe {
            std::env::set_var("BORG_VECTOR_MODEL", &model);
            std::env::remove_var("BORG_VECTORS");
        }
        // Fail open: another model's index, a missing model, a missing index.
        std::fs::write(model.join("REVISION"), "another").unwrap();
        assert!(recall(&lessons, "verklemmung", 5).is_empty(), "vectors of another model are not compared");
        std::fs::remove_file(model.join("REVISION")).unwrap();
        assert_eq!(recall(&lessons, "verklemmung", 1), ["ca"]);
        // SAFETY: as at the first write above (std readers serialized; non-std getenv not excluded).
        unsafe { std::env::set_var("BORG_VECTOR_MODEL", root.join("no-model")) };
        assert!(recall(&lessons, "verklemmung", 5).is_empty());
        assert_eq!(refresh(&lessons), 0);
        assert!(doctor::hint().is_some_and(|h| h.contains("borg vectors --fetch")));
        assert_eq!(doctor::checks(&[])[0].0, crate::harness::Level::Warn);
        // SAFETY: as at the first write above (std readers serialized; non-std getenv not excluded).
        unsafe { std::env::set_var("BORG_VECTOR_MODEL", &model) };
        std::fs::remove_dir_all(index_dir(&lessons)).unwrap();
        assert!(recall(&lessons, "verklemmung", 5).is_empty());
        // As after a mesh sync (borg-mesh sync.rs `reindex`): from a blocking thread of a running runtime.
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let path = lessons.clone();
        let n = rt.block_on(async { tokio::task::spawn_blocking(move || refresh(&path)).await.unwrap() });
        assert_eq!(n, 4, "a lost index is rebuilt by the next refresh");
        assert_eq!(recall(&lessons, "verklemmung", 1), ["ca"]);
        // SAFETY: as at the first write above (std readers serialized; non-std getenv not excluded).
        unsafe { std::env::remove_var("BORG_VECTOR_MODEL") };
        let _ = std::fs::remove_dir_all(&root);
    }
}
