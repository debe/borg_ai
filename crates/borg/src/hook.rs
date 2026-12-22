//! The hook: every harness's events, one canonical, Claude-shaped event each (session_id, cwd, prompt,
//! tool_name, tool_input, error, last_assistant_message, transcript_path, stop_hook_active), answered
//! Claude-shaped (a stop that continues the turn as the harness's `continue_stop` shapes it: the block
//! `{"decision":"block","reason"}`, or on Claude Code 2.1.163 and later, for a text it passes whole, the
//! Stop's `additionalContext`; `hookSpecificOutput` with context at a prompt or tool call); adapters
//! translate both ways (harness/). What differs per harness comes from its [`Harness`]: capabilities
//! (the stop's questions ask for a fenced answer block where `Caps::declaration_fence` says so), the
//! turn's work and the drone's last message, never its name.
//!
//! `main` routes and records presence; [`dispatch`] has one function per event. Hooks always fail open:
//! any error lets the drone continue untouched.

use std::borrow::Cow;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use borg_trace::fingerprint::bash_read_paths;
use serde_json::{Value, json};

use crate::evolution::{self, Features};
use crate::harness::{self, Harness};
use crate::learn::learning;
use crate::{collective, conscience, learn, live, outcome, predict, prefilter};

/// `session`'s state file: in the state directory of the store this thread entered (learn.rs
/// `judge_in`), else `BORG_STATE`'s, else `/tmp/borg`.
pub(crate) fn state_file(session: &str) -> PathBuf {
    let dir = learn::entered_state().or_else(|| std::env::var_os("BORG_STATE").map(PathBuf::from)).unwrap_or_else(|| PathBuf::from("/tmp/borg"));
    let _ = std::fs::create_dir_all(&dir);
    state_file_in(&dir, session)
}

/// `session`'s state file in the state directory `dir` (`state_file`, where the hooks' is).
pub(crate) fn state_file_in(dir: &Path, session: &str) -> PathBuf {
    let safe: String = session.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    dir.join(format!("{safe}.ctx"))
}

/// One line (or several, kept together) at the end of the state file, in one write: a check running in
/// the background appends to the same file, and its lines never land between these.
/// Under the store's write fence (fence.rs): a hook waits for an erase at most `fence::HOOK_WAIT` for
/// all its writes together, then skips the line, as it does on any failed write.
pub(crate) fn append(session: &str, text: &str) {
    let _ = crate::fence::append(&state_file(session), format!("{text}\n").as_bytes());
}

/// What a tool call touched, as text for matching: paths and search patterns.
pub(crate) fn touched(input: &Value, tool: &str) -> String {
    let s = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    match tool {
        "Bash" => {
            let cmd = s("command");
            let paths = bash_read_paths(&cmd);
            if paths.is_empty() { cmd.chars().take(COMMAND_CHARS).collect() } else { paths.join(" ") }
        }
        "Grep" => format!("{} {}", s("pattern"), s("path")),
        "Glob" => s("pattern"),
        _ => {
            let mut t = [s("file_path"), s("notebook_path"), s("path")].join(" ").trim().to_string();
            // An edit of several files (a Codex patch) names the further ones in its `edits`.
            for p in further_files(input) {
                if !t.is_empty() {
                    t.push(' ');
                }
                t.push_str(p);
            }
            t
        }
    }
}

/// A shell command's text kept as its touch when it names no path (`touched`). Guard: bounds one
/// state-file line (a heredoc would otherwise go in whole). borg-trace's `TOUCH_CHARS`, which a replay
/// of this hook mirrors.
const COMMAND_CHARS: usize = borg_trace::dialogue::TOUCH_CHARS;

/// The files an edit names in its `edits` beside its own `file_path` (a Codex patch of several files;
/// Claude's MultiEdit names none there). They reach `.ctx` and `.edits`; presence (`borg top`) shows
/// one file per drone, the edit's own `file_path`.
pub(crate) fn further_files(input: &Value) -> impl Iterator<Item = &str> {
    input.get("edits").and_then(Value::as_array).into_iter().flatten().filter_map(|e| e.get("file_path").and_then(Value::as_str)).filter(|p| !p.is_empty())
}

pub(crate) fn repo_of(cwd: &str) -> String {
    borg_trace::repo_key(cwd).rsplit('/').next().unwrap_or_default().to_string()
}

/// Counts one event of this session in the collective's statistics (stats.rs); `fill` adds details.
fn stat(session: &str, input: &Value, kind: &str, fill: impl FnOnce(&mut crate::stats::Event)) {
    let home = learn::home();
    let mut ev = crate::stats::Event::new(kind, learn::now_ms());
    ev.session = session.into();
    ev.repo = repo_of(input.get("cwd").and_then(Value::as_str).unwrap_or_default());
    // The engineer as presence.rs already resolved it at this hook: no second `git config` call.
    ev.engineer = crate::presence::read(&home, session).map(|p| p.engineer).unwrap_or_default();
    fill(&mut ev);
    crate::stats::record(&home, &ev);
}

/// The engineer's prompts this session (the queen's criterion 3; the state file mixes in touches).
fn prompts_file(session: &str) -> PathBuf {
    state_file(session).with_extension("prompts")
}

/// Where the session works: the repo it runs in and the paths it touched (`where_now` adds the latest
/// prompt). Scopes are judged here only, so a system merely mentioned in a command's text or in an
/// earlier part of the conversation is not a topic.
fn where_file(session: &str) -> PathBuf {
    state_file(session).with_extension("where")
}

/// Where the session works now: the repo and touched paths so far, plus the engineer's latest prompt
/// (an earlier prompt's system is not this turn's work).
fn where_now(session: &str) -> String {
    let paths = std::fs::read_to_string(where_file(session)).unwrap_or_default();
    let latest = std::fs::read_to_string(state_file(session).with_extension("lastprompt")).unwrap_or_default();
    format!("{paths}\n{latest}")
}

fn note_where(session: &str, text: &str) {
    if text.trim().is_empty() {
        return;
    }
    let _ = crate::fence::append(&where_file(session), format!("{text}\n").as_bytes());
}

fn task_file(session: &str) -> PathBuf {
    state_file(session).with_extension("task")
}

/// A tool call refused without words, waiting for the engineer's next prompt (their reason).
/// Pending only while the drone waits: a later successful tool call or the session's end clears it,
/// because omp lets the model carry on after a denial and the next prompt may be about anything.
fn denied_file(session: &str) -> PathBuf {
    state_file(session).with_extension("denied")
}

/// A correcting prompt becomes an episode (task, the drone's last proposal, the correction), or under
/// the model gate a candidate ([`pushback`]); so does the first prompt after a wordless tool denial. Any
/// other prompt becomes the session's task.
fn capture_prompt(h: &dyn Harness, session: &str, input: &Value, prompt: &str) {
    if !learning() {
        return;
    }
    let task = std::fs::read_to_string(task_file(session)).unwrap_or_default();
    if let Ok(tool) = std::fs::read_to_string(denied_file(session)) {
        let _ = std::fs::remove_file(denied_file(session));
        let said = prompt.trim();
        if said.len() > 3 && !said.starts_with('<') {
            record(session, input, task, proposal(h, input), Some(tool), said.chars().take(learn::EXCERPT_CHARS).collect());
            return;
        }
    }
    let correction = learn::is_correction(prompt) && !task.is_empty();
    if !correction {
        let _ = crate::fence::write(&task_file(session), learn::head_chars(prompt, learn::TASK_CHARS));
    }
    pushback(h, session, input, prompt, task, correction);
}

/// A prompt after a task, by the gate (`learn::gate`): an episode when the regex calls it a correction,
/// or a candidate the model judges later, for a harness whose transcript replay does not read prompts
/// (the others' come from the turn-end sweep, without a transcript read here).
fn pushback(h: &dyn Harness, session: &str, input: &Value, prompt: &str, task: String, correction: bool) {
    match learn::gate() {
        learn::Gate::Regex if correction => record(session, input, task, proposal(h, input), None, learn::head_chars(prompt, learn::EXCERPT_CHARS).to_owned()),
        learn::Gate::Model if !task.is_empty() && !crate::assimilate::replays_prompts(h) && crate::assimilate::human_prompt(prompt.trim()) => {
            record_candidate(session, input, task, proposal(h, input), learn::head_chars(prompt, learn::EXCERPT_CHARS).to_owned());
        }
        learn::Gate::Regex | learn::Gate::Model => {}
    }
}

/// A veto said in the session (veto.rs): its episode, the shown lessons' credit and its stat. A pending
/// wordless denial is answered by it, so it never becomes a correction later.
fn veto(h: &dyn Harness, session: &str, input: &Value, reason: &str) {
    let _ = std::fs::remove_file(denied_file(session));
    let cwd = input.get("cwd").and_then(Value::as_str).unwrap_or_default();
    let task = std::fs::read_to_string(task_file(session)).unwrap_or_default();
    let said = crate::veto::Said {
        session,
        repo: &repo_of(cwd),
        engineer: &learn::engineer(cwd),
        task: &task,
        agent: &proposal(h, input),
        reason,
        ms: learn::now_ms(),
        via: "prompt",
    };
    if let Ok(v) = crate::veto::record(&learn::home(), &said) {
        append(session, &format!("#borg-episode {}", v.episode));
    }
}

/// A rejected tool call or plan that carries the engineer's words becomes an episode; a wordless
/// denial waits for the next prompt (`capture_prompt`).
fn capture_rejection(h: &dyn Harness, session: &str, input: &Value) {
    if !learning() {
        return;
    }
    let error = input.get("error").and_then(Value::as_str).unwrap_or_default();
    let tool = format!(
        "{} {}",
        input.get("tool_name").and_then(Value::as_str).unwrap_or_default(),
        input.get("tool_input").map(|v| v.to_string()).unwrap_or_default().chars().take(learn::EXCERPT_CHARS).collect::<String>()
    );
    let Some(said) = learn::rejection(error) else {
        if learn::denied(error) {
            let _ = crate::fence::write(&denied_file(session), tool);
        }
        return;
    };
    let task = std::fs::read_to_string(task_file(session)).unwrap_or_default();
    record(session, input, task, proposal(h, input), Some(tool), said);
}

/// The drone's last proposal, its last `learn::PROPOSAL_CHARS` characters (`harness::last_message`: the
/// adapter's, else the transcript's).
fn proposal(h: &dyn Harness, input: &Value) -> String {
    let t = full_proposal(h, input);
    t.chars().rev().take(learn::PROPOSAL_CHARS).collect::<Vec<_>>().into_iter().rev().collect()
}

/// The drone's whole last proposal (`proposal` keeps its end): the reasoning note
/// redacts it before it cuts (notes.rs).
fn full_proposal(h: &dyn Harness, input: &Value) -> String {
    harness::last_message(h.caps(), input)
}

fn record(session: &str, input: &Value, task: String, agent: String, rejected_tool: Option<String>, correction: String) {
    let e = episode(session, input, task, agent, rejected_tool, correction);
    let _ = learn::record_episode(&e);
    append(session, &format!("#borg-episode {}", e.id));
}

/// A prompt after a proposal under `Gate::Model`, for a harness whose transcript replay does not
/// capture prompts: a pending candidate (learn/candidates.rs) that `borg learn` judges, appended
/// without dedupe as `record` does.
fn record_candidate(session: &str, input: &Value, task: String, agent: String, correction: String) {
    let mut e = episode(session, input, task, agent, None, correction);
    e.kind = learn::candidates::KIND.into();
    let _ = learn::candidates::record(&learn::home(), &e); // fails open, as the episode append does
    append(session, &format!("#borg-candidate {}", e.id));
}

fn episode(session: &str, input: &Value, task: String, agent: String, rejected_tool: Option<String>, correction: String) -> learn::Episode {
    let ms = learn::now_ms();
    let cwd = input.get("cwd").and_then(Value::as_str).unwrap_or_default();
    learn::Episode {
        id: learn::transcript_id(session, "", ms),
        ms,
        repo: repo_of(cwd),
        session: session.into(),
        task,
        agent,
        rejected_tool,
        correction,
        engineer: learn::engineer(cwd),
        ..learn::Episode::default()
    }
}

/// The lessons the conscience reads (BORG_CONSCIENCE, the BORG_BEFORE cut-off) as `session` sees them:
/// weighted by their memory with this session's usefulness sample (memory.rs), without the ones it may
/// not deliver here (systems, reach, absorbed). Every hook path that hands lessons to a drone reads them
/// here.
fn lessons(session: &str) -> Vec<conscience::Challenge> {
    loaded(session).0
}

/// Every lesson the judge gives a verdict on: `all` and the absorbed ones withheld from it (`loaded`).
/// A delivery made before its lesson was absorbed is evidence about the lesson, not a delivery, so the
/// judge still sees it (`Work::judged`).
fn judged(all: &[conscience::Challenge], withheld: Vec<conscience::Challenge>) -> std::borrow::Cow<'_, [conscience::Challenge]> {
    if withheld.is_empty() { all.into() } else { all.iter().cloned().chain(withheld).collect::<Vec<_>>().into() }
}

/// `lessons`, and the lessons the absorbed filter withheld from it (absorb.rs `withhold`).
fn loaded(session: &str) -> (Vec<conscience::Challenge>, Vec<conscience::Challenge>) {
    let before = std::env::var("BORG_BEFORE").ok().and_then(|v| v.parse().ok());
    // The routed collective's lessons and this engineer's personal ones of it (reach.rs), nothing else.
    let mut all = conscience::load_store_for(&lessons_path(), before, Some(session));
    // The system gate (systems.rs): where the repo says which system this is, lessons scoped to other
    // systems score 0, however much the conversation names them.
    let where_text = std::fs::read_to_string(where_file(session)).unwrap_or_default();
    let repos = crate::systems::work_repos(&where_text);
    if crate::systems::on() {
        crate::systems::gate(&mut all, &repos);
    }
    // Reach (reach.rs): a tombstone is never delivered, a repo convention only in its repo.
    all.retain(|c| crate::reach::deliverable(c, &repos));
    // Absorbed (absorb.rs): held outside Borg now, so delivered on no path; every path reads this list.
    let withheld = crate::absorb::withhold_beside(&lessons_path(), &mut all, before);
    (all, withheld)
}

/// The lessons file the conscience reads: BORG_CONSCIENCE, default $BORG_HOME/lessons.jsonl.
fn lessons_path() -> PathBuf {
    std::env::var_os("BORG_CONSCIENCE").map(PathBuf::from).unwrap_or_else(|| learn::home().join("lessons.jsonl"))
}

/// What the drone did, for R1 (`pending`, `early_acted`): one line per Edit/Write/MultiEdit/NotebookEdit
/// (path and the start of the new text); at each Stop block the blocked message and `#borg-asked <ids>`;
/// the drone's answer at the turn end after it (`#borg-answer <message>`); `#borg-early <ids>` per early
/// delivery. Kept out of the state file so the drone's code never feeds the conscience's matching.
fn edits_file(session: &str) -> PathBuf {
    state_file(session).with_extension("edits")
}

/// What Borg cost this session (R3b), one line per delivery: `block questions=N chars=M` for a Stop
/// block (an extra round), `free event=E lessons=N chars=M` for context on a hook that forces no round.
/// `borg status` sums them (prefilter.rs `tally`).
fn cost_file(session: &str) -> PathBuf {
    state_file(session).with_extension("cost")
}

/// BORG_STOP_GATE=edits: one line per tool call this turn that changed state (prefilter.rs `changes`);
/// the Stop removes it.
fn changes_file(session: &str) -> PathBuf {
    state_file(session).with_extension("changes")
}

fn log_cost(session: &str, line: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(cost_file(session)) {
        let _ = writeln!(f, "{line}");
    }
}

/// Lessons delivered early (`#borg-early` markers in the .edits file, and graded lessons handed over free,
/// `#borg-queued`) that the drone acted on since: its work after the delivery brings in the lesson's words
/// (memory.rs `resolve`, `final_msg` included). Stop leaves them alone; an early lesson not acted on can
/// still be asked at Stop. A later delivery's own work line (`WORK`: a free delivery's, a placebo's; a live
/// ask's before 0.7.6) is neither: it is the work before that delivery, written whatever its route, so how
/// a later lesson was routed never decides whether this one was acted on.
fn early_acted(session: &str, all: &[conscience::Challenge], final_msg: &str, upto: Option<usize>) -> std::collections::HashSet<String> {
    let edits = edits_upto(session, upto);
    let state = std::fs::read_to_string(state_file(session)).unwrap_or_default();
    acted_since(&state, &edits, all, final_msg)
}

/// `early_acted` of a session's state file and .edits lines, in one pass over each: O(session + deliveries
/// × their lessons' question words), where reading each delivery's before and after whole is O(deliveries ×
/// session), seconds in a long session.
///
/// Per delivery `resolve` reads the text before it (the state file up to the delivery's line, at `cut`,
/// where `{line}\n` first appears, and every .edits line before it) and the work after it (the later
/// .edits lines that are no `#borg-` bookkeeping, and the final message). Tokens never span a line break,
/// so for the delivery at .edits line `p` a lesson's distinctive question word is new exactly when it
/// occurs in a later work line or the final message, its first word in the state file starts at or after
/// `cut`, and its first .edits line is not before `p`. The index keeps those four facts per question word
/// of the lessons delivered, nothing per other word.
fn acted_since(state: &str, edits: &str, all: &[conscience::Challenge], final_msg: &str) -> std::collections::HashSet<String> {
    use std::collections::{HashMap, HashSet};
    let lines: Vec<&str> = edits.lines().filter(|l| !l.starts_with(WORK)).collect();
    let deliveries: Vec<(usize, &str, &str)> = lines
        .iter()
        .enumerate()
        .filter_map(|(p, l)| l.strip_prefix("#borg-early ").or_else(|| l.strip_prefix("#borg-queued ")).map(|list| (p, *l, list)))
        .collect();
    let mut out = HashSet::new();
    if deliveries.is_empty() {
        return out;
    }
    let words = crate::memory::Distinctive::new(all);
    // Each delivery's lessons (indices into `all`), each lesson's question words as slots of the index.
    let mut slot: HashMap<String, usize> = HashMap::new();
    let mut asked_words: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut asked: Vec<Vec<usize>> = Vec::with_capacity(deliveries.len());
    for (_, _, list) in &deliveries {
        let ids: HashSet<&str> = ids_in(list).collect();
        let these: Vec<usize> = all.iter().enumerate().filter(|(_, c)| ids.contains(c.id.as_str())).map(|(k, _)| k).collect();
        for k in &these {
            asked_words.entry(*k).or_insert_with(|| {
                words
                    .words(&all[*k].question)
                    .into_iter()
                    .map(|w| {
                        let n = slot.len();
                        *slot.entry(w).or_insert(n)
                    })
                    .collect()
            });
        }
        asked.push(these);
    }
    let n = slot.len();
    // Per slot: its first word's byte in the state file, its first .edits line, its last work line, and
    // whether the final message has it.
    let (mut first_byte, mut first_line, mut last_work, mut in_final) = (vec![usize::MAX; n], vec![usize::MAX; n], vec![None; n], vec![false; n]);
    conscience::tokens_at(state, |at, t| {
        if let Some(s) = slot.get(t) {
            first_byte[*s] = first_byte[*s].min(at);
        }
    });
    for (q, l) in lines.iter().enumerate() {
        let work = !l.starts_with("#borg-");
        conscience::tokens_at(l, |_, t| {
            if let Some(s) = slot.get(t) {
                first_line[*s] = first_line[*s].min(q);
                if work {
                    last_work[*s] = Some(q);
                }
            }
        });
    }
    conscience::tokens_at(final_msg, |_, t| {
        if let Some(s) = slot.get(t) {
            in_final[*s] = true;
        }
    });
    // Where each delivery line first appears in the state file followed by a line end (`str::find` of
    // `{line}\n`). Every such place starts with a marker, which cannot overlap itself, so one pass over
    // the markers' places finds them all.
    let mut cut: HashMap<&str, usize> = HashMap::new();
    for marker in ["#borg-early ", "#borg-queued "] {
        for (at, _) in state.match_indices(marker) {
            if let Some(end) = state[at..].find('\n') {
                cut.entry(&state[at..at + end]).or_insert(at);
            }
        }
    }
    let lower = final_msg.to_lowercase();
    let mut declared: HashMap<usize, Option<bool>> = HashMap::new();
    for ((p, l, _), these) in deliveries.iter().zip(&asked) {
        let i = cut.get(l).copied().unwrap_or(state.len());
        let new = |s: &&usize| (last_work[**s].is_some_and(|q| q > *p) || in_final[**s]) && first_byte[**s] >= i && first_line[**s] >= *p;
        for k in these {
            let c = &all[*k];
            let applies = match *declared.entry(*k).or_insert_with(|| crate::memory::declared(&lower, &c.id.to_lowercase())) {
                Some(v) => v,
                None => asked_words[k].iter().filter(new).count() >= crate::memory::NOVEL_WORDS,
            };
            if applies {
                out.insert(c.id.clone());
            }
        }
    }
    out
}

/// The .edits file up to its length `upto` (a detached check's stop, check_async.rs `Job::edits`): the
/// turn it judges and the deliveries before it, never the next turn's lines; all of it for None.
fn edits_upto(session: &str, upto: Option<usize>) -> String {
    let mut edits = std::fs::read_to_string(edits_file(session)).unwrap_or_default();
    if let Some(n) = upto.filter(|n| edits.is_char_boundary(*n)) {
        edits.truncate(n);
    }
    edits
}

/// Done in this session: asked as a question (at a stop, or live before 0.7.6), or handed over (early,
/// free) and acted on since (`early_acted`, its `acted`). The one definition a stop's pool leaves out: a
/// lesson handed over but not acted on may be graded again, and when its grade asks it the question
/// reaches the drone.
fn done_in<'a>(state: &'a str, acted: &std::collections::HashSet<String>) -> std::collections::HashSet<&'a str> {
    let mut done = listed(state, "#borg-asked ");
    done.extend(listed(state, "#borg-early ").into_iter().chain(listed(state, "#borg-queued ")).filter(|i| acted.contains(*i)));
    done
}

/// The lessons an earlier graded check of the session applied (its `#borg-graded` lines, `graded_line`):
/// in play for the pool log (pools.rs `IN_PLAY`).
fn applied_in(state: &str) -> impl Iterator<Item = &str> {
    state.lines().filter_map(|l| l.strip_prefix("#borg-graded n=")).flat_map(|l| l.split_once(' ').map_or("", |(_, items)| items).split(',')).filter_map(
        |item| {
            let id = item.rsplitn(3, ':').nth(2).unwrap_or_default();
            (!id.is_empty()).then_some(id)
        },
    )
}

/// Asked or handed over in this session, acted on or not: free context comes once per session, so
/// none of these goes free again (`queued`, `early`), done or not.
pub(crate) fn had_in(state: &str) -> std::collections::HashSet<&str> {
    let mut had = listed(state, "#borg-asked ");
    had.extend(listed(state, "#borg-early "));
    had.extend(listed(state, "#borg-queued "));
    had
}

/// The .edits line before a free delivery's or a placebo's markers (a live ask's before 0.7.6): the work so far
/// (`work_so_far`), the evidence `pending` reads before it as a question's blocked message. Not work
/// itself: `early_acted` and a judge's "work since" skip it, as every `#borg-` line, so an earlier
/// delivery's evidence never depends on how a later lesson was routed (`note_work`).
const WORK: &str = "#borg-work ";

/// An edit tool's paths (every file it names, so the cut never drops one) and the start of its new
/// text, on one line; None for other tools.
pub(crate) fn edit_text(tool: &str, input: &Value) -> Option<String> {
    if !["edit", "write", "multiedit", "notebookedit"].contains(&tool.to_ascii_lowercase().as_str()) {
        return None;
    }
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let mut text = [s(input, "file_path"), s(input, "notebook_path")].join(" ");
    for p in further_files(input) {
        text.push(' ');
        text.push_str(p);
    }
    for k in ["new_string", "content", "new_source"] {
        text.push(' ');
        text.push_str(&s(input, k));
    }
    for e in input.get("edits").and_then(Value::as_array).into_iter().flatten() {
        text.push(' ');
        text.push_str(&s(e, "new_string"));
    }
    Some(text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(EDIT_CHARS).collect())
}

/// An edit's line in the `.edits` and turn files (`edit_text`): its paths and the start of its new text.
/// Guard: bounds one evidence line (a whole written file would otherwise go in).
const EDIT_CHARS: usize = 600;

/// The longest drone message one evidence line of the `.edits` file keeps: the blocked message before
/// a question, the work so far before a free delivery, the answer after a block (`pending`).
/// Guard: bounds a line of a file every judge call reads; at least what the judge reads after a
/// delivery (`predict::JUDGE_PART` three times), so the cut never takes evidence the judge would see.
/// Not a context budget: none of it is injected into the drone.
const EVIDENCE_CHARS: usize = 4000;
const _: () = assert!(EVIDENCE_CHARS >= 3 * predict::JUDGE_PART);

/// `text` on one line, at most `n` characters.
pub(crate) fn one_line(text: &str, n: usize) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(n).collect()
}

/// R1: the first turn end after a Stop block is the drone's answer to it. Its message (with any
/// `<id>: applies|skip`) goes to the .edits file as `#borg-answer`: evidence for the judge (`pending`),
/// never a label by itself.
fn note_answer(h: &dyn Harness, session: &str, input: &Value) {
    let edits = std::fs::read_to_string(edits_file(session)).unwrap_or_default();
    let lines: Vec<&str> = edits.lines().collect();
    let Some(i) = lines.iter().rposition(|l| l.starts_with("#borg-asked ")) else { return };
    if lines[i + 1..].iter().any(|l| l.starts_with("#borg-answer ")) {
        return;
    }
    let _ = crate::fence::append(&edits_file(session), format!("#borg-answer {}\n", one_line(&full_proposal(h, input), EVIDENCE_CHARS)).as_bytes());
}

/// Pending lessons sent to a check's judge per call at most (the most recently delivered). Guard: bounds
/// one check's judge section, whatever a session delivered, so the stop's latency stays bounded; derived
/// from one full block (conscience.rs `CAP`), whose lessons share their evidence in the prompt. A lesson
/// it leaves out is logged (`#borg-unjudged <ids> why=slots`), so its hit rate is measured, and is judged
/// at the session's end at the latest, which has no slots (`judge_session`).
const MAX_PENDING: usize = conscience::CAP;
/// A lesson whose verdicts stay pending (unclear, missing) is sent to a check's judge this often at
/// most; after that it waits for the session-end judge (`judge_session`), which judges it once more
/// whatever its tries, then for `borg learn` to settle it as `asked_not_corrected` (censored, reason
/// `tries`). Guard: a lesson the judge never settles would otherwise ride on every later call. A failed
/// call is no try: its lessons stay pending as they were (`#borg-unjudged … why=failed`).
const MAX_JUDGE_TRIES: usize = 2;

/// The session-end judge's prompt budget (`end_budget`) before any evidence of the judge's effective
/// length: characters of a batch's whole prompt (`predict::judge_prompt`). Baseline (0.7.6
/// pre-registration, 2026-11-01): 0.7.5's 24,000 characters of work and its 40 lessons at
/// `predict::JUDGE_PART` (1,200) each. Not the largest prompt 0.7.5's one session-end call could send:
/// with every lesson's full evidence (1,200 before, 3,600 after, its question and consequence) that was
/// about 220,000; the pre-registered value is kept, well below it, so batching never asks more of the
/// judge than 0.7.5 could before the measured effective length says it may.
pub(crate) const END_START_BUDGET: usize = 72_000;

/// A session-end batch's lessons (`predict::judge_section`) take at most 1/this of its budget; the
/// session's work gets the rest (`batches`). Guard: the work, every lesson's evidence, is never crowded
/// out by the lessons beside it.
const END_LESSONS_SHARE: usize = 2;

/// The session-end judge's budget for one pass (`end_budget`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct EndBudget {
    /// Characters a batch's whole prompt may take (`predict::judge_prompt`).
    pub chars: usize,
    /// When the pass drew whether to explore a larger budget: the chance it explored and whether it
    /// did (the cost line's `psi=` and `explore=`).
    pub draw: Option<(f64, bool)>,
}

/// The session-end judge's prompt budget for this pass, for the judge `model` (`judge_model`): its
/// measured effective length from the store's judge cost lines (judge_length.rs `length`, the `.cost`
/// files of `state`), or, with the chance `psi` the estimate gives while the step above it is open, that
/// step, drawn from `seed` and logged (`draw`). `BORG_END_BUDGET=<chars>` pins it (an evaluation switch:
/// no estimate, no draw).
pub(crate) fn end_budget(state: &std::path::Path, model: &str, seed: &str) -> EndBudget {
    if let Some(pinned) = std::env::var("BORG_END_BUDGET").ok().and_then(|v| v.trim().parse::<usize>().ok()).filter(|n| *n > 0) {
        return EndBudget { chars: pinned, draw: None };
    }
    let len = crate::judge_length::length(state, model);
    let mut h = blake3::Hasher::new();
    h.update(b"borg-end-explore-v1\0");
    h.update(seed.as_bytes());
    let bytes: [u8; 8] = h.finalize().as_bytes()[..8].try_into().unwrap_or_default();
    let u = crate::memory::Rng::new(u64::from_le_bytes(bytes)).unit();
    match len.explore {
        Some(up) if u < len.psi => EndBudget { chars: up, draw: Some((len.psi, true)) },
        _ => EndBudget { chars: len.chars, draw: Some((len.psi, false)) },
    }
}

/// The judge's model as cost lines name it (`model=`): the first runner `spec` picks and the model it
/// asks (runner.rs `Choice::label`); empty when none.
pub(crate) fn judge_model(spec: &str) -> String {
    crate::runner::choose(Some(spec)).first().map(crate::runner::Choice::label).unwrap_or_default()
}

/// How a session-end batch cuts a part of the session's work longer than its share of the budget
/// (`BORG_END_WORK`): its newest characters (`newest`, 0.7.5's), from the batch's earliest delivery on
/// (`after`), or half right after that delivery and half the end (`ends`). A part without delivery
/// markers (the agent's messages) keeps its newest characters under each. Which one reads more verdicts
/// out of a long session was the 0.7.6 backtest's question (docs/evidence.md, Lesson selection, 0.7.6
/// pre-registration): `ends` answered the most on lessons delivered long before the end (196 of 196,
/// `newest` 195, `after` 192), so it is the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cut {
    Newest,
    After,
    Ends,
}

impl Cut {
    /// `BORG_END_WORK`, else `ends`; an unknown word is the default too.
    fn from_env() -> Cut {
        match std::env::var("BORG_END_WORK").unwrap_or_default().trim().to_ascii_lowercase().as_str() {
            "newest" => Cut::Newest,
            "after" => Cut::After,
            _ => Cut::Ends,
        }
    }

    /// Its word on the cost line (`cut=`).
    fn word(self) -> &'static str {
        match self {
            Cut::Newest => "newest",
            Cut::After => "after",
            Cut::Ends => "ends",
        }
    }

    /// `n` of `text`'s characters (`n` < its length), `at` the batch's earliest delivery in it (none:
    /// the newest), each cut marked `…`. `after`: from `at` on, its start first, or the newest `n` when
    /// what follows `at` is shorter; `ends`: half from `at`, half the end, or `after`'s when the two meet.
    fn window(self, text: &[char], n: usize, at: Option<usize>) -> String {
        let all = text.len();
        let s = |r: std::ops::Range<usize>| text[r].iter().collect::<String>();
        let mark = |cut: bool| if cut { "…" } else { "" };
        let at = at.map(|a| a.min(all));
        match (self, at) {
            (Cut::After, Some(a)) => {
                let start = a.min(all - n);
                format!("{}{}{}", mark(start > 0), s(start..start + n), mark(start + n < all))
            }
            (Cut::Ends, Some(a)) if a + n / 2 < all - (n - n / 2) => format!("{}{}…{}", mark(a > 0), s(a..a + n / 2), s(all - (n - n / 2)..all)),
            (Cut::Ends, Some(_)) => Cut::After.window(text, n, at),
            _ => format!("…{}", s(all - n..all)),
        }
    }
}

/// How long one session-end judge call (`judge_session`) may take: a learn-side call's limit
/// (`BORG_LEARN_TIMEOUT_S`), at most twice the check's (`BORG_PREDICT_TIMEOUT_S`). Derived: the session
/// lock it holds reads stale after twice the check's limit plus a slack (live.rs `stale_ms`); the
/// pass renews the lock before each call (live.rs `Guard::renew`), so a stop of a session resumed
/// meanwhile never takes the lock over and judges the same deliveries again.
fn end_timeout() -> std::time::Duration {
    learn::learn_timeout().min(predict::timeout().saturating_mul(2))
}

/// After a session-end judge call, in the state file: `#borg-end-judged <ids>`, the lessons it was
/// shown. Their latest deliveries are settled by it whatever it said (`pending`), so neither a later
/// check nor a second session-end pass judges them again; one it left pending settles at `borg learn`
/// as having used its tries (`unjudged`). A later delivery of the lesson opens it again.
const END_JUDGED: &str = "#borg-end-judged ";

/// When a judge call runs (`pending`), which decides what it judges: a turn end (a stop's check) or the
/// session's end (`judge_session`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum When {
    Stop,
    End,
}

/// The markers of a delivery of lessons to the drone, in the state and .edits files: asked at a Stop
/// (`#borg-asked`; live, before 0.7.6, with a `#borg-live` line after it), delivered early, handed over
/// free (`#borg-queued`); and a placebo (`#borg-placebo`), never shown but judged as a free delivery is.
/// Each ends in ` @<check>`, the check that routed its lessons (select.rs `check_id`), once checks had ids.
const DELIVERED: [&str; 4] = ["#borg-asked ", "#borg-early ", "#borg-queued ", "#borg-placebo "];

/// Right after a stop's `#borg-asked` line: `#borg-routed <id>=<check>,…`, the lessons of the block
/// another check routed (a live check's ask still waiting at the stop, before 0.7.6), where the block's
/// own tag is the stop's check. Read, no longer written.
const ROUTED: &str = "#borg-routed ";

/// Whether `line` is part of a delivery's markers (`DELIVERED`, `#borg-live`, `ROUTED`): one delivery
/// writes its work line once, then a marker per routing check.
fn is_marker(line: &str) -> bool {
    DELIVERED.iter().any(|m| line.starts_with(m)) || line.starts_with("#borg-live ") || line.starts_with(ROUTED)
}

/// Whether the judge sees question `lesson` of `check` without the drone's `<id>: applies|skip`: a
/// fair coin from blake3 over both, so a retry strips alike and a replay knows it (outcome.rs
/// `stripped`; a test predicts a judge prompt by it). Method: a random half, to measure what the
/// declaration adds to a verdict.
#[must_use]
pub fn stripped(check: &str, lesson: &str) -> bool {
    let mut h = blake3::Hasher::new();
    h.update(b"borg-strip-v1\0");
    h.update(format!("{check}\0{lesson}").as_bytes());
    h.finalize().as_bytes()[0] & 1 == 1
}

/// Of the lessons delivered in a session's state file `state`, since each one's latest delivery: how many
/// verdicts it had (its tries) and whether one settled it (a label other than pending, or a session-end
/// judge's `END_JUDGED`). A delivery opens its lesson again.
fn verdicts_in(state: &str) -> (std::collections::HashMap<&str, usize>, std::collections::HashSet<&str>) {
    let mut tries: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    let mut settled = std::collections::HashSet::new();
    for l in state.lines() {
        if let Some(l) = l.strip_prefix("#borg-judged ") {
            let (id, label) = l.split_once('=').unwrap_or((l, ""));
            *tries.entry(id).or_default() += 1;
            if label.trim() != "pending" {
                settled.insert(id);
            }
        } else if let Some(list) = l.strip_prefix(END_JUDGED) {
            settled.extend(ids_in(list));
        } else if let Some(list) = DELIVERED.iter().find_map(|m| l.strip_prefix(m)) {
            for id in ids_in(list) {
                tries.remove(id);
                settled.remove(id);
            }
        }
    }
    (tries, settled)
}

/// The lessons of `state` whose latest delivery no verdict settled yet: what a session-end judge
/// (`judge_session`) judges, all of them.
fn open_in(state: &str) -> std::collections::HashSet<&str> {
    let (_, settled) = verdicts_in(state);
    let mut open: std::collections::HashSet<&str> = DELIVERED.iter().flat_map(|m| listed(state, m)).collect();
    open.retain(|id| !settled.contains(id));
    open
}

/// What one judge call takes (`pending`): the pending lessons with their evidence, whether a question
/// is among them, and the ids the call has no slot for (`MAX_PENDING`; none at the session's end).
struct Judging<'a> {
    pending: Vec<predict::Pending<'a>>,
    question: bool,
    crowded: Vec<String>,
}

/// R1: lessons delivered earlier in this session (asked at a Stop, or live before 0.7.6, delivered early,
/// handed over free, or a placebo) that have no verdict yet, with the evidence for the consequence model
/// (predict.rs `Pending`), the same for every route (judge v2): the work before the delivery (at a Stop the
/// blocked message, before a free delivery or a placebo the work so far), and after it "work since" (a
/// question's answer, then the drone's edits and later messages) and this turn's message (`final_msg`),
/// each capped by `predict::JUDGE_PART`. A random half of the questions (`stripped`) lose the drone's
/// declaration from all of the call's evidence: their own, every sibling's, and this turn's message, which
/// may be the answer itself (`check` takes it out of the work the call shows too). `#borg-judged
/// <id>=<label>` lines in the state file record verdicts, each for the lesson's latest delivery before it:
/// a lesson delivered early, judged, then asked at a Stop is judged again on the question. A delivery still
/// open after a stop's call (or at a stop that makes none) waits for a later stop, and at the latest for
/// the session-end judge (`judge_session`). Of the `MAX_PENDING` slots, questions take theirs first (the
/// newest), free deliveries what is left: a free hand-over never pushes a question out of its judge. At the
/// session's end (`When::End`) nothing is held, a lesson's tries do not bar it (`MAX_JUDGE_TRIES`) and
/// there are no slots: every open delivery is judged, in batches (`batches`), in delivery order (the order
/// of the result). A lesson a session-end judge was shown (`END_JUDGED`) is settled for every later call.
/// `judging`: this call's check, the coin's seed for a delivery from before checks had ids.
fn pending<'a>(session: &str, state: &str, all: &'a [conscience::Challenge], final_msg: &str, when: When, judging: &str) -> Judging<'a> {
    pending_upto(session, state, all, final_msg, when, judging, None)
}

