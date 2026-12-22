//! The end of `borg notes attach` for a session's landed commits (notes.rs `After`): link them to
//! the earlier decisions they fixed (regress.rs), record the links, and with `BORG_REGRESS=learn`
//! turn each strong link into a regret episode in the collective's store, team or local (regret.rs). One git
//! deadline covers it all (`regress_git.rs`). Once learned as a lesson, `borg learn` credits each regret
//! back to the lessons asked in the deciding session before the decision (learn.rs `credit_regrets`).

use std::fmt::Write as _;

use crate::notes::Landed;
use crate::notes::links::Link;
use crate::notes::regress::{self, Cfg, Mode, Recorded, Scope};
use crate::notes::regret;
use crate::{evolution, learn};

mod episodes;

/// A strong link is a "no" after merge: the fix changed a committed decision. One whose deciding session
/// the queen never escalated is a missed escalation (escalation.rs), once per link, whether or not the
/// link is learned from.
fn missed_escalations(scope: &Scope, found: &[Link]) {
    let now = learn::now_ms();
    for link in found.iter().filter(|x| x.strong()) {
        crate::escalation::missed(&scope.store, &link.decision.session, "regret", &regret::id_of(link), &link.repo, now);
    }
}

/// The end of `borg notes attach`'s message: the recorded links, episodes and errors.
fn summary(done: &Recorded) -> String {
    let mut s = if done.links == 0 { String::new() } else { format!("; {} link(s) to earlier decisions ({} fix)", done.links, done.strong) };
    if done.episodes > 0 {
        let _ = write!(s, ", {} regret episode(s)", done.episodes);
    }
    if let Some(e) = done.errors.first() {
        let _ = write!(s, "; link errors: {e}");
    }
    s
}

/// notes.rs `After`: links the session's landed commits to the decisions they fixed and records
/// them (a strong link without an escalation counts against the queen, `missed_escalations`); with `BORG_REGRESS=learn`, strong links also become regret episodes in the collective's
/// store (a local one's never leave the machine). The text ends `borg notes attach`'s message; silent when there is nothing.
#[must_use]
pub fn after_notes(l: &Landed) -> String {
    let cfg = Cfg::from_env();
    let Some(scope) = Scope::of(l.route, l.store) else { return String::new() };
    if cfg.mode == Mode::Off || l.commits.is_empty() || !evolution::learning_allowed() {
        return String::new();
    }
    let git = cfg.git(l.repo);
    let links = regress::links_with(&git, l, &scope, &cfg).links;
    if !evolution::learning_allowed() {
        return String::new();
    }
    let mut done = regress::record(l.repo, &scope, &links);
    missed_escalations(&scope, &links);
    if cfg.mode == Mode::Learn {
        episodes::record(l, &git, &scope, &links, &mut done);
    }
    summary(&done)
}
