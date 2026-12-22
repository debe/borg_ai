//! The bundled `borg` skill, filtered by automation policy. Explicit install backs up and replaces
//! changed files, including symlinked files (never writing through them). Policy refresh and removal
//! touch only exact bundled variants or known older copies. Linked directories belong to the engineer
//! and are left alone, including a linked `references/` inside a regular skill directory.

mod assets;
#[cfg(test)]
mod tests;
use std::cell::Cell;
use std::path::{Path, PathBuf};

use super::InstallError;
use super::change::{Action, Change, Note, read};
use crate::evolution::Features;
use crate::harness::{Harness, Level};

use assets::{Asset, enabled, matches_render, owned, render};
pub use assets::{FILES, rendered};

/// Where `h` loads the `borg` skill from (`Harness::skill_dir` of its config, by default `skills/borg`
/// in its config directory); `home` and `var` as for `Harness::target`. None for the hidden harness,
/// which loads none.
pub fn dir(h: &dyn Harness, home: &Path, var: &dyn Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    let dir = h.skill_dir(&h.target(home, var))?;
    (!h.hidden()).then_some(dir)
}

/// Where a harness loads the skill, and the user-selected root of that path.
#[derive(Debug)]
pub struct Location {
    pub(super) path: PathBuf,
    root: PathBuf,
}

/// The selected root (HOME or an explicit config directory) may be an alias. Keep the configured
/// spelling for plans and diagnostics, and check links only below that boundary.
#[must_use]
pub fn location(h: &dyn Harness, home: &Path, var: &dyn Fn(&str) -> Option<PathBuf>) -> Option<Location> {
    let selected = Cell::new(None);
    let path = dir(h, home, &|key| {
        let root = var(key)?;
        selected.set(Some(root.clone()));
        Some(root)
    })?;
    Some(Location { path, root: selected.into_inner().unwrap_or_else(|| home.to_path_buf()) })
}

/// How the skill stands in one harness.
#[derive(Debug)]
pub enum State {
    /// None of its files is there.
    Absent,
    /// Every file is this borg's.
    Current,
    /// Some file is missing or differs (an older borg's skill, or edited).
    Stale,
    /// The directory is a symlink: the engineer's, left alone.
    Linked,
    /// A file could not be read.
    Unreadable(InstallError),
}

fn linked(dir: &Path) -> bool {
    std::fs::symlink_metadata(dir).is_ok_and(|m| m.file_type().is_symlink())
}

/// Find a linked directory below the selected root, before inspecting any path below the link.
fn linked_ancestor<'a>(dir: &'a Path, root: &Path) -> Option<&'a Path> {
    if dir == root {
        return None;
    }
    dir.parent().and_then(|p| linked_ancestor(p, root)).or_else(|| linked(dir).then_some(dir))
}

impl Location {
    fn linked_ancestor(&self) -> Option<&Path> {
        linked_ancestor(&self.path, &self.root)
    }
}

fn link_note(about: &Path, link: &Path) -> Note {
    Note::on(about, format!("{}: left alone, a symlink (yours); the borg skill is not managed there", link.display()))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Install,
    Refresh,
    Uninstall,
}

/// What `action` would change in `dir` (None: the harness loads no skills) and what it leaves alone.
///
/// # Errors
/// An active skill file exists but cannot be read.
pub fn plan(action: Action, dir: Option<&Location>, features: Features) -> Result<(Vec<Change>, Vec<Note>), InstallError> {
    let Some(dir) = dir else { return Ok((Vec::new(), Vec::new())) };
    let mode = match action {
        Action::Install => Mode::Install,
        Action::Uninstall => Mode::Uninstall,
    };
    plan_in(dir, features, mode)
}

/// Refresh an already-managed or wired directory, leaving all foreign and linked files alone.
pub(super) fn refresh(dir: &Location, features: Features) -> Result<(Vec<Change>, Vec<Note>), InstallError> {
    plan_in(dir, features, Mode::Refresh)
}

fn in_dir(dir: &Path, refs_linked: bool) -> impl Iterator<Item = (Asset, PathBuf)> + '_ {
    assets::entries().filter(move |(rel, _)| !refs_linked || !rel.starts_with("references/")).map(|asset| (asset, dir.join(asset.0)))
}

fn plan_in(dir: &Location, features: Features, mode: Mode) -> Result<(Vec<Change>, Vec<Note>), InstallError> {
    if let Some(link) = dir.linked_ancestor() {
        return Ok((Vec::new(), vec![link_note(&dir.path, link)]));
    }
    let dir = &dir.path;
    let (mut changes, mut notes) = (Vec::new(), Vec::new());
    let refs = dir.join("references");
    let refs_linked = linked(&refs);
    if refs_linked {
        notes.push(link_note(&refs, &refs));
    }
    for (asset, path) in in_dir(dir, refs_linked) {
        changes.extend(file_change(asset, path, mode, features, &mut notes)?);
    }
    Ok((changes, notes))
}

fn current(path: &Path, bundled: bool) -> Result<Option<String>, InstallError> {
    match read(path) {
        Err(source) if bundled => Err(InstallError::Read { path: path.to_path_buf(), source }),
        Err(_) => Ok(None), // Never alter an unreadable discontinued file.
        Ok(text) => Ok(text),
    }
}

