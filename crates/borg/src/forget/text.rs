//! What `borg memory forget --text` searches, and how a phrase matches (forget.rs module doc "By
//! text"): an allowlist of the text fields of each file borg writes, and the phrase as a matcher.
//!
//! **The allowlist.** Each file the search reads has a [`Searched`]: its lines are JSON of one
//! [`Shape`] (the [`Field`]s that hold text, by path, and what a hit does to the line, [`Act`]: whose
//! id it erases, `Erase`, or whether the line goes or loses the members holding it), plain text
//! (`Lines`: every line but a hook's marker of ids), or none of it is searched (`None`: bookkeeping
//! alone). A JSON line is matched by decoding only its listed
//! fields, borrowed (`Members`, raw values, `Text`): ids, names, repos, sessions, paths, hashes, keys,
//! numbers and every field not listed are never read as text, and a field added to a writer later is
//! not searched until it is listed here. A line that does not parse as JSON (torn by a crash or a full
//! disk, or not UTF-8), which no reader reads, is matched whole as plain text.
//!
//! **The phrase** ([`Phrase`]) is matched whole, in any case (Unicode simple case folding, ASCII
//! included: the regex crate's `(?i)`), at a word boundary at both ends (no letter, digit or `_` glued
//! to its first or last character, where that character is one), and the whitespace between two of its
//! words matches any run of whitespace or control characters. A decoded field is matched as it is
//! (`found_in`). A plain-text line is matched as it stands, and also as a JSON string inside it holds
//! the phrase (a `.denied` file holds a tool call's input as JSON): a quote or backslash escaped, a
//! gap as `\n`, `\t` or `\u0001`, and an escape before the phrase counting as its boundary. A `\u`
//! escape of a non-ASCII character, which `serde_json` never writes, is not matched. Text a writer cut
//! through the phrase holds no whole phrase and is not matched: no guess is made about a cut text.
//!
//! **Plain-text lines** ([`Phrase::lines`]) are matched over the whole file, so a phrase typed across
//! lines is found: a line holds it when the phrase's own bytes touch it, never by the boundary before
//! it (the end of the line above). A hook's marker of ids is no text: the file is cut at each marker
//! into runs of text lines, and a match never reaches into a marker, so no marker is taken, nor a line
//! a match through one would take.

use std::path::Path;

use serde_json::value::RawValue;

use crate::facts::FxSet;
use crate::jsonl::{Members, Text};

/// Whose own a line is, when a hit erases its id (`Act::Erase`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Owner {
    Lesson,
    Episode,
    Constraint,
}

impl Owner {
    /// What the dry run calls the ids (forget.rs `Hit::of`).
    pub(super) const fn label(self) -> &'static str {
        match self {
            Owner::Lesson => "lesson",
            Owner::Episode => "episode",
            Owner::Constraint => "constraint",
        }
    }
}

/// What a hit does to a line of a [`Shape`] (module doc). The table decides which lines' ids a hit
/// erases (`Erase`, forget.rs `search`) and whether a state file's line loses members or goes
/// (`Clear`, forget.rs `judge`); every other rule's effect is checked against it by the test
/// `every_searched_file_does_what_its_shape_says` (forget.rs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Act {
    /// The line is its owner's own: the owner's id (its `id` member) is erased by the erase's id
    /// rules, every version and what it reaches, and the line goes with it.
    Erase(Owner),
    /// The line goes: it is a copy or carrier of text with no id the erase rules know (a message, a
    /// queen question, a reasoning excerpt, a cue, a quarantined line).
    Drop,
    /// The line stays for its ids and counts; each top-level member whose fields hold the phrase is
    /// emptied (`Field::empty`).
    Clear,
    /// The file is deleted whole (a derived plan, rebuilt on demand).
    Delete,
}

/// What an emptied member becomes (`Act::Clear`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Empty {
    /// `""`.
    Str,
    /// `null`.
    Null,
    /// `{}`: an object whose fields all default.
    Object,
    /// An array of strings with each entry holding the phrase made `""`, so the others keep their
    /// index (an outcome's `reasons` and `whys`, aligned with its `lessons`).
    Entries,
    /// An array of strings without the entries holding the phrase (an outcome's `moves`, aligned with
    /// nothing).
    Without,
}

/// One text field: its path from the line's top (an object key, `*` for each array item, a number for
/// one item, `**` for every string at any depth below), the line kinds it is text in (its `kind`
/// member; any when empty), and what `Act::Clear` makes of its top-level member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Field {
    pub path: &'static [&'static str],
    pub kinds: &'static [&'static str],
    pub empty: Empty,
}

/// A field that is text in every line of its file, emptied to `""`.
const fn f(path: &'static [&'static str]) -> Field {
    Field { path, kinds: &[], empty: Empty::Str }
}

/// A field emptied to `empty`.
const fn fe(path: &'static [&'static str], empty: Empty) -> Field {
    Field { path, kinds: &[], empty }
}

/// The line shape of a file the search reads as JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Shape {
    /// The files of this shape, as the dry run lists what was searched.
    pub files: &'static str,
    pub fields: &'static [Field],
    pub act: Act,
}

impl Shape {
    /// Whose id a hit on a line of this shape erases (`Act::Erase`); None when a hit erases no id.
    pub(super) const fn erases(&self) -> Option<Owner> {
        match self.act {
            Act::Erase(o) => Some(o),
            _ => None,
        }
    }

