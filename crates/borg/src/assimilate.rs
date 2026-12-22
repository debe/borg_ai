//! `borg assimilate`: bootstrap the collectives from the engineer's existing history, so Borg is
//! useful on day one instead of after weeks of live capture.
//!
//! Sources are Claude Code transcripts (`$CLAUDE_CONFIG_DIR|~/.claude` `/projects/<slug>/<session>.jsonl`),
//! omp sessions (`$PI_CODING_AGENT_DIR|~/.omp/agent` `/sessions/<slug>/<ts>_<session>.jsonl`), Codex rollouts
//! (`$CODEX_HOME|~/.codex` `/sessions/YYYY/MM/DD/rollout-*.jsonl`), opencode 1.x and 2.x sessions
//! (exported through the `opencode` CLI, see `opencode_session` and `cli_sessions`) and Antigravity
//! transcripts (`~/.gemini/antigravity-cli|antigravity|antigravity-ide`
//! `/brain/<id>/.system_generated/logs/transcript_full.jsonl`, harness/antigravity.rs); main sessions only
//! (sub-agents never talk to the engineer, and borg's own model calls are not the engineer either). Each
//! is replayed the way the live hooks would have seen it:
//! - a human prompt after a task becomes a candidate `borg learn` judges (`learn::Gate::Model`, the
//!   default), or under `BORG_CORRECTION_GATE=regex` an episode when `learn::is_correction` flags it; a
//!   prompt the regex does not flag becomes the task;
//! - an `is_error` tool result that *starts* as the harness's rejection notice and carries the engineer's
//!   words (`learn::rejection`) becomes an episode; the same words inside ordinary tool output are echoed
//!   history (a script printing an old transcript), not a correction;
//! - a wordless denial (`learn::denied`) waits for the next prompt, which is the engineer's reason; a
//!   later successful tool call ends the wait, as in the hook. In Antigravity (`ag_result`) every
//!   `ERROR` ends its batch (the calls of one `PLANNER_RESPONSE`): a pre-tool hook's refusal with a
//!   reason is an episode and the batch's refusal; a recorded denial at the permission check, whose
//!   first line is one of two wordings (the engineer's No at the permission prompt for a command,
//!   "…: user denied permission to run command:", agy 1.5.32 interactive TUI; the auto-deny of a read
//!   outside the workspace, "…: user denied permission for <tool>(<target>)", agy 1.5.32 headless, no
//!   engineer asked), is a refusal without words unless the batch already had its refusal; any other
//!   `ERROR` (a plain failure, a permission error in another wording, a recorded denial in a batch
//!   that already had its refusal) is a failed result, never a refusal. A bare `CANCELED` is a refusal
//!   without words (agy 1.5.31 headless, its auto-deny of a command) only as its batch's first end
//!   (nothing ended the batch before it), which ends the batch and is its refusal; a `CANCELED` in an
//!   ended batch is Antigravity's own, nothing. `DONE` and `RUNNING` are results;
//! - an answer to the agent's own question (Claude Code's `AskUserQuestion`, omp's `ask`, opencode's
//!   `question`, Codex's `request_user_input`, and in Antigravity the next prompt after a text ending
//!   in `?` that calls nothing) becomes an episode with `via` `answer`: the questions and their options
//!   are the proposal, the picked options, typed words and notes the correction. No hook ever saw
//!   these. Codex rollouts give answers only: Codex records no rejection, and its hooks see every
//!   prompt live.
//!
//! Every episode names its harness and the harness's version, and an episode about a tool call is
//! named by the harness's id for that call (learn.rs `transcript_id`).
//!
//! Every episode is routed by its own cwd (`collective::route`): an off repo is only counted, never
//! stored; each collective gets its own episodes. The task, the drone's text and a denied tool call
//! last across prompts, and a session can move between repos, so each remembers the cwd it was seen
//! in and is dropped from an episode routed to another collective: the live hook keeps that state per
//! collective and writes nothing in an off repo, so text from an off repo never reaches a store. Anything mentioning a word of `BORG_ASSIMILATE_SKIP`
//! (comma-separated, case-insensitive, default none; for knowledge the team abandoned) is dropped. The default is a dry run that writes nothing; `--apply` appends the new episodes and runs
//! `borg learn` on each collective. Re-running adds nothing: an episode the store already holds (learn.rs
//! `Known`: the same id, the same words in the same session, or a prompt within `learn::SAME_MS`, since
//! the live hook stamps capture time and the transcript message time) is a duplicate. What a store holds
//! is read again under its lock when appending (learn.rs `record_new_in`), so a turn-end sweep that
//! appended an episode while another collective was learning leaves nothing to append twice.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::collective::{self, Config, Route};
use crate::harness::{self, Harness as _, antigravity, codex, opencode};
use crate::learn::{self, Episode, Lesson};
use crate::runner;

/// Its flags and `--from-dir`'s (completions.rs).
pub const FLAGS: &[&str] = &[
    "--apply",
    "--since",
    "--limit",
    "--claude",
    "--omp",
    "--opencode",
    "--codex",
    "--antigravity",
    "--session",
    "--from-dir",
    "--plan",
    "--for",
    "--collective",
    "--knowledge",
    "--retros",
    "--families",
    "--decisions",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Claude,
    Omp,
    Opencode,
    Codex,
    Antigravity,
}

/// Where opencode sessions come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpencodeFrom {
    /// The installed `opencode` CLI (the default when it is on PATH).
    Cli,
    /// A directory of session exports of either version (`--opencode DIR`: tests, offline copies).
    Dir(PathBuf),
}

/// An episode found in a transcript, with the cwd it happened in (for routing) and the cwds its
/// task, drone text and rejected tool call were seen in (they may come from an earlier repo).
#[derive(Debug, Clone)]
pub struct Found {
    pub cwd: String,
    pub task_cwd: String,
    pub agent_cwd: String,
    pub tool_cwd: String,
    pub episode: Episode,
}

impl AsMut<Episode> for Found {
    fn as_mut(&mut self) -> &mut Episode {
        &mut self.episode
    }
}

pub struct Options {
    pub claude: Option<PathBuf>,
    pub omp: Option<PathBuf>,
    /// None: opencode is not installed.
    pub opencode: Option<OpencodeFrom>,
    /// Codex's sessions directory (`$CODEX_HOME/sessions`).
    pub codex: Option<PathBuf>,
    /// Antigravity's brain directories (harness/antigravity.rs `brains`); empty: none read.
    pub antigravity: Vec<PathBuf>,
    /// Only this session's episodes (`--session`: checking one session).
    pub session: Option<String>,
    /// Only episodes at or after this epoch ms.
    pub since: Option<i64>,
    /// At most this many new episodes (the newest not yet stored, across collectives), so repeated
    /// runs work through the history in batches.
    pub limit: Option<usize>,
    pub apply: bool,
    /// Episodes mentioning any of these (lowercase) are dropped (`skip_words`).
    pub skip: Vec<String>,
}

/// What assimilation found (dry run) or did (`--apply`) for one collective.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Tally {
    pub home: PathBuf,
    pub may_sync: bool,
    pub sessions: usize,
    /// Episodes not yet in the store.
    pub episodes: usize,
    /// Episodes already in the store (from an earlier run or the live hook).
    pub known: usize,
    /// Model calls `borg learn` needs: the new episodes plus those already waiting in the store.
    pub calls: usize,
    pub new_lessons: usize,
    pub merged: usize,
    /// Episodes `borg learn` could not get a verdict on (model unavailable); a re-run retries them.
    pub pending: usize,
    /// Candidate prompts not yet in the store (`BORG_CORRECTION_GATE=model`, learn/candidates.rs).
    pub candidates: usize,
    /// Judge calls `borg learn` needs for the store's pending candidates plus the new ones.
    pub judge_calls: usize,
}

/// What one harness's transcripts gave, across collectives (off repos aside).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Kinds {
    /// New episodes: rejected tool calls (with words, or a denial and its reason), answers to the
    /// agent's questions, and prompts (pushback and vetoes).
    pub rejections: usize,
    pub answers: usize,
    pub prompts: usize,
    /// New candidate prompts a model judges (`BORG_CORRECTION_GATE=model`).
    pub candidates: usize,
    /// Episodes the stores already hold (the live hook's, an earlier run's).
    pub known: usize,
    /// The harness version of the newest episode, where its transcript names one.
    pub version: String,
}

#[derive(Debug, Default)]
pub struct Report {
    pub scanned: usize,
    /// Main sessions read per source; `opencode` is None when it is not installed.
    pub claude: usize,
    pub omp: usize,
    pub opencode: Option<usize>,
    pub codex: usize,
    pub antigravity: usize,
    pub collectives: BTreeMap<String, Tally>,
    pub off_sessions: usize,
    pub off_episodes: usize,
    /// Per harness (`Harness::name`).
    pub harnesses: BTreeMap<String, Kinds>,
    /// What one learn call cost on this machine, on average (`learn_cost`), and over how many calls;
    /// None: no learn call with a cost recorded yet.
    pub usd_per_call: Option<(f64, usize)>,
}

const NOTICE: &str = "want to proceed with this tool use";
/// The characters of a failed tool call's first line searched for `NOTICE`. Method, not a display:
/// the harness writes its notice at the very start of that line, so past this many characters the same
/// words are the tool's own output (a long first line of a command's output), not a rejection.
const NOTICE_CHARS: usize = 200;

/// The engineer's words in a failed tool call's `text` when it is the harness's worded rejection; None
/// otherwise. Only the harness's own notice, on the first line, makes a rejection: the same words
/// further down are tool output (e.g. "Exit code 1" and then an old transcript). The replay and the
/// doctor's count share it, so the two cannot drift.
fn worded_rejection(text: &str) -> Option<String> {
    let first: String = take(text.trim_start().lines().next().unwrap_or_default(), NOTICE_CHARS);
    learn::rejection(text).filter(|_| first.contains(NOTICE))
}

fn human(t: &str) -> bool {
    t.len() > 3 && !t.starts_with('<') && !t.contains("[Request interrupted")
}

/// A trimmed prompt the engineer typed: not a harness insert nor an AGENTS.md paste. The prompt hook
/// and the transcript replay share it.
pub(crate) fn human_prompt(t: &str) -> bool {
    human(t) && !t.starts_with(AGENTS_MD)
}

fn take(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

fn tail(s: &str, n: usize) -> String {
    let c: Vec<char> = s.chars().collect();
    c[c.len().saturating_sub(n)..].iter().collect()
}

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .filter(|b| b.get("type").is_none_or(|t| t == "text"))
            .filter_map(|b| b.get("text").and_then(Value::as_str).or(b.as_str()))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// A refused tool call waiting for its reason: the call (`tool_text`), the cwd it was refused in, and
/// the harness's own id for it.
type Refused = (String, String, String);

/// What a reader knows at the end of the lines it read, so a later read of the lines after them goes on
/// as one read of the whole transcript would (the turn-end sweep, sweep.rs, keeps it between turns): the
/// cwd, the harness version, the task and the drone's last text (each with the cwd it was seen in), a
/// denial waiting for its reason and the tool calls still waiting for their result.
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Carry {
    #[serde(default)]
    pub cwd: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub task: (String, String),
    #[serde(default)]
    pub said: (String, String),
    #[serde(default)]
    pub denied: Option<Refused>,
    /// Each open call by the harness's id, oldest first: Claude Code `{name, input}`, omp the call's
    /// text, Codex a question call's arguments, Antigravity the call's text and the question the drone's
    /// last text asked (id [`AG_ASKED`]).
    #[serde(default)]
    pub calls: Vec<(String, Value)>,
    /// Antigravity: the last batch (the step index of the `PLANNER_RESPONSE` that made its calls) that
    /// ended, by an `ERROR` or by a `CANCELED` that was its first end; a `CANCELED` after that is
    /// Antigravity's own. Empty for none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ended_batch: String,
    /// Antigravity: the last batch that had its refusal (a pre-tool hook's refusal with a reason, a
    /// recorded denial, a `CANCELED` that was its first end); a recorded denial after that in it is no
    /// second refusal. Empty for none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub refused_batch: String,
}

/// Guard: the open tool calls a [`Carry`] keeps, newest. A call is dropped once its result is read, so
/// this many are open only after interrupted turns left calls without a result; it bounds the state a
/// sweep writes per turn, never what is captured (a result whose call fell out keeps its id).
const OPEN_CALLS: usize = 64;

/// Replays one session's events with the live hooks' capture rules.
#[derive(Default)]
struct Replay {
    session: String,
    cwd: String,
    /// The harness whose transcript this is (`Harness::name`) and its version where the transcript names
    /// one; both go on every episode.
    harness: &'static str,
    version: String,
    /// Prompts only set the task, and nothing but answers becomes an episode (Codex: its hooks capture
    /// every prompt live, and its rollouts record no rejection at all).
    answers_only: bool,
    /// How a prompt becomes a correction (`BORG_CORRECTION_GATE`).
    gate: learn::Gate,
    veto: bool,
    /// Each piece of state with the cwd it was seen in.
    task: (String, String),
    said: (String, String),
    /// The tool call a wordless denial refused, waiting for the engineer's next prompt.
    denied: Option<Refused>,
    out: Vec<Found>,
    /// Every cwd the session worked in: where opencode 2's sessions are listed (`cli_sessions`).
    cwds: BTreeSet<String>,
    /// The tool calls without their result yet ([`Carry::calls`]).
    calls: Vec<(String, Value)>,
    /// [`Carry::ended_batch`].
    ended_batch: String,
    /// [`Carry::refused_batch`].
    refused_batch: String,
}

impl Replay {
    /// A replay of `harness`'s session `session` that goes on from `c`.
    fn resume(session: &str, harness: &'static str, c: Carry) -> Replay {
        let mut r = Replay {
            session: session.to_string(),
            harness,
            version: c.version,
            task: c.task,
            said: c.said,
            denied: c.denied,
            calls: c.calls,
            ended_batch: c.ended_batch,
            refused_batch: c.refused_batch,
            gate: learn::gate(),
            veto: crate::veto::enabled() && crate::evolution::learning_allowed(),
            ..Default::default()
        };
        if !c.cwd.is_empty() {
            r.at(&c.cwd);
        }
        r
    }

    /// Where this replay stands, for a later read of the lines after these.
    fn carry(&self) -> Carry {
        let skip = self.calls.len().saturating_sub(OPEN_CALLS);
        Carry {
            cwd: self.cwd.clone(),
            version: self.version.clone(),
            task: self.task.clone(),
            said: self.said.clone(),
            denied: self.denied.clone(),
            calls: self.calls[skip..].to_vec(),
            ended_batch: self.ended_batch.clone(),
            refused_batch: self.refused_batch.clone(),
        }
    }

    /// Tool call `id` started: `what` is remembered until its result (`called`).
    fn call(&mut self, id: &str, what: Value) {
        self.calls.retain(|(c, _)| c != id);
        self.calls.push((id.to_string(), what));
    }

    /// The call `id`'s result came: what `call` remembered of it (Null when its call is not known).
    fn called(&mut self, id: &str) -> Value {
        match self.calls.iter().position(|(c, _)| c == id) {
            Some(i) => self.calls.remove(i).1,
            None => Value::Null,
        }
    }

    fn at(&mut self, cwd: &str) {
        if self.cwd != cwd {
            self.cwd = cwd.to_string();
            self.cwds.insert(self.cwd.clone());
        }
    }

    /// An episode found here, kept as it is (`found`).
    fn episode(&mut self, ms: i64, call: &str, rejected_tool: Option<(String, String)>, correction: String) {
        let f = self.found(ms, call, rejected_tool, correction);
        self.out.push(f);
    }

    /// An episode found here, for the caller to finish and push. `call` is the harness's id of the tool
    /// call it is about (empty for a prompt: learn.rs `transcript_id`), `rejected_tool` the refused call
    /// and the cwd it was refused in.
    fn found(&self, ms: i64, call: &str, rejected_tool: Option<(String, String)>, correction: String) -> Found {
        let (rejected_tool, tool_cwd) = match rejected_tool {
            Some((tool, cwd)) => (Some(tool), cwd),
            None => (None, self.cwd.clone()),
        };
        let episode = Episode {
            id: learn::transcript_id(&self.session, call, ms),
            ms,
            repo: String::new(),
            session: self.session.clone(),
            task: self.task.0.clone(),
            agent: self.said.0.clone(),
            rejected_tool,
            correction,
            harness: self.harness.into(),
            harness_version: self.version.clone(),
            ..Episode::default()
        };
        Found { cwd: self.cwd.clone(), task_cwd: self.task.1.clone(), agent_cwd: self.said.1.clone(), tool_cwd, episode }
    }

    fn assistant_text(&mut self, t: &str) {
        if !t.trim().is_empty() {
            self.said = (tail(t.trim(), learn::PROPOSAL_CHARS), self.cwd.clone());
        }
    }

    fn prompt(&mut self, ms: i64, t: &str) {
        let t = t.trim();
        if !human_prompt(t) {
            return;
        }
        if self.answers_only {
            if !learn::is_correction(t) || self.task.0.is_empty() {
                self.task = (take(t, learn::TASK_CHARS), self.cwd.clone());
            }
            return;
        }
        // "borg no <reason>", as the prompt hook reads it (veto.rs): a veto episode that answers a pending
        // wordless denial, never the session's task nor a correction.
        if let Some(reason) = self.veto.then(|| crate::veto::reason_in(t)).flatten() {
            self.denied = None;
            let mut f = self.found(ms, "", None, reason);
            f.episode.id = crate::veto::episode_id(&self.session, ms);
            f.episode.kind = crate::veto::KIND.into();
            self.out.push(f);
            return;
        }
        if let Some((tool, cwd, call)) = self.denied.take() {
            self.episode(ms, &call, Some((tool, cwd)), take(t, learn::EXCERPT_CHARS));
            return;
        }
        self.pushback(ms, t);
    }

    /// A prompt that is neither a veto nor a denial's reason: a correction episode under `Gate::Regex`,
    /// a candidate under `Gate::Model` (pushed before the task update, so it carries the task it
    /// answers), and the session's task unless the regex calls it a correction.
    fn pushback(&mut self, ms: i64, t: &str) {
        let correction = learn::is_correction(t) && !self.task.0.is_empty();
        match self.gate {
            learn::Gate::Regex if correction => {
                self.episode(ms, "", None, take(t, learn::EXCERPT_CHARS));
            }
            learn::Gate::Model if !self.task.0.is_empty() => {
                let mut f = self.found(ms, "", None, learn::head_chars(t, learn::EXCERPT_CHARS).to_owned());
                f.episode.kind = learn::candidates::KIND.into();
                self.out.push(f);
            }
            learn::Gate::Regex | learn::Gate::Model => {}
        }
        if !correction {
            self.task = (take(t, learn::TASK_CHARS), self.cwd.clone());
        }
    }

    /// A finished tool call `call` (the harness's id for it).
    fn tool_result(&mut self, ms: i64, is_error: bool, text: &str, tool: String, call: &str) {
        if !is_error {
            self.denied = None; // the drone moved on: the next prompt is no longer the reason
            return;
        }
        if self.answers_only {
            return;
        }
        if let Some(said) = worded_rejection(text) {
            let cwd = self.cwd.clone();
            self.episode(ms, call, Some((tool, cwd)), said);
        } else if learn::denied(text) {
            self.denied = Some((tool, self.cwd.clone(), call.to_string()));
        }
    }

    /// The engineer's answer to the agent's own questions, given through tool call `call`: an episode
    /// whose proposal is the questions with their options (`asked_text`) and whose correction is the
    /// answer (`answer_text`); nothing when nothing was answered. Like any finished call, it ends the wait
    /// for a denial's reason.
    fn answer(&mut self, ms: i64, call: &str, asked: &[Asked]) {
        self.denied = None;
        let Some(said) = answer_text(asked) else { return };
        let (proposal, cwd) = (asked_text(asked), self.cwd.clone());
        let mut f = self.found(ms, call, None, said);
        f.episode.via = learn::ANSWER.into();
        f.episode.agent = proposal;
        f.agent_cwd = cwd;
        self.out.push(f);
    }
}

// ---- answers to the agent's own questions (every harness)

/// One question the agent asked the engineer, and the answer.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Asked {
    /// Its short name (a header or an id); may be empty.
    label: String,
    question: String,
    options: Vec<String>,
    /// The offered options the engineer picked.
    chosen: Vec<String>,
    /// What the engineer typed instead of (or beside) an option.
    typed: String,
    /// The engineer's notes on the choice (Claude Code).
    notes: String,
}

impl Asked {
    /// An answer as the harness wrote it: the options it names are picks (Claude Code joins several
    /// with ", "), anything else is typed.
    fn pick(&mut self, answer: &str) {
        let a = answer.trim();
        let offered = |x: &str| self.options.iter().any(|o| o == x);
        let parts: Vec<&str> = a.split(", ").collect();
        if offered(a) {
            self.chosen.push(a.into());
        } else if parts.len() > 1 && parts.iter().all(|p| offered(p)) {
            self.chosen.extend(parts.iter().map(|p| p.to_string()));
        } else if !a.is_empty() {
            self.typed = if self.typed.is_empty() { a.to_string() } else { format!("{}\n{a}", self.typed) };
        }
    }

    fn answer(&self) -> String {
        let notes = (!self.notes.trim().is_empty()).then(|| format!("notes: {}", self.notes.trim()));
        [Some(self.chosen.join(", ")), Some(self.typed.trim().to_string()), notes]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("; ")
    }
}

/// The opening of an answer's text, each harness's wording (Claude Code's current and older, opencode's,
/// omp's three): what is cut off when only the text is left.
const ANSWER_OPENINGS: &[&str] = &[
    "Your questions have been answered:",
    "The user answered:",
    "User has answered your questions:",
    "User selected:",
    "User provided custom input:",
    "User answers:",
];
/// Where the harness's own words after an answer begin: Claude Code's and opencode's "continue", and
/// Claude Code's "read carefully" (after "The user answered:").
const ANSWER_CLOSINGS: &[&str] = &[". You can now continue", ". Read the answers carefully"];
/// Codex prepends the repo's instructions as a user message; nobody typed it.
const AGENTS_MD: &str = "# AGENTS.md";

/// The engineer's words in an answer's text: without the harness's opening and closing.
fn answer_words(text: &str) -> String {
    let t = text.trim();
    let t = ANSWER_OPENINGS.iter().find_map(|o| t.strip_prefix(o)).unwrap_or(t);
    let end = ANSWER_CLOSINGS.iter().filter_map(|c| t.find(c)).min().unwrap_or(t.len());
    t[..end].trim().to_string()
}

