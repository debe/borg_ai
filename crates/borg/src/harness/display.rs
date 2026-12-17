//! `borg hook <harness> display`: the screen side of a harness whose text passes borg's display hook
//! before it is drawn (`AnswerFold::DisplayHook`: Claude Code's `MessageDisplay`, from
//! `claude::MESSAGE_DISPLAY_SINCE` on). Display only: what the model wrote, the stored transcript and
//! everything borg learns from it never pass through here (learning reads the stored message,
//! `memory::declared`), and nothing here writes the store.
//!
//! Protocol (Claude Code's, measured 2026-12-16 on 2.1.152 and 2.1.350): each assistant message's text
//! comes in batches (`delta`, always whole lines, often one declaration line per batch) of one
//! `message_id`, the last with `"final": true` (often an empty `delta`). An answer
//! `{"hookSpecificOutput": {"hookEventName": "MessageDisplay", "displayContent": …}}` is drawn in the
//! batch's place, and the screen shows the batches joined; no answer shows the batch as it is.
//!
//! The fold, per message: every declaration line (`crate::fold`'s grammar) leaves its batch with its
//! line end and is counted; every other line stays byte for byte, blank ones too, so the paragraph break
//! before the declarations stays where the model put it. The final batch ends with the message's one
//! summary line, `borg · N answered (k applies)`. A line is judged only once it is whole: ended by `\n`,
//! or the final batch's last. The count between batches is kept in `<state>/display/<message id>`
//! (`<state>`: `BORG_STATE`, else the routed collective's `state/`, as hook.rs `main` sets it), two
//! numbers, written atomically before its batch's lines are hidden (a hidden line is always a counted
//! one), removed at the final batch. A message whose final batch never came (a signal, a crash) leaves
//! its file: each final batch removes files older than `STALE` in the directory, at most `SWEEP`
//! looked at. Batches of one message are taken to come one at a time, each answered before the next
//! (Claude Code draws a batch only after its answer).
//!
//! Fails open: bad JSON, an off repo, a message id that is no plain file name, a count file that is
//! missing or garbled (read as 0), a count that cannot be written (the batch shows as it is), any I/O
//! error: no output and exit 0, so the batch shows as the model wrote it. Never a panic.
//!
//! Cost: O(batch) per call, one pass of the grammar over the batch's lines, and output allocated only
//! for a batch that changes. A batch without a declaration that is not the final one reads no file;
//! one with a declaration reads the config, then reads and writes the count; the final one reads the
//! config and the count, removes it and lists at most `SWEEP` entries. No store, no lock, no
//! presence, no stats: main.rs runs this before `hook::main`.

use std::borrow::Cow;
use std::fmt::Write as _;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use super::AnswerFold;
use crate::fold::{self, Tally};

/// The directory under the state directory that holds the counts.
const DIR: &str = "display";

/// Guard: a count file older than this is a message whose final batch never came (no reply streams for
/// a day), and the next final batch removes it.
const STALE: Duration = Duration::from_hours(24);

/// Guard: the directory entries one final batch looks at for stale counts, so a directory of strays
/// never makes a batch slow; every final batch looks again.
const SWEEP: usize = 64;

/// Guard: the longest message id kept as a file name (Claude Code's are UUIDs, 36 characters).
const ID_CHARS: usize = 128;

/// One batch, as the hook reads it: its text and message borrowed, the rest of the event skipped.
#[derive(Deserialize)]
struct Batch<'a> {
    #[serde(borrow)]
    delta: Cow<'a, str>,
    #[serde(borrow)]
    message_id: Cow<'a, str>,
    #[serde(default, rename = "final")]
    last: bool,
    #[serde(borrow, default)]
    cwd: Cow<'a, str>,
}

#[derive(Serialize)]
struct Answer<'a> {
    #[serde(rename = "hookSpecificOutput")]
    out: Shown<'a>,
}

#[derive(Serialize)]
struct Shown<'a> {
    #[serde(rename = "hookEventName")]
    event: &'static str,
    #[serde(rename = "displayContent")]
    content: &'a str,
}

/// `borg hook <name> display`, the batch on stdin: the answer on stdout, or nothing (module doc). A
/// harness whose screen borg does not fold this way gets nothing.
pub fn main(name: &str) {
    if super::by_name(name).is_none_or(|h| h.caps().answer_fold != AnswerFold::DisplayHook) {
        return;
    }
    let mut raw = String::new();
    if std::io::stdin().read_to_string(&mut raw).is_err() {
        return;
    }
    if let Some(out) = run(&raw, &state_dir, SystemTime::now()) {
        // A closed stdout: the batch shows as it is.
        let _ = writeln!(std::io::stdout().lock(), "{out}");
    }
}

