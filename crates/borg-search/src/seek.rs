//! Arms C, D and E: SeekStorm embedded in the process (lexical BM25F, vector with Model2Vec, hybrid RRF).

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use seekstorm::commit::Commit;
use seekstorm::index::{
    AccessType, Close, Clustering, Document, DocumentCompression, FieldType, FrequentwordType, IndexArc, IndexDocuments, IndexMetaObject, LexicalSimilarity,
    NgramSet, SchemaField, StemmerType, StopwordType, TokenizerType, create_index, open_index,
};
use seekstorm::search::{QueryRewriting, QueryType, ResultType, Search, SearchMode};
use seekstorm::vector::{Embedding, Inference, Quantization};
use seekstorm::vector_similarity::AnnMode;
// SeekStorm's segment number bits: borg vectors.rs's, so the eval measures the product's index layout.
use borg::vectors::SEGMENT_BITS;
use serde_json::Value;

use crate::Lesson;

pub const FIELDS: [&str; 4] = ["question", "situations", "consequence", "scope"];
const IDS: &str = "borg-ids.json";
/// Model2Vec's chunk size for embedding a field. Experiment parameter: the value of SeekStorm's README
/// example.
const CHUNK: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mode {
    Lexical,
    Vector,
    Hybrid,
}

impl FromStr for Mode {
    type Err = SeekError;

    /// `lex`, `vec` or `hyb`.
    fn from_str(s: &str) -> Result<Mode, SeekError> {
        match s {
            "lex" => Ok(Mode::Lexical),
            "vec" => Ok(Mode::Vector),
            "hyb" => Ok(Mode::Hybrid),
            _ => Err(SeekError::Mode { given: s.to_string() }),
        }
    }
}

impl Mode {
    fn search_mode(self) -> SearchMode {
        match self {
            Mode::Lexical => SearchMode::Lexical,
            Mode::Vector => SearchMode::Vector { similarity_threshold: None, ann_mode: AnnMode::All },
            Mode::Hybrid => SearchMode::Hybrid { similarity_threshold: None, ann_mode: AnnMode::All },
        }
    }
}

/// The model directory under `HS_MODELS` (default ~/.local/share/borg/eval/hybrid-search/models).
///
/// # Errors
///
/// Neither `HS_MODELS` nor `HOME` is set.
pub fn model_dir(name: &str) -> Result<PathBuf, SeekError> {
    let base = match std::env::var_os("HS_MODELS") {
        Some(dir) => PathBuf::from(dir),
        None => {
            PathBuf::from(std::env::var_os("HOME").ok_or(SeekError::NoHome)?).join(".local/share/borg").join(["ev", "al"].concat()).join("hybrid-search/models")
        }
    };
    Ok(base.join(name))
}

/// Build a persisted index of the lessons at `dir` (replacing it). `model` = a Model2Vec directory for
/// vector fields, None for a lexical-only index. One shard: the corpora are small, and every shard is a
/// thread and files to open at query time. Lesson ids go to a sidecar in index order.
///
/// # Errors
///
/// `dir` or the id sidecar cannot be written, or SeekStorm cannot create the index.
pub async fn build(lessons: &[Lesson], dir: &Path, model: Option<&Path>) -> Result<(), SeekError> {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).map_err(at(dir))?;
    let vector = model.is_some();
    let mut schema = vec![SchemaField::new("id".into(), true, false, false, FieldType::Text, false, false, 1.0, false, false)];
    for f in FIELDS {
        schema.push(SchemaField::new(f.into(), false, true, vector, FieldType::Text, false, false, 1.0, false, false));
    }
    let meta = IndexMetaObject {
        id: 0,
        name: "borg-lessons".into(),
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
        inference: match model {
            Some(p) => Inference::Model2VecCustom { path: p.to_string_lossy().into(), chunk_size: CHUNK, quantization: Quantization::None },
            None => Inference::None,
        },
    };
    let index = create_index(dir, meta, &schema, &Vec::new(), SEGMENT_BITS, true, Some(1)).await.map_err(index_at(dir))?;
    let docs: Vec<Document> = lessons
        .iter()
        .map(|l| {
            Document::from([
                ("id".to_string(), Value::String(l.id.clone())),
                ("question".to_string(), Value::String(l.question.clone())),
                ("situations".to_string(), Value::String(l.situations.join("\n"))),
                ("consequence".to_string(), Value::String(l.consequence.clone())),
                ("scope".to_string(), Value::String(l.scope.join(" "))),
            ])
        })
        .collect();
    index.index_documents(docs).await;
    index.commit().await;
    index.close().await;
    let ids: Vec<&str> = lessons.iter().map(|l| l.id.as_str()).collect();
    let sidecar = dir.join(IDS);
    let json = serde_json::to_string(&ids).map_err(ids_at(&sidecar))?;
    std::fs::write(&sidecar, json).map_err(at(&sidecar))
}

