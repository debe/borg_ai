//! After a session: borg's vector index of the store's lessons, brought up to date with what the
//! session stored, so recall finds a teammate's lesson as soon as it arrives.

use std::path::Path;

use super::Report;

/// Recheck learning on the blocking worker before embedding any newly synced lessons.
pub(super) fn refresh_if_learning(lessons: &Path) {
    if borg::evolution::automatic().learning {
        borg::vectors::refresh(lessons);
    }
}

/// Whether a session changed the lessons the index holds: it stored a lesson (`Report::lessons`), or a
/// quarantine took lines of a revoked member out (`Report::quarantined`), whose vectors would otherwise
/// keep slots in recall's top hits until the next lesson. Usage, outcomes and messages are not embedded:
/// reading the lessons to find nothing new cost each such session a parse of the whole log.
pub(super) fn changes_lessons(r: &Report) -> bool {
    r.lessons > 0 || r.quarantined > 0
}
