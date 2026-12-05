//! After a session: the erases a peer gave, applied here (borg forget.rs `apply_received`), so a lesson,
//! or a synced line an erase by text removed (a message, say), erased on one member is erased on every
//! member that syncs on `borg/mesh/16`.
//!
//! **The queue.** A session stores a peer's erase records in `erased.jsonl` like any synced line
//! (`Store::store_lines`); from then on every guard here holds the lessons they name (forget.rs `Erased`
//! reads the file), and the mesh refuses their lines (lines.rs `Deny`). Which of them this node has not
//! applied yet is what that file says (forget.rs `Erased::unapplied`: a lesson or line hash a team's
//! record names and no record of this machine's own does), and an erase stopped midway is open while
//! `erasing.json` holds it unrecorded (forget.rs `Erased::open`: a peer's apply that stopped, or the
//! engineer's `borg memory forget --apply`, whose team's record the apply then writes; not one by text,
//! which only that command finishes, forget.rs `Erased::open_text`), so the queue
//! survives a stop, a busy store or a failed session: each session looks, and applies what is left.
//! Looking costs two stats while nothing changed (forget.rs `Erased::current`).
//!
//! **Lock order.** It runs once the session is over, never inside it: the session has let go of the
//! store's lock (`Node::store`), every file lock and the write fence, and the connection is closed. On a
//! blocking thread it takes `APPLYING` (this process's erases one at a time; nothing else takes it), then
//! the erase takes the store's write fences exclusive, polling for them at most borg fence.rs
//! `ERASE_WAIT`, and under them only the messages' lock, for that log's rewrite, as the quarantine takes
//! it (fence.rs "Lock order"). A concurrent session takes the store's lock, then the fence shared (bounded
//! by fence.rs `WRITER_WAIT`, or once under a file lock: `store_messages` holds the messages' lock and
//! tries the fence once); the erase never waits for the store's lock, and for the messages' lock only
//! while its holder finishes a write it makes without waiting for a fence. So no cycle: `APPLYING` →
//! fence → messages' lock on this side, store lock → file lock → fence (tried once under a file lock) on
//! the other, and nobody waits for `APPLYING` or the store's lock while holding a fence. A busy store
//! (writers held the fence past `ERASE_WAIT`) leaves the erase for the next session, said once on stderr;
//! the session's own result stays as it was.
//!
//! **After it.** The erase rewrote the logs by rename, so the cache reads each whole at its next use and
//! decides it again (cache.rs), and the erases it recorded are in the next `Deny::load`: a sync that
//! follows offers none of the lines and needs nothing offered again.

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use super::{Report, SyncError};

/// This process's erases of peers' records, one at a time: two sessions that end together would
/// otherwise both apply the same records (the second finding them applied, but only after the first let
/// go of the fence).
static APPLYING: Mutex<()> = Mutex::new(());

/// A session's `result`, once the erases received and not applied yet in the store `home` are applied,
/// and an erase stopped midway is finished (module doc), recorded under the engineer of `dir` (borg
/// learn.rs `engineer`). Whatever the session's result: one that failed after it stored an erase leaves
/// it to apply too. The lessons and constraints it erased are added to an `Ok` report
/// (`Report::erased`): a lesson only when a line of it was here, a constraint whose line was; the lines
/// it removed by hash alone are not counted there.
///
/// # Errors
/// The session's own error, unchanged: an erase that cannot be applied now is said on stderr and left
/// for the next session, never an error here.
pub async fn applied(home: &Path, dir: &str, result: Result<Report, SyncError>) -> Result<Report, SyncError> {
    if !borg::forget::Erased::current(home).any_unapplied() {
        return result;
    }
    let (home, dir) = (home.to_path_buf(), dir.to_string());
    let done = tokio::task::spawn_blocking(move || {
        let _one = APPLYING.lock().unwrap_or_else(PoisonError::into_inner);
        borg::forget::apply_received(&home, &borg::learn::engineer(&dir), borg::learn::now_ms())
    })
    .await;
    match done {
        Ok(Ok(Some(plan))) => {
            // `prepare` names every lesson the erase reaches, with 0 lines for one never held here.
            let erased = plan.lessons.values().filter(|n| **n > 0).count() + plan.constraints.len();
            result.map(|r| Report { erased: r.erased + erased, ..r })
        }
        Ok(Ok(None)) => result,
        Ok(Err(e)) => {
            // The whole chain, as `borg memory forget` prints it: the fence's error says why.
            eprintln!(
                "borg mesh: an erase (a peer's, or one stopped midway) is not applied here yet: {}; the next session applies it",
                borg::forget::chain(&e)
            );
            result
        }
        Err(e) => {
            eprintln!("borg mesh: applying an erase (a peer's, or one stopped midway) stopped: {e}; the next session applies it");
            result
        }
    }
}