    /// What `Act::Clear` makes of the top-level member `key`: its first listed field's `empty`.
    pub(super) fn empty_of(&self, key: &str) -> Empty {
        self.fields.iter().find(|f| f.path.first() == Some(&key)).map_or(Empty::Str, |f| f.empty)
    }
}

/// How the search reads a file (module doc).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Searched {
    /// Bookkeeping alone: never searched.
    None,
    /// Plain text: every line but a hook's marker of ids (forget.rs `id_marker`), and across lines.
    Lines,
    /// JSON lines of a shape.
    Json(&'static Shape),
}

/// Lessons (learn.rs `Lesson`, a queen answer's lesson with its `decision_question`, a tombstone) and
/// their copies. `scope` (the systems, repos or services the model named for a lesson) is text: a
/// customer's name may stand there. `history` keeps older wordings as free JSON: every string in it.
pub(super) const LESSON: Shape = Shape {
    files: "lessons.jsonl, personal.jsonl",
    fields: &[
        f(&["question"]),
        f(&["situations", "*"]),
        f(&["consequence"]),
        f(&["history", "**"]),
        f(&["overrides"]),
        f(&["facets", "*"]),
        f(&["scope", "*"]),
        f(&["decision_question"]),
    ],
    act: Act::Erase(Owner::Lesson),
};

/// Episodes and candidates (learn.rs `Episode`, with a regret's or review finding's text).
pub(super) const EPISODE: Shape = Shape {
    files: "episodes.jsonl, candidates.jsonl",
    fields: &[
        f(&["task"]),
        f(&["agent"]),
        f(&["correction"]),
        f(&["rejected_tool"]),
        f(&["regret", "decision_task"]),
        f(&["regret", "decision_proposal"]),
        f(&["regret", "fix_subject"]),
        f(&["regret", "diff"]),
        f(&["regret", "fix_why"]),
    ],
    act: Act::Erase(Owner::Episode),
};

/// Constraints (veto.rs `ratify`).
pub(super) const CONSTRAINT: Shape = Shape { files: "constraints.jsonl", fields: &[f(&["text"])], act: Act::Erase(Owner::Constraint) };

/// Reasoning excerpts (notes.rs `Excerpt`) and link records (notes/links.rs `Link`).
pub(super) const EXCERPTS: Shape = Shape {
    files: "reasoning.jsonl",
    fields: &[
        f(&["task"]),
        f(&["proposal"]),
        f(&["fixed_by", "*", "task"]),
        f(&["fixes", "*", "task"]),
        f(&["decision", "task"]),
        f(&["decision", "subject"]),
        f(&["fixed", "task"]),
        f(&["fixed", "subject"]),
    ],
    act: Act::Drop,
};

/// A lesson's cues (cues.rs): derived from the lesson, filled again from it.
pub(super) const CUES: Shape = Shape { files: "cues.jsonl", fields: &[f(&["cues", "*", "text"])], act: Act::Drop };

/// A lesson's rewordings (variants.rs `Line`): derived from the lesson, asked again from it. The chosen
/// wording on top and every candidate scored.
pub(super) const VARIANTS: Shape = Shape {
    files: "variants.jsonl",
    fields: &[
        f(&["question"]),
        f(&["facets", "*"]),
        f(&["consequence"]),
        f(&["why"]),
        f(&["candidates", "*", "question"]),
        f(&["candidates", "*", "facets", "*"]),
        f(&["candidates", "*", "consequence"]),
        f(&["candidates", "*", "why"]),
    ],
    act: Act::Drop,
};

/// The outcome log (outcome.rs `Outcome`): the judge's reasons and the check's whys, aligned with
/// `lessons`, and the check's design moves.
pub(super) const OUTCOMES: Shape = Shape {
    files: "outcomes.jsonl",
    fields: &[fe(&["reasons", "*"], Empty::Entries), fe(&["whys", "*"], Empty::Entries), fe(&["moves", "*"], Empty::Without)],
    act: Act::Clear,
};

/// Messages (msg.rs), a hand-off line's event among them.
pub(super) const MESSAGES: Shape =
    Shape { files: "messages.jsonl", fields: &[f(&["text"]), f(&["event", "note"]), f(&["event", "brief_head"]), f(&["event", "why"])], act: Act::Drop };

/// Absorbs (absorb.rs): the note of where an outside store holds a lesson. `null`: the lesson stays
/// absorbed.
pub(super) const ABSORBS: Shape = Shape { files: "absorbed.jsonl", fields: &[fe(&["note"], Empty::Null)], act: Act::Clear };

/// The queen's questions (queen.rs `Entry`), a 0.3.0 hive task's payload among them.
pub(super) const QUEUE: Shape = Shape {
    files: "queen/queue.jsonl",
    fields: &[f(&["question"]), f(&["options", "*"]), f(&["default"]), f(&["evidence", "*"]), f(&["answer"]), f(&["dismissed"]), f(&["payload", "**"])],
    act: Act::Drop,
};

/// A 0.3.0 signed steering directive (steer.rs).
pub(super) const DIRECTIVES: Shape = Shape { files: "steer/inbox.jsonl, mesh/directives.jsonl", fields: &[f(&["text"])], act: Act::Drop };

/// Statistics events (stats.rs `Event`): the text, and the `why` of the two kinds that hold an
/// engineer's or reviewer's words there (every other kind's `why` is a fixed word the rollups fold).
pub(super) const STATS: Shape = Shape {
    files: "stats/events.jsonl, stats/backfill.jsonl",
    fields: &[f(&["text"]), Field { path: &["why"], kinds: &[crate::stats::QUEEN_DISMISSED, crate::stats::REVIEW_FINDING], empty: Empty::Str }],
    act: Act::Clear,
};

