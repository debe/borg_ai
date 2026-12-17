//! The files borg copies whole for an adapter harness: the adapter itself ([`copied`]) and its parts
//! beside it (`Harness::adapter_parts`, opencode 2's TUI plugin). A part that needs a CLI version
//! (`AdapterPart::since`) is written only for a CLI that meets it and taken out otherwise, uninstalled
//! whatever the version, and checked by doctor against the CLI that answered (`super::gate`). Its own
//! directory, once empty, goes with every write's tidy of borg's own files (`super::own`).
//!
//! Cost: O(parts) reads per plan and per check, each part one small file.

use std::path::{Path, PathBuf};

use crate::harness::version::{self, Version};
use crate::harness::{AdapterPart, Harness, Level};

use super::change::{Action, Change, Note, read};
use super::{InstallError, Targets, gate};

/// `h`'s adapter parts where they go under `t`, beside its adapter.
pub(super) fn placed(t: &Targets, h: &dyn Harness) -> Vec<(PathBuf, &'static AdapterPart)> {
    let path = t.path(h);
    let dir = path.parent().unwrap_or(&path);
    h.adapter_parts().iter().map(|p| (dir.join(p.path), p)).collect()
}

/// The change a file borg copies whole (an adapter, an adapter part) at `path` needs, from `before`:
/// None for none; on uninstall only a file with exactly this `source` goes (anything else is left with
/// a note). Backed up either way.
pub(super) fn copied(action: Action, path: PathBuf, before: Option<String>, source: &str, notes: &mut Vec<Note>) -> Option<Change> {
    let after = match (action, before.as_deref()) {
        (Action::Install, b) if b == Some(source) => return None,
        (Action::Install, _) => Some(source.to_string()),
        (Action::Uninstall, Some(b)) if b == source => None,
        (Action::Uninstall, Some(_)) => {
            notes.push(Note::on(&path, format!("{}: left alone, its content is not this borg's (yours, or an older borg's)", path.display())));
            return None;
        }
        (Action::Uninstall, None) => return None,
    };
    Some(Change { path, before, after, through_links: false, backup: true })
}

/// What `action` changes in `h`'s adapter parts, with `cli` the version its CLI answered (asked on
/// install only): a part the CLI loads is copied in; one it does not (older, or of an unknown version)
/// is taken out as on uninstall. A part's removal is not backed up: borg recreates it exactly, as the
/// skill's files.
pub(super) fn plan(action: Action, h: &dyn Harness, t: &Targets, cli: Option<Version>, notes: &mut Vec<Note>) -> Result<Vec<Change>, InstallError> {
    let mut out = Vec::new();
    for (path, part) in placed(t, h) {
        let before = read(&path).map_err(|source| InstallError::Read { path: path.clone(), source })?;
        let wanted = action == Action::Install && version::meets(cli, part.since);
        let act = if wanted { Action::Install } else { Action::Uninstall };
        out.extend(copied(act, path, before, part.source, notes).map(|c| Change { backup: c.after.is_some(), ..c }));
    }
    Ok(out)
}

/// Doctor's version-free checks of an installed adapter's parts: each there with this borg's source,
/// or what is wrong with it. A part that needs a CLI version is named here only as this borg's copy or
/// as unreadable: whether one missing or another text belongs there, and so which fix clears it,
/// depends on the CLI, which [`gate_checks`] knows.
pub(super) fn checks(h: &dyn Harness, t: &Targets) -> Vec<(Level, String)> {
    placed(t, h).iter().filter_map(|(path, part)| check(h.name(), path, part)).collect()
}

fn check(name: &str, path: &Path, part: &AdapterPart) -> Option<(Level, String)> {
    let fix = format!("borg install {name} --apply");
    match read(path) {
        Ok(Some(text)) if text == part.source => Some((Level::Ok, format!("{name}: {} installed", path.display()))),
        Ok(_) if part.since.is_some() => None,
        Ok(Some(_)) => Some((Level::Warn, format!("{name}: {} differs from this borg's ({fix})", path.display()))),
        Ok(None) => Some((Level::Warn, format!("{name}: {} missing ({fix})", path.display()))),
        Err(e) => Some((Level::Fail, format!("{name}: {}: cannot read ({e})", path.display()))),
    }
}

/// `h`'s adapter parts that need a CLI version against `cli`, the version its CLI answered, each named
/// with the fix that clears it, which is what install does there ([`plan`]): this borg's copy where the
/// CLI does not load it (install takes it out), one missing or another text where it does (install
/// writes this borg's), and another text where it does not (install leaves what is not this borg's, so
/// removing it is the engineer's). Nothing before the adapter is installed.
pub(super) fn gate_checks(h: &dyn Harness, t: &Targets, cli: Option<Version>) -> Vec<(Level, String)> {
    if !t.path(h).is_file() {
        return Vec::new();
    }
    let have = gate::have(cli);
    placed(t, h).iter().filter_map(|(path, part)| gate_check(h, path, part, cli, &have)).map(|note| (Level::Warn, note)).collect()
}

/// [`gate_checks`] for one part at `path`; None for one that needs no version, is as it should be, or
/// cannot be read (the version-free [`check`] says so).
fn gate_check(h: &dyn Harness, path: &Path, part: &AdapterPart, cli: Option<Version>, have: &str) -> Option<String> {
    let since = part.since?;
    let (name, bin, p) = (h.name(), h.probe().cli, path.display());
    let fix = format!("borg install {name} --apply");
    let needs = format!("{name}: {p} needs {bin} {since} or later, this one is {have}");
    match (read(path).ok()?, version::meets(cli, part.since)) {
        (Some(text), false) if text == part.source => Some(format!("{needs} ({fix} takes it out)")),
        (Some(_), false) => Some(format!("{needs}, and is not this borg's copy (yours, or an older borg's), which install leaves alone: remove it by hand")),
        (Some(text), true) if text != part.source => Some(format!("{name}: {p} differs from this borg's ({fix})")),
        (None, true) => Some(format!("{name}: {p} missing, which {bin} {have} loads ({fix})")),
        _ => None,
    }
}