/// `pending` with the .edits file read up to `edits` (`edits_upto`): a detached check's, as at its stop.
fn pending_upto<'a>(
    session: &str,
    state: &str,
    all: &'a [conscience::Challenge],
    final_msg: &str,
    when: When,
    judging: &str,
    edits: Option<usize>,
) -> Judging<'a> {
    let (tries, settled) = verdicts_in(state);
    let edits = edits_upto(session, edits);
    let lines: Vec<&str> = edits.lines().collect();
    let part = predict::JUDGE_PART;
    /// One delivery's evidence, unclipped, and its fresh lessons: (id, routing check, stripped).
    struct Delivery<'l> {
        channel: &'static str,
        /// A question (`#borg-asked`), not a free delivery or a placebo.
        question: bool,
        before: &'l str,
        answers: Vec<&'l str>,
        work: Vec<&'l str>,
        fresh: Vec<(&'l str, &'l str, bool)>,
    }
    let mut deliveries: Vec<Delivery> = Vec::new();
    for (p, l) in lines.iter().enumerate() {
        let Some((marker, list)) = DELIVERED.iter().find_map(|m| l.strip_prefix(m).map(|rest| (*m, rest))) else { continue };
        let question = marker == "#borg-asked ";
        let later = &lines[p + 1..];
        let channel = match marker {
            "#borg-asked " if later.first().is_some_and(|n| n.starts_with("#borg-live ")) => "live",
            "#borg-asked " => "stop",
            "#borg-early " => "early",
            "#borg-queued " => "queued",
            _ => outcome::PLACEBO,
        };
        let (list, tag) = tagged(list);
        // The work before: the line before this delivery's markers, a delivery's own work line (`WORK`)
        // read as its text; nothing when that is another bookkeeping line.
        let before = match lines[..p].iter().rev().find(|b| !is_marker(b)) {
            Some(b) if b.starts_with(WORK) => &b[WORK.len()..],
            Some(b) if !b.starts_with("#borg-") => b,
            _ => "",
        };
        let routed: std::collections::HashMap<&str, &str> =
            later.first().and_then(|n| n.strip_prefix(ROUTED)).into_iter().flat_map(|r| r.split(',')).filter_map(|it| it.split_once('=')).collect();
        let fresh: Vec<&str> = list
            .split(',')
            .map(str::trim)
            .filter(|i| !i.is_empty() && !settled.contains(i) && (when == When::End || tries.get(i).copied().unwrap_or(0) < MAX_JUDGE_TRIES))
            .filter(|i| all.iter().any(|c| c.id == *i))
            .collect();
        // A delivery without a fresh lesson adds nothing: skipped before its evidence is gathered, the call
        // is O(open deliveries × session), not O(every delivery × session).
        if fresh.is_empty() {
            continue;
        }
        let check_of = |id: &str| routed.get(id).copied().or(tag).unwrap_or_default();
        let fresh =
            fresh.into_iter().map(|id| (id, check_of(id), question && stripped(if check_of(id).is_empty() { judging } else { check_of(id) }, id))).collect();
        let answers: Vec<&str> = if question { later.iter().filter_map(|l| l.strip_prefix("#borg-answer ")).collect() } else { Vec::new() };
        let work: Vec<&str> = later.iter().copied().filter(|l| !l.starts_with("#borg-")).collect();
        deliveries.push(Delivery { channel, question, before, answers, work, fresh });
    }
    // Every stripped question's declaration leaves all of this call's evidence before any cut could halve
    // one: its own, a sibling's (a later blocked message may hold the answer) and this turn's message.
    let strip: Vec<&str> = deliveries.iter().flat_map(|d| &d.fresh).filter(|f| f.2).map(|f| f.0).collect();
    let blind = |text: &str| strip.iter().fold(text.to_string(), |t, id| crate::memory::strip_declaration(&t, id));
    let turn = predict::clip(&one_line(&blind(final_msg), part + 1), part);
    // Each with whether it was a question.
    let mut out: Vec<(predict::Pending, bool)> = Vec::new();
    for d in deliveries {
        // One "after" for the whole delivery, so lessons delivered together share it.
        let answer = blind(&d.answers.join(" "));
        let said = answer.to_lowercase();
        let since: Vec<&str> = std::iter::once(answer.as_str()).filter(|a| !a.is_empty()).chain(d.work.iter().copied()).collect();
        let after = format!("work since: {}\nthis turn: {turn}", predict::clip(&blind(&since.join(" | ")), 2 * part));
        let before = blind(d.before);
        for (id, check, stripped) in d.fresh {
            let Some(c) = all.iter().find(|c| c.id == id) else { continue };
            // A later delivery of the same lesson is the one judged: its evidence replaces the earlier one's.
            out.retain(|x| x.0.lesson.id != id);
            let declared = if stripped { None } else { crate::memory::declared(&said, &id.to_lowercase()) };
            let pending =
                predict::Pending { lesson: c, before: before.clone(), after: after.clone(), declared, check: check.to_string(), channel: d.channel, stripped };
            out.push((pending, d.question));
        }
    }
    let slots = if when == When::End { usize::MAX } else { MAX_PENDING };
    let questions = out.iter().filter(|x| x.1).count().min(slots);
    let mut room = [slots - questions, questions];
    let (mut kept, mut crowded): (Vec<(predict::Pending, bool)>, Vec<String>) = (Vec::new(), Vec::new());
    for x in out.into_iter().rev() {
        let r = &mut room[usize::from(x.1)];
        if *r > 0 {
            *r -= 1;
            kept.push(x);
        } else {
            crowded.push(x.0.lesson.id.clone());
        }
    }
    kept.reverse();
    crowded.sort();
    Judging { pending: kept.into_iter().map(|x| x.0).collect(), question: questions > 0, crowded }
}

/// `text` without the declarations of the stripped questions among `pending` (`stripped`): the work a
/// judge call shows beside them, which may hold the answer to one (this turn's message at the stop).
fn without_declarations<'t>(text: &'t str, pending: &[predict::Pending]) -> std::borrow::Cow<'t, str> {
    pending.iter().filter(|p| p.stripped).fold(std::borrow::Cow::Borrowed(text), |t, p| crate::memory::strip_declaration(&t, &p.lesson.id).into())
}

/// `#borg-unjudged <ids> why=<reason>`: pending lessons a judge call did not judge, and why
/// (outcome.rs `UNJUDGED_SLOTS`, `UNJUDGED_FAILED`), so `borg learn` can say why each settled without
/// a verdict (`unjudged`). Nothing for no ids.
fn note_unjudged(session: &str, ids: &[String], why: &str) {
    if !ids.is_empty() {
        append(session, &format!("#borg-unjudged {} why={why}", ids.join(",")));
    }
}

/// Why each lesson delivered in a session's state file `state` has no verdict, as `borg learn` settles
/// it (outcome.rs `settle_with`): its tries ran out on unclear or missing verdicts since its latest
/// delivery, the session-end judge's included (`END_JUDGED`; `tries`), else the last judge call that
/// left it out (`slots`, `failed`), else no call came after its delivery (`no_call`).
pub(crate) fn unjudged(state: &str) -> std::collections::HashMap<String, &'static str> {
    let mut why: std::collections::HashMap<String, &'static str> = std::collections::HashMap::new();
    let mut tries: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for l in state.lines() {
        if let Some(list) = DELIVERED.iter().find_map(|m| l.strip_prefix(m)) {
            for id in ids_in(list) {
                tries.remove(id);
                why.insert(id.to_string(), outcome::UNJUDGED_NO_CALL);
            }
        } else if let Some(l) = l.strip_prefix("#borg-judged ") {
            let (id, label) = l.split_once('=').unwrap_or((l, ""));
            if label.trim() == "pending" {
                let n = tries.entry(id).or_default();
                *n += 1;
                if *n >= MAX_JUDGE_TRIES {
                    why.insert(id.to_string(), outcome::UNJUDGED_TRIES);
                }
            }
        } else if let Some(list) = l.strip_prefix(END_JUDGED) {
            // The session-end judge was its last try, whatever its count.
            for id in ids_in(list) {
                tries.insert(id, MAX_JUDGE_TRIES);
                why.insert(id.to_string(), outcome::UNJUDGED_TRIES);
            }
        } else if let Some(rest) = l.strip_prefix("#borg-unjudged ") {
            let (list, reason) = rest.rsplit_once(" why=").unwrap_or((rest, ""));
            let reason = match reason.trim() {
                "slots" => outcome::UNJUDGED_SLOTS,
                "failed" => outcome::UNJUDGED_FAILED,
                _ => continue,
            };
            for id in list.split(',').map(str::trim).filter(|i| !i.is_empty()) {
                if tries.get(id).copied().unwrap_or(0) < MAX_JUDGE_TRIES {
                    why.insert(id.to_string(), reason);
                }
            }
        }
    }
    why
}

/// R1: the consequence model's verdicts on the pending lessons it was shown (predict.rs `Judged`), each
/// recorded under its own kind (predict.rs `Verdict::kind`): `asked_then_changed` for a change that
/// avoids the consequence, `asked_ignored` for no change on a point that came up, `asked_not_arisen`
/// for a point that never came up (censored for beliefs); these three settle the delivery
/// (`#borg-judged <id>=<verdict>`), a `not_arisen` only at the session's end (`at` outcome.rs
/// `AT_END`): at a check the point may still come up later, so it stays pending for later stops and
/// the session-end judge (`judge_session`), a try as an unclear one is. An unclear verdict (`asked_unclear`) and a change that still leads
/// to the consequence (`asked_consequence_remains`) are measurements only and stay pending
/// (`#borg-judged <id>=pending`), as a missing verdict does. Each result names its delivery's channel
/// (outcome.rs `PLACEBO` for a placebo, never a result about the lesson), the check that routed it, the
/// judge's version (predict.rs `JUDGE_VERSION`), whether the declaration was stripped, per lesson the
/// judge's redacted reason (`reasons`), the session's `repo`, and where it was judged (`at`: empty at a
/// check, outcome.rs `AT_END` at the session's end). Logs the call's judging cost in the .cost file
/// (`judge_line`, then ` model=<judge>`, then ` at=<at>` when not at a check, then `logged`'s fields).
fn record_verdicts(session: &str, repo: &str, at: &str, pending: &[predict::Pending], pred: &predict::Prediction, logged: &Logged) {
    // One record per (kind, channel, check, stripped): the statistics split what the deliveries led to by
    // how they were made. Each lesson with its reason.
    type Key<'k> = (&'k str, &'k str, &'k str, bool);
    let mut records: std::collections::BTreeMap<Key, Vec<(String, String)>> = std::collections::BTreeMap::new();
    for p in pending {
        let judged = pred.resolved.iter().find(|j| j.id == p.lesson.id);
        // A point that has not come up by a check may still come up later in the session: only the
        // session-end judge's `not_arisen`, with the whole session in view, settles the delivery.
        let word = match judged {
            Some(j) if j.label().is_some() && (j.verdict != predict::Verdict::NotArisen || at == outcome::AT_END) => j.verdict.word(),
            _ => "pending",
        };
        append(session, &format!("#borg-judged {}={word}", p.lesson.id));
        let Some(j) = judged else { continue };
        records.entry((j.verdict.kind(), p.channel, p.check.as_str(), p.stripped)).or_default().push((p.lesson.id.clone(), j.reason.clone()));
    }
    let at_field = if at.is_empty() { String::new() } else { format!(" at={at}") };
    let line = judge_line(logged.call, pending, &pred.resolved, logged.chars, &pred.returned);
    log_cost(session, &format!("{line} model={}{at_field}{}", logged.model, logged.fields));
    if learning() {
        let (home, ms) = (learn::home(), learn::now_ms());
        // The statistics count one event per kind and channel, whatever checks routed its lessons.
        let mut counted: std::collections::BTreeMap<(&str, &str), Vec<String>> = std::collections::BTreeMap::new();
        for ((kind, channel, check, stripped), judged) in records {
            let (lessons, reasons): (Vec<String>, Vec<String>) = judged.into_iter().unzip();
            counted.entry((kind, channel)).or_default().extend(lessons.iter().cloned());
            let o = outcome::Outcome {
                kind: kind.into(),
                session: session.into(),
                lessons,
                ms,
                repo: repo.into(),
                channel: channel.into(),
                check: check.into(),
                judge: predict::JUDGE_VERSION,
                stripped,
                at: at.into(),
                // None at all: left out, as an older record.
                reasons: if reasons.iter().all(String::is_empty) { Vec::new() } else { reasons },
                ..Default::default()
            };
            // Under the write fence, without the reasons of a lesson erased while the judge ran.
            let _ = outcome::append_uncounted(&home.join("outcomes.jsonl"), &o);
        }
        for ((kind, channel), lessons) in counted {
            outcome::count_result(
                &home,
                // Today's judge: without its version an ignore reads as an old judge's and is not counted
                // (outcome.rs `ambiguous`).
                &outcome::Outcome {
                    kind: kind.into(),
                    session: session.into(),
                    lessons,
                    ms,
                    repo: repo.into(),
                    channel: channel.into(),
                    judge: predict::JUDGE_VERSION,
                    ..Default::default()
                },
            );
        }
    }
}

/// What a judge call's cost line says besides its verdicts (`record_verdicts`): the call's number
/// among the session's model calls, its prompt's characters (`judge_line`), the judge's model
/// (`judge_model`), and fields of its own after ` at=` (a check's whole prompt's characters, `prompt=`; a
/// session-end batch's `batch=`, `budget=`, `psi=` and `explore=` when it drew, `cut=`).
struct Logged {
    call: usize,
    chars: usize,
    model: String,
    fields: String,
}

/// A judge call's cost line (`record_verdicts`): `judge call=<nth model call of the session> pending=N
/// resolved=K chars=<prompt chars added>`, K the verdicts that settle (changed, ignored, not_arisen);
/// then the ids the answer named (`returned=a,b`, predict.rs `Prediction::returned`) and those of them
/// no pending lesson has (`unmatched=`), each empty for none; then the verdicts on pending lessons by
/// word, every word in `Verdict::WORDS` order (`verdicts=changed:1,ignored:0,…`), and the characters
/// of their reasons (`reason_chars=`, what the answer added). A pending lesson in neither list was left
/// out by the model; one returned but not resolved got a malformed verdict. Zero tokens, no prompt text.
fn judge_line(call: usize, pending: &[predict::Pending], resolved: &[predict::Judged], chars: usize, returned: &[String]) -> String {
    let unmatched: Vec<&str> = returned.iter().map(String::as_str).filter(|id| !pending.iter().any(|p| p.lesson.id == *id)).collect();
    let mine: Vec<&predict::Judged> = resolved.iter().filter(|j| pending.iter().any(|p| p.lesson.id == j.id)).collect();
    let settled = mine.iter().filter(|j| j.label().is_some()).count();
    let verdicts: Vec<String> = predict::Verdict::ALL.iter().map(|v| format!("{}:{}", v.word(), mine.iter().filter(|j| j.verdict == *v).count())).collect();
    let reason_chars: usize = mine.iter().map(|j| j.reason.chars().count()).sum();
    format!(
        "judge call={call} pending={} resolved={settled} chars={chars} returned={} unmatched={} verdicts={} reason_chars={reason_chars}",
        pending.len(),
        returned.join(","),
        unmatched.join(","),
        verdicts.join(",")
    )
}

/// The session-end judge (0.7.6), run by `borg learn --session` before it learns (main.rs `learn_cmd`),
/// and for an idle session by the settle that settles it, whichever command learns (learn.rs
/// `learn_unlocked`), each in the session's own store (learn.rs `judge_in`, which this pass and its
/// workers read through [`state_file`] and `learn::home`): every delivery of `session` (any channel) whose latest delivery no verdict settled yet (none came, or
/// only unclear, consequence_remains or missing ones, its tries spent or not) is judged, beside as much of
/// the session's work as the prompt's budget leaves (`end_budget`, `session_sources`, `within`). The
/// lessons go in batches by delivery order, each prompt within the budget (`batches`), each batch its
/// own model call, `runner::JOBS` at a time, each within `end_timeout`, under the session lock,
/// renewed before each call (live.rs `Guard::renew`). Each batch records as soon as its call returns,
/// while the others still run, so a pass stopped partway keeps what it was already told (and paid for).
/// An answered batch records as a check's judge does (`record_verdicts`, `at` outcome.rs `AT_END`, its
/// cost line naming `batch=<i>/<n>`, `budget=` and `cut=`) and writes the state lines `#borg-judged`,
/// then its own `END_JUDGED`: what it judged settles there, and `borg learn` then settles the rest as
/// `asked_not_corrected` with its reason (`unjudged`). Each call is counted as a `model_call` with why
/// `judge`. A failed batch is no try, for its own lessons alone (`#borg-unjudged … why=failed`), and its
/// cost line `judge-failed` keeps its lessons as sent and unanswered for the judge's effective length
/// (judge_length.rs); after `runner::MAX_FAILURES` failed calls before the first answer the judge is
/// unavailable, and the batches not yet asked fail alike, without a call. Before each call it looks at
/// the store's erases (forget.rs): a lesson an erase took since the pass read the session is not sent,
/// and a batch left with none is not asked; once an erase came since
/// the session's state was read, it is read again under the state's write fence, and a fence that stays
/// busy fails the batch, without a call. A pass whose lock was taken over
/// asks nothing more; what it did not ask stays open for the lock's new holder, and `borg learn` settles
/// no session whose lock another holds (learn.rs). A lock held by another (a stop, or an earlier pass
/// of a resumed session) is waited for, as long as it is renewed: it reads stale `live::stale_ms`
/// after its holder stops. Nothing runs, and nothing is written, without learning (`BORG_LEARN=off`),
/// without a runner for the consequence model (`BORG_PREDICT_MODEL=off`, none installed), or with
/// nothing open. Returns how many lessons it judged.
#[must_use]
pub fn judge_session(session: &str) -> usize {
    if !learning() || !evolution::learning_allowed() {
        return 0;
    }
    let ctx = state_file(session);
    let opened = |state: &str| state.lines().any(|l| DELIVERED.iter().any(|m| l.starts_with(m)));
    if !opened(&std::fs::read_to_string(&ctx).unwrap_or_default()) {
        return 0;
    }
    let model = std::env::var("BORG_PREDICT_MODEL").unwrap_or_default();
    if crate::runner::choose(Some(&model)).is_empty() {
        return 0;
    }
    let wait = u64::try_from(live::stale_ms()).unwrap_or(u64::MAX);
    if !wait_to_write(&ctx, wait, evolution::learning_allowed) {
        return 0;
    }
    let Some(guard) = live::acquire(&ctx, learn::now_ms()) else { return 0 };
    // Snapshot erases before reading state. Each worker refreshes the evidence after a newer erase.
    let home = learn::home();
    let read_after = crate::forget::Erased::current(&home);
    let state = std::fs::read_to_string(&ctx).unwrap_or_default();
    let (all, withheld) = loaded(session);
    let judged = judged(&all, withheld);
    let dir = ctx.parent().unwrap_or(Path::new("."));
    let last = crate::notes::proposal(dir, session);
    let check = crate::select::check_id(session, "end", learn::now_ms(), std::process::id());
    let judging = pending(session, &state, &judged, &last, When::End, &check);
    let pending = &judging.pending;
    if pending.is_empty() {
        return 0;
    }
    let label = judge_model(&model);
    // The store's judge cost lines are beside the session's, in the same directory.
    let budget = end_budget(dir, &label, &check);
    let cut = Cut::from_env();
    let pass = JudgePass {
        looked: Looked::new(&home, &ctx, session, pending, budget.chars, read_after, &state),
        groups: batches(pending, budget.chars),
        guard: Mutex::new(guard),
        model: &model,
        cut,
        next: AtomicUsize::new(0),
        failures: AtomicUsize::new(0),
        answers: AtomicUsize::new(0),
        lost: AtomicBool::new(false),
    };
    let mut writer = JudgeWriter::new(session, &state, label, budget, cut);
    pass.run(&mut writer)
}

/// Wait while a holder keeps renewing the session lock, without starting another wait when disabled.
fn wait_to_write(ctx: &Path, wait: u64, allowed: impl Fn() -> bool) -> bool {
    while allowed() && live::wait_free(ctx, wait) == live::Lock::Held {}
    allowed()
}

/// Each batch as sent (erased lessons left out) and its call; no call when the batch was not asked.
type Sent<'a, 'p> = (usize, Cow<'a, [predict::Pending<'p>]>, Option<Batch>);

struct JudgePass<'a, 'p> {
    looked: Looked<'a, 'p>,
    groups: Vec<std::ops::Range<usize>>,
    guard: Mutex<live::Guard>,
    model: &'a str,
    cut: Cut,
    next: AtomicUsize,
    failures: AtomicUsize,
    answers: AtomicUsize,
    lost: AtomicBool,
}

impl<'a, 'p> JudgePass<'a, 'p> {
    fn run(&self, writer: &mut JudgeWriter<'_>) -> usize {
        let count = self.groups.len();
        let mut asked = vec![false; count];
        let (tx, rx) = mpsc::channel::<Sent<'a, 'p>>();
        // Each worker reads the session in the store this pass entered (`learn::judge_in`).
        let store = learn::entered();
        let done = std::thread::scope(|scope| {
            for _ in 0..crate::runner::JOBS.min(count) {
                let (tx, store) = (tx.clone(), store.clone());
                scope.spawn(move || {
                    let _in_store = learn::enter(store);
                    self.ask(&tx);
                });
            }
            drop(tx);
            // One writer records each batch as it returns, while the other calls still run.
            let mut done = 0;
            for (index, batch, answer) in rx {
                if !evolution::learning_allowed() {
                    self.lost.store(true, Ordering::SeqCst);
                    break;
                }
                asked[index] = true;
                done += writer.record(index, count, &batch, answer.as_ref());
            }
            done
        });
        // A lost lock leaves unasked lessons open for its next holder, not marked failed.
        if !self.lost.load(Ordering::SeqCst) && evolution::learning_allowed() {
            let unasked = self
                .groups
                .iter()
                .zip(&asked)
                .filter(|(_, asked)| !**asked)
                .flat_map(|(range, _)| self.looked.pending[range.clone()].iter().map(|p| p.lesson.id.clone()))
                .collect::<Vec<_>>();
            note_unjudged(writer.session, &unasked, "failed");
        }
        done
    }

    fn ask(&self, tx: &mpsc::Sender<Sent<'a, 'p>>) {
        let pending = self.looked.pending;
        while !self.lost.load(Ordering::SeqCst)
            && (self.answers.load(Ordering::SeqCst) > 0 || self.failures.load(Ordering::SeqCst) < crate::runner::MAX_FAILURES)
        {
            let index = self.next.fetch_add(1, Ordering::SeqCst);
            let Some(range) = self.groups.get(index) else { break };
            // Not written (I/O): still ours, ask on. Taken over: another holds the session.
            if self.guard.lock().map_or(true, |mut g| g.renew(learn::now_ms()) == live::Renewal::Lost) {
                self.lost.store(true, Ordering::SeqCst);
                break;
            }
            let (kept, answer) = self.ask_fresh(&pending[range.clone()]);
            if let Some(answer) = &answer {
                (if answer.pred.is_some() { &self.answers } else { &self.failures }).fetch_add(1, Ordering::SeqCst);
            }
            if tx.send((index, kept, answer)).is_err() {
                break;
            }
        }
    }

    fn ask_fresh(&self, all: &'a [predict::Pending<'p>]) -> (Cow<'a, [predict::Pending<'p>]>, Option<Batch>) {
        let Some((erased, sources)) = self.looked.fresh() else { return (Cow::Borrowed(all), None) };
        let kept = unerased(all, &erased);
        let answer = (!kept.is_empty() && evolution::learning_allowed()).then(|| ask_batch(&kept, &sources, self.looked.chars, self.cut, self.model));
        (kept, answer)
    }
}

struct JudgeWriter<'a> {
    session: &'a str,
    repo: String,
    label: String,
    budget: usize,
    draw: String,
    call: usize,
    cut: Cut,
}

impl<'a> JudgeWriter<'a> {
    fn new(session: &'a str, state: &str, label: String, budget: EndBudget, cut: Cut) -> Self {
        let repo = where_repo(session);
        let draw = budget.draw.map_or(String::new(), |(psi, explored)| format!(" psi={psi:.4} explore={}", u8::from(explored)));
        // Continue the checks' numbering, then count end batches in answer order.
        let call = state.lines().filter(|l| l.starts_with("#borg-predict-cost")).count();
        Self { session, repo, label, budget: budget.chars, draw, call, cut }
    }

    fn record(&mut self, index: usize, count: usize, batch: &[predict::Pending], answer: Option<&Batch>) -> usize {
        let ids: Vec<String> = batch.iter().map(|p| p.lesson.id.clone()).collect();
        let Some(answer) = answer else {
            // No call: every lesson erased or the evidence could not be reread past an erase.
            note_unjudged(self.session, &ids, "failed");
            return 0;
        };
        self.count_call(batch.len(), answer);
        let fields = format!(" batch={}/{count} budget={}{} cut={}", index + 1, self.budget, self.draw, if answer.cut { self.cut.word() } else { "none" });
        let Some(pred) = &answer.pred else {
            // Sent and unanswered: the judge's effective length counts it (`judge_length`).
            log_cost(self.session, &format!("judge-failed pending={} chars={} model={} at={}{fields}", batch.len(), answer.chars, self.label, outcome::AT_END));
            note_unjudged(self.session, &ids, "failed");
            return 0;
        };
        self.call += 1;
        let logged = Logged { call: self.call, chars: answer.chars, model: self.label.clone(), fields };
        record_verdicts(self.session, &self.repo, outcome::AT_END, batch, pred, &logged);
        append(self.session, &format!("{END_JUDGED}{}", ids.join(",")));
        ids.len()
    }

    fn count_call(&self, count: usize, answer: &Batch) {
        crate::stats::count(&learn::home(), crate::stats::MODEL_CALL, self.session, |ev| {
            ev.why = "judge".into();
            ev.repo.clone_from(&self.repo);
            ev.n = count as u64;
            ev.usd = answer.pred.as_ref().map_or(0.0, |p| p.cost);
            ev.dur_ms = answer.ms;
            if answer.pred.is_none() {
                ev.text = "no answer".into();
            }
        });
    }
}

/// The session-end judge's look at the erases before each call (forget.rs; two stats when they are
/// unchanged): the erases, and the session's work (`session_sources`) read after them. When an erase came
/// since the work was read (begun or finished: either changes `Erased::current`), it is read again under
/// the write fence of the session's state file (fence.rs), so no erase runs during that read, and the
/// lines an erase removed from the state files (forget.rs "The state files") are not in it.
struct Looked<'a, 'p> {
    home: &'a Path,
    ctx: &'a Path,
    session: &'a str,
    pending: &'a [predict::Pending<'p>],
    chars: usize,
    now: std::sync::Mutex<(Arc<crate::forget::Erased>, Arc<Vec<Source>>)>,
}

impl<'a, 'p> Looked<'a, 'p> {
    /// The work read from `state`, which was read after the erases were `erased`.
    fn new(
        home: &'a Path,
        ctx: &'a Path,
        session: &'a str,
        pending: &'a [predict::Pending<'p>],
        chars: usize,
        erased: Arc<crate::forget::Erased>,
        state: &str,
    ) -> Self {
        let sources = Arc::new(session_sources(session, state, pending, chars));
        Looked { home, ctx, session, pending, chars, now: std::sync::Mutex::new((erased, sources)) }
    }

    /// The erases as they are now, and the work read after them; None when the state's fence stayed busy.
    fn fresh(&self) -> Option<(Arc<crate::forget::Erased>, Arc<Vec<Source>>)> {
        let lock = || self.now.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let erased = crate::forget::Erased::current(self.home);
        {
            let g = lock();
            if Arc::ptr_eq(&g.0, &erased) {
                return Some((erased, Arc::clone(&g.1)));
            }
        }
        let _fence = crate::fence::around(self.ctx).ok()?;
        let erased = crate::forget::Erased::current(self.home);
        let state = std::fs::read_to_string(self.ctx).unwrap_or_default();
        let sources = Arc::new(session_sources(self.session, &state, self.pending, self.chars));
        *lock() = (Arc::clone(&erased), Arc::clone(&sources));
        Some((erased, sources))
    }
}

/// `batch` without the lessons `erased` holds; borrowed when it holds none of them.
fn unerased<'b, 'p>(batch: &'b [predict::Pending<'p>], erased: &crate::forget::Erased) -> Cow<'b, [predict::Pending<'p>]> {
    let gone = |p: &predict::Pending| erased.lessons.contains(&p.lesson.id);
    if batch.iter().any(gone) { Cow::Owned(batch.iter().filter(|p| !gone(p)).cloned().collect()) } else { Cow::Borrowed(batch) }
}

/// The session-end judge's batches of `pending` (`judge_session`, in delivery order), as ranges of it:
/// each takes the next lessons while their judge section (`predict::judge_section`) stays within
/// 1/`END_LESSONS_SHARE` of `budget`, and at least one. Consecutive, so each batch covers its own span of
/// the session, from its earliest delivery on. A lesson whose evidence alone exceeds that share goes
/// alone (its evidence is bounded by `predict::JUDGE_PART`).
fn batches(pending: &[predict::Pending], budget: usize) -> Vec<std::ops::Range<usize>> {
    let room = budget / END_LESSONS_SHARE;
    let mut out = Vec::new();
    let mut start = 0;
    for end in 2..=pending.len() {
        if end - start > 1 && predict::judge_section(&pending[start..end]).chars().count() > room {
            out.push(start..end - 1);
            start = end - 1;
        }
    }
    if start < pending.len() {
        out.push(start..pending.len());
    }
    out
}

/// One session-end batch's call (`ask_batch`): its prompt's characters (`predict::judge_prompt`), whether
/// the session's work was cut to fit, the judge's answer (None: failed) and how long it took.
struct Batch {
    chars: usize,
    cut: bool,
    pred: Option<predict::Prediction>,
    ms: u64,
}

/// Asks the session-end judge about `batch` (`judge_session`): beside its lessons, the session's work
/// in what `budget` leaves (`within`), cut by `cut` at the batch's earliest delivery, within
/// `end_timeout`.
fn ask_batch(batch: &[predict::Pending], sources: &[Source], budget: usize, cut: Cut, model: &str) -> Batch {
    let fixed = predict::judge_prompt("", batch).chars().count();
    let ids: Vec<&str> = batch.iter().map(|p| p.lesson.id.as_str()).collect();
    let anchors: Vec<Option<usize>> = sources.iter().map(|s| s.anchor(&ids)).collect();
    let (work, was_cut) = within(sources, &anchors, budget.saturating_sub(fixed), cut);
    let chars = fixed + work.chars().count();
    let started = std::time::Instant::now();
    let pred = predict::judge(&work, batch, model, end_timeout());
    Batch { chars, cut: was_cut, pred, ms: started.elapsed().as_millis() as u64 }
}

/// One source of the session's work as the session-end judge reads it (`session_sources`): its label,
/// its text, and the delivery markers (`DELIVERED`) that stood in it: where (a character offset of the
/// text) and the lessons each delivered.
struct Source {
    label: &'static str,
    text: Vec<char>,
    marks: Vec<(usize, Vec<String>)>,
}

impl Source {
    /// The lines of `text` that `keep` gives, each delivery marker a mark between them; each run of lines
    /// between two marks without the declarations of the stripped questions among `pending`
    /// (`without_declarations`). Empty when only whitespace is left.
    fn of<'t>(label: &'static str, text: &'t str, keep: impl Fn(&'t str) -> Option<&'t str>, pending: &[predict::Pending]) -> Source {
        let mut out = Source { label, text: Vec::new(), marks: Vec::new() };
        let mut run: Vec<&str> = Vec::new();
        for l in text.lines() {
            if let Some(list) = DELIVERED.iter().find_map(|m| l.strip_prefix(m)) {
                out.push(&run, pending);
                run.clear();
                // Where the next run starts: after the newline that will set it apart.
                out.marks.push((out.text.len() + usize::from(!out.text.is_empty()), ids_in(list).map(str::to_string).collect()));
            } else if let Some(kept) = keep(l) {
                run.push(kept);
            }
        }
        out.push(&run, pending);
        if out.text.iter().all(|c| c.is_whitespace()) {
            out.text.clear();
        }
        out
    }

    /// Appends a run of `lines`, on lines of their own, without the stripped declarations.
    fn push(&mut self, lines: &[&str], pending: &[predict::Pending]) {
        if lines.is_empty() {
            return;
        }
        if !self.text.is_empty() {
            self.text.push('\n');
        }
        self.text.extend(without_declarations(&lines.join("\n"), pending).chars());
    }

    /// Where the earliest of `ids`' latest deliveries stood in the text (the delivery each is judged on,
    /// `pending`); None when no marker names one.
    fn anchor(&self, ids: &[&str]) -> Option<usize> {
        ids.iter().filter_map(|id| self.marks.iter().rev().find(|(_, l)| l.iter().any(|x| x == id)).map(|m| m.0)).min()
    }
}

/// The session's whole work as the session-end judge reads it (`judge_session`), by source: the
/// engineer's prompts and the agent's touches (the state file without its bookkeeping), the agent's
/// edits and its answers to questions (the .edits file), and its messages (its harness's transcript,
/// harness.rs `session_texts`, where it writes one: its newest `cap` characters, more than any batch
/// reads). Each without the declarations of the stripped questions among `pending`
/// (`without_declarations`); the first two with where each delivery stood in them (`Source`).
fn session_sources(session: &str, state: &str, pending: &[predict::Pending], cap: usize) -> Vec<Source> {
    let edits = std::fs::read_to_string(edits_file(session)).unwrap_or_default();
    let said = harness::session_texts(harness::current(), session, cap);
    vec![
        Source::of("The engineer's prompts and the agent's touches", state, |l| (!l.starts_with("#borg-")).then_some(l), pending),
        Source::of("The agent's edits and answers", &edits, |l| l.strip_prefix("#borg-answer ").or_else(|| (!l.starts_with("#borg-")).then_some(l)), pending),
        Source { label: "The agent's messages", text: without_declarations(&said, pending).chars().collect(), marks: Vec::new() },
    ]
}

/// `sources` in `budget` characters in all, framing included, each as `### <label>` and its text: all
/// whole when they fit; else each an equal share of what is left, the shortest first, so a part shorter
/// than its share leaves the rest to the others, and a longer one is cut by `cut` (`Cut::window`) at its
/// `anchors` entry (the batch's earliest delivery in it). An empty part is left out. With whether a part
/// was cut.
fn within(sources: &[Source], anchors: &[Option<usize>], budget: usize, cut: Cut) -> (String, bool) {
    let len: Vec<usize> = sources.iter().map(|s| s.text.len()).collect();
    let mut order: Vec<usize> = (0..sources.len()).filter(|i| len[*i] > 0).collect();
    // `### <label>\n` and the closing newline of each part; a cut part's marks (`…`), two at most.
    let frame: usize = order.iter().map(|&i| sources[i].label.chars().count() + 6).sum();
    let total: usize = len.iter().sum();
    let mut left = if frame + total <= budget { total } else { budget.saturating_sub(frame + 2 * order.len()) };
    order.sort_by_key(|i| len[*i]);
    let mut keep = vec![0; sources.len()];
    for (k, &i) in order.iter().enumerate() {
        keep[i] = len[i].min(left / (order.len() - k));
        left -= keep[i];
    }
    let (mut out, mut was_cut) = (String::new(), false);
    for (i, s) in sources.iter().enumerate() {
        let n = keep[i];
        if n == 0 {
            continue;
        }
        let text = if n < len[i] {
            was_cut = true;
            cut.window(&s.text, n, anchors.get(i).copied().flatten())
        } else {
            s.text.iter().collect()
        };
        out.push_str(&format!("### {}\n{text}\n", s.label));
    }
    (out, was_cut)
}

/// The repo the session works in: the latest repo the hook noted at a prompt (`.where`, a repo name on
/// a line of its own, systems.rs `work_repos`); empty when none.
fn where_repo(session: &str) -> String {
    let text = std::fs::read_to_string(where_file(session)).unwrap_or_default();
    text.lines().map(str::trim).rfind(|l| !l.is_empty() && !l.contains(['/', ' '])).unwrap_or_default().to_string()
}

/// Ids listed on the state file's `marker` lines (`#borg-asked a,b @<check>`).
pub(crate) fn listed<'a>(context: &'a str, marker: &str) -> std::collections::HashSet<&'a str> {
    context.lines().filter_map(|l| l.strip_prefix(marker)).flat_map(ids_in).collect()
}

/// The ids of a marker's or a queue line's list, without its ` @<check>` tag (`tagged`).
fn ids_in(list: &str) -> impl Iterator<Item = &str> {
    tagged(list).0.split(',').map(str::trim).filter(|i| !i.is_empty())
}

/// ` @<check>` after a list, or nothing for a check without an id (a line of an older binary's state).
fn tag(check: &str) -> String {
    if check.is_empty() { String::new() } else { format!(" @{check}") }
}

/// Early delivery (conscience.rs `early`): once the session's prompts and touches name a lesson scope
/// (a topic) and that scope's lessons score on them, the top ones go to the drone at once, as context,
/// instead of waiting for the Stop checkpoint: at the prompt or the first touch on the topic (`text` is
/// this event's, already in the state file). Each lesson once per session (`#borg-early`; Stop does not
/// ask it again) and an `asked` outcome with channel early (`record_delivery`). A topic is settled (`#borg-topic`) once a delivery covered it or none of its lessons is
/// left; until then each prompt or touch looks again. At most `MAX_EARLY_DELIVERIES` per session. Only
/// where the harness takes it (`Caps::early_delivery`, Claude Code so far): omp and opencode take a prompt's
/// and a tool call's context too, but early delivery to them waits for an evaluation, so for
/// them the lessons stay with Stop. Standing lessons (ratified constraints, conscience.rs `standing_pool`)
/// are no ranking guess and need no evaluation: they come on every harness that takes the context (a
/// prompt's, or a tool call's for a named scope), whenever their scope is named (an unscoped one at a
/// prompt), settled topic or not and past `MAX_EARLY_DELIVERIES`, until each came once. `BORG_EARLY=off`
/// disables it; so do the eval modes BORG_ONLY and BORG_CRITIC.
/// Early deliveries per session at most (each up to `conscience::render_early`'s lesson cap). Guard: a
/// long session naming many systems would otherwise get a delivery at every touch until each topic's
/// lessons ran out (standing lessons are exempt).
const MAX_EARLY_DELIVERIES: usize = 3;