/// A session's presence record (presence.rs).
pub(super) const PRESENCE: Shape = Shape { files: "presence/<session>.json", fields: &[f(&["prompt"])], act: Act::Clear };

/// The hand-off log, the members' hand-off events and each hand-off's operation logs (handoff/log.rs
/// `Event`, handoff/wal.rs `Entry`): an offer's note and brief head, an abort's or an ended
/// operation's why.
pub(super) const HANDOFFS: Shape = Shape {
    files: "handoffs.jsonl, handoff/mesh.jsonl, handoff/<id>.wal, handoff/<id>.<n>.done",
    fields: &[f(&["note"]), f(&["brief_head"]), f(&["why"])],
    act: Act::Clear,
};

/// The refusals of fenced sessions (handoff/fence.rs `Fence`).
pub(super) const FENCES: Shape = Shape { files: "handoff/fences.jsonl", fields: &[f(&["say"])], act: Act::Clear };

/// A session's transcript carry-over (sweep.rs `Swept`, assimilate.rs `Carry`): emptied whole.
pub(super) const SWEPT: Shape = Shape {
    files: "state/<session>.swept",
    fields: &[
        fe(&["carry", "task", "0"], Empty::Object),
        fe(&["carry", "said", "0"], Empty::Object),
        fe(&["carry", "denied", "0"], Empty::Object),
        fe(&["carry", "calls", "*", "1", "**"], Empty::Object),
    ],
    act: Act::Clear,
};

/// A detached check's turn (check_async.rs `Job`).
pub(super) const JOB: Shape = Shape { files: "state/<session>.job.*", fields: &[f(&["message"]), f(&["proposal"]), f(&["scope"])], act: Act::Clear };

/// `borg reach`'s plan (reach.rs `Verdict`, a pretty-printed array).
pub(super) const REACH_PLAN: Shape = Shape { files: "reach-plan.json", fields: &[f(&["*", "question"]), f(&["*", "why"])], act: Act::Delete };

/// The mesh's quarantine (borg-mesh origin.rs): refused synced lines as they were, of every synced log
/// with text (a lesson, a constraint, a message or hand-off line, an absorb, a reasoning excerpt or
/// link record). A line's shape is not marked, so the fields of all of them: no field one of them
/// holds text in is bookkeeping in another.
pub(super) const QUARANTINE: Shape = Shape {
    files: "mesh/quarantine.jsonl",
    fields: &[
        f(&["question"]),
        f(&["situations", "*"]),
        f(&["consequence"]),
        f(&["history", "**"]),
        f(&["overrides"]),
        f(&["facets", "*"]),
        f(&["scope", "*"]),
        f(&["decision_question"]),
        f(&["text"]),
        f(&["event", "note"]),
        f(&["event", "brief_head"]),
        f(&["event", "why"]),
        f(&["note"]),
        f(&["task"]),
        f(&["proposal"]),
        f(&["fixed_by", "*", "task"]),
        f(&["fixes", "*", "task"]),
        f(&["decision", "task"]),
        f(&["decision", "subject"]),
        f(&["fixed", "task"]),
        f(&["fixed", "subject"]),
    ],
    act: Act::Drop,
};

/// Every shape, as the dry run lists what was searched (`searched_line`).
pub(super) const SHAPES: [&Shape; 19] = [
    &LESSON,
    &EPISODE,
    &CONSTRAINT,
    &EXCERPTS,
    &CUES,
    &VARIANTS,
    &OUTCOMES,
    &MESSAGES,
    &ABSORBS,
    &QUEUE,
    &DIRECTIVES,
    &STATS,
    &PRESENCE,
    &HANDOFFS,
    &FENCES,
    &SWEPT,
    &JOB,
    &REACH_PLAN,
    &QUARANTINE,
];

/// The state files of plain text, by what follows the session in their name (forget.rs `state_kind`):
/// the context of prompts and touches (`ctx`), the prompts, the latest prompt, the task, the drone's
/// proposal, a refused call, where it worked, the turn's tool calls, the edits and their markers, and
/// the files of older borgs no writer makes now. Sorted. Every other state file but the swept carry and
/// a check's jobs (`state_text`) is bookkeeping: working marks, test runs, the session's start, the
/// paths it wrote, checks, queues, costs.
pub(super) const STATE_LINES: [&str; 15] = [
    "ctx",
    "denied",
    "edits",
    "first-task",
    "hive-leave",
    "hive-plan",
    "hive-waiter",
    "lastprompt",
    "live.mark",
    "live.n",
    "prompts",
    "proposal",
    "task",
    "turn",
    "where",
];

/// How the search reads a state file of kind `kind` (what follows the session in its name).
pub(super) fn state_text(kind: &str) -> Searched {
    if STATE_LINES.binary_search(&kind).is_ok() {
        Searched::Lines
    } else if kind == "swept" || kind == "swept.tmp" {
        Searched::Json(&SWEPT)
    } else if kind.starts_with("job.") {
        Searched::Json(&JOB)
    } else {
        Searched::None
    }
}

