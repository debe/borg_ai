//! Reconfiguration only refreshes skills that borg already owns, or whose harness is wired. It never
//! wires a new target. Explicit install/setup targets instead receive the normal installer backups.

use std::collections::BTreeSet;

use crate::harness::{self, Harness, wiring::Hooks};

use super::{Change, InstallError, Targets, read, skill, writes};

fn wired(t: &Targets, h: &dyn Harness) -> bool {
    let path = t.path(h);
    match Hooks::of(h) {
        Some(k) => read(&path).is_ok_and(|text| !k.wired(text.as_deref()).is_empty()),
        None => path.is_file(),
    }
}

fn owned(t: &Targets, dir: &skill::Location) -> bool {
    skill::managed(dir) || harness::visible().any(|h| t.skill_dir(h).as_deref() == Some(dir.path.as_path()) && wired(t, h))
}

#[derive(Default)]
pub(super) struct Guidance {
    batches: Vec<(skill::Location, Vec<Change>)>,
    failed: bool,
}

impl Guidance {
    pub fn plan(t: &Targets, requested: &[&dyn Harness]) -> Self {
        let mut seen: BTreeSet<_> = requested.iter().filter_map(|h| t.skill_dir(*h)).collect();
        let mut refresh = Self::default();
        for dir in harness::visible().filter_map(|h| t.skill_location(h)) {
            if !seen.insert(dir.path.clone()) || !owned(t, &dir) {
                continue;
            }
            match skill::refresh(&dir, t.features) {
                Ok((changes, notes)) => {
                    for note in notes {
                        eprintln!("WARN {note}");
                    }
                    if !changes.is_empty() {
                        refresh.batches.push((dir, changes));
                    }
                }
                Err(e) => {
                    eprintln!("{}: cannot refresh guidance: {e}", dir.path.display());
                    refresh.failed = true;
                }
            }
        }
        refresh
    }

    pub fn show(&self) -> bool {
        for (_, changes) in &self.batches {
            for c in changes {
                let what = if c.after.is_some() { "refresh" } else { "remove" };
                println!("{what} guidance: {}", c.path.display());
            }
        }
        self.failed || !self.batches.is_empty()
    }

    pub fn code(&self) -> i32 {
        i32::from(self.failed)
    }

    /// Must hold the evolution lock. Recheck destination ownership as well as content before writes.
    pub fn apply(&self, t: &Targets, stamp: &str) -> i32 {
        let mut code = self.code();
        for (dir, changes) in &self.batches {
            for c in changes {
                let landed = writes::land::<InstallError>(c, stamp, || {
                    if !owned(t, dir) {
                        return Ok((None, Vec::new()));
                    }
                    let (now, notes) = skill::refresh(dir, t.features)?;
                    Ok((now.into_iter().find(|n| n.path == c.path), notes.into_iter().filter(|n| n.is_about(&c.path)).collect()))
                });
                code = code.max(writes::report("", &c.path, &landed));
            }
        }
        if code != 0 {
            eprintln!("guidance refresh incomplete; fix the paths above and run `borg evolution --apply` again");
        }
        code
    }
}