fn early(h: &dyn Harness, so_far: &SoFar, hook_event: &str, session: &str, input: &Value, text: &str) -> Option<String> {
    if text.trim().is_empty()
        || std::env::var("BORG_EARLY").is_ok_and(|v| v.trim().eq_ignore_ascii_case("off"))
        || std::env::var_os("BORG_ONLY").is_some()
        || std::env::var_os("BORG_CRITIC").is_some()
    {
        return None;
    }
    let challenges = lessons(session);
    let context = std::fs::read_to_string(state_file(session)).unwrap_or_default();
    // Free, but not free of noise: a long session naming many systems would otherwise get a delivery
    // at every touch until each topic's lessons ran out. Standing lessons are exempt.
    let plain = h.caps().early_delivery && context.lines().filter(|l| l.starts_with("#borg-early ")).count() < MAX_EARLY_DELIVERIES;
    let standing = challenges.iter().any(conscience::Challenge::standing);
    if !standing && (!plain || challenges.iter().all(|c| c.scope.is_empty() && !c.consolidated)) {
        return None;
    }
    let settled = listed(&context, "#borg-topic ");
    let named = conscience::named_scopes(&challenges, &where_now(session));
    let mut topics: Vec<String> = if plain { named.iter().filter(|t| !settled.contains(t.as_str())).cloned().collect() } else { Vec::new() };
    // Consolidated lessons (memory.rs) need no scope: the first prompt is their topic (`ANY`).
    if plain
        && topics.is_empty()
        && hook_event == "UserPromptSubmit"
        && !settled.contains(conscience::ANY)
        && challenges.iter().any(|c| c.consolidated && !c.standing())
    {
        topics.push(conscience::ANY.into());
    }
    // A standing lesson's topic is every named scope, settled or not, and any prompt for an unscoped one.
    let mut standing_topics = named;
    if hook_event == "UserPromptSubmit" {
        standing_topics.push(conscience::ANY.into());
    }
    let done = had_in(&context);
    let mut pool = if standing { conscience::standing_pool(&challenges, &standing_topics, &done) } else { Vec::new() };
    // Today's ranking over the work, once, where a plain topic needs it: the plain pool, each delivery's
    // relative score and features read it (none on topic: no relative score, no feature).
    let ranked = if topics.is_empty() { Vec::new() } else { conscience::rank(&challenges, &conscience::work_text(&context)) };
    if !topics.is_empty() {
        pool.extend(conscience::early_pool_from(&ranked, &topics, &done));
    }
    // The header names what came: the plain topics, and the scopes of the standing lessons beside them.
    let mut shown_topics = topics.clone();
    for t in standing_topics.into_iter().filter(|t| pool.iter().any(|(_, c)| c.standing() && c.scope.contains(t))) {
        if !shown_topics.contains(&t) {
            shown_topics.push(t);
        }
    }
    // Today's early caps (`EARLY_CAP`, `EARLY_CHARS`, `RELATIVE`), kept until a learned early rule has
    // data: each early delivery's record carries every lesson's score relative to the best (`rel_in`).
    let selected: Vec<&conscience::Challenge> = conscience::explored(pool.iter().copied()).into_iter().take(conscience::EARLY_CAP).collect();
    let shown = conscience::render_early(&selected, &shown_topics);
    let delivered = &selected[..shown.as_ref().map_or(0, |(_, n)| *n)];
    // Plain topics only: a standing lesson left over (past `EARLY_CAP` or `EARLY_CHARS`) comes at the next
    // prompt or touch on its scope whatever is settled.
    let now_settled: Vec<&str> = topics
        .iter()
        .filter(|t| {
            // One delivery per topic: whatever was delivered now covers every topic looked at now.
            !delivered.is_empty()
                || !challenges.iter().any(|c| {
                    !c.standing()
                        && (c.scope.contains(t) || (t.as_str() == conscience::ANY && c.consolidated))
                        && !done.contains(c.id.as_str())
                        && !delivered.iter().any(|d| d.id == c.id)
                })
        })
        .map(String::as_str)
        .collect();
    if !now_settled.is_empty() {
        append(session, &format!("#borg-topic {}", now_settled.join(",")));
    }
    let (text, _) = shown?;
    let ids = delivered.iter().map(|c| c.id.as_str()).collect::<Vec<_>>().join(",");
    // An early delivery is its own decision: its id ties its markers to its record.
    let check = crate::select::check_id(session, "early", learn::now_ms(), std::process::id());
    let line = format!("#borg-early {ids} @{check}");
    append(session, &line);
    note_work(session, so_far, &line);
    let p = conscience::early_propensity(&pool, session, &shown_topics);
    let p: Vec<f64> = delivered.iter().map(|c| p.get(&c.id).copied().unwrap_or(0.0)).collect();
    let x = if learning() { early_features(&pool, early_top(&ranked, &topics).unwrap_or(0.0), delivered) } else { Vec::new() };
    record_delivery(session, input, delivered, "early", &check, p, rel_in(&ranked, &topics, delivered), x);
    log_cost(session, &format!("free event={hook_event} lessons={} chars={}", delivered.len(), text.len()));
    crate::stats::count(&learn::home(), crate::stats::EARLY, session, |e| {
        e.n = delivered.len() as u64;
        e.lessons = delivered.iter().map(|c| c.id.clone()).collect();
        e.channel = "early".into();
    });
    Some(text)
}

/// Each of `delivered`'s word-match score in `ranked` (conscience.rs `rank` over the work) as a share of
/// the best on-topic match of `topics`, done or not (the match `RELATIVE` bars against: `early_pool` over
/// no done lesson starts with it), rounded as a propensity is: what a learned early rule needs of each
/// early delivery (outcome.rs `rel`). A standing lesson's too, though no score gates it (0 when it
/// matches no word). Empty when no plain lesson is on topic to scale by (a standing lesson's delivery
/// alone).
fn rel_in(ranked: &[(f64, &conscience::Challenge)], topics: &[String], delivered: &[&conscience::Challenge]) -> Vec<f64> {
    let Some(top) = early_top(ranked, topics) else { return Vec::new() };
    delivered.iter().map(|c| outcome::round_p(ranked.iter().find(|(_, x)| x.id == c.id).map_or(0.0, |(s, _)| *s) / top)).collect()
}

/// The best on-topic match of `topics` in `ranked`, done or not: the match `RELATIVE` bars against
/// (`early_pool` over no done lesson starts with it); None when no plain lesson is on topic.
fn early_top(ranked: &[(f64, &conscience::Challenge)], topics: &[String]) -> Option<f64> {
    conscience::early_pool_from(ranked, topics, &std::collections::HashSet::new()).first().map(|(s, _)| *s)
}

/// Each of `delivered`'s ranking features at an early delivery (rank.rs `features`, 4 decimals as
/// outcome.rs `round_p`), beside its propensity, for the next slice's learned early order (outcome.rs
/// `features`); the order early delivery takes stays today's. Its score in `pool` (`early_pool`'s,
/// today's score over the work), the relative score's base `top` (`early_top`), no vector hit (early
/// delivery reads no vectors), its line's tokens (whole.rs `cost`), and q 0: this hook reads no outcome
/// log (the fit rebuilds q at the record's ms, outcome.rs `features`). None for a lesson without (a
/// standing lesson, whose infinite score ranks it ahead of any match). O(delivered × pool).
fn early_features(pool: &[(f64, &conscience::Challenge)], top: f64, delivered: &[&conscience::Challenge]) -> Vec<Option<Vec<f64>>> {
    let at = crate::rank::CheckAt { early: true, top, vector: &[], q: None };
    delivered
        .iter()
        .map(|c| {
            let score = pool.iter().find(|(_, x)| x.id == c.id).map_or(0.0, |(s, _)| *s);
            crate::rank::features(&crate::rank::Member::of(&at, score, c, crate::whole::cost(c)), top).map(|x| x.map(outcome::round_p).to_vec())
        })
        .collect()
}

/// A delivery's markers (`lines`: a free delivery's, a placebo's) in the .edits file, in
/// one write after the work so far (`WORK`): the evidence before it is the same whatever the route
/// (`pending`), and no route's line reads as work after an earlier delivery.
fn note_work(session: &str, so_far: &SoFar, lines: &str) {
    let _ = crate::fence::append(&edits_file(session), format!("{WORK}{}\n{lines}\n", one_line(so_far.get(), EVIDENCE_CHARS)).as_bytes());
}

/// The `asked` outcome of a free delivery (`channel` early or queued) of `delivered`, routed by `check`,
/// with each one's propensity `p` and, early, its relative score `rel` (`rel_in`) and its ranking
/// `features` (`early_features`): delivered as
/// context, the lessons wait for a result as a Stop's questions do. The next judge (`pending`) labels
/// them changed or ignored, a merged correction corrected (outcome.rs `contradicted`), and `borg learn`
/// settles the rest. Nothing with learning off.
#[allow(clippy::too_many_arguments, reason = "one record's fields, each from its own caller-side source")]
fn record_delivery(
    session: &str,
    input: &Value,
    delivered: &[&conscience::Challenge],
    channel: &str,
    check: &str,
    p: Vec<f64>,
    rel: Vec<f64>,
    features: Vec<Option<Vec<f64>>>,
) {
    if !learning() || delivered.is_empty() {
        return;
    }
    let lessons: Vec<String> = delivered.iter().map(|c| c.id.clone()).collect();
    let (grades, ranks, applied) = graded_of(session, &lessons);
    let asked = outcome::Outcome {
        kind: outcome::ASKED.into(),
        session: session.into(),
        lessons,
        ms: learn::now_ms(),
        repo: repo_of(input.get("cwd").and_then(Value::as_str).unwrap_or_default()),
        groups: conscience::disagreement_ids(delivered),
        channel: channel.into(),
        grades,
        ranks,
        applied,
        p: p.into_iter().map(outcome::round_p).collect(),
        check: check.into(),
        rel,
        features,
        ver: delivered.iter().map(|c| c.ver()).collect(),
        ..Default::default()
    };
    let _ = outcome::append(&learn::home().join("outcomes.jsonl"), &asked);
}

/// One `delivery` record (outcome.rs `DELIVERY`): what delivery did with `lessons`, routed by `check`:
/// `route` (outcome.rs `ROUTES`) and why. Nothing with learning off or without lessons.
fn record_route(session: &str, input: &Value, check: &str, lessons: Vec<String>, channel: &str, route: &str, reason: &str) {
    if !learning() || lessons.is_empty() {
        return;
    }
    let o = outcome::Outcome {
        kind: outcome::DELIVERY.into(),
        session: session.into(),
        lessons,
        ms: learn::now_ms(),
        repo: repo_of(input.get("cwd").and_then(Value::as_str).unwrap_or_default()),
        channel: channel.into(),
        check: check.into(),
        route: route.into(),
        reason: reason.into(),
        ..Default::default()
    };
    let _ = outcome::append(&learn::home().join("outcomes.jsonl"), &o);
}

/// `record_route` for each check of `routed` (lesson, check) pairs, in first-seen order.
fn record_routes(session: &str, input: &Value, routed: &[(&conscience::Challenge, &str)], channel: &str, route: &str, reason: &str) {
    for (check, ids) in by_check(routed) {
        record_route(session, input, check, ids.into_iter().map(String::from).collect(), channel, route, reason);
    }
}

/// `routed` (lesson, check) pairs grouped by check, checks in first-seen order, lessons in theirs.
fn by_check<'a>(routed: &[(&'a conscience::Challenge, &'a str)]) -> Vec<(&'a str, Vec<&'a str>)> {
    let mut out: Vec<(&str, Vec<&str>)> = Vec::new();
    for (c, check) in routed {
        match out.iter_mut().find(|(k, _)| k == check) {
            Some((_, ids)) => ids.push(c.id.as_str()),
            None => out.push((check, vec![c.id.as_str()])),
        }
    }
    out
}

/// Graded Stop (default): what a graded check left for later, one line per check, waiting for the session's
/// next prompt or touch (`queued`): `<ids> @<check>`, the 2s and 1s of a check that did not block, to hand
/// over free; `placebo <ids> @<check>`, a check's placebo draws (select.rs `Routed`); and `instead-next
/// <ids> @<check>`, a check's free lessons handed over in place of questions the fixed rule asks
/// (`INSTEAD_NEXT`); and `live <ids> @<check>`, a detached check's asks (`ASK_NEXT`, check_async.rs).
/// A line of an older binary has no tag, and may be a live check's (`ASK_NEXT`, `LEGACY_INSTEAD`).
fn queued_file(session: &str) -> PathBuf {
    state_file(session).with_extension("queued")
}

/// What a queue line routes its lessons to (`queued_file`), in the order delivery takes them (`queued`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Queued {
    /// A detached check's ask, or a live check's from before 0.7.6 (`ASK_NEXT`): handed over, recorded as
    /// the ask it was.
    Ask,
    /// Free, in place of a question the fixed rule asks (`INSTEAD_NEXT`, `LEGACY_INSTEAD`).
    Instead,
    Free,
    Placebo,
}

/// Protocol: the prefix of the free lessons a check hands over in place of questions the fixed rule
/// asks (`queued_file`): the evidence rule's on a check with a 3 (select/policy.rs `EVIDENCE`), which
/// valued them as hand-overs (their chance of arriving included), and any of a stop's. A free delivery
/// carries them whatever its budget (`queued`, conscience.rs `render_owing`), as the questions they
/// replace would have been carried; no stop asks them.
const INSTEAD_NEXT: &str = "instead-next ";

/// Protocol: the prefixes of the asks a check queues for the next prompt or tool call: a detached
/// check's (check_async.rs, `live <ids> @<check>`, since 0.7.7), and a live check's from before 0.7.6
/// (live mode is gone; a session that ran across that upgrade may still have one waiting). The next
/// prompt or tool call hands them over, all and first, and records each as the ask its check decided
/// (channel live, `#borg-asked` then `#borg-live`, as 0.7.5 did), so the selection fold and the judge
/// join it; no stop blocks for them. A detached check's come as questions about the turn it judged
/// (`PROPOSAL`, conscience.rs `render_late_for`); a live check's with the free lessons, as 0.7.5 did.
const ASK_NEXT: [&str; 2] = ["live ", "live-next "];

/// Protocol: the prefix of a live check's question-count test hand-overs in place of questions, from
/// before 0.7.6: free, as an `INSTEAD_NEXT` line is.
const LEGACY_INSTEAD: &str = "instead ";

/// A queue line's route, ids and check (empty on an older binary's line).
fn queue_line(line: &str) -> (Queued, Vec<&str>, &str) {
    let ask = ASK_NEXT.iter().find_map(|p| line.strip_prefix(p));
    let instead = line.strip_prefix(INSTEAD_NEXT).or_else(|| line.strip_prefix(LEGACY_INSTEAD));
    let (route, list) = match (ask, line.strip_prefix("placebo "), instead) {
        (Some(l), _, _) => (Queued::Ask, l),
        (_, Some(l), _) => (Queued::Placebo, l),
        (_, _, Some(l)) => (Queued::Instead, l),
        _ => (Queued::Free, line),
    };
    (route, ids_in(list).collect(), tagged(list).1.unwrap_or_default())
}

/// `lines` at the end of the `.queued` file in one write under its lock (live.rs `locked`): never into a
/// file a hook is taking at the same moment. A detached check's (`offset`, its stop's state length) only
/// while its session lives (`gone`), read under that lock, which the end hook reads the queue under
/// (`note_never_delivered`): false when it ended, nothing written then.
fn enqueue_all(session: &str, lines: &[String], offset: Option<usize>) -> bool {
    if lines.is_empty() {
        return true;
    }
    let q = queued_file(session);
    live::locked(&q, || {
        if offset.is_some_and(|o| gone(session, o)) {
            return false;
        }
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        let _ = std::fs::OpenOptions::new().create(true).append(true).open(&q).and_then(|mut f| f.write_all(text.as_bytes()));
        true
    })
}

/// The whole `.queued` file, taken under its lock (a rename, then read): what a check appends after
/// starts a new file, delivered next time.
fn take_queue(session: &str) -> Option<String> {
    let q = queued_file(session);
    let taken = state_file(session).with_extension(format!("queued.{}", std::process::id()));
    live::locked(&q, || std::fs::rename(&q, &taken)).ok()?;
    let text = std::fs::read_to_string(&taken).unwrap_or_default();
    let _ = std::fs::remove_file(&taken);
    Some(text)
}

/// The lessons a `.queued` file's `text` holds to be handed over (every line but a placebo's): decided
/// already by the check that queued them, so no other check decides them again (the stop's pool,
/// `decide`'s `had`). A placebo waiting was routed nowhere: it stays eligible. For a detached check
/// (`regraded`) so does a waiting ask (`ASK_NEXT`): it grades it again against newer work and takes its
/// line off the queue (`supersede`), so a question never reaches the drone about work it has since
/// moved past. A stop's own check leaves it to its line, as before 0.7.7.
fn waiting_in(text: &str, regraded: bool) -> impl Iterator<Item = &str> {
    text.lines().map(queue_line).filter(move |(route, _, _)| *route != Queued::Placebo && !(regraded && *route == Queued::Ask)).flat_map(|(_, ids, _)| ids)
}

/// A detached check's step before it queues its own (`settle`): the waiting asks of earlier checks
/// (`ASK_NEXT` lines) that it showed its model again (`shown`) leave the queue: superseded when it asks
/// them too (its own line carries them; outcome.rs `ROUTE_SUPERSEDED`), else settled by the later work
/// it graded (`ROUTE_DROPPED_DONE`); each with its `delivery` record. The `.queued` file is rewritten whole under its
/// lock (live.rs `locked`), so no hook takes it half-written. The ids that left.
fn supersede(session: &str, input: &Value, shown: &[&conscience::Challenge], asks: &[&conscience::Challenge]) -> Vec<String> {
    let q = queued_file(session);
    // (check, ids, why) of each waiting ask taken off.
    let mut left: Vec<(String, Vec<String>, &'static str, &'static str)> = Vec::new();
    live::locked(&q, || {
        let Ok(text) = std::fs::read_to_string(&q) else { return };
        let mut kept = String::new();
        for line in text.lines() {
            let (route, ids, check) = queue_line(line);
            let again: Vec<&str> = ids.iter().copied().filter(|i| route == Queued::Ask && shown.iter().any(|c| c.id == *i)).collect();
            if again.is_empty() {
                kept.push_str(&format!("{line}\n"));
                continue;
            }
            let (asked, settled): (Vec<&str>, Vec<&str>) = again.iter().copied().partition(|i| asks.iter().any(|c| c.id == *i));
            for (ids, route, why) in [(asked, outcome::ROUTE_SUPERSEDED, "superseded"), (settled, outcome::ROUTE_DROPPED_DONE, "settled by later work")] {
                if !ids.is_empty() {
                    left.push((check.to_string(), ids.into_iter().map(String::from).collect(), route, why));
                }
            }
            let rest: Vec<&str> = ids.into_iter().filter(|i| !again.contains(i)).collect();
            if let Some(prefix) = ASK_NEXT.iter().find(|p| line.starts_with(**p))
                && !rest.is_empty()
            {
                kept.push_str(&format!("{prefix}{}{}\n", rest.join(","), tag(check)));
            }
        }
        if kept.is_empty() {
            let _ = std::fs::remove_file(&q);
            return;
        }
        let tmp = q.with_extension(format!("queued.{}.new", std::process::id()));
        if std::fs::write(&tmp, &kept).and_then(|()| std::fs::rename(&tmp, &q)).is_err() {
            let _ = std::fs::remove_file(&tmp);
            left.clear();
        }
    });
    let mut out = Vec::new();
    for (check, ids, route, why) in left {
        out.extend(ids.iter().cloned());
        record_route(session, input, &check, ids, "live", route, why);
    }
    out
}

/// Protocol: the .edits line a detached check writes beside its asks (`settle`), `#borg-proposal
/// <check> <the drone's message it judged, on one line>`: what their delivery (`queued`) names as the
/// turn the questions are about (conscience.rs `render_late_for`) and gives the judge as the work before them
/// (`pending`), as a block's blocked message is. A bookkeeping line: no reader takes it for work.
const PROPOSAL: &str = "#borg-proposal ";

/// The excerpt of the judged message a detached check's questions name (conscience.rs `render_late_for`), in
/// characters. Display: enough of a message's start to recognise the turn.
const LATE_EXCERPT: usize = 160;

fn note_proposal(session: &str, check: &str, proposal: &str) {
    let _ = crate::fence::append(&edits_file(session), format!("{PROPOSAL}{check} {}\n", one_line(proposal, EVIDENCE_CHARS)).as_bytes());
}

/// The message `check` judged, from its `PROPOSAL` line in the .edits file's `edits`; None for a check
/// that wrote none (a live check's ask from before 0.7.6).
pub(crate) fn proposal_of<'e>(edits: &'e str, check: &str) -> Option<&'e str> {
    if check.is_empty() {
        return None;
    }
    edits.lines().rev().find_map(|l| l.strip_prefix(PROPOSAL)?.strip_prefix(check)?.strip_prefix(' '))
}

/// A detached check's asks of `check` delivered (`members`, the drone's message it judged `said`), as
/// `queued` and a wake (listen.rs, `commit_asks`) mark them: `#borg-asked` then `#borg-live` (with `via`
/// when a wake carried them) in the state file, the pair after the judged message in the .edits file,
/// the work before the questions (`pending`), so the next stop records the drone's answer
/// (`note_answer`); each recorded as asked on channel live (`record_asked`); the cost line, `event` the
/// hook's or `wake`; and the stat.
fn mark_late(session: &str, input: &Value, check: &str, members: &[&conscience::Challenge], said: &str, event: &str, chars: usize) {
    let list = members.iter().map(|c| c.id.as_str()).collect::<Vec<_>>().join(",");
    let via = if event == WAKE_EVENT { format!(" via={WAKE_EVENT}") } else { String::new() };
    let marker = format!("#borg-asked {list}{}\n#borg-live {list} ms={}{via}", tag(check), learn::now_ms());
    append(session, &marker);
    let _ = crate::fence::append(&edits_file(session), format!("{said}\n{marker}\n").as_bytes());
    record_asked(session, input, members, "live", check);
    log_cost(session, &format!("late event={event} questions={} chars={chars}", members.len()));
    crate::stats::count(&learn::home(), crate::stats::LIVE_ASK, session, |e| {
        e.n = members.len() as u64;
        e.lessons = members.iter().map(|c| c.id.clone()).collect();
        e.channel = "live".into();
        e.why = if event == WAKE_EVENT { WAKE_EVENT.into() } else { String::new() };
        // A detached check's asks (live mode's, before 0.7.6, had no mode): stats.rs folds them apart.
        e.mode = crate::check_async::MODE.into();
    });
}

/// Protocol: the event a wake's delivery of asks is logged under (`mark_late`: the cost line's `event=`,
/// `#borg-live … via=wake`, the stat's why).
const WAKE_EVENT: &str = "wake";

/// Protocol: the id a wake and an answer's `shown_ids` name a detached check's ask by,
/// `L@<check>:<lesson>` (listen.rs): beside message ids (msg.rs `is_id`), never one.
#[must_use]
pub(crate) fn lesson_wake_id(check: &str, lesson: &str) -> String {
    format!("L@{check}:{lesson}")
}

/// The check and the lesson of a wake id (`lesson_wake_id`); None for any other id.
#[must_use]
pub(crate) fn lesson_of_wake_id(id: &str) -> Option<(&str, &str)> {
    id.strip_prefix("L@")?.split_once(':').filter(|(check, lesson)| !check.is_empty() && !lesson.is_empty())
}

/// The asks a wake has taken from the `.queued` file and not yet delivered (`reserve_asks`):
/// `<s>.queued.wake`, `ASK_NEXT` lines, under the `.queued` file's lock. Delivered by the wake
/// (`commit_asks`), or put back (`release_asks`) when the wake never went in.
fn reserved_file(session: &str) -> PathBuf {
    state_file(session).with_extension("queued.wake")
}

/// The detached checks' asks waiting in the `.queued` file (`ASK_NEXT` lines whose check left its judged
/// message, `PROPOSAL`), as `queued` would deliver them: each check with its lesson ids, in queue order.
/// A wake carries them (listen.rs).
#[must_use]
pub(crate) fn asks_waiting(session: &str) -> Vec<(String, Vec<String>)> {
    let text = std::fs::read_to_string(queued_file(session)).unwrap_or_default();
    if !text.lines().any(|l| queue_line(l).0 == Queued::Ask) {
        return Vec::new();
    }
    let edits = std::fs::read_to_string(edits_file(session)).unwrap_or_default();
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for (route, ids, check) in text.lines().map(queue_line) {
        if route != Queued::Ask || proposal_of(&edits, check).is_none() {
            continue;
        }
        match out.iter_mut().find(|(c, _)| c == check) {
            Some((_, have)) => {
                for id in ids {
                    if !have.iter().any(|h| h == id) {
                        have.push(id.to_string());
                    }
                }
            }
            None => out.push((check.to_string(), ids.into_iter().map(String::from).collect())),
        }
    }
    out
}

/// A wake's asks, taken off the `.queued` file into the reserved file (`reserved_file`) under the
/// queue's lock, so no prompt delivers them meanwhile (`queued`); with the text the wake carries
/// (conscience.rs `render_late_for` per check, as `queued` renders them; `fence`: the session's harness's
/// `Caps::declaration_fence`) and their wake ids
/// (`lesson_wake_id`). Only the asks of `wanted` still waiting, deliverable and not done
/// (`done_in`, as `queued` drops them) are taken, each lesson once: the rest stay for the next prompt's
/// delivery and its records. None when none is taken, and while a detached check of the session runs
/// (check_async.rs `running`): it may grade a waiting ask again against newer work (`supersede`), so a
/// wake never carries a question that work settled; the waiter looks again once that check writes
/// `<s>.checked`.
#[must_use]
pub(crate) fn reserve_asks(session: &str, wanted: &[(String, Vec<String>)], fence: bool) -> Option<(String, Vec<String>)> {
    if crate::check_async::running(session) {
        return None;
    }
    let all = lessons(session);
    let state = std::fs::read_to_string(state_file(session)).unwrap_or_default();
    let done = done_in(&state, &early_acted(session, &all, "", None));
    let ok =
        |check: &str, id: &str| wanted.iter().any(|(c, ids)| c == check && ids.iter().any(|i| i == id)) && !done.contains(id) && all.iter().any(|c| c.id == id);
    let q = queued_file(session);
    let mut taken: Vec<(String, Vec<String>)> = Vec::new();
    live::locked(&q, || {
        let Ok(text) = std::fs::read_to_string(&q) else { return };
        let mut kept = String::new();
        let mut moved = String::new();
        // A lesson waiting under two checks' lines goes once (the first); the other line keeps it, and
        // the prompt drops it there as delivered (`queued`).
        let mut once: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for line in text.lines() {
            let (route, ids, check) = queue_line(line);
            let (mine, rest): (Vec<&str>, Vec<&str>) = ids.iter().copied().partition(|i| route == Queued::Ask && ok(check, i) && once.insert(*i));
            let Some(prefix) = ASK_NEXT.iter().find(|p| line.starts_with(**p)).filter(|_| !mine.is_empty()) else {
                kept.push_str(&format!("{line}\n"));
                continue;
            };
            moved.push_str(&format!("{prefix}{}{}\n", mine.join(","), tag(check)));
            if !rest.is_empty() {
                kept.push_str(&format!("{prefix}{}{}\n", rest.join(","), tag(check)));
            }
            taken.push((check.to_string(), mine.into_iter().map(String::from).collect()));
        }
        if taken.is_empty() {
            return;
        }
        let r = reserved_file(session);
        let wrote = std::fs::OpenOptions::new().create(true).append(true).open(&r).and_then(|mut f| f.write_all(moved.as_bytes()));
        let tmp = q.with_extension(format!("queued.{}.new", std::process::id()));
        let swapped =
            wrote.and_then(|()| if kept.is_empty() { std::fs::remove_file(&q) } else { std::fs::write(&tmp, &kept).and_then(|()| std::fs::rename(&tmp, &q)) });
        if swapped.is_err() {
            // The queue stays whole: the reserved copy goes, nothing is taken.
            let _ = std::fs::remove_file(&tmp);
            let _ = unreserve(&r, &moved);
            taken.clear();
        }
    });
    if taken.is_empty() {
        return None;
    }
    let edits = std::fs::read_to_string(edits_file(session)).unwrap_or_default();
    let mut parts = Vec::new();
    let mut wake = Vec::new();
    for (check, ids) in &taken {
        let members: Vec<&conscience::Challenge> = ids.iter().filter_map(|i| all.iter().find(|c| &c.id == i)).collect();
        parts.push(conscience::render_late_for(&members, &one_line(proposal_of(&edits, check).unwrap_or_default(), LATE_EXCERPT), fence));
        wake.extend(ids.iter().map(|id| lesson_wake_id(check, id)));
    }
    Some((parts.join("\n\n"), wake))
}

/// `moved` (lines of the reserved file `r`) out of it again: the rest of `r` stays.
fn unreserve(r: &Path, moved: &str) -> std::io::Result<()> {
    let text = std::fs::read_to_string(r).unwrap_or_default();
    let rest = text.strip_suffix(moved).unwrap_or(&text);
    if rest.is_empty() { std::fs::remove_file(r) } else { std::fs::write(r, rest) }
}

/// Takes the reserved asks the wake ids `ids` name (`lesson_wake_id`; None: all) off the reserved file,
/// under the queue's lock: each check's ids taken, in reserve order. `then` carries them out under the
/// same lock, before they leave the reserved file: a reader without the lock (`askable`, `decide`'s
/// `had`) finds each ask reserved, delivered or queued again, never in none of them. `then` must not
/// take the queue's lock (an flock held twice by one process waits on itself). When `then` fails (false:
/// a full or read-only state directory) the asks stay reserved, none taken: a release that wrote nothing
/// never loses them (reclaimed later, or recorded `never_delivered` at the session's end).
///
/// The write fences `then`'s records go under (the state directory's and the store's, fence.rs) are
/// taken before the queue's lock, so this never waits for an erase while it holds the lock a prompt's
/// hook takes (fence.rs "Lock order"). One not taken (an erase held it past the wait) leaves `then`'s
/// writes there to try once and skip.
fn take_reserved(session: &str, ids: Option<&[String]>, then: impl FnOnce(&[(String, Vec<String>)]) -> bool) -> Vec<(String, Vec<String>)> {
    let q = queued_file(session);
    let r = reserved_file(session);
    let named = |check: &str, id: &str| ids.is_none_or(|ids| ids.iter().any(|w| lesson_of_wake_id(w) == Some((check, id))));
    let mut taken: Vec<(String, Vec<String>)> = Vec::new();
    let _fences = (crate::fence::around(&q).ok(), crate::fence::shared(&learn::home()).ok());
    live::locked(&q, || {
        let Ok(text) = std::fs::read_to_string(&r) else { return };
        let mut kept = String::new();
        for line in text.lines() {
            let (_, ids, check) = queue_line(line);
            let (mine, rest): (Vec<&str>, Vec<&str>) = ids.iter().copied().partition(|i| named(check, i));
            if !rest.is_empty() {
                kept.push_str(&format!("{}{}{}\n", ASK_NEXT[0], rest.join(","), tag(check)));
            }
            if !mine.is_empty() {
                taken.push((check.to_string(), mine.into_iter().map(String::from).collect()));
            }
        }
        if taken.is_empty() {
            return;
        }
        if !then(&taken) {
            taken.clear();
            return;
        }
        let _ = if kept.is_empty() { std::fs::remove_file(&r) } else { std::fs::write(&r, &kept) };
    });
    taken
}

/// A wake that went in (listen.rs) delivered the reserved asks `ids` names (`lesson_wake_id`): each
/// check's marked and recorded as `queued` marks a delivered one (`mark_late`, event `wake`; `cwd` the
/// session's, for the records' repo; its size as `reserve_asks` rendered it, `fence` the same), then off
/// the reserved file. The lessons it delivered; none already taken (an earlier answer, `release_asks`).
pub(crate) fn commit_asks(session: &str, cwd: &str, ids: &[String], fence: bool) -> Vec<String> {
    let all = lessons(session);
    let edits = std::fs::read_to_string(edits_file(session)).unwrap_or_default();
    let input = json!({"session_id": session, "cwd": cwd});
    let mut out = Vec::new();
    take_reserved(session, Some(ids), |taken| {
        for (check, ids) in taken {
            let members: Vec<&conscience::Challenge> = ids.iter().filter_map(|i| all.iter().find(|c| &c.id == i)).collect();
            let said = proposal_of(&edits, check).unwrap_or_default();
            let chars = conscience::render_late_for(&members, &one_line(said, LATE_EXCERPT), fence).len();
            mark_late(session, &input, check, &members, said, WAKE_EVENT, chars);
            out.extend(members.iter().map(|c| c.id.clone()));
        }
        true
    });
    out
}

/// The reserved asks `ids` names (None: all of them) back on the `.queued` file: the wake never went
/// in, so the next prompt or wake delivers them. At a waiter's start and end every reserved ask goes
/// back (a waiter that ended or died with one reserved; `reclaim_reserved`). The wake ids put back; none
/// when the queue could not be written (they stay reserved, `take_reserved`).
pub(crate) fn release_asks(session: &str, ids: Option<&[String]>) -> Vec<String> {
    let q = queued_file(session);
    let taken = take_reserved(session, ids, |taken| {
        // Appended as `enqueue_all` does, under the lock `take_reserved` holds.
        let lines: String = taken.iter().map(|(check, ids)| format!("{}{}{}\n", ASK_NEXT[0], ids.join(","), tag(check))).collect();
        std::fs::OpenOptions::new().create(true).append(true).open(&q).and_then(|mut f| f.write_all(lines.as_bytes())).is_ok()
    });
    taken.iter().flat_map(|(check, ids)| ids.iter().map(|id| lesson_wake_id(check, id))).collect()
}

/// The reserved asks back on the queue (`release_asks`) when no waiter of the session runs (listen.rs
/// `waiter_runs`): one that ended or died with a wake unanswered never delivers them, and until they are
/// back no prompt delivers them and no check grades them again (`askable`). At a prompt or tool call
/// (`queued`) and a detached check's stop.
fn reclaim_reserved(session: &str) {
    if reserved_file(session).exists() && !crate::listen::waiter_runs(&learn::home(), session) {
        release_asks(session, None);
    }
}

/// At the session's end: whatever still waits in the `.queued` file was never delivered
/// (`never_delivered`, outcome.rs `DELIVERY`). Read, not taken: a resumed session still gets it at its
/// next prompt, and that delivery's record supersedes this one.
fn note_never_delivered(session: &str, input: &Value) {
    // And the asks a wake reserved that never went in (`reserve_asks`). Under the queue's lock: a
    // detached check queues before it (and is read here) or finds the session ended (`enqueue_all`).
    let text = live::locked(&queued_file(session), || {
        std::fs::read_to_string(queued_file(session)).unwrap_or_default() + &std::fs::read_to_string(reserved_file(session)).unwrap_or_default()
    });
    for line in text.lines() {
        let (route, ids, check) = queue_line(line);
        let channel = match route {
            Queued::Ask => "live",
            Queued::Instead | Queued::Free => "queued",
            Queued::Placebo => outcome::PLACEBO,
        };
        record_route(session, input, check, ids.into_iter().map(String::from).collect(), channel, outcome::ROUTE_NEVER, "session ended");
    }
}

/// For each of `ids`, its value on the latest `prefix` line (`#borg-p `, `#borg-pf `) tagged `check`;
/// empty when any of them has none there (unknown, never a guess).
fn tagged_p(state: &str, prefix: &str, check: &str, ids: &[&str]) -> Vec<f64> {
    let mut seen: std::collections::HashMap<&str, f64> = std::collections::HashMap::new();
    for line in state.lines().filter_map(|l| l.strip_prefix(prefix)) {
        let (items, at) = tagged(line);
        if at != Some(check) {
            continue;
        }
        for (id, p) in items.split(',').filter_map(|it| it.rsplit_once('=')) {
            if let Ok(p) = p.trim().parse::<f64>() {
                seen.insert(id.trim(), p);
            }
        }
    }
    ids.iter().map(|i| seen.get(i).copied()).collect::<Option<Vec<f64>>>().unwrap_or_default()
}

/// Lessons, each with the check that routed it.
type Pairs<'a> = Vec<(&'a conscience::Challenge, &'a str)>;

/// Where a lesson the queue drops at delivery came from and why: its check, channel, route (outcome.rs
/// `ROUTES`) and reason.
type Drop<'a> = (&'a str, &'static str, &'static str, &'static str);

