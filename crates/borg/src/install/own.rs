//! borg's own files for one harness: the text it copies whole (an adapter, the adapter's parts, the
//! skill's files), as against a config of the engineer's that borg edits (a hook config). One list behind
//! both writers, `borg install` and `borg setup`: the directories tidied once a write is done
//! ([`Own::tidy`], `super::write`), and what setup's plan shows as one line rather than a diff
//! ([`Own::covers`]). A new kind of file borg copies whole is named here once, so neither writer misses
//! it.
//!
//! Cost: O(parts) to build, one path per file, no I/O; the tidy is one `remove_dir` per directory.

use std::path::PathBuf;

use crate::harness::{AdapterPart, Harness};

use super::change::Change;
use super::{Targets, parts, skill};

/// borg's own files for one harness under one [`Targets`].
pub(super) struct Own {
    /// The adapter and its text; None for a hook harness, whose config is the engineer's.
    adapter: Option<(PathBuf, &'static str)>,
    /// The adapter's parts where they go (`super::parts`).
    parts: Vec<(PathBuf, &'static AdapterPart)>,
    /// The skill's directory; None where the harness loads no skill.
    skill: Option<skill::Location>,
}

impl Targets {
    /// borg's own files for `h` here.
    pub(super) fn own(&self, h: &dyn Harness) -> Own {
        let source = h.wiring().adapter();
        Own { adapter: (!source.is_empty()).then(|| (self.path(h), source)), parts: parts::placed(self, h), skill: self.skill_location(h) }
    }
}

impl Own {
    /// Whether `c` changes only borg's own text, so a plan needs no diff of it: any change of a skill
    /// file, or one of the adapter or a part whose before and after are each nothing or that file's text
    /// (a new copy, or this borg's copy taken out). One that replaces other text (an older borg's, or the
    /// engineer's edit) is not: the plan shows its diff.
    pub(super) fn covers(&self, c: &Change) -> bool {
        if self.skill.as_ref().is_some_and(|d| c.path.starts_with(&d.path)) {
            return true;
        }
        let mut whole = self.adapter.iter().map(|(p, s)| (p, *s)).chain(self.parts.iter().map(|(p, part)| (p, part.source)));
        let ours = |s: &str| [&c.before, &c.after].into_iter().flatten().all(|t| t == s);
        whole.any(|(path, text)| path == &c.path && ours(text))
    }

    /// After the writes: the skill's directories, and each part's own directory below the adapter's, once
    /// empty (an emptied `borg-tui/` goes; the adapter's directory, which holds the engineer's files too,
    /// stays).
    pub(super) fn tidy(&self) {
        self.skill.as_ref().inspect(|d| skill::tidy(d));
        let beside = self.adapter.as_ref().and_then(|(a, _)| a.parent());
        for (part, _) in &self.parts {
            if let Some(d) = part.parent().filter(|d| Some(*d) != beside) {
                let _ = std::fs::remove_dir(d); // only an empty one goes
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::harness::{claude, opencode};

    fn change(path: PathBuf, before: Option<&str>, after: Option<&str>) -> Change {
        Change { path, before: before.map(str::to_string), after: after.map(str::to_string), through_links: false, backup: true }
    }

    /// borg's own text, written new or taken out, is covered; replacing anything else is not, nor is a
    /// hook config, the engineer's.
    #[test]
    fn only_a_change_of_borg_s_own_text_is_covered() {
        let t = Targets::under(Path::new("/nonexistent-borg-own-test"));
        let oc = t.own(&opencode::Opencode);
        let (adapter, tui) = (t.path(&opencode::Opencode), parts::placed(&t, &opencode::Opencode)[0].0.clone());
        assert!(oc.covers(&change(adapter.clone(), None, Some(opencode::ADAPTER))), "a new adapter");
        assert!(!oc.covers(&change(adapter.clone(), Some("// older"), Some(opencode::ADAPTER))), "an older one replaced: its diff");
        assert!(oc.covers(&change(tui.clone(), None, Some(opencode::TUI))), "a new part");
        assert!(oc.covers(&change(tui.clone(), Some(opencode::TUI), None)), "this borg's part taken out");
        assert!(!oc.covers(&change(tui.clone(), Some("// mine"), Some(opencode::TUI))), "an edited part replaced");
        assert!(!oc.covers(&change(tui, None, Some("// other"))), "text that is not the part's");
        let skill = t.skill_dir(&opencode::Opencode).unwrap().join("SKILL.md");
        assert!(oc.covers(&change(skill, Some("old"), Some("new"))), "a skill file");
        let cc = t.own(&claude::Claude);
        assert!(!cc.covers(&change(t.path(&claude::Claude), None, Some(""))), "a hook config is never borg's own");
        assert!(!oc.covers(&change(adapter.with_file_name("other.ts"), None, Some(opencode::ADAPTER))), "another path");
    }
}