/// Open the index at `dir` with its lesson ids in index order.
///
/// # Errors
///
/// The id sidecar cannot be read or parsed, or SeekStorm cannot open the index.
pub async fn open(dir: &Path) -> Result<(IndexArc, Vec<String>), SeekError> {
    let sidecar = dir.join(IDS);
    let text = std::fs::read_to_string(&sidecar).map_err(at(&sidecar))?;
    let ids: Vec<String> = serde_json::from_str(&text).map_err(ids_at(&sidecar))?;
    Ok((open_index(dir).await.map_err(index_at(dir))?, ids))
}

/// The lexical query text: words only (SeekStorm reads `+ - "` as operators), order and repeats kept, so
/// the built-in embedding sees the same words in the same order.
pub fn query_text(text: &str) -> String {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Top `k` (doc id, score). `vector` = a query embedding computed outside SeekStorm (the full-length
/// variant); None lets SeekStorm embed the query text itself (Model2Vec `encode`: first 512 tokens).
pub async fn search(index: &IndexArc, query: &str, mode: Mode, vector: Option<Vec<f32>>, k: usize) -> Vec<(usize, f32)> {
    let r = index
        .search(
            query_text(query),
            vector.map(Embedding::F32),
            QueryType::Union,
            mode.search_mode(),
            false,
            0,
            k,
            ResultType::Topk,
            false,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            QueryRewriting::SearchOnly,
        )
        .await;
    r.results.iter().map(|x| (x.doc_id, x.score)).collect()
}

/// The stored lesson id of a document (to check the sidecar's order).
pub async fn stored_id(index: &IndexArc, doc_id: usize) -> Option<String> {
    let fields: HashSet<String> = ["id".to_string()].into();
    let doc = index.read().await.get_document(doc_id, false, &None, &fields, &[]).await.ok()?;
    doc.get("id").and_then(Value::as_str).map(str::to_string)
}

/// Full-length query embedding with the same model files (no 512-token cut), for the descriptive `f` arms.
pub struct Embedder(model2vec_rs::model::StaticModel);

impl Embedder {
    /// Load the Model2Vec model in `dir`.
    ///
    /// # Errors
    ///
    /// The model files are missing or unreadable.
    pub fn load(dir: &Path) -> Result<Embedder, SeekError> {
        model2vec_rs::model::StaticModel::from_pretrained(dir, None, None, None)
            .map(Embedder)
            .map_err(|e| SeekError::Model { dir: dir.to_path_buf(), source: e.into() })
    }

    /// The query's vector; empty (it scores nothing) should the model return no row for it.
    pub fn embed(&self, text: &str) -> Vec<f32> {
        self.0.encode_with_args(&[query_text(text)], None, 1024).into_iter().next().unwrap_or_default()
    }
}

/// Why an index or a model could not be built, opened or loaded.
#[derive(Debug, thiserror::Error)]
pub enum SeekError {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// The id sidecar does not hold (or cannot take) a JSON list of ids.
    #[error("{}: {source}", path.display())]
    Ids {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    /// SeekStorm's own report: it returns its errors as text.
    #[error("{}: {message}", dir.display())]
    Index { dir: PathBuf, message: String },
    #[error("model {}: {source}", dir.display())]
    Model {
        dir: PathBuf,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    #[error("mode: lex | vec | hyb, not {given:?}")]
    Mode { given: String },
    #[error("HOME is not set (nor HS_MODELS)")]
    NoHome,
}

fn at(path: &Path) -> impl FnOnce(io::Error) -> SeekError + '_ {
    move |source| SeekError::Io { path: path.to_path_buf(), source }
}

fn ids_at(path: &Path) -> impl FnOnce(serde_json::Error) -> SeekError + '_ {
    move |source| SeekError::Ids { path: path.to_path_buf(), source }
}

fn index_at(dir: &Path) -> impl FnOnce(String) -> SeekError + '_ {
    move |message| SeekError::Index { dir: dir.to_path_buf(), message }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_mode_is_an_error_not_a_panic() {
        assert_eq!("hyb".parse::<Mode>().ok(), Some(Mode::Hybrid));
        let e = "fast".parse::<Mode>().err().map(|e| e.to_string());
        assert_eq!(e.as_deref(), Some("mode: lex | vec | hyb, not \"fast\""));
    }

    #[test]
    fn missing_sidecar_names_its_path() {
        let dir = std::env::temp_dir().join(format!("hs-seek-open-{}", std::process::id()));
        let e = tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(open(&dir)).err().unwrap();
        assert!(matches!(&e, SeekError::Io { path, .. } if path.ends_with(IDS)), "{e}");
    }

    #[test]
    fn missing_model_is_an_error_not_a_panic() {
        // An existing empty folder: model2vec reads it locally instead of asking the hub.
        let dir = std::env::temp_dir().join(format!("hs-seek-model-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let loaded = Embedder::load(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(matches!(loaded, Err(SeekError::Model { .. })));
    }
}