/// The waiting graded lessons, once (`queued_file`): the asks a check queued (`ASK_NEXT`) unless done
/// (`done_in`, the definition its check's pool used), handed over all and first and marked and recorded
/// as asks on channel live (`record_asked`), a detached check's as questions about the turn it judged
/// (`PROPOSAL`, conscience.rs `render_late_for`, that message the work before them in the .edits file, as
/// before a block), a live check's from before 0.7.6 with the free lessons; the free lessons not asked or handed over in
/// the session yet (`had_in`), those in place of a question (`INSTEAD_NEXT`, `LEGACY_INSTEAD`) all and next, the
/// others as many as one early delivery fits beside them (`conscience::render_owing`); and last the
/// placebos not shown meanwhile (asked or handed over, now or before; one the budget cut stays a placebo),
/// never shown but marked for the judge (`#borg-placebo`, judged as a free delivery is). Free deliveries
/// are marked `#borg-queued <ids> @<check>` in the state and .edits files (after the work so far, `WORK`),
/// so neither this queue nor early delivery repeats them, and Stop treats them as early lessons (done once
/// acted on); an `asked` outcome per routing check with channel queued and that check's free propensity
/// (`#borg-pf`, `record_delivery`). Every lesson of the queue gets its `delivery` record: asked, free,
/// placebo, or dropped and why.
fn queued(so_far: &SoFar, hook_event: &str, session: &str, input: &Value) -> Option<String> {
    reclaim_reserved(session);
    let text = take_queue(session)?;
    let all = lessons(session);
    let state = std::fs::read_to_string(state_file(session)).unwrap_or_default();
    let had = had_in(&state);
    let mut done: Option<std::collections::HashSet<&str>> = None;
    let mut lines: Vec<(Queued, Vec<&str>, &str)> = text.lines().map(queue_line).collect();
    // Asks, then free lessons in place of questions, then the other free ones, then placebos
    // (`Queued`'s order), each in its lines' order.
    lines.sort_by_key(|l| l.0);
    let placebos = lines.iter().position(|l| l.0 == Queued::Placebo).unwrap_or(lines.len());
    // The messages detached checks judged (`PROPOSAL`), read only when an ask waits.
    let edits = if lines.iter().any(|l| l.0 == Queued::Ask) { std::fs::read_to_string(edits_file(session)).unwrap_or_default() } else { String::new() };
    // A detached check's asks (`late`), apart from the lessons the free delivery renders (`wanted`).
    let (mut wanted, mut placebo, mut late): (Pairs, Pairs, Pairs) = (Vec::new(), Vec::new(), Vec::new());
    let mut dropped: Vec<(Drop, &str)> = Vec::new();
    // The first `owed` of `wanted`: the legacy asks (its first `asks`) and the free lessons in place of
    // questions, which sort first.
    let (mut owed, mut asks) = (0, 0);
    for (route, ids, check) in &lines[..placebos] {
        let channel = if *route == Queued::Ask { "live" } else { "queued" };
        for &id in ids {
            let Some(c) = all.iter().find(|c| c.id == id) else {
                dropped.push(((check, channel, outcome::ROUTE_DROPPED_DONE, "not deliverable"), id));
                continue;
            };
            let why = if wanted.iter().chain(&late).any(|(c, _)| c.id == id) {
                Some("queued twice")
            } else if *route == Queued::Ask {
                done.get_or_insert_with(|| done_in(&state, &early_acted(session, &all, "", None))).contains(id).then_some("done")
            } else {
                had.contains(id).then_some("given before")
            };
            match why {
                Some(why) => dropped.push(((check, channel, outcome::ROUTE_DROPPED_DONE, why), id)),
                None if *route == Queued::Ask && proposal_of(&edits, check).is_some() => late.push((c, check)),
                None => {
                    owed += usize::from(*route != Queued::Free);
                    asks += usize::from(*route == Queued::Ask);
                    wanted.push((c, check));
                }
            }
        }
    }
    let free: Vec<&conscience::Challenge> = wanted.iter().map(|(c, _)| *c).collect();
    let shown = conscience::render_owing(&free, &[], owed);
    let n = shown.as_ref().map_or(0, |(_, n)| *n);
    dropped.extend(wanted[n..].iter().map(|(c, check)| ((*check, "queued", outcome::ROUTE_DROPPED_CHARS, "budget"), c.id.as_str())));
    // A placebo is a lesson the drone was not shown: decided against what this delivery shows (the free
    // lessons within the budget) and what it was shown before.
    for (_, ids, check) in &lines[placebos..] {
        for &id in ids {
            let Some(c) = all.iter().find(|c| c.id == id) else {
                dropped.push(((check, outcome::PLACEBO, outcome::ROUTE_DROPPED_DONE, "not deliverable"), id));
                continue;
            };
            let why = if placebo.iter().any(|(c, _)| c.id == id) {
                Some("queued twice")
            } else {
                (wanted[..n].iter().chain(&late).any(|(c, _)| c.id == id) || had.contains(id)).then_some(outcome::DROPPED_DELIVERED)
            };
            match why {
                Some(why) => dropped.push(((check, outcome::PLACEBO, outcome::ROUTE_DROPPED_DONE, why), id)),
                None => placebo.push((c, check)),
            }
        }
    }
    let mut parts: Vec<String> = Vec::new();
    let mut markers: Vec<String> = Vec::new();
    // A detached check's asks, first and all (owed, as the block they replace), one delivery per check
    // naming the turn it judged; its marker pair after that turn's message in the .edits file, the work
    // before the questions (`pending`), so the next stop records the drone's answer (`note_answer`).
    for (check, ids) in by_check(&late) {
        let members: Vec<&conscience::Challenge> = ids.iter().filter_map(|i| late.iter().find(|(c, _)| c.id == *i).map(|(c, _)| *c)).collect();
        let said = proposal_of(&edits, check).unwrap_or_default();
        let text = conscience::render_late_for(&members, &one_line(said, LATE_EXCERPT), so_far.h.caps().declaration_fence);
        mark_late(session, input, check, &members, said, hook_event, text.len());
        so_far.late.borrow_mut().extend(ids.iter().map(|id| lesson_wake_id(check, id)));
        parts.push(text);
    }
    if let Some((text, n)) = shown {
        // The legacy asks, all shown (owed): one write per check, `#borg-live` right after its
        // `#borg-asked` (`pending` reads the pair as a live ask).
        let now = learn::now_ms();
        for (check, ids) in by_check(&wanted[..asks]) {
            let list = ids.join(",");
            markers.push(format!("#borg-asked {list}{}\n#borg-live {list} ms={now}", tag(check)));
            let members: Vec<&conscience::Challenge> = ids.iter().filter_map(|i| free.iter().find(|c| c.id == *i).copied()).collect();
            record_asked(session, input, &members, "live", check);
        }
        for (check, ids) in by_check(&wanted[asks..n]) {
            markers.push(format!("#borg-queued {}{}", ids.join(","), tag(check)));
            let delivered: Vec<&conscience::Challenge> = ids.iter().filter_map(|i| free.iter().find(|c| c.id == *i).copied()).collect();
            // The routing check's chance of handing each over free; 1 on an older binary's line (the
            // fixed rule's certain hand-over).
            let p = if check.is_empty() { vec![1.0; ids.len()] } else { tagged_p(&state, "#borg-pf ", check, &ids) };
            record_delivery(session, input, &delivered, "queued", check, p, Vec::new(), Vec::new());
        }
        record_routes(session, input, &wanted[asks..n], "queued", outcome::ROUTE_FREE, "");
        log_cost(session, &format!("free event={hook_event} lessons={n} chars={} graded dropped={}", text.len(), wanted.len() - n));
        crate::stats::count(&learn::home(), crate::stats::QUEUED_FREE, session, |e| {
            e.n = n as u64;
            e.lessons = wanted[..n].iter().map(|(c, _)| c.id.clone()).collect();
            e.channel = "queued".into();
        });
        parts.push(text);
    }
    // Placebos: nothing reaches the drone; the next judge call sees each as it would a free delivery.
    for (check, ids) in by_check(&placebo) {
        markers.push(format!("#borg-placebo {}{}", ids.join(","), tag(check)));
    }
    record_routes(session, input, &placebo, outcome::PLACEBO, outcome::ROUTE_PLACEBO, "");
    if !markers.is_empty() {
        let markers = markers.join("\n");
        append(session, &markers);
        note_work(session, so_far, &markers);
    }
    let mut groups: Vec<(Drop, Vec<String>)> = Vec::new();
    for (key, id) in dropped {
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, ids)) => ids.push(id.to_string()),
            None => groups.push((key, vec![id.to_string()])),
        }
    }
    for ((check, channel, route, why), ids) in groups {
        record_route(session, input, check, ids, channel, route, why);
    }
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// This turn's work so far (harness `work_so_far`): from the transcript where the harness
/// writes one, else the turn's tool calls (`turn_file`): no prose.
fn work_so_far(h: &dyn Harness, input: &Value) -> String {
    let session = input.get("session_id").and_then(Value::as_str).unwrap_or("unknown");
    harness::work_so_far(h.caps(), input, &turn_file(session), EVIDENCE_CHARS)
}

/// One hook's work so far (`work_so_far`), read when a delivery first needs it and then shared: the free
/// deliveries and placebos of one prompt or tool call write the same work line (`note_work`)
/// from one read of the transcript, and a hook that delivers nothing reads none.
struct SoFar<'a> {
    h: &'a dyn Harness,
    input: &'a Value,
    text: std::cell::OnceCell<String>,
    /// The detached checks' asks this hook delivered, as wake ids (`lesson_wake_id`): its answer's
    /// `shown_ids` (`free_context_with`).
    late: std::cell::RefCell<Vec<String>>,
}

impl<'a> SoFar<'a> {
    fn new(h: &'a dyn Harness, input: &'a Value) -> Self {
        SoFar { h, input, text: std::cell::OnceCell::new(), late: std::cell::RefCell::default() }
    }

    fn get(&self) -> &str {
        self.text.get_or_init(|| work_so_far(self.h, self.input))
    }
}

/// This turn's tool calls, one `[tool] touch` line each, and their edit text: the work so far where the
/// harness sends no transcript. Emptied at each prompt.
fn turn_file(session: &str) -> PathBuf {
    state_file(session).with_extension("turn")
}

/// One open queen question for the engineer (queen.rs `deliver`), at the first prompt of the session
/// where one of its work repos (the cwd's and the touched ones, systems.rs `work_repos`) has one: never
/// another repo's. Its commands run this binary in the session's `cwd`, wherever the drone's shell has
/// gone since. 0 model calls; fails open. Off with `BORG_QUEEN_ASK=off` or `BORG_LEARN=off` (nothing
/// recorded; eval drones cannot answer), and in the eval modes BORG_ONLY and BORG_CRITIC.
fn queen_ask(h: &dyn Harness, session: &str, cwd: &str) -> Option<String> {
    if !learning() || !crate::queen::ask_enabled() || std::env::var_os("BORG_ONLY").is_some() || std::env::var_os("BORG_CRITIC").is_some() {
        return None;
    }
    let repos = || {
        let mut repos = crate::systems::work_repos(&std::fs::read_to_string(where_file(session)).unwrap_or_default());
        let here = repo_of(cwd);
        if !here.is_empty() && !repos.contains(&here) {
            repos.insert(0, here);
        }
        repos
    };
    let scope = if cwd.is_empty() { String::new() } else { format!(" --dir {}", crate::queen::sh_quote(cwd)) };
    let mut q = crate::queen::deliver(&learn::home(), session, repos, &scope, learn::now_ms())?;
    if let Ok(exe) = std::env::current_exe() {
        q = q.run_by(&crate::queen::sh_quote(&exe.display().to_string()));
    }
    let text = crate::queen::render_delivery(&q, h.caps().question_dialog);
    log_cost(session, &format!("free event=UserPromptSubmit queen={} chars={}", q.id, text.len()));
    Some(text)
}

/// The free context of a prompt or touch: waiting graded lessons first, then an early delivery.
fn free_context(h: &dyn Harness, hook_event: &str, session: &str, input: &Value, text: &str) -> Option<Value> {
    free_context_with(&SoFar::new(h, input), hook_event, session, text, None)
}

/// `free_context` plus `extra` (a queen question) last.
/// The answer names the detached checks' asks it delivered in `"shown_ids"` (`lesson_wake_id`), as it
/// names the messages it shows (msg.rs `deliver`): an adapter drops a wake it holds for them
/// (listen.rs), and `harness::for_harness` strips the key where no adapter reads it.
fn free_context_with(so_far: &SoFar<'_>, hook_event: &str, session: &str, text: &str, extra: Option<String>) -> Option<Value> {
    let input = so_far.input;
    let parts: Vec<String> =
        [queued(so_far, hook_event, session, input), early(so_far.h, so_far, hook_event, session, input, text), extra].into_iter().flatten().collect();
    let mut out = event_context(hook_event, &parts)?;
    let late = so_far.late.take();
    if !late.is_empty() {
        out["shown_ids"] = json!(late);
    }
    Some(out)
}

fn event_context(event: &str, parts: &[String]) -> Option<Value> {
    (!parts.is_empty()).then(|| json!({"hookSpecificOutput": {"hookEventName": event, "additionalContext": parts.join("\n\n")}}))
}

/// What one model check of the work decided (`check`).
enum Verdict {
    /// The free gate skipped the model call: the score, or `noedit`.
    Skip(String),
    /// The model gave no answer: fail open.
    Failed,
    /// The ids to ask, in a block at the stop.
    Ask(Vec<String>),
}

/// The work a check judges, as the stop reads it.
struct Work<'a> {
    /// Every lesson of the session it may deliver (the ungraded widening looks here).
    all: &'a [conscience::Challenge],
    /// `all` and the absorbed lessons withheld from it (`judged`): the judge's pending lessons look here,
    /// so a delivery made before an absorb still gets its verdict.
    judged: &'a [conscience::Challenge],
    /// The lessons that may be asked: not done (`done_in`), not decided already (waiting in the queue to
    /// be asked or handed over, `waiting_in`), not of another system.
    challenges: &'a [conscience::Challenge],
    done: &'a std::collections::HashSet<&'a str>,
    /// The state file as read before the check.
    state: &'a str,
    /// The state file plus the drone's work text: the gate finds the turn in it by its markers; the pool
    /// and the model read it without them (`conscience::work_text`).
    context: &'a str,
    scope_text: &'a str,
    /// The drone's message for the judge (`pending`): its final message at the stop.
    message: &'a str,
    /// BORG_STOP_GATE=edits: whether the turn changed anything.
    changed: bool,
    /// Whether this check judges the pending lessons: not while another (the session-end judge, holding
    /// the session lock) may be judging the same ones.
    judge: bool,
    /// The harness's stop budget (none: the model's own limit) and when the hook started: the model call
    /// gets what is left of it when it starts (live.rs `call_limit`).
    budget: Option<std::time::Duration>,
    started: std::time::Instant,
    /// A detached check's own limit for its model call (check_async.rs `call_limit`), in place of the
    /// stop's (`budget`); it decides on channel live and queues its asks for the next prompt
    /// (`settle`). None at the stop.
    detached: Option<std::time::Duration>,
    /// A detached check's .edits length at its stop (check_async.rs `Job::edits`): what its judge reads
    /// (`pending_upto`). None at the stop: all of it.
    edits: Option<usize>,
    /// This check's id (select.rs `check_id`), computed once when it started: on its `graded` record and
    /// on every marker of what it routed.
    check: &'a str,
    /// The selection summary beside the lessons file, read at the check's start (select/summary.rs
    /// `refresh`): what sizes the pool before the model call, and what a decision by a policy that reads
    /// no gate reads; a learned decision reads it again, under the store's decision lock (`decide`).
    summary: &'a crate::select::summary::Summary,
    /// The store's ranking (rank.rs `load`, beside the lessons file, read once at the check's start):
    /// None, or a model the hooks do not use (rank.rs `RankModel::in_use`: at its prior, or reverted by
    /// its measured value), is today's order (`pool`).
    rank: Option<&'a crate::rank::RankModel>,
    /// When its stop ran (a detached check's job's `stop_ms`): what a learned order reads of the outcomes
    /// is what came before it, read once for the order and the pool log (pools.rs `before`).
    stop_ms: i64,
}

impl Work<'_> {
    /// The model call's limit when it starts: a detached check's own, else what the stop's budget leaves
    /// (live.rs `call_limit`).
    fn limit(&self) -> std::time::Duration {
        self.detached.unwrap_or_else(|| live::call_limit(self.budget, self.started.elapsed()))
    }

    /// The channel the check decides on: `stop`, or `live` for a detached check, whose asks reach the
    /// drone at its next prompt or tool call (select/summary.rs reads `live` as asked, no block).
    fn channel(&self) -> &'static str {
        if self.detached.is_some() { "live" } else { "stop" }
    }
}

/// What a check's `graded` record says of its pool and its model call (`record_graded`).
struct Call<'a> {
    /// Lessons the pool allowed, and those shown in the order they filled its budget (whole.rs
    /// `select`; the shortlist's order without the whole pool).
    eligible: usize,
    order: &'a [&'a conscience::Challenge],
    /// The tail sample shown after the pool (whole.rs `tail`): each lesson with its place in the full
    /// fill order (`order.len()` + its place among the lessons the budget dropped), and each one's
    /// chance of the draw (0 without a tail).
    tail: &'a [(usize, &'a conscience::Challenge)],
    pt: f64,
    /// The boundary draw shown after the pool (whole.rs `explore`), each lesson with its place in the
    /// full fill order: an apply's fill position, never a tail lesson's or one the summary folds.
    boundary: &'a [(usize, &'a conscience::Challenge)],
    /// The pool's token budget the check filled to (0 without the whole pool), outcome.rs `budget`.
    budget: usize,
    model: &'a str,
    prompt_hash: String,
    dur_ms: u64,
    /// The call's cost as the CLI reported it (0 for a failed call).
    usd: f64,
    /// The compact prompt's lesson line format (whole.rs `line_format`), empty without it; the answer's
    /// design moves, and per apply its why (aligned with the record's applies): outcome.rs `line`,
    /// `moves`, `whys`.
    line: &'static str,
    moves: Vec<String>,
    whys: Vec<String>,
}

/// The consequence model's check of `w` at the stop: the free gate (`gate`), the pool (with its tail
/// sample, whole.rs `tail`; `pool`), one graded call that also judges the pending lessons (`call`), and
/// the graded split (select.rs `graded_under`), decided and recorded as one step (`settle`, `decide`:
/// under the store's decision lock for the learned policy, which carries out a decision only once its
/// record landed where its gate is folded from). Its decision is logged before anything carries it out
/// (the `graded` record, then `#borg-graded`, `#borg-select`, `#borg-p`, `#borg-pf` in one write, then
/// the queue): a hook killed in between asks nothing and leaves no marker of an unlogged decision. The
/// free lessons and the placebos wait in the `.queued` file; what to ask is returned. Logged as `check`.
fn check(session: &str, input: &Value, w: &Work) -> Verdict {
    if let Some(score) = gate(w.challenges, w.context, w.changed) {
        return Verdict::Skip(score);
    }
    // What the pool and the model read: the work, without the state file's bookkeeping lines.
    let text = conscience::work_text(w.context);
    let pool = match pool(session, w, &text) {
        Ok(pool) => pool,
        Err(skip) => return skip,
    };
    let called = call(session, input, w, &pool, &text);
    settle(session, input, w, pool, called, None).verdict
}

/// The free gate (prefilter.rs): a turn whose words touch none of `challenges` costs no model call; the
/// conscience then asked nothing. BORG_STOP_GATE=edits instead: a turn that changed nothing costs no
/// model call. Why it skips (the score, or `noedit`); None when the model is asked.
fn gate(challenges: &[conscience::Challenge], context: &str, changed: bool) -> Option<String> {
    if prefilter::edits_gate() { (!changed).then(|| "noedit".to_string()) } else { prefilter::skip(challenges, context).map(|score| format!("{score:.2}")) }
}

/// What a check shows its model (`pool`).
struct Pool<'a> {
    /// The lessons shown: the pool's, then the boundary's and the tail sample's.
    shortlist: Vec<&'a conscience::Challenge>,
    /// `Call`'s fields: the lessons the pool allowed, those shown in fill order, the tail sample and
    /// its chance, the boundary draw, the pool's token budget.
    eligible: usize,
    order: Vec<&'a conscience::Challenge>,
    tail: Vec<(usize, &'a conscience::Challenge)>,
    pt: f64,
    boundary: Vec<(usize, &'a conscience::Challenge)>,
    budget: usize,
    /// The whole pool (whole.rs `on`), not the shortlist.
    whole: bool,
    /// The pending lessons the call judges (`pending`).
    judging: Judging<'a>,
    /// What a detached check logs of its pool beside its record (pools.rs), None without the whole
    /// pool; and the work text the pool read, which its shadow scores read again after the call.
    rows: Option<crate::pools::Rows<'a>>,
    text: String,
}

/// The pool of `w` over its work `text` (`Pool`); `Err` with the skip when there is nothing to ask and
/// no question to judge.
fn pool<'a>(session: &str, w: &Work<'a>, text: &str) -> Result<Pool<'a>, Verdict> {
    // BM25's top 30, plus lessons the vector index finds that word matching missed (vectors.rs; here only,
    // where the model call dwarfs loading the embedder). Top 30 found as much as top 20 + vectors; both
    // together find the most (internal evaluation "vectors", not published).
    let started = std::time::Instant::now();
    // `ranked` is `rank_scoped(w.challenges, text, w.scope_text)`: the whole pool's ranking, read once.
    let shortlist_now = |ranked: &[(f64, &'a conscience::Challenge)]| {
        let (list, added) = crate::vectors::shortlist_in(&lessons_path(), w.challenges, ranked, text, w.scope_text, crate::vectors::SHORTLIST);
        if crate::vectors::enabled() {
            log_cost(session, &format!("vectors added={added} ms={}", started.elapsed().as_millis()));
        }
        list
    };
    // The whole pool (whole.rs, default): every lesson the Stop allows, up to a token budget; the
    // shortlist's order decides only when they do not all fit. BORG_STOP_FORMAT=classic asks about that
    // pool in the shortlist's layout (predict::prompt).
    let whole = crate::whole::on();
    let (shortlist, eligible, order, tail, pt, boundary, budget, rows) = if whole {
        let raw = conscience::raw(w.challenges, text);
        let ranked = conscience::rank_raw(w.challenges, raw.clone(), w.scope_text);
        let eligible = crate::whole::eligible(w.challenges, &ranked, w.scope_text);
        let n = eligible.len();
        // The pool's budget: BORG_STOP_POOL_TOKENS when set, else the policy's (select.rs `pool_tokens`:
        // today's `whole::TOKENS` unless the learned policy's gate may risk a larger one that fits the
        // model call's limit).
        let tokens = match std::env::var_os("BORG_STOP_POOL_TOKENS") {
            Some(_) => crate::whole::tokens(),
            None => {
                let limit = w.limit();
                crate::select::pool_tokens(w.summary, Some(u64::try_from(limit.as_millis()).unwrap_or(u64::MAX)), session)
            }
        };
        // Exploration (whole.rs `explore`, plan W3b "Pool"), under every policy: a pool the budget cuts
        // fills its last share by a draw at the boundary of the fill order, and shows a uniform tail
        // sample of the lessons the budget dropped after it (its stable prefix stays), so the yield of
        // fill positions past the budget is measured; each lesson's chance is known (pools.rs).
        let (s, seed) = (crate::whole::boundary_share(), tail_seed(session, w.check, w.summary));
        // Each eligible line costed once (whole.rs `cost` reads the line format at every call, and a fill
        // asks again and again); the same costs fill the pool, replay its chances and log its tokens.
        let costs: std::collections::HashMap<&str, usize> = eligible.iter().map(|c| (c.id.as_str(), crate::whole::cost(c))).collect();
        let cost = |c: &conscience::Challenge| costs.get(c.id.as_str()).copied().unwrap_or_else(|| crate::whole::cost(c));
        // The store's learned order where the store uses it (rank.rs `RankModel::in_use`: learned, not
        // reverted by its measured value) and only where its pool row lands in the model's own store (a
        // detached check with learning on, the outcomes beside the lessons it reads: `records_reach_gate`,
        // as the selection policy guards a learned decision); elsewhere no row would record or measure the
        // order that filled the pool, and today's order fills it.
        let model = w.rank.filter(|m| m.in_use() && w.detached.is_some() && records_reach_gate(&lessons_path()));
        // The outcomes before the stop (pools.rs `before`), read here only for a learned order the budget
        // lets choose, whose key reads Q: then its Q and the pool log's `q` and `mv` are one value. Every
        // other pool's log reads them after the check's answer (pools.rs `pooled`), off its path.
        let cut = costs.values().sum::<usize>() > tokens;
        let before = (model.is_some() && cut).then(|| {
            let ids: std::collections::HashSet<&str> = eligible.iter().map(|c| c.id.as_str()).collect();
            crate::pools::before(&graded_log(), session, w.stop_ms, &ids)
        });
        let no_q = std::collections::HashMap::new();
        let q = before.as_ref().map_or(&no_q, |b| &b.q);
        // The store's learned order (rank.rs, `learned_explore`) only where it changes what is shown: a
        // learned model and a pool the budget cuts. Otherwise today's path, as before.
        let learned = model.and_then(|m| learned_explore(m, &eligible, &ranked, (tokens, s, seed), &shortlist_now, q, &cost).map(|l| (m, l)));
        let (e, learned) = match learned {
            Some((m, l)) => (l.e, Some((m, l.moved, l.today))),
            None => (crate::whole::explore_with(eligible, || shortlist_now(&ranked), &ranked, tokens, s, seed, &cost), None),
        };
        let sampled = if e.tail.is_empty() { String::new() } else { format!(" tail={}", e.tail.len()) };
        let order = learned.as_ref().map_or(String::new(), |(m, moved, _)| format!(" rank={} moved={}", m.hash, u8::from(*moved)));
        log_cost(
            session,
            &format!(
                "pool mode=all eligible={n} shown={} budget={}{sampled} boundary={}{order}",
                e.filled.shown.len(),
                if e.filled.fell { "full" } else { "fits" },
                e.boundary.len()
            ),
        );
        // A detached check logs its pool (pools.rs), with the order that filled it; a stop's own check
        // (BORG_ASYNC=off) adds nothing.
        let rows = w.detached.map(|_| {
            let at = crate::pools::Scored { challenges: w.challenges, raw: &raw, ranked: &ranked, budget: tokens, cost: &cost, before };
            let mut rows = crate::pools::Rows::of(&e, at);
            if let Some((m, moved, today)) = learned {
                rows.filled_by(&m.hash, moved, &today);
            }
            rows
        });
        let mut shown = e.filled.shown.clone();
        shown.extend(e.boundary.iter().chain(&e.tail).map(|(_, c)| *c));
        let crate::whole::Explored { filled, tail, pt, boundary, .. } = e;
        (shown, n, filled.order, tail, pt, boundary, tokens, rows)
    } else {
        let list = shortlist_now(&conscience::rank_scoped(w.challenges, text, w.scope_text));
        (list.clone(), list.len(), list, Vec::new(), 0.0, Vec::new(), 0, None)
    };
    // R1: the same call judges what the drone did with lessons delivered earlier this session.
    let judging = if w.judge {
        pending_upto(session, w.state, w.judged, w.message, When::Stop, w.check, w.edits)
    } else {
        Judging { pending: Vec::new(), question: false, crowded: Vec::new() }
    };
    // Nothing to ask and no question to judge (no lesson in the pool, none pending): no model call.
    // Free deliveries alone never pay for a call: they wait for the next one, or `borg learn` settles them.
    if shortlist.is_empty() && !judging.question {
        return Err(Verdict::Skip("empty".into()));
    }
    Ok(Pool { shortlist, eligible, order, tail, pt, boundary, budget, whole, judging, rows, text: text.to_string() })
}

/// What a learned order filled (`learned_explore`): the pool, whether its prefix holds other lessons
/// than today's order puts there (the log's `moved`), and today's fill order (the log's `today`).
struct Learned<'a> {
    e: crate::whole::Explored<'a>,
    moved: bool,
    today: Vec<&'a conscience::Challenge>,
}

/// The pool of `eligible` in the store's learned order `m` (rank.rs) where the order changes what is
/// shown: None when the eligible lessons fit the budget (today's path then, `pool`). `at` holds the
/// budget B, the exploration share s and the draws' seed. The order is today's fill (whole.rs
/// `fill_order`: today's shortlist head, BM25's top `SHORTLIST` then the vector hits, then `ranked`, then
/// the rest newest first) re-sorted by the model, anchored on it (rank.rs `RankModel::anchored`: each
/// lesson's today score lifted to keep today's order, times the model's `ratio` at that anchor), so at
/// the model's prior, or under any model whose key rises with the score alone, the fill is today's
/// exactly, and a hoisted vector hit moves past a neighbour only by its other features' evidence. The prefix
/// fills greedily within ⌊(1 − s)·B⌋ and the boundary and tail draw over what it left as under today's
/// order (whole.rs `explore_with`, at `cost`), so the chances the pool log records are this order's. The
/// features (rank.rs `features`, the one place they are computed) read today's score, the vector hits
/// of today's shortlist (hoisted, so the flag is known for every candidate, as the pool log's `VECTOR`
/// flags them), and each lesson's Q before the stop `q` (pools.rs `before`, the value the log records).
/// `moved` compares the prefix with today's at the same budget and share (no draws). O(L log L).
fn learned_explore<'a>(
    m: &crate::rank::RankModel,
    eligible: &[&'a conscience::Challenge],
    ranked: &[(f64, &'a conscience::Challenge)],
    (tokens, s, seed): (usize, f64, u64),
    shortlist: &Shortlist<'_, 'a>,
    q: &std::collections::HashMap<String, f64>,
    cost: &dyn Fn(&conscience::Challenge) -> usize,
) -> Option<Learned<'a>> {
    use std::collections::{HashMap, HashSet};
    if eligible.iter().map(|c| cost(c)).sum::<usize>() <= tokens {
        return None;
    }
    let list = shortlist(ranked);
    // The shortlist is `ranked`'s top `SHORTLIST`, then the vector hits it added (vectors.rs `extended`).
    let vector: Vec<String> = list.iter().skip(ranked.len().min(crate::vectors::SHORTLIST)).map(|c| c.id.clone()).collect();
    let today = crate::whole::fill_order(eligible, list, ranked);
    let score: HashMap<&str, f64> = ranked.iter().map(|(s, c)| (c.id.as_str(), *s)).collect();
    let scores: Vec<f64> = today.iter().map(|c| score.get(c.id.as_str()).copied().unwrap_or(0.0)).collect();
    // The relative score's base: the best score among the eligible lessons, as the pool log's `top`.
    let top = scores.iter().copied().fold(0.0, f64::max);
    let at = crate::rank::CheckAt { early: false, top, vector: &vector, q: Some(q) };
    let members: Vec<(crate::rank::Member, &str)> =
        today.iter().zip(&scores).map(|(c, s)| (crate::rank::Member::of(&at, *s, c, cost(c)), c.id.as_str())).collect();
    let keyed: Vec<(f64, &'a conscience::Challenge)> = m.anchored(&members, top).into_iter().map(|(i, k)| (k, today[i])).collect();
    let e = crate::whole::explore_with(eligible.to_vec(), Vec::new, &keyed, tokens, s, seed, cost);
    let (today_prefix, _) = crate::whole::take(today.clone(), crate::whole::prefix_tokens(tokens, s), cost);
    let ids = |v: &[&'a conscience::Challenge]| -> HashSet<&'a str> { v.iter().map(|c| c.id.as_str()).collect() };
    let moved = ids(&e.filled.order) != ids(&today_prefix);
    Some(Learned { e, moved, today })
}

/// Today's shortlist of a ranking (`pool`'s `shortlist_now`: BM25's top `vectors::SHORTLIST`, then the
/// vector hits it added).
type Shortlist<'s, 'a> = dyn Fn(&[(f64, &'a conscience::Challenge)]) -> Vec<&'a conscience::Challenge> + 's;

/// The store's ranking for a check (rank.rs `load`, beside the lessons file the check reads): None when
/// there is none or it cannot be used, which is today's order. Fails open.
fn rank_model() -> Option<crate::rank::RankModel> {
    lessons_path().parent().and_then(crate::rank::load)
}

/// A check's model call (`call`): the answer (None: failed), how long it took, and how it was asked.
struct Called {
    pred: Option<predict::Prediction>,
    dur_ms: u64,
    model: String,
    /// The judge section's characters (`predict::judge_section`), the cost line's `chars=`.
    extra: usize,
    graded: bool,
    compact: bool,
}

/// The model call of `w` over `pool` and its work `text`, within `Work::limit`; counted as a `check`
/// (`note_check`; a detached check's once it is done).
fn call(session: &str, input: &Value, w: &Work, pool: &Pool, text: &str) -> Called {
    let model = std::env::var("BORG_PREDICT_MODEL").unwrap_or_default();
    let pend = &pool.judging.pending;
    let extra = predict::judge_section(pend).len();
    let graded = crate::whole::graded();
    let compact = pool.whole && !crate::whole::classic();
    let timeout = w.limit();
    // The work the call shows holds no stripped question's declaration either: this turn's message may
    // be the drone's answer to it.
    let shown_work = without_declarations(text, pend);
    let called = std::time::Instant::now();
    let pred = if compact {
        predict::predict_whole(&shown_work, &pool.shortlist, pend, &model, graded, timeout)
    } else {
        predict::predict(&shown_work, &pool.shortlist, pend, &model, graded, timeout)
    };
    let dur_ms = called.elapsed().as_millis() as u64;
    // A detached check's comes when it is done (`run_job`), with the peak memory of all it did.
    if w.detached.is_none() {
        note_check(session, input, pool.shortlist.len(), dur_ms, pred.as_ref().map(|p| p.cost), None);
    }
    Called { pred, dur_ms, model, extra, graded, compact }
}

/// The `check` event of a model call: the lessons shown, its duration, its cost (None: it failed); a
/// detached check's (`limit`, its call's limit) in mode `async` with the process's peak memory.
fn note_check(session: &str, input: &Value, shown: usize, dur_ms: u64, cost: Option<f64>, limit: Option<std::time::Duration>) {
    stat(session, input, crate::stats::CHECK, |e| {
        e.n = shown as u64;
        e.dur_ms = dur_ms;
        e.usd = cost.unwrap_or(0.0);
        if cost.is_none() {
            e.why = "failed".into();
        }
        if let Some(limit) = limit {
            e.mode = crate::check_async::MODE.into();
            e.rss_kb = crate::check_async::rss_kb();
            e.limit_ms = u64::try_from(limit.as_millis()).unwrap_or(u64::MAX);
        }
    });
}

/// What a detached check (check_async.rs) carries beside a stop's check when it writes its answer, under
/// the session lock: the state file's length at its stop (`offset`), whether the session ended since
/// (`gone`), and the drone's message it judged (`proposal`).
pub(crate) struct Late<'l> {
    pub offset: usize,
    pub gone: bool,
    pub proposal: &'l str,
    /// When its stop ran: what its pool log (pools.rs) reads of the store is what was there before.
    pub stop_ms: i64,
}

/// What a check carried out (`settle`): its verdict (a detached check's asks are queued already), the
/// lessons it handed over free, the waiting asks of earlier checks it took off the queue
/// (`supersede`), and a detached check's pool to log once it let go of the session lock (`PoolLog`).
struct Settled<'a> {
    verdict: Verdict,
    free: Vec<String>,
    superseded: Vec<String>,
    pool: Option<PoolLog<'a>>,
}

/// A detached check's pool and what its call made of it, for its line of the pool log (pools.rs),
/// scored after the check wrote its answer and let go of the session lock (`run_job`, `log_pool`).
struct PoolLog<'a> {
    rows: crate::pools::Rows<'a>,
    text: String,
    applied: Vec<(&'a conscience::Challenge, u8)>,
    pending: Vec<String>,
    line: &'static str,
    model: String,
    prompt_hash: String,
    failed: bool,
    /// Its index among the session's checks, read before its own is counted (check_async.rs `index`).
    idx: u64,
    stop_ms: i64,
}

/// `p`'s line of the pool log (pools.rs `log`) for the check of `w`: the lessons the session had and
/// those in play read from its state at the check.
fn log_pool(session: &str, w: &Work, p: &PoolLog) {
    let delivered = had_in(w.state);
    let in_play: std::collections::HashSet<&str> = delivered.iter().copied().chain(applied_in(w.state)).collect();
    let c = crate::pools::Check {
        session,
        check: w.check,
        idx: p.idx,
        stop_ms: p.stop_ms,
        line: p.line,
        model: &p.model,
        prompt_hash: &p.prompt_hash,
        failed: p.failed,
        applied: &p.applied,
        pending: &p.pending,
        text: &p.text,
        scope_text: w.scope_text,
        challenges: w.challenges,
        delivered: &delivered,
        in_play: &in_play,
        lessons: &lessons_path(),
        outcomes: &graded_log(),
    };
    crate::pools::log(&learn::home(), &p.rows, &c);
}

/// `w`'s answer `called` over `pool`, recorded and carried out (`check`). A detached check (`late`)
/// records no verdict on a lesson settled or delivered again since its stop (`touched_since`): the
/// session-end judge's, or a later delivery's, stands. Its asks wait for the next prompt or tool call
/// (`ASK_NEXT`, its judged message beside them in the .edits file, `PROPOSAL`), after it took the asks
/// of earlier checks it showed its model again off the queue (`supersede`); when the session ended
/// during its call nothing waits, and each routed lesson's `delivery` record says so.
fn settle<'a>(session: &str, input: &Value, w: &Work<'a>, pool: Pool<'a>, called: Called, late: Option<&Late>) -> Settled<'a> {
    let Pool { shortlist, eligible, order, tail, pt, boundary, budget, judging, rows, text, .. } = pool;
    let Called { pred, dur_ms, model, extra, graded, compact } = called;
    let none = |verdict| Settled { verdict, free: Vec::new(), superseded: Vec::new(), pool: None };
    let usd = pred.as_ref().map_or(0.0, |p| p.cost);
    let line = if compact { crate::whole::line_format().name() } else { "" };
    let mut call = Call {
        eligible,
        order: &order,
        tail: &tail,
        pt,
        boundary: &boundary,
        budget,
        model: &model,
        prompt_hash: predict::template_hash(compact, graded),
        dur_ms,
        usd,
        line,
        moves: Vec::new(),
        whys: Vec::new(),
    };
    note_unjudged(session, &judging.crowded, "slots");
    let mut pend = judging.pending;
    if let Some(late) = late {
        let state = std::fs::read_to_string(state_file(session)).unwrap_or_default();
        let since = touched_since(state.get(late.offset..).unwrap_or_default());
        pend.retain(|p| !since.contains(p.lesson.id.as_str()));
    }
    // A detached check's pool, with the applies' grades, for its line of the pool log (`PoolLog`).
    let pending: Vec<String> = pend.iter().map(|p| p.lesson.id.clone()).collect();
    let pool_log = |applied: &[(&'a conscience::Challenge, u8)], failed: bool, prompt_hash: &str| {
        let (rows, late) = (rows?, late?);
        Some(PoolLog {
            rows,
            text,
            applied: applied.to_vec(),
            pending,
            line,
            model: model.clone(),
            prompt_hash: prompt_hash.to_string(),
            failed,
            idx: crate::check_async::index(session),
            stop_ms: late.stop_ms,
        })
    };
    let Some(pred) = pred else {
        // Fail open: nothing asked, the pending lessons stay pending (no try counted).
        if graded {
            record_graded(session, input, w, &[], None, &call);
        }
        note_unjudged(session, &pend.iter().map(|p| p.lesson.id.clone()).collect::<Vec<_>>(), "failed");
        let pool = if graded { pool_log(&[], true, &call.prompt_hash) } else { None };
        return Settled { pool, ..none(Verdict::Failed) };
    };
    // The judge's call numbering counts every model call of the session.
    append(session, &format!("#borg-predict-cost {:.4}", pred.cost));
    // The session ended during a detached check's call: the session-end judge has its pending lessons
    // (and `borg learn` may have settled them), so no verdict of this call lands after that.
    let gone = late.is_some_and(|l| l.gone);
    if !pend.is_empty() && !gone {
        // A detached check counts in the state file as it is now: a check that wrote after its stop
        // gets its own number.
        let call = match late {
            Some(_) => std::fs::read_to_string(state_file(session)).unwrap_or_default().lines().filter(|l| l.starts_with("#borg-predict-cost")).count(),
            None => w.state.lines().filter(|l| l.starts_with("#borg-predict-cost")).count() + 1,
        };
        // The whole prompt's characters (`prompt=`): the judge's effective length is measured by it (judge_length.rs).
        let logged = Logged { call, chars: extra, model: judge_model(&model), fields: format!(" prompt={}", pred.prompt) };
        record_verdicts(session, &repo_of(input.get("cwd").and_then(Value::as_str).unwrap_or_default()), "", &pend, &pred, &logged);
    }
    // The applies decide; a why each, empty where the answer gave none.
    let (applied, whys): (Vec<(&conscience::Challenge, u8)>, Vec<String>) = pred
        .applies
        .iter()
        .zip(&pred.grades)
        .enumerate()
        .filter_map(|(at, (i, g))| shortlist.iter().find(|c| &c.id == i).map(|c| ((*c, *g), pred.whys.get(at).cloned().unwrap_or_default())))
        .unzip();
    call.moves.clone_from(&pred.moves);
    call.whys = whys;
    let ids = |cs: &[&conscience::Challenge]| cs.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
    if graded {
        // Graded (default): select.rs decides what of the applies to ask, hand over free at the next
        // prompt or touch, or judge as a placebo (the fixed rule: ask only for a 3, else the 2s and 1s
        // free, conscience.rs `graded_without` with the session's `had`).
        let lessons = lessons_path();
        // Decided at the pool tokens the record logs, which the fit and the gate's ledger read; and, under
        // the learned policy, with the store's other checks one at a time (`decide`).
        let at = Decide {
            session,
            check: w.check,
            channel: w.channel(),
            lessons: &lessons,
            tokens: crate::select::shown_tokens(call.order),
            recorded: records_reach_gate(&lessons),
        };
        let r = decide(crate::select::policy(), &applied, &at, w.summary, DECIDE_WAIT, |r, basis| {
            record_graded(session, input, w, &applied, Some((r, basis)), &call)
        });
        let pool = pool_log(&applied, false, &call.prompt_hash);
        let routed = |cs: &[&conscience::Challenge], p: &[f64]| -> Vec<(&str, f64)> {
            applied.iter().zip(p).filter(|((c, _), _)| cs.iter().any(|x| x.id == c.id)).map(|((c, _), p)| (c.id.as_str(), *p)).collect()
        };
        let mut lines = vec![graded_line(&applied), r.log.line(applied.len(), w.check)];
        lines.extend(r.log.attention.clone());
        lines.extend(p_line("#borg-p", routed(&r.ask, &r.p), Some(w.check)));
        lines.extend(p_line("#borg-pf", routed(&r.free, &r.pf), Some(w.check)));
        append(session, &lines.join("\n"));
        let superseded = if late.is_some() && !gone { supersede(session, input, &shortlist, &r.ask) } else { Vec::new() };
        // What it queues, in queue order: its asks (a detached check's), the free lessons, the placebos.
        let mut queue: Vec<String> = Vec::new();
        if let Some(late) = late
            && !r.ask.is_empty()
        {
            // Its asks, with the message it judged (the turn their delivery names), first in the queue.
            note_proposal(session, w.check, late.proposal);
            queue.push(format!("{}{}{}", ASK_NEXT[0], ids(&r.ask).join(","), tag(w.check)));
        }
        if !r.free.is_empty() {
            // The learned policy's hand-overs of lessons the fixed rule asks (on a check with a 3: the
            // evidence rule's) are marked (`INSTEAD_NEXT`), so the free delivery's budget never cuts what
            // a question would have carried.
            let asks = if r.log.policy == crate::select::Policy::Learned.name() { conscience::graded_without(&applied, None, &[]).0 } else { Vec::new() };
            let (owed, rest): (Vec<&conscience::Challenge>, Vec<&conscience::Challenge>) = r.free.iter().partition(|c| asks.iter().any(|a| a.id == c.id));
            if !owed.is_empty() {
                queue.push(format!("{INSTEAD_NEXT}{}{}", ids(&owed).join(","), tag(w.check)));
            }
            if !rest.is_empty() {
                queue.push(format!("{}{}", ids(&rest).join(","), tag(w.check)));
            }
        }
        if !r.placebo.is_empty() {
            queue.push(format!("placebo {}{}", ids(&r.placebo).join(","), tag(w.check)));
        }
        // A detached check's lines land only while the session lives, checked under the queue's lock
        // the end hook reads it under (`note_never_delivered`): what it queued is either read there as
        // never delivered, or never queued and dropped here.
        let landed = !gone && enqueue_all(session, &queue, late.map(|l| l.offset));
        log_cost(
            session,
            &format!(
                "graded applied={} ask={} free={} {}",
                applied.len(),
                r.ask.len(),
                r.free.len(),
                if landed && !r.free.is_empty() { "queued" } else { "dropped" }
            ),
        );
        if !landed {
            // The session ended during the call: no next prompt comes for what it routed.
            for (routed, channel) in [(&r.ask, "live"), (&r.free, "queued"), (&r.placebo, outcome::PLACEBO)] {
                record_route(session, input, w.check, ids(routed), channel, outcome::ROUTE_DROPPED_DONE, "session ended");
            }
            return Settled { pool, superseded, ..none(Verdict::Ask(Vec::new())) };
        }
        Settled { verdict: Verdict::Ask(ids(&r.ask)), free: ids(&r.free), superseded, pool }
    } else {
        // R3b: the model decides whether to ask (at the stop, an extra round); once it does, the questions
        // also carry every other lesson over the low bar (conscience.rs `widen`).
        let predicted: Vec<&conscience::Challenge> = applied.iter().map(|(c, _)| *c).collect();
        let text = conscience::work_text(w.context);
        let pool = conscience::widen_pool(&conscience::rank_scoped(w.all, &text, w.scope_text), &predicted, w.done);
        let widened: Vec<&conscience::Challenge> =
            conscience::in_scope_first(conscience::explored(pool.iter().copied())).into_iter().filter(|c| w.challenges.iter().any(|x| x.id == c.id)).collect();
        append_p_of(session, &pool, &widened, w.check);
        // Ungraded, the stop asks whatever it widens to: so it would have asked these.
        none(Verdict::Ask(ids(&widened)))
    }
}

/// The lessons the state lines `after` (past a detached check's stop) name in a verdict
/// (`#borg-judged`, `END_JUDGED`) or a delivery (`DELIVERED`): settled or delivered again since, so the
/// check records no verdict on their earlier delivery (`settle`).
fn touched_since(after: &str) -> std::collections::HashSet<&str> {
    let mut out = std::collections::HashSet::new();
    for l in after.lines() {
        if let Some(rest) = l.strip_prefix("#borg-judged ") {
            out.insert(rest.split_once('=').map_or(rest, |(id, _)| id));
        } else if let Some(list) = l.strip_prefix(END_JUDGED).or_else(|| DELIVERED.iter().find_map(|m| l.strip_prefix(m))) {
            out.extend(ids_in(list));
        }
    }
    out
}

/// Where a graded check decides (`decide`): the parts of its select.rs `Ctx` the summary does not hold.
struct Decide<'x> {
    session: &'x str,
    check: &'x str,
    channel: &'static str,
    lessons: &'x std::path::Path,
    /// The check's pool tokens (select.rs `Ctx::tokens`).
    tokens: u32,
    /// Whether the check's `graded` record lands in the log its gate is folded from
    /// (`records_reach_gate`): a learned decision whose record would not is never debited.
    recorded: bool,
}

/// What a graded check's decision read (`decide`), for its record: the selection summary, the lessons
/// the session already had or has waiting in its queue (select.rs `Ctx::had`), and why it fell back to
/// the fixed rule (outcome.rs `DECIDED_BUSY`, `DECIDED_NO_LOCK`, `DECIDED_NO_RECORD`; empty when it
/// decided by the policy in force).
struct Basis<'s> {
    summary: &'s crate::select::summary::Summary,
    had: &'s [String],
    why: &'static str,
}

/// How long a learned check waits for the store's decision lock (`decide`) at most; past it, the check
/// takes the fixed rule and its record says why. Guard: a check that holds the lock long (a summary
/// rebuilt from a long log, a stopped process) would otherwise hold up every other learned check's
/// answer. Derived: a third of
/// what the stop's model call leaves for the hook's records and answer (live.rs `AFTER_CALL`), so the
/// wait never costs a stop its answer.
const DECIDE_WAIT: std::time::Duration = std::time::Duration::from_millis(live::AFTER_CALL.as_millis() as u64 / 3);

/// Method: how often a check waiting for the decision lock tries it again (`lock_within`).
const DECIDE_POLL: std::time::Duration = std::time::Duration::from_millis(5);

/// The store's decision lock (`decide`), beside the selection summary it guards.
fn decide_lock(lessons: &std::path::Path) -> PathBuf {
    crate::select::summary::cache_path(lessons).with_extension("json.lock")
}

/// `file` locked exclusively, tried every `DECIDE_POLL` for at most `wait` (once for none); unlocked when
/// the handle drops. Err with why when it stays held (`DECIDED_BUSY`) or cannot be taken at all
/// (`DECIDED_NO_LOCK`).
fn lock_within(file: &std::path::Path, wait: std::time::Duration) -> Result<std::fs::File, &'static str> {
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(file).map_err(|_| outcome::DECIDED_NO_LOCK)?;
    let until = std::time::Instant::now() + wait;
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(lock),
            Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < until => std::thread::sleep(DECIDE_POLL),
            Err(std::fs::TryLockError::WouldBlock) => return Err(outcome::DECIDED_BUSY),
            Err(std::fs::TryLockError::Error(_)) => return Err(outcome::DECIDED_NO_LOCK),
        }
    }
}