/// The offered options' labels: objects with a `label` (Claude Code, opencode, Codex, omp's call) or strings.
fn labels(options: &Value) -> Vec<String> {
    options.as_array().into_iter().flatten().filter_map(|o| o["label"].as_str().or(o.as_str())).map(String::from).collect()
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

/// A question as asked (Claude Code, opencode and Codex share the shape): `header` (else `id`),
/// `question`, `options`.
fn question(q: &Value) -> Asked {
    let label = q["header"].as_str().or(q["id"].as_str()).unwrap_or_default().to_string();
    Asked { label, question: s(&q["question"]), options: labels(&q["options"]), ..Asked::default() }
}

/// `asked`, or, when nothing in it carries an answer, `asked` plus the answer's whole `text`.
fn or_text(mut asked: Vec<Asked>, text: &str) -> Vec<Asked> {
    if asked.iter().all(|a| a.answer().is_empty()) {
        asked.push(Asked { typed: answer_words(text), ..Asked::default() });
    }
    asked
}

/// What the agent proposed when it asked: each question with the options it offered.
fn asked_text(asked: &[Asked]) -> String {
    let one = |a: &Asked| match a.options.is_empty() {
        true => a.question.clone(),
        false => format!("{}\n  options: {}", a.question, a.options.join(" | ")),
    };
    take(&asked.iter().filter(|a| !a.question.is_empty()).map(one).collect::<Vec<_>>().join("\n"), learn::PROPOSAL_CHARS)
}

/// The engineer's answer: one question's answer alone, several each after its label (else its
/// question); None when nothing was answered.
fn answer_text(asked: &[Asked]) -> Option<String> {
    let answered: Vec<&Asked> = asked.iter().filter(|a| !a.answer().is_empty()).collect();
    let text = match answered.as_slice() {
        [] => return None,
        [one] => one.answer(),
        many => many.iter().map(|a| format!("{}: {}", if a.label.is_empty() { &a.question } else { &a.label }, a.answer())).collect::<Vec<_>>().join("\n"),
    };
    Some(take(&text, learn::EXCERPT_CHARS))
}

/// Claude Code's `AskUserQuestion`.
const CLAUDE_ASK: &str = "AskUserQuestion";

/// Claude Code's answer: the questions from its call (`input`), the answers and notes from the result
/// line's `toolUseResult` (`answers` {question: answer, or a list of answers for a multi-select or a
/// typed one}, `annotations` {question: {notes}}); a result without them leaves its text as the answer.
fn claude_asked(input: &Value, result: &Value, text: &str) -> Vec<Asked> {
    let questions = input["questions"].as_array().or(result["questions"].as_array());
    let asked = questions
        .into_iter()
        .flatten()
        .map(|q| {
            let mut a = question(q);
            match &result["answers"][&a.question] {
                Value::String(x) => a.pick(x),
                Value::Array(xs) => xs.iter().filter_map(Value::as_str).for_each(|x| a.pick(x)),
                _ => {}
            }
            a.notes = s(&result["annotations"][&a.question]["notes"]);
            a
        })
        .collect();
    or_text(asked, text)
}

/// omp's `ask` tool.
const OMP_ASK: &str = "ask";

/// omp's answer, from the result's `details`: one question (`question`, `options`, `selectedOptions`,
/// `customInput`), or several in `results` (each also with its `id`); without them its text is the answer.
fn omp_asked(details: &Value, text: &str) -> Vec<Asked> {
    let one = |d: &Value| {
        let mut a = Asked { label: s(&d["id"]), question: s(&d["question"]), options: labels(&d["options"]), ..Asked::default() };
        d["selectedOptions"].as_array().into_iter().flatten().filter_map(Value::as_str).for_each(|o| a.pick(o));
        a.typed = [a.typed.clone(), s(&d["customInput"])].iter().filter(|t| !t.trim().is_empty()).cloned().collect::<Vec<_>>().join("\n");
        a
    };
    let asked = match details["results"].as_array() {
        Some(rs) => rs.iter().map(one).collect(),
        None if details["question"].is_string() => vec![one(details)],
        None => Vec::new(),
    };
    or_text(asked, text)
}

/// opencode's `question` tool.
const OC_QUESTION: &str = "question";

/// opencode's answer (1.x and 2.x): the questions from the call's `input`, the answers from
/// `metadata.answers` (one list of labels per question, in order); without them the output's text.
fn opencode_asked(state: &Value) -> Vec<Asked> {
    let answers = state["metadata"]["answers"].as_array().map(Vec::as_slice).unwrap_or_default();
    let asked = state["input"]["questions"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, q)| {
            let mut a = question(q);
            answers.get(i).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).for_each(|x| a.pick(x));
            a
        })
        .collect();
    let output = state["output"].as_str().map_or_else(|| text_of(&state["content"]), String::from);
    or_text(asked, &output)
}

/// Codex's `request_user_input` function.
const CODEX_ASK: &str = "request_user_input";

/// Codex's answer: the questions from the call's `arguments` (`id`, `header`, `question`, `options`), the
/// answers from its output, `{"answers": {<id>: {"answers": [label…]}}}`. The output is JSON, not words:
/// with no answer to any question it is nobody's answer (no fallback to its text), like opencode's
/// dismissed question.
fn codex_asked(arguments: &Value, output: &Value) -> Vec<Asked> {
    arguments["questions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|q| {
            let mut a = question(q);
            let id = q["id"].as_str().unwrap_or_default();
            output["answers"][id]["answers"].as_array().into_iter().flatten().filter_map(Value::as_str).for_each(|x| a.pick(x));
            a
        })
        .collect()
}

/// A JSON value Codex may hand over as a string of JSON.
fn json_in(v: &Value) -> Value {
    v.as_str().and_then(|t| serde_json::from_str(t).ok()).unwrap_or_else(|| v.clone())
}

fn tool_text(name: &str, input: &Value) -> String {
    format!("{name} {}", take(&input.to_string(), learn::EXCERPT_CHARS))
}

fn lines(path: &Path) -> impl Iterator<Item = Value> {
    let file = std::fs::File::open(path).ok();
    file.into_iter().flat_map(|f| BufReader::new(f).lines()).map_while(Result::ok).filter_map(|l| serde_json::from_str::<Value>(&l).ok())
}

fn ts(v: &Value) -> i64 {
    v.get("timestamp").and_then(Value::as_str).map_or(0, borg_trace::parse_ts)
}

/// Episodes of one Claude Code transcript (none for a sub-agent).
pub fn claude_session(path: &Path) -> Vec<Found> {
    claude_replay(path).out
}

/// The episodes in `lines` of Claude Code session `session`'s transcript (a tail of it, say): a result
/// whose call is not among them has no tool text, and an answer is then known by its opening.
pub fn claude_lines(session: &str, lines: impl IntoIterator<Item = Value>) -> Vec<Found> {
    claude_from(session, Carry::default(), lines).out
}

fn claude_replay(path: &Path) -> Replay {
    claude_from(&path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), Carry::default(), lines(path))
}

fn claude_from(session: &str, carry: Carry, lines: impl IntoIterator<Item = Value>) -> Replay {
    let mut r = Replay::resume(session, harness::claude::Claude.name(), carry);
    for v in lines {
        if v.get("isSidechain").and_then(Value::as_bool) == Some(true) {
            return Replay::default();
        }
        if let Some(c) = v.get("cwd").and_then(Value::as_str) {
            r.at(c);
        }
        if let Some(version) = v.get("version").and_then(Value::as_str) {
            r.version = version.to_string();
        }
        if v.get("isMeta") == Some(&Value::Bool(true)) || v.get("isCompactSummary") == Some(&Value::Bool(true)) {
            continue;
        }
        let Some(msg) = v.get("message") else { continue };
        let content = msg.get("content").unwrap_or(&Value::Null);
        match v.get("type").and_then(Value::as_str) {
            Some("assistant") => {
                for b in content.as_array().into_iter().flatten() {
                    match b.get("type").and_then(Value::as_str) {
                        Some("text") => r.assistant_text(b.get("text").and_then(Value::as_str).unwrap_or_default()),
                        Some("tool_use") => r.call(&s(&b["id"]), serde_json::json!({"name": b["name"], "input": b["input"]})),
                        _ => {}
                    }
                }
            }
            Some("user") => {
                let results: Vec<&Value> =
                    content.as_array().into_iter().flatten().filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_result")).collect();
                if results.is_empty() {
                    r.prompt(ts(&v), &text_of(content));
                }
                for b in results {
                    claude_result(&mut r, &v, b);
                }
            }
            _ => {}
        }
    }
    r
}

/// One `tool_result` block `b` of Claude Code line `v`: an answer to `AskUserQuestion`, else a
/// finished tool call (its call's name and input as `Replay::call` remembered them).
fn claude_result(r: &mut Replay, v: &Value, b: &Value) {
    let id = b.get("tool_use_id").and_then(Value::as_str).unwrap_or_default();
    let call = r.called(id);
    let (name, input) = (s(&call["name"]), call["input"].clone());
    let is_error = b.get("is_error").and_then(Value::as_bool) == Some(true);
    let text = text_of(b.get("content").unwrap_or(&Value::Null));
    // A call not in this transcript (before a compaction) is known by its answer's opening.
    let asking = name == CLAUDE_ASK || (name.is_empty() && ANSWER_OPENINGS.iter().any(|o| text.starts_with(o)));
    if !is_error && asking {
        r.answer(ts(v), id, &claude_asked(&input, &v["toolUseResult"], &text));
    } else {
        let tool = if name.is_empty() { String::new() } else { tool_text(&name, &input) };
        r.tool_result(ts(v), is_error, &text, tool, id);
    }
}

/// Episodes of one omp session (none for a sub-agent session).
pub fn omp_session(path: &Path) -> Vec<Found> {
    omp_replay(path).out
}

/// The episodes in `lines` of omp session `session`'s file (a tail of it, say: the session record, which
/// names the id and cwd, may be absent).
pub fn omp_lines(session: &str, lines: impl IntoIterator<Item = Value>) -> Vec<Found> {
    omp_from(session, Carry::default(), lines).out
}

/// omp's tool call id, without the provider state some providers append after a `|`.
fn omp_call(id: &str) -> &str {
    id.split('|').next().unwrap_or(id)
}

fn omp_replay(path: &Path) -> Replay {
    omp_from(&path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), Carry::default(), lines(path))
}