/// The out-of-reach line of the dry run that says what was searched: each file and its fields, from
/// the table itself, then the plain-text files.
pub(super) fn searched_line() -> String {
    let mut out = String::from(" these fields alone (decoded; never an id, name, repo, session, path, hash, key, number or field not listed):");
    let mut seen: Vec<&str> = Vec::new();
    for s in SHAPES {
        if seen.contains(&s.files) {
            continue;
        }
        seen.push(s.files);
        let fields: Vec<String> = s.fields.iter().map(shown).collect();
        out.push_str(&format!(" {} ({});", s.files, fields.join(", ")));
    }
    out.push_str(&format!(
        " and every line of the plain-text state files ({}, but a hook's marker of ids) and of a codex waiter's wake log",
        STATE_LINES.join(", ")
    ));
    out
}

/// A field as the dry run names it: `situations[]`, `history (every string)`, `why (queen_dismissed)`.
fn shown(field: &Field) -> String {
    let mut s = String::new();
    for seg in field.path {
        match *seg {
            "*" => s.push_str("[]"),
            "**" => s.push_str(" (every string)"),
            n if n.bytes().all(|b| b.is_ascii_digit()) => {
                s.push('[');
                s.push_str(n);
                s.push(']');
            }
            key => {
                if !s.is_empty() {
                    s.push('.');
                }
                s.push_str(key);
            }
        }
    }
    if !field.kinds.is_empty() {
        s.push_str(&format!(" (kind {})", field.kinds.join(", ")));
    }
    s
}

/// The phrase of `borg memory forget --text` (module doc). It is written nowhere: no record, file or
/// log holds it, and its `Debug` shows none of it.
#[derive(Clone)]
pub struct Phrase {
    /// The phrase in a decoded string: whole, at word boundaries.
    exact: regex::bytes::Regex,
    /// The phrase in plain text, as it stands or JSON-escaped, at word boundaries. The boundary before
    /// it may take a byte (a non-word character, a JSON escape): the phrase's own bytes are capture 1
    /// (`lines`), so that byte, the end of the line before, never counts as part of it.
    raw: regex::bytes::Regex,
    /// The phrase anywhere, as it stands or JSON-escaped, no boundary asked: a superset of `exact` on a
    /// JSON line's bytes (only a line it matches is parsed), and what counts as showing the phrase (an
    /// id, an engineer, a line of output).
    part: regex::bytes::Regex,
}

impl std::fmt::Debug for Phrase {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Phrase(..)")
    }
}

/// What stands between two words of the phrase in a decoded string: a run of whitespace or control
/// characters (msg.rs `flat` makes a control character a space, stats.rs `excerpt` collapses a run).
const GAP: &str = r"[\s\p{Cc}]+";
/// The same in a JSON string's raw bytes: also as `serde_json` escapes them (`\n`, `\t`, `\u0001`).
const GAP_RAW: &str = r"(?:[\s\p{Cc}]|\\[bfnrt]|\\u00[01][0-9a-fA-F])+";
/// What precedes the phrase in raw bytes when it begins with a word character: the start, a non-word
/// character, or a JSON escape (whose last character is a letter or digit).
const START_RAW: &str = r"(?:\A|\W|\\[bfnrt]|\\u[0-9a-fA-F]{4})";

/// Whether `c` separates the phrase's words (`GAP`).
fn gap(c: char) -> bool {
    c.is_whitespace() || c.is_control()
}