/// A graded check's decision and its record (`record`, which answers whether the record landed) as one
/// step. Only the learned policy reads the gate (select/policy.rs `choose`): its checks decide one at a
/// time under the store's decision lock (`decide_lock`), never during the model call, since learned
/// checks that decide at once (the checks of several sessions on one store) would each take all the gate
/// may still risk. Under the lock the summary is loaded again
/// (select/summary.rs `refresh`: the log's tail since the check started, other checks' records and their
/// ledger entries included), decided on (select.rs `graded_under`) and recorded with that summary as the
/// one the decision read (outcome.rs `seen`); then released. A learned decision is carried out only once
/// its record landed in the log its gate is folded from, the gate's only debit: one whose record would
/// not land there (`Decide::recorded`) or did not (`record`'s answer) takes the fixed rule instead
/// (`DECIDED_NO_RECORD`), as one that cannot take the lock within `wait` does (on `stale`, the summary
/// it read at its start), and its record says why (`Basis::why`). The fixed rule and the evaluation
/// switches read no gate: they decide by themselves on `stale`, without the lock, whatever other checks
/// hold. Every way, the session's lessons delivered by now (`had_in`, read again: a tool call may have
/// handed one over during the model call) or waiting in its queue (`waiting_in`) never go free.
fn decide<'a>(
    policy: crate::select::Policy,
    applied: &[(&'a conscience::Challenge, u8)],
    at: &Decide,
    stale: &crate::select::summary::Summary,
    wait: std::time::Duration,
    mut record: impl FnMut(&crate::select::Routed<'a>, &Basis) -> bool,
) -> crate::select::Routed<'a> {
    use crate::select::Policy;
    let state = std::fs::read_to_string(state_file(at.session)).unwrap_or_default();
    let queue = std::fs::read_to_string(queued_file(at.session)).unwrap_or_default();
    let reserved = std::fs::read_to_string(reserved_file(at.session)).unwrap_or_default();
    // A detached check (channel live) grades the waiting asks again (`supersede`); one a wake reserved is
    // on its way (`reserve_asks`).
    let mut had: Vec<String> =
        had_in(&state).into_iter().chain(waiting_in(&queue, at.channel == "live")).chain(waiting_in(&reserved, false)).map(str::to_string).collect();
    had.sort_unstable();
    had.dedup();
    // The collective's tolerance, read once: every way below decides and logs under it (select.rs `Ctx::alpha`).
    let alpha = crate::select::alpha(at.lessons);
    // Decided under `policy` on `summary` and recorded with `why`; whether the record landed.
    let mut on = |summary: &crate::select::summary::Summary, policy: Policy, why: &'static str| {
        let ctx = crate::select::Ctx {
            session: at.session,
            check: at.check,
            channel: at.channel,
            lessons: at.lessons,
            summary,
            tokens: at.tokens,
            had: &had,
            alpha,
            withhold: true,
        };
        let r = crate::select::graded_under(policy, applied, &ctx);
        let landed = record(&r, &Basis { summary, had: &had, why });
        (r, landed)
    };
    if policy != Policy::Learned {
        return on(stale, policy, "").0;
    }
    if !at.recorded {
        return on(stale, Policy::Fixed, outcome::DECIDED_NO_RECORD).0;
    }
    // The store's write fence, then inside it the decision lock (fence.rs "Lock order": a check waiting
    // for an erase holds no decision lock another check waits on): an erase never rewrites the log
    // between the tail this folds and the graded record naming it. One that holds the fence past this
    // process's wait (a hook's, or a detached check's: check_async.rs `main`) sends the check to the
    // fixed rule, as a held decision lock does.
    let fence = crate::fence::around(&outcome::path_beside(at.lessons)).map_err(|_| outcome::DECIDED_BUSY);
    match fence.and_then(|f| lock_within(&decide_lock(at.lessons), wait).map(|held| (f, held))) {
        Ok(_held) => {
            let summary = crate::select::summary::refresh(at.lessons);
            match on(&summary, policy, "") {
                (r, true) => r,
                // Still under the lock: no other check decided on the gate this one left as it was.
                (_, false) => on(&summary, Policy::Fixed, outcome::DECIDED_NO_RECORD).0,
            }
        }
        Err(why) => on(stale, Policy::Fixed, why).0,
    }
}

/// Whether a check's `graded` record (`record_graded`) lands in the log its gate is folded from, the
/// outcomes beside `lessons` (select/summary.rs `refresh`): learning on, and `lessons` in the store the
/// hook records to. A `BORG_CONSCIENCE` elsewhere reads the gate of its own store, which no record of
/// this hook reaches.
fn records_reach_gate(lessons: &std::path::Path) -> bool {
    learning() && outcome::path_beside(lessons) == graded_log()
}

/// Where a check's `graded` record goes: beside the store's other outcomes.
fn graded_log() -> PathBuf {
    learn::home().join("outcomes.jsonl")
}

/// The seed of a check's tail sample (whole.rs `tail`): its own stream of the check's seed (select.rs
/// `seed`, which reads only the session, channel and check; the tag spells "tailpool").
pub(crate) fn tail_seed(session: &str, check: &str, summary: &crate::select::summary::Summary) -> u64 {
    let ctx = crate::select::Ctx {
        session,
        check,
        channel: "stop",
        lessons: std::path::Path::new(""),
        summary,
        tokens: 0,
        had: &[],
        alpha: crate::select::policy::ALPHA,
        withhold: true,
    };
    crate::select::seed(&ctx) ^ u64::from_be_bytes(*b"tailpool")
}

/// The `graded` record of one check (outcome.rs `GRADED`, `graded_outcome`), appended beside the store's
/// other outcomes (`graded_log`); whether it landed. Nothing with learning off.
fn record_graded(
    session: &str,
    input: &Value,
    w: &Work,
    applied: &[(&conscience::Challenge, u8)],
    decided: Option<(&crate::select::Routed, &Basis)>,
    call: &Call,
) -> bool {
    if !learning() {
        return false;
    }
    let repo = repo_of(input.get("cwd").and_then(Value::as_str).unwrap_or_default());
    let mut o = graded_outcome(session, &repo, w.check, applied, decided, w.summary, call);
    // A detached check's decision is the live channel's (`Work::channel`).
    o.channel = w.channel().into();
    if w.detached.is_some() {
        o.run = crate::check_async::MODE.into();
    }
    outcome::append(&graded_log(), &o).is_ok()
}

/// The `graded` record of one check: every check that called the model, one with no applies and a
/// failed one (`decided` none; its fit is that of `read`, the summary the check read at its start)
/// included, so each decision and each pool can be replayed. Per apply its grade, rank, fill position
/// (`Call::order`; a tail lesson's past the budget's, `Call::tail`), propensities to be asked (`p`) and
/// handed over free (`pf`); the routes (`chosen`, `free`, `placebo`, and ψ, each apply's chance of the
/// placebo draw among those routed nowhere, select.rs `Log::psi`); the applies that could not go free
/// because the session had them (`nofree`); the question-count test's k and s on a check it considered
/// (`xk`, `xs`, select.rs `Log::xk`); the tail sample (`tail`, `pt`, and after the applies' fill
/// positions each tail lesson's, outcome.rs `fill`); the policy, its fit, the summary the decision read
/// (`Basis`) and why it fell back to the fixed rule (`reason`); and the call.
#[allow(clippy::too_many_arguments)] // reason: one record of a check, from the parts the check holds apart
fn graded_outcome(
    session: &str,
    repo: &str,
    check: &str,
    applied: &[(&conscience::Challenge, u8)],
    decided: Option<(&crate::select::Routed, &Basis)>,
    read: &crate::select::summary::Summary,
    call: &Call,
) -> outcome::Outcome {
    let ids = |cs: &[&conscience::Challenge]| cs.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
    let rounded = |p: &[f64]| p.iter().map(|x| outcome::round_p(*x)).collect::<Vec<_>>();
    let (routed, basis) = (decided.map(|d| d.0), decided.map(|d| d.1));
    let shown: u32 = call.order.len().try_into().unwrap_or(u32::MAX);
    let place =
        |id: &str| call.order.iter().position(|x| x.id == id).or_else(|| call.boundary.iter().chain(call.tail).find(|(_, x)| x.id == id).map(|(at, _)| *at));
    outcome::Outcome {
        kind: outcome::GRADED.into(),
        session: session.into(),
        lessons: applied.iter().map(|(c, _)| c.id.clone()).collect(),
        ms: learn::now_ms(),
        repo: repo.into(),
        channel: "stop".into(),
        grades: applied.iter().map(|(_, g)| *g).collect(),
        ranks: (0..applied.len()).map(|r| u16::try_from(r).unwrap_or(u16::MAX)).collect(),
        applied: u16::try_from(applied.len()).unwrap_or(u16::MAX),
        chosen: routed.map(|r| ids(&r.ask)).unwrap_or_default(),
        explore: routed.is_some_and(|r| r.log.source == "explore"),
        p: routed.map(|r| rounded(&r.p)).unwrap_or_default(),
        check: check.into(),
        policy: routed.map_or_else(|| crate::select::policy().name(), |r| r.log.policy).into(),
        fit: routed.map_or_else(|| read.fit.key.clone(), |r| r.log.fit.clone()),
        // The summary the decision's `Ctx` read (`decide`), not the log at this append.
        seen: basis.map(|b| b.summary.key()).unwrap_or_default(),
        source: routed.map(|r| r.log.source).unwrap_or_default().into(),
        free: routed.map(|r| ids(&r.free)).unwrap_or_default(),
        pf: routed.map(|r| rounded(&r.pf)).unwrap_or_default(),
        placebo: routed.map(|r| ids(&r.placebo)).unwrap_or_default(),
        psi: routed.map_or(0.0, |r| r.log.psi),
        // Each apply's chance of being withheld (select.rs `Routed::pw`), zeros included, wherever
        // withholding had a candidate (`could_withhold`); else empty.
        pw: routed.filter(|r| r.could_withhold()).map(|r| rounded(&r.pw)).unwrap_or_default(),
        nofree: basis.map(|b| crate::select::nofree(applied, b.had)).unwrap_or_default(),
        // The question-count test's k and s (select.rs `Log::xk`, `xs`): None outside it.
        xk: routed.and_then(|r| r.log.xk),
        xs: routed.and_then(|r| r.log.xs),
        // The tolerance it was decided under (select.rs `Log::alpha`): None at the default.
        alpha: routed.and_then(|r| r.log.alpha),
        tail: call.tail.iter().map(|(_, c)| c.id.clone()).collect(),
        pt: call.pt,
        reason: basis.map(|b| b.why).unwrap_or_default().into(),
        eligible: call.eligible.try_into().unwrap_or(u32::MAX),
        shown,
        tokens: crate::select::shown_tokens(call.order),
        budget: call.budget.try_into().unwrap_or(u32::MAX),
        // The applies' places, then each tail lesson's (aligned with `tail`, outcome.rs `fill`).
        fill: applied
            .iter()
            .map(|(c, _)| place(&c.id))
            .chain(call.tail.iter().map(|(at, _)| Some(*at)))
            .map(|i| i.map_or(u16::MAX, |i| u16::try_from(i).unwrap_or(u16::MAX)))
            .collect(),
        model: call.model.into(),
        prompt_hash: call.prompt_hash.clone(),
        harness: std::env::var("BORG_HARNESS").unwrap_or_default(),
        version: env!("CARGO_PKG_VERSION").into(),
        dur_ms: call.dur_ms,
        failed: routed.is_none(),
        usd: call.usd,
        // What the boundary and the tail showed past the pool's tokens (the latency fit reads both).
        xtokens: crate::select::shown_tokens(&call.boundary.iter().chain(call.tail).map(|(_, c)| *c).collect::<Vec<_>>()),
        line: call.line.into(),
        moves: call.moves.clone(),
        whys: call.whys.clone(),
        ..Default::default()
    }
}

/// One hook event, canonical already (harness `normalise`), for the drone `h` runs: what borg answers
/// (Claude-shaped), or None. One function per event.
fn dispatch(h: &dyn Harness, event: &str, input: &Value) -> Option<Value> {
    let session = input.get("session_id").and_then(Value::as_str).unwrap_or("unknown");
    match event {
        "post_tool_failure" => {
            capture_test(session, input, true);
            if h.caps().deny_capture {
                capture_rejection(h, session, input);
            }
            None
        }
        "end" => {
            on_end(h, session, input);
            None
        }
        "post_tool" => {
            capture_test(session, input, false);
            on_post_tool(h, session, input)
        }
        "stop" => on_stop(h, session, input),
        _ => None,
    }
}

fn on_prompt(turn: &HookTurn<'_>, features: Features) -> Option<Value> {
    let HookTurn { h, session, input, .. } = *turn;
    let prompt = input.get("prompt").and_then(Value::as_str).unwrap_or_default();
    let cwd = input.get("cwd").and_then(Value::as_str).unwrap_or_default();
    if features.learning {
        append(session, prompt);
    }
    // Where the session started, once: hand-offs use it too, without lesson capture.
    crate::notes::remember_start(&crate::notes::state_dir(), session, cwd);
    let capture = features.learning && learning();
    let vetoed = (crate::veto::enabled() && (features.messaging || capture)).then(|| crate::veto::reason_in(prompt)).flatten();
    if features.learning {
        prompt_evidence(h, session, input, vetoed.as_deref());
    }
    let out = prompt_response(turn, prompt, cwd, features, vetoed.as_deref());
    // A new turn's work starts, after a free delivery here took the last turn's as its evidence.
    if features.learning && harness::transcript(h.caps(), input).is_none() {
        let _ = crate::fence::write(&turn_file(session), "");
    }
    out
}

fn prompt_response(turn: &HookTurn<'_>, prompt: &str, cwd: &str, features: Features, vetoed: Option<&str>) -> Option<Value> {
    let HookTurn { h, session, input, .. } = *turn;
    // Shared release check, even where an adapter cannot use the prompt's answer.
    let checked = crate::update::maybe_check(learn::now_ms());
    if !h.caps().prompt_context || input.get("context") == Some(&Value::Bool(false)) {
        return None;
    }
    let ask = features.learning.then(|| queen_ask(h, session, cwd)).flatten();
    let notice = vetoed.filter(|_| features.messaging).map(crate::veto::render);
    let update = crate::update::notice(checked.as_ref(), &learn::home(), &state_file(session).with_extension("update"));
    let extra: Vec<String> = [ask, notice, update].into_iter().flatten().collect();
    if features.learning {
        free_context_with(&SoFar::new(h, input), "UserPromptSubmit", session, prompt, (!extra.is_empty()).then(|| extra.join("\n\n")))
    } else {
        event_context("UserPromptSubmit", &extra)
    }
}

fn prompt_evidence(h: &dyn Harness, session: &str, input: &Value, vetoed: Option<&str>) {
    let prompt = input.get("prompt").and_then(Value::as_str).unwrap_or_default();
    if learning() {
        crate::notes::mark(&crate::notes::state_dir(), session, "prompt");
    }
    // The engineer's own words, separately from the drone's touches (the queen's criterion 3).
    let _ = crate::fence::append(&prompts_file(session), format!("{prompt}\n").as_bytes());
    match vetoed {
        Some(reason) if learning() => veto(h, session, input, reason),
        _ => capture_prompt(h, session, input, prompt),
    }
    note_where(session, &repo_of(input.get("cwd").and_then(Value::as_str).unwrap_or_default()));
    let _ = crate::fence::write(&state_file(session).with_extension("lastprompt"), prompt);
}

/// A shell command that ran tests leaves `fail <ms>` or `pass <ms>` in `<state>/<session>.tests`: the
/// regress `tests` signal (`notes/regress_signals.rs`) and `borg learn`'s `tested` credit, whether or not
/// the harness reports denials. A call that did not fail and shows no output (an adapter that sends
/// none) leaves nothing: its result is unknown, not a pass.
fn capture_test(session: &str, input: &Value, failed: bool) {
    if !learning() || input.get("tool_name").and_then(Value::as_str) != Some("Bash") {
        return;
    }
    let command = input.pointer("/tool_input/command").and_then(Value::as_str).unwrap_or_default();
    if !crate::notes::regress_signals::runs_tests(command) {
        return;
    }
    let output = crate::notes::regress_signals::tool_output(input);
    if !failed && output.trim().is_empty() {
        return;
    }
    if let Some(what) = crate::notes::regress_signals::test_outcome(command, &output, failed) {
        let _ = crate::fence::append(&state_file(session).with_extension("tests"), format!("{what} {}\n", learn::now_ms()).as_bytes());
    }
}

fn on_end(h: &dyn Harness, session: &str, input: &Value) {
    let _ = std::fs::remove_file(denied_file(session));
    if !learning() {
        return;
    }
    // The session's landed commits get a redacted reasoning note, in the background.
    crate::notes::remember_proposal(&crate::notes::state_dir(), session, &full_proposal(h, input));
    crate::notes::mark(&crate::notes::state_dir(), session, "stop");
    // What still waits in the queue was never delivered (a resumed session's delivery supersedes it);
    // then the end itself, where the selection summary counts the session's deliveries (outcome.rs
    // `ENDED`), whatever it logged before.
    note_never_delivered(session, input);
    let end = outcome::Outcome {
        kind: outcome::ENDED.into(),
        session: session.into(),
        ms: learn::now_ms(),
        repo: repo_of(input.get("cwd").and_then(Value::as_str).unwrap_or_default()),
        ..Default::default()
    };
    let _ = outcome::append(&learn::home().join("outcomes.jsonl"), &end);
    // Generalise this session's corrections in the background; never delay the drone. The notes job
    // starts it once its links are recorded, so learning sees their regret episodes.
    if !crate::notes::on_end(session, input)
        && evolution::automatic().learning
        && let Ok(exe) = std::env::current_exe()
    {
        let _ = std::process::Command::new(exe)
            .args(["learn", "--session", session])
            .env("BORG_AUTOMATIC_LEARN", "1")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
}

fn on_post_tool(h: &dyn Harness, session: &str, input: &Value) -> Option<Value> {
    // The drone moved on from a denial: the next prompt is no longer the engineer's reason.
    let _ = std::fs::remove_file(denied_file(session));
    let tool = input.get("tool_name").and_then(Value::as_str).unwrap_or_default();
    let tool_input = input.get("tool_input").unwrap_or(&Value::Null);
    let touch = touched(tool_input, tool);
    append(session, &touch);
    // A path the drone touched says where it works; a command's free text does not.
    note_where(
        session,
        &if tool == "Bash" { bash_read_paths(tool_input.get("command").and_then(Value::as_str).unwrap_or_default()).join(" ") } else { touch.clone() },
    );
    // BORG_STOP_GATE=edits: this turn changed something, so its Stop asks the model.
    if prefilter::edits_gate() && prefilter::changes(tool, tool_input) {
        let _ = crate::fence::append(&changes_file(session), format!("{tool}\n").as_bytes());
    }
    let edit = edit_text(tool, tool_input);
    if let Some(edit) = &edit {
        let _ = crate::fence::append(&edits_file(session), format!("{edit}\n").as_bytes());
    }
    // No transcript (omp, opencode): the turn's tool calls are the work so far a free delivery reads.
    if harness::transcript(h.caps(), input).is_none() {
        let lines = match &edit {
            Some(edit) => format!("[{tool}] {touch}\n{edit}\n"),
            None => format!("[{tool}] {touch}\n"),
        };
        let _ = crate::fence::append(&turn_file(session), lines.as_bytes());
    }
    // Context only where the harness's model reads it after a tool call; otherwise it waits for the next
    // prompt or the stop. Never at a subagent's tool call: its context goes to the subagent, so what the
    // queue hands over there would be recorded delivered to a drone that never saw it.
    (h.caps().tool_context && !subagent(input) && input.get("context") != Some(&Value::Bool(false)))
        .then(|| free_context(h, "PostToolUse", session, input, &touch))
        .flatten()
}

/// Whether the event is a subagent's (`agent_id`, as msg.rs `deliver` reads it): the session's id, but
/// Claude gives the hook's context to the subagent, not to the session's drone.
fn subagent(input: &Value) -> bool {
    input.get("agent_id").and_then(Value::as_str).is_some_and(|a| !a.is_empty())
}

/// The stop holds the session lock (live.rs) for its whole check, so the session-end judge of a session
/// resumed meanwhile never judges the same deliveries beside it (`judge_session`). It never waits for
/// it: when the session-end judge holds the lock, the stop still checks the work, but leaves the
/// pending lessons to that judge (`Work::judge`) and asks none of them (`open_in`).
struct StopLock {
    budget: Option<std::time::Duration>,
    guard: Option<live::Guard>,
}

impl StopLock {
    fn take(h: &dyn Harness, session: &str) -> StopLock {
        StopLock { budget: crate::expert_route::stop_budget(h), guard: live::acquire(&state_file(session), learn::now_ms()) }
    }
}

fn on_stop(h: &dyn Harness, session: &str, input: &Value) -> Option<Value> {
    let started = std::time::Instant::now();
    let started_ms = learn::now_ms();
    if learning() {
        // The drone's latest proposal, for the reasoning note of what it commits (notes.rs).
        crate::notes::remember_proposal(&crate::notes::state_dir(), session, &full_proposal(h, input));
        crate::notes::mark(&crate::notes::state_dir(), session, "stop");
        // What this turn added to the harness's own transcript: its corrections and answers (sweep.rs).
        crate::sweep::turn_end(h, session, input);
    }
    let second_round = input.get("stop_hook_active").and_then(Value::as_bool) == Some(true);
    if std::env::var("BORG_CRITIC").as_deref() == Ok("generic") {
        return (!second_round).then(|| harness::block(conscience::GENERIC.to_string()));
    }
    let (all, withheld) = loaded(session);
    let judged = judged(&all, withheld);
    // R1: the drone's answer to the last block's questions, at the first turn end after it: evidence
    // for the judge at the next model call (`pending`), not a label.
    note_answer(h, session, input);
    // BORG_STOP_GATE=edits: whether this turn changed anything; every Stop consumes the marker, so
    // the rework after a block does not count for the next turn.
    let changed = std::fs::remove_file(changes_file(session)).is_ok();
    // One round of self-questioning per turn (the harness's stop_hook_active); never loop.
    if second_round {
        return None;
    }
    stat(session, input, crate::stats::TURN_END, |_| {});
    if detached() {
        return stop_detached(h, session, input, &all, &judged, changed, started_ms);
    }
    let lock = StopLock::take(h, session);
    let state = std::fs::read_to_string(state_file(session)).unwrap_or_default();
    let proposal = full_proposal(h, input);
    let (done, mut challenges) = askable(session, &all, &judged, &state, &proposal, lock.guard.is_some(), false, None);
    // The pool's lines show each lesson's correction (whole.rs `line`, `A2`).
    conscience::with_corrections(&lessons_path(), &mut challenges);
    let message = input.get("last_assistant_message").and_then(Value::as_str).unwrap_or_default();
    let context = format!("{state}{message}");
    // Scopes at Stop: where the session works plus this turn's own message, not the whole history.
    let scope_text = format!("{}\n{message}", where_now(session));
    let check_id = crate::select::check_id(session, "stop", started_ms, std::process::id());
    // Folds the log's new tail and saves it, so the next check reads only what came after.
    let summary = crate::select::summary::refresh(&lessons_path());
    let rank = rank_model();
    let work = Work {
        all: &all,
        judged: &judged,
        challenges: &challenges,
        done: &done,
        state: &state,
        context: &context,
        scope_text: &scope_text,
        message: &proposal,
        changed,
        judge: lock.guard.is_some(),
        budget: lock.budget,
        started,
        detached: None,
        edits: None,
        check: &check_id,
        summary: &summary,
        rank: rank.as_ref(),
        stop_ms: started_ms,
    };
    let out = match stop_select(h, session, input, &work) {
        Ok(selected) => stop_ask(h, session, input, selected, &check_id),
        Err(out) => out,
    };
    drop(lock);
    out
}

/// The lessons a stop's check may ask (`Work::challenges`) of `all`, and those done in the session
/// (`Work::done`), from its state file `state` and the drone's message `proposal`. `judge`: whether the
/// check judges the pending lessons (it holds the session lock, or no one does); without, it leaves the
/// open deliveries to the holder. `regraded`: a detached check's, which grades waiting asks again
/// (`waiting_in`).
#[allow(clippy::too_many_arguments)] // reason: the stop's view of the session, as each caller holds it
fn askable<'s>(
    session: &str,
    all: &[conscience::Challenge],
    judged: &[conscience::Challenge],
    state: &'s str,
    proposal: &str,
    judge: bool,
    regraded: bool,
    edits: Option<usize>,
) -> (std::collections::HashSet<&'s str>, Vec<conscience::Challenge>) {
    // A lesson is asked once per session: the drone answered it at that turn end, and asking it again
    // at every later one is noise (and a model call spent on it). R3b: a lesson delivered early or
    // handed over free (`#borg-early`, `#borg-queued`) is done once the drone acted on it; one it did
    // not act on may still be asked (`done_in`).
    let acted = early_acted(session, judged, proposal, edits);
    let only = std::env::var_os("BORG_ONLY").is_some();
    let done = if only { std::collections::HashSet::new() } else { done_in(state, &acted) };
    // What still waits is decided already: the free lessons of a check whose line no delivery took yet
    // (an earlier stop's at a harness without prompt context; `queued` hands them over). Out of this
    // stop's pool (`waiting_in`), so one check decides each.
    let queue = if only { String::new() } else { std::fs::read_to_string(queued_file(session)).unwrap_or_default() };
    // An ask a wake reserved (`reserve_asks`) is on its way: never graded again.
    let reserved = if only { String::new() } else { std::fs::read_to_string(reserved_file(session)).unwrap_or_default() };
    let waiting: std::collections::HashSet<&str> =
        if only { Default::default() } else { waiting_in(&queue, regraded).chain(waiting_in(&reserved, false)).collect() };
    // Without the lock, the session-end judge of a resumed session holds it and judges every open
    // delivery: a lesson it may be judging is not delivered again here, or its verdict on the earlier
    // delivery (`#borg-judged`, `END_JUDGED`) would land on this stop's question and settle it unjudged.
    let ending: std::collections::HashSet<&str> = if judge { Default::default() } else { open_in(state) };
    // Lessons of other systems (systems.rs) are neither shortlisted nor asked.
    let challenges = all
        .iter()
        .filter(|c| !done.contains(c.id.as_str()) && !waiting.contains(c.id.as_str()) && !ending.contains(c.id.as_str()) && !c.off_system)
        .cloned()
        .collect();
    (done, challenges)
}

/// Whether this stop checks detached (check_async.rs): `BORG_ASYNC` on, and the stop's check is the
/// consequence model's graded call (`stop_select`, `whole::graded`). The evaluation modes (BORG_ONLY,
/// BORG_MATCH=bm25, BORG_STOP_GRADED=off) keep the stop's own check.
fn detached() -> bool {
    crate::check_async::on() && std::env::var_os("BORG_ONLY").is_none() && std::env::var("BORG_MATCH").as_deref() != Ok("bm25") && crate::whole::graded()
}

/// Protocol: the state line a detached check's stop writes, `#borg-checking @<check>`: the turn ends
/// at the stop (prefilter.rs `MARKERS`), never at the check's later lines.
const CHECKING: &str = "#borg-checking";