/// The answer to one batch `raw`, its counts under `dir(cwd)` (None: an off repo); None: show the
/// batch as it is.
fn run(raw: &str, dir: &dyn Fn(&str) -> Option<PathBuf>, now: SystemTime) -> Option<String> {
    let b: Batch = serde_json::from_str(raw).ok()?;
    let (kept, here) = strip(&b.delta, b.last);
    if here.is_empty() && !b.last {
        return None;
    }
    let dir = dir(&b.cwd)?;
    let file = dir.join(file_name(&b.message_id)?);
    let total = read_count(&file).plus(here);
    let show = if b.last {
        let _ = std::fs::remove_file(&file);
        sweep(&dir, now);
        summed(kept, total)?
    } else {
        write_count(&dir, &file, total).ok()?;
        kept.into_owned()
    };
    serde_json::to_string(&Answer { out: Shown { event: "MessageDisplay", content: &show } }).ok()
}

/// `delta` without its whole declaration lines (each with its line end), and their tally; `delta`
/// itself when it has none. `last`: the message's final batch, whose last line is whole without `\n`.
#[must_use]
fn strip(delta: &str, last: bool) -> (Cow<'_, str>, Tally) {
    let (mut kept, mut tally, mut at): (Option<String>, Tally, usize) = (None, Tally::default(), 0);
    for piece in delta.split_inclusive('\n') {
        match fold::tally(piece).filter(|_| last || piece.ends_with('\n')) {
            Some(t) => {
                // The first declaration: the lines before it are copied once, the ones after as they come.
                kept.get_or_insert_with(|| delta.get(..at).unwrap_or_default().to_string());
                tally = tally.plus(t);
            }
            None => {
                if let Some(k) = kept.as_mut() {
                    k.push_str(piece);
                }
            }
        }
        at += piece.len();
    }
    (kept.map_or(Cow::Borrowed(delta), Cow::Owned), tally)
}

/// The final batch's screen: its kept lines, then the message's summary as its last line; None when the
/// message declared nothing.
fn summed(kept: Cow<'_, str>, total: Tally) -> Option<String> {
    if total.is_empty() {
        return None;
    }
    let mut out = kept.into_owned();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    // Writing to a String cannot fail.
    let _ = write!(out, "{total}");
    Some(out)
}

/// The directory of the counts for a batch in `cwd`: none for an off repo or a broken config (hook.rs
/// `main` routes the same way).
fn state_dir(cwd: &str) -> Option<PathBuf> {
    let cfg = crate::collective::load().ok()?;
    let crate::collective::Route::Collective { home, .. } = crate::collective::route(cfg.as_ref(), cwd, &crate::learn::home()) else { return None };
    let state = std::env::var_os("BORG_STATE").filter(|s| !s.is_empty()).map_or_else(|| home.join("state"), PathBuf::from);
    Some(state.join(DIR))
}

/// `id` as its count file's name: only letters, digits, `_` and `-`, at most [`ID_CHARS`]; anything else
/// is refused, never mapped (two ids must never share a count).
fn file_name(id: &str) -> Option<&str> {
    let plain = id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    (plain && !id.is_empty() && id.len() <= ID_CHARS).then_some(id)
}

/// The count in `file`: two numbers, answered then applies; missing, unreadable or garbled is 0.
fn read_count(file: &Path) -> Tally {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let mut words = text.split_whitespace().map(str::parse::<u32>);
    match (words.next(), words.next(), words.next()) {
        (Some(Ok(answered)), Some(Ok(applies)), None) if applies <= answered => Tally { answered, applies },
        _ => Tally::default(),
    }
}

/// Replaces `file` (in `dir`) with `t`, atomically: a reader sees the old count or the new one.
fn write_count(dir: &Path, file: &Path, t: Tally) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    std::fs::write(&tmp, format!("{} {}", t.answered, t.applies))?;
    std::fs::rename(&tmp, file).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Removes the entries of `dir` older than [`STALE`] at `now`, among the first [`SWEEP`] it lists.