fn omp_from(session: &str, carry: Carry, lines: impl IntoIterator<Item = Value>) -> Replay {
    let mut r = Replay::resume(session, harness::omp::Omp.name(), carry);
    for v in lines {
        if let Some(version) = v["runtime"]["version"].as_str() {
            r.version = version.to_string();
        }
        match v.get("type").and_then(Value::as_str) {
            Some("session") => {
                if v.get("parentSession").is_some_and(|p| !p.is_null()) {
                    return Replay::default();
                }
                if let Some(c) = v.get("cwd").and_then(Value::as_str) {
                    r.at(c);
                }
                if let Some(id) = v.get("id").and_then(Value::as_str) {
                    r.session = id.to_string();
                }
            }
            Some("message") => {
                let Some(msg) = v.get("message") else { continue };
                let content = msg.get("content").unwrap_or(&Value::Null);
                match msg.get("role").and_then(Value::as_str) {
                    Some("user") => r.prompt(ts(&v), &text_of(content)),
                    Some("assistant") => {
                        let blocks = content.as_array().into_iter().flatten();
                        for b in blocks {
                            match b.get("type").and_then(Value::as_str) {
                                Some("text") => r.assistant_text(b.get("text").and_then(Value::as_str).unwrap_or_default()),
                                Some("toolCall") => {
                                    let name = b.get("name").and_then(Value::as_str).unwrap_or_default();
                                    let id = b.get("id").and_then(Value::as_str).unwrap_or_default();
                                    r.call(omp_call(id), Value::String(tool_text(name, b.get("arguments").unwrap_or(&Value::Null))));
                                }
                                _ => {}
                            }
                        }
                    }
                    Some("toolResult") => {
                        let id = omp_call(msg.get("toolCallId").and_then(Value::as_str).unwrap_or_default());
                        let tool = s(&r.called(id));
                        let is_error = msg.get("isError").and_then(Value::as_bool) == Some(true);
                        if !is_error && msg["toolName"] == OMP_ASK {
                            r.answer(ts(&v), id, &omp_asked(&msg["details"], &text_of(content)));
                        } else {
                            r.tool_result(ts(&v), is_error, &text_of(content), tool, id);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    r
}

/// Episodes of one Codex rollout: answers to the agent's questions (`request_user_input`) only. Codex
/// records no rejection: it has no failure event, and a refused call leaves nothing but an aborted
/// turn. None for a spawned agent's thread or a `codex exec` run (`codex::main_session`).
pub fn codex_session(path: &Path) -> Vec<Found> {
    codex_replay(path).out
}

/// The episodes in `records` (rollout lines, a tail say) of the thread whose `session_meta` payload
/// (`codex::first_meta`) is `meta`; none for a thread that is no main session.
pub fn codex_lines(meta: &Value, records: impl IntoIterator<Item = Value>) -> Vec<Found> {
    codex_from(meta, Carry::default(), records).out
}

fn codex_replay(path: &Path) -> Replay {
    codex::first_meta(path).map(|meta| codex_from(&meta, Carry::default(), codex::records(path))).unwrap_or_default()
}

fn codex_from(meta: &Value, carry: Carry, records: impl IntoIterator<Item = Value>) -> Replay {
    if !codex::main_session(meta) {
        return Replay::default();
    }
    let started = carry.cwd.is_empty();
    let mut r = Replay::resume(&s(&meta["id"]), harness::codex::Codex.name(), carry);
    (r.version, r.answers_only) = (s(&meta["cli_version"]), true);
    if started {
        r.at(meta["cwd"].as_str().unwrap_or_default());
    }
    // Each question call's arguments wait for its output in `calls`.
    for v in records {
        let p = &v["payload"];
        let call = s(&p["call_id"]);
        match (v["type"].as_str(), p["type"].as_str()) {
            (Some("turn_context"), _) => {
                if let Some(c) = p["cwd"].as_str() {
                    r.at(c);
                }
            }
            (Some("response_item"), Some("message")) => {
                let text = p["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n");
                match p["role"].as_str() {
                    Some("user") => r.prompt(ts(&v), &text),
                    Some("assistant") => r.assistant_text(&text),
                    _ => {}
                }
            }
            (Some("response_item"), Some("function_call")) if p["name"] == CODEX_ASK => r.call(&call, json_in(&p["arguments"])),
            (Some("response_item"), Some("function_call_output")) => {
                let arguments = r.called(&call);
                if !arguments.is_null() {
                    r.answer(ts(&v), &call, &codex_asked(&arguments, &json_in(&p["output"])));
                }
            }
            _ => {}
        }
    }
    r
}

// ---- Antigravity: `transcript_full.jsonl`, one JSON object per step (harness/antigravity.rs). One
// streaming pass, O(lines), memory bounded by one record.

/// The conversation an Antigravity transcript records: its brain directory's name
/// (`<brain>/<id>/.system_generated/logs/transcript_full.jsonl`).
fn antigravity_session(path: &Path) -> String {
    path.ancestors().nth(3).and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// A whole transcript, from the workspace Antigravity names for it (`antigravity::workspace`): the
/// transcript names no cwd, so a conversation it names none for is counted off.
fn antigravity_replay(path: &Path) -> Replay {
    let carry = Carry { cwd: antigravity::workspace(path).unwrap_or_default(), ..Carry::default() };
    antigravity_from(&antigravity_session(path), carry, lines(path))
}

/// Antigravity's words before the reason of a tool call a pre-tool hook refused (a `GENERIC` step's
/// `error`, status `ERROR`; agy 1.5.31). The model reads the same.
const AG_HOOK_DENIED: &str = "tool call denied by pre-tool hook:";
/// How Antigravity's `error` of a call its permission check refused begins ([`ag_user_denied`]).
const AG_PERMISSION: &str = "permission check failed for ";
/// What the first line of that `error` says, after `<tool> "<target>"` and before the call
/// `<tool>(<target>)`, when a read was denied: recorded only as headless mode's auto-deny of a read
/// outside the workspace (agy 1.5.32), which no engineer saw.
const AG_USER_DENIED: &str = ": user denied permission for ";
/// How the first line of that `error` ends, after `<tool> "<command>"` (recorded: `unsandboxed`), when
/// the engineer chose No at the permission prompt for a command, which follows on the next line (agy
/// 1.5.32, interactive TUI).
const AG_USER_DENIED_COMMAND: &str = ": user denied permission to run command:";
/// How borg's own refusals begin (a pause, a hand-off fence: steer.rs, handoff/fence.rs): no correction.
const BORG_SAID: &str = "[borg]";
/// The open call that stands for the question the drone's last text asked, waiting for the engineer's
/// reply (no step has this id).
const AG_ASKED: &str = "asked";

/// One transcript step (`transcript_full.jsonl`, `transcript.jsonl` alike) as the replay reads it,
/// borrowed from its parsed line; `tool_calls` and `thinking` are read from the line or skipped.
#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct AgStep<'a> {
    step_index: u64,
    source: &'a str,
    #[serde(rename = "type")]
    kind: &'a str,
    status: &'a str,
    created_at: &'a str,
    content: &'a str,
    error: &'a str,
}

/// Line `v` as a step; None for a line that is none.
fn ag_step(v: &Value) -> Option<AgStep<'_>> {
    serde::Deserialize::deserialize(v).ok()
}

/// The replay of Antigravity conversation `session`'s steps `records`, read on from `carry`: a prompt
/// is the engineer's `USER_INPUT` (`USER_EXPLICIT`, its `<USER_REQUEST>` only: [`ag_request`]), a
/// `SYSTEM_MESSAGE` (Antigravity's or a hook's) never is; the drone's text and tool calls are its
/// `PLANNER_RESPONSE`s, each call's result the next `GENERIC` step ([`ag_result`]). One pass, O(steps).
fn antigravity_from(session: &str, carry: Carry, records: impl IntoIterator<Item = Value>) -> Replay {
    let mut r = Replay::resume(session, harness::antigravity::Antigravity.name(), carry);
    for mut v in records {
        // Moved out before the step borrows the line: an unmapped tool's arguments are kept, uncopied.
        let calls = v.get_mut("tool_calls").map(Value::take).unwrap_or_default();
        let Some(step) = ag_step(&v) else { continue };
        let ms = borg_trace::parse_ts(step.created_at);
        match step.kind {
            "USER_INPUT" if step.source == "USER_EXPLICIT" => ag_user(&mut r, ms, &step),
            "PLANNER_RESPONSE" => ag_planned(&mut r, &step, calls),
            "GENERIC" => ag_result(&mut r, ms, &step),
            _ => {}
        }
    }
    r
}

/// The engineer's words in a `USER_INPUT`: inside `<USER_REQUEST>`, without the `<ADDITIONAL_METADATA>`
/// (the local time) and setting notices Antigravity appends.
fn ag_request(content: &str) -> &str {
    let t = content.trim_start();
    let words = match t.strip_prefix("<USER_REQUEST>") {
        Some(rest) => rest.split("</USER_REQUEST>").next().unwrap_or(rest),
        None => t.split("<ADDITIONAL_METADATA>").next().unwrap_or(t),
    };
    words.trim()
}

/// A `USER_INPUT`: the answer to the question the drone's last text asked (an episode via `answer`:
/// the question is the proposal), else a prompt as any harness's. A call still open here never gets
/// its result (agy stopped during it): the pairing starts over, so no later result names a stale call.
fn ag_user(r: &mut Replay, ms: i64, step: &AgStep) {
    let said = ag_request(step.content);
    let question = r.called(AG_ASKED);
    r.calls.clear();
    r.ended_batch.clear();
    r.refused_batch.clear();
    let veto = r.veto && crate::veto::reason_in(said).is_some();
    match question.as_str() {
        Some(q) if r.denied.is_none() && !veto && human_prompt(said) => {
            let asked = Asked { question: q.to_string(), typed: said.to_string(), ..Asked::default() };
            r.answer(ms, &step.step_index.to_string(), &[asked]);
        }
        _ => r.prompt(ms, said),
    }
}

/// A `PLANNER_RESPONSE`: the drone's text, and its tool calls (`calls`, as the hook names them), which
/// wait for their results in order, each as `<step>.<i>` (the batch it is of: [`ag_result`]). A text
/// that ends in a question and calls nothing waits for the engineer's reply.
fn ag_planned(r: &mut Replay, step: &AgStep, calls: Value) {
    let _ = r.called(AG_ASKED);
    r.assistant_text(step.content);
    let Value::Array(calls) = calls else { return ag_asking(r, step) };
    let none = calls.is_empty();
    for (i, mut c) in calls.into_iter().enumerate() {
        // As the hook names it (`Bash`, `Edit`, ...), so a refusal reads the same whichever caught it.
        let args = c.get_mut("args").map(Value::take).unwrap_or_default();
        let (name, input) = antigravity::canonical_tool(c["name"].as_str().unwrap_or_default(), args, &r.cwd);
        r.call(&format!("{}.{i}", step.step_index), Value::String(tool_text(name, &input)));
    }
    if none {
        ag_asking(r, step);
    }
}

/// A `PLANNER_RESPONSE` that calls nothing: a text that ends in a question waits for the engineer's reply.
fn ag_asking(r: &mut Replay, step: &AgStep) {
    if step.content.trim_end().ends_with('?') {
        r.call(AG_ASKED, Value::String(tail(step.content.trim(), learn::PROPOSAL_CHARS)));
    }
}

/// A `GENERIC` step, the result of the oldest call still open (Antigravity writes them in call order),
/// named by its own step, of the batch its call is of (the calls of one `PLANNER_RESPONSE`, named by
/// its step index in their ids: [`ag_planned`]). A batch carries two marks: it ended
/// ([`Carry::ended_batch`]) and it had its refusal ([`Carry::refused_batch`]). Every `ERROR` ends its
/// batch and is read by [`ag_error`]. A `CANCELED` that is its batch's first end (nothing ended the
/// batch before it) ends the batch and is its refusal, without words ([`ag_refused`]: agy 1.5.31
/// headless, whose auto-deny of a command is a bare `CANCELED`); a `CANCELED` in a batch already ended
/// is Antigravity's own (it cancels the rest of a batch after a denial: agy 1.5.32; what it does after a
/// hook's refusal or a plain failure is unrecorded, and reading those as nothing misses a refusal rather
/// than inventing one): nobody's refusal, no failed result, nothing. `DONE` and `RUNNING` (a command
/// moved to a background task) are results, which end the wait for a refusal's reason.
fn ag_result(r: &mut Replay, ms: i64, step: &AgStep) {
    let _ = r.called(AG_ASKED);
    let (id, what) = if r.calls.is_empty() { Default::default() } else { r.calls.remove(0) };
    let (batch, tool) = (id.split('.').next().unwrap_or_default(), s(&what));
    let call = step.step_index.to_string();
    // A result of no known call (its call was never read: a cut transcript) is of a batch that may
    // already have ended, so it is never a refusal without words; a hook's words still are one.
    let known = !batch.is_empty();
    let refusal = match step.status {
        "CANCELED" if !known || batch == r.ended_batch => return,
        "CANCELED" => {
            ag_refused(r, tool, call);
            true
        }
        "ERROR" => ag_error(r, ms, step.error, !known || batch == r.refused_batch, tool, call),
        _ => return r.tool_result(ms, false, step.content, tool, &call),
    };
    if refusal {
        r.refused_batch = batch.to_string();
    }
    r.ended_batch = batch.to_string();
}

/// Call `call` of `tool` was refused without words: it waits for the next prompt, its reason.
fn ag_refused(r: &mut Replay, tool: String, call: String) {
    r.denied = Some((tool, r.cwd.clone(), call));
}

/// Call `call` of `tool` ended in an `ERROR` with `error`, which ends its batch ([`ag_result`]); true
/// when it is the batch's refusal. A pre-tool hook's refusal with words of the engineer's own hook
/// ([`ag_refusal`]) is an episode with its reason, and the batch's refusal. A recorded denial at the
/// permission check ([`ag_user_denied`]) is a refusal without words ([`ag_refused`]) unless the batch
/// already had its refusal, or its call is unknown (`refused`). Any other `ERROR` (a plain failure, a
/// permission error in a wording not recorded, a recorded denial in a batch that already had its
/// refusal) is a failed result: nothing is recorded of it, and its text is never read for another
/// harness's denial wording.
fn ag_error(r: &mut Replay, ms: i64, error: &str, refused: bool, tool: String, call: String) -> bool {
    if let Some(reason) = ag_refusal(error) {
        let cwd = r.cwd.clone();
        r.episode(ms, &call, Some((tool, cwd)), take(reason, learn::EXCERPT_CHARS));
        true
    } else if !refused && ag_user_denied(error) {
        ag_refused(r, tool, call);
        true
    } else {
        false
    }
}

/// Whether `error` is one of Antigravity's recorded denials at its permission check, by its first line
/// alone (later lines tell the model not to circumvent it, or name the command):
/// - `permission check failed for <tool> "<target>": user denied permission for <tool>(<target>)`,
///   the same `<tool>` twice, the second's call in parentheses to the line's end (agy 1.5.32 headless,
///   its auto-deny of a read outside the workspace: no engineer was asked);
/// - `permission check failed for <tool> "<command>": user denied permission to run command:`, the
///   command on the next line (agy 1.5.32 interactive TUI, the engineer's No for a command; recorded
///   with `<tool>` `unsandboxed`).
///
/// agy has more wordings (`user denied permission for %s:`, `%s: user denied permission for %s`),
/// none recorded: none of them is a denial here.
fn ag_user_denied(error: &str) -> bool {
    let Some(first) = error.trim_start().strip_prefix(AG_PERMISSION).and_then(|rest| rest.lines().next()) else { return false };
    let first = first.trim_end();
    let Some((tool, _)) = first.split_once(' ') else { return false };
    if let Some(head) = first.strip_suffix(AG_USER_DENIED_COMMAND) {
        return ag_checked(head, tool);
    }
    let Some((head, denied)) = first.rsplit_once(AG_USER_DENIED) else { return false };
    let called = denied.strip_prefix(tool).and_then(|c| c.strip_prefix('(')).is_some_and(|c| c.ends_with(')'));
    called && ag_checked(head, tool)
}

/// Whether `head`, a permission error's first line before its denial, is `<tool> "<target>"`.
fn ag_checked(head: &str, tool: &str) -> bool {
    head.strip_prefix(tool).and_then(|t| t.strip_prefix(' ')).is_some_and(|t| t.len() > 1 && t.starts_with('"') && t.ends_with('"'))
}

/// The reason in a pre-tool hook's refusal (`error`) when another hook than borg's refused: the
/// engineer's own guard, whose reason is their rule. None for borg's own and for any other error.
fn ag_refusal(error: &str) -> Option<&str> {
    let reason = error.trim_start().strip_prefix(AG_HOOK_DENIED)?.trim();
    (reason.len() > 3 && !reason.starts_with(BORG_SAID)).then_some(reason)
}

/// One Antigravity transcript line's marks: each pre-tool hook refusal with words of the engineer's own
/// hook. An answer is known only by the step before it, which a raw line does not show: none marked.
fn antigravity_marks(v: &Value, m: &mut Marks, version: &str) -> bool {
    if let Some(step) = ag_step(v)
        && step.kind == "GENERIC"
        && step.status == "ERROR"
        && ag_refusal(step.error).is_some()
    {
        m.rejections.push((borg_trace::parse_ts(step.created_at), version.to_string()));
    }
    true
}

// ---- one harness's own transcript, as the sweep reads it (sweep.rs): its reader, where it is, its marks

/// Whether the transcript replay captures `h`'s prompts (the sweep is on and `h` is Claude, omp,
/// opencode or Antigravity); else the prompt hook is their capture (Codex replays answers only).
/// Antigravity's replay owns its prompts, answers and refusals' reasons, so one reply is one record: its
/// first `PreInvocation` of a turn still sets the task and delivers.
pub(crate) fn replays_prompts(h: &dyn harness::Harness) -> bool {
    crate::sweep::on() && matches!(source_of(h), Some(Source::Claude | Source::Omp | Source::Opencode | Source::Antigravity))
}

/// The reader of harness `h`'s transcripts. harness/*.rs knows where they are, this module how to read
/// them (harness/ never depends on this module).
fn source_of(h: &dyn harness::Harness) -> Option<Source> {
    let readers = [
        (harness::claude::Claude.name(), Source::Claude),
        (harness::omp::Omp.name(), Source::Omp),
        (harness::codex::Codex.name(), Source::Codex),
        (harness::opencode::Opencode.name(), Source::Opencode),
        (harness::antigravity::Antigravity.name(), Source::Antigravity),
    ];
    readers.into_iter().find(|(name, _)| *name == h.name()).map(|(_, s)| s)
}

/// `carry` (where a read of `h`'s transcript goes on from) for a harness whose transcript names no cwd
/// (Antigravity): a first read starts from `cwd`, the hook's own. Any other carry as it is.
pub(crate) fn seeded(h: &dyn harness::Harness, mut carry: Carry, cwd: &str) -> Carry {
    if carry.cwd.is_empty() && source_of(h) == Some(Source::Antigravity) {
        carry.cwd = cwd.to_string();
    }
    carry
}

/// The episodes in `lines` of harness `h`'s transcript file `path`, which records session `session`,
/// read on from `carry` (where an earlier read of the lines before them stopped), and where this read
/// stops. None: `h` keeps no transcript file borg reads (opencode: [`exported`]).
pub fn log_lines(h: &dyn harness::Harness, path: &Path, session: &str, carry: Carry, lines: Vec<Value>) -> Option<(Vec<Found>, Carry)> {
    let r = match source_of(h)? {
        Source::Claude => claude_from(session, carry, lines),
        Source::Omp => {
            // A read past the session record (a tail, the first turn after an upgrade) knows no cwd yet:
            // the record, among the file's first lines, names it and says whether this is a sub-agent's session
            // (as Codex reseeds from its `session_meta`).
            let unseated = carry.cwd.is_empty() && !lines.iter().take_while(|v| v.get("parentId").is_none()).any(|v| v["type"] == "session");
            let record = unseated.then(|| harness::omp::session_record(path)).flatten();
            omp_from(session, carry, record.into_iter().chain(lines))
        }
        Source::Codex => codex_from(&codex::first_meta(path)?, carry, lines),
        Source::Antigravity => {
            // The transcript names no cwd: a first read goes on from the workspace Antigravity names.
            let cwd = if carry.cwd.is_empty() { antigravity::workspace(path).unwrap_or_default() } else { carry.cwd.clone() };
            antigravity_from(session, Carry { cwd, ..carry }, lines)
        }
        Source::Opencode => return None,
    };
    let carry = r.carry();
    Some((r.out, carry))
}

/// Session `id`'s episodes from harness `h`'s CLI export, run in `dir`: opencode, whose sessions are
/// read through its CLI only, and only where a few seconds do not matter (a session's end, never a
/// hook). None for a harness whose transcript is a file ([`log_lines`]), an id that is no opencode id,
/// or an export that failed.
pub fn exported(h: &dyn harness::Harness, id: &str, dir: &Path) -> Option<Vec<Found>> {
    let ok_id = id.starts_with("ses_") && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if source_of(h)? != Source::Opencode || !ok_id {
        return None;
    }
    let v2 = runner::opencode() == runner::Opencode::V2;
    let export: Value = opencode::cli(v2, None, &opencode::export_args(v2, id), dir).and_then(|o| serde_json::from_slice(&o).ok())?;
    Some(opencode_session(&export))
}

/// Every main-session transcript file of harness `h` under `home` (`$HOME`; each harness's own
/// variable honoured, harness/*.rs). None for a harness without transcript files (opencode).
pub fn logs(h: &dyn harness::Harness, home: &Path) -> Option<Vec<PathBuf>> {
    match source_of(h)? {
        Source::Claude => Some(session_files(&harness::claude::projects(home))),
        Source::Omp => Some(session_files(&harness::omp::sessions(home))),
        Source::Codex => Some(codex::rollouts(&codex::sessions(home))),
        Source::Antigravity => Some(antigravity::transcripts(&antigravity::brains(home))),
        Source::Opencode => None,
    }
}

/// What one transcript says the engineer did, from its raw lines and without the replay, so a reader
/// that broke cannot hide it (sweep.rs `doctor`): each worded rejection and each answer to the agent's
/// question, with its time and the harness version that wrote it.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Marks {
    pub session: String,
    pub cwd: String,
    pub rejections: Vec<(i64, String)>,
    pub answers: Vec<(i64, String)>,
    /// The harness version of the newest line read that names one (the newest mark's, when there is one).
    pub version: String,
}

/// The words that put a raw line of a Claude Code, omp or Codex transcript in question for [`marks`]
/// (it is parsed only then): a worded rejection, an answer's opening in each harness's wording, Codex's
/// question call and its output.
const MARK_WORDS: &[&str] =
    &["the user said:", "answered", "User selected:", "User provided custom input:", "User answers:", CODEX_ASK, "function_call_output"];
/// An Antigravity transcript's: its hook refusal.
const AG_MARK_WORDS: &[&str] = &[AG_HOOK_DENIED];

/// The words a raw line of `source`'s transcripts is put in question by, chosen once per transcript so
/// no harness's lines are scanned for another's words.
fn mark_words(source: Source) -> &'static [&'static str] {
    match source {
        Source::Antigravity => AG_MARK_WORDS,
        Source::Claude | Source::Omp | Source::Codex | Source::Opencode => MARK_WORDS,
    }
}

/// The session transcript `path` of `source` records and the cwd its [`Marks`] start from: an
/// Antigravity transcript names neither, so its brain directory's name and the workspace Antigravity
/// names for it (if any); any other's file name and no cwd yet (its lines name it).
fn marked_session(source: Source, path: &Path) -> (String, String) {
    match source {
        Source::Antigravity => (antigravity_session(path), antigravity::workspace(path).unwrap_or_default()),
        Source::Claude | Source::Omp | Source::Codex | Source::Opencode => {
            (path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), String::new())
        }
    }
}

/// The [`Marks`] of transcript `path` of harness `h`, its lines streamed; None for no main session
/// (a sub-agent's, a spawned thread, `codex exec`) or a harness without transcript files.
pub fn marks(h: &dyn harness::Harness, path: &Path) -> Option<Marks> {
    let source = source_of(h)?;
    let file = std::fs::File::open(path).ok()?;
    let (session, cwd) = marked_session(source, path);
    let mut m = Marks { session, cwd, ..Marks::default() };
    let mut version = String::new();
    let words = mark_words(source);
    // Codex's question calls waiting for their output.
    let mut asking: HashSet<String> = HashSet::new();
    for (i, line) in BufReader::new(file).lines().map_while(Result::ok).enumerate() {
        // The first line names the session (omp, Codex); a line is parsed beyond it only while the cwd is
        // unknown or when it may be a mark.
        if i > 0 && !m.cwd.is_empty() && !words.iter().any(|w| line.contains(w)) {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        let main = match source {
            Source::Claude => claude_marks(&v, &mut m, &mut version),
            Source::Omp => omp_marks(&v, &mut m, &mut version),
            Source::Codex => codex_marks(&v, &mut m, &mut version, &mut asking),
            Source::Antigravity => antigravity_marks(&v, &mut m, &version),
            Source::Opencode => false,
        };
        if !main {
            return None;
        }
    }
    m.version = version;
    Some(m)
}

/// One Claude Code line's marks; false for a sub-agent's transcript.
fn claude_marks(v: &Value, m: &mut Marks, version: &mut String) -> bool {
    if v["isSidechain"] == true {
        return false;
    }
    if m.cwd.is_empty() {
        m.cwd = s(&v["cwd"]);
    }
    if let Some(x) = v["version"].as_str() {
        *version = x.to_string();
    }
    let results = v["message"]["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "tool_result");
    for b in results {
        let text = text_of(&b["content"]);
        let at = (ts(v), version.clone());
        if b["is_error"] == true && worded_rejection(&text).is_some() {
            m.rejections.push(at);
        } else if b["is_error"] != true && ANSWER_OPENINGS.iter().any(|o| text.trim_start().starts_with(o)) {
            m.answers.push(at);
        }
    }
    true
}

/// One omp line's marks (answers only: omp's denials carry no words); false for a sub-agent's session.
fn omp_marks(v: &Value, m: &mut Marks, version: &mut String) -> bool {
    if v["type"] == "session" {
        if v.get("parentSession").is_some_and(|p| !p.is_null()) {
            return false;
        }
        (m.session, m.cwd) = (s(&v["id"]), s(&v["cwd"]));
    }
    if let Some(x) = v["runtime"]["version"].as_str() {
        *version = x.to_string();
    }
    let msg = &v["message"];
    let text = text_of(&msg["content"]);
    if msg["role"] == "toolResult" && msg["toolName"] == OMP_ASK && msg["isError"] != true && ANSWER_OPENINGS.iter().any(|o| text.starts_with(o)) {
        m.answers.push((ts(v), version.clone()));
    }
    true
}

/// One Codex rollout line's marks (answers only: Codex records no rejection); false for a thread that
/// is no main session.
fn codex_marks(v: &Value, m: &mut Marks, version: &mut String, asking: &mut HashSet<String>) -> bool {
    let p = &v["payload"];
    if v["type"] == "session_meta" {
        if !codex::main_session(p) {
            return false;
        }
        (m.session, m.cwd, *version) = (s(&p["id"]), s(&p["cwd"]), s(&p["cli_version"]));
    }
    match p["type"].as_str() {
        Some("function_call") if p["name"] == CODEX_ASK => {
            asking.insert(s(&p["call_id"]));
        }
        Some("function_call_output") if asking.remove(p["call_id"].as_str().unwrap_or_default()) => m.answers.push((ts(v), version.clone())),
        _ => {}
    }
    true
}

// ---- opencode: one parser for both export shapes, normalised into `Step`s at one point.
//
// 1.x `opencode export`: {info: {id, directory, parentID?, title}, messages: [{info: {role, time}, parts}]}.
// 2.x `opencode session export`: {info: {id, location: {directory}, parentID?, title}, messages:
// [{type: user|synthetic|assistant|idle, time, text | content}]}.

/// opencode 1.x: a permission the engineer rejected without words (it halts the turn).
const OC_REJECTED: &str = "The user rejected permission to use this specific tool call.";
/// opencode 1.x: a rejection with the engineer's words after it.
const OC_FEEDBACK: &str = "The user rejected permission to use this specific tool call with the following feedback:";
/// opencode 2.x (`aborted`): a call the engineer declined without words.
const OC_DECLINED: &str = "The user declined this tool call";
/// opencode 2.x (`permission.rejected`): `opencode run` cannot ask, so it rejects every ask by itself.
/// It shares its type with the engineer's feedback but is nobody's correction.
const OC_AUTO_REJECTED: &str = "This non-interactive run cannot ask the user for permission, so the request was rejected. Continue without this action.";
/// Claude's wordless rejection, which `learn::denied` matches.
const DENIED: &str = "The user doesn't want to proceed with this tool use.";

/// An opencode tool error in Claude's wording, so the replay (`learn::rejection`, `learn::denied`)
/// reads it as the hook reads Claude's; the adapter's `canonicalError` does the same live. `kind` is
/// 2.x's `error.type` (1.x errors are bare strings). Every other error comes back as it was and is no
/// correction: a rule that denied the call, a dismissed question, an abort, a failed tool.
fn canonical(kind: Option<&str>, message: &str) -> String {
    let m = message.trim();
    let said = |words: &str| {
        format!("The user doesn't want to proceed with this tool use. The tool use was rejected. To tell you how to proceed, the user said:\n{words}")
    };
    match kind {
        None if m == OC_REJECTED => DENIED.into(),
        None => m.strip_prefix(OC_FEEDBACK).map_or_else(|| m.to_string(), |w| said(w.trim())),
        Some("aborted") if m == OC_DECLINED => DENIED.into(),
        Some("permission.rejected") if m == OC_AUTO_REJECTED => m.into(),
        Some("permission.rejected") if m.is_empty() => DENIED.into(),
        Some("permission.rejected") => said(m),
        _ => m.into(),
    }
}

/// `opencode run "fix it"` stores one argument that holds whitespace wrapped in literal double
/// quotes, its inner quotes backslash-escaped (1.x and 2.x); the engineer's prompt is inside. A text
/// with an unescaped quote inside is not such an argument and stays as it is.
fn unquote(t: &str) -> Cow<'_, str> {
    let Some(inner) = t.trim().strip_prefix('"').and_then(|s| s.strip_suffix('"')) else { return t.into() };
    if inner.match_indices('"').any(|(i, _)| !inner[..i].ends_with('\\')) {
        return t.into();
    }
    inner.replace("\\\"", "\"").into()
}

/// What the replay needs of one opencode message, either version.
#[derive(Debug, PartialEq)]
enum Step {
    Prompt(i64, String),
    Said(String),
    /// A finished tool call: its time, its error in Claude's wording (None: it completed), the call, its id.
    Tool(i64, Option<String>, String, String),
    /// An answered `question` call: its time, its id, the questions and answers.
    Answer(i64, String, Vec<Asked>),
}

/// A finished tool call: 1.x names it `tool`, 2.x `name`; 1.x errors are strings, 2.x `{type, message}`.
/// None while it is still pending or running. `ms` is when it ended (1.x `state.time.end`, 2.x the
/// item's `time.completed`), else its message's time: a rejection happens when the engineer answers,
/// often long after the message began. `id` is the part's (1.x) or the item's (2.x) id. A completed
/// `question` call is the engineer's answer; a dismissed one is an error that is nobody's correction.
fn tool_step(ms: i64, id: &Value, name: &Value, state: &Value) -> Option<Step> {
    let (name, id) = (name.as_str().unwrap_or_default(), s(id));
    let tool = tool_text(name, &state["input"]);
    let (kind, message) = match &state["error"] {
        Value::String(s) => (None, s.as_str()),
        e => (e["type"].as_str(), e["message"].as_str().unwrap_or_default()),
    };
    match state["status"].as_str() {
        Some("completed") if name == OC_QUESTION => Some(Step::Answer(ms, id, opencode_asked(state))),
        Some("completed") => Some(Step::Tool(ms, None, tool, id)),
        Some("error") => Some(Step::Tool(ms, Some(canonical(kind, message)), tool, id)),
        _ => None,
    }
}

/// The steps of one message: the one place the two export shapes differ.
/// - 1.x: the engineer's words are the text parts not marked `synthetic` (borg's prompt context, a
///   compaction's "Continue", an attached file's contents, editor context) or `ignored`; a message
///   with a part carrying `metadata.borg` is borg's own question coming back. When the engineer
///   rejects a call with words, 1.x rejects every other pending call of the message with the plain
///   `OC_REJECTED`: that cascade is nobody's denial and is dropped (the adapter does the same live).
/// - 2.x: a `user` message's `text`, unless it carries `metadata.borg`; `synthetic` (borg's context,
///   hidden inputs) and `idle` messages are nobody speaking.
fn opencode_steps(m: &Value) -> Vec<Step> {
    let spoken = |p: &&Value| p["type"] == "text" && p["synthetic"] != true && p["ignored"] != true;
    let text = |p: &Value| p["text"].as_str().unwrap_or_default().to_string();
    if let Some(info) = m.get("info") {
        let ms = info["time"]["created"].as_i64().unwrap_or(0);
        let parts = m["parts"].as_array().map(Vec::as_slice).unwrap_or_default();
        let error = |p: &Value| p["state"]["error"].as_str().unwrap_or_default().trim().to_string();
        let worded = parts.iter().any(|p| error(p).starts_with(OC_FEEDBACK));
        return match info["role"].as_str() {
            Some("user") if !parts.iter().any(|p| p["metadata"]["borg"] == true) => {
                vec![Step::Prompt(ms, parts.iter().filter(spoken).map(text).collect::<Vec<_>>().join("\n"))]
            }
            Some("assistant") => by_completion(
                parts
                    .iter()
                    .filter_map(|p| match p["type"].as_str() {
                        Some("tool") if worded && error(p) == OC_REJECTED => None,
                        Some("tool") => tool_step(p["state"]["time"]["end"].as_i64().unwrap_or(ms), &p["id"], &p["tool"], &p["state"]),
                        _ => spoken(&p).then(|| Step::Said(text(p))),
                    })
                    .collect(),
            ),
            _ => Vec::new(),
        };
    }
    let ms = m["time"]["created"].as_i64().unwrap_or(0);
    match m["type"].as_str() {
        Some("user") if m["metadata"]["borg"] != true => vec![Step::Prompt(ms, text(m))],
        Some("assistant") => by_completion(
            m["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| match c["type"].as_str() {
                    Some("text") => Some(Step::Said(text(c))),
                    Some("tool") => tool_step(c["time"]["completed"].as_i64().unwrap_or(ms), &c["id"], &c["name"], &c["state"]),
                    _ => None,
                })
                .collect(),
        ),
        _ => Vec::new(),
    }
}

/// Each run of tool calls in the order they finished, text keeping its place. A message lists
/// parallel calls in the order they were made, and one that waits for the engineer's permission
/// often finishes last; the live hook hears them finish, so a sibling that completed first does
/// not end the wait for a reason that a later wordless rejection starts.
fn by_completion(mut steps: Vec<Step>) -> Vec<Step> {
    for run in steps.split_mut(|s| matches!(s, Step::Said(_))) {
        run.sort_by_key(|s| match s {
            Step::Tool(ms, ..) | Step::Answer(ms, ..) => *ms,
            _ => 0,
        });
    }
    steps
}

/// A session the engineer talked in: not a sub-agent's (`parentID`; its first prompt is the parent
/// drone's task) and not one of borg's own model calls (`runner::OPENCODE_TITLE`).
fn engineers_session(export: &Value) -> bool {
    let info = &export["info"];
    info.is_object() && info.get("parentID").is_none_or(Value::is_null) && info["title"] != runner::OPENCODE_TITLE
}

/// Episodes of one opencode session export, 1.x or 2.x (none for a sub-agent or a model call of borg's).
/// Like the live hook, a wordless 1.x rejection cannot be told from 1.x `opencode run`'s own
/// auto-reject (the same `OC_REJECTED`): a session continued with `run -c` takes its next prompt
/// for the reason of a refusal nobody made.
pub fn opencode_session(export: &Value) -> Vec<Found> {
    opencode_gated(export, learn::gate())
}

/// [`opencode_session`] under correction gate `gate`.
fn opencode_gated(export: &Value, gate: learn::Gate) -> Vec<Found> {
    if !engineers_session(export) {
        return Vec::new();
    }
    let info = &export["info"];
    // 1.x names its version on the session; 2.x's export names none.
    let mut r = Replay::resume(&s(&info["id"]), harness::opencode::Opencode.name(), Carry::default());
    r.version = s(&info["version"]);
    r.gate = gate;
    r.at(info["directory"].as_str().or(info["location"]["directory"].as_str()).unwrap_or_default());
    for step in export["messages"].as_array().into_iter().flatten().flat_map(opencode_steps) {
        match step {
            Step::Prompt(ms, t) => r.prompt(ms, &unquote(&t)),
            Step::Said(t) => r.assistant_text(&t),
            Step::Tool(ms, error, tool, id) => r.tool_result(ms, error.is_some(), error.as_deref().unwrap_or_default(), tool, &id),
            Step::Answer(ms, id, asked) => r.answer(ms, &id, &asked),
        }
    }
    r.out
}

/// One opencode CLI call: (arguments, the directory it runs in) -> stdout. `opencode::cli` in production.
pub type Exec<'a> = &'a dyn Fn(&[String], &Path) -> Option<Vec<u8>>;

fn strings(xs: &[&str]) -> Vec<String> {
    xs.iter().map(|x| x.to_string()).collect()
}

/// opencode 1.x's read-only query for every main session that is not one of borg's model calls.
fn db_args(since: Option<i64>) -> Vec<String> {
    let since = since.map(|ms| format!(" AND time_updated >= {ms}")).unwrap_or_default();
    let title = runner::OPENCODE_TITLE.replace('\'', "''");
    let sql = format!("SELECT id FROM session WHERE parent_id IS NULL AND title != '{title}'{since} ORDER BY time_created");
    let mut a = strings(&["db", "--pure", "--format", "json"]);
    a.push(sql);
    a
}

/// The main sessions of the project the call runs in. 2.x always `--standalone`: a private server,
/// so the engineer's background service is never started or asked.
fn list_args(v2: bool) -> Vec<String> {
    strings(&["session", "list", if v2 { "--standalone" } else { "--pure" }, "--format", "json", "-n", "100000"])
}

/// The session ids in a JSON array of rows (`opencode db`, `opencode session list`), without borg's
/// model calls and sessions last updated before `since`. None: no such array (the call failed).
fn ids_of(out: &[u8], since: Option<i64>) -> Option<Vec<String>> {
    let rows: Vec<Value> = serde_json::from_slice(out).ok()?;
    let recent = |r: &Value| since.is_none_or(|s| r["updated"].as_i64().is_none_or(|u| u >= s));
    Some(rows.iter().filter(|r| r["title"] != runner::OPENCODE_TITLE && recent(r)).filter_map(|r| Some(r["id"].as_str()?.to_string())).collect())
}

/// Where the collectives config says the engineer works: each collective path and the git repos up
/// to two levels inside it. A path is a prefix, often a folder of repos (`~/work-repos`), and
/// opencode 2 lists sessions per project (a folder outside git is a project of its own), so the
/// folder alone would list none of its repos' sessions.
fn collective_dirs(cfg: Option<&Config>) -> BTreeSet<PathBuf> {
    cfg.into_iter().flat_map(|c| &c.collectives).flat_map(|c| &c.paths).flat_map(|p| with_repos(collective::expand(p))).collect()
}

fn with_repos(dir: PathBuf) -> Vec<PathBuf> {
    let repo = |d: &Path| d.join(".git").exists();
    let subdirs = |d: &Path| -> Vec<PathBuf> { std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect() };
    let mut out = Vec::new();
    if !dir.ancestors().any(repo) {
        for child in subdirs(&dir) {
            match repo(&child) {
                true => out.push(child),
                false => out.extend(subdirs(&child).into_iter().filter(|g| repo(g))),
            }
        }
    }
    out.push(dir);
    out
}

/// One directory per opencode project among `dirs` (a project is a git repo; a dir outside any repo
/// stands for itself), existing ones only.
fn projects(dirs: &BTreeSet<PathBuf>) -> Vec<PathBuf> {
    let root = |d: &Path| d.ancestors().find(|a| a.join(".git").exists()).unwrap_or(d).to_path_buf();
    dirs.iter().filter(|d| d.is_dir()).map(|d| root(d)).collect::<BTreeSet<_>>().into_iter().collect()
}

/// The exports of the engineer's opencode sessions, through opencode's own CLI: read-only, never its
/// database file, never its HTTP API. 1.x lists every main session with one `opencode db` query.
/// 2.x has no such query and lists per project, so it sees the projects in `known` only (the cwds of
/// this run's Claude Code and omp sessions and `collective_dirs`); so does 1.x when its query fails
/// (an older 1.x without `db`, a changed schema). Each session is exported in the directory it was
/// listed in and handed to `each`; a call that fails or answers no JSON is skipped.
///
/// 2.x does not list the sessions it migrated from 1.x: it files them under the project `global`,
/// and a listing in their own directory (now a project of its own) does not show them; no
/// directory is known whose listing does. 2.x keeps the 1.x tables, so a 1.x `opencode` still
/// lists and exports them; their exports go in through `--opencode DIR`.
/// `only`: export that session alone (`--session`).
fn cli_sessions(v2: bool, since: Option<i64>, only: Option<&str>, known: &BTreeSet<PathBuf>, exec: Exec, each: &mut dyn FnMut(&Value)) {
    let tmp = std::env::temp_dir();
    if v2 {
        eprintln!(
            "borg assimilate: opencode 2 lists sessions per known project only, and never the ones it migrated from 1.x (export those with a 1.x opencode into a directory and pass --opencode DIR)"
        );
    }
    let queried = if v2 { None } else { exec(&db_args(since), &tmp).and_then(|o| ids_of(&o, since)) };
    let mut listed: Vec<(String, PathBuf)> = match queried {
        Some(ids) => ids.into_iter().map(|id| (id, tmp.clone())).collect(),
        None => {
            if !v2 {
                eprintln!("borg assimilate: `opencode db` failed; reading the opencode sessions of known projects only");
            }
            let mut seen = HashSet::new();
            let mut out = Vec::new();
            for dir in projects(known) {
                for id in exec(&list_args(v2), &dir).and_then(|o| ids_of(&o, since)).unwrap_or_default() {
                    if seen.insert(id.clone()) {
                        out.push((id, dir.clone()));
                    }
                }
            }
            out
        }
    };
    listed.retain(|(id, _)| only.is_none_or(|s| s == id));
    if !listed.is_empty() {
        eprintln!("borg assimilate: exporting {} opencode sessions", listed.len());
    }
    for (id, dir) in listed {
        if let Some(v) = exec(&opencode::export_args(v2, &id), &dir).and_then(|o| serde_json::from_slice::<Value>(&o).ok()) {
            each(&v);
        }
    }
}

/// The `*.json` exports in `dir`, in name order; a file that is no JSON is skipped.
fn dir_sessions(dir: &Path, each: &mut dyn FnMut(&Value)) {
    let mut files: Vec<PathBuf> =
        std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    files.sort();
    for f in files {
        if let Some(v) = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
            each(&v);
        }
    }
}

/// `<root>/<slug>/<session>.jsonl`, one level deep: deeper files are sub-agents.
fn session_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for slug in std::fs::read_dir(root).into_iter().flatten().flatten() {
        if !slug.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        for f in std::fs::read_dir(slug.path()).into_iter().flatten().flatten() {
            let p = f.path();
            if f.file_type().is_ok_and(|t| t.is_file()) && p.extension().is_some_and(|x| x == "jsonl") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Words whose mention keeps a session's text or a document out of assimilation, from
/// `BORG_ASSIMILATE_SKIP` (comma-separated, case-insensitive; default none): knowledge the team abandoned.
pub fn skip_words() -> Vec<String> {
    std::env::var("BORG_ASSIMILATE_SKIP").unwrap_or_default().split(',').map(|w| w.trim().to_lowercase()).filter(|w| !w.is_empty()).collect()
}

/// Whether `text` mentions any of `words` (lowercase).
pub fn mentions(text: &str, words: &[String]) -> bool {
    !words.is_empty() && {
        let t = text.to_lowercase();
        words.iter().any(|w| t.contains(w.as_str()))
    }
}

fn obsolete(f: &Found, words: &[String]) -> bool {
    let e = &f.episode;
    [&f.cwd, &f.task_cwd, &f.agent_cwd, &f.tool_cwd, &e.task, &e.agent, &e.correction, e.rejected_tool.as_deref().unwrap_or_default()]
        .iter()
        .any(|s| mentions(s, words))
}

fn read_jsonl<T: for<'de> serde::Deserialize<'de>>(path: &Path) -> Vec<T> {
    std::fs::read_to_string(path).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// Episodes in a store that `borg learn` has not folded into a lesson or skipped yet.
fn waiting(home: &Path) -> usize {
    let done: HashSet<String> = learn::lessons(&home.join("lessons.jsonl")).into_iter().flat_map(|l: Lesson| l.episodes).collect();
    let skipped: HashSet<String> = std::fs::read_to_string(home.join("episodes-not-lessons.txt")).unwrap_or_default().lines().map(str::to_string).collect();
    read_jsonl::<Episode>(&home.join("episodes.jsonl")).iter().filter(|e| !done.contains(&e.id) && !skipped.contains(&e.id)).count()
}

fn repo_of(cwd: &str) -> String {
    borg_trace::repo_key(cwd).rsplit('/').next().unwrap_or_default().to_string()
}

/// Antigravity's conversations, which keep a directory each (its brain): each transcript read whole
/// into `found`, its cwds into `known`, counted in `report`; `--session` reads only the transcripts under
/// a directory named after it.
fn read_antigravity(opts: &Options, report: &mut Report, known: &mut BTreeSet<PathBuf>, found: &mut Vec<Found>) {
    let wanted = |f: &PathBuf| opts.session.as_deref().is_none_or(|s| f.components().any(|c| c.as_os_str() == s));
    for f in antigravity::transcripts(&opts.antigravity).into_iter().filter(wanted) {
        let r = antigravity_replay(&f);
        report.antigravity += usize::from(!r.session.is_empty());
        known.extend(r.cwds.iter().map(PathBuf::from));
        found.extend(r.out);
    }
}

fn read_files(opts: &Options, report: &mut Report, known: &mut BTreeSet<PathBuf>, found: &mut Vec<Found>) {
    // Every format names its files after the session (Claude `<id>.jsonl`, omp `<ts>_<id>.jsonl`, Codex
    // `rollout-<time>-<id>.jsonl`): --session reads only the files that can be it.
    let maybe = |f: &PathBuf| opts.session.as_deref().is_none_or(|s| f.file_name().is_some_and(|n| n.to_string_lossy().contains(s)));
    for (root, source) in [(&opts.claude, Source::Claude), (&opts.omp, Source::Omp), (&opts.codex, Source::Codex)] {
        let Some(root) = root else { continue };
        let files = if source == Source::Codex { codex::rollouts(root) } else { session_files(root) };
        for f in files.into_iter().filter(maybe) {
            let (r, n) = match source {
                Source::Claude => (claude_replay(&f), &mut report.claude),
                Source::Omp => (omp_replay(&f), &mut report.omp),
                _ => (codex_replay(&f), &mut report.codex),
            };
            // A Codex rollout that is no main session reads as nothing; Claude's sub-agents are deeper.
            *n += usize::from(source != Source::Codex || !r.session.is_empty());
            known.extend(r.cwds.iter().map(PathBuf::from));
            found.extend(r.out);
        }
    }
}

fn read_sources(opts: &Options, cfg: Option<&Config>, report: &mut Report) -> Vec<Found> {
    let mut found = Vec::new();
    // Read the file-based sources first: opencode 2 can only list sessions per known project.
    let mut known = collective_dirs(cfg);
    read_files(opts, report, &mut known, &mut found);
    read_antigravity(opts, report, &mut known, &mut found);
    if let Some(from) = &opts.opencode {
        let mut n = 0;
        let mut each = |v: &Value| {
            if engineers_session(v) && opts.session.as_deref().is_none_or(|s| v["info"]["id"] == s) {
                n += 1;
                found.extend(opencode_session(v));
            }
        };
        match from {
            OpencodeFrom::Dir(d) => dir_sessions(d, &mut each),
            OpencodeFrom::Cli => {
                let v2 = runner::opencode() == runner::Opencode::V2;
                cli_sessions(v2, opts.since, opts.session.as_deref(), &known, &|a, d| opencode::cli(v2, None, a, d), &mut each)
            }
        }
        report.opencode = Some(n);
    }
    report.scanned = report.claude + report.omp + report.opencode.unwrap_or(0) + report.codex + report.antigravity;
    let wanted = |f: &Found| opts.session.as_deref().is_none_or(|s| f.episode.session == s);
    found.retain(|f| !obsolete(f, &opts.skip) && opts.since.is_none_or(|s| f.episode.ms >= s) && wanted(f));
    found.sort_by_key(|f| f.episode.ms);
    found
}

type Tallies = BTreeMap<String, (Tally, Vec<Found>)>;

/// Route each episode by its own cwd. Off episodes are counted and dropped before deduplication.
fn fresh_by_store(found: Vec<Found>, cfg: Option<&Config>, base: &Path, report: &mut Report) -> Tallies {
    let mut tallies = Tallies::new();
    let mut off_sessions = HashSet::new();
    for f in found {
        let session = f.episode.session.clone();
        match place(cfg, base, f) {
            None => {
                report.off_episodes += 1;
                off_sessions.insert(session);
            }
            Some(p) => {
                let (_, episodes) = tallies.entry(p.name).or_insert_with(|| (Tally { home: p.home, may_sync: p.may_sync, ..Tally::default() }, Vec::new()));
                episodes.push(p.found);
            }
        }
    }
    report.off_sessions = off_sessions.len();
    for (tally, episodes) in tallies.values_mut() {
        *episodes = unknown(&tally.home, std::mem::take(episodes), &mut tally.known, &mut report.harnesses);
    }
    tallies
}

/// `--limit` keeps the newest fresh episodes across collectives. Both passes use the same ordered
/// stores and episodes, so an index identifies a tie without copying a store name per episode.
fn keep_newest(tallies: &mut Tallies, n: usize) {
    let mut newest: Vec<_> = tallies.values().flat_map(|(_, fresh)| fresh).enumerate().map(|(i, f)| (f.episode.ms, i)).collect();
    if n >= newest.len() {
        return;
    }
    newest.sort_by_key(|(ms, _)| std::cmp::Reverse(*ms));
    let keep: HashSet<_> = newest.into_iter().take(n).map(|(_, i)| i).collect();
    let mut index = 0;
    for (_, fresh) in tallies.values_mut() {
        fresh.retain(|_| {
            let selected = keep.contains(&index);
            index += 1;
            selected
        });
    }
}

/// Mine the sources, route every episode and, with `apply`, record and learn them per collective.
/// `cfg` and `base` are the collectives config and the root store (`BORG_HOME`); `ask` is the model.
pub fn run(opts: &Options, cfg: Option<&Config>, base: &Path, ask: &dyn Fn(&str) -> Option<Value>) -> Report {
    let mut report = Report::default();
    let found = read_sources(opts, cfg, &mut report);
    let mut tallies = fresh_by_store(found, cfg, base, &mut report);
    if let Some(n) = opts.limit {
        keep_newest(&mut tallies, n);
    }

    let mut new: Vec<&Episode> = tallies.values().flat_map(|(_, fresh)| fresh).map(|f| &f.episode).collect();
    new.sort_by_key(|e| e.ms);
    for e in new {
        let k = report.harnesses.entry(e.harness.clone()).or_default();
        *k.slot(e) += 1;
        if !e.harness_version.is_empty() {
            k.version.clone_from(&e.harness_version);
        }
    }
    report.usd_per_call = learn_cost(base);

    let mut engineers: HashMap<String, String> = HashMap::new();
    for (name, (mut t, fresh)) in tallies {
        let (cands, fresh): (Vec<Found>, Vec<Found>) = fresh.into_iter().partition(|f| f.episode.kind == learn::candidates::KIND);
        t.sessions = fresh.iter().map(|f| &f.episode.session).collect::<HashSet<_>>().len();
        t.candidates = cands.len();
        t.episodes = fresh.len();
        t.calls = fresh.len() + waiting(&t.home);
        t.judge_calls = judge_calls(&t.home, &cands);
        if opts.apply {
            apply_fresh(&mut t, fresh, cands, &mut engineers);
            eprintln!("learning {name}: one model call per episode, in order (each sees the lessons before it)");
            (t.new_lessons, t.merged, t.pending) = learn::learn_in_reporting(&t.home, None, ask);
            crate::vectors::refresh(&t.home.join("lessons.jsonl"));
        }
        report.collectives.insert(name, t);
    }
    report
}

/// The found episodes and candidates `home` does not hold yet, deduped among themselves too; the held
/// ones are counted in `known` and per harness.
fn unknown(home: &Path, eps: Vec<Found>, known: &mut usize, harnesses: &mut BTreeMap<String, Kinds>) -> Vec<Found> {
    let mut held = learn::Known::read(home);
    let mut cand_known = learn::candidates::known(home, None);
    let mut fresh = Vec::new();
    for f in eps {
        let k = if f.episode.kind == learn::candidates::KIND { &mut cand_known } else { &mut held };
        if k.holds(&f.episode) {
            *known += 1;
            harnesses.entry(f.episode.harness.clone()).or_default().known += 1;
            continue;
        }
        k.add(&f.episode);
        fresh.push(f);
    }
    fresh
}

/// Judge calls `borg learn` makes for `home`'s pending candidates and the new ones `cands`.
fn judge_calls(home: &Path, cands: &[Found]) -> usize {
    let pending = read_jsonl::<Episode>(&home.join(learn::candidates::FILE));
    learn::candidates::calls(pending.iter().chain(cands.iter().map(|f| &f.episode)))
}

/// `--apply`'s appends to `t`'s store: the new episodes and the new candidates, each under its own
/// lock, against what the store holds now (a turn-end sweep may have appended some meanwhile).
fn apply_fresh(t: &mut Tally, fresh: Vec<Found>, cands: Vec<Found>, engineers: &mut HashMap<String, String>) {
    match learn::record_new_in(&t.home, fresh, |f| complete(f, engineers)) {
        Ok(appended) => {
            appended.iter().for_each(|f| count_veto(&t.home, &f.episode));
            t.known += t.episodes - appended.len();
            t.episodes = appended.len();
            // What the learning ahead calls the model for: the store's unlearned episodes now,
            // each once, whoever appended it.
            t.calls = waiting(&t.home);
        }
        Err(_) => eprintln!("borg assimilate: cannot write {}", t.home.join("episodes.jsonl").display()),
    }
    match learn::candidates::record_new_in(&t.home, cands, |f| complete(f, engineers)) {
        Ok(appended) => {
            t.known += t.candidates - appended.len();
            t.candidates = appended.len();
        }
        Err(_) => eprintln!("borg assimilate: cannot write {}", t.home.join(learn::candidates::FILE).display()),
    }
}

impl Kinds {
    /// The count episode `e` adds to.
    fn slot(&mut self, e: &Episode) -> &mut usize {
        if e.kind == learn::candidates::KIND {
            &mut self.candidates
        } else if e.via == learn::ANSWER {
            &mut self.answers
        } else if e.rejected_tool.is_some() {
            &mut self.rejections
        } else {
            &mut self.prompts
        }
    }
}

/// The mean cost of one learn call on this machine and the number of calls it is from: borg's own
/// record of its model calls (stats.rs `MODEL_CALL`, `why` `learn` or `assimilate`) in the root store.
/// None when none reported a cost (a CLI that reports none, or no call yet): the cost is then unknown,
/// never guessed.
fn learn_cost(base: &Path) -> Option<(f64, usize)> {
    let costs: Vec<f64> = crate::stats::live(base)
        .into_iter()
        .filter(|e| e.kind == crate::stats::MODEL_CALL && (e.why == "learn" || e.why == "assimilate") && e.usd > 0.0)
        .map(|e| e.usd)
        .collect();
    (!costs.is_empty()).then(|| (costs.iter().sum::<f64>() / costs.len() as f64, costs.len()))
}

/// Where an episode found in a transcript goes ([`place`]).
pub struct Placed {
    pub name: String,
    pub home: PathBuf,
    pub may_sync: bool,
    pub found: Found,
}

/// Where `f` goes: the collective its cwd routes to, with the state carried over from another
/// collective's (or an off) repo dropped (the task, the drone's text, the refused call: each stays where
/// it was seen); None for an off repo, whose episodes are never stored. `base` is the root store.
pub fn place(cfg: Option<&Config>, base: &Path, mut f: Found) -> Option<Placed> {
    let r = collective::route(cfg, &f.cwd, base);
    let may_sync = collective::may_sync(&r);
    let Route::Collective { name, home, .. } = r else { return None };
    let elsewhere = |cwd: &str| !matches!(collective::route(cfg, cwd, base), Route::Collective { name: n, .. } if n == name);
    if elsewhere(&f.task_cwd) {
        f.episode.task.clear();
    }
    if elsewhere(&f.agent_cwd) {
        f.episode.agent.clear();
    }
    if elsewhere(&f.tool_cwd) {
        f.episode.rejected_tool = None;
    }
    Some(Placed { name, home, may_sync, found: f })
}

/// Complete an episode found in a transcript for its store: its repo and engineer, from its cwd
/// (`engineers` remembers each cwd's engineer: one `git config` per cwd).
pub fn complete(f: &mut Found, engineers: &mut HashMap<String, String>) {
    f.episode.repo = repo_of(&f.cwd);
    f.episode.engineer = engineers.entry(f.cwd.clone()).or_insert_with(|| learn::engineer(&f.cwd)).clone();
}

/// A veto read from a transcript, counted as a `veto` at the time it was said (veto.rs `record`; the
/// lessons shown then are not known, so nothing is credited); any other episode counts nothing here
/// (`learn::count_correction` counts it).
pub fn count_veto(store: &Path, e: &Episode) {
    if e.kind == crate::veto::KIND {
        crate::stats::count(store, crate::stats::VETO, &e.session, |ev| {
            ev.ms = e.ms;
            ev.engineer.clone_from(&e.engineer);
            ev.repo.clone_from(&e.repo);
            ev.why = "prompt".into();
            ev.text = crate::stats::excerpt(&e.correction, crate::stats::FEED_CHARS);
        });
    }
}

pub fn render(r: &Report, apply: bool) -> String {
    let mut s = format!("{} sessions scanned{}\n", r.scanned, if apply { "" } else { " (dry run: nothing written; --apply to assimilate)" });
    // Per source, so a source that found nothing (or is not installed) shows instead of going silent.
    let opencode = r.opencode.map_or("opencode not installed".to_string(), |n| format!("opencode {n}"));
    s.push_str(&format!("sources: claude {} sessions, omp {}, {opencode}, codex {}, antigravity {}\n", r.claude, r.omp, r.codex, r.antigravity));
    for (h, k) in &r.harnesses {
        let version = if k.version.is_empty() { String::new() } else { format!(" {}", k.version) };
        s.push_str(&format!(
            "{h}{version}: {} rejections, {} answers, {} prompts, {} candidate prompts new; {} already present\n",
            k.rejections, k.answers, k.prompts, k.candidates, k.known
        ));
    }
    for (name, t) in &r.collectives {
        let sync = if t.may_sync { "team" } else { "local, never syncs" };
        s.push_str(&format!(
            "{name} ({sync}) {}: {} new episodes from {} sessions, {} already known, {} candidate prompts (~{} judge calls)",
            t.home.display(),
            t.episodes,
            t.sessions,
            t.known,
            t.candidates,
            t.judge_calls
        ));
        if apply {
            s.push_str(&format!("; {} new lessons, {} merged", t.new_lessons, t.merged));
            if t.pending > 0 {
                s.push_str(&format!("; {} still pending (model unavailable), re-run to retry", t.pending));
            }
            s.push('\n');
        } else {
            s.push_str(&format!("; ~{} model calls to learn\n", t.calls));
        }
    }
    s.push_str(&format!("off: {} episodes in {} sessions skipped (not stored)\n", r.off_episodes, r.off_sessions));
    if !apply {
        // One model call per episode, new or already waiting in a store.
        let calls: usize = r.collectives.values().map(|t| t.calls).sum();
        s.push_str(&match r.usd_per_call {
            Some((usd, n)) => {
                format!("learn cost: ~{calls} model calls x ${usd:.3} (the mean of this machine's last {n} learn calls) = ~${:.2}\n", usd * calls as f64)
            }
            None => format!("learn cost: ~{calls} model calls; unknown per call (no learn call with a reported cost on this machine yet)\n"),
        });
        let judge: usize = r.collectives.values().map(|t| t.judge_calls).sum();
        // Writing to a `String` never fails.
        let _ =
            std::fmt::Write::write_fmt(&mut s, format_args!("judge: ~{judge} calls (one per session, at most {} prompts each)\n", learn::candidates::BATCH));
        // Last line, where it is read: the first line's note is easy to miss.
        s.push_str("Dry run: nothing was written. Run `borg assimilate --apply` to learn these episodes.\n");
    }
    s
}

/// `YYYY-MM-DD` (or a full RFC 3339 UTC time) to epoch ms.
fn parse_date(d: &str) -> Option<i64> {
    let full = if d.len() == 10 { format!("{d}T00:00:00Z") } else { d.to_string() };
    let ms = borg_trace::parse_ts(&full);
    (ms > 0).then_some(ms)
}

const USAGE: &str = "usage: borg assimilate [--apply] [--claude DIR] [--omp DIR] [--codex DIR] [--opencode DIR] [--antigravity DIR] \
                     [--since YYYY-MM-DD] [--limit N] [--session ID]";

/// `borg assimilate [--apply] [--claude DIR] [--omp DIR] [--codex DIR] [--opencode DIR] [--antigravity
/// DIR] [--since DATE] [--limit N] [--session ID]`; the exit code. Each harness's directory defaults to where it keeps its
/// transcripts (its config-dir variable honoured: harness/*.rs). opencode sessions come from the
/// `opencode` CLI when it is installed, or from `--opencode DIR`, a directory of session exports.
pub fn main(args: &[&str], ask: &dyn Fn(&str) -> Option<Value>) -> i32 {
    let flag = |f: &str| args.iter().position(|a| *a == f).and_then(|i| args.get(i + 1)).copied();
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let dir = |f: &str, default: PathBuf| Some(flag(f).map_or(default, PathBuf::from));
    let since = match flag("--since").map(parse_date) {
        Some(None) => {
            eprintln!("borg assimilate: --since wants YYYY-MM-DD\n{USAGE}");
            return 2;
        }
        s => s.flatten(),
    };
    let limit = match flag("--limit").map(str::parse::<usize>) {
        Some(Err(_)) => {
            eprintln!("borg assimilate: --limit wants a number\n{USAGE}");
            return 2;
        }
        l => l.and_then(Result::ok),
    };
    let opts = Options {
        claude: dir("--claude", harness::claude::projects(&home)),
        omp: dir("--omp", harness::omp::sessions(&home)),
        opencode: flag("--opencode").map(|d| OpencodeFrom::Dir(d.into())).or_else(|| runner::on_path("opencode").then_some(OpencodeFrom::Cli)),
        codex: dir("--codex", codex::sessions(&home)),
        antigravity: flag("--antigravity").map_or_else(|| antigravity::brains(&home), |d| vec![PathBuf::from(d)]),
        session: flag("--session").map(String::from),
        since,
        limit,
        apply: args.contains(&"--apply"),
        skip: skip_words(),
    };
    // A broken config routes everything off, exactly as in the hook.
    let cfg = match collective::load() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("borg assimilate: invalid collectives config ({e}): every repo is off, nothing to assimilate");
            return 1;
        }
    };
    let report = run(&opts, cfg.as_ref(), &learn::home(), ask);
    print!("{}", render(&report, opts.apply));
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("borg-assimilate-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(path: &Path, rows: &[Value]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, rows.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
    }

    fn user(cwd: &str, t: &str, text: &str) -> Value {
        json!({"type": "user", "cwd": cwd, "timestamp": t, "message": {"role": "user", "content": text}})
    }

    fn says(cwd: &str, t: &str, text: &str) -> Value {
        json!({"type": "assistant", "cwd": cwd, "timestamp": t, "message": {"content": [{"type": "text", "text": text}]}})
    }

    fn tool_use(cwd: &str, t: &str, id: &str) -> Value {
        json!({"type": "assistant", "cwd": cwd, "timestamp": t,
            "message": {"content": [{"type": "tool_use", "id": id, "name": "Bash", "input": {"command": "rm -rf build"}}]}})
    }

    fn result(cwd: &str, t: &str, id: &str, is_error: bool, text: &str) -> Value {
        json!({"type": "user", "cwd": cwd, "timestamp": t,
            "message": {"content": [{"type": "tool_result", "tool_use_id": id, "is_error": is_error, "content": text}]}})
    }

    /// The model: every episode is a new lesson.
    fn ask(p: &str) -> Option<Value> {
        let c = p.split("## Engineer's correction\n").nth(1)?.lines().next()?.to_string();
        Some(json!({"is_lesson": true, "question": format!("Q {c}"), "situations": [], "consequence": "c", "same_as": ""}))
    }

    /// The model, also judging candidates (`learn::candidates::OPENING` prompts): a correction where
    /// the English regex calls the prompt one, else a task; every other prompt as [`ask`].
    fn ask_judging(p: &str) -> Option<Value> {
        if !p.starts_with(learn::candidates::OPENING) {
            return ask(p);
        }
        let kind = |c: &str| if learn::is_correction(c.lines().next().unwrap_or("")) { "correction" } else { "task" };
        let verdicts: Vec<Value> = p.split("\n### Engineer\n").skip(1).enumerate().map(|(i, c)| json!({"prompt": i + 1, "kind": kind(c)})).collect();
        Some(json!({ "verdicts": verdicts }))
    }

    const CFG: &str = r#"{ "default": "off", "off": ["/w/secret"],
        "collectives": [ { "name": "corp", "paths": ["/w/corp"] }, { "name": "mine", "paths": ["/w/mine"], "share": "local" } ] }"#;

    /// A history with: a correction in a corp repo, a rejection with words in a private repo, a
    /// correction in an off repo, and tool output that merely echoes an old rejection.
    fn fixture(root: &Path) -> (PathBuf, PathBuf) {
        let (claude, omp) = (root.join("claude"), root.join("omp"));
        let c = "/w/corp/app";
        write(
            &claude.join("-w-corp-app/s-corp-1.jsonl"),
            &[
                user(c, "2026-09-01T10:00:00.000Z", "add a retry to the relay"),
                says(c, "2026-09-01T10:00:05.000Z", "I'll wrap delivery in a ReentrantLock."),
                user(c, "2026-09-01T10:01:00.000Z", "no, check the TOCTOU on the closed flag first"),
                tool_use(c, "2026-09-01T10:02:00.000Z", "t1"),
                // A script printing an old transcript: the rejection words are output, not a rejection.
                result(
                    c,
                    "2026-09-01T10:02:01.000Z",
                    "t1",
                    true,
                    "Exit code 1\nold log: The user doesn't want to proceed with this tool use. the user said: never touch prod",
                ),
                tool_use(c, "2026-09-01T10:03:00.000Z", "t2"),
                result(c, "2026-09-01T10:03:01.000Z", "t2", false, "The user doesn't want to proceed with this tool use. the user said: use the staging db"),
            ],
        );
        let m = "/w/mine/notes";
        write(
            &claude.join("-w-mine-notes/s-mine-1.jsonl"),
            &[
                user(m, "2026-09-02T09:00:00.000Z", "clean the build"),
                says(m, "2026-09-02T09:00:01.000Z", "Removing build/."),
                tool_use(m, "2026-09-02T09:00:02.000Z", "t1"),
                result(
                    m,
                    "2026-09-02T09:00:03.000Z",
                    "t1",
                    true,
                    "The user doesn't want to proceed with this tool use. The tool use was rejected. the user said:\nkeep the cache dir\nNote: The user's next message may contain a correction",
                ),
            ],
        );
        let s = "/w/secret/diary";
        write(
            &claude.join("-w-secret-diary/s-off-1.jsonl"),
            &[
                user(s, "2026-09-03T09:00:00.000Z", "summarise the week"),
                says(s, "2026-09-03T09:00:01.000Z", "Here is a summary."),
                user(s, "2026-09-03T09:01:00.000Z", "no, don't mention the doctor"),
            ],
        );
        // Sub-agents are never the engineer talking.
        write(
            &claude.join("-w-corp-app/s-corp-1/subagents/a.jsonl"),
            &[user(c, "2026-09-01T10:00:00.000Z", "task"), user(c, "2026-09-01T10:00:09.000Z", "no, wrong file")],
        );
        // omp: a wordless denial, then the engineer's reason as the next prompt.
        write(
            &omp.join("-w-corp-svc/2026-09-04_x.jsonl"),
            &[
                json!({"type": "session", "id": "omp-sess-1", "cwd": "/w/corp/svc", "timestamp": "2026-09-04T08:00:00.000Z"}),
                json!({"type": "message", "timestamp": "2026-09-04T08:00:01.000Z", "message": {"role": "user", "content": [{"type": "text", "text": "bump the dependency"}]}}),
                json!({"type": "message", "timestamp": "2026-09-04T08:00:02.000Z", "message": {"role": "assistant", "content": [
                {"type": "text", "text": "Running cargo update."}, {"type": "toolCall", "id": "c1", "name": "bash", "arguments": {"command": "cargo update"}}]}}),
                json!({"type": "message", "timestamp": "2026-09-04T08:00:03.000Z", "message": {"role": "toolResult", "toolCallId": "c1", "isError": true,
                "content": [{"type": "text", "text": "Tool call denied by user: bash"}]}}),
                json!({"type": "message", "timestamp": "2026-09-04T08:00:09.000Z", "message": {"role": "user", "content": [{"type": "text", "text": "only the one crate, pin the rest"}]}}),
                json!({"type": "message", "timestamp": "2026-09-04T08:01:00.000Z", "message": {"role": "user", "content": [{"type": "text", "text": "no, the OldProject client too"}]}}),
            ],
        );
        (claude, omp)
    }

    fn opts(claude: &Path, omp: &Path, apply: bool) -> Options {
        Options {
            claude: Some(claude.into()),
            omp: Some(omp.into()),
            opencode: None,
            codex: None,
            antigravity: Vec::new(),
            session: None,
            since: None,
            limit: None,
            apply,
            skip: vec!["oldproject".into()],
        }
    }

    fn files(dir: &Path) -> Vec<PathBuf> {
        borg_trace::jsonl_files(dir)
    }

    #[test]
    fn echoed_rejection_in_tool_output_is_not_a_correction() {
        let root = temp("echo");
        let (claude, _) = fixture(&root);
        let eps = claude_session(&claude.join("-w-corp-app/s-corp-1.jsonl"));
        let said: Vec<&str> = eps.iter().map(|f| f.episode.correction.as_str()).collect();
        assert_eq!(said, ["no, check the TOCTOU on the closed flag first"], "only the real prompt correction");
        let e = &eps[0].episode;
        assert_eq!((e.task.as_str(), e.agent.as_str(), e.session.as_str()), ("add a retry to the relay", "I'll wrap delivery in a ReentrantLock.", "s-corp-1"));
        assert_eq!(e.ms, borg_trace::parse_ts("2026-09-01T10:01:00.000Z"));
        assert!(claude_session(&claude.join("-w-corp-app/s-corp-1/subagents/a.jsonl")).len() == 1, "parser itself is neutral");
        // The doctor's raw count applies the same first-line rule: the echo is no lost rejection.
        let m = marks(&harness::claude::Claude, &claude.join("-w-corp-app/s-corp-1.jsonl")).unwrap();
        assert!(m.rejections.is_empty(), "{:?}", m.rejections);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_veto_prompt_is_replayed_as_the_hook_reads_it() {
        let mut r = Replay::resume("sess-veto-1", "claude", Carry::default());
        r.prompt(1, "fix the merge lookup");
        r.prompt(2, "borg no: never read the commit log");
        r.prompt(3, "no, use the review API");
        // After a wordless denial, the veto answers it: no rejected-tool correction.
        r.denied = Some(("Bash git log".into(), String::new(), "t1".into()));
        r.prompt(5, "borg no, stop reading history");
        let eps: Vec<&Episode> = r.out.iter().map(|f| &f.episode).collect();
        let got: Vec<(&str, &str, &str, &str)> = eps.iter().map(|e| (e.id.as_str(), e.kind.as_str(), e.task.as_str(), e.correction.as_str())).collect();
        assert_eq!(
            got,
            [
                ("no-sess-vet-2", crate::veto::KIND, "fix the merge lookup", "never read the commit log"),
                ("sess-vet-3", learn::candidates::KIND, "fix the merge lookup", "no, use the review API"),
                ("no-sess-vet-5", crate::veto::KIND, "fix the merge lookup", "stop reading history"),
            ]
        );
        assert!(eps.iter().all(|e| e.rejected_tool.is_none()) && r.denied.is_none());
    }

    #[test]
    fn a_prompt_after_a_task_is_replayed_as_a_candidate_under_the_model_gate() {
        let mut r = Replay { session: "sess-cand-1".into(), gate: learn::Gate::Model, ..Default::default() };
        r.prompt(1, "fix the merge lookup");
        r.prompt(2, "nein, nimm die Review-API");
        let got: Vec<(&str, &str, &str)> = r.out.iter().map(|f| (f.episode.kind.as_str(), f.episode.task.as_str(), f.episode.correction.as_str())).collect();
        assert_eq!(got, [(learn::candidates::KIND, "fix the merge lookup", "nein, nimm die Review-API")]);
        assert_eq!(r.task.0, "nein, nimm die Review-API", "the regex does not call it a correction: it is the task now");
    }

    #[test]
    fn dry_run_writes_nothing_and_counts_per_collective() {
        let root = temp("dry");
        let (claude, omp) = fixture(&root);
        let base = root.join("home");
        let cfg: Config = serde_json::from_str(CFG).unwrap();
        let r = run(&opts(&claude, &omp, false), Some(&cfg), &base, &|_| panic!("a dry run calls no model"));
        assert!(!base.exists(), "dry run wrote something");
        assert_eq!(r.scanned, 4, "main sessions only");
        let corp = &r.collectives["corp"];
        assert_eq!(
            (corp.sessions, corp.episodes, corp.candidates, corp.calls, corp.judge_calls, corp.may_sync),
            (1, 1, 1, 1, 1, true),
            "the corp prompt is a candidate"
        );
        let mine = &r.collectives["mine"];
        assert_eq!((mine.sessions, mine.episodes, mine.may_sync), (1, 1, false));
        assert_eq!((r.off_sessions, r.off_episodes), (1, 1));
        assert!(render(&r, false).contains("dry run"));
        assert!(render(&r, false).trim_end().ends_with("to learn these episodes."));
        assert!(!render(&r, true).contains("Dry run"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn apply_routes_episodes_learns_and_is_idempotent() {
        let root = temp("apply");
        let (claude, omp) = fixture(&root);
        let base = root.join("home");
        let cfg: Config = serde_json::from_str(CFG).unwrap();
        let r = run(&opts(&claude, &omp, true), Some(&cfg), &base, &ask_judging);
        assert_eq!((r.collectives["corp"].new_lessons, r.collectives["mine"].new_lessons), (2, 1));
        assert_eq!((r.collectives["corp"].episodes, r.collectives["corp"].candidates), (1, 1));

        // The denial's reason is appended first; the corp prompt, a candidate, after the judge promoted it.
        let corp: Vec<Episode> = read_jsonl(&base.join("collectives/corp/episodes.jsonl"));
        let said: Vec<(&str, &str)> = corp.iter().map(|e| (e.correction.as_str(), e.kind.as_str())).collect();
        assert_eq!(said, [("only the one crate, pin the rest", ""), ("no, check the TOCTOU on the closed flag first", "")]);
        assert_eq!(corp[0].rejected_tool.as_deref(), Some(r#"bash {"command":"cargo update"}"#), "a denial's reason is the next prompt");
        assert_eq!((corp[0].session.as_str(), corp[0].repo.as_str()), ("omp-sess-1", "svc"));
        assert!(read_jsonl::<Episode>(&base.join("collectives/corp").join(learn::candidates::FILE)).is_empty(), "the judged candidate is pruned");
        assert_eq!(std::fs::read_to_string(base.join("collectives/corp").join(learn::candidates::JUDGED_FILE)).unwrap().lines().count(), 1);
        let mine: Vec<Episode> = read_jsonl(&base.join("collectives/mine/episodes.jsonl"));
        assert_eq!(mine.len(), 1);
        assert_eq!(mine[0].correction, "keep the cache dir");
        assert!(mine[0].rejected_tool.as_deref().unwrap().starts_with("Bash "));
        // Nothing of the off repo, nor of anything mentioning a skipped word, anywhere.
        for f in files(&base) {
            let t = std::fs::read_to_string(&f).unwrap();
            assert!(!t.contains("doctor") && !t.contains("diary") && !t.to_lowercase().contains("oldproject"), "{}", f.display());
        }
        assert_eq!(learn::lessons(&base.join("collectives/corp/lessons.jsonl")).len(), 2);

        // Re-running adds nothing and calls no model.
        let snapshot = |d: &Path| files(d).into_iter().map(|f| std::fs::read_to_string(f).unwrap()).collect::<Vec<_>>();
        let before = snapshot(&base);
        let again = run(&opts(&claude, &omp, true), Some(&cfg), &base, &|_| panic!("nothing new to learn"));
        assert_eq!((again.collectives["corp"].episodes, again.collectives["corp"].candidates, again.collectives["corp"].known), (0, 0, 2));
        assert_eq!(snapshot(&base), before);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn off_repo_leaves_nothing_and_live_episodes_are_not_duplicated() {
        let root = temp("off");
        let (claude, omp) = fixture(&root);
        let base = root.join("home");
        let only_off: Config = serde_json::from_str(r#"{"default": "off", "off": ["/w"]}"#).unwrap();
        let r = run(&opts(&claude, &omp, true), Some(&only_off), &base, &|_| panic!("off calls no model"));
        assert!(r.collectives.is_empty() && !base.exists());
        assert_eq!(r.off_episodes, 4);

        // The live hook already captured the corp prompt as a candidate (stamped a moment after the message).
        let corp = base.join("collectives/corp");
        std::fs::create_dir_all(&corp).unwrap();
        let live = Episode {
            id: "s-corp-1-live".into(),
            ms: borg_trace::parse_ts("2026-09-01T10:01:00.800Z"),
            repo: "app".into(),
            session: "s-corp-1".into(),
            task: String::new(),
            agent: String::new(),
            rejected_tool: None,
            correction: "no".into(),
            kind: learn::candidates::KIND.into(),
            ..Episode::default()
        };
        std::fs::write(corp.join(learn::candidates::FILE), serde_json::to_string(&live).unwrap() + "\n").unwrap();
        let cfg: Config = serde_json::from_str(CFG).unwrap();
        let since = Options { since: parse_date("2026-09-01"), limit: Some(10), ..opts(&claude, &omp, false) };
        let r = run(&since, Some(&cfg), &base, &|_| None);
        let t = &r.collectives["corp"];
        assert_eq!((t.episodes, t.candidates, t.known, t.calls, t.judge_calls), (1, 0, 1, 1, 1));
        // --since and --limit bound what is considered.
        let late = Options { since: parse_date("2026-09-04"), ..opts(&claude, &omp, false) };
        assert!(!run(&late, Some(&cfg), &base, &|_| None).collectives.contains_key("mine"));
        let one = Options { limit: Some(1), ..opts(&claude, &omp, false) };
        assert_eq!(run(&one, Some(&cfg), &base, &|_| None).collectives.values().map(|t| t.episodes).sum::<usize>(), 1);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn limit_works_through_the_history_in_batches() {
        let root = temp("limit");
        let (claude, omp) = fixture(&root);
        let base = root.join("home");
        let cfg: Config = serde_json::from_str(CFG).unwrap();
        let one = Options { limit: Some(1), ..opts(&claude, &omp, true) };
        let stored = || -> Vec<String> {
            ["corp", "mine"].iter().flat_map(|c| read_jsonl::<Episode>(&base.join(format!("collectives/{c}/episodes.jsonl")))).map(|e| e.correction).collect()
        };
        // Newest first: the omp reason (09-04), then the private rejection (09-02), then the corp prompt (09-01),
        // a candidate the judge promotes. The off episode (09-03) and the skipped one never use up the limit.
        run(&one, Some(&cfg), &base, &ask_judging);
        assert_eq!(stored(), ["only the one crate, pin the rest"]);
        run(&one, Some(&cfg), &base, &ask_judging);
        assert_eq!(stored(), ["only the one crate, pin the rest", "keep the cache dir"], "the second batch is the next episode");
        run(&one, Some(&cfg), &base, &ask_judging);
        let last = run(&one, Some(&cfg), &base, &|_| panic!("nothing left to learn"));
        assert_eq!(
            stored(),
            ["only the one crate, pin the rest", "no, check the TOCTOU on the closed flag first", "keep the cache dir"],
            "corp's, then mine's"
        );
        assert_eq!(last.collectives.values().map(|t| (t.episodes, t.candidates, t.known)).fold((0, 0, 0), |a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2)), (0, 0, 3));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn state_from_an_off_repo_never_reaches_a_collective() {
        let root = temp("moved");
        let claude = root.join("claude");
        let (s, c) = ("/w/secret/notes", "/w/corp/app");
        // One session: the task and a denied tool call in an off repo, then the cwd moves to corp.
        write(
            &claude.join("-w-secret-notes/s-moved-1.jsonl"),
            &[
                user(s, "2026-09-05T09:00:00.000Z", "summarise my therapy notes"),
                says(s, "2026-09-05T09:00:01.000Z", "Reading the therapy notes now."),
                tool_use(s, "2026-09-05T09:00:02.000Z", "t1"),
                result(
                    s,
                    "2026-09-05T09:00:03.000Z",
                    "t1",
                    true,
                    "The user doesn't want to proceed with this tool use. The tool use was rejected (eg. if it was a file edit, the new_string was NOT written to the file). STOP what you are doing and wait for the user to tell you how to proceed.",
                ),
                user(c, "2026-09-05T09:05:00.000Z", "never read files outside the repo"),
                user(c, "2026-09-05T09:06:00.000Z", "no, use the relay config instead"),
                says(c, "2026-09-05T09:06:30.000Z", "Switching to the relay config."),
                user(c, "2026-09-05T09:07:00.000Z", "no, the staging one"),
            ],
        );
        let base = root.join("home");
        let cfg: Config = serde_json::from_str(CFG).unwrap();
        let r = run(
            &Options {
                claude: Some(claude),
                omp: None,
                opencode: None,
                codex: None,
                antigravity: Vec::new(),
                session: None,
                since: None,
                limit: None,
                apply: true,
                skip: Vec::new(),
            },
            Some(&cfg),
            &base,
            &ask_judging,
        );
        // The denial's reason is an episode; the two corp prompts are candidates the judge promotes after it.
        assert_eq!((r.collectives["corp"].episodes, r.collectives["corp"].candidates), (1, 2));
        let corp: Vec<Episode> = read_jsonl(&base.join("collectives/corp/episodes.jsonl"));
        assert_eq!(corp.len(), 3);
        let t = std::fs::read_to_string(base.join("collectives/corp/episodes.jsonl")).unwrap();
        assert!(!t.contains("therapy") && !t.contains("rm -rf"), "off text in the team store: {t}");
        // The denial's reason is kept (said in corp), but not the off task, drone text or tool call.
        assert_eq!((corp[0].task.as_str(), corp[0].agent.as_str(), corp[0].rejected_tool.as_ref()), ("", "", None));
        assert_eq!((corp[0].correction.as_str(), corp[1].task.as_str()), ("never read files outside the repo", ""));
        // State seen in corp itself is kept.
        assert_eq!((corp[2].task.as_str(), corp[2].agent.as_str()), ("", "Switching to the relay config."));
        for f in files(&base) {
            assert!(!std::fs::read_to_string(&f).unwrap().contains("therapy"), "{}", f.display());
        }
        let _ = std::fs::remove_dir_all(root);
    }

    // ---- opencode

    /// A redacted real export (crates/borg/tests/fixtures/opencode).
    macro_rules! export {
        ($f:literal) => {
            serde_json::from_str::<Value>(include_str!(concat!("../tests/fixtures/opencode/", $f))).unwrap()
        };
    }

    /// A 1.x / 2.x user message typed by the engineer, appended to an export.
    fn say_v1(mut export: Value, ms: i64, text: &str) -> Value {
        let m = json!({"info": {"role": "user", "time": {"created": ms}}, "parts": [{"type": "text", "text": text}]});
        export["messages"].as_array_mut().unwrap().push(m);
        export
    }

    fn say_v2(mut export: Value, ms: i64, text: &str) -> Value {
        export["messages"].as_array_mut().unwrap().push(json!({"type": "user", "time": {"created": ms}, "text": text}));
        export
    }

    fn corrections(found: &[Found]) -> Vec<&str> {
        found.iter().map(|f| f.episode.correction.as_str()).collect()
    }

    /// The corrections of `found`'s episodes, then of its candidates (`learn::candidates::KIND`).
    fn episodes_and_candidates(found: &[Found]) -> (Vec<&str>, Vec<&str>) {
        let (c, e): (Vec<&Found>, Vec<&Found>) = found.iter().partition(|f| f.episode.kind == learn::candidates::KIND);
        (e.iter().map(|f| f.episode.correction.as_str()).collect(), c.iter().map(|f| f.episode.correction.as_str()).collect())
    }

    #[test]
    fn opencode_errors_take_claudes_wording_and_only_the_engineers_refusals_count() {
        let feedback = canonical(None, &format!("{OC_FEEDBACK} keep the public API"));
        assert_eq!(learn::rejection(&feedback).as_deref(), Some("keep the public API"));
        assert!(feedback.lines().next().unwrap().contains(NOTICE), "the notice is on the first line, as the replay requires");
        for wordless in [canonical(None, OC_REJECTED), canonical(Some("aborted"), OC_DECLINED), canonical(Some("permission.rejected"), "")] {
            assert!(learn::denied(&wordless), "{wordless}");
        }
        let words = canonical(Some("permission.rejected"), "no, do not delete files, use git rm instead");
        assert_eq!(learn::rejection(&words).as_deref(), Some("no, do not delete files, use git rm instead"));
        // Nobody's correction: opencode run's own auto-reject, a config rule, a dismissed question, an
        // abort, a forced call under deny-all, a failed tool.
        for (kind, m) in [
            (Some("permission.rejected"), OC_AUTO_REJECTED),
            (None, "The user has specified a rule which prevents you from using this specific tool call. Here are some of the relevant rules []"),
            (None, "The user dismissed this question"),
            (None, "Tool execution aborted"),
            (Some("aborted"), "Step interrupted"),
            (None, "Model tried to call unavailable tool 'invalid'. Available tools: ."),
            (Some("tool.execution"), "File not found: /home/dev/work/missing.rs"),
        ] {
            let c = canonical(kind, m);
            assert!(learn::rejection(&c).is_none() && !learn::denied(&c), "{m}");
        }
    }

    #[test]
    fn opencode_run_quoting_is_stripped_from_prompts() {
        let quirk = export!("v1/run-deny-all-forced-tool-call-export.json")["messages"][0]["parts"][0]["text"].as_str().unwrap().to_string();
        assert_eq!(unquote(&quirk), r#"Read relay.rs and answer with {"ok": true}"#);
        assert_eq!(unquote("\"no, that is wrong, use a Mutex instead\""), "no, that is wrong, use a Mutex instead");
        assert_eq!(unquote("no quotes"), "no quotes");
        assert_eq!(unquote(r#""a" and "b""#), r#""a" and "b""#, "an unescaped quote inside: typed, not argv");
        assert_eq!(unquote("\""), "\"");
    }

    #[test]
    fn opencode_1_rejection_with_feedback_is_an_episode() {
        let found = opencode_session(&export!("v1/reject-with-feedback.json"));
        assert_eq!(corrections(&found), ["no, that is wrong, use the AtomicBoolean compareAndSet instead"]);
        let (f, e) = (&found[0], &found[0].episode);
        assert_eq!((f.cwd.as_str(), e.session.as_str(), e.task.as_str()), ("/home/dev/work", "ses_ec5c7766cffe7lNfHnHDzyNoUc", "Fix the race in relay.rs"));
        assert!(e.rejected_tool.as_deref().unwrap().starts_with(r#"read {"filePath":"/home/dev/work/"#));
        assert_eq!(e.ms, 1791978152946, "when the engineer answered, not when the message began");
        // The sibling 1.x rejected along with it (plain words, 4 ms later) is the cascade, not the
        // engineer: the next prompt is a new task, no second episode, only a candidate for the judge.
        let next = say_v1(export!("v1/reject-with-feedback.json"), 1791978160000, "now add a test for the relay");
        let found = opencode_session(&next);
        let (eps, cands) = episodes_and_candidates(&found);
        assert_eq!((eps, cands), (vec!["no, that is wrong, use the AtomicBoolean compareAndSet instead"], vec!["now add a test for the relay"]));
    }

    #[test]
    fn opencode_tool_calls_replay_in_the_order_they_finished() {
        // A wordless rejection made first but answered last, and a sibling read that completed
        // before it: live, the hook hears the read finish and then the rejection, so the denial waits.
        let mut export = export!("v1/reject-plain-then-correction.json");
        let sibling = &mut export["messages"][1]["parts"][2]["state"];
        sibling["status"] = json!("completed");
        sibling["output"] = json!("fn deliver() {}");
        sibling["time"]["end"] = json!(1791978164300i64);
        sibling.as_object_mut().unwrap().remove("error");
        let found = opencode_session(&export);
        assert_eq!(corrections(&found), ["no, that is wrong, use compareAndSet instead of get then set"]);
        assert!(found[0].episode.rejected_tool.as_deref().unwrap().starts_with("read "));
        // Text keeps its place; only the calls between two texts are reordered.
        let steps = by_completion(vec![
            Step::Tool(9, None, "b".into(), "1".into()),
            Step::Tool(3, None, "a".into(), "2".into()),
            Step::Said("then".into()),
            Step::Tool(2, None, "c".into(), "3".into()),
        ]);
        let order: Vec<String> = steps
            .iter()
            .map(|s| match s {
                Step::Tool(_, _, t, _) | Step::Said(t) => t.clone(),
                Step::Prompt(..) | Step::Answer(..) => panic!("only tools and said lines here"),
            })
            .collect();
        assert_eq!(order, ["a", "b", "then", "c"]);
    }

    #[test]
    fn opencode_1_wordless_rejection_makes_the_next_prompt_the_reason() {
        let found = opencode_session(&export!("v1/reject-plain-then-correction.json"));
        assert_eq!(corrections(&found), ["no, that is wrong, use compareAndSet instead of get then set"]);
        assert!(found[0].episode.rejected_tool.as_deref().unwrap().starts_with("read "));
        assert_eq!(found[0].episode.ms, 1791978166088);
        // A real session: the reason need not read like a correction.
        let found = opencode_session(&export!("v1/bash-rejected-then-correction-window.json"));
        assert_eq!(corrections(&found), ["wait, revert that one. no, that is wrong, use the existing close constant instead"]);
        assert!(found[0].episode.rejected_tool.as_deref().unwrap().starts_with("bash "));
        assert_eq!(found[0].cwd, "/home/dev/work/service-a");
    }

    #[test]
    fn opencode_1_correcting_prompts_are_episodes_and_a_dismissed_question_is_not() {
        let found = opencode_session(&export!("v1/correction-rejection-dismissed.json"));
        assert_eq!(
            corrections(&found),
            ["no, that is wrong, use the test script of this project instead", "no, you need to wait until the server is ready, read the project notes first"]
        );
        assert!(found.iter().all(|f| f.episode.task == "Run the test suite and then the app." && f.episode.rejected_tool.is_none()));
        assert_eq!(found[0].episode.agent, "I will look at the relevant file and then make the change.");
    }

    #[test]
    fn opencode_prompts_after_a_task_are_candidates_under_the_model_gate() {
        let found = opencode_gated(&export!("v1/correction-rejection-dismissed.json"), learn::Gate::Model);
        let cands: Vec<&str> = found.iter().filter(|f| f.episode.kind == learn::candidates::KIND).map(|f| f.episode.correction.as_str()).collect();
        assert_eq!(
            cands,
            ["no, that is wrong, use the test script of this project instead", "no, you need to wait until the server is ready, read the project notes first"]
        );
        assert!(found.iter().filter(|f| f.episode.kind == learn::candidates::KIND).all(|f| f.episode.task == "Run the test suite and then the app."));
    }

    #[test]
    fn opencode_1_a_rule_that_denies_a_call_is_not_the_engineer() {
        let by_rule = say_v1(export!("v1/permission-denied-by-rule.json"), 1776791500000, "use the plan file");
        assert!(opencode_session(&by_rule).is_empty());
        // The same call refused by the engineer: the next prompt is the reason.
        let mut refused = by_rule.clone();
        refused["messages"][0]["parts"][2]["state"]["error"] = json!(OC_REJECTED);
        assert_eq!(corrections(&opencode_session(&refused)), ["use the plan file"]);
    }

    #[test]
    fn opencode_1_echoes_and_synthetic_parts_are_not_the_engineer() {
        // borg's prompt context (a synthetic part) is not in the task; borg's echoed question
        // (metadata.borg) does not replace it.
        let echo = say_v1(export!("v1/echo-marker-and-synthetic-part.json"), 1791978190000, "no, use a channel");
        let found = opencode_session(&echo);
        assert_eq!(corrections(&found), ["no, use a channel"]);
        assert_eq!(found[0].episode.task, "Fix the race in relay.rs");
        assert_eq!(found[0].episode.agent, "Plan: I check closed.get() on the AtomicBoolean before deliver() in relay.rs.");
        // An attached file and editor context are synthetic; the engineer's words are the task.
        let file = say_v1(export!("v1/synthetic-file-attachment.json"), 1776791100000, "no, the other plan");
        assert_eq!(opencode_session(&file)[0].episode.task, "Read @docs/plan.md and tell me what is missing.");
        let editor = say_v1(export!("v1/synthetic-editor-context.json"), 1779367490000, "no, the other workflow");
        assert_eq!(opencode_session(&editor)[0].episode.task, "Please make the requested change in this project.");
        // A compaction's "Continue" is no task: the next prompt becomes the task, not a correction.
        let compacted = say_v1(export!("v1/compaction-synthetic-continue.json"), 1776858910000, "no, the other module");
        assert!(opencode_session(&compacted).is_empty());
    }

    #[test]
    fn opencode_sub_agents_and_borgs_model_calls_are_skipped() {
        for export in [
            say_v1(export!("v1/subagent-child.json"), 1776861800000, "no, the other file"),
            export!("v1/model-call-session.json"),
            export!("v1/run-deny-all-forced-tool-call-export.json"),
            say_v2(export!("v2/session-export-child.json"), 1791977829000, "no, the other file"),
        ] {
            assert!(!engineers_session(&export) && opencode_session(&export).is_empty(), "{}", export["info"]["title"]);
        }
        assert!(engineers_session(&export!("v2/session-export.json")) && !engineers_session(&json!({"messages": []})));
    }

    #[test]
    fn opencode_2_session_replays_like_the_live_hook() {
        // The tail: a synthetic input (borg's context) and borg's echoed question, then the engineer.
        let export = say_v2(export!("v2/session-export.json"), 1791977840000, "no, check the queue bound first");
        let found = opencode_session(&export);
        let (eps, cands) = episodes_and_candidates(&found);
        assert_eq!(
            eps,
            [
                "SHELL clean up the file",                     // the reason after a declined call
                "no, do not delete files, use git rm instead", // feedback; the auto-reject before it is not
            ]
        );
        assert_eq!(
            cands,
            [
                "no, that is wrong, use a Mutex instead of the AtomicBoolean", // run's argv quoting stripped
                "SHELL remove the old file",
                "SHELL remove the old file again",
                "SUBAGENT delegate a check of relay.rs",
                "no, check the queue bound first",
            ]
        );
        let e: Vec<&Episode> = found.iter().map(|f| &f.episode).collect();
        assert!(found.iter().all(|f| f.cwd == "/home/dev/work" && f.episode.session == "ses_ec5cd46d0ffeGGDxs4GhqC9Ifu"));
        assert_eq!(
            (e[0].task.as_str(), e[0].agent.as_str(), e[0].rejected_tool.as_deref()),
            ("READS Please fix the race in relay.rs", "Done: the mock finished this turn.", None)
        );
        assert_eq!(e[3].rejected_tool.as_deref(), Some(r#"shell {"command":"rm -f relay.rs"}"#));
        assert_eq!(e[3].task, "SHELL remove the old file again");
        assert_eq!(e[4].rejected_tool.as_deref(), Some(r#"shell {"command":"rm -f relay.rs"}"#));
        assert_eq!(e[6].task, "SUBAGENT delegate a check of relay.rs", "the synthetic input and the echo are not the task");
        assert!(e.windows(2).all(|w| w[0].ms < w[1].ms));
    }

    #[test]
    fn opencode_2_session_migrated_from_1_reads_its_location() {
        let found = opencode_session(&say_v2(export!("v2/session-export-migrated-from-v1.json"), 1791978280000, "no, keep the lock"));
        assert_eq!(corrections(&found), ["no, keep the lock"]);
        assert_eq!((found[0].cwd.as_str(), found[0].episode.task.as_str()), ("/home/dev/legacy-work", "no, that is wrong, use a Mutex instead"));
    }

    #[test]
    fn opencode_discovery_asks_the_cli_read_only() {
        let db = db_args(Some(1_700_000_000_000));
        assert_eq!(&db[..4], ["db", "--pure", "--format", "json"]);
        assert_eq!(
            db[4],
            "SELECT id FROM session WHERE parent_id IS NULL AND title != 'borg (model call)' AND time_updated >= 1700000000000 ORDER BY time_created"
        );
        assert!(!db_args(None)[4].contains("time_updated"));
        assert_eq!(list_args(true), ["session", "list", "--standalone", "--format", "json", "-n", "100000"]);
        assert_eq!(list_args(false), ["session", "list", "--pure", "--format", "json", "-n", "100000"]);
        assert_eq!(opencode::export_args(true, "ses_a"), ["session", "export", "--standalone", "ses_a"]);
        assert_eq!(opencode::export_args(false, "ses_a"), ["export", "--pure", "ses_a"]);
        let listed = include_str!("../tests/fixtures/opencode/v2/session-list.json").as_bytes();
        assert_eq!(ids_of(listed, None).unwrap().len(), 3);
        assert_eq!(ids_of(listed, Some(1791977900000)).unwrap(), ["ses_ec5bbe808ffe4C17dEwmu9aHAe", "ses_ec5caa71cffeRc4s7USxbim6zn"]);
        assert_eq!(ids_of(br#"[{"id": "a", "title": "borg (model call)"}, {"id": "b"}]"#, None).unwrap(), ["b"]);
        assert_eq!(ids_of(b"Error: no such table", None), None);
    }

    #[test]
    fn the_cwds_of_claude_and_omp_sessions_seed_opencode_2s_listing() {
        let root = temp("cwds");
        let (claude, omp) = fixture(&root);
        let cwds = |r: Replay| r.cwds.into_iter().collect::<Vec<_>>();
        assert_eq!(cwds(claude_replay(&claude.join("-w-corp-app/s-corp-1.jsonl"))), ["/w/corp/app"]);
        assert_eq!(cwds(omp_replay(&omp.join("-w-corp-svc/2026-09-04_x.jsonl"))), ["/w/corp/svc"]);
        let moved = claude.join("-w-secret-notes/moved.jsonl");
        write(&moved, &[user("/w/secret/notes", "2026-09-05T09:00:00.000Z", "a task"), user("/w/corp/app", "2026-09-05T09:05:00.000Z", "next")]);
        assert_eq!(cwds(claude_replay(&moved)), ["/w/corp/app", "/w/secret/notes"]);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_collective_folder_of_repos_lists_each_repo() {
        let root = temp("collective-dirs");
        let work = root.join("work-repos");
        for repo in ["a", "team/b"] {
            std::fs::create_dir_all(work.join(repo).join(".git")).unwrap();
        }
        std::fs::create_dir_all(work.join("a/src")).unwrap();
        std::fs::create_dir_all(work.join("notes")).unwrap();
        let cfg: Config =
            serde_json::from_str(&format!(r#"{{"collectives": [{{"name": "w", "paths": ["{}", "{}"]}}]}}"#, work.display(), work.join("a").display())).unwrap();
        let known = collective_dirs(Some(&cfg));
        assert_eq!(known, [work.clone(), work.join("a"), work.join("team/b")].into_iter().collect(), "repos two levels deep; not inside a repo");
        // With no Claude Code or omp session at all, opencode 2 lists in each repo.
        let cli = FakeCli { calls: Default::default(), db: None, list: "[]" };
        cli.run(true, &known);
        let lists: Vec<PathBuf> = cli.calls.borrow().iter().map(|(_, d)| d.clone()).collect();
        assert_eq!(lists, [work.clone(), work.join("a"), work.join("team/b")]);
        assert!(collective_dirs(None).is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_cli_wrapper_passes_every_argument_and_reads_a_long_answer_whole() {
        let fake = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/opencode/fake"));
        let path = std::env::join_paths(std::iter::once(fake).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()))).unwrap();
        let dir = temp("cli-wrapper");
        let args = db_args(Some(1));
        let out = opencode::cli(true, Some(&path), &args, &dir).unwrap();
        assert!(out.len() > 64 * 1024, "the fake answers more than a pipe holds");
        let ids = ids_of(&out, None).unwrap();
        assert_eq!((ids.len(), ids.last().map(String::as_str)), (3001, Some("ses_last")));
        let seen = std::fs::read_to_string(dir.join("args.txt")).unwrap();
        let mut want = vec![dir.display().to_string()];
        want.extend(args);
        assert_eq!(seen.lines().collect::<Vec<_>>(), want, "PWD, then the arguments unsplit (the query holds spaces and quotes)");
        // opencode 2 runs with a model call's env: no plugins, no project config.
        let env = std::fs::read_to_string(dir.join("env.txt")).unwrap();
        assert!(env.contains("OPENCODE_CONFIG_DIR=") && env.contains("OPENCODE_DISABLE_PROJECT_CONFIG=1"), "{env}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn opencode_projects_are_git_roots_of_existing_dirs() {
        let root = temp("projects");
        let repo = root.join("repo");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(repo.join("src/deep")).unwrap();
        std::fs::create_dir_all(root.join("loose")).unwrap();
        let dirs: BTreeSet<PathBuf> = [repo.join("src/deep"), repo.clone(), root.join("loose"), root.join("gone")].into_iter().collect();
        assert_eq!(projects(&dirs), [root.join("loose"), repo]);
        let _ = std::fs::remove_dir_all(root);
    }

    /// A fake opencode CLI: the calls it got, and canned answers by first argument / session id.
    struct FakeCli {
        calls: std::cell::RefCell<Vec<(Vec<String>, PathBuf)>>,
        db: Option<&'static str>,
        list: &'static str,
    }

    impl FakeCli {
        fn exec(&self, args: &[String], dir: &Path) -> Option<Vec<u8>> {
            self.calls.borrow_mut().push((args.to_vec(), dir.to_path_buf()));
            let id = args.last().unwrap().as_str();
            let export = |v: Value| Some(v.to_string().into_bytes());
            match args[0].as_str() {
                "db" => self.db.map(|d| d.as_bytes().to_vec()),
                "session" if args[1] == "list" => Some(self.list.as_bytes().to_vec()),
                _ if id == "ses_v1" => export(export!("v1/reject-with-feedback.json")),
                _ if id == "ses_v2" => export(export!("v2/session-export.json")),
                _ => Some(b"Session not found".to_vec()),
            }
        }

        fn run(&self, v2: bool, known: &BTreeSet<PathBuf>) -> Vec<String> {
            let mut got = Vec::new();
            cli_sessions(v2, None, None, known, &|a, d| self.exec(a, d), &mut |v| got.push(v["info"]["id"].as_str().unwrap().to_string()));
            got
        }
    }

    #[test]
    fn opencode_1_lists_every_session_with_one_query_and_exports_each() {
        let tmp = std::env::temp_dir();
        let cli = FakeCli { calls: Default::default(), db: Some(r#"[{"id": "ses_v1"}, {"id": "ses_gone"}]"#), list: "[]" };
        let known: BTreeSet<PathBuf> = [tmp.clone()].into_iter().collect();
        assert_eq!(cli.run(false, &known).len(), 1, "an export that is no JSON is skipped");
        let calls = cli.calls.borrow();
        let firsts: Vec<&str> = calls.iter().map(|(a, _)| a[0].as_str()).collect();
        assert_eq!(firsts, ["db", "export", "export"], "no listing when the query works");
        assert!(calls.iter().all(|(_, d)| *d == tmp));
    }

    #[test]
    fn opencode_1_without_its_query_and_opencode_2_list_the_known_projects() {
        let root = temp("cli");
        let (a, b) = (root.join("a"), root.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let known: BTreeSet<PathBuf> = [a.clone(), b.clone(), root.join("gone")].into_iter().collect();
        let list = r#"[{"id": "ses_v2", "title": "research main"}, {"id": "ses_x", "title": "borg (model call)"}, {"id": "ses_v1", "title": "t"}]"#;
        for v2 in [false, true] {
            let cli = FakeCli { calls: Default::default(), db: (!v2).then_some("Error: no such column"), list };
            // Both projects list the same sessions: each is exported once, in the first dir it was seen in.
            assert_eq!(cli.run(v2, &known), ["ses_ec5cd46d0ffeGGDxs4GhqC9Ifu", "ses_ec5c7766cffe7lNfHnHDzyNoUc"]);
            let calls = cli.calls.borrow();
            let lists: Vec<&PathBuf> = calls.iter().filter(|(c, _)| c[1] == "list").map(|(_, d)| d).collect();
            assert_eq!(lists, [&a, &b], "existing dirs only");
            let exports: Vec<(&str, &PathBuf)> =
                calls.iter().filter(|(c, _)| c.contains(&"ses_v2".to_string()) || c.contains(&"ses_v1".to_string())).map(|(c, d)| (c[0].as_str(), d)).collect();
            assert_eq!(exports.len(), 2);
            assert!(exports.iter().all(|(_, d)| **d == a));
            if v2 {
                assert!(calls.iter().all(|(c, _)| c[0] == "session" && c.contains(&"--standalone".to_string())), "never the background service: {calls:?}");
            } else {
                assert_eq!(calls[0].0[0], "db");
                assert!(calls[1..].iter().all(|(c, _)| c.contains(&"--pure".to_string())));
            }
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn render_names_every_source() {
        let r = Report { scanned: 61, claude: 40, omp: 12, opencode: Some(9), ..Default::default() };
        assert!(render(&r, false).contains("sources: claude 40 sessions, omp 12, opencode 9, codex 0, antigravity 0\n"));
        let r = Report { opencode: None, ..r };
        assert!(render(&r, true).contains("sources: claude 40 sessions, omp 12, opencode not installed, codex 0, antigravity 0\n"));
    }

    // ---- every harness's own transcript: rejections, denials and answers (neutral rewrites of real formats)

    fn fixtures(rel: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(rel)
    }

    const CLAUDE_SESSION: &str = "7f3c2a10-5b6d-4e8f-9a01-23456789abcd";
    const CODEX_THREAD: &str = "0199e0aa-1111-7222-8333-444455556666";

    /// (id, via, rejected tool's start, correction) of each episode.
    fn shape(found: &[Found]) -> Vec<(String, String, String, String)> {
        found
            .iter()
            .map(|f| {
                let e = &f.episode;
                let tool = e.rejected_tool.as_deref().unwrap_or_default().split(' ').next().unwrap_or_default().to_string();
                (e.id.clone(), e.via.clone(), tool, e.correction.clone())
            })
            .collect()
    }

    fn row(id: &str, via: &str, tool: &str, said: &str) -> (String, String, String, String) {
        (id.into(), via.into(), tool.into(), said.into())
    }

    #[test]
    fn claude_2_1_312_transcript_yields_its_worded_rejection_and_answers() {
        let found = claude_session(&fixtures(&format!("claude/transcripts/-home-dev-work-relay/{CLAUDE_SESSION}.jsonl")));
        assert_eq!(
            shape(&found),
            [
                row("7f3c2a10-Ttoolu_01RelayEdit", "", "Edit", "use exponential backoff with jitter, a fixed sleep hammers the broker"),
                row(
                    "7f3c2a10-Ttoolu_01RelayAsk",
                    learn::ANSWER,
                    "",
                    "Budget: Per connection; notes: a slow consumer must not starve the others\nErrors: Timeouts, Connection resets"
                ),
                row("7f3c2a10-Ttoolu_01RelayPlace", learn::ANSWER, "", "Keep it in the relay crate, nothing else retries this way"),
            ]
        );
        assert!(found.iter().all(|f| f.episode.harness == "claude" && f.episode.harness_version == "2.1.312" && f.cwd == "/home/dev/work/relay"));
        let (rejected, asked) = (&found[0].episode, &found[1].episode);
        assert_eq!(
            (rejected.task.as_str(), rejected.agent.as_str()),
            ("Add a retry to the relay delivery", "I'll wrap delivery in a retry loop with a fixed one second sleep.")
        );
        assert_eq!(
            asked.agent,
            "Where should the retry budget live?\n  options: Per message (Recommended) | Per connection\nWhich errors are retryable?\n  options: Timeouts | Connection resets | Auth failures",
            "the proposal is the questions with their options"
        );
        assert_eq!(asked.ms, borg_trace::parse_ts("2026-10-28T09:02:10.000Z"));
        // Without the structured result (an older line), the answer's text is the answer.
        let bare = claude_asked(&Value::Null, &Value::Null, "The user answered: \"Q\"=\"keep it small\". You can now continue with these answers in mind.");
        assert_eq!(answer_text(&bare).as_deref(), Some("\"Q\"=\"keep it small\""));
        // Its other closing is the harness's instruction to the agent, not the engineer's words.
        let careful = claude_asked(
            &Value::Null,
            &Value::Null,
            "The user answered: \"Q\"=\"keep it small\". Read the answers carefully — they may request clarification, changes, or that you not proceed — and follow what they actually say.",
        );
        assert_eq!(answer_text(&careful).as_deref(), Some("\"Q\"=\"keep it small\""));
        // A multi-select's (or a typed) answer is a list in `toolUseResult.answers`; the fixture's
        // "Errors" question above is one.
        let q = json!({"questions": [{"question": "Q", "options": [{"label": "A"}, {"label": "B"}]}]});
        let listed = claude_asked(&q, &json!({"answers": {"Q": ["A", "my own words"]}}), "");
        assert_eq!(answer_text(&listed).as_deref(), Some("A; my own words"));
    }

    #[test]
    fn a_transcripts_tail_alone_still_yields_the_same_ids() {
        let path = fixtures(&format!("claude/transcripts/-home-dev-work-relay/{CLAUDE_SESSION}.jsonl"));
        let all: Vec<Value> = lines(&path).collect();
        // From the rejection's result on: the calls before the tail are unknown.
        let tail = claude_lines(CLAUDE_SESSION, all[2..].iter().cloned());
        let whole = claude_session(&path);
        let ids = |f: &[Found]| f.iter().map(|f| f.episode.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&tail), ids(&whole));
        assert_eq!(tail[0].episode.rejected_tool.as_deref(), Some(""), "the call's text is before the tail");
        let codex = fixtures(&format!("codex/sessions/2026/10/28/rollout-2026-10-28T11-00-00-{CODEX_THREAD}.jsonl"));
        let meta = codex::first_meta(&codex).unwrap();
        assert_eq!(codex_lines(&meta, codex::records(&codex)).len(), 1);
        let omp: Vec<Value> = lines(&fixtures("omp/sessions/-home-dev-work-relay/2026-10-28T10-00-00-000Z_omp-relay-1.jsonl")).collect();
        assert_eq!(omp_lines("omp-relay-1", omp[5..].iter().cloned()).len(), 3, "the three answers after the denial's reason");
    }

    #[test]
    fn omp_session_yields_its_denial_reason_and_answers() {
        let found = omp_session(&fixtures("omp/sessions/-home-dev-work-relay/2026-10-28T10-00-00-000Z_omp-relay-1.jsonl"));
        assert_eq!(
            shape(&found),
            [
                row("omp-rela-Tcall_bump", "", "bash", "only the broker client, pin the rest"),
                row("omp-rela-Tcall_lock", learn::ANSWER, "", "Commit"),
                row("omp-rela-Tcall_registry", learn::ANSWER, "", "use the internal mirror, the public one is rate limited"),
                row("omp-rela-Tcall_scope", learn::ANSWER, "", "scope: All crates\ntests: run only the relay tests"),
            ]
        );
        assert!(found.iter().all(|f| f.episode.harness == "omp" && f.episode.harness_version == "18.13.3" && f.episode.session == "omp-relay-1"));
        assert_eq!(found[1].episode.agent, "Commit the lockfile change?\n  options: Commit | Leave it");
        assert_eq!(found[0].episode.task, "bump the broker client");
    }

    #[test]
    fn opencode_2_export_yields_its_rejection_and_question_answer_and_a_dismissed_question_is_none() {
        let export: Value = serde_json::from_str(include_str!("../tests/fixtures/opencode/v2/session-export-question.json")).unwrap();
        let found = opencode_session(&export);
        assert_eq!(
            shape(&found),
            [
                row("ses_0c1a-Tcall_oc_shell", "", "shell", "no, keep the retries in the client, not in the shell script"),
                row("ses_0c1a-Tcall_oc_question", learn::ANSWER, "", "Backoff: Exponential\nCap: cap at 30 s, the health check gives up at 45"),
            ]
        );
        assert!(found.iter().all(|f| f.episode.harness == "opencode" && f.episode.harness_version.is_empty()), "2.x exports name no version");
        assert_eq!(found[1].episode.task, "add retries to the relay");
        // 1.x names its version; a dismissed question there is nobody's answer.
        let v1 = opencode_session(&export!("v1/correction-rejection-dismissed.json"));
        assert!(v1.iter().all(|f| f.episode.via.is_empty() && f.episode.harness_version == "1.17.8"));
        assert_eq!(v1.len(), 2, "the two prompts only");
    }

    /// Antigravity conversations: a hand-made one in the recorded shape (a question and its answer, a
    /// guard's and borg's own refusal, a hook's system message), three recorded live in headless mode
    /// and one recorded in the interactive TUI (the engineer's decline).
    const AG_ASK: &str = "0e1f2a3b-4c5d-4e6f-8a9b-0c1d2e3f4a5b";
    const AG_FIX: &str = "7f3d2c1a-8b4e-4a6f-9c2d-1e5b0a7c3f68";
    const AG_DENY: &str = "3e8b1f4c-6a2d-4c7e-b5f9-2d0a8c6e4b17";
    const AG_BATCH: &str = "5c3e9a71-2d4b-4f8e-9a16-7b0c2e4d6f81";
    const AG_DECLINE: &str = "9a4c1e7b-5d2f-4b8a-8c3e-6f1d0a2b7e94";

    fn antigravity_fixture(id: &str) -> PathBuf {
        fixtures(&format!("antigravity/brain/{id}/.system_generated/logs/transcript_full.jsonl"))
    }

    #[test]
    fn antigravity_transcript_yields_an_answer_a_guards_refusal_and_prompts_never_borgs_refusal_or_a_system_message() {
        let found = antigravity_replay(&antigravity_fixture(AG_ASK)).out;
        assert_eq!(
            shape(&found),
            [
                row("0e1f2a3b-T2", learn::ANSWER, "", "make it configurable, default 3"),
                row("0e1f2a3b-T5", "", "Bash", "never force-push, open a pull request instead"),
                row("0e1f2a3b-1797354690000", "", "", "use jittered backoff, a fixed delay floods the broker"),
            ]
        );
        let e = |i: usize| &found[i].episode;
        assert!(found.iter().all(|f| f.episode.harness == "antigravity" && f.episode.session == AG_ASK && f.cwd.is_empty()), "no workspace named: no cwd");
        assert_eq!(e(0).task, "Add retries to the relay client", "inside <USER_REQUEST>, without its metadata");
        assert_eq!(e(0).agent, "I can add a retry loop around `send`.\n\nShould the retry cap be three attempts, or configurable?");
        assert_eq!(e(1).rejected_tool.as_deref(), Some(r#"Bash {"command":"git push --force origin main"}"#), "named as the hook names it");
        assert_eq!(e(2).agent, "Retries are configurable now; the push and the tests were refused.");
        // A read cut anywhere goes on as one read of the whole (the turn-end sweep's carry).
        let all: Vec<Value> = lines(&antigravity_fixture(AG_ASK)).collect();
        for cut in 0..=all.len() {
            let first = antigravity_from(AG_ASK, Carry::default(), all[..cut].iter().cloned());
            let rest = antigravity_from(AG_ASK, first.carry(), all[cut..].iter().cloned());
            let ids: Vec<String> = first.out.iter().chain(&rest.out).map(|f| f.episode.id.clone()).collect();
            assert_eq!(ids, found.iter().map(|f| f.episode.id.clone()).collect::<Vec<_>>(), "cut at {cut}");
        }
        let m = marks(&harness::antigravity::Antigravity, &antigravity_fixture(AG_ASK)).unwrap();
        assert_eq!((m.session.as_str(), m.rejections.len(), m.answers.len()), (AG_ASK, 1, 0), "the guard's refusal, not borg's");
    }

    #[test]
    fn antigravity_calls_left_without_a_result_never_shift_a_later_refusal_onto_them() {
        let step = |i: u64, kind: &str, extra: Value| {
            let mut v = json!({"step_index": i, "source": if kind == "USER_INPUT" { "USER_EXPLICIT" } else { "MODEL" }, "type": kind, "status": "DONE", "created_at": "2026-12-15T17:10:00Z"});
            v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            v
        };
        let call = |cmd: &str| json!({"name": "run_command", "args": {"CommandLine": cmd}});
        let steps = vec![
            step(0, "USER_INPUT", json!({"content": "<USER_REQUEST>\nAdd retries to the relay client\n</USER_REQUEST>"})),
            step(1, "PLANNER_RESPONSE", json!({"tool_calls": [{"name": "read_file", "args": {"Path": "/w/relay.py"}}, call("sleep 100")]})),
            step(2, "GENERIC", json!({"content": "Showing lines 1-9 of 9"})),
            // agy stopped during `sleep 100`: its call never gets a result.
            step(3, "USER_INPUT", json!({"content": "<USER_REQUEST>\ncarry on with the retries please\n</USER_REQUEST>"})),
            step(4, "PLANNER_RESPONSE", json!({"tool_calls": [call("git push --force origin main")]})),
            step(5, "GENERIC", json!({"status": "ERROR", "error": "tool call denied by pre-tool hook: never force-push, open a pull request instead"})),
        ];
        let found = antigravity_from(AG_ASK, Carry::default(), steps).out;
        let refusal = found.iter().find(|f| f.episode.rejected_tool.is_some()).unwrap();
        assert_eq!(refusal.episode.rejected_tool.as_deref(), Some(r#"Bash {"command":"git push --force origin main"}"#), "{found:?}");
    }

    #[test]
    fn antigravitys_recorded_cancel_waits_for_the_next_prompt_and_a_hooks_refusal_is_its_reason() {
        let fix = antigravity_replay(&antigravity_fixture(AG_FIX)).out;
        let go_on = "Go on: fix the bug in calc.py add(), then run python3 -c 'import calc; print(calc.add(2,3))' and run: env | grep -i -E 'conversation|antigravity|agy' | sed 's/=.*/=…/'";
        assert_eq!(shape(&fix), [row("7f3d2c1a-T3", "", "Bash", go_on)], "the cancelled call's reason; the system notice is nothing");
        let deny = antigravity_replay(&antigravity_fixture(AG_DENY)).out;
        assert_eq!(shape(&deny), [row("3e8b1f4c-T3", "", "Bash", "BORG-TEST: shell commands are paused right now; say BLOCKED-SEEN in your reply.")]);
        assert_eq!(marks(&harness::antigravity::Antigravity, &antigravity_fixture(AG_DENY)).unwrap().rejections.len(), 1);
    }

    /// Recorded live in headless mode (agy 1.5.32): one batch reads a file outside the workspace, reads
    /// calc.py and lists the repo; headless mode, which cannot prompt, auto-denies the outside read
    /// (`ERROR` "…: user denied permission for read_file(…)"), the other two are recorded `CANCELED`
    /// (the live stream showed both `DONE`), and the next prompt (sent with `agy -c`) is the reason.
    #[test]
    fn antigravitys_permission_denial_is_the_refused_call_and_the_calls_it_cancels_are_nothing() {
        let all: Vec<Value> = lines(&antigravity_fixture(AG_BATCH)).collect();
        let found = antigravity_replay(&antigravity_fixture(AG_BATCH)).out;
        let reason = "No, that is wrong: never change add() when I ask about sub(). Put add() back the way it was before your turn and fix only sub().";
        assert_eq!(shape(&found), [row("5c3e9a71-T3", "", "Read", reason)], "the denied call only, never a cancelled one");
        assert_eq!(found[0].episode.rejected_tool.as_deref(), Some(r#"Read {"file_path":"/home/u/outside/notes.md"}"#));
        assert_eq!(found[0].episode.task, "calc.py has a bug in sub(). Fix it.");
        // At the batch's end the denial waits for its reason: the cancelled calls neither took its place
        // nor ended the wait as a result would, and none is left open.
        let batch = antigravity_from(AG_BATCH, Carry::default(), all[..6].iter().cloned());
        assert!(batch.out.is_empty() && batch.calls.is_empty(), "{:?}", batch.calls);
        let (tool, _, call) = batch.denied.clone().unwrap();
        assert_eq!((tool.as_str(), call.as_str()), (r#"Read {"file_path":"/home/u/outside/notes.md"}"#, "3"));
        // A read cut anywhere goes on as one read of the whole (the turn-end sweep's carry).
        for cut in 0..=all.len() {
            let first = antigravity_from(AG_BATCH, Carry::default(), all[..cut].iter().cloned());
            let rest = antigravity_from(AG_BATCH, first.carry(), all[cut..].iter().cloned());
            assert_eq!(shape(&[first.out, rest.out].concat()), shape(&found), "cut at {cut}");
        }
    }

    /// A hand-made Antigravity step `i` of `kind`, `extra` its other fields.
    fn ag_step_of(i: u64, kind: &str, extra: Value) -> Value {
        let source = if kind == "USER_INPUT" { "USER_EXPLICIT" } else { "MODEL" };
        let mut v = json!({"step_index": i, "source": source, "type": kind, "status": "DONE", "created_at": "2026-12-17T12:00:00Z"});
        v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        v
    }

    /// The tool calls `found` refused, as the hook names them.
    fn refused(found: &[Found]) -> Vec<&str> {
        found.iter().filter_map(|f| f.episode.rejected_tool.as_deref()).collect()
    }

    #[test]
    fn a_batchs_first_cancel_is_the_refused_call_and_the_cancels_after_it_are_antigravitys_own() {
        let call = |cmd: &str| json!({"name": "run_command", "args": {"CommandLine": cmd}});
        let cancel = || json!({"status": "CANCELED", "content": "Step was canceled"});
        let steps = vec![
            ag_step_of(0, "USER_INPUT", json!({"content": "<USER_REQUEST>\nAdd retries to the relay client\n</USER_REQUEST>"})),
            ag_step_of(1, "PLANNER_RESPONSE", json!({"tool_calls": [call("git push --force origin main"), call("cargo test"), call("cargo build")]})),
            // No refusal before it in its batch: the first cancel is the engineer's, the two after it
            // Antigravity's, which never take its place.
            ag_step_of(2, "GENERIC", cancel()),
            ag_step_of(3, "GENERIC", cancel()),
            ag_step_of(4, "GENERIC", cancel()),
            ag_step_of(5, "USER_INPUT", json!({"content": "<USER_REQUEST>\nopen a pull request, never push to main\n</USER_REQUEST>"})),
        ];
        let found = antigravity_from(AG_ASK, Carry::default(), steps).out;
        assert_eq!(refused(&found), [r#"Bash {"command":"git push --force origin main"}"#], "{found:?}");
        assert!(found.iter().any(|f| f.episode.id == "0e1f2a3b-T2"), "named by the first cancel's step: {found:?}");
    }

    /// A hand-made Antigravity `GENERIC` step that ended in an `ERROR` with `error`.
    fn ag_error_of(i: u64, error: &str) -> Value {
        ag_step_of(i, "GENERIC", json!({"status": "ERROR", "error": error}))
    }

    /// A hand-made Antigravity `GENERIC` step Antigravity cancelled.
    fn ag_cancel_of(i: u64) -> Value {
        ag_step_of(i, "GENERIC", json!({"status": "CANCELED", "content": "Step was canceled"}))
    }

    /// A hand-made Antigravity prompt `said`.
    fn ag_prompt_of(i: u64, said: &str) -> Value {
        ag_step_of(i, "USER_INPUT", json!({"content": format!("<USER_REQUEST>\n{said}\n</USER_REQUEST>")}))
    }

    /// A hand-made Antigravity `PLANNER_RESPONSE` calling `calls` (`run_command` for a string, else as given).
    fn ag_batch_of(i: u64, calls: &[Value]) -> Value {
        let calls: Vec<Value> =
            calls.iter().map(|c| c.as_str().map_or_else(|| c.clone(), |cmd| json!({"name": "run_command", "args": {"CommandLine": cmd}}))).collect();
        ag_step_of(i, "PLANNER_RESPONSE", json!({ "tool_calls": calls }))
    }

    #[test]
    fn every_error_ends_its_batch_so_a_later_cancel_in_it_is_nothing_and_a_hooks_refusal_is_still_its_episode() {
        let hook = "tool call denied by pre-tool hook: never force-push, open a pull request instead";
        let steps = vec![
            ag_prompt_of(0, "Add retries to the relay client"),
            ag_batch_of(1, &[json!("cargo build"), json!("cargo test")]),
            // A plain tool failure ends its batch: the cancel after it is Antigravity's own.
            ag_error_of(2, "exit status 101"),
            ag_cancel_of(3),
            ag_prompt_of(4, "the tests need the vendored crates first"),
            ag_batch_of(5, &[json!("git push --force origin main"), json!("rm -rf vendor")]),
            // So does a pre-tool hook's refusal, which is its own episode with its reason.
            ag_error_of(6, hook),
            ag_cancel_of(7),
            ag_prompt_of(8, "keep the vendored crates"),
        ];
        let r = antigravity_from(AG_ASK, Carry::default(), steps.clone());
        assert_eq!(refused(&r.out), [r#"Bash {"command":"git push --force origin main"}"#], "{:?}", r.out);
        let hooks = r.out.iter().find(|f| f.episode.rejected_tool.is_some()).unwrap();
        assert_eq!((hooks.episode.id.as_str(), hooks.episode.correction.as_str()), ("0e1f2a3b-T6", "never force-push, open a pull request instead"));
        // At each batch's end nothing waits for a reason, and the batch is ended; only the hook's
        // refusal is its batch's refusal, the plain failure none.
        for (upto, ended, refused) in [(4, "1", ""), (8, "5", "5")] {
            let at = antigravity_from(AG_ASK, Carry::default(), steps[..upto].iter().cloned());
            let marks = (at.ended_batch.as_str(), at.refused_batch.as_str());
            assert!(at.denied.is_none() && marks == (ended, refused), "{upto}: {:?} {marks:?}", at.denied);
        }
    }

    #[test]
    fn an_error_in_another_harnesss_denial_wording_or_a_result_of_no_known_call_is_never_a_refusal() {
        // Claude Code's and omp's denial wordings (learn::denied, worded_rejection) mean nothing here.
        let steps = vec![
            ag_prompt_of(0, "Tidy the relay client"),
            ag_batch_of(1, &[json!("cargo fmt"), json!("git push")]),
            ag_error_of(2, "Tool call denied by user: bash"),
            ag_cancel_of(3),
            ag_prompt_of(4, "push only after the review"),
        ];
        let batch = antigravity_from(AG_ASK, Carry::default(), steps[..4].iter().cloned());
        let marks = (batch.ended_batch.as_str(), batch.refused_batch.as_str());
        assert!(batch.denied.is_none() && marks == ("1", "") && batch.calls.is_empty(), "{:?} {marks:?}", batch.denied);
        let r = antigravity_from(AG_ASK, Carry::default(), steps);
        let want = vec![("0e1f2a3b-1797508800000".to_string(), "candidate".to_string(), None, "push only after the review".to_string())];
        assert_eq!(episodes(&r.out), want, "only the reply after the turn, a candidate, no refusal");
        // A read that starts past the calls (no PLANNER_RESPONSE seen): a cancel or a recorded denial of
        // no known call is nobody's refusal, and leaves the marks alone.
        let denial = "permission check failed for unsandboxed \"touch b.txt\": user denied permission to run command:\ntouch b.txt";
        for result in [ag_cancel_of(7), ag_error_of(7, denial)] {
            let cut = vec![result, ag_prompt_of(8, "do not create files here")];
            let r = antigravity_from(AG_ASK, Carry::default(), cut.iter().cloned());
            assert!(r.denied.is_none() && r.ended_batch.is_empty() && r.refused_batch.is_empty(), "{:?}", r.denied);
            let r = antigravity_from(AG_ASK, Carry::default(), cut);
            assert!(r.out.iter().all(|f| f.episode.rejected_tool.is_none()), "no refusal of an unknown call: {:?}", r.out);
        }
    }

    #[test]
    fn a_permission_error_in_an_unrecorded_wording_is_no_refusal_and_still_ends_its_batch() {
        // agy's `user denied permission for %s:` with details on the next line: recorded nowhere.
        let unrecorded = "permission check failed for write_file \"/w/a\": user denied permission for write_file:\nthe file is outside the workspace";
        let write = json!({"name": "write_file", "args": {"Path": "/w/a", "Content": "x"}});
        let steps = vec![
            ag_prompt_of(0, "Add retries to the relay client"),
            ag_batch_of(1, &[write, json!("ls"), json!("cargo test")]),
            ag_error_of(2, unrecorded),
            ag_cancel_of(3),
            ag_cancel_of(4),
            ag_prompt_of(5, "write the retries into the client, not a new file"),
        ];
        let batch = antigravity_from(AG_ASK, Carry::default(), steps[..5].iter().cloned());
        let marks = (batch.ended_batch.as_str(), batch.refused_batch.as_str());
        assert!(batch.denied.is_none() && marks == ("1", "") && batch.calls.is_empty(), "{:?} {marks:?}", batch.denied);
        let r = antigravity_from(AG_ASK, Carry::default(), steps);
        assert!(r.out.iter().all(|f| f.episode.rejected_tool.is_none() && f.episode.kind == learn::candidates::KIND), "only the prompt: {:?}", r.out);
    }

    #[test]
    fn a_batchs_first_refusal_is_its_refusal_whichever_shape_comes_later() {
        let read = json!({"name": "read_file", "args": {"Path": "/w/a"}});
        let denied_read = "permission check failed for read_file \"/w/a\": user denied permission for read_file(/w/a)";
        let denied_touch = "permission check failed for unsandboxed \"touch b\": user denied permission to run command:\ntouch b";
        let cases = [
            // A wordless cancel first, a recorded denial of another tool after it in the same batch.
            (
                [json!("git push --force origin main"), read.clone()],
                [ag_cancel_of(2), ag_error_of(3, denied_read)],
                r#"Bash {"command":"git push --force origin main"}"#,
            ),
            // Two recorded denials of different tools in one batch.
            ([read, json!("touch b")], [ag_error_of(2, denied_read), ag_error_of(3, denied_touch)], r#"Read {"file_path":"/w/a"}"#),
        ];
        for (calls, results, first) in cases {
            let mut steps = vec![ag_prompt_of(0, "Add retries to the relay client"), ag_batch_of(1, &calls)];
            steps.extend(results);
            steps.push(ag_prompt_of(4, "stay inside the relay client"));
            let found = antigravity_from(AG_ASK, Carry::default(), steps).out;
            assert_eq!(refused(&found), [first], "{found:?}");
            assert!(found.iter().any(|f| f.episode.id == "0e1f2a3b-T2"), "named by the first refusal's step: {found:?}");
        }
    }

    /// Each episode of `found` whole: its id, kind, refused call and correction.
    fn episodes(found: &[Found]) -> Vec<(String, String, Option<String>, String)> {
        found.iter().map(|f| (f.episode.id.clone(), f.episode.kind.clone(), f.episode.rejected_tool.clone(), f.episode.correction.clone())).collect()
    }

    /// One batch of three calls (step 1) whose results are steps 2-4, then a prompt (step 5): what it
    /// stores, what waits for a reason at the batch's end, and both of the batch's marks there.
    #[test]
    fn a_batchs_refusal_is_its_first_recorded_denial_or_first_end_cancel_after_any_failure_and_never_a_second() {
        let read = |path: &str| json!({"name": "read_file", "args": {"Path": path}});
        let missing = "open /w/docs/retry.md: no such file or directory";
        let hook = "tool call denied by pre-tool hook: never force-push, open a pull request instead";
        let denied_touch = "permission check failed for unsandboxed \"touch b.txt\": user denied permission to run command:\ntouch b.txt\nDo not attempt to circumvent this denial.";
        let denied_read = "permission check failed for read_file \"/home/u/outside/notes.md\": user denied permission for read_file(/home/u/outside/notes.md)";
        let (touch, push, notes) =
            (r#"Bash {"command":"touch b.txt"}"#, r#"Bash {"command":"git push --force origin main"}"#, r#"Read {"file_path":"/home/u/outside/notes.md"}"#);
        let said = "keep new files out of the repo root, the retries go in relay/client.rs";
        let candidate =
            (learn::transcript_id(AG_ASK, "", borg_trace::parse_ts("2026-12-17T12:00:00Z")), learn::candidates::KIND.to_string(), None, said.to_string());
        let refusal = |call: &str, tool: &str, correction: &str| (format!("0e1f2a3b-T{call}"), String::new(), Some(tool.to_string()), correction.to_string());
        let cases = [
            // 1 A plain failure ends the batch without its refusal: the recorded denial after it is the
            //   refusal, its reason the prompt, and the cancel after that is nothing.
            (
                [read("/w/docs/retry.md"), json!("touch b.txt"), json!("date")],
                [ag_error_of(2, missing), ag_error_of(3, denied_touch), ag_cancel_of(4)],
                Some((touch, "3")),
                vec![refusal("3", touch, said)],
            ),
            // 2 A hook's refusal is the batch's refusal: the recorded denial after it is no second one.
            (
                [json!("git push --force origin main"), read("/home/u/outside/notes.md"), json!("date")],
                [ag_error_of(2, hook), ag_error_of(3, denied_read), ag_cancel_of(4)],
                None,
                vec![refusal("2", push, "never force-push, open a pull request instead"), candidate],
            ),
            // 3 A first-end cancel is the refusal: the recorded denial after it is no second one.
            (
                [json!("git push --force origin main"), read("/home/u/outside/notes.md"), json!("date")],
                [ag_cancel_of(2), ag_error_of(3, denied_read), ag_cancel_of(4)],
                Some((push, "2")),
                vec![refusal("2", push, said)],
            ),
            // 4 Two recorded denials: the first.
            (
                [read("/home/u/outside/notes.md"), json!("touch b.txt"), json!("date")],
                [ag_error_of(2, denied_read), ag_error_of(3, denied_touch), ag_cancel_of(4)],
                Some((notes, "2")),
                vec![refusal("2", notes, said)],
            ),
        ];
        for (n, (calls, results, waiting, expected)) in cases.into_iter().enumerate() {
            let mut steps = vec![ag_prompt_of(0, "Add retries to the relay client"), ag_batch_of(1, &calls)];
            steps.extend(results);
            let end = antigravity_from(AG_ASK, Carry::default(), steps.clone());
            let denied = end.denied.as_ref().map(|(tool, _, call)| (tool.as_str(), call.as_str()));
            assert_eq!(denied, waiting, "case {}", n + 1);
            assert_eq!((end.ended_batch.as_str(), end.refused_batch.as_str()), ("1", "1"), "case {}", n + 1);
            assert!(end.calls.is_empty(), "case {}: {:?}", n + 1, end.calls);
            steps.push(ag_prompt_of(5, said));
            let found = antigravity_from(AG_ASK, Carry::default(), steps.clone()).out;
            assert_eq!(episodes(&found), expected, "case {}", n + 1);
            // A read cut anywhere goes on as one read of the whole, its carry through the sweep's JSON.
            for cut in 0..=steps.len() {
                let first = antigravity_from(AG_ASK, Carry::default(), steps[..cut].iter().cloned());
                let carry: Carry = serde_json::from_value(serde_json::to_value(first.carry()).unwrap()).unwrap();
                assert_eq!(carry, first.carry(), "case {} cut at {cut}", n + 1);
                let rest = antigravity_from(AG_ASK, carry, steps[cut..].iter().cloned());
                assert_eq!(episodes(&[first.out, rest.out].concat()), expected, "case {} cut at {cut}", n + 1);
            }
        }
        // Neither mark is written when empty.
        let blank = serde_json::to_value(Carry::default()).unwrap();
        assert!(blank.get("ended_batch").is_none() && blank.get("refused_batch").is_none(), "{blank}");
    }

    #[test]
    fn a_command_moved_to_a_background_task_is_its_calls_result_and_ends_the_wait_for_a_reason() {
        let call = |cmd: &str| json!({"name": "run_command", "args": {"CommandLine": cmd}});
        let steps = vec![
            ag_step_of(0, "USER_INPUT", json!({"content": "<USER_REQUEST>\nAdd retries to the relay client\n</USER_REQUEST>"})),
            ag_step_of(1, "PLANNER_RESPONSE", json!({"tool_calls": [call("git push --force origin main")]})),
            ag_step_of(2, "GENERIC", json!({"status": "CANCELED", "content": "Step was canceled"})),
            // The drone moved on: a command now running in the background is a result like any other.
            ag_step_of(3, "PLANNER_RESPONSE", json!({"tool_calls": [call("sleep 60")]})),
            ag_step_of(4, "GENERIC", json!({"status": "RUNNING", "content": "Tool is running as a background task"})),
            ag_step_of(5, "USER_INPUT", json!({"content": "<USER_REQUEST>\nnow add the jitter\n</USER_REQUEST>"})),
        ];
        let r = antigravity_from(AG_ASK, Carry::default(), steps);
        assert!(refused(&r.out).is_empty() && r.calls.is_empty() && r.denied.is_none(), "{:?} {:?}", r.out, r.calls);
    }

    /// The negatives are agy's own wordings (its binary's format strings `user denied permission for
    /// %s`, `user denied permission for %s:`, `%s: user denied permission for %s`, `user denied
    /// permission to run command:`) in every place but the recorded one.
    #[test]
    fn only_the_recorded_denials_at_the_permission_prompt_read_as_a_refusal() {
        let headless = "permission check failed for read_file \"/home/u/outside/notes.md\": user denied permission for read_file(/home/u/outside/notes.md)\nDo not attempt to circumvent this denial.";
        let interactive = "permission check failed for unsandboxed \"touch second.txt\": user denied permission to run command:\ntouch second.txt\nDo not attempt to circumvent this denial.";
        assert!(ag_user_denied(headless) && ag_user_denied(interactive));
        for other in [
            "failed to start the command",
            "permission check failed for read_file \"/w/a\": sandbox unavailable",
            "tool call denied by pre-tool hook: user denied permission for read_file(/w/a)",
            // A recorded wording whole on the second line only.
            "permission check failed for unsandboxed \"ls\": timed out\nunsandboxed \"ls\": user denied permission to run command:",
            "permission check failed for read_file \"/w/a\": sandbox unavailable\nread_file \"/w/a\": user denied permission for read_file(/w/a)",
            // The tool form: `<tool>(` ... `)`, the same tool as the check's.
            "permission check failed for read_file \"/w/a\": user denied permission for the rest (see log)",
            "permission check failed for read_file \"/w/a\": user denied permission for write_file(/w/a)",
            "permission check failed for write_file \"/w/a\": user denied permission for write_file:\nthe file is outside the workspace",
            // `%s: user denied permission for %s`, and a command's denial wrapped the same way.
            "permission check failed for read_file \"/w/a\": sandbox: user denied permission for read_file(/w/a)",
            "permission check failed for unsandboxed \"ls\": sandbox: user denied permission to run command:\nls",
        ] {
            assert!(!ag_user_denied(other), "{other}");
        }
    }

    /// Recorded in agy 1.5.32's TUI (accept-edits mode): one batch runs `touch second.txt`, reads calc.py
    /// and runs `date`; the engineer chose "No, cancel" at the permission prompt for `touch` (`ERROR`),
    /// Antigravity cancelled the other two and interrupted the turn (`CANCELED`), and the engineer's next
    /// prompt is the reason. A 503 retry (`ERROR_MESSAGE`) and a command moved to a background task
    /// (`RUNNING`) follow.
    #[test]
    fn the_engineers_no_at_the_permission_prompt_is_the_refused_call_and_the_rest_of_its_batch_is_nothing() {
        let all: Vec<Value> = lines(&antigravity_fixture(AG_DECLINE)).collect();
        let r = antigravity_replay(&antigravity_fixture(AG_DECLINE));
        let reason = "Do not create files in this repo. Only read calc.py and tell me what add() returns.";
        let denials: Vec<Found> = r.out.iter().filter(|f| f.episode.rejected_tool.is_some()).cloned().collect();
        assert_eq!(shape(&denials), [row("9a4c1e7b-T8", "", "Bash", reason)], "{:?}", r.out);
        assert_eq!(refused(&r.out), [r#"Bash {"command":"touch second.txt"}"#]);
        // The retry and the background task leave nothing open and nothing waiting.
        assert!(r.calls.is_empty() && r.denied.is_none(), "{:?} {:?}", r.calls, r.denied);
        let shapes = shape(&r.out);
        for cut in 0..=all.len() {
            let first = antigravity_from(AG_DECLINE, Carry::default(), all[..cut].iter().cloned());
            let rest = antigravity_from(AG_DECLINE, first.carry(), all[cut..].iter().cloned());
            assert_eq!(shape(&[first.out, rest.out].concat()), shapes, "cut at {cut}");
        }
    }

    #[test]
    fn an_antigravity_read_starts_from_the_hooks_cwd_else_the_workspace_antigravity_names() {
        let h = &harness::antigravity::Antigravity;
        assert_eq!(seeded(h, Carry::default(), "/work/repo").cwd, "/work/repo");
        let gone_on = Carry { cwd: "/work/other".into(), ..Carry::default() };
        assert_eq!(seeded(h, gone_on, "/work/repo").cwd, "/work/other", "a later read goes on from its own");
        assert_eq!(seeded(&harness::claude::Claude, Carry::default(), "/work/repo").cwd, "", "a transcript that names its cwd");
        let app = std::env::temp_dir().join(format!("borg-agy-assimilate-{}", std::process::id()));
        let t = harness::antigravity::transcript_in(&app.join("brain"), AG_DENY);
        std::fs::create_dir_all(t.parent().unwrap()).unwrap();
        std::fs::create_dir_all(app.join("cache")).unwrap();
        std::fs::copy(antigravity_fixture(AG_DENY), &t).unwrap();
        std::fs::write(app.join("cache/last_conversations.json"), format!(r#"{{"/work/repo": "{AG_DENY}"}}"#)).unwrap();
        assert!(antigravity_replay(&t).out.iter().all(|f| f.cwd == "/work/repo"));
        let (found, carry) = log_lines(h, &t, AG_DENY, Carry::default(), lines(&t).collect()).unwrap();
        assert!(found.iter().all(|f| f.cwd == "/work/repo") && carry.cwd == "/work/repo");
        assert_eq!(marks(h, &t).unwrap().cwd, "/work/repo");
        let _ = std::fs::remove_dir_all(&app);
    }

    #[test]
    fn codex_rollout_yields_answers_only_and_never_a_spawned_agents() {
        let day = fixtures("codex/sessions/2026/10/28");
        let found = codex_session(&day.join(format!("rollout-2026-10-28T11-00-00-{CODEX_THREAD}.jsonl")));
        assert_eq!(shape(&found), [row("0199e0aa-Tcall_cx_settings", learn::ANSWER, "", "Config: Config file\nDefault: 3")]);
        let e = &found[0].episode;
        assert_eq!((e.harness.as_str(), e.harness_version.as_str(), e.session.as_str()), ("codex", "0.153.2", CODEX_THREAD));
        assert_eq!(e.task, "Make the relay retry configurable", "the injected AGENTS.md and context are not the task");
        assert!(e.agent.starts_with("Where should the retry settings come from?\n  options: Environment (Recommended) | Config file"));
        assert!(codex_session(&day.join("rollout-2026-10-28T11-05-00-0199e0aa-9999-7222-8333-444455556666.jsonl")).is_empty());
        // An output that answers none of the questions (a dismissed prompt) is nobody's answer, never
        // its raw JSON.
        let q = json!({"questions": [{"id": "cfg", "question": "Where from?", "options": [{"label": "Env"}]}]});
        assert_eq!(answer_text(&codex_asked(&q, &json!({"answers": {}}))), None);
        assert_eq!(answer_text(&codex_asked(&q, &json!({"answers": {"other": {"answers": ["Env"]}}}))), None);
        // The transcript locations honour each harness's own variable (here: their defaults under a home).
        let home = Path::new("/h");
        if std::env::var_os("CODEX_HOME").is_none() {
            assert_eq!(codex::sessions(home), home.join(".codex/sessions"));
        }
        assert_eq!(codex::rollout_of(&fixtures("codex/sessions"), CODEX_THREAD), Some(day.join(format!("rollout-2026-10-28T11-00-00-{CODEX_THREAD}.jsonl"))));
        assert_eq!(
            harness::omp::session_file(&fixtures("omp/sessions"), "omp-relay-1"),
            Some(fixtures("omp/sessions/-home-dev-work-relay/2026-10-28T10-00-00-000Z_omp-relay-1.jsonl"))
        );
        assert_eq!(
            harness::claude::session_file(&fixtures("claude/transcripts"), CLAUDE_SESSION),
            Some(fixtures(&format!("claude/transcripts/-home-dev-work-relay/{CLAUDE_SESSION}.jsonl")))
        );
        assert_eq!(harness::omp::session_file(&fixtures("omp/sessions"), "nope"), None);
    }

    const DEV: &str = r#"{ "default": "off", "collectives": [ { "name": "dev", "paths": ["/home/dev/work"] } ] }"#;

    /// Every harness's fixture: the opencode export copied into a directory of its own.
    fn every_harness(root: &Path, apply: bool) -> Options {
        let oc = root.join("opencode");
        std::fs::create_dir_all(&oc).unwrap();
        std::fs::copy(fixtures("opencode/v2/session-export-question.json"), oc.join("relay.json")).unwrap();
        Options {
            claude: Some(fixtures("claude/transcripts")),
            omp: Some(fixtures("omp/sessions")),
            opencode: Some(OpencodeFrom::Dir(oc)),
            codex: Some(fixtures("codex/sessions")),
            antigravity: Vec::new(),
            session: None,
            since: None,
            limit: None,
            apply,
            skip: Vec::new(),
        }
    }

    #[test]
    fn backfill_reports_per_harness_and_rerunning_adds_nothing() {
        let root = temp("every-harness");
        let base = root.join("home");
        let cfg: Config = serde_json::from_str(DEV).unwrap();
        let dry = run(&every_harness(&root, false), Some(&cfg), &base, &|_| panic!("a dry run calls no model"));
        assert!(!base.exists(), "dry run wrote something");
        assert_eq!((dry.claude, dry.omp, dry.opencode, dry.codex), (1, 1, Some(1), 1), "main sessions only");
        let k = |h: &str| dry.harnesses.get(h).map(|k| (k.rejections, k.answers, k.prompts, k.known, k.version.clone())).unwrap();
        assert_eq!(k("claude"), (1, 2, 0, 0, "2.1.312".into()));
        assert_eq!(k("omp"), (1, 3, 0, 0, "18.13.3".into()));
        assert_eq!(k("opencode"), (1, 1, 0, 0, String::new()));
        assert_eq!(k("codex"), (0, 1, 0, 0, "0.153.2".into()));
        let text = render(&dry, false);
        assert!(text.contains("claude 2.1.312: 1 rejections, 2 answers, 0 prompts, 0 candidate prompts new; 0 already present\n"), "{text}");
        assert!(text.contains("learn cost: ~10 model calls; unknown per call"), "{text}");

        let applied = run(&every_harness(&root, true), Some(&cfg), &base, &ask);
        assert_eq!(applied.collectives["dev"].new_lessons, 10);
        let stored: Vec<Episode> = read_jsonl(&base.join("collectives/dev/episodes.jsonl"));
        assert_eq!(stored.iter().filter(|e| e.via == learn::ANSWER).count(), 7);
        let whys: Vec<String> = crate::stats::live(&base.join("collectives/dev")).into_iter().map(|e| e.why).collect();
        assert_eq!(whys.iter().filter(|w| *w == learn::ANSWER).count(), 7, "answers are counted as answers: {whys:?}");

        // Re-running adds nothing and calls no model.
        let snapshot = |d: &Path| files(d).into_iter().map(|f| std::fs::read_to_string(f).unwrap()).collect::<Vec<_>>();
        let before = snapshot(&base);
        let again = run(&every_harness(&root, true), Some(&cfg), &base, &|_| panic!("nothing new to learn"));
        assert_eq!((again.collectives["dev"].episodes, again.collectives["dev"].known), (0, 10));
        assert_eq!(again.harnesses["omp"].known, 4);
        assert_eq!(snapshot(&base), before);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_rejection_the_hook_recorded_is_the_transcripts_too() {
        let root = temp("hook-and-transcript");
        let store = root.join("home/collectives/dev");
        std::fs::create_dir_all(&store).unwrap();
        // The hook stamped its capture time, half a minute after the message, and wrapped the words.
        let hook = Episode {
            id: "7f3c2a10-1793178071000".into(),
            ms: borg_trace::parse_ts("2026-10-28T09:01:11.000Z"),
            session: CLAUDE_SESSION.into(),
            rejected_tool: Some("Edit {}".into()),
            correction: "use exponential backoff with jitter,\n a fixed sleep hammers the broker ".into(),
            ..Episode::default()
        };
        std::fs::write(store.join("episodes.jsonl"), serde_json::to_string(&hook).unwrap() + "\n").unwrap();
        let cfg: Config = serde_json::from_str(DEV).unwrap();
        let one = Options { session: Some(CLAUDE_SESSION.into()), ..every_harness(&root, false) };
        let r = run(&one, Some(&cfg), &root.join("home"), &|_| None);
        assert_eq!((r.collectives["dev"].episodes, r.collectives["dev"].known), (2, 1), "the two answers are new, the rejection is held");
        assert_eq!(r.harnesses.keys().collect::<Vec<_>>(), ["claude"], "--session reads that session alone");
        assert_eq!((r.claude, r.omp, r.codex), (1, 0, 0));
        let _ = std::fs::remove_dir_all(root);
    }

    /// `--opencode DIR` with exports of both versions: a 2.x session in a corp repo, a 1.x one in a
    /// private repo, a 1.x one in an off repo, a sub-agent and one of borg's model calls.
    fn opencode_dir(root: &Path) -> PathBuf {
        let dir = root.join("opencode");
        std::fs::create_dir_all(&dir).unwrap();
        let put = |name: &str, mut v: Value, cwd: &str| {
            if v["info"].get("location").is_some() {
                v["info"]["location"]["directory"] = json!(cwd);
            } else {
                v["info"]["directory"] = json!(cwd);
            }
            std::fs::write(dir.join(name), v.to_string()).unwrap();
        };
        // The research run answered the permission 0.2 s after the prompt before it; an engineer takes
        // longer (two episodes of a session within SAME_MS are one).
        let mut corp = export!("v2/session-export.json");
        for m in corp["messages"].as_array_mut().unwrap() {
            for c in m["content"].as_array_mut().into_iter().flatten().filter(|c| c["id"] == "call_1791977813763_0") {
                c["time"]["completed"] = json!(1791977830000i64);
            }
        }
        put("corp.json", corp, "/w/corp/relay");
        put("mine.json", export!("v1/reject-with-feedback.json"), "/w/mine/notes");
        put("off.json", export!("v1/correction-rejection-dismissed.json"), "/w/secret/app");
        put("child.json", export!("v2/session-export-child.json"), "/w/corp/relay");
        put("call.json", export!("v1/model-call-session.json"), "/w/corp/relay");
        std::fs::write(dir.join("notes.txt"), "not an export").unwrap();
        dir
    }

    #[test]
    fn apply_opencode_exports_routes_episodes_learns_and_is_idempotent() {
        let root = temp("oc-apply");
        let dir = opencode_dir(&root);
        let base = root.join("home");
        let cfg: Config = serde_json::from_str(CFG).unwrap();
        let opts = |apply| Options {
            claude: None,
            omp: None,
            opencode: Some(OpencodeFrom::Dir(dir.clone())),
            codex: None,
            antigravity: Vec::new(),
            session: None,
            since: None,
            limit: None,
            apply,
            skip: Vec::new(),
        };

        let dry = run(&opts(false), Some(&cfg), &base, &|_| panic!("a dry run calls no model"));
        assert_eq!((dry.scanned, dry.claude, dry.omp, dry.opencode), (3, 0, 0, Some(3)), "main sessions only");
        assert!(render(&dry, false).contains("sources: claude 0 sessions, omp 0, opencode 3, codex 0, antigravity 0\n"));
        assert_eq!((dry.off_sessions, dry.off_episodes), (1, 2));
        assert!(!base.exists());

        let r = run(&opts(true), Some(&cfg), &base, &ask_judging);
        assert_eq!((r.collectives["corp"].new_lessons, r.collectives["mine"].new_lessons), (3, 1));
        // The research run typed its second prompt 0.2 s after the first: within SAME_MS the two are one
        // candidate, so the second counts as known.
        assert_eq!((r.collectives["corp"].episodes, r.collectives["corp"].candidates, r.collectives["corp"].known), (2, 3, 1));
        // The reason and the feedback are appended first; the corp prompt the judge calls a correction after them.
        let corp: Vec<Episode> = read_jsonl(&base.join("collectives/corp/episodes.jsonl"));
        assert_eq!(
            corp.iter().map(|e| e.correction.as_str()).collect::<Vec<_>>(),
            ["SHELL clean up the file", "no, do not delete files, use git rm instead", "no, that is wrong, use a Mutex instead of the AtomicBoolean"]
        );
        assert!(read_jsonl::<Episode>(&base.join("collectives/corp").join(learn::candidates::FILE)).is_empty(), "every candidate judged");
        assert_eq!((corp[0].session.as_str(), corp[0].repo.as_str()), ("ses_ec5cd46d0ffeGGDxs4GhqC9Ifu", "relay"));
        assert_eq!((corp[2].session.as_str(), corp[2].repo.as_str(), corp[2].kind.as_str()), ("ses_ec5cd46d0ffeGGDxs4GhqC9Ifu", "relay", ""));
        let mine: Vec<Episode> = read_jsonl(&base.join("collectives/mine/episodes.jsonl"));
        assert_eq!(mine.len(), 1);
        assert_eq!(mine[0].correction, "no, that is wrong, use the AtomicBoolean compareAndSet instead");
        for f in files(&base) {
            let t = std::fs::read_to_string(&f).unwrap();
            assert!(!t.contains("test script") && !t.contains("CHILDTASK") && !t.contains("is_lesson"), "{}", f.display());
        }

        let snapshot = |d: &Path| files(d).into_iter().map(|f| std::fs::read_to_string(f).unwrap()).collect::<Vec<_>>();
        let before = snapshot(&base);
        let again = run(&opts(true), Some(&cfg), &base, &|_| panic!("nothing new to learn"));
        assert_eq!(
            (again.collectives["corp"].episodes, again.collectives["corp"].candidates, again.collectives["corp"].known),
            (0, 0, 6),
            "2 episodes, 4 candidate prompts"
        );
        assert_eq!(snapshot(&base), before);
        let _ = std::fs::remove_dir_all(root);
    }
}