/// Whether `c` is a word character for a boundary (`\b`): a letter, a digit or `_`.
fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Where a stored line holds the phrase (`Phrase::held`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Held {
    /// Nowhere the allowlist lists.
    No,
    /// In these top-level members of a JSON line (their listed fields), each once.
    Members(Vec<&'static str>),
    /// In a line read whole: plain text, or a JSON line that does not parse.
    Whole,
}

impl Held {
    /// Whether the line holds it at all.
    pub(super) fn any(&self) -> bool {
        !matches!(self, Held::No)
    }
}

impl Phrase {
    /// `text` without its leading and trailing whitespace, as three matchers (module doc). The regex
    /// crate searches each in one pass: O(bytes) per string or line.
    ///
    /// # Errors
    /// [`PhraseError::Empty`] when `text` is only whitespace or control characters;
    /// [`PhraseError::TooLong`] when a matcher exceeds the regex crate's size limit.
    pub fn new(text: &str) -> Result<Phrase, PhraseError> {
        let words: Vec<&str> = text.split(gap).filter(|w| !w.is_empty()).collect();
        let (Some(first), Some(last)) = (words.first(), words.last()) else { return Err(PhraseError::Empty) };
        let mut exact = String::new();
        let mut part = String::new();
        for (i, w) in words.iter().enumerate() {
            if i > 0 {
                exact.push_str(GAP);
                part.push_str(GAP_RAW);
            }
            exact.push_str(&regex::escape(w));
            // As it stands, or as a JSON string holds it (a quote or backslash escaped).
            let json = serde_json::to_string(w).map_err(|_| PhraseError::TooLong)?;
            part.push_str("(?:");
            part.push_str(&regex::escape(w));
            if let Some(body) = json.get(1..json.len().saturating_sub(1)).filter(|body| body != w) {
                part.push('|');
                part.push_str(&regex::escape(body));
            }
            part.push(')');
        }
        let starts = first.chars().next().is_some_and(word_char);
        let ends = last.chars().next_back().is_some_and(word_char);
        let bounded = |body: &str, start: &str| format!("{}{body}{}", if starts { start } else { "" }, if ends { r"\b" } else { "" });
        // The errors name no pattern: its text would be the phrase's.
        let build = |p: &str| regex::bytes::RegexBuilder::new(p).case_insensitive(true).build().map_err(|_| PhraseError::TooLong);
        Ok(Phrase { exact: build(&bounded(&exact, r"\b"))?, raw: build(&bounded(&format!("({part})"), START_RAW))?, part: build(&part)? })
    }

    /// Whether the decoded string `text` holds the phrase, whole, at word boundaries.
    #[must_use]
    pub fn found_in(&self, text: &str) -> bool {
        self.exact.is_match(text.as_bytes())
    }

    /// Whether `text` shows the phrase anywhere, glued to other words or not: an id, an engineer, or a
    /// line of output that would show it.
    pub(super) fn part_of(&self, text: &str) -> bool {
        self.part.is_match(text.as_bytes())
    }

    /// Whether `bytes`, read as plain text whole (a JSON line that does not parse, a JSON document),
    /// holds the phrase (module doc).
    fn in_line(&self, bytes: &[u8]) -> bool {
        self.raw.is_match(bytes)
    }

    /// Where the stored line `line` of a file read as `searched` holds the phrase: in a field the
    /// allowlist lists (`Held::Members`); in a JSON line that does not parse, anywhere (`Whole`); in a
    /// plain-text line, as `lines` finds it in a file of that line alone (`Whole`). A JSON line is
    /// parsed only when its bytes hold the phrase somewhere (`part`), and then once (`held_keys`).
    pub(super) fn held_in(&self, searched: Searched, line: &[u8]) -> Held {
        let whole = |found: bool| if found { Held::Whole } else { Held::No };
        match searched {
            Searched::None => Held::No,
            Searched::Lines => whole(!self.lines(line).is_empty()),
            Searched::Json(_) if !self.part.is_match(line) => Held::No,
            Searched::Json(shape) => match std::str::from_utf8(line).ok().and_then(|t| self.held_keys(shape, t)) {
                Some(keys) if keys.is_empty() => Held::No,
                Some(keys) => Held::Members(keys),
                None => whole(self.in_line(line)),
            },
        }
    }

    /// Whether the stored line `line` of a file read as `searched` holds the phrase (`held_in`).
    pub(super) fn held(&self, searched: Searched, line: &[u8]) -> bool {
        self.held_in(searched, line).any()
    }

    /// The top-level members of the JSON object `line` whose listed fields (of `shape`) hold the
    /// phrase, each once, in the line's order; None when `line` is no JSON object. One parse of the
    /// line's members, borrowed; each member's fields decoded together (`at`), every nested value once.
    pub(super) fn held_keys(&self, shape: &Shape, line: &str) -> Option<Vec<&'static str>> {
        let m: Members = serde_json::from_str(line).ok()?;
        let kind = m.0.iter().find(|(k, _)| &**k == "kind").and_then(|(_, v)| serde_json::from_str::<Text>(v.get()).ok());
        let mut out: Vec<&'static str> = Vec::new();
        let mut paths: Vec<&[&str]> = Vec::new();
        for (k, v) in &m.0 {
            let Some(top) = shape.fields.iter().find_map(|f| f.path.first().copied().filter(|t| *t == &**k)) else { continue };
            if out.contains(&top) {
                continue;
            }
            paths.clear();
            for field in shape.fields {
                let Some((first, rest)) = field.path.split_first() else { continue };
                if *first == top && (field.kinds.is_empty() || kind.as_ref().is_some_and(|t| field.kinds.contains(&&**t))) {
                    paths.push(rest);
                }
            }
            if !paths.is_empty() && self.at(v, &paths) {
                out.push(top);
            }
        }
        Some(out)
    }

    /// Whether the whole JSON document `json` (a file of one value, `reach-plan.json`) holds the phrase
    /// in a field of `shape`; anywhere when it does not parse.
    pub(super) fn in_document(&self, shape: &Shape, json: &str) -> bool {
        if !self.part.is_match(json.as_bytes()) {
            return false;
        }
        match serde_json::from_str::<&RawValue>(json) {
            Ok(root) => self.at(root, &shape.fields.iter().map(|f| f.path).collect::<Vec<_>>()),
            Err(_) => self.in_line(json.as_bytes()),
        }
    }

    /// Whether the raw JSON value `v` holds the phrase at one of `paths` (`Field::path`, below `v`),
    /// decoding only what they reach, each value once: the paths into one array item or member are
    /// followed together.
    fn at(&self, v: &RawValue, paths: &[&[&str]]) -> bool {
        let mut items: Vec<(Option<usize>, &[&str])> = Vec::new();
        let mut members: Vec<(&str, &[&str])> = Vec::new();
        let mut text = false;
        for path in paths {
            match path.split_first() {
                None => text = true,
                Some((&"**", _)) => {
                    if self.anywhere(v) {
                        return true;
                    }
                }
                Some((&"*", rest)) => items.push((None, rest)),
                Some((n, rest)) if n.bytes().all(|b| b.is_ascii_digit()) => {
                    if let Ok(i) = n.parse::<usize>() {
                        items.push((Some(i), rest));
                    }
                }
                Some((key, rest)) => members.push((key, rest)),
            }
        }
        if text && serde_json::from_str::<Text>(v.get()).is_ok_and(|t| self.found_in(&t)) {
            return true;
        }
        let mut below: Vec<&[&str]> = Vec::new();
        if !items.is_empty()
            && let Ok(all) = serde_json::from_str::<Vec<&RawValue>>(v.get())
        {
            for (i, item) in all.iter().enumerate() {
                below.clear();
                below.extend(items.iter().filter(|(at, _)| at.is_none_or(|n| n == i)).map(|(_, rest)| *rest));
                if !below.is_empty() && self.at(item, &below) {
                    return true;
                }
            }
        }
        if !members.is_empty()
            && let Ok(m) = serde_json::from_str::<Members>(v.get())
        {
            for (k, item) in &m.0 {
                below.clear();
                below.extend(members.iter().filter(|(key, _)| *key == &**k).map(|(_, rest)| *rest));
                if !below.is_empty() && self.at(item, &below) {
                    return true;
                }
            }
        }
        false
    }

    /// Whether any string in the raw JSON value `v`, at any depth, holds the phrase (never a key).
    fn anywhere(&self, v: &RawValue) -> bool {
        match v.get().as_bytes().first() {
            Some(b'"') => serde_json::from_str::<Text>(v.get()).is_ok_and(|t| self.found_in(&t)),
            Some(b'[') => serde_json::from_str::<Vec<&RawValue>>(v.get()).is_ok_and(|items| items.iter().any(|i| self.anywhere(i))),
            Some(b'{') => serde_json::from_str::<Members>(v.get()).is_ok_and(|m| m.0.iter().any(|(_, item)| self.anywhere(item))),
            _ => false,
        }
    }

    /// The JSON array of strings `raw` with the entries holding the phrase, or those `also` picks by
    /// index, made `""` (`Empty::Entries`) or left out (`without`, `Empty::Without`); None when none
    /// was.
    ///
    /// # Errors
    /// `raw` is no array of strings (or nulls).
    pub(super) fn entries(&self, raw: &str, without: bool, also: impl Fn(usize) -> bool) -> serde_json::Result<Option<String>> {
        let items: Vec<Option<Text>> = serde_json::from_str(raw)?;
        let gone = |i: usize, t: &Option<Text>| t.as_ref().is_some_and(|t| !t.is_empty() && (also(i) || self.found_in(t)));
        if !items.iter().enumerate().any(|(i, t)| gone(i, t)) {
            return Ok(None);
        }
        let kept: Vec<Option<&str>> =
            items.iter().enumerate().filter(|(i, t)| !without || !gone(*i, t)).map(|(i, t)| if gone(i, t) { Some("") } else { t.as_deref() }).collect();
        serde_json::to_string(&kept).map(Some)
    }

    /// What the top-level member `raw` of a line becomes when emptied (`Empty`), raw JSON; None when an
    /// array to clear holds no entry with the phrase or is no array of strings (`entries`).
    pub(super) fn emptied(&self, empty: Empty, raw: &str) -> Option<String> {
        match empty {
            Empty::Str => Some("\"\"".to_string()),
            Empty::Null => Some("null".to_string()),
            Empty::Object => Some("{}".to_string()),
            Empty::Entries => self.entries(raw, false, |_| false).ok().flatten(),
            Empty::Without => self.entries(raw, true, |_| false).ok().flatten(),
        }
    }

    /// The lines (0-based, as forget.rs `pass` reads them) of the plain text `bytes` that hold the
    /// phrase, whole or in part across a line end (a prompt typed over two lines): each line its own
    /// bytes (capture 1 of `raw`) touch, never the line whose end is the boundary before it. A hook's
    /// marker of ids (forget.rs `id_marker`) is no text: the lines are cut at each marker into runs of
    /// text lines, and the phrase is matched inside a run alone, so no match reaches into a marker or
    /// takes one. One pass over the lines, one search per run: O(bytes).
    pub(super) fn lines(&self, bytes: &[u8]) -> FxSet<usize> {
        let mut out = FxSet::default();
        // The run of text lines open: its first line and its first byte.
        let mut run: Option<(usize, usize)> = None;
        let (mut at, mut n) = (0usize, 0usize);
        while let Some(rest) = bytes.get(at..).filter(|r| !r.is_empty()) {
            let end = memchr::memchr(b'\n', rest).map_or(bytes.len(), |i| at + i);
            let line = bytes.get(at..end).unwrap_or_default();
            if super::id_marker(line.strip_suffix(b"\r").unwrap_or(line)) {
                if let Some((first, from)) = run.take() {
                    self.mark(bytes.get(from..at).unwrap_or_default(), first, &mut out);
                }
            } else if run.is_none() {
                run = Some((n, at));
            }
            at = end + 1;
            n += 1;
        }
        if let Some((first, from)) = run {
            self.mark(bytes.get(from..).unwrap_or_default(), first, &mut out);
        }
        out
    }

    /// Each line of the run of text lines `run`, whose first line is `first`, that the phrase's own
    /// bytes touch, into `out`.
    fn mark(&self, run: &[u8], first: usize, out: &mut FxSet<usize>) {
        let newlines = |from: usize, to: usize| run.get(from..to).map_or(0, |b| memchr::memchr_iter(b'\n', b).count());
        let (mut at, mut line) = (0usize, first);
        for c in self.raw.captures_iter(run) {
            let Some(body) = c.get(1) else { continue };
            line += newlines(at, body.start());
            let ends = newlines(body.start(), body.end());
            out.extend(line..=line + ends);
            line += ends;
            at = body.end();
        }
    }

    /// The lines of the plain-text file `path` that hold the phrase (`lines`). One read of the file; a
    /// missing file holds none.
    ///
    /// # Errors
    /// A file that cannot be read.
    pub(super) fn lines_in(&self, path: &Path) -> std::io::Result<FxSet<usize>> {
        match std::fs::read(path) {
            Ok(bytes) => Ok(self.lines(&bytes)),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::IsADirectory) => Ok(FxSet::default()),
            Err(e) => Err(e),
        }
    }
}

