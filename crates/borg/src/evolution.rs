//! Per-user automation, independent of collective routing. Without a policy every feature is on. A policy that cannot be understood never grants permission to automate anything.

use std::fmt;
use std::fs::{File, TryLockError};
use std::io::{self, Read};
use std::num::{NonZeroU32, NonZeroU64};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use sha2::{Digest as _, Sha256};

/// Automated units, not permissions to use the manual CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Features {
    pub messaging: bool,
    pub learning: bool,
    pub scheduling: bool,
}

impl Default for Features {
    fn default() -> Self {
        Self { messaging: true, learning: true, scheduling: true }
    }
}

impl Features {
    pub const NONE: Self = Self { messaging: false, learning: false, scheduling: false };

    #[must_use]
    pub const fn uses_store(self) -> bool {
        self.messaging || self.learning
    }

    fn add(&mut self, name: &str) -> Result<(), &'static str> {
        let flag = match name {
            "messaging" => &mut self.messaging,
            "learning" => &mut self.learning,
            "scheduling" => &mut self.scheduling,
            _ => return Err("unknown feature"),
        };
        if std::mem::replace(flag, true) {
            return Err("duplicate feature");
        }
        Ok(())
    }

    fn names(self) -> impl Iterator<Item = &'static str> {
        [self.messaging.then_some("messaging"), self.learning.then_some("learning"), self.scheduling.then_some("scheduling")].into_iter().flatten()
    }
}

impl FromStr for Features {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut features = Self::NONE;
        if text != "none" {
            for name in text.split(',') {
                features.add(name)?;
            }
        }
        Ok(features)
    }
}

impl fmt::Display for Features {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut names = self.names();
        f.write_str(names.next().unwrap_or("none"))?;
        for name in names {
            write!(f, ",{name}")?;
        }
        Ok(())
    }
}

impl Serialize for Features {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.names())
    }
}

impl<'de> Deserialize<'de> for Features {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Names;
        impl<'de> de::Visitor<'de> for Names {
            type Value = Features;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a list of feature names")
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Features, A::Error> {
                let mut features = Features::NONE;
                while let Some(name) = seq.next_element::<String>()? {
                    features.add(&name).map_err(de::Error::custom)?;
                }
                Ok(features)
            }
        }
        d.deserialize_seq(Names)
    }
}

// A missing cap is automatic. A present cap must be a positive integer, even if the input is null.
fn cap<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

/// User-selected automation and resource ceilings. No host data is stored here.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub features: Features,
    #[serde(default, deserialize_with = "cap", skip_serializing_if = "Option::is_none")]
    pub max_cpu: Option<NonZeroU32>,
    #[serde(default, deserialize_with = "cap", skip_serializing_if = "Option::is_none")]
    pub max_memory_mib: Option<NonZeroU64>,
}

#[derive(Debug, thiserror::Error)]
pub enum EvolutionError {
    #[error("HOME is not set; evolution management is unavailable")]
    NoHome,
    #[error("{}: {source}", path.display())]
    Read { path: PathBuf, source: std::io::Error },
    #[error("{}: invalid evolution policy: {source}", path.display())]
    Invalid { path: PathBuf, source: serde_json::Error },
    #[error("{} changed since the plan; run again to replan", .0.display())]
    Conflict(PathBuf),
}

pub(crate) fn path() -> Result<PathBuf, EvolutionError> {
    let home = std::env::var_os("HOME").filter(|v| !v.is_empty()).ok_or(EvolutionError::NoHome)?;
    Ok(path_in(Path::new(&home)))
}

/// The selection of the user whose home is `home`.
pub(crate) fn path_in(home: &Path) -> PathBuf {
    home.join(".config/borg/evolution.json")
}

/// Policy publication and effect dispatch contend for the same stable sibling, not the
/// replaced policy inode. A scheduler never waits for the queue while holding this guard.
pub(crate) struct Guard {
    _file: Flock,
}

/// A held file lock, released by an explicit unlock. Closing alone would leave it held by any child
/// another thread has forked and not yet exec'd: the child inherits the same open file.
#[derive(Debug)]
pub(crate) struct Flock(pub File);

impl Drop for Flock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl Guard {
    fn open(policy: &Path) -> io::Result<File> {
        if let Some(parent) = policy.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(policy.with_extension("lock"))?;
        if !file.metadata()?.is_file() {
            return Err(io::Error::other("invalid evolution lock file"));
        }
        Ok(file)
    }

    #[cfg(test)]
    pub(crate) fn inherited(&self) -> io::Result<File> {
        self._file.0.try_clone()
    }

    pub(crate) fn acquire(policy: &Path) -> Result<Self, EvolutionError> {
        let failure = |source| EvolutionError::Read { path: policy.with_extension("lock"), source };
        let file = Self::open(policy).map_err(failure)?;
        file.lock().map_err(failure)?;
        Ok(Self { _file: Flock(file) })
    }