fn sweep(dir: &Path, now: SystemTime) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten().take(SWEEP) {
        let age = e.metadata().and_then(|m| m.modified()).ok().and_then(|m| now.duration_since(m).ok());
        if age.is_some_and(|a| a > STALE) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fold::fixture::{Case, cases};

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("borg-display-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn batch(id: &str, delta: &str, last: bool) -> String {
        serde_json::json!({"hook_event_name": "MessageDisplay", "message_id": id, "index": 0, "final": last, "delta": delta, "cwd": "/w"}).to_string()
    }

    /// What the screen shows of one message sent in `batches` (each the batch as drawn: the answer's
    /// `displayContent`, else the batch itself), with the counts in `dir`.
    fn screen(dir: &Path, id: &str, batches: &[&str]) -> String {
        let n = batches.len();
        let mut out = String::new();
        for (i, d) in batches.iter().enumerate() {
            match run(&batch(id, d, i + 1 == n), &|_| Some(dir.to_path_buf()), SystemTime::now()) {
                Some(a) => out.push_str(serde_json::from_str::<serde_json::Value>(&a).unwrap()["hookSpecificOutput"]["displayContent"].as_str().unwrap()),
                None => out.push_str(d),
            }
        }
        out
    }

    /// Every fixture line: a FOLD line leaves its batch and is counted, a KEEP line stays as it is.
    #[test]
    fn each_fixture_line_folds_or_stays_as_the_fixture_says() {
        let dir = tmp("fixture");
        for (i, case) in cases().into_iter().enumerate() {
            let id = format!("m{i}");
            match case {
                Case::Fold { ids, line } => {
                    let applies = ids.iter().filter(|(_, v)| *v == fold::Verdict::Applies).count();
                    let want = format!("borg · {} answered ({applies} applies)", ids.len());
                    // A batch before the final one is whole lines.
                    let whole = if line.ends_with('\n') { line.clone() } else { format!("{line}\n") };
                    assert_eq!(screen(&dir, &id, &[&whole, ""]), want, "{line:?}");
                    assert_eq!(screen(&dir, &format!("{id}w"), &[&line]), want, "in the final batch: {line:?}");
                }
                Case::Keep(line) => {
                    let whole = format!("{line}\n");
                    assert_eq!(screen(&dir, &id, &[&whole, ""]), whole, "{line:?}");
                    assert_eq!(screen(&dir, &format!("{id}w"), &[&line]), line, "in the final batch: {line:?}");
                }
                Case::Text { .. } => {}
            }
        }
        assert_eq!(std::fs::read_dir(&dir).map_or(0, Iterator::count), 0, "every final removed its count");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The batches Claude Code sent in the tracer runs, and the other ways a message may come.
    #[test]
    fn a_messages_declarations_become_one_summary_whatever_its_batches() {
        let dir = tmp("batches");
        let decl = ["L0a1b2c3d-17: skip\n", "LVwf_0a1b2c3d-4e5#7: applies\n", "q9f8e7d6c: skip\n"];
        let want = "Checked it.\n\nThe flag flips once.\n\nborg · 3 answered (1 applies)";
        // One declaration per batch, the paragraph break in the first one's batch (a tool turn).
        let one = format!("\n{}", decl[0]);
        assert_eq!(screen(&dir, "a", &["Checked it.\n", "\nThe flag flips once.\n", &one, decl[1], decl[2], ""]), want);
        // The break in a batch of its own, the declarations in one batch.
        let all = decl.concat();
        assert_eq!(screen(&dir, "b", &["Checked it.\n", "\nThe flag flips once.\n", "\n", &all, ""]), want);
        // The whole message in its final batch, its last line without a line end.
        let whole = format!("Checked it.\n\nThe flag flips once.\n\n{}{}{}", decl[0], decl[1], decl[2].trim_end());
        assert_eq!(screen(&dir, "c", &[&whole]), want);
        // Text after the declarations stays, and the summary still ends the message.
        assert_eq!(screen(&dir, "d", &[decl[0], "Thanks.\n", ""]), "Thanks.\nborg · 1 answered (0 applies)");
        assert_eq!(screen(&dir, "e", &[decl[0], "Thanks."]), "Thanks.\nborg · 1 answered (0 applies)");
        // No declaration: no answer at all, whatever the batches.
        for (i, d) in ["Checked it.\n", "\n", "Done."].iter().enumerate() {
            assert_eq!(run(&batch("f", d, i == 2), &|_| Some(dir.clone()), SystemTime::now()), None);
        }
        assert_eq!(std::fs::read_dir(&dir).map_or(0, Iterator::count), 0, "nothing left behind");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A line not ended yet is not judged: `L1: skip` may become `L1: skipped …` in the next batch.
    #[test]
    fn a_line_is_judged_only_once_it_is_whole() {
        assert_eq!(strip("L0a1b2c3d-17: skip", false), (Cow::Borrowed("L0a1b2c3d-17: skip"), Tally::default()));
        assert_eq!(strip("L0a1b2c3d-17: skip", true).1, Tally { answered: 1, applies: 0 });
        assert_eq!(strip("L0a1b2c3d-17: skip\r\nmore\n", false), (Cow::Owned("more\n".to_string()), Tally { answered: 1, applies: 0 }));
        assert!(matches!(strip("prose\n", false).0, Cow::Borrowed(_)), "nothing copied for a batch without one");
    }

    /// Bad input and an off repo: no answer, no file.
    #[test]
    fn anything_it_cannot_read_shows_the_batch_as_it_is() {
        let dir = tmp("bad");
        let on = |_: &str| Some(dir.clone());
        for raw in ["", "not json", "[]", r#"{"delta": "L0a1b2c3d-17: skip\n"}"#, r#"{"message_id": "m", "delta": 3}"#] {
            assert_eq!(run(raw, &on, SystemTime::now()), None, "{raw:?}");
        }
        let decl = batch("m1", "L0a1b2c3d-17: skip\n", false);
        assert_eq!(run(&decl, &|_| None, SystemTime::now()), None, "an off repo");
        for id in ["../x", "a/b", "", "a.b", &"x".repeat(ID_CHARS + 1)] {
            assert_eq!(run(&batch(id, "L0a1b2c3d-17: skip\n", false), &on, SystemTime::now()), None, "{id:?}");
        }
        assert!(!dir.exists(), "nothing written");
        // A count that cannot be written: the declaration stays on screen.
        let blocked = tmp("blocked");
        std::fs::write(&blocked, "a file where the directory would be").unwrap();
        assert_eq!(run(&decl, &|_| Some(blocked.clone()), SystemTime::now()), None);
        let _ = std::fs::remove_file(blocked);
    }

    #[test]
    fn a_missing_or_garbled_count_is_zero() {
        let dir = tmp("garbled");
        std::fs::create_dir_all(&dir).unwrap();
        for (text, want) in [
            ("2 1", Tally { answered: 2, applies: 1 }),
            ("", Tally::default()),
            ("2", Tally::default()),
            ("1 2", Tally::default()),
            ("2 1 0", Tally::default()),
            ("x y", Tally::default()),
            ("-1 0", Tally::default()),
        ] {
            std::fs::write(dir.join("m"), text).unwrap();
            assert_eq!(read_count(&dir.join("m")), want, "{text:?}");
        }
        assert_eq!(read_count(&dir.join("absent")), Tally::default());
        // A garbled count before the final batch: the summary counts what it can read.
        std::fs::write(dir.join("g"), "garbage").unwrap();
        assert_eq!(screen(&dir, "g", &["L0a1b2c3d-17: applies\n"]), "borg · 1 answered (1 applies)");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A message whose final batch never came leaves its count; a later final removes it after a day,
    /// and a fresh one stays.
    #[test]
    fn a_stale_count_is_swept_by_a_later_final_batch() {
        let dir = tmp("stale");
        let on = |_: &str| Some(dir.clone());
        for id in ["lost", "live"] {
            assert!(run(&batch(id, "L0a1b2c3d-17: skip\n", false), &on, SystemTime::now()).is_some(), "{id}: hidden and counted");
        }
        assert_eq!(run(&batch("other", "", true), &on, SystemTime::now()), None, "a final with nothing declared answers nothing");
        assert!(dir.join("lost").exists() && dir.join("live").exists(), "a fresh count stays");
        assert_eq!(run(&batch("other", "", true), &on, SystemTime::now() + STALE + Duration::from_secs(60)), None);
        assert!(!dir.join("lost").exists() && !dir.join("live").exists(), "a day later: swept");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_answer_is_claude_codes_message_display_shape() {
        let dir = tmp("shape");
        let out = run(&batch("m", "L0a1b2c3d-17: skip\n", true), &|_| Some(dir.clone()), SystemTime::now()).unwrap();
        assert_eq!(out, r#"{"hookSpecificOutput":{"hookEventName":"MessageDisplay","displayContent":"borg · 1 answered (0 applies)"}}"#);
        let _ = std::fs::remove_dir_all(dir);
    }
}