/// The stop of a detached check (check_async.rs): no session lock, no model call, no wait. The free gate
/// runs here (`gate`; a skip as at any stop, `skipped`); past it, the turn goes to a job file
/// (check_async.rs `Job`: the state file's length, the drone's message, where it works), the turn ends
/// (`CHECKING`) and `borg check --job` starts detached. Its asks reach the drone with the next prompt
/// or tool call (`queued`). The stop answers as a skip does: no block, the queen may ask.
fn stop_detached(
    h: &dyn Harness,
    session: &str,
    input: &Value,
    all: &[conscience::Challenge],
    judged: &[conscience::Challenge],
    changed: bool,
    started_ms: i64,
) -> Option<Value> {
    crate::check_async::sweep(session);
    reclaim_reserved(session);
    let ctx = state_file(session);
    let state = std::fs::read_to_string(&ctx).unwrap_or_default();
    // The .edits file's length with it: the turn the check judges ends here in both.
    let edits = std::fs::metadata(edits_file(session)).ok().and_then(|m| usize::try_from(m.len()).ok());
    let proposal = full_proposal(h, input);
    // The session-end judge holds the lock: the check leaves the open deliveries to it (`askable`).
    let judge = live::lock_state(&ctx, learn::now_ms(), live::stale_ms(), live::alive) != live::Lock::Held;
    let (_, challenges) = askable(session, all, judged, &state, &proposal, judge, true, None);
    let message = input.get("last_assistant_message").and_then(Value::as_str).unwrap_or_default();
    if let Some(why) = gate(&challenges, &format!("{state}{message}"), changed) {
        return skipped(h, session, input, why);
    }
    let cwd = input.get("cwd").and_then(Value::as_str).unwrap_or_default();
    let job = crate::check_async::Job {
        v: crate::check_async::JOB_VERSION,
        session: session.into(),
        check: crate::select::check_id(session, "stop", started_ms, std::process::id()),
        stop_ms: started_ms,
        harness: h.name().into(),
        cwd: cwd.into(),
        offset: state.len(),
        message: message.into(),
        proposal,
        changed,
        repo: repo_of(cwd),
        scope: format!("{}\n{message}", where_now(session)),
        edits,
    };
    let written = crate::check_async::write_job(&job);
    append(session, &format!("{CHECKING}{}", tag(&job.check)));
    // A job that cannot be written or started is counted (`borg status`), never lost unseen.
    if !written.is_ok_and(|path| crate::check_async::spawn(&path)) {
        crate::check_async::not_run(&job, crate::check_async::WHY_UNSTARTED);
    }
    queen_at_stop(h, session, input)
}

/// A stop that asks nothing: the queen's question (queen.rs `stop`), when it has one.
fn queen_at_stop(h: &dyn Harness, session: &str, input: &Value) -> Option<Value> {
    let prompts = std::fs::read_to_string(prompts_file(session)).unwrap_or_default();
    crate::queen::stop(session, input, &|| harness::plan(h.caps(), input), &prompts, &[], h.caps().declaration_fence)
}

/// A stop the free gate (or an empty pool) skipped: `#borg-skip <why>`, its stat, the queen's question.
fn skipped(h: &dyn Harness, session: &str, input: &Value, why: String) -> Option<Value> {
    append(session, &format!("#borg-skip {why}"));
    stat(session, input, crate::stats::GATE_SKIP, |e| e.why = why);
    queen_at_stop(h, session, input)
}

/// Whether `session` ended since a detached check's stop: its presence reads ended (presence.rs
/// `state`: the end hook ran, or the harness process is gone), or the session-end judge ran past `offset`
/// in its state file.
pub(crate) fn gone(session: &str, offset: usize) -> bool {
    let ended = crate::presence::read(&learn::home(), session)
        .is_some_and(|p| crate::presence::state(&p, learn::now_ms(), crate::presence::alive) == crate::presence::State::Ended);
    ended || {
        let state = std::fs::read_to_string(state_file(session)).unwrap_or_default();
        state.get(offset..).unwrap_or_default().lines().any(|l| l.starts_with(END_JUDGED))
    }
}

/// How often a detached check tries to take the session lock for its write (`run_job`), each after the
/// lock read free or stale. Guard: a lock file that cannot be written would otherwise be tried forever.
const LOCK_TRIES: usize = 3;

/// A detached check's job (check_async.rs), in the process it started:the stop's check as the stop
/// would have run it, on the turn the job holds (the state file up to its `offset`, the drone's message,
/// where it worked), decided on channel live within its own limit (check_async.rs `call_limit`), the
/// model called without any lock. Its answer is written under the session lock (live.rs), taken only
/// then (`settle`, `Late`): the pending lessons it judges were open at the stop, and the session-end
/// judge (holding the lock at its start) keeps them. Nothing when the session ended before the call;
/// what it did otherwise (`Checked`, written under the lock, with the session's check count).
pub(crate) fn run_job(job: &crate::check_async::Job) -> Option<crate::check_async::Checked> {
    if !evolution::automatic().learning {
        return None;
    }
    let session = job.session.as_str();
    let input = json!({"session_id": session, "cwd": job.cwd});
    if gone(session, job.offset) {
        crate::check_async::not_run(job, crate::check_async::WHY_GONE);
        return None;
    }
    DetachedCheck { job, input, ctx: state_file(session) }.check()
}

struct DetachedCheck<'a> {
    job: &'a crate::check_async::Job,
    input: Value,
    ctx: PathBuf,
}

impl DetachedCheck<'_> {
    fn check(&self) -> Option<crate::check_async::Checked> {
        let job = self.job;
        let session = job.session.as_str();
        let now = std::fs::read_to_string(&self.ctx).unwrap_or_default();
        let state = now.get(..job.offset).unwrap_or(&now);
        let (all, withheld) = loaded(session);
        let judged = judged(&all, withheld);
        let judge = live::lock_state(&self.ctx, learn::now_ms(), live::stale_ms(), live::alive) != live::Lock::Held;
        let (done, mut challenges) = askable(session, &all, &judged, state, &job.proposal, judge, true, job.edits);
        conscience::with_corrections(&lessons_path(), &mut challenges);
        let context = format!("{state}{}", job.message);
        let summary = crate::select::summary::refresh(&lessons_path());
        let rank = rank_model();
        let model = std::env::var("BORG_PREDICT_MODEL").unwrap_or_default();
        let work = Work {
            all: &all,
            judged: &judged,
            challenges: &challenges,
            done: &done,
            state,
            context: &context,
            scope_text: &job.scope,
            message: &job.proposal,
            changed: job.changed,
            judge,
            budget: None,
            started: std::time::Instant::now(),
            detached: Some(crate::check_async::call_limit(&model, &std::env::var("BORG_HARNESS").unwrap_or_default())),
            edits: job.edits,
            check: &job.check,
            summary: &summary,
            rank: rank.as_ref(),
            stop_ms: job.stop_ms,
        };
        self.call_model(&work)
    }

    fn call_model(&self, work: &Work<'_>) -> Option<crate::check_async::Checked> {
        let session = self.job.session.as_str();
        let text = conscience::work_text(work.context);
        let pool = pool(session, work, &text);
        if !evolution::automatic().learning {
            return None;
        }
        let Ok(pool) = pool else {
            // Nothing to ask or judge: the turn ended at the stop already.
            stat(session, &self.input, crate::stats::GATE_SKIP, |e| {
                e.why = "empty".into();
                e.mode = crate::check_async::MODE.into();
            });
            let mut out = crate::check_async::Checked::of(self.job);
            crate::check_async::finish(session, &mut out, false);
            return Some(out);
        };
        let called = call(session, &self.input, work, &pool, &text);
        self.publish_job(work, pool, called)
    }

    /// The detached model answer becomes a queued delivery only while learning is still enabled.
    fn publish_job<'a>(&self, work: &Work<'a>, pool: Pool<'a>, called: Called) -> Option<crate::check_async::Checked> {
        let job = self.job;
        let session = job.session.as_str();
        let input = &self.input;
        let dur_ms = called.dur_ms;
        let (shown, cost) = (pool.shortlist.len(), called.pred.as_ref().map(|p| p.cost));
        let guard = self.write_guard();
        let late = Late { offset: job.offset, gone: gone(session, job.offset), proposal: &job.proposal, stop_ms: job.stop_ms };
        if !evolution::automatic().learning {
            return None;
        }
        let s = settle(session, input, work, pool, called, Some(&late));
        let mut out = crate::check_async::Checked::of(job);
        out.dur_ms = dur_ms;
        out.superseded = s.superseded;
        match s.verdict {
            Verdict::Failed => out.failed = true,
            Verdict::Ask(asks) => {
                out.asks = asks;
                out.free = s.free;
            }
            Verdict::Skip(_) => {}
        }
        crate::check_async::finish(session, &mut out, true);
        // Scores can read the store and load the embedder: after the lock.
        drop(guard);
        if let Some(p) = &s.pool {
            log_pool(session, work, p);
        }
        note_check(session, input, shown, dur_ms, cost, work.detached);
        Some(out)
    }

    /// Wait for a session-end judge holding the lock. A lock that cannot be written at all is no
    /// reason to drop the answer: publish without it, as `live::locked` appends.
    fn write_guard(&self) -> Option<live::Guard> {
        let wait = u64::try_from(live::stale_ms()).unwrap_or(u64::MAX);
        let ctx = &self.ctx;
        (0..LOCK_TRIES).find_map(|_| wait_to_write(ctx, wait, || evolution::automatic().learning).then(|| live::acquire(ctx, learn::now_ms())).flatten())
    }
}

/// The lessons this stop asks; `Err` with the hook's answer when it asks none (a gate skip still lets
/// the queen ask).
fn stop_select<'a>(h: &dyn Harness, session: &str, input: &Value, w: &Work<'a>) -> Result<Vec<&'a conscience::Challenge>, Option<Value>> {
    match std::env::var("BORG_ONLY") {
        // BORG_ONLY: eval oracle, perfect retrieval = exactly these challenge ids.
        Ok(ids) => Ok(w.challenges.iter().filter(|c| ids.split(',').any(|i| i == c.id)).collect()),
        // Word matching alone always finds *some* lesson, so it asked at every turn end; the
        // consequence model may abstain, and it is the mechanism the sealed eval measured.
        Err(_) if std::env::var("BORG_MATCH").as_deref() != Ok("bm25") => stop_check(h, session, input, w),
        // R3b (conscience.rs `budget`): block only for a lesson near the best match not yet done;
        // then ask everything over the low bar, in-scope first.
        Err(_) => {
            let pool = conscience::budget_pool(&conscience::rank_scoped(w.all, &conscience::work_text(w.context), w.scope_text), w.done);
            let asked: Vec<&conscience::Challenge> = conscience::in_scope_first(conscience::explored(pool.iter().copied()))
                .into_iter()
                .filter_map(|c| w.challenges.iter().find(|x| x.id == c.id))
                .collect();
            append_p_of(session, &pool, &asked, w.check);
            Ok(asked)
        }
    }
}

/// The consequence model's verdict at the stop.
fn stop_check<'a>(h: &dyn Harness, session: &str, input: &Value, w: &Work<'a>) -> Result<Vec<&'a conscience::Challenge>, Option<Value>> {
    match check(session, input, w) {
        Verdict::Skip(why) => Err(skipped(h, session, input, why)),
        Verdict::Failed => Err(None),
        Verdict::Ask(ids) => Ok(ids.iter().filter_map(|i| w.challenges.iter().find(|c| &c.id == i)).collect()),
    }
}

/// `#borg-graded n=<applied> <id>:<grade>:<rank>,…`: a graded check's applies in the model's order, so
/// the `asked` outcome can carry each asked lesson's grade and rank (`graded_of`).
fn graded_line(applied: &[(&conscience::Challenge, u8)]) -> String {
    let items: Vec<String> = applied.iter().enumerate().map(|(r, (c, g))| format!("{}:{g}:{r}", c.id)).collect();
    format!("#borg-graded n={} {}", applied.len(), items.join(","))
}

/// `#borg-p <id>=<p>,… @<check>`: the propensity (outcome.rs `p`) of each lesson a check chose to ask,
/// so every entry is above 0 and the latest entry per id is the check that asked it; the `asked`
/// outcome carries them (`tagged_p`, `propensity_in`). A graded check's `#borg-pf` line is the same for
/// what it hands over free. `check` is the check's id (select.rs `check_id`); none on an older
/// binary's line. Nothing when no lesson was chosen.
fn p_line<'a>(prefix: &str, chosen: impl IntoIterator<Item = (&'a str, f64)>, check: Option<&str>) -> Option<String> {
    let items: Vec<String> = chosen.into_iter().map(|(id, p)| format!("{id}={}", outcome::round_p(p))).collect();
    (!items.is_empty()).then(|| format!("{prefix} {}{}", items.join(","), tag(check.unwrap_or_default())))
}

/// `p_line` for lessons `budget`/`widen` asked from `pool`: their chance of a slot under the
/// session's posterior (conscience.rs `propensity`). Then the pool itself, `#borg-pool
/// <id>=<base>[:s],… @<check>` in ranking order (`:s` a scoped lesson, base conscience.rs `pool_base`,
/// unrounded), so the `asked` record can carry it (`pool_in`) and `borg debug ope` can replay the draw. Both
/// lines carry the check that drew (its id, one draw per check), which ties the p of an asked lesson
/// to the pool its draw was over.
fn append_p_of(session: &str, pool: &[(f64, &conscience::Challenge)], asked: &[&conscience::Challenge], check: &str) {
    if asked.is_empty() {
        return;
    }
    let p = conscience::propensity(pool, session);
    let chosen: Vec<(&str, f64)> = asked.iter().filter_map(|c| p.get(&c.id).map(|p| (c.id.as_str(), *p))).collect();
    let items: Vec<String> =
        pool.iter().map(|(s, c)| format!("{}={}{}", c.id, conscience::pool_base(*s, c), if c.scope.is_empty() { "" } else { ":s" })).collect();
    let pool = format!("#borg-pool {}{}", items.join(","), tag(check));
    append(session, &p_line("#borg-p", chosen, Some(check)).map_or(pool.clone(), |p| format!("{p}\n{pool}")));
}

/// Splits `line` into its items and its ` @<check>` tag (None without one).
fn tagged(line: &str) -> (&str, Option<&str>) {
    match line.rsplit_once(" @") {
        Some((items, check)) if !check.is_empty() && check.bytes().all(|b| b.is_ascii_hexdigit()) => (items, Some(check)),
        _ => (line, None),
    }
}

/// The pool behind `ids` (`append_p_of`): the `#borg-pool` line of the check that wrote the latest
/// `#borg-p` entry of every one of them, as (ids, bases, scoped); empty when their latest entries come
/// from different checks, from a check without a pool, or from a line before checks were tagged (never
/// a guess: the p of one draw is never paired with another draw's pool).
fn pool_in(state: &str, ids: &[String]) -> (Vec<String>, Vec<f64>, Vec<bool>) {
    let parse = |line: &str| -> Option<(Vec<String>, Vec<f64>, Vec<bool>)> {
        let mut out = (Vec::new(), Vec::new(), Vec::new());
        for item in line.split(',') {
            let (id, rest) = item.rsplit_once('=')?;
            let (base, scoped) = match rest.strip_suffix(":s") {
                Some(b) => (b, true),
                None => (rest, false),
            };
            out.0.push(id.trim().to_string());
            out.1.push(base.trim().parse::<f64>().ok()?);
            out.2.push(scoped);
        }
        Some(out)
    };
    // The check of each id's latest p entry.
    let mut check: std::collections::HashMap<&str, Option<&str>> = std::collections::HashMap::new();
    for line in state.lines().filter_map(|l| l.strip_prefix("#borg-p ")) {
        let (items, tag) = tagged(line);
        for (id, _) in items.split(',').filter_map(|it| it.rsplit_once('=')) {
            check.insert(id.trim(), tag);
        }
    }
    let Some(Some(tag)) = ids.first().and_then(|i| check.get(i.as_str())).copied() else { return Default::default() };
    if !ids.iter().all(|i| check.get(i.as_str()).copied().flatten() == Some(tag)) {
        return Default::default();
    }
    state
        .lines()
        .rev()
        .filter_map(|l| l.strip_prefix("#borg-pool "))
        .map(tagged)
        .filter(|(_, t)| *t == Some(tag))
        .find_map(|(items, _)| parse(items).filter(|(pool, _, _)| ids.iter().all(|i| pool.contains(i))))
        .unwrap_or_default()
}

/// For each of `ids`, its propensity in the state file's latest `#borg-p` entry for it, whatever check
/// wrote it (a line of an older binary has no tag); empty when any of them has none (unknown, never a
/// guess).
fn propensity_in(state: &str, ids: &[String]) -> Vec<f64> {
    let mut seen: std::collections::HashMap<&str, f64> = std::collections::HashMap::new();
    for line in state.lines().filter_map(|l| l.strip_prefix("#borg-p ")) {
        for (id, p) in tagged(line).0.split(',').filter_map(|it| it.rsplit_once('=')) {
            if let Ok(p) = p.trim().parse::<f64>() {
                seen.insert(id.trim(), p);
            }
        }
    }
    ids.iter().map(|i| seen.get(i.as_str()).copied()).collect::<Option<Vec<f64>>>().unwrap_or_default()
}

/// For each of `ids`: its grade and rank in the session's latest graded check that graded it, and that
/// check's number of applies (the largest when the ids come from several checks); (0, 0) and 0 when none.
fn graded_of(session: &str, ids: &[String]) -> (Vec<u8>, Vec<u16>, u16) {
    let state = std::fs::read_to_string(state_file(session)).unwrap_or_default();
    let mut seen: std::collections::HashMap<String, (u8, u16, u16)> = std::collections::HashMap::new();
    for line in state.lines().filter_map(|l| l.strip_prefix("#borg-graded n=")) {
        let Some((n, items)) = line.split_once(' ') else { continue };
        let n: u16 = n.parse().unwrap_or(0);
        for it in items.split(',') {
            let mut p = it.rsplitn(3, ':');
            let (Some(r), Some(g), Some(id)) = (p.next(), p.next(), p.next()) else { continue };
            seen.insert(id.to_string(), (g.parse().unwrap_or(0), r.parse().unwrap_or(0), n));
        }
    }
    let got: Vec<(u8, u16, u16)> = ids.iter().map(|i| seen.get(i).copied().unwrap_or((0, 0, 0))).collect();
    (got.iter().map(|g| g.0).collect(), got.iter().map(|g| g.1).collect(), got.iter().map(|g| g.2).max().unwrap_or(0))
}

/// Outcome tracking (outcome.rs) of `lessons` asked on `channel` (stop; live, a check's ask from before
/// 0.7.6), routed by `check`: `borg learn` later sees whether a correction followed. The `asked` record
/// names the check and carries its p and pool, so a verdict and the settle land on the check that decided
/// the lesson; then its `delivery` record. Nothing with learning off or without lessons.
fn record_asked(session: &str, input: &Value, lessons: &[&conscience::Challenge], channel: &str, check: &str) {
    if !learning() || lessons.is_empty() {
        return;
    }
    let state = std::fs::read_to_string(state_file(session)).unwrap_or_default();
    let ids: Vec<String> = lessons.iter().map(|c| c.id.clone()).collect();
    let members: Vec<&str> = ids.iter().map(String::as_str).collect();
    let (grades, ranks, applied) = graded_of(session, &ids);
    let p = if check.is_empty() { propensity_in(&state, &ids) } else { tagged_p(&state, "#borg-p ", check, &members) };
    let (pool, base, scoped) = pool_in(&state, &ids);
    let asked = outcome::Outcome {
        kind: outcome::ASKED.into(),
        session: session.into(),
        lessons: ids.clone(),
        ms: learn::now_ms(),
        repo: repo_of(input.get("cwd").and_then(Value::as_str).unwrap_or_default()),
        // The asked lessons' disagreements (outcome.rs `contradicted` reads them across the session's records).
        groups: conscience::disagreement_ids(lessons),
        channel: channel.into(),
        grades,
        ranks,
        applied,
        p,
        pool,
        base,
        scoped,
        check: check.into(),
        ver: lessons.iter().map(|c| c.ver()).collect(),
        ..Default::default()
    };
    let _ = outcome::append(&learn::home().join("outcomes.jsonl"), &asked);
    record_route(session, input, check, ids, channel, outcome::ROUTE_ASKED, "");
}

/// The stop asks `selected`, routed by its `check`: one block (the queen's, when it asks too),
/// `#borg-asked <ids> @<check>`, its `asked` record and its `delivery` record.
fn stop_ask(h: &dyn Harness, session: &str, input: &Value, mut lessons: Vec<&conscience::Challenge>, check: &str) -> Option<Value> {
    // Shown in an order stable within the session but different across sessions: no lesson always
    // sits first (position bias; memory.rs `shuffle`).
    crate::memory::shuffle(&mut lessons, session);
    let log = lessons.iter().map(|c| c.id.as_str()).collect::<Vec<_>>().join(",");
    // An empty `#borg-asked` still ends the turn (prefilter.rs `turn`): it carries no tag.
    let marker = if lessons.is_empty() { "#borg-asked ".to_string() } else { format!("#borg-asked {log}{}", tag(check)) };
    append(session, &marker);
    if !lessons.is_empty() {
        // The blocked message is the work before the questions (R1 `pending`).
        let _ = crate::fence::append(&edits_file(session), format!("{}\n{marker}\n", one_line(&full_proposal(h, input), EVIDENCE_CHARS)).as_bytes());
    }
    // L4 (queen.rs): a rare, budgeted question to the engineer when the conscience had nothing
    // or its lessons contradict each other (its block then carries the lessons too).
    let prompts = std::fs::read_to_string(prompts_file(session)).unwrap_or_default();
    let fence = h.caps().declaration_fence;
    let queen = crate::queen::stop(session, input, &|| harness::plan(h.caps(), input), &prompts, &lessons, fence);
    if lessons.is_empty() {
        return queen;
    }
    record_asked(session, input, &lessons, "stop", check);
    let out = queen.or_else(|| Some(harness::block(conscience::render_for(&lessons, fence))));
    let chars = out.as_ref().and_then(harness::continues).map_or(0, str::len);
    log_cost(session, &format!("block questions={} chars={chars}", lessons.len()));
    stat(session, input, crate::stats::BLOCK, |e| {
        e.n = lessons.len() as u64;
        e.lessons = lessons.iter().map(|c| c.id.clone()).collect();
        e.channel = "stop".into();
    });
    out
}

/// `borg hook <harness> <event>`, the event on stdin: routes the repo to its collective (an off repo
/// leaves no trace), records presence, then answers through steering, the experts and [`dispatch`],
/// with the messages from other sessions (msg.rs). The answer is what the harness reads back
/// (`Harness::answer`), which main.rs writes to stdout.
/// An unknown harness, like any failure here, lets the drone continue untouched: silence, exit 0. A
/// panic on the way is no answer, as the harness reads none (`read_back`: Antigravity's `{}`); main.rs
/// keeps its message off stderr.
#[must_use]
pub fn main(name: &str, event: &str) -> harness::Answer {
    let Some(h) = harness::by_name(name) else { return harness::Answer::default() };
    let mut raw = String::new();
    let _ = std::io::stdin().read_to_string(&mut raw);
    read_back(h, event, || respond(h, event, &raw))
}

/// What `h` reads back for `event` from `respond`'s answer: a panic in it is no answer, which `h`
/// answers as it answers nothing (Antigravity's `{}`, silence elsewhere).
fn read_back(h: &dyn Harness, event: &str, respond: impl FnOnce() -> Option<Value>) -> harness::Answer {
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(respond)).ok().flatten();
    h.answer(event, out.unwrap_or(Value::Null))
}

/// [`main`]'s answer to the native payload `raw` of `h`'s `event`, as the core gives it (Claude-shaped);
/// None: no answer.
fn respond(h: &dyn Harness, event: &str, raw: &str) -> Option<Value> {
    let parsed: Value = serde_json::from_str(raw).unwrap_or(Value::Null);
    let given = !parsed.is_null();
    let mut input = h.normalise(parsed);
    // A payload the harness says is no event (Antigravity's later model calls of a turn): no answer.
    if given && input.is_null() {
        return None;
    }
    // A pid only from a harness that sends its own: presence reads a gone one as an ended drone.
    if !h.caps().sends_pid
        && let Some(m) = input.as_object_mut()
    {
        m.shift_remove("pid");
    }
    // Which mind is this repo part of? Decided before anything is read or written: an off repo
    // (or a broken config) leaves no trace at all.
    let cwd = input.get("cwd").and_then(Value::as_str).unwrap_or_default();
    let route = match collective::load() {
        Ok(cfg) => collective::route(cfg.as_ref(), cwd, &learn::home()),
        Err(_) => collective::Route::Off,
    };
    let collective::Route::Collective { home, name, .. } = route else { return None };
    let features = evolution::automatic();
    // A hook never hangs: its writes that meet an erase wait at most this in all, then are skipped
    // (fence.rs). The waiter it execs into sets the same again (listen.rs `main`): once its wait is
    // spent, a write of it that meets an erase is skipped at once.
    crate::fence::set_budget(crate::fence::HOOK_WAIT);
    // Claude Code's background Stop hook: becomes the session's waiter (listen.rs `Rewake`), or exits.
    if event == "wait" {
        if features.uses_store() {
            crate::listen::rewake(&home, input.get("session_id").and_then(Value::as_str).unwrap_or_default(), cwd, features);
        }
        return None;
    }
    if !features.uses_store() {
        return answered(h, event, &input, (&home, &name), features);
    }
    // SAFETY: single-threaded at this point; everything below (and the background `borg learn` it
    // spawns) inherits the collective's own store and scratch state.
    unsafe {
        std::env::set_var("BORG_HOME", &home);
        // borg's own model calls go through the drone's harness (runner.rs); `borg learn` reads it too.
        std::env::set_var("BORG_HARNESS", h.name());
        if std::env::var_os("BORG_STATE").is_none() {
            std::env::set_var("BORG_STATE", home.join("state"));
        }
    }
    answered(h, event, &input, (&home, &name), features)
}

/// The answer to canonical `event` of `h` in the collective [`respond`] routed it to and entered
/// (`home`, `name`): presence, then steering, the experts and [`dispatch`], the hand-off notice and the
/// messages.
fn answered(h: &dyn Harness, event: &str, input: &Value, route: crate::presence::Destination<'_>, features: Features) -> Option<Value> {
    let (home, _) = route;
    let now = learn::now_ms();
    let session = input.get("session_id").and_then(Value::as_str).unwrap_or("unknown");
    let turn = HookTurn { h, event, input, session, now };
    // Bookkeeping for wakes; a plain session costs one opt-in stat in addition to the pre-tool guards.
    if features.messaging {
        crate::listen::auto_opt_in(home, h, event, session, input, now);
    }
    crate::listen::touch(home, event, session, now, features);
    match event {
        // A start (an older install) and a halted turn read and write nothing more.
        "start" | "halted" => None,
        "pre_tool" => turn.pre_tool(home, features.messaging),
        _ if features.uses_store() => turn.answer_active(route, features),
        _ => {
            if event == "end" {
                crate::presence::end_existing(home, session, now);
            }
            let stopping = crate::listen::stopping(home, event, session, now, features);
            let out = crate::listen::after_stop((home, h), stopping.as_ref(), input, None, features);
            harness::with_budgets(h, input, out)
        }
    }
}

struct HookTurn<'a> {
    h: &'a dyn Harness,
    event: &'a str,
    input: &'a Value,
    session: &'a str,
    now: i64,
}

impl HookTurn<'_> {
    /// Before a tool call, a stale pause cannot mask an ownership refusal with messaging disabled.
    fn pre_tool(&self, home: &Path, messaging: bool) -> Option<Value> {
        let Self { h, input, session, now, .. } = *self;
        let out = if messaging {
            if !crate::steer::active(home) && !crate::handoff::fenced(home) {
                return None;
            }
            let started = crate::presence::read(home, session).map(|p| p.started);
            crate::steer::around(home, "pre_tool", input, (started, now), || None)
        } else {
            crate::steer::ownership_refusal(home, input)
        };
        harness::with_budgets(h, input, out)
    }

    fn answer_active(&self, route: crate::presence::Destination<'_>, features: Features) -> Option<Value> {
        let (home, _) = route;
        let Self { h, event, input, session, now } = *self;
        let me = crate::presence::touch(route, (h.name(), event), input, now, features);
        if features.messaging {
            handoff_event(home, event, session, input);
        }
        let started = me.as_ref().map(|p| p.started);
        // Hold off wakes until the stop's full answer is out.
        let stopping = crate::listen::stopping(home, event, session, now, features);
        let inner = || match event {
            "prompt" => on_prompt(self, features),
            _ if features.learning => crate::expert_route::checkpoint(h, event, input, || dispatch(h, event, input)),
            _ => None,
        };
        let out = if features.messaging { crate::steer::around(home, event, input, (started, now), inner) } else { inner() };
        let out = out.map(|o| continued(h, event, input, o));
        let out = crate::listen::after_stop((home, h), stopping.as_ref(), input, out, features);
        let out = harness::with_budgets(h, input, out);
        if !features.messaging {
            return out;
        }
        // A hand-off waiting for this clone once per session, ahead of the messages' share.
        let out = if event == "prompt" { crate::handoff::notice(home, h.caps(), input, me.as_ref(), out) } else { out };
        crate::msg::deliver(home, h.caps(), event, input, started, now, out)
    }
}

/// Resume interrupted hand-offs, refresh an open offer, and keep track of the work it would carry.
fn handoff_event(home: &Path, event: &str, session: &str, input: &Value) {
    let cwd = input.get("cwd").and_then(Value::as_str).unwrap_or_default();
    match event {
        "prompt" => crate::handoff::resume_interrupted(home, session, cwd),
        "stop" => crate::handoff::at_stop(home, session, cwd),
        "post_tool" => crate::handoff::note_written(session, input),
        _ => {}
    }
}