/// Why a phrase is refused (`Phrase::new`). Neither message holds the phrase.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum PhraseError {
    #[error("--text wants a phrase")]
    Empty,
    #[error("the phrase is too long to search for")]
    TooLong,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The phrase matches whole, in any case, at word boundaries, with any whitespace or control
    /// characters between its words; never glued to another word, nor cut.
    #[test]
    fn the_phrase_matches_whole_at_word_boundaries() {
        let p = Phrase::new("Zebra Quartz\n Harbor").unwrap();
        for held in ["Zebra Quartz Harbor", "see zebra QUARTZ harbor.", "(Zebra\nQuartz\u{1}Harbor)", "Zebra\t\tQuartz  Harbor's"] {
            assert!(p.found_in(held), "{held:?}");
        }
        for not in ["xZebra Quartz Harbor", "Zebra Quartz Harbors", "Zebra Quartz", "zebra-quartz-harbor", "Zebra_Quartz Harbor", "Zebra Qua…"] {
            assert!(!p.found_in(not), "{not:?}");
        }
        // A phrase whose edge is no word character needs no boundary there.
        assert!(Phrase::new("--key9").unwrap().found_in("a--key9 b"));
        assert!(!Phrase::new("key9").unwrap().found_in("a--key99"));
    }

    /// In a plain-text line the phrase also matches as a JSON string holds it, an escape before it
    /// counting as its boundary; a `\u` escape of a non-ASCII character is not matched.
    #[test]
    fn a_plain_line_holding_json_is_matched_as_escaped() {
        let p = Phrase::new("Zebra Quartz Harbor").unwrap();
        assert!(p.held(Searched::Lines, br#"Bash {"command":"echo hi\nZebra\nQuartz\u0001Harbor"}"#));
        assert!(!p.held(Searched::Lines, br#"Bash {"command":"echo xZebra Quartz Harbor"}"#));
        assert!(!p.held(Searched::Lines, b"#borg-asked Zebra Quartz Harbor"), "a hook's marker of ids is not text");
        assert!(p.held(Searched::Lines, b"#borg-answer Zebra Quartz Harbor"), "a marker with text is");
        let umlaut = Phrase::new("Ärger").unwrap();
        assert!(umlaut.held(Searched::Lines, "{\"t\":\"ärger\"}".as_bytes()) && !umlaut.held(Searched::Lines, br#"{"t":"\u00c4rger"}"#));
    }

    /// Only the listed fields are read: the phrase in an id, a repo, a session, a field not listed or a
    /// key takes no line; in a listed field at any listed depth it does; a kind-bound field only in its
    /// kind; a line that does not parse anywhere.
    #[test]
    fn only_listed_fields_are_searched() {
        let p = Phrase::new("Zebra Quartz Harbor").unwrap();
        let lesson = |json: serde_json::Value| p.held(Searched::Json(&LESSON), json.to_string().as_bytes());
        assert!(!lesson(serde_json::json!({"id": "Zebra Quartz Harbor", "repo": "Zebra Quartz Harbor", "question": "q", "Zebra Quartz Harbor": 1})));
        assert!(lesson(serde_json::json!({"id": "L1", "history": [{"question": "old", "nested": ["zebra quartz harbor"]}]})));
        assert!(lesson(serde_json::json!({"id": "L1", "scope": ["billing", "Zebra Quartz Harbor"]})));
        assert!(!lesson(serde_json::json!({"id": "L1", "situations": "Zebra Quartz Harbor"})), "situations is a list: a string there is no item");
        let stats = |kind: &str| p.held(Searched::Json(&STATS), serde_json::json!({"kind": kind, "why": "Zebra Quartz Harbor"}).to_string().as_bytes());
        assert!(stats(crate::stats::QUEEN_DISMISSED) && stats(crate::stats::REVIEW_FINDING) && !stats(crate::stats::CORRECTION));
        assert!(p.held(Searched::Json(&LESSON), br#"{"id":"L1","question":"Zebra Quartz Harbor"#), "a torn line, anywhere");
        assert!(!p.held(Searched::None, b"Zebra Quartz Harbor"));
        let job = serde_json::json!({"cwd": "/w/Zebra Quartz Harbor", "message": "m"}).to_string();
        assert!(!p.held(Searched::Json(&JOB), job.as_bytes()));
        let swept = serde_json::json!({"carry": {"cwd": "Zebra Quartz Harbor", "calls": [["c1", {"input": {"cmd": "zebra quartz harbor"}}]]}}).to_string();
        assert_eq!(p.held_keys(&SWEPT, &swept), Some(vec!["carry"]));
    }

    /// An outcome's reasons keep their alignment (an entry made `""`), its moves lose the entries.
    #[test]
    fn entries_are_blanked_or_left_out() {
        let p = Phrase::new("Zebra Quartz Harbor").unwrap();
        let raw = r#"["about zebra quartz harbor","kept"]"#;
        assert_eq!(p.emptied(Empty::Entries, raw).as_deref(), Some(r#"["","kept"]"#));
        assert_eq!(p.emptied(Empty::Without, raw).as_deref(), Some(r#"["kept"]"#));
        assert_eq!(p.emptied(Empty::Entries, r#"["kept"]"#), None);
    }

    /// The state kinds of plain text are sorted (`binary_search`), and each shape's paths are not empty.
    #[test]
    fn the_table_is_well_formed() {
        assert!(STATE_LINES.windows(2).all(|w| w[0] < w[1]), "{STATE_LINES:?}");
        for s in SHAPES {
            assert!(!s.fields.is_empty() && s.fields.iter().all(|f| !f.path.is_empty()), "{}", s.files);
        }
        assert_eq!(state_text("ctx"), Searched::Lines);
        assert_eq!(state_text("job.next"), Searched::Json(&JOB));
        assert_eq!(state_text("head"), Searched::None);
        assert!(searched_line().contains("lessons.jsonl, personal.jsonl (question, situations[], consequence, history (every string)"), "{}", searched_line());
    }

    /// A plain-text file's lines holding the phrase are the lines its own bytes touch: never the line
    /// whose end is the boundary before it (a hook's marker of ids, another prompt), whether it holds the
    /// phrase on one line or across lines; never a hook's marker of ids, nor a line a match through a
    /// marker would take; a whole phrase after a marker is found.
    #[test]
    fn a_plain_text_files_lines_are_those_the_phrase_touches() {
        let p = Phrase::new("Zebra Quartz Harbor").unwrap();
        let lines = |text: &str| {
            let mut v: Vec<usize> = p.lines(text.as_bytes()).into_iter().collect();
            v.sort_unstable();
            v
        };
        assert_eq!(lines("#borg-asked L1 L2\nZebra Quartz Harbor is late\n"), [1], "the marker above stays");
        assert_eq!(lines("an unrelated prompt\nZebra Quartz Harbor is late\n"), [1], "the prompt above stays");
        assert_eq!(lines("an unrelated prompt\r\nZebra Quartz Harbor is late\r\n"), [1]);
        assert_eq!(lines("#borg-asked L1\nZebra Quartz\nHarbor is late\nnext\n"), [1, 2], "across lines, from a line's start");
        assert_eq!(lines("A\nZebra Quartz\nHarbor"), [1, 2]);
        assert_eq!(lines("the plan for Zebra\n  Quartz Harbor\nZebra Quartz Harbor\n"), [0, 1, 2]);
        assert_eq!(lines("Zebra Quartz Harbor\n#borg-asked L1\n"), [0]);
        assert_eq!(lines("#borg-answer Zebra Quartz Harbor\n"), [0], "a marker with text is text");
        assert!(lines("#borg-asked Zebra Quartz Harbor\n").is_empty(), "a hook's marker of ids is not text");
        let ids = Phrase::new("L1 Harbor").unwrap();
        let held: Vec<usize> = ids.lines(b"#borg-asked L1\nHarbor is late\nL1 Harbor\n").into_iter().collect();
        assert_eq!(held, [2], "a match through a marker takes neither line; a whole phrase after it is found");
        let one = Phrase::new("Quartz").unwrap();
        assert_eq!(one.lines(b"a\nquartz\n#borg-asked Quartz\nb quartz").len(), 2);
        assert!(p.lines(b"").is_empty() && p.lines(b"\n\n").is_empty());
        // One line alone is matched as a file of that line (`held`).
        assert!(p.held(Searched::Lines, b"Zebra Quartz Harbor") && !p.held(Searched::Lines, b"#borg-p L1 Zebra Quartz Harbor"));
    }

    /// Every field of a member is followed in one decode of each value it reaches: fields sharing a
    /// parent (`regret.*`, `decision.*`) all match, and their kinds still bind.
    #[test]
    fn fields_sharing_a_parent_match_each() {
        let p = Phrase::new("Zebra Quartz Harbor").unwrap();
        for key in ["decision_task", "decision_proposal", "fix_subject", "diff", "fix_why"] {
            let mut regret = serde_json::json!({"decision_task": "x", "decision_proposal": "x", "fix_subject": "x", "diff": "x", "fix_why": "x", "other": "Zebra Quartz Harbor"});
            assert!(p.held_keys(&EPISODE, &serde_json::json!({"regret": regret}).to_string()).is_some_and(|k| k.is_empty()), "an unlisted field");
            regret[key] = "see Zebra Quartz Harbor".into();
            assert_eq!(p.held_keys(&EPISODE, &serde_json::json!({"regret": regret}).to_string()), Some(vec!["regret"]), "{key}");
        }
        let link = serde_json::json!({"fixed_by": [{"task": "x"}, {"task": "Zebra Quartz Harbor"}], "decision": {"subject": "Zebra Quartz Harbor"}});
        assert_eq!(p.held_keys(&QUARANTINE, &link.to_string()), Some(vec!["fixed_by", "decision"]));
        let swept = serde_json::json!({"carry": {"calls": [["c1", {"a": "x"}], ["Zebra Quartz Harbor", {"a": "x"}]]}});
        assert_eq!(p.held_keys(&SWEPT, &swept.to_string()), Some(vec![]), "a call's id is no text");
    }

    /// The phrase shows in none of its matchers' output: its `Debug` and its errors hold none of it.
    #[test]
    fn the_phrase_shows_nowhere() {
        let p = Phrase::new("  say \"Hi\" to ÄRGER ").unwrap();
        assert!(p.found_in("we SAY \"hi\" TO ärger") && p.part_of(r#"{"t":"we say \"HI\" to Ärger"}"#));
        assert!(!format!("{p:?}").contains("Hi") && !format!("{p:?}").to_lowercase().contains("rger"), "{p:?}");
        assert_eq!(Phrase::new(" \n ").unwrap_err(), PhraseError::Empty);
        assert_eq!(Phrase::new(" \u{1} ").unwrap_err(), PhraseError::Empty);
        assert!(!PhraseError::TooLong.to_string().contains("Hi"));
    }
}