    pub(crate) fn try_acquire(policy: &Path) -> io::Result<Option<Self>> {
        let file = Self::open(policy)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { _file: Flock(file) })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }
}

pub(crate) fn parse(path: &Path, text: Option<&str>) -> Result<Policy, EvolutionError> {
    match text {
        Some(s) if !s.trim_start().starts_with('{') => Err(EvolutionError::Invalid { path: path.into(), source: de::Error::custom("expected an object") }),
        Some(s) => serde_json::from_str(s).map_err(|source| EvolutionError::Invalid { path: path.into(), source }),
        None => Ok(Policy::default()),
    }
}

pub(crate) fn source(path: &Path) -> Result<Option<String>, EvolutionError> {
    let read = || -> io::Result<Option<String>> {
        let mut file = match crate::live::open_quietly(File::options().read(true), libc::O_NONBLOCK, path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound && !broken_link(path) => return Ok(None),
            Err(e) => return Err(e),
        };
        if !file.metadata()?.is_file() {
            return Err(io::Error::other("evolution policy must be a regular file"));
        }
        let mut text = String::new();
        file.read_to_string(&mut text)?;
        Ok(Some(text))
    };
    read().map_err(|source| EvolutionError::Read { path: path.into(), source })
}

fn broken_link(path: &Path) -> bool {
    path.ancestors()
        .find_map(|p| match p.symlink_metadata() {
            Ok(m) => Some(m.is_symlink() && !p.exists()),
            Err(e) => (e.kind() != io::ErrorKind::NotFound).then_some(true),
        })
        .unwrap_or(false)
}

fn snapshot() -> Result<(Policy, Option<String>), EvolutionError> {
    let path = path()?;
    let raw = source(&path)?;
    Ok((parse(&path, raw.as_deref())?, raw))
}

/// [`load`] of the selection at `path`.
pub(crate) fn load_from(path: &Path) -> Result<Policy, EvolutionError> {
    parse(path, source(path)?.as_deref())
}

/// The local policy after any HOME isolation.
///
/// # Errors
/// No home, or an unreadable or malformed selection. Never install or schedule on that evidence.
pub fn load() -> Result<Policy, EvolutionError> {
    snapshot().map(|(policy, _)| policy)
}

/// A hook without HOME is unmanaged (the defaults); an invalid policy disables automation only.
#[must_use]
pub fn automatic() -> Features {
    match load() {
        Ok(policy) => policy.features,
        Err(EvolutionError::NoHome) => Features::default(),
        Err(_) => Features::NONE,
    }
}

/// A waiter authorizes and stamps the *same bytes*. Invalid policy cannot produce a wake.
#[must_use]
pub(crate) fn stamped() -> (Features, String) {
    match snapshot() {
        Ok((policy, Some(raw))) => {
            use std::fmt::Write as _;
            let mut stamp = String::with_capacity(64);
            for byte in Sha256::digest(raw.as_bytes()) {
                let _ = write!(stamp, "{byte:02x}");
            }
            (policy.features, stamp)
        }
        Ok((_, None)) | Err(EvolutionError::NoHome) => (Features::default(), "missing".into()),
        Err(_) => (Features::NONE, String::new()),
    }
}

/// Explicit invocations, including `learn --session`, do not inherit hook policy by their argv.
#[must_use]
pub fn learning_allowed() -> bool {
    std::env::var_os("BORG_AUTOMATIC_LEARN").as_deref() != Some(std::ffi::OsStr::new("1")) || automatic().learning
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_absence_selects_the_defaults() {
        let path = Path::new("policy");
        let all = Features { messaging: true, learning: true, scheduling: true };
        assert_eq!(parse(path, None).unwrap(), Policy { features: all, max_cpu: None, max_memory_mib: None });
        let chosen = Features { scheduling: false, ..all };
        assert_eq!(parse(path, Some(r#"{"features":["messaging","learning"]}"#)).unwrap().features, chosen, "a saved selection stays");
        assert_eq!(parse(path, Some(r#"{"features":[]}"#)).unwrap().features, Features::NONE);
        for text in [
            "{}",
            "null",
            "[[]]",
            r#"{"features":["none"]}"#,
            r#"{"features":["messaging","messaging"]}"#,
            r#"{"features":[],"features":[]}"#,
            r#"{"features":[],"other":true}"#,
            r#"{"features":[],"max_cpu":0}"#,
            r#"{"features":[],"max_cpu":4294967296}"#,
            r#"{"features":[],"max_memory_mib":18446744073709551616}"#,
            r#"{"features":[],"max_memory_mib":null}"#,
        ] {
            assert!(parse(path, Some(text)).is_err(), "{text}");
        }
    }
}