fn file_change(asset: Asset, path: PathBuf, mode: Mode, features: Features, notes: &mut Vec<Note>) -> Result<Option<Change>, InstallError> {
    let want = asset.1.filter(|_| mode != Mode::Uninstall && enabled(asset.0, features));
    let is_link = linked(&path);
    let replace_foreign = mode == Mode::Install;
    if is_link && !(replace_foreign && want.is_some()) {
        notes.push(link_note(&path, &path));
        return Ok(None);
    }
    let before = current(&path, asset.1.is_some())?;
    let old = before.as_deref();
    if !is_link && already_current(want, old, features) {
        return Ok(None);
    }
    if !permitted(asset, want, old, replace_foreign) {
        notes.push(Note::on(&path, format!("{}: left alone, its content is not a known borg skill (yours, or an older borg's)", path.display())));
        return Ok(None);
    }
    let after = want.map(|text| render(text, features).into_owned());
    Ok(Some(Change { path, before, backup: after.is_some(), after, through_links: false }))
}

fn already_current(want: Option<&str>, old: Option<&str>, features: Features) -> bool {
    match (want, old) {
        (Some(text), Some(old)) => matches_render(text, old, features),
        (None, None) => true,
        _ => false,
    }
}

fn permitted(asset: Asset, want: Option<&str>, old: Option<&str>, replace_foreign: bool) -> bool {
    (replace_foreign && want.is_some()) || old.is_none_or(|s| owned(asset, s))
}

/// Whether an unlinked directory contains any exact bundled variant or older copy.
pub(super) fn managed(dir: &Location) -> bool {
    if dir.linked_ancestor().is_some() {
        return false;
    }
    let path = &dir.path;
    in_dir(path, linked(&path.join("references"))).any(|(asset, path)| !linked(&path) && read(&path).ok().flatten().is_some_and(|text| owned(asset, &text)))
}

/// Remove only empty, unlinked skill directories, innermost first.
pub fn tidy(dir: &Location) {
    if dir.linked_ancestor().is_none() {
        let refs = dir.path.join("references");
        if !linked(&refs) {
            let _ = std::fs::remove_dir(refs);
        }
        let _ = std::fs::remove_dir(&dir.path);
    }
}

/// The skill's state in `dir` for the chosen selection.
#[must_use]
pub fn state(dir: &Location, features: Features) -> State {
    if dir.linked_ancestor().is_some() {
        return State::Linked;
    }
    match compare(&dir.path, features) {
        Ok((false, _)) => State::Absent,
        Ok((true, true)) => State::Current,
        Ok((true, false)) => State::Stale,
        Err(e) => State::Unreadable(e),
    }
}

fn compare(dir: &Path, features: Features) -> Result<(bool, bool), InstallError> {
    let refs_linked = linked(&dir.join("references"));
    let (mut present, mut same) = (refs_linked, !refs_linked);
    for ((rel, source), path) in in_dir(dir, refs_linked) {
        if linked(&path) {
            (present, same) = (true, false);
            continue;
        }
        let before = current(&path, source.is_some())?;
        if let Some(text) = source {
            present |= before.is_some();
            same &= already_current(enabled(rel, features).then_some(text), before.as_deref(), features);
        } else if before.is_some_and(|s| owned((rel, source), &s)) {
            (present, same) = (true, false);
        }
    }
    Ok((present, same))
}

/// `borg status`: the skill's state for harness `name`, in a few words; None where it loads no skills.
#[must_use]
pub fn status(name: &str, dir: Option<&Location>, features: Features) -> Option<String> {
    let dir = dir?;
    let path = dir.path.display();
    Some(match state(dir, features) {
        State::Absent => "skill not installed".to_string(),
        State::Current => format!("skill installed ({path})"),
        State::Stale => format!("skill STALE: {path} differs from this borg's (borg install {name})"),
        State::Linked => format!("skill: {path} is on a linked path (yours)"),
        State::Unreadable(e) => format!("skill UNREADABLE: {e}"),
    })
}

/// `borg doctor`: the skill's state for harness `name`. A missing skill is a finding only where borg is
/// wired (`wired`): an upgrade from a borg without the skill.
#[must_use]
pub fn checks(name: &str, dir: Option<&Location>, wired: bool, features: Features) -> Vec<(Level, String)> {
    let Some(dir) = dir else { return Vec::new() };
    let path = dir.path.display();
    let fix = format!("borg install {name} --apply");
    match state(dir, features) {
        State::Absent if wired => vec![(Level::Warn, format!("{name}: the borg skill is missing at {path} ({fix})"))],
        State::Absent => Vec::new(),
        State::Current => vec![(Level::Ok, format!("{name}: borg skill installed at {path}"))],
        State::Stale => vec![(Level::Warn, format!("{name}: the borg skill at {path} differs from this borg's, older or edited ({fix})"))],
        State::Linked => vec![(Level::Ok, format!("{name}: the borg skill at {path} is on a linked path (yours); borg leaves it alone"))],
        State::Unreadable(e) => vec![(Level::Warn, format!("{name}: borg skill {e}"))],
    }
}
