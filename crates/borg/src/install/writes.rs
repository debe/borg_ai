//! The write step of `borg install --apply`, `borg uninstall --apply`, `borg update` (it runs `borg
//! install <h> --apply` for each wired harness) and `borg setup` (the wiring and its collectives
//! config): each planned change lands only as the plan made for its file as it is now. Right before
//! each write the planner runs again ([`land`]): [`super::plan`] for the files of a harness (hook
//! configs of every shape, adapters, skill files), setup's `config::change` for its config. Its change
//! for the file is what is written, so an edit the engineer made since the plan (setup waits for a
//! confirmation and downloads vectors before it writes) stays, and a skill directory the engineer
//! linked elsewhere meanwhile (`ln -s` into a checkout) is left alone. `change::apply` compares once
//! more and backs up the bytes it found on disk, so a file written in between is refused, never
//! overwritten.
//!
//! One reporting path ([`report`]) says which of three things happened, so what runs never passes for
//! what the engineer was shown when it differs: the change shown was written (`wrote <file>`); the file
//! changed since the plan and the plan for its new text was written instead (`<file> changed since the
//! plan: planned again on its new text and wrote it`); or the plan for its new text changes nothing, with
//! the planner's own note on that file (why it is left alone) or, without one, `needs nothing now`.
//!
//! On install, a harness whose config or adapter could not be written gets none of its other files: a
//! skill that tells the model about hooks that are not there would leave a mixed state that `borg
//! update` (it refreshes wired harnesses only) never repairs.
//!
//! Costs: one plan per change, O(the harness's files), and one more read in `apply`, O(file).

use std::path::{Path, PathBuf};

use super::change::{Action, Change, Note, apply};
use super::{InstallError, Targets};
use crate::harness::Harness;

/// What the changes were planned for: the planner's arguments, to plan a file again.
#[derive(Debug, Clone, Copy)]
pub struct Replan<'a> {
    pub action: Action,
    pub targets: &'a Targets,
    /// The borg the hooks run.
    pub bin: &'a Path,
}

/// What became of one planned change.
#[derive(Debug)]
pub enum Landed {
    /// The file was as the plan saw it: the change shown was written (`"wrote"` or `"removed"`), and
    /// its backup.
    AsPlanned(&'static str, Option<PathBuf>),
    /// The file was not: the change planned for it as it is now was written instead, and its backup.
    Replanned(&'static str, Option<PathBuf>),
    /// The file was not, and the plan for it as it is now changes nothing: the planner's notes on that
    /// file (none: it needs nothing now).
    Left(Vec<Note>),
}

/// Why one change was not written; the file is as it was.
#[derive(Debug, thiserror::Error)]
pub enum LandError<E: std::error::Error + 'static> {
    /// Planning the file again failed (it can no longer be read or merged into).
    #[error(transparent)]
    Plan(E),
    #[error("{}: {source}", path.display())]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// Writes the change planned for `c`'s file as it is now: `again` runs the planner once more and gives
/// its change for that file (None: nothing to change) and its notes on it. Which of the three outcomes
/// it was is the [`Landed`]; [`report`] says it.
///
/// # Errors
///
/// `again` failed, or the backup or the write did ([`LandError`]); nothing was written then.
pub fn land<E: std::error::Error + 'static>(
    c: &Change,
    stamp: &str,
    again: impl FnOnce() -> Result<(Option<Change>, Vec<Note>), E>,
) -> Result<Landed, LandError<E>> {
    let (now, notes) = again().map_err(LandError::Plan)?;
    let Some(now) = now else { return Ok(Landed::Left(notes)) };
    let backup = apply(&now, stamp).map_err(|source| LandError::Write { path: now.path.clone(), source })?;
    let what = if now.after.is_some() { "wrote" } else { "removed" };
    Ok(if now == *c { Landed::AsPlanned(what, backup) } else { Landed::Replanned(what, backup) })
}

/// Prints what became of the change to `path`, each line after `who` (`"claude: "`, or `""`): stdout
/// for what was done or left, stderr for a failure; 1 if it failed.
pub fn report<E: std::error::Error + 'static>(who: &str, path: &Path, landed: &Result<Landed, LandError<E>>) -> i32 {
    let shown = path.display();
    let kept = |b: &Option<PathBuf>| b.as_ref().map(|b| format!(" (backup {})", b.display())).unwrap_or_default();
    match landed {
        Ok(Landed::AsPlanned(what, backup)) => println!("{who}{what} {shown}{}", kept(backup)),
        Ok(Landed::Replanned(what, backup)) => println!("{who}{shown} changed since the plan: planned again on its new text and {what} it{}", kept(backup)),
        Ok(Landed::Left(notes)) if notes.is_empty() => println!("{who}{shown} changed since the plan and needs nothing now"),
        Ok(Landed::Left(notes)) => notes.iter().for_each(|n| println!("{who}{shown} changed since the plan; planned again: {n}")),
        Err(e) => {
            eprintln!("{who}{e}");
            return 1;
        }
    }
    0
}

