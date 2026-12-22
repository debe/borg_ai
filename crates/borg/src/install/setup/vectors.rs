//! Setup's optional vector model and index stage.

use std::path::{Path, PathBuf};

use crate::collective::{self, Route};
use crate::evolution::EvolutionError;
use crate::install::{self, selection::Review};
use crate::learn;
use crate::vectors::model::{built_with, enabled, model_dir, model_present};

use super::prompt::Prompt;

/// The vector model, then an index for every store with lessons but none current. On by default:
/// skipped only by `--no-vectors`, `BORG_VECTORS=off` or a lean build (doctor names those).
pub(super) fn apply(no_vectors: bool, ask: &mut Prompt, warns: &mut Vec<String>, review: &Review) -> Result<(), EvolutionError> {
    if no_vectors {
        println!("vectors: skipped (--no-vectors); `borg vectors --fetch` turns vector recall on later");
        return Ok(());
    }
    if !enabled() {
        return Ok(());
    }
    let model = model_dir();
    if !model_present(&model) && !fetch(ask, review)? {
        // `borg doctor` names the missing model below; only the proxy hint is setup's.
        println!("vectors: the model was not fetched; behind a proxy: BORG_VECTOR_URL=<mirror> borg vectors --fetch");
        return Ok(());
    }
    drop(review.batch()?);
    for lessons in unindexed(&model) {
        drop(review.batch()?);
        let p = lessons.display().to_string();
        if crate::vectors::main(&["--rebuild", "--store", &p]) != 0 {
            warns.push(format!("vectors: no index for {p}: `borg vectors --rebuild --store {p}`"));
        }
    }
    Ok(())
}

/// What the vector step will do, for the plan shown before the confirmation; None for nothing.
#[must_use]
pub(super) fn plan(no_vectors: bool) -> Option<String> {
    let model = model_dir();
    if no_vectors || !enabled() {
        None
    } else if !model_present(&model) {
        Some(format!("download the vector model (~490 MB, once, into {}) and index the stores' lessons", model.display()))
    } else {
        (!unindexed(&model).is_empty()).then(|| "index the stores' lessons for vector recall".into())
    }
}

/// Fetches the model; after a failure, asks once for a mirror (`BORG_VECTOR_URL`) and retries with it.
fn fetch(ask: &mut Prompt, review: &Review) -> Result<bool, EvolutionError> {
    if crate::vectors::main(&["--fetch"]) == 0 {
        return Ok(true);
    }
    let mirror = ask.line("The model download failed. A mirror URL (BORG_VECTOR_URL, e.g. behind a proxy), or - to skip", "-");
    if mirror == "-" {
        return Ok(false);
    }
    drop(review.batch()?);
    Ok(crate::vectors::fetch(Some(&mirror)) == 0)
}

/// The lessons files of the configured stores whose index is missing or another model's.
fn unindexed(model: &Path) -> Vec<PathBuf> {
    let cfg = collective::load().ok().flatten();
    install::collectives(cfg.as_ref(), &learn::home())
        .into_iter()
        .filter_map(|r| match r {
            Route::Collective { home, .. } => Some(home.join("lessons.jsonl")),
            Route::Off => None,
        })
        .filter(|l| l.is_file() && built_with(l, model) != Some(true))
        .collect()
}
