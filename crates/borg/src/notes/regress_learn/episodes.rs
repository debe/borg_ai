//! Turn strong decision → fix links into regret episodes, under the learning and erase guards.

use std::collections::HashSet;
use std::path::Path;

use crate::notes::links::Link;
use crate::notes::reasoning;
use crate::notes::regress::{self, Git, Recorded, Scope};
use crate::notes::regret::{self, FixContext};
use crate::notes::{self, Landed};
use crate::{evolution, learn};

/// The fixing session's prompts and last proposal, alongside its author and diff on the decision's files.
fn fix_context(git: &Git, l: &Landed, link: &Link, task: &str) -> FixContext {
    let hunks = git.hunks(&format!("{}^", link.fix), &link.fix).unwrap_or_default();
    let email = git.run(&["show", "-s", "--format=%ae", &link.fix]).unwrap_or_default();
    let diff = regret::diff_summary(&hunks, &link.files);
    let proposal = notes::note_of(l.repo, &link.fix).map(|e| e.proposal).unwrap_or_default();
    let prompts = regress::session_file(l, "prompts").unwrap_or_default();
    let why = format!("{}\n{}", prompts.trim(), proposal.trim()).trim().to_string();
    FixContext { task: task.into(), email, diff, why }
}

/// Lists episode `id` in the borg note of `commit`, if it has one.
fn list_episode(repo: &Path, commit: &str, id: &str) -> Result<(), notes::NotesError> {
    let Some(mut e) = notes::note_of(repo, commit) else { return Ok(()) };
    if e.episodes.iter().any(|x| x == id) {
        return Ok(());
    }
    e.episodes.push(id.into());
    notes::write_note(repo, &e)
}

/// Each strong link not learned from yet becomes a regret episode, listed in the fix's note.
pub(super) fn record(l: &Landed, git: &Git, scope: &Scope, found: &[Link], done: &mut Recorded) {
    let strong = found.iter().filter(|x| x.strong());
    let wanted = strong.clone().map(regret::id_of).collect::<HashSet<_>>();
    if wanted.is_empty() {
        return;
    }
    let task = regress::session_file(l, "task").unwrap_or_default();
    let mut known = regret::Held::read(&scope.store, &wanted);
    for link in strong {
        let id = regret::id_of(link);
        if known.contains(&id) {
            continue;
        }
        let decision = reasoning::reasoning_for(l.repo, &scope.store, &scope.here, std::slice::from_ref(&link.commit)).remove(&link.commit);
        let e = regret::episode(link, decision.as_ref(), &fix_context(git, l, link, &task));
        if !evolution::learning_allowed() {
            break;
        }
        // `known` was read outside the fence: the append looks at the erases again under it.
        match learn::record_unerased_in(&scope.store, &e, || ()) {
            Ok(written) => {
                known.insert(&id);
                if !written {
                    continue;
                }
                done.episodes += 1;
            }
            Err(err) => done.errors.push(notes::at_store(&scope.store)(err)),
        }
        done.errors.extend(list_episode(l.repo, &link.fix, &id).err());
    }
}
