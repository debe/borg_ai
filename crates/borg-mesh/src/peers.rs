//! Where members can be reached: `<store>/mesh/peers.json`, `{"<key>": "<hints>"}`.
//!
//! Hints (addr.rs) are comma-separated direct addresses (`ip:port`, the only form older versions
//! wrote) and relay URLs; an empty string is a member known by key alone, found by address lookup.
//! Local to this node and never synced (addresses say where a colleague's laptop is). Filled by
//! `borg mesh peer <key>[@<hints>]`, by `join`, and by what a member announces when it dials in. A
//! `serve` dials every listed key the membership still lists; the rest are ignored, not deleted, so
//! a re-invited member is reachable again.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::addr::{self, Target};
use crate::identity::{self, IdentityError};

pub fn path(home: &Path) -> PathBuf {
    identity::dir(home).join("peers.json")
}

pub fn load(home: &Path) -> BTreeMap<String, String> {
    std::fs::read_to_string(path(home)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// The known members as dial targets (an entry whose hints no longer parse is dialled by key).
pub fn targets(home: &Path) -> Vec<Target> {
    load(home).into_iter().map(|(key, h)| Target { key, hints: addr::hints(&h).unwrap_or_default() }).collect()
}

/// Records `key` at `hints`; false (nothing written) for a hint nobody could dial. No hints keeps
/// what is known and adds the key if it is new.
///
/// # Errors
/// `key` is no key, or peers.json cannot be written.
pub fn remember(home: &Path, key: &str, hints: &str) -> Result<bool, PeersError> {
    identity::check_key(key)?;
    let Ok(parsed) = addr::hints(hints) else { return Ok(false) };
    let value = addr::join_hints(&parsed);
    let mut all = load(home);
    if all.get(key).is_some_and(|v| *v == value || value.is_empty()) {
        return Ok(true);
    }
    all.insert(key.into(), value);
    let dir = identity::dir(home);
    std::fs::create_dir_all(&dir).map_err(|source| PeersError::Dir { path: dir, source })?;
    let (p, tmp) = (path(home), path(home).with_extension("json.tmp"));
    std::fs::write(&tmp, serde_json::to_string_pretty(&all)?).map_err(|source| PeersError::File { path: tmp.clone(), source })?;
    std::fs::rename(&tmp, &p).map_err(|source| PeersError::File { path: p, source })?;
    Ok(true)
}

/// Why a member could not be recorded in peers.json (`remember`).
#[derive(Debug, thiserror::Error)]
pub enum PeersError {
    #[error(transparent)]
    Key(#[from] IdentityError),
    /// The store's mesh directory `path` cannot be created. The Display is the OS's text alone.
    #[error("{source}")]
    Dir {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{}: {source}", path.display())]
    File {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("peers do not serialise: {0}")]
    Json(#[from] serde_json::Error),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bad key is refused before anything is written; a hint nobody could dial writes nothing.
    #[test]
    fn remember_refuses_a_bad_key_and_skips_bad_hints() {
        let home = std::env::temp_dir().join(format!("borg-mesh-peers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let e = remember(&home, "zz", "").unwrap_err();
        assert!(matches!(e, PeersError::Key(_)), "{e:?}");
        assert!(!path(&home).exists());
        let key = crate::to_hex(&[7u8; 32]);
        let key = if identity::check_key(&key).is_ok() { key } else { crate::identity::Identity::load_or_create(&home).unwrap().public() };
        assert!(!remember(&home, &key, "0.0.0.0:0").unwrap(), "undialable: not recorded");
        assert!(remember(&home, &key, "10.0.0.5:7878").unwrap());
        assert_eq!(load(&home).get(&key).map(String::as_str), Some("10.0.0.5:7878"));
        let _ = std::fs::remove_dir_all(&home);
    }
}