/// Writes `h`'s changes in order, each reported on its own line, then tidies the directories of borg's
/// own files (install/own.rs) that are left empty; 1 if any failed. Each re-plan before a write asks no
/// CLI: the version is pinned once per harness here (install/gate.rs, `Targets::pinned`).
pub fn write(r: &Replan, h: &dyn Harness, changes: &[Change], stamp: &str) -> i32 {
    let pinned = r.targets.pinned(r.action, h);
    let r = &Replan { action: r.action, targets: &pinned, bin: r.bin };
    let (config, who) = (r.targets.path(h), format!("{}: ", h.name()));
    let (mut code, mut no_hooks) = (0, false);
    for c in changes {
        if no_hooks {
            eprintln!("{who}{} not written: its hooks were not (borg install {} --apply again)", c.path.display(), h.name());
            continue;
        }
        let landed: Result<Landed, LandError<InstallError>> = land(c, stamp, || {
            let (changes, notes) = super::plan(r.action, h, r.targets, r.bin)?;
            Ok((changes.into_iter().find(|n| n.path == c.path), notes.into_iter().filter(|n| n.is_about(&c.path)).collect()))
        });
        let failed = report(&who, &c.path, &landed);
        code = code.max(failed);
        no_hooks = failed != 0 && r.action == Action::Install && c.path == config;
    }
    r.targets.own(h).tidy();
    code
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::wiring::Hooks;
    use crate::harness::{antigravity::Antigravity, claude::Claude};
    use crate::install::plan;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("borg-install-writes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn backups(dir: &Path, name: &str) -> Vec<String> {
        let mut out: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(&format!("{name}.borg-backup-")))
            .map(|e| std::fs::read_to_string(e.path()).unwrap())
            .collect();
        out.sort();
        out
    }

    /// Each harness's files planned, then edited by the engineer, then written: the edit stays in the
    /// file, borg's change goes in beside it, and the backup holds the bytes that were on disk.
    #[test]
    fn a_file_edited_after_the_plan_is_planned_again_and_the_edit_stays() {
        let home = tmp("edited");
        let t = Targets::under(&home);
        let bin = Path::new("/b/borg");
        let r = Replan { action: Action::Install, targets: &t, bin };
        let settings = r#"{"model": "edited-after-the-plan"}"#;
        let groups = r#"{"mine-edited-after-the-plan": {"Stop": [{"type": "command", "command": "notify"}]}}"#;
        for (h, edited) in [(&Claude as &dyn Harness, settings), (&Antigravity, groups)] {
            let (changes, _) = plan(Action::Install, h, &t, bin).unwrap();
            let config = t.path(h);
            std::fs::create_dir_all(config.parent().unwrap()).unwrap();
            std::fs::write(&config, edited).unwrap();
            assert_eq!(write(&r, h, &changes, "s"), 0, "{}", h.name());
            let now = std::fs::read_to_string(&config).unwrap();
            assert!(now.contains("edited-after-the-plan"), "{}: the edit stays: {now}", h.name());
            let k = Hooks::of(h).unwrap();
            assert_eq!(k.missing(&k.wired(Some(&now))), Vec::<&str>::new(), "{}: and borg's hooks are in", h.name());
            let name = config.file_name().unwrap().to_string_lossy().into_owned();
            assert_eq!(backups(config.parent().unwrap(), &name), vec![edited.to_string()], "{}: the backup is the bytes on disk", h.name());
        }
        let _ = std::fs::remove_dir_all(home);
    }

    /// An uninstall planned before the engineer edited: planned again as an uninstall, the edit stays.
    #[test]
    fn an_uninstall_is_planned_again_as_an_uninstall() {
        let home = tmp("down");
        let t = Targets::under(&home);
        let bin = Path::new("/b/borg");
        let config = t.path(&Claude);
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        let k = Hooks::of(&Claude).unwrap();
        std::fs::write(&config, k.install(Some(r#"{"model": "m-1"}"#), bin).unwrap().unwrap()).unwrap();
        let (changes, _) = plan(Action::Uninstall, &Claude, &t, bin).unwrap();
        std::fs::write(&config, std::fs::read_to_string(&config).unwrap().replace("m-1", "m-2")).unwrap();
        assert_eq!(write(&Replan { action: Action::Uninstall, targets: &t, bin }, &Claude, &changes, "s"), 0);
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&config).unwrap()).unwrap();
        assert_eq!(v, serde_json::json!({"model": "m-2"}));
        let _ = std::fs::remove_dir_all(home);
    }

    /// A config borg cannot merge into any more: nothing is written to it, and on install not the skill
    /// either (it would tell the model about hooks that are not there).
    #[test]
    fn an_install_whose_hooks_fail_writes_none_of_the_harness_other_files() {
        let home = tmp("mixed");
        let t = Targets::under(&home);
        let bin = Path::new("/b/borg");
        let (changes, _) = plan(Action::Install, &Claude, &t, bin).unwrap();
        assert!(changes.len() > 1, "config and skill");
        let config = t.path(&Claude);
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        std::fs::write(&config, "{ not json").unwrap();
        assert_eq!(write(&Replan { action: Action::Install, targets: &t, bin }, &Claude, &changes, "s"), 1);
        assert_eq!(std::fs::read_to_string(&config).unwrap(), "{ not json");
        assert!(!t.skill_dir(&Claude).unwrap().exists());
        let _ = std::fs::remove_dir_all(home);
    }
}