/// A stop answer `out` that continues the turn ([`harness::continues`]) as `h` answers one
/// ([`Harness::continue_stop`]); any other answer, and any other event's, as it is. Every writer's
/// continuation is the canonical block alone (`{"decision", "reason"}`: the conscience's, the queen's,
/// the experts', `BORG_CRITIC`'s), so its text is all it carries.
fn continued(h: &dyn Harness, event: &str, input: &Value, out: Value) -> Value {
    let text = (event == "stop").then(|| harness::continues(&out)).flatten().map(str::to_string);
    let Some(text) = text else { return out };
    h.continue_stop(text, input)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stop's continuation, whoever wrote it, leaves the hook in the harness's shape: Codex, omp and
    /// opencode get the block byte for byte (their adapters read `decision`), Claude Code from 2.1.163
    /// the Stop's additionalContext; an answer that lets the turn end passes as it is.
    #[test]
    fn a_stop_continuation_leaves_in_its_harnesss_shape_and_nothing_else_changes() {
        let dir = std::env::temp_dir().join(format!("borg-hook-continued-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let t = dir.join("t.jsonl");
        std::fs::write(&t, format!("{}\n", json!({"type": "assistant", "version": "2.1.350", "message": {"content": []}}))).unwrap();
        let input = json!({"session_id": "s", "transcript_path": t, "stop_hook_active": false});
        let block = harness::block(conscience::GENERIC.to_string());
        let text = block.to_string();
        for name in ["codex", "omp", "opencode"] {
            let out = continued(harness::by_name(name).unwrap(), "stop", &input, block.clone());
            assert_eq!(out.to_string(), text, "{name}: byte for byte");
        }
        let claude = continued(harness::by_name("claude").unwrap(), "stop", &input, block.clone());
        assert_eq!(claude, json!({"hookSpecificOutput": {"hookEventName": "Stop", "additionalContext": conscience::GENERIC}}));
        assert_eq!(continued(harness::by_name("claude").unwrap(), "stop", &input, claude.clone()), claude, "shaped once or twice, the same");
        let prompt_block = continued(harness::by_name("claude").unwrap(), "prompt", &input, block.clone());
        assert_eq!(prompt_block.to_string(), text, "a prompt's block is no stop's");
        for ends in [json!({}), json!({"listen": true}), json!({"continue": false, "stopReason": "paused"})] {
            assert_eq!(continued(harness::by_name("claude").unwrap(), "stop", &input, ends.clone()), ends);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A panic while answering is no answer: Antigravity still reads its one JSON object (`{}`), any
    /// other harness silence, as for an event borg has nothing to say to.
    #[test]
    fn a_panic_while_answering_is_answered_as_no_answer() {
        let panics = || -> Option<Value> { panic!("a bug on the way") };
        let ag = harness::by_name("antigravity").unwrap();
        assert_eq!(read_back(ag, "stop", panics).stdout.as_deref(), Some("{}"));
        assert_eq!(read_back(harness::by_name("claude").unwrap(), "stop", panics), harness::Answer::default());
    }

    /// The shortlist without vectors: `ranked`'s top `SHORTLIST` (vectors.rs `extended` with none).
    fn top<'c>(ranked: &[(f64, &'c conscience::Challenge)]) -> Vec<&'c conscience::Challenge> {
        ranked.iter().take(crate::vectors::SHORTLIST).map(|(_, c)| *c).collect()
    }

    /// Lessons about `topic{i}` with words of `i`'s own, ranked over a work naming the first `named`:
    /// those match, by falling score; the rest match no word.
    fn ranked_store(n: usize, named: usize) -> (Vec<conscience::Challenge>, String) {
        let cs: Vec<conscience::Challenge> = (0..n)
            .map(|i| conscience::Challenge {
                id: format!("L{i:02}"),
                question: format!("Does the topic{i} handler keep its topic{i} invariant {}?", "and its limits ".repeat(i % 3 + 1)),
                consequence: format!("topic{i} breaks"),
                origin_ms: i as i64,
                weight: 1.0,
                trust: crate::trust::NEUTRAL,
                ..Default::default()
            })
            .collect();
        let work = (0..named).map(|i| format!("topic{i} ").repeat(named - i)).collect::<String>();
        (cs, work)
    }

    /// `learned_explore` at share `BOUNDARY_SHARE`, seed 7, no Q, each line at `whole::cost`.
    fn learned_at<'c>(
        m: &crate::rank::RankModel,
        eligible: &[&'c conscience::Challenge],
        ranked: &[(f64, &'c conscience::Challenge)],
        budget: usize,
        shortlist: &Shortlist<'_, 'c>,
    ) -> Option<Learned<'c>> {
        learned_explore(m, eligible, ranked, (budget, crate::whole::BOUNDARY_SHARE, 7), shortlist, &std::collections::HashMap::new(), &crate::whole::cost)
    }

    fn ids(v: &[&conscience::Challenge]) -> Vec<String> {
        v.iter().map(|c| c.id.clone()).collect()
    }

    /// A learned order (here one lesson's effect) fills the prefix by its key, today's fill order behind
    /// it, and says whether the prefix moved; the draws past it keep their exact chances (those of this
    /// order). A learned key that keeps today's prefix moves nothing; a pool that fits takes today's path.
    #[test]
    fn a_learned_order_fills_the_prefix_by_its_key() {
        let (cs, work) = ranked_store(20, 12);
        let ranked = conscience::rank(&cs, &work);
        let eligible = crate::whole::eligible(&cs, &ranked, "");
        let budget = 6 * crate::whole::cost(&cs[0]);
        let today = crate::whole::explore(eligible.clone(), || top(&ranked), &ranked, budget, crate::whole::BOUNDARY_SHARE, 7);
        assert!(!ids(&today.filled.order).contains(&"L11".to_string()), "the premise: today's prefix leaves L11 out");
        let mut m = crate::rank::RankModel { lessons: [("L11".to_string(), 30.0)].into(), ..crate::rank::RankModel::prior() };
        m.hash = m.content_hash();
        let l = learned_at(&m, &eligible, &ranked, budget, &top).unwrap();
        assert!(l.moved);
        assert_eq!(l.e.filled.order[0].id, "L11", "the key fills first");
        assert_eq!(ids(&l.e.filled.order[1..]), ids(&today.filled.order[..l.e.filled.order.len() - 1]), "then today's order");
        assert_eq!(ids(&l.today), ids(&crate::whole::fill_order(&eligible, top(&ranked), &ranked)), "today's fill order, for the log");
        // The chances are this order's: L11, then today's fill order without it.
        let order: Vec<(f64, &conscience::Challenge)> =
            l.today.iter().filter(|c| c.id == "L11").chain(l.today.iter().filter(|c| c.id != "L11")).map(|c| (0.0, *c)).collect();
        assert_eq!(l.e.chances(), crate::whole::explore(eligible.clone(), Vec::new, &order, budget, crate::whole::BOUNDARY_SHARE, 7).chances());
        // An effect on the lesson today puts first keeps today's prefix: nothing moved.
        let mut first = crate::rank::RankModel { lessons: [(ranked[0].1.id.clone(), 1.0)].into(), ..crate::rank::RankModel::prior() };
        first.hash = first.content_hash();
        let l = learned_at(&first, &eligible, &ranked, budget, &top).unwrap();
        assert!(!l.moved);
        assert_eq!(ids(&l.e.filled.order), ids(&today.filled.order));
        assert!(learned_at(&m, &eligible, &ranked, usize::MAX / 2, &top).is_none(), "a pool that fits takes today's path");
    }

    /// The anchor is today's fill, its shortlist head included: with vector hits below rank 30 hoisted
    /// into the head (in the vector index's order, not the score's), the prior fills exactly as today's
    /// `explore` does, chances and all, and a model a hair off its prior (small effects on every lesson,
    /// a slight `vector` and `act` coefficient) keeps the same prefix: nothing moved. A model whose
    /// evidence is strong (`vector` + 3) still moves them.
    #[test]
    fn a_learned_order_is_anchored_on_todays_fill_with_its_vector_hits() {
        // Each lesson's line a word longer than the last, so no two scores tie (a tie has no margin).
        let cs: Vec<conscience::Challenge> = (0..60)
            .map(|i| conscience::Challenge {
                id: format!("L{i:02}"),
                question: format!("Does the topic{i} handler keep its topic{i} invariant{}?", " and its limits".repeat(i + 1)),
                consequence: format!("topic{i} breaks"),
                origin_ms: i as i64,
                weight: 1.0,
                trust: crate::trust::NEUTRAL,
                ..Default::default()
            })
            .collect();
        let work: String = (0..50).map(|i| format!("topic{i} ")).collect();
        let ranked = conscience::rank(&cs, &work);
        assert!(ranked.windows(2).all(|w| w[0].0 > w[1].0), "the premise: no two scores tie");
        assert!(ranked.len() >= 45, "the premise: 45 lessons ranked");
        // Five vector hits from ranks 41 to 45, in the index's order (reversed by score).
        let hits: Vec<&conscience::Challenge> = ranked[40..45].iter().rev().map(|(_, c)| *c).collect();
        let head: Vec<&conscience::Challenge> = top(&ranked).into_iter().chain(hits.iter().copied()).collect();
        let eligible = crate::whole::eligible(&cs, &ranked, "");
        // The prefix ⌊(1 − s)·B⌋ holds the head exactly.
        let budget = (head.iter().map(|c| crate::whole::cost(c)).sum::<usize>() as f64 / (1.0 - crate::whole::BOUNDARY_SHARE)).ceil() as usize;
        let today = crate::whole::explore(eligible.clone(), || head.clone(), &ranked, budget, crate::whole::BOUNDARY_SHARE, 7);
        let prefix = ids(&today.filled.order);
        assert!(hits.iter().all(|h| prefix.contains(&h.id)), "the premise: today's prefix holds the vector hits");
        let prior = learned_at(&crate::rank::RankModel::prior(), &eligible, &ranked, budget, &|_| head.clone()).unwrap();
        assert_eq!(ids(&prior.e.filled.order), prefix, "the prior fills as today, byte for byte");
        assert_eq!(ids(&prior.e.filled.dropped), ids(&today.filled.dropped));
        assert_eq!(prior.e.chances(), today.chances());
        assert!(!prior.moved);
        let mut near = crate::rank::RankModel::prior();
        near.lessons = cs.iter().enumerate().map(|(i, c)| (c.id.clone(), (i % 5) as f64 * 1e-4)).collect();
        near.coef[crate::rank::VECTOR] = 1e-4;
        near.coef[crate::rank::ACT] = 1e-4;
        near.hash = near.content_hash();
        let l = learned_at(&near, &eligible, &ranked, budget, &|_| head.clone()).unwrap();
        assert!(!l.moved, "a model a hair off its prior moves nothing");
        assert_eq!(ids(&l.e.filled.order), prefix);
        let mut strong = crate::rank::RankModel::prior();
        strong.coef[crate::rank::VECTOR] = -3.0;
        strong.hash = strong.content_hash();
        let l = learned_at(&strong, &eligible, &ranked, budget, &|_| head.clone()).unwrap();
        assert!(l.moved && hits.iter().any(|h| !ids(&l.e.filled.order).contains(&h.id)), "strong evidence against vector hits moves them out");
    }

    /// The pool log names the order that filled each pool, so the readout rebuilds it (rank_ope.rs
    /// `sets`): a pool filled live, logged (pools.rs `Rows::of`, `pooled`) and read back (rank.rs
    /// `logged`). Under today's order logged and today take one set; under a learned order the model that
    /// filled it takes the logged set. Both pools' prefixes skip a lesson (picked then dropped is not the
    /// fill order).
    #[test]
    fn the_readout_rebuilds_the_order_that_filled_the_pool() {
        let (cs, work) = ranked_store(20, 12);
        let raw = conscience::raw(&cs, &work);
        let ranked = conscience::rank_raw(&cs, raw.clone(), "");
        let eligible = crate::whole::eligible(&cs, &ranked, "");
        let mut m = crate::rank::RankModel { lessons: [("L11".to_string(), 30.0)].into(), ..crate::rank::RankModel::prior() };
        m.hash = m.content_hash();
        let skipped = |e: &crate::whole::Explored| e.filled.met.windows(2).any(|w| w[0] > w[1]);
        let today_at = |budget| crate::whole::explore(eligible.clone(), || top(&ranked), &ranked, budget, crate::whole::BOUNDARY_SHARE, 7);
        // The first budget (in tokens past 3 lines) at which both prefixes skip a lesson and the model moved its prefix.
        let budget = (3 * crate::whole::cost(&cs[0])..20 * crate::whole::cost(&cs[0]))
            .find(|&b| skipped(&today_at(b)) && learned_at(&m, &eligible, &ranked, b, &top).is_some_and(|l| l.moved && skipped(&l.e)))
            .expect("the premise: a budget at which each prefix skips a lesson");
        let today = today_at(budget);
        let learned = learned_at(&m, &eligible, &ranked, budget, &top).unwrap();
        let d = std::env::temp_dir().join(format!("borg-hook-fill-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (applied, pending, none) = (Vec::new(), Vec::new(), std::collections::HashSet::new());
        let (lessons, outcomes) = (d.join("lessons.jsonl"), d.join("outcomes.jsonl"));
        for (check, e, by) in [("today", &today, None), ("learned", &learned.e, Some(&learned))] {
            let at = crate::pools::Scored { challenges: &cs, raw: &raw, ranked: &ranked, budget, cost: &crate::whole::cost, before: Default::default() };
            let mut rows = crate::pools::Rows::of(e, at);
            if let Some(l) = by {
                rows.filled_by(&m.hash, l.moved, &l.today);
            }
            let c = crate::pools::Check {
                session: "s",
                check,
                idx: 0,
                stop_ms: 1,
                line: "",
                model: "",
                prompt_hash: "",
                failed: false,
                applied: &applied,
                pending: &pending,
                text: &work,
                scope_text: "",
                challenges: &cs,
                delivered: &none,
                in_play: &none,
                lessons: &lessons,
                outcomes: &outcomes,
            };
            let line = serde_json::to_string(&crate::pools::pooled(&rows, &c)).unwrap();
            crate::learn::append_line(&crate::pools::path(&d), &line).unwrap();
        }
        let log = crate::rank::logged(&d, None, None).unwrap();
        let names = |c: &crate::rank::LoggedCheck, set: &[usize]| -> Vec<String> {
            let mut v: Vec<String> = set.iter().map(|&i| log.lessons[c.members[i].lesson as usize].clone()).collect();
            v.sort();
            v
        };
        let [t, l] = [&log.checks[0], &log.checks[1]];
        let st = crate::rank_ope::sets(t, &log.lessons, &crate::rank::RankModel::prior());
        assert_eq!(names(t, &st[0]), names(t, &st[1]), "today's order filled it: logged is today");
        let sl = crate::rank_ope::sets(l, &log.lessons, &m);
        assert_eq!(names(l, &sl[0]), names(l, &sl[2]), "the model that filled it: logged is learned");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Instructions and CPU time of a check's pool ordering, today's and a learned model's
    /// (`BORG_POOL_BENCH_MODE=today|learned`), over the lessons file `BORG_POOL_BENCH_STORE`, `_ITERS`
    /// times, a work text naming 60 of its lessons, today's budget, the lines costed once as `pool` does.
    /// The model moves `vector`, `relative` and `q` and has an effect on every third lesson; the Q values
    /// are given (the one read of the outcomes, pools.rs `before`, is measured apart, and both paths of a
    /// detached check make it). Run single core, e.g. under `taskset -c 3`, or under callgrind with
    /// `--toggle-collect='*bench_order*'`.
    #[test]
    #[ignore = "a benchmark on a store copy"]
    fn pool_order_benchmark() {
        let path = PathBuf::from(std::env::var("BORG_POOL_BENCH_STORE").expect("BORG_POOL_BENCH_STORE"));
        let iters: usize = std::env::var("BORG_POOL_BENCH_ITERS").ok().and_then(|v| v.parse().ok()).unwrap_or(10);
        let learned = std::env::var("BORG_POOL_BENCH_MODE").is_ok_and(|v| v == "learned");
        let cs = conscience::load_store_unweighted(&path, None);
        let work: String = cs.iter().step_by((cs.len() / 60).max(1)).take(60).map(|c| format!("{}\n", c.question)).collect();
        let mut m = crate::rank::RankModel::prior();
        m.coef[crate::rank::VECTOR] = 1.5;
        m.coef[crate::rank::RELATIVE] = 0.5;
        m.coef[crate::rank::Q] = 0.3;
        m.lessons = cs.iter().step_by(3).enumerate().map(|(i, c)| (c.id.clone(), (i % 7) as f64 * 0.1 - 0.3)).collect();
        m.hash = m.content_hash();
        let q: std::collections::HashMap<String, f64> = cs.iter().step_by(2).map(|c| (c.id.clone(), 0.2)).collect();
        let raw = conscience::raw(&cs, &work);
        let ranked = conscience::rank_raw(&cs, raw, "");
        let eligible = crate::whole::eligible(&cs, &ranked, "");
        let tokens = crate::whole::TOKENS;
        assert!(eligible.iter().map(|c| crate::whole::cost(c)).sum::<usize>() > tokens, "the budget cuts the pool");
        let costs: std::collections::HashMap<&str, usize> = eligible.iter().map(|c| (c.id.as_str(), crate::whole::cost(c))).collect();
        let cost = |c: &conscience::Challenge| costs.get(c.id.as_str()).copied().unwrap_or(0);
        // One check's ordering, today's or the model's: what callgrind counts (`--toggle-collect='*bench_order*'`).
        #[inline(never)]
        fn bench_order<'c>(
            m: Option<&crate::rank::RankModel>,
            eligible: &[&'c conscience::Challenge],
            ranked: &[(f64, &'c conscience::Challenge)],
            (tokens, seed): (usize, u64),
            q: &std::collections::HashMap<String, f64>,
            cost: &dyn Fn(&conscience::Challenge) -> usize,
        ) -> usize {
            match m {
                Some(m) => {
                    learned_explore(m, eligible, ranked, (tokens, crate::whole::BOUNDARY_SHARE, seed), &top, q, cost).map_or(0, |l| l.e.filled.order.len())
                }
                None => {
                    crate::whole::explore_with(eligible.to_vec(), || top(ranked), ranked, tokens, crate::whole::BOUNDARY_SHARE, seed, cost).filled.order.len()
                }
            }
        }
        let shown: usize = (0..iters).map(|i| bench_order(learned.then_some(&m), &eligible, &ranked, (tokens, i as u64), &q, &cost)).sum();
        eprintln!(
            "lessons {} eligible {} ranked {} iters {iters} mode {} prefix {}",
            cs.len(),
            eligible.len(),
            ranked.len(),
            if learned { "learned" } else { "today" },
            shown / iters.max(1)
        );
    }

    #[test]
    fn every_file_of_an_edit_survives_the_cut_of_its_text() {
        let long = "x".repeat(700);
        let input = json!({"file_path": "/w/a.rs", "new_string": long, "edits": [{"file_path": "/w/b.rs", "new_string": "more"}]});
        let text = edit_text("Edit", &input).unwrap();
        assert!(text.starts_with("/w/a.rs /w/b.rs x"), "{}", &text[..40]);
        assert_eq!(text.chars().count(), 600);
        let multi = json!({"file_path": "/w/a.rs", "edits": [{"old_string": "a", "new_string": "b"}, {"old_string": "c", "new_string": "d"}]});
        assert_eq!(edit_text("MultiEdit", &multi).as_deref(), Some("/w/a.rs b d"), "Claude's MultiEdit reads as before");
        assert_eq!(touched(&input, "Edit"), "/w/a.rs /w/b.rs");
    }

    #[test]
    fn a_waiting_ask_is_graded_again_and_a_waiting_hand_over_is_not() {
        let c = "0123456789ab";
        let queue = format!("A,B @{c}\ninstead-next C @{c}\nlive D @{c}\nlive-next E\nplacebo F @{c}\n");
        assert_eq!(waiting_in(&queue, true).collect::<Vec<_>>(), ["A", "B", "C"], "a detached check's");
        assert_eq!(waiting_in(&queue, false).collect::<Vec<_>>(), ["A", "B", "C", "D", "E"], "a stop's own check's, as before");
    }

    #[test]
    fn a_detached_checks_questions_name_the_turn_it_judged() {
        let edits = "#borg-proposal 0123456789ab first try\nwork\n#borg-proposal 0123456789ab I drop the token.\n#borg-proposal 00000000000f other\n";
        assert_eq!(proposal_of(edits, "0123456789ab"), Some("I drop the token."), "the latest line of that check");
        assert_eq!(proposal_of(edits, "0123456789"), None, "a whole id only");
        assert_eq!(proposal_of(edits, ""), None, "a line of an older binary has no check");
        let l = conscience::Challenge { id: "L1".into(), question: "Is the budget drained?".into(), ..Default::default() };
        let text = conscience::render_late_for(&[&l], &one_line("I drop\n the token.", LATE_EXCERPT), false);
        assert!(text.contains("your turn that ended with \"I drop the token.…\"") && text.contains("1. [L1] Is the budget drained?"), "{text}");
        assert!(text.contains("`<id>: applies`") && text.contains("already settled"), "{text}");
        assert!(conscience::render_late_for(&[&l], "", false).contains("After your last turn"));
    }

    #[test]
    fn propensity_in_takes_the_latest_entry_and_nothing_when_one_is_missing() {
        let state = "#borg-p A=1,B=0.25\n#borg-asked A,B\n#borg-p B=0.5,C=0.1\n";
        let ids = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(propensity_in(state, &ids(&["B", "A"])), [0.5, 1.0]);
        assert_eq!(propensity_in(state, &ids(&["C"])), [0.1]);
        assert!(propensity_in(state, &ids(&["A", "D"])).is_empty(), "D unknown: no guess");
        assert!(propensity_in("", &ids(&["A"])).is_empty());
    }

    #[test]
    fn pool_in_takes_the_pool_of_the_check_that_logged_each_p() {
        let state = "#borg-p A=0.6,B=0.4 @c1\n#borg-pool A=1.5:s,B=0.25,C=2 @c1\n#borg-asked A,B\n#borg-p B=0.5 @c2\n#borg-pool B=0.5,D=0.125:s @c2\n";
        let ids = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(pool_in(state, &ids(&["B"])), (ids(&["B", "D"]), vec![0.5, 0.125], vec![false, true]), "B's latest p is check 2's");
        assert_eq!(pool_in(state, &ids(&["A"])), (ids(&["A", "B", "C"]), vec![1.5, 0.25, 2.0], vec![true, false, false]));
        assert_eq!(pool_in(state, &ids(&["A", "B"])), Default::default(), "A's p from check 1, B's from check 2: no pairing");
        assert_eq!(pool_in("", &ids(&["A"])), Default::default());
        assert_eq!(pool_in(state, &[]), Default::default());
        // A graded check's p has no pool: a later pool that happens to hold the lesson is not its.
        let graded = "#borg-p A=1\n#borg-p B=0.5 @c3\n#borg-pool A=1,B=1 @c3\n";
        assert_eq!(pool_in(graded, &ids(&["A"])), Default::default());
        assert_eq!(pool_in(graded, &ids(&["B"])).0, ids(&["A", "B"]));
        // A state file from before checks were tagged: no pool.
        assert_eq!(pool_in("#borg-p A=1\n#borg-pool A=1,B=2\n", &ids(&["A"])), Default::default());
    }

    #[test]
    fn a_queue_line_names_its_route_its_ids_and_its_check() {
        let c = "0123456789ab";
        assert_eq!(queue_line(&format!("A,B @{c}")), (Queued::Free, vec!["A", "B"], c));
        assert_eq!(queue_line(&format!("placebo X,Y @{c}")), (Queued::Placebo, vec!["X", "Y"], c));
        assert_eq!(queue_line(&format!("instead G0,G1 @{c}")), (Queued::Instead, vec!["G0", "G1"], c));
        assert_eq!(queue_line(&format!("instead-next G2 @{c}")), (Queued::Instead, vec!["G2"], c));
        // An older binary's lines: no check.
        assert_eq!(queue_line("A,B"), (Queued::Free, vec!["A", "B"], ""));
        // A live check's lines, written before 0.7.6: handed over in place of a question.
        assert_eq!(queue_line(&format!("live A @{c}")), (Queued::Ask, vec!["A"], c));
        assert_eq!(queue_line("live A"), (Queued::Ask, vec!["A"], ""));
        assert_eq!(queue_line(&format!("live-next A,B @{c}")), (Queued::Ask, vec!["A", "B"], c));
        assert_eq!(listed(&format!("#borg-asked A,B @{c}\n#borg-asked C\n"), "#borg-asked "), ["A", "B", "C"].into_iter().collect());
    }

    #[test]
    fn a_tagged_propensity_is_its_checks_never_another_checks() {
        let state = "#borg-pf A=1,B=0.5 @c1\n#borg-pf A=0.25 @c2\n#borg-p A=0.75 @c1\n#borg-pf B=0.9\n";
        assert_eq!(tagged_p(state, "#borg-pf ", "c1", &["A", "B"]), [1.0, 0.5]);
        assert_eq!(tagged_p(state, "#borg-pf ", "c2", &["A"]), [0.25]);
        assert!(tagged_p(state, "#borg-pf ", "c2", &["A", "B"]).is_empty(), "B has none at c2: no guess");
        assert_eq!(tagged_p(state, "#borg-p ", "c1", &["A"]), [0.75], "#borg-p and #borg-pf are separate lines");
        assert_eq!(p_line("#borg-pf", [("A", 1.0), ("B", 0.33333)], Some("c1")).as_deref(), Some("#borg-pf A=1,B=0.3333 @c1"));
        assert_eq!(p_line("#borg-p", [], Some("c1")), None);
    }

    #[test]
    fn unjudged_says_why_each_delivered_lesson_has_no_verdict() {
        let c = "0123456789ab";
        let state = format!(
            "#borg-asked A,B,C,D @{c}\n#borg-judged A=pending\n#borg-unjudged B why=slots\n#borg-judged A=pending\n#borg-unjudged D why=failed\n\
             #borg-queued E @{c}\n#borg-judged B=pending\n#borg-asked D\n"
        );
        let why = unjudged(&state);
        assert_eq!(why["A"], outcome::UNJUDGED_TRIES, "two unclear tries");
        assert_eq!(why["B"], outcome::UNJUDGED_SLOTS, "one try is not all of them; the last call left it out");
        assert_eq!(why["C"], outcome::UNJUDGED_NO_CALL);
        assert_eq!(why["D"], outcome::UNJUDGED_NO_CALL, "delivered again after its failed call");
        assert_eq!(why["E"], outcome::UNJUDGED_NO_CALL);
    }

    #[test]
    fn the_declaration_coin_is_fixed_per_check_and_lesson_and_fair() {
        assert_eq!(stripped("0123456789ab", "L1"), stripped("0123456789ab", "L1"));
        let heads = (0..1000).filter(|i| stripped("0123456789ab", &format!("L{i}"))).count();
        assert!((400..600).contains(&heads), "{heads} of 1000");
        let checks = (0..1000).filter(|i| stripped(&format!("{i:012x}"), "L1")).count();
        assert!((400..600).contains(&checks), "{checks} of 1000");
    }

    /// Judge v2's evidence: a free delivery and a placebo get the work so far before them and the work
    /// since after, as a question does; each lesson carries the check that routed it (a stop's block from
    /// before 0.7.6 may carry a live check's waiting ask); a stripped declaration is gone from the shared
    /// evidence.
    #[test]
    fn pending_gives_every_route_the_same_evidence_and_its_own_check() {
        let session = format!("pending-v2-{}", std::process::id());
        let c = |id: &str| conscience::Challenge { id: id.into(), ..Default::default() };
        let all = [c("A"), c("B"), c("C"), c("D"), c("E")];
        let edits = "Plan: the blocked message\n#borg-asked A,B @0000000000c1\n#borg-routed B=0000000000c2\n#borg-answer A: applies. B: skip.\n\
                     edit one\n#borg-work the work so far\n#borg-queued C @0000000000c3\n#borg-placebo D @0000000000c4\nedit two\n\
                     #borg-work later work\n#borg-asked E @0000000000c5\n";
        let _ = std::fs::write(edits_file(&session), edits);
        let state: String = edits.lines().filter(|l| DELIVERED.iter().any(|m| l.starts_with(m))).map(|l| format!("{l}\n")).collect();
        let j = pending(&session, &state, &all, "the final message", When::Stop, "00000000cafe");
        let got: Vec<(&str, &str, &str)> = j.pending.iter().map(|p| (p.lesson.id.as_str(), p.channel, p.check.as_str())).collect();
        assert_eq!(
            got,
            [
                ("A", "stop", "0000000000c1"),
                ("B", "stop", "0000000000c2"),
                ("C", "queued", "0000000000c3"),
                ("D", outcome::PLACEBO, "0000000000c4"),
                ("E", "stop", "0000000000c5")
            ]
        );
        let p = |id: &str| j.pending.iter().find(|p| p.lesson.id == id).unwrap();
        assert_eq!(
            (p("A").before.as_str(), p("C").before.as_str(), p("D").before.as_str()),
            ("Plan: the blocked message", "the work so far", "the work so far")
        );
        assert_eq!(p("C").after, "work since: edit two\nthis turn: the final message");
        assert_eq!(p("D").after, p("C").after, "a placebo is judged as a free delivery");
        assert!(p("A").after.starts_with("work since: ") && p("A").after.contains("edit one | edit two"), "{}", p("A").after);
        assert_eq!(p("A").after, p("B").after, "delivered together, one shared evidence");
        for (id, word) in [("A", "applies"), ("B", "skip")] {
            let x = p(id);
            assert_eq!(x.stripped, stripped(&x.check, id));
            match x.stripped {
                true => assert!(x.declared.is_none() && !x.after.contains(&format!("{id}: {word}")), "{x:?}"),
                false => assert!(x.declared.is_some() && x.after.contains(&format!("{id}: {word}")), "{x:?}"),
            }
        }
        assert!(!p("C").stripped && !p("D").stripped, "only questions are stripped");
        assert!(j.question && j.crowded.is_empty());
        let _ = std::fs::remove_file(edits_file(&session));
    }

    /// History (live mode, before 0.7.6): a lesson handed over free at check A, then asked live at check B,
    /// in a session that runs across the upgrade. The live question still reads as channel live and is
    /// the lesson's latest delivery: the lesson is judged once, on the question, answered or not.
    #[test]
    fn a_live_question_from_before_the_upgrade_is_still_its_lessons_latest_delivery() {
        let session = format!("pending-later-{}", std::process::id());
        let c = |id: &str| conscience::Challenge { id: id.into(), ..Default::default() };
        let all = [c("L"), c("M")];
        let (a, b) = ("00000000000a", "00000000000b");
        let asked = format!("#borg-work so far\n#borg-queued L,M @{a}\nedit one\n#borg-work more\n#borg-asked L @{b}\n#borg-live L ms=1\nedit two\n");
        let state_of = |edits: &str| edits.lines().filter(|l| DELIVERED.iter().any(|m| l.starts_with(m))).map(|l| format!("{l}\n")).collect::<String>();
        let answered = format!("{asked}#borg-answer L: applies\n");
        for edits in [&asked, &answered] {
            let _ = std::fs::write(edits_file(&session), edits);
            for when in [When::Stop, When::End] {
                let j = pending(&session, &state_of(edits), &all, "", when, "00000000cafe");
                let got: Vec<(String, &str, String)> = j.pending.iter().map(|p| (p.lesson.id.clone(), p.channel, p.check.clone())).collect();
                assert_eq!(got, [("M".to_string(), "queued", a.to_string()), ("L".to_string(), "live", b.to_string())], "{when:?}: {edits}");
            }
        }
        let _ = std::fs::remove_file(edits_file(&session));
    }

    /// Judge timing (0.7.5): a stop's judge call judges a free delivery, an early one and a placebo, work
    /// after it or not, and so does the session-end judge.
    #[test]
    fn a_free_delivery_or_placebo_is_judged_at_the_turn_end() {
        let session = format!("pending-work-{}", std::process::id());
        let c = |id: &str| conscience::Challenge { id: id.into(), ..Default::default() };
        let all = [c("A"), c("C"), c("D"), c("E")];
        let state_of = |edits: &str| edits.lines().filter(|l| DELIVERED.iter().any(|m| l.starts_with(m))).map(|l| format!("{l}\n")).collect::<String>();
        let ids = |j: &Judging| j.pending.iter().map(|p| p.lesson.id.clone()).collect::<Vec<_>>();
        let fresh = "Plan: blocked\n#borg-asked A @0000000000c1\n#borg-answer A: applies\n#borg-work so far\n#borg-queued C @0000000000c3\n#borg-placebo D @0000000000c4\n";
        for edits in [fresh.to_string(), format!("{fresh}edit one\n"), format!("{fresh}edit one\n#borg-work later\n#borg-early E @0000000000c5\nedit two\n")] {
            let _ = std::fs::write(edits_file(&session), &edits);
            let state = state_of(&edits);
            let early = edits.contains("#borg-early ");
            for when in [When::Stop, When::End] {
                let want: &[&str] = if early { &["A", "C", "D", "E"] } else { &["A", "C", "D"] };
                assert_eq!(ids(&pending(&session, &state, &all, "", when, "00000000cafe")), want, "{when:?}: {edits}");
            }
        }
        let _ = std::fs::remove_file(edits_file(&session));
    }

    /// The session-end judge (`When::End`): every delivery no verdict settled, a question not answered
    /// and a lesson whose check tries ran out included, never one a verdict settled; what it was shown
    /// (`END_JUDGED`) is settled for every later call, until the lesson is delivered again, and settles
    /// at `borg learn` as having used its tries.
    #[test]
    fn the_session_end_judge_never_outlives_its_lock() {
        let (end, stale) = (end_timeout(), live::stale_ms());
        assert!(i64::try_from(end.as_millis()).unwrap() < stale, "{end:?} against a lock stale after {stale} ms");
        assert!(end <= learn::learn_timeout());
    }

    #[test]
    fn the_session_end_judge_takes_every_open_delivery_once() {
        let session = format!("pending-end-{}", std::process::id());
        let c = |id: &str| conscience::Challenge { id: id.into(), ..Default::default() };
        let all = [c("A"), c("B"), c("C"), c("D"), c("Q")];
        let ids = |j: &Judging| j.pending.iter().map(|p| p.lesson.id.clone()).collect::<Vec<_>>();
        let edits = "Plan\n#borg-asked A,B @0000000000c1\n#borg-answer A: applies\nedit\n#borg-work w\n#borg-queued C,D @0000000000c3\nedit two\nPlan two\n#borg-asked Q @0000000000c4\n";
        let _ = std::fs::write(edits_file(&session), edits);
        let delivered: String = edits.lines().filter(|l| DELIVERED.iter().any(|m| l.starts_with(m))).map(|l| format!("{l}\n")).collect();
        // A changed, B unclear twice (tries spent), C unclear once, D not judged, Q never answered.
        let state = format!("{delivered}#borg-judged A=changed\n#borg-judged B=pending\n#borg-judged C=pending\n#borg-judged B=pending\n");
        assert_eq!(ids(&pending(&session, &state, &all, "", When::Stop, "00000000cafe")), ["C", "D", "Q"], "a check: B's tries are spent");
        assert_eq!(ids(&pending(&session, &state, &all, "", When::End, "00000000cafe")), ["B", "C", "D", "Q"], "the end: every open one");
        let ended = format!("{state}#borg-judged B=pending\n#borg-judged C=changed\n{END_JUDGED}B,C,D,Q\n");
        for when in [When::Stop, When::End] {
            assert!(pending(&session, &ended, &all, "", when, "00000000cafe").pending.is_empty(), "{when:?}: judged at the end once");
        }
        let why = unjudged(&ended);
        assert_eq!((why["B"], why["D"], why["Q"]), (outcome::UNJUDGED_TRIES, outcome::UNJUDGED_TRIES, outcome::UNJUDGED_TRIES));
        // Delivered again after the end (a resumed session): open again.
        let again = format!("{ended}#borg-queued D @0000000000c5\n");
        let _ = std::fs::write(edits_file(&session), format!("{edits}#borg-queued D @0000000000c5\n"));
        assert_eq!(ids(&pending(&session, &again, &all, "", When::End, "00000000cafe")), ["D"]);
        assert_eq!(unjudged(&again)["D"], outcome::UNJUDGED_NO_CALL);
        let _ = std::fs::remove_file(edits_file(&session));
    }

    /// An erase while the session-end judge runs: its next call sends neither the erased lesson nor the
    /// state lines of the erased episode, which it reads again once the erases changed.
    #[test]
    fn the_session_end_judge_sends_nothing_an_erase_took_meanwhile() {
        let home = std::env::temp_dir().join(format!("borg-end-erased-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("state")).unwrap();
        let session = "end-erased-s1";
        let secret = "no, the vault code is 4471 and it stays out of the logs";
        let e0 = learn::Episode { id: "e0".into(), session: session.into(), ms: 5, correction: secret.into(), ..Default::default() };
        learn::append_jsonl(&home.join("episodes.jsonl"), &e0).unwrap();
        for id in ["L1", "L2"] {
            let l = learn::Lesson { id: id.into(), question: format!("{id} question?"), consequence: "c".into(), version: 1, ..Default::default() };
            learn::append_jsonl(&home.join("lessons.jsonl"), &l).unwrap();
        }
        let ctx = state_file_in(&home.join("state"), session);
        std::fs::write(&ctx, format!("{secret}\n#borg-asked L1,L2 @0000000000c1\nPlan two\n")).unwrap();
        let (l1, l2) = (conscience::Challenge { id: "L1".into(), ..Default::default() }, conscience::Challenge { id: "L2".into(), ..Default::default() });
        let pend = |l| predict::Pending {
            lesson: l,
            before: String::new(),
            after: String::new(),
            declared: None,
            check: String::new(),
            channel: "stop",
            stripped: false,
        };
        let pending = [pend(&l1), pend(&l2)];
        let text = |s: &[Source]| s.iter().map(|s| s.text.iter().collect::<String>()).collect::<String>();
        let state = std::fs::read_to_string(&ctx).unwrap();
        let looked = Looked::new(&home, &ctx, session, &pending, 10_000, crate::forget::Erased::current(&home), &state);
        let (erased, sources) = looked.fresh().unwrap();
        assert!(text(&sources).contains("4471"), "before the erase");
        assert_eq!(unerased(&pending, &erased).len(), 2);
        crate::forget::apply(&home, &["e0", "L2"], "ann@x", 9).unwrap();
        let (erased, sources) = looked.fresh().unwrap();
        assert!(!text(&sources).contains("4471") && text(&sources).contains("Plan two"), "read again: {:?}", text(&sources));
        assert_eq!(unerased(&pending, &erased).iter().map(|p| p.lesson.id.as_str()).collect::<Vec<_>>(), ["L1"]);
        let _ = std::fs::remove_dir_all(home);
    }

    /// A source of the session's work by its own text, `marks` where each delivery stood.
    fn source(label: &'static str, text: &str, marks: &[(usize, &str)]) -> Source {
        Source { label, text: text.chars().collect(), marks: marks.iter().map(|(at, id)| (*at, vec![id.to_string()])).collect() }
    }

    /// The session's work for the session-end judge: each source labelled, whole when all fit; else the
    /// budget, framing included, shared so a short source leaves the rest to the longer ones, each cut
    /// its newest characters (`newest`, and wherever a source has no delivery in it).
    #[test]
    fn the_session_work_shares_its_budget_and_is_read_whole_when_it_fits() {
        let parts = [source("short", "abc", &[]), source("long", "0123456789", &[]), source("none", "", &[])];
        let none = [None, None, None];
        let whole = "### short\nabc\n### long\n0123456789\n";
        assert_eq!(within(&parts, &none, 100, Cut::After), (whole.to_string(), false));
        assert_eq!(within(&parts, &none, whole.chars().count(), Cut::After), (whole.to_string(), false), "exactly fits: whole");
        // Framing: `### short\n` + `\n` (11) and `### long\n` + `\n` (10), two marks each: 25 of 33 leave 8.
        assert_eq!(within(&parts, &none, 33, Cut::Newest), ("### short\nabc\n### long\n…56789\n".to_string(), true), "short keeps its 3, long the other 5");
        assert_eq!(within(&parts, &none, 29, Cut::After), ("### short\n…bc\n### long\n…89\n".to_string(), true), "two each when neither fits its share");
        for budget in 0..60 {
            for cut in [Cut::Newest, Cut::After, Cut::Ends] {
                let (text, _) = within(&parts, &[None, Some(3), None], budget, cut);
                assert!(text.chars().count() <= budget, "{budget} {cut:?}: {text:?}");
            }
        }
    }

    /// A long session's work cut for a batch: `newest` its end; `after` from the batch's earliest
    /// delivery on, its start first; `ends` half from there, half the end; a source without the batch's
    /// delivery in it, and every cut when what follows the delivery fits, the newest.
    #[test]
    fn a_long_sessions_work_is_cut_at_the_batchs_earliest_delivery() {
        let text: Vec<char> = "0123456789abcdefghij".chars().collect();
        assert_eq!(Cut::Newest.window(&text, 6, Some(4)), "…efghij");
        assert_eq!(Cut::After.window(&text, 6, Some(4)), "…456789…", "from the delivery on, its start first");
        assert_eq!(Cut::After.window(&text, 6, Some(0)), "012345…");
        assert_eq!(Cut::Ends.window(&text, 6, Some(4)), "…456…hij", "half after the delivery, half the end");
        assert_eq!(Cut::After.window(&text, 6, Some(16)), "…efghij", "what follows fits: the newest");
        assert_eq!(Cut::Ends.window(&text, 6, Some(15)), "…efghij", "the halves meet: the newest");
        for cut in [Cut::Newest, Cut::After, Cut::Ends] {
            assert_eq!(cut.window(&text, 6, None), "…efghij", "{cut:?}: no delivery in it");
        }
        // Within a batch's budget: the edits part from the batch's delivery on, the messages their end.
        let parts = [source("edits", "0123456789abcdefghij", &[(4, "L")]), source("said", "ABCDEFGHIJKLMNOPQRST", &[])];
        let (work, cut) = within(&parts, &[parts[0].anchor(&["L"]), parts[1].anchor(&["L"])], 34, Cut::After);
        assert!(cut);
        assert_eq!(work, "### edits\n…4567…\n### said\n…PQRST\n");
    }

    /// Where each delivery stood in a source: its latest marker naming the lesson (the delivery it is
    /// judged on), the earliest of a batch's; the markers and bookkeeping are no work, a stripped
    /// question's declaration is gone from it, an answer to a question is.
    #[test]
    fn a_source_marks_where_each_delivery_stood_without_stripped_declarations() {
        let c = |id: &str| conscience::Challenge { id: id.into(), ..Default::default() };
        let (a, f) = (c("A"), c("F"));
        let p = |lesson, stripped| predict::Pending {
            lesson,
            before: String::new(),
            after: String::new(),
            declared: None,
            check: String::new(),
            channel: "stop",
            stripped,
        };
        let pend = [p(&a, false), p(&f, true)];
        let edits = "one\n#borg-work w\n#borg-asked A,F @0000000000c1\n#borg-answer A: applies. F: applies.\ntwo\n#borg-queued A @0000000000c2\nthree\n";
        let s = Source::of("edits", edits, |l| l.strip_prefix("#borg-answer ").or_else(|| (!l.starts_with("#borg-")).then_some(l)), &pend);
        let text: String = s.text.iter().collect();
        assert_eq!(text, "one\nA: applies. .\ntwo\nthree");
        assert_eq!((s.anchor(&["F"]), s.anchor(&["A"]), s.anchor(&["A", "F"]), s.anchor(&["Z"])), (Some(4), Some(22), Some(4), None));
        assert!(Source::of("blank", "#borg-asked A\n \n", Some, &pend).text.is_empty(), "only whitespace: empty");
    }

    /// A session-end pass's budget is the judge's measured length (judge_length.rs), or the step above
    /// on the chance the estimate gives while that step is open: drawn per pass from its seed, the
    /// chance and the draw logged (`draw`); the same seed draws the same.
    #[test]
    fn a_pass_explores_the_step_above_on_its_logged_chance() {
        let d = std::env::temp_dir().join(format!("borg-end-budget-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let draws: Vec<EndBudget> = (0..500).map(|i| end_budget(&d, "m:x", &format!("check-{i}"))).collect();
        let psi = crate::judge_length::EXPLORE_SHARE;
        for b in &draws {
            let explored = b.draw.expect("drawn, logged").1;
            assert_eq!(*b, EndBudget { chars: if explored { 108_000 } else { END_START_BUDGET }, draw: Some((psi, explored)) });
        }
        let share = draws.iter().filter(|b| b.draw.is_some_and(|d| d.1)).count() as f64 / draws.len() as f64;
        assert!((share - psi).abs() < 0.06, "explored {share} of passes at chance {psi}");
        assert_eq!(end_budget(&d, "m:x", "check-7"), draws[7], "the same seed, the same draw");
        // The step above decided as failing: explored at the floor's chance, logged.
        let line = |chars: usize, n: u64, a: u64| {
            format!("judge call=1 pending={n} resolved={a} chars={chars} verdicts=changed:{a},unclear:{} model=m:x at=end\n", n - a).repeat(10)
        };
        std::fs::write(d.join("s.cost"), line(30_000, 40, 20) + &line(100_000, 40, 5)).unwrap();
        let floor = crate::judge_length::FAILED_EXPLORE_SHARE;
        let draws: Vec<EndBudget> = (0..2000).map(|i| end_budget(&d, "m:x", &format!("check-{i}"))).collect();
        for b in &draws {
            let explored = b.draw.expect("drawn, logged").1;
            assert_eq!(*b, EndBudget { chars: if explored { 108_000 } else { END_START_BUDGET }, draw: Some((floor, explored)) });
        }
        let share = draws.iter().filter(|b| b.draw.is_some_and(|d| d.1)).count() as f64 / draws.len() as f64;
        assert!((share - floor).abs() < 0.02, "explored {share} of passes at chance {floor}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The session-end judge's batches: every open lesson in exactly one, in delivery order; each batch's
    /// lessons within half the budget (one alone may exceed it), and its whole prompt, with as much of a
    /// long session's work as is left, within the budget.
    #[test]
    fn every_lesson_lands_in_one_batch_whose_prompt_stays_within_the_budget() {
        let lessons: Vec<conscience::Challenge> = (0..278)
            .map(|i| conscience::Challenge {
                id: format!("L{i:03}"),
                question: format!("Question {i} {}", "q".repeat(i * 7 % 400)),
                consequence: format!("consequence {i}"),
                ..Default::default()
            })
            .collect();
        let pend: Vec<predict::Pending> = lessons
            .iter()
            .enumerate()
            .map(|(i, l)| predict::Pending {
                lesson: l,
                // Lessons delivered together share their evidence.
                before: format!("before {} {}", i / 3, "b".repeat(i * 13 % 1300)),
                after: format!("after {} {}", i / 3, "a".repeat(i * 31 % 4000)),
                declared: None,
                check: String::new(),
                channel: "queued",
                stripped: false,
            })
            .collect();
        let long: String = (0..4000).map(|i| format!("edit {i:04} of the long session\n")).collect();
        let marks: Vec<(usize, &str)> = lessons.iter().enumerate().map(|(i, l)| (i * 100, l.id.as_str())).collect();
        let sources = [source("prompts", &"p".repeat(30_000), &[]), source("edits", &long, &marks), source("said", "", &[])];
        for budget in [END_START_BUDGET, 20_000, 200_000] {
            let groups = batches(&pend, budget);
            assert!(groups.len() > 1, "{budget}: {groups:?}");
            assert_eq!(groups.iter().flat_map(Clone::clone).collect::<Vec<_>>(), (0..pend.len()).collect::<Vec<_>>(), "each once, in order");
            for g in &groups {
                let batch = &pend[g.clone()];
                assert!(batch.len() == 1 || predict::judge_section(batch).chars().count() <= budget / END_LESSONS_SHARE, "{budget}: {g:?}");
                let fixed = predict::judge_prompt("", batch).chars().count();
                let ids: Vec<&str> = batch.iter().map(|p| p.lesson.id.as_str()).collect();
                let anchors: Vec<Option<usize>> = sources.iter().map(|s| s.anchor(&ids)).collect();
                let (work, cut) = within(&sources, &anchors, budget.saturating_sub(fixed), Cut::After);
                assert!(cut, "a long session is cut");
                assert!(predict::judge_prompt(&work, batch).chars().count() <= budget, "{budget}: {g:?}");
                // `after`: the edits part starts at the batch's first delivery (or at the newest share).
                let first = g.start * 100;
                let body = work.split("### edits\n").nth(1).unwrap().trim_end_matches('\n');
                let body = body.strip_prefix('…').unwrap_or(body).trim_end_matches('…');
                let at = long.find(body).unwrap();
                assert!(at == first || (at <= first && at + body.len() + 1 >= long.len()), "{budget}: {g:?} at {at}");
            }
            // A lesson whose evidence alone exceeds half the budget goes alone.
            assert!(batches(&pend[..3], 100).iter().all(|g| g.len() == 1));
        }
    }

    /// The judge's cost line names the ids the answer returned and those that matched no pending lesson,
    /// after the fields `borg status` sums (prefilter.rs `tally`).
    #[test]
    fn the_judge_cost_line_names_the_returned_and_unmatched_ids() {
        fn p(lesson: &conscience::Challenge) -> predict::Pending<'_> {
            predict::Pending { lesson, before: String::new(), after: String::new(), declared: None, check: String::new(), channel: "stop", stripped: false }
        }
        let c = |id: &str| conscience::Challenge { id: id.into(), ..Default::default() };
        let (a, b) = (c("La"), c("Lb"));
        let pend = [p(&a), p(&b)];
        let returned = ["La".to_string(), "Lz".to_string()];
        let j = |id: &str, verdict, reason: &str| predict::Judged { id: id.into(), verdict, reason: reason.into() };
        let one = [j("La", predict::Verdict::NotArisen, "only docs"), j("Lz", predict::Verdict::Changed, "not pending")];
        assert_eq!(
            judge_line(3, &pend, &one, 900, &returned),
            "judge call=3 pending=2 resolved=1 chars=900 returned=La,Lz unmatched=Lz \
             verdicts=changed:0,ignored:0,not_arisen:1,consequence_remains:0,unclear:0 reason_chars=9"
        );
        let pair = [j("La", predict::Verdict::Unclear, ""), j("Lb", predict::Verdict::ConsequenceRemains, "still awaits")];
        assert_eq!(
            judge_line(4, &pend, &pair, 10, &[]),
            "judge call=4 pending=2 resolved=0 chars=10 returned= unmatched= \
             verdicts=changed:0,ignored:0,not_arisen:0,consequence_remains:1,unclear:1 reason_chars=12"
        );
    }

    /// A live question answered at the stop: the stop's own message is the answer, so a stripped
    /// question's declaration must leave "this turn" too; and when that stop blocks with a new question,
    /// its blocked message (that question's work before, and work since for the live one) as well. A
    /// question that keeps its declaration keeps it.
    #[test]
    fn a_stripped_declaration_leaves_every_evidence_of_the_call() {
        let session = format!("pending-strip-{}", std::process::id());
        let c = |id: &str| conscience::Challenge { id: id.into(), ..Default::default() };
        let all = [c("A"), c("F"), c("G")];
        let check = |lesson: &str, strip: bool| (0u64..).map(|i| format!("{i:012x}")).find(|k| stripped(k, lesson) == strip).unwrap();
        let (ca, cf, cg) = (check("A", false), check("F", true), check("G", false));
        let answer = "Fixed the arc. F: applies";
        let edits = format!(
            "Plan: the blocked message\n#borg-asked A @{ca}\n#borg-answer A: applies\nedit one\n#borg-work the work so far\n\
             #borg-asked F @{cf}\n#borg-live F ms=1\n#borg-answer {answer}\n{answer}\n#borg-asked G @{cg}\n"
        );
        let _ = std::fs::write(edits_file(&session), &edits);
        let state: String = edits.lines().filter(|l| DELIVERED.iter().any(|m| l.starts_with(m))).map(|l| format!("{l}\n")).collect();
        let j = pending(&session, &state, &all, answer, When::Stop, "00000000cafe");
        let p = |id: &str| j.pending.iter().find(|p| p.lesson.id == id).unwrap();
        assert!(p("F").stripped && p("F").declared.is_none(), "{:?}", p("F"));
        for x in &j.pending {
            assert!(!format!("{} {}", x.before, x.after).to_lowercase().contains("f: applies"), "{x:?}");
        }
        assert!(p("F").after.contains("this turn: Fixed the arc."), "the rest of the message stays: {}", p("F").after);
        assert!(!p("A").stripped && p("A").declared == Some(true) && p("A").after.contains("A: applies"), "{:?}", p("A"));
        // The work a call shows loses it too.
        assert_eq!(without_declarations(&format!("work\n{answer}"), &j.pending), "work\nFixed the arc. ");
        assert_eq!(without_declarations("A: applies", &j.pending), "A: applies");
        let _ = std::fs::remove_file(edits_file(&session));
    }

    /// Track R's merged ask: a live check drew A and B from one pool, a stop check drew A again from
    /// another, and the stop's block holds the waiting B beside its A. The block's `asked` records are
    /// one per routing check (`stop_ask`), each with its own draw's pool; ids of two draws together
    /// carry none (counted as no_pool by `borg debug ope`), never one draw's pool with both p.
    #[test]
    fn a_merged_ask_of_two_draws_carries_no_pool() {
        let session = format!("pool-merge-{}", std::process::id());
        let _ = std::fs::remove_file(state_file(&session));
        let c = |id: &str| conscience::Challenge { id: id.into(), ..Default::default() };
        let (a, b, cc, d, e, f) = (c("A"), c("B"), c("C"), c("D"), c("E"), c("F"));
        let live: Vec<(f64, &conscience::Challenge)> = vec![(1.0, &a), (0.9, &b), (0.8, &cc), (0.7, &d)];
        append_p_of(&session, &live, &[&a, &b], "c1");
        let stop: Vec<(f64, &conscience::Challenge)> = vec![(1.0, &a), (0.9, &e), (0.8, &f)];
        append_p_of(&session, &stop, &[&a], "c2");
        let state = std::fs::read_to_string(state_file(&session)).unwrap_or_default();
        let merged = vec!["A".to_string(), "B".to_string()];
        assert_eq!(propensity_in(&state, &merged).len(), 2, "each id has its latest p");
        assert_eq!(pool_in(&state, &merged), Default::default());
        assert_eq!(pool_in(&state, &["A".to_string()]).0, ["A", "E", "F"], "A alone: the stop check's pool");
        assert_eq!(pool_in(&state, &["B".to_string()]).0, ["A", "B", "C", "D"], "B alone: the live check's");
        assert_eq!(tagged_p(&state, "#borg-p ", "c1", &["B"]).len(), 1, "B's record carries its own check's p");
        let _ = std::fs::remove_file(state_file(&session));
    }

    /// An early delivery's relative scores (`rel_in`): each lesson's match as a share of the best
    /// on-topic match, which a lesson done already may hold; a standing lesson's on the same scale (0
    /// without a word in common); nothing to scale by without a plain lesson on the topic.
    #[test]
    fn an_early_lessons_relative_score_is_its_share_of_the_best_on_topic_match() {
        let c = |id: &str, q: &str| conscience::Challenge { id: id.into(), question: q.into(), scope: vec!["Orion".into()], ..Default::default() };
        let standing = conscience::Challenge { source: conscience::CONSTRAINT.into(), ..c("S", "harpsichord tuning") };
        let all = vec![c("A", "orion budget place reset arc drain"), c("B", "orion budget place"), c("C", "telescope glaciers"), standing];
        let work = "drain the orion budget place, never with a reset arc";
        let topics = vec!["Orion".to_string()];
        let ranked = conscience::rank(&all, work);
        let score = |id: &str| ranked.iter().find(|(_, x)| x.id == id).map_or(0.0, |(s, _)| *s);
        assert!(score("A") > score("B") && score("B") > 0.0, "{ranked:?}");
        // A, the best match, was delivered before (done): B's share is of A's score all the same.
        let rel = rel_in(&ranked, &topics, &[&all[1], &all[3]]);
        assert_eq!(rel, [outcome::round_p(score("B") / score("A")), 0.0]);
        assert!(rel[0] < 1.0);
        assert_eq!(rel_in(&ranked, &topics, &[&all[0]]), [1.0]);
        // Only a standing lesson on a topic no plain lesson matches: nothing to scale by.
        assert!(rel_in(&ranked, &["Beacon".to_string()], &[&all[3]]).is_empty());
    }

    /// A store for `decide`: its lessons file (empty) and outcomes beside it, and a saved selection summary
    /// whose fit is sure that handing over beats asking, with a gate open wide: a learned live check
    /// deviates on evidence, and its record moves the gate's ledger.
    fn decide_store(name: &str) -> std::path::PathBuf {
        decide_store_with(name, true)
    }

    /// `decide_store`, its fit `sure` that handing over beats asking, or (not `sure`) with no evidence
    /// either way, asking and handing over worth the same: a learned live check then keeps the fixed rule
    /// on evidence and runs the question-count test, which the open gate admits.
    fn decide_store_with(name: &str, sure: bool) -> std::path::PathBuf {
        use crate::select::{policy, summary};
        let d = std::env::temp_dir().join(format!("borg-decide-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let lessons = d.join("lessons.jsonl");
        std::fs::write(&lessons, "").unwrap();
        std::fs::write(outcome::path_beside(&lessons), "").unwrap();
        let at = |name: &str| policy::NAMES.iter().position(|n| *n == name).unwrap();
        let mut beta = vec![0.0; policy::P];
        beta[at("intercept")] = -0.5;
        if sure {
            beta[at("ask")] = -3.0;
            beta[at("not")] = -1.0;
        }
        let mut chol = vec![0.0; policy::P * policy::P];
        for k in 0..policy::P {
            chol[k * policy::P + k] = 0.05;
        }
        let model = policy::Model { beta, chol, sd: vec![1.0; policy::P], spread: [0.1; 3], ..policy::Model::default() };
        let rates = policy::Rates { free_stop: 1.0, free_live: 1.0, later: 0.0, wait: 0.0, ask_live: 1.0 };
        let fit = policy::Fit { key: "9-abcdef01".into(), model: Some(model), rates, ..policy::Fit::default() };
        let gate = summary::Gate { gain: vec![0.0; policy::DRAWS], allowance: 5.0, ..summary::Gate::default() };
        summary::save(&lessons, &summary::Summary { fit, gate, ..summary::Summary::default() }).unwrap();
        lessons
    }

    /// `record` for `decide` in a test: the hook's own graded record (`graded_outcome`), beside `lessons`;
    /// whether it landed, as `record_graded` answers.
    fn record_beside(lessons: &std::path::Path, applied: &[(&conscience::Challenge, u8)], check: &str, r: &crate::select::Routed, basis: &Basis) -> bool {
        let order: Vec<&conscience::Challenge> = applied.iter().map(|(c, _)| *c).collect();
        let call = Call {
            eligible: order.len(),
            order: &order,
            tail: &[],
            pt: 0.0,
            boundary: &[],
            budget: 0,
            model: "",
            prompt_hash: String::new(),
            dur_ms: 1,
            usd: 0.0,
            line: "",
            moves: Vec::new(),
            whys: Vec::new(),
        };
        let o = graded_outcome("decide-s", "r", check, applied, Some((r, basis)), basis.summary, &call);
        outcome::append(&outcome::path_beside(lessons), &o).is_ok()
    }

    /// The question-count test's k and s reach the graded record from the decision's log, the s = 0
    /// draw included; a check outside the test and a failed one log neither. Each apply's chance of
    /// being withheld (`pw`) reaches it too, zeros included where withholding had a candidate (one
    /// offered at ψ 0 too), empty where it had none.
    #[test]
    fn the_graded_record_carries_the_question_count_tests_draw() {
        use crate::select::{Log, Routed, policy, summary};
        let c = |id: &str| conscience::Challenge { id: id.into(), ..Default::default() };
        let ls = [c("A"), c("B")];
        let applied: Vec<(&conscience::Challenge, u8)> = ls.iter().zip([2, 1]).collect();
        let order: Vec<&conscience::Challenge> = ls.iter().collect();
        let call = Call {
            eligible: 2,
            order: &order,
            tail: &[],
            pt: 0.0,
            boundary: &[],
            budget: 16_000,
            model: "",
            prompt_hash: String::new(),
            dur_ms: 1,
            usd: 0.0,
            line: "",
            moves: Vec::new(),
            whys: Vec::new(),
        };
        let s = summary::Summary::default();
        let basis = Basis { summary: &s, had: &[], why: "" };
        let routed = |source: &'static str, xk: Option<u32>, xs: Option<u32>| Routed {
            ask: Vec::new(),
            free: vec![&ls[0], &ls[1]],
            placebo: Vec::new(),
            p: vec![0.0, 0.0],
            pf: vec![1.0, 1.0],
            pw: vec![0.0, 0.0],
            log: Log { policy: "learned", source, xk, xs, ..Log::default() },
        };
        let record = |r: Option<&Routed>| graded_outcome("s", "r", "0123456789ab", &applied, r.map(|r| (r, &basis)), &s, &call);
        let drawn = record(Some(&routed(policy::EXPERIMENT_CONTROL, Some(2), Some(0))));
        assert_eq!((drawn.source.as_str(), drawn.xk, drawn.xs), (policy::EXPERIMENT_CONTROL, Some(2), Some(0)));
        let outside = record(Some(&routed(policy::EVIDENCE, None, None)));
        assert_eq!((outside.source.as_str(), outside.xk, outside.xs), (policy::EVIDENCE, None, None));
        let failed = record(None);
        assert_eq!((failed.failed, failed.xk, failed.xs), (true, None, None));
        // The pool budget the check filled to, whatever it decided.
        assert_eq!((drawn.budget, failed.budget), (16_000, 16_000));
        // Each apply's chance of being withheld, rounded; none logged where every one's is 0.
        let withheld = Routed { placebo: vec![&ls[0]], free: vec![&ls[1]], pw: vec![0.123_456, 0.0], ..routed(policy::EVIDENCE, None, None) };
        assert_eq!((record(Some(&withheld)).pw, drawn.pw.is_empty(), failed.pw.is_empty()), (vec![0.1235, 0.0], true, true));
        // A candidate offered at ψ 0 (or dropped by the worst-case fallback): its check had one, so `pw` is logged.
        let mut offered = routed(policy::EVIDENCE, None, None);
        offered.log.psi_w = vec![Some(0.0), None];
        assert_eq!(record(Some(&offered)).pw, vec![0.0, 0.0]);
    }

    fn graded_records(lessons: &std::path::Path) -> Vec<outcome::Outcome> {
        outcome::read(&outcome::path_beside(lessons)).into_iter().filter(|o| o.kind == outcome::GRADED).collect()
    }

    /// A check decides on the summary it loads under the store's decision lock, never on the one it read
    /// at its start: B started before A decided, yet B's decision reads A's ledger entry and says so.
    #[test]
    fn a_check_decides_on_the_summary_under_the_lock_with_every_decision_before_it() {
        use crate::select::{Policy, policy, summary};
        let lessons = decide_store("fresh");
        // What both checks read at their start, before either decided.
        let stale = summary::refresh(&lessons);
        let c = |id: &str| conscience::Challenge { id: id.into(), ..Default::default() };
        let ls = [c("A"), c("B"), c("C"), c("D")];
        let applied: Vec<(&conscience::Challenge, u8)> = ls.iter().zip([3, 1, 2, 1]).collect();
        let mut gates = Vec::new();
        // One after the other, with the hook's own wait: a process spawned by another test while the
        // first held the lock keeps a copy of its descriptor, so the flock, until it execs.
        for check in ["0000000000a1", "0000000000b2"] {
            let at = Decide { session: "decide-fresh", check, channel: "live", lessons: &lessons, tokens: 0, recorded: true };
            let r = decide(Policy::Learned, &applied, &at, &stale, DECIDE_WAIT, |r, b| record_beside(&lessons, &applied, check, r, b));
            gates.push(r.log.gate);
        }
        let g = graded_records(&lessons);
        assert_eq!(g.len(), 2);
        assert!(g.iter().all(|o| o.policy == "learned" && o.reason.is_empty()), "{g:?}");
        assert_ne!(g[0].free, Vec::<String>::new(), "the first deviates: everything free at a live check, {:?}", g[0]);
        assert_eq!(g[0].seen, stale.key(), "nothing was decided before the first");
        // The second's summary is the start's with the first's record folded in, its ledger entry too.
        let log = std::fs::read_to_string(outcome::path_beside(&lessons)).unwrap();
        let first = log.lines().next().unwrap();
        let after = summary::fold(&format!("{first}\n"), stale.clone());
        assert_eq!(after.gate.checks, stale.gate.checks + 1, "the first's decision is in the gate's ledger");
        assert_eq!(g[1].seen, after.key(), "decided on the summary loaded under the lock, not the one read at its start");
        assert_eq!(gates[1], policy::remaining(&after.gate).max(0.0), "against the gate with the first's entry");
        let _ = std::fs::remove_dir_all(lessons.parent().unwrap());
    }

    /// Two checks deciding at once take turns: while one holds the store's decision lock (deciding and
    /// recording), the other, past its wait, takes the fixed rule, which reads no gate, and says why;
    /// never both against the same gate. So for a deviation on evidence and for the question-count test
    /// alike (its draw logged on the learned record only). A lock that cannot be taken at all is the
    /// fixed rule too.
    #[test]
    fn two_checks_deciding_at_once_never_both_take_the_gate() {
        use crate::select::{Policy, policy, summary};
        let c = |id: &str| conscience::Challenge { id: id.into(), ..Default::default() };
        let ls = [c("A"), c("B"), c("C"), c("D")];
        let applied: Vec<(&conscience::Challenge, u8)> = ls.iter().zip([3, 1, 2, 1]).collect();
        let mut stores = Vec::new();
        for (name, sure, sources) in [("race", true, &[policy::EVIDENCE][..]), ("race-test", false, &[policy::EXPERIMENT, policy::EXPERIMENT_CONTROL][..])] {
            let lessons = decide_store_with(name, sure);
            let stale = summary::refresh(&lessons);
            // Each records only once both have decided: the first to take the lock holds it until the
            // other decided without it.
            let both = std::sync::Barrier::new(2);
            std::thread::scope(|s| {
                for check in ["0000000000c1", "0000000000c2"] {
                    let (applied, lessons, stale, both) = (&applied, &lessons, &stale, &both);
                    s.spawn(move || {
                        let at = Decide { session: "decide-race", check, channel: "live", lessons, tokens: 0, recorded: true };
                        decide(Policy::Learned, applied, &at, stale, std::time::Duration::ZERO, |r, b| {
                            both.wait();
                            record_beside(lessons, applied, check, r, b)
                        });
                    });
                }
            });
            let mut got: Vec<(String, String, String, bool)> =
                graded_records(&lessons).into_iter().map(|o| (o.policy, o.source, o.reason, o.xk.is_some())).collect();
            got.sort();
            assert_eq!(got.len(), 2, "{name}: {got:?}");
            assert_eq!(got[0], ("fixed".to_string(), "fixed".to_string(), outcome::DECIDED_BUSY.to_string(), false), "{name}: the other took the fixed rule");
            let (policy, source, reason, drawn) = &got[1];
            assert!(policy == "learned" && sources.contains(&source.as_str()) && reason.is_empty(), "{name}: one decided under the lock: {got:?}");
            assert_eq!(*drawn, !sure, "{name}: the test's draw on its record alone");
            assert!(policy::remaining(&summary::refresh(&lessons).gate) >= -1e-9, "{name}: the gate never overspent");
            stores.push(lessons);
        }
        // No lock to be had (the store's directory is gone): the fixed rule, and why.
        let stale = summary::refresh(&stores[0]);
        let gone = std::path::Path::new("/nonexistent/borg-decide/lessons.jsonl");
        let at = Decide { session: "decide-race", check: "0000000000c3", channel: "live", lessons: gone, tokens: 0, recorded: true };
        let mut why = "";
        let r = decide(Policy::Learned, &applied, &at, &stale, DECIDE_WAIT, |_, b| {
            why = b.why;
            true
        });
        assert_eq!((r.log.policy, why), ("fixed", outcome::DECIDED_NO_LOCK));
        for lessons in stores {
            let _ = std::fs::remove_dir_all(lessons.parent().unwrap());
        }
    }

    /// The fixed rule and the evaluation switches read no gate: while another check holds the store's
    /// decision lock, each decides by itself at once, on the summary its check read at its start, and its
    /// record gives no reason; only a learned check waits for the lock or falls back.
    #[test]
    fn a_policy_that_reads_no_gate_decides_by_itself_whoever_holds_the_lock() {
        use crate::select::{Ctx, Policy, graded_under, summary};
        let lessons = decide_store("nolock");
        let stale = summary::refresh(&lessons);
        let c = |id: &str| conscience::Challenge { id: id.into(), ..Default::default() };
        let ls = [c("A"), c("B"), c("C"), c("D")];
        let applied: Vec<(&conscience::Challenge, u8)> = ls.iter().zip([3, 1, 3, 2]).collect();
        let ids = |cs: &[&conscience::Challenge]| cs.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
        let held = lock_within(&decide_lock(&lessons), std::time::Duration::ZERO).unwrap();
        let check = "0000000000e1";
        let at = Decide { session: "decide-nolock", check, channel: "stop", lessons: &lessons, tokens: 0, recorded: true };
        let ctx = Ctx {
            session: at.session,
            check,
            channel: at.channel,
            lessons: &lessons,
            summary: &stale,
            tokens: 0,
            had: &[],
            alpha: crate::select::alpha(&lessons),
            withhold: true,
        };
        let fixed = ids(&graded_under(Policy::Fixed, &applied, &ctx).ask);
        for policy in [Policy::Fixed, Policy::Cap(1), Policy::Attention] {
            let own = graded_under(policy, &applied, &ctx);
            let mut got = None;
            let r = decide(policy, &applied, &at, &stale, std::time::Duration::ZERO, |r, b| {
                got = Some((r.log.policy, b.why, b.summary.key()));
                true
            });
            assert_eq!(got, Some((policy.name(), "", stale.key())), "{policy:?}");
            assert_eq!((ids(&r.ask), ids(&r.free)), (ids(&own.ask), ids(&own.free)), "{policy:?}: its own rule");
        }
        // Not vacuous: the cap's block differs from the fixed rule's, which a fallback would have asked.
        assert_ne!(ids(&graded_under(Policy::Cap(1), &applied, &ctx).ask), fixed);
        let mut why = "";
        let r = decide(Policy::Learned, &applied, &at, &stale, std::time::Duration::ZERO, |_, b| {
            why = b.why;
            true
        });
        assert_eq!((r.log.policy, why), ("fixed", outcome::DECIDED_BUSY), "the learned policy alone waits for the lock");
        drop(held);
        let _ = std::fs::remove_dir_all(lessons.parent().unwrap());
    }

    /// A learned decision is carried out only once its record landed in the log its gate is folded from,
    /// the gate's only debit. One whose record would not land there (learning off, the lessons of
    /// another store: `Decide::recorded`) or did not (a failed append) takes the fixed rule and says why,
    /// so checks one after another never each risk the whole allowance of a gate none of them debited.
    #[test]
    fn a_learned_decision_whose_record_cannot_land_takes_the_fixed_rule() {
        use crate::select::{Ctx, Policy, graded_under, policy, summary};
        let lessons = decide_store("unrecorded");
        let c = |id: &str| conscience::Challenge { id: id.into(), ..Default::default() };
        let ls = [c("A"), c("B"), c("C"), c("D")];
        let applied: Vec<(&conscience::Challenge, u8)> = ls.iter().zip([3, 1, 2, 1]).collect();
        let ids = |cs: &[&conscience::Challenge]| cs.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
        let at = |check: &'static str, recorded: bool| Decide { session: "decide-unrecorded", check, channel: "live", lessons: &lessons, tokens: 0, recorded };
        let fixed = |check: &str, s: &summary::Summary| {
            let ctx = Ctx {
                session: "decide-unrecorded",
                check,
                channel: "live",
                lessons: &lessons,
                summary: s,
                tokens: 0,
                had: &[],
                alpha: crate::select::alpha(&lessons),
                withhold: true,
            };
            let r = graded_under(Policy::Fixed, &applied, &ctx);
            (ids(&r.ask), ids(&r.free), ids(&r.placebo))
        };
        // Its record lands: the learned policy deviates (not vacuous).
        let stale = summary::refresh(&lessons);
        let r = decide(Policy::Learned, &applied, &at("0000000000f1", true), &stale, std::time::Duration::ZERO, |r, b| {
            record_beside(&lessons, &applied, "0000000000f1", r, b)
        });
        assert_eq!(r.log.source, policy::EVIDENCE, "{:?}", r.log);
        let (ask, free, _) = fixed("0000000000f1", &stale);
        assert_ne!((ids(&r.ask), ids(&r.free)), (ask, free), "it deviated");
        let gate = summary::refresh(&lessons).gate;
        // Two checks whose records would not land, one after the other: both the fixed rule, never tried.
        for check in ["0000000000f2", "0000000000f3"] {
            let stale = summary::refresh(&lessons);
            let mut tried = Vec::new();
            let r = decide(Policy::Learned, &applied, &at(check, false), &stale, std::time::Duration::ZERO, |r, b| {
                tried.push((r.log.policy, b.why));
                false
            });
            assert_eq!(tried, [("fixed", outcome::DECIDED_NO_RECORD)], "{check}");
            assert_eq!((ids(&r.ask), ids(&r.free), ids(&r.placebo)), fixed(check, &stale), "{check}");
        }
        // A check whose record failed to append: decided again by the fixed rule under the lock, and that
        // carried out; the store's log and its gate are as they were.
        let stale = summary::refresh(&lessons);
        let mut tried = Vec::new();
        // After the first check's lock, so with the hook's wait (as in the test above).
        let r = decide(Policy::Learned, &applied, &at("0000000000f4", true), &stale, DECIDE_WAIT, |r, b| {
            tried.push((r.log.policy, b.why));
            false
        });
        assert_eq!(tried, [("learned", ""), ("fixed", outcome::DECIDED_NO_RECORD)]);
        assert_eq!((ids(&r.ask), ids(&r.free), ids(&r.placebo)), fixed("0000000000f4", &stale));
        assert_eq!(graded_records(&lessons).len(), 1, "only the first check's record");
        assert_eq!(summary::refresh(&lessons).gate, gate, "no unrecorded decision moved the gate");
        let _ = std::fs::remove_dir_all(lessons.parent().unwrap());
    }

    /// A lesson another check queued to be asked or handed over, not delivered yet, is had at a decision
    /// as a delivered one is (`waiting_in`): it never takes a free slot (the next lesson does) nor a
    /// placebo's, and the record names it (`nofree`), so delivery never drops a second copy as queued
    /// twice. A lesson waiting as a placebo was routed nowhere: it may still go free.
    #[test]
    fn a_lesson_waiting_in_the_queue_never_takes_a_free_or_placebo_slot() {
        use crate::select::{Policy, summary};
        let lessons = decide_store("queued");
        let stale = summary::refresh(&lessons);
        let session = format!("decide-queued-{}", std::process::id());
        let _ = std::fs::remove_file(state_file(&session));
        std::fs::write(queued_file(&session), "X @0000000000d0\nlive Y @0000000000d0\nplacebo Z @0000000000d0\n").unwrap();
        let c = |id: &str| conscience::Challenge { id: id.into(), ..Default::default() };
        let named: Vec<String> = (1..=10).map(|i| format!("L{i:02}")).collect();
        let ls: Vec<conscience::Challenge> = ["X", "Y", "Z"].iter().map(|i| c(i)).chain(named.iter().map(|i| c(i))).collect();
        let ids = |cs: &[&conscience::Challenge]| cs.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
        // No 3, so the fixed rule hands over up to `CAP`: X and Y first in line (the slots they would take
        // go to the next), or last, past ten 2s, where a placebo is drawn among what is left.
        let first: Vec<(&conscience::Challenge, u8)> = ls.iter().map(|c| (c, if ["X", "Y"].contains(&c.id.as_str()) { 2 } else { 1 })).collect();
        let last: Vec<(&conscience::Challenge, u8)> = ls.iter().map(|c| (c, if c.id.starts_with('L') { 2 } else { 1 })).collect();
        let waits = |l: &[String]| l.iter().any(|i| i == "X" || i == "Y");
        for (check, applied) in [("0000000000d1", &first), ("0000000000d2", &last)] {
            let at = Decide { session: &session, check, channel: "stop", lessons: &lessons, tokens: 0, recorded: true };
            let r = decide(Policy::Fixed, applied, &at, &stale, std::time::Duration::ZERO, |r, b| record_beside(&lessons, applied, check, r, b));
            let (free, placebo) = (ids(&r.free), ids(&r.placebo));
            assert_eq!(free.len(), conscience::CAP, "{check}: every free slot taken: {free:?}");
            assert!(!waits(&free) && !waits(&placebo), "{check}: free {free:?}, placebo {placebo:?}");
        }
        assert_eq!(graded_records(&lessons)[1].placebo, ["Z"], "waiting as a placebo, Z is still drawn");
        assert!(graded_records(&lessons)[0].free.contains(&"Z".to_string()), "and still goes free");
        let g = graded_records(&lessons);
        assert_eq!(g.iter().map(|o| o.nofree.clone()).collect::<Vec<_>>(), [["X", "Y"], ["X", "Y"]], "{g:?}");
        let _ = std::fs::remove_file(queued_file(&session));
        let _ = std::fs::remove_dir_all(lessons.parent().unwrap());
    }

    #[test]
    fn only_an_adapter_reads_which_messages_an_answer_showed() {
        let out = json!({"hookSpecificOutput": {"additionalContext": "[borg] Message from s1: hi"}, "shown_ids": ["m0123456789ab"]});
        let printed = |name: &str| harness::by_name(name).unwrap().answer("post_tool", out.clone()).stdout.map(|s| serde_json::from_str::<Value>(&s).unwrap());
        for name in ["claude", "codex"] {
            assert_eq!(printed(name), Some(json!({"hookSpecificOutput": out["hookSpecificOutput"]})), "{name}");
        }
        for name in ["omp", "opencode"] {
            assert_eq!(printed(name), Some(out.clone()), "{name}");
        }
    }
}

#[cfg(test)]
mod acted_since_tests {
    use super::*;

    /// `early_acted` as 0.7.7 computed it, the oracle: every delivery reads the session before and after
    /// it whole.
    fn acted_scan(state: &str, edits: &str, all: &[conscience::Challenge], final_msg: &str) -> std::collections::HashSet<String> {
        let lines: Vec<&str> = edits.lines().filter(|l| !l.starts_with(WORK)).collect();
        let mut out = std::collections::HashSet::new();
        for (p, l) in lines.iter().enumerate() {
            let Some(list) = l.strip_prefix("#borg-early ").or_else(|| l.strip_prefix("#borg-queued ")) else { continue };
            let ids: std::collections::HashSet<&str> = ids_in(list).collect();
            let asked: Vec<&conscience::Challenge> = all.iter().filter(|c| ids.contains(c.id.as_str())).collect();
            let after: Vec<&str> = lines[p + 1..].iter().copied().filter(|l| !l.starts_with("#borg-")).collect();
            let upto = state.find(&format!("{l}\n")).map_or(state, |i| &state[..i]);
            let before = format!("{upto}\n{}", lines[..p].join("\n"));
            out.extend(crate::memory::resolve(&asked, all, &before, &after.join("\n"), final_msg, crate::memory::NOVEL_WORDS).0);
        }
        out
    }

    fn pick<'a>(r: &mut crate::memory::Rng, xs: &[&'a str]) -> &'a str {
        xs[(r.next_u64() % xs.len() as u64) as usize]
    }

    /// The index equals the scan on random sessions: camelCase and non-ASCII words, delivery lines found
    /// in the state file, missing, repeated and mid-line, `#borg-work` and other bookkeeping lines, ids
    /// unknown to the store, declarations in the final message, and every cut of the .edits file a
    /// detached check reads (`edits_upto`).
    #[test]
    fn the_index_equals_the_scan_on_random_sessions() {
        let vocab = [
            "budget",
            "place",
            "drain",
            "resetArc",
            "token",
            "transition",
            "inhibitor",
            "arc",
            "netBudget",
            "ÜberPlace",
            "straße",
            "ΣIGMA",
            "fork_join",
            "subnet",
            "deadlock",
            "x",
            "go",
            "HTTPServer",
            "parseJSONLine",
            "retry",
            "bound",
            "guard",
            "Place",
            "PLACE",
            "café",
            "L1",
            "early",
        ];
        let mut acted = 0;
        for seed in 0..3000u64 {
            let mut r = crate::memory::Rng::new(seed);
            let nl = 3 + (r.next_u64() % 8) as usize;
            let all: Vec<conscience::Challenge> = (0..nl)
                .map(|k| conscience::Challenge {
                    id: format!("L{k}"),
                    question: (0..(4 + r.next_u64() % 10)).map(|_| pick(&mut r, &vocab)).collect::<Vec<_>>().join(" "),
                    ..Default::default()
                })
                .collect();
            let text = |r: &mut crate::memory::Rng| {
                let sep = if r.next_u64().is_multiple_of(2) { " " } else { "-" };
                (0..(r.next_u64() % 9)).map(|_| pick(r, &vocab)).collect::<Vec<_>>().join(sep)
            };
            let (mut edits, mut state) = (String::new(), String::new());
            for _ in 0..(r.next_u64() % 30) {
                let line = match r.next_u64() % 9 {
                    0 | 1 => {
                        let ids: Vec<String> = (0..1 + r.next_u64() % 3).map(|_| format!("L{}", r.next_u64() % (nl as u64 + 1))).collect();
                        let marker = if r.next_u64().is_multiple_of(2) { "#borg-early " } else { "#borg-queued " };
                        let check = if r.next_u64().is_multiple_of(2) { format!(" @c{}", r.next_u64() % 3) } else { String::new() };
                        format!("{marker}{}{check}", ids.join(","))
                    }
                    2 => format!("{WORK}{}", text(&mut r)),
                    3 => format!("#borg-answer {}", text(&mut r)),
                    _ => text(&mut r),
                };
                match r.next_u64() % 6 {
                    0 => {}
                    1 => state.push_str(&format!("{} {line}\n", text(&mut r))),
                    2 => state.push_str(&format!("{line}\n{}\n{line}\n", text(&mut r))),
                    _ => state.push_str(&format!("{line}\n")),
                }
                state.push_str(&text(&mut r));
                state.push('\n');
                edits.push_str(&line);
                edits.push('\n');
            }
            let mut fin = text(&mut r);
            if r.next_u64().is_multiple_of(3) {
                let verdict = if r.next_u64().is_multiple_of(2) { "applies" } else { "skip" };
                fin.push_str(&format!("\nL{}: {verdict}", r.next_u64() % nl as u64));
            }
            let want = acted_scan(&state, &edits, &all, &fin);
            assert_eq!(acted_since(&state, &edits, &all, &fin), want, "seed {seed}\nstate:\n{state}\nedits:\n{edits}\nfinal: {fin}");
            let cut = (r.next_u64() as usize) % (edits.len() + 1);
            if edits.is_char_boundary(cut) {
                assert_eq!(acted_since(&state, &edits[..cut], &all, ""), acted_scan(&state, &edits[..cut], &all, ""), "seed {seed} cut {cut}");
            }
            acted += usize::from(!want.is_empty());
        }
        assert!(acted > 300, "only {acted} sessions with a lesson acted on");
    }

    /// On a real session (an ignored test, it reads files outside the repo): BORG_ACTED_STATE, a state
    /// dir; BORG_ACTED_SESSION, a session id in it; BORG_ACTED_LESSONS, its store's lessons file. Equal for
    /// several final messages and at 40 cuts of the .edits file.
    #[test]
    #[ignore]
    fn the_index_equals_the_scan_on_a_real_session() {
        let (Some(dir), Some(s), Some(lessons)) =
            (std::env::var_os("BORG_ACTED_STATE"), std::env::var("BORG_ACTED_SESSION").ok(), std::env::var_os("BORG_ACTED_LESSONS"))
        else {
            panic!("set BORG_ACTED_STATE, BORG_ACTED_SESSION and BORG_ACTED_LESSONS");
        };
        let state = std::fs::read_to_string(state_file_in(Path::new(&dir), &s)).unwrap();
        let edits = std::fs::read_to_string(state_file_in(Path::new(&dir), &s).with_extension("edits")).unwrap();
        let all = conscience::load_store_for(Path::new(&lessons), None, None);
        for fin in ["", "I replaced the drain of the budget place with a reset arc.", "Done: the hook folds the outcome history incrementally."] {
            let t = std::time::Instant::now();
            let want = acted_scan(&state, &edits, &all, fin);
            let scan = t.elapsed();
            let t = std::time::Instant::now();
            assert_eq!(acted_since(&state, &edits, &all, fin), want);
            eprintln!("scan {scan:?}, index {:?}: {} acted", t.elapsed(), want.len());
        }
        for cut in (0..edits.len()).step_by(edits.len() / 40 + 1).filter(|c| edits.is_char_boundary(*c)) {
            assert_eq!(acted_since(&state, &edits[..cut], &all, ""), acted_scan(&state, &edits[..cut], &all, ""), "cut {cut}");
        }
    }
}
