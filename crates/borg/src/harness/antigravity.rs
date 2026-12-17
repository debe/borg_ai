//! Antigravity (App, CLI `agy`, IDE): native command hooks in the global `~/.gemini/config/hooks.json`,
//! shared by all three, in borg's own group `"borg"` ([`Shape::Grouped`]), each running
//! `<borg> hook antigravity <event>`. Its payloads are camelCase ([`Antigravity::normalise`] makes them
//! canonical) and so are its answers ([`Antigravity::answer`]). There is no session-end event: a
//! session's learning settles in `borg learn`'s idle sweep (sweep.rs `idle`, which the turn end's
//! `.swept` mark makes possible). Everything here was measured on agy 1.5.31 (2026-12-15) unless it
//! says it follows the docs (antigravity.google/docs/hooks) or names agy 1.5.32 (two of the transcript's
//! refusal shapes, below).
//!
//! The canonical event ([`Antigravity::normalise`]):
//! - `conversationId` is `session_id`; a subagent's conversation (its `rootConversationId` another) is
//!   the root's session with the subagent as `agent_id`, and only its tool calls are events (its prompt
//!   is its parent's task, its stop not the turn's end). From the docs: no subagent payload is recorded.
//! - `cwd`, else the first of `workspacePaths`: hooks run with their own cwd in `~/.gemini/config`.
//! - `PreInvocation` fires before every model call of a turn (`invocationNum` 0, 1, 2, ..., not reset
//!   by a Stop's `continue`): only the first is the engineer's prompt (`lastUserInput`); a later one is
//!   no event at all ([`Value::Null`]), so nothing is captured or delivered twice and a message counts
//!   as shown only in the answer that carries it.
//! - `Stop`'s `continuationActive` is `stop_hook_active` (one round of questions per turn), and so is a
//!   `terminationReason` other than `NO_TOOL_CALL` (`USER_CANCELED`, `ERROR`, ... from the docs): a turn
//!   the engineer cancelled or that failed is never continued; its turn-end sweep still runs.
//! - Tool calls `toolCall{name, args}`: `run_command{CommandLine}` is `Bash{command}`,
//!   `edit_file{Path, Target, Replacement}` `Edit{file_path, old_string, new_string}`,
//!   `write_file{Path, Content}` `Write{file_path, content}`, `read_file{Path}` `Read{file_path}`; every
//!   other tool keeps its name and arguments. A pause or a hand-off fence refuses those too (steer.rs,
//!   handoff/fence.rs read their path arguments), but an edit through one (an MCP tool, say) is no edit
//!   borg records. `PostToolUse`'s `result` is `tool_response`, a non-empty `error` `error`; a command
//!   whose `result` says `Command exited with code N.` (N not 0) and that has no `error` gets
//!   `Exit code: N` as its `error`, the words a failed test run is told by (`notes/regress_signals.rs`).
//! - `transcriptPath` is no Claude transcript: it is kept as [`TRANSCRIPT_KEY`] for
//!   [`Harness::session_log`] only. At the first `PreInvocation` and at `Stop` the drone's last text
//!   comes from it ([`last_text`]) as `last_assistant_message`: the payloads carry none.
//!
//! The answer ([`Antigravity::answer`]) is always one JSON object, exit 0 (Antigravity ignores a
//! non-zero exit, and `{}` is "no effect"): context at a prompt `{"injectSteps": [{"systemMessage":
//! {"systemMessage": ...}}]}`, a stop's block `{"decision": "continue", "reason"}` (it continues once,
//! the next Stop has `continuationActive`), a refused tool call `{"decision": "deny", "reason"}` (the
//! model reads `tool call denied by pre-tool hook: <reason>`). Each was obeyed live.
//!
//! The transcript is `<app_data_dir>/brain/<conversation>/.system_generated/logs/transcript_full.jsonl`
//! ([`brains`], [`transcript_in`]), one JSON object per step; assimilate.rs replays it. It names no cwd:
//! the sweep starts from the hook's, and `borg assimilate` from [`workspace`]. A call's result step
//! says who refused it (assimilate.rs `ag_result`); every `ERROR` ends its batch (one
//! `PLANNER_RESPONSE`'s calls). Three refusal shapes are recorded, each a wordless refusal whose reason
//! is the next prompt: in agy 1.5.32's TUI, the engineer's No at the permission prompt for a command, an
//! `ERROR` whose first line is `permission check failed for unsandboxed "<command>": user denied
//! permission to run command:`, after which Antigravity cancels the batch's other calls and interrupts
//! the turn; in agy 1.5.32 headless, the auto-deny of a read outside the workspace, `permission check
//! failed for read_file "<path>": user denied permission for read_file(<path>)`, then `CANCELED`
//! siblings; in agy 1.5.31 headless, the auto-deny of a command, a bare `CANCELED`. A hook's refusal
//! with a reason is an episode and its batch's refusal. A recorded denial is a refusal unless its batch
//! already had its refusal (a hook's, an earlier recorded denial, or a cancel that was its batch's first end), so one after a plain failure
//! still is. A `CANCELED` is one only as its batch's first end (no `ERROR` or `CANCELED` ended the batch
//! before it); the `CANCELED` after a batch's end are Antigravity's own, nobody's refusal (what follows
//! a hook's refusal or a plain failure inside a batch is unrecorded: borg misses a refusal there rather
//! than invent one). Any other `ERROR` (a plain failure, a permission error in another wording, a
//! recorded denial after its batch's refusal) is a failed result, never a refusal.
//!
//! Costs: `normalise` and `answer` are O(payload), reading borrowed fields and copying only what they
//! keep (an unmapped tool's arguments are moved out of the payload, not copied); the first
//! `PreInvocation` and `Stop` add one read of the transcript's last [`TAIL_BYTES`] ([`last_text`]: one
//! streaming pass, memory bounded by one line); [`transcripts`] lists O(conversations) directories;
//! [`workspace`] reads one small file and streams its map, keeping one key.

use std::borrow::Cow;
use std::io::{BufRead as _, BufReader, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde::de::{DeserializeSeed, Deserializer, MapAccess, Visitor};
use serde_json::{Value, json};

use super::{Answer, CONTEXT_GUARD, Caps, DroneWake, Harness, Probe, STOP_TIMEOUT_S, Shape, Transcript, Wiring};

/// Antigravity hook events and the canonical borg events they become. `PreInvocation` fires before
/// every model call of a turn; only the first of a turn is the engineer's prompt (`normalise`).
pub const EVENTS: [(&str, &str); 5] =
    [("SessionStart", "start"), ("PreInvocation", "prompt"), ("PreToolUse", "pre_tool"), ("PostToolUse", "post_tool"), ("Stop", "stop")];

/// Guard: seconds Antigravity gives each hook (its own default is 30 s; a hook past it fails open), so a
/// hung borg holds a turn no longer than this at each event. The stop's ([`STOP_TIMEOUT_S`]) is also
/// its budget, as on Codex.
pub const TIMEOUTS: [(&str, u64); 5] = [("start", 10), ("prompt", 30), ("pre_tool", 10), ("post_tool", 30), ("stop", STOP_TIMEOUT_S)];

/// The group of `hooks.json` borg owns.
pub const GROUP: &str = "borg";

/// The variable Antigravity sets to the conversation's id in its hooks and in every command its model
/// runs (agy 1.5.31, measured 2026-12-15).
pub const SESSION_ENV: &str = "ANTIGRAVITY_CONVERSATION_ID";

/// The canonical event's key for the payload's `transcriptPath` (not `transcript_path`: that names a
/// Claude transcript), which only [`Antigravity::session_log`] reads.
pub const TRANSCRIPT_KEY: &str = "antigravity_transcript";

/// Guard: the bytes of a transcript's end [`last_text`] reads, so a long conversation (each step keeps
/// the model's thinking) costs a prompt or a stop the same. The drone's last text is its newest
/// `PLANNER_RESPONSE`, a few steps from the end.
pub const TAIL_BYTES: u64 = 256 * 1024;

pub struct Antigravity;

impl Harness for Antigravity {
    fn name(&self) -> &'static str {
        "antigravity"
    }

    fn caps(&self) -> Caps {
        Caps {
            // PreInvocation's `injectSteps` reaches the model (measured live, agy 1.5.31).
            prompt_context: true,
            // PostToolUse can only overwrite a result: no context after a tool call.
            tool_context: false,
            early_delivery: true,
            question_dialog: false,
            // `transcriptPath` is Antigravity's own JSONL, not a Claude transcript (`normalise` keeps it
            // aside as `TRANSCRIPT_KEY`).
            transcript: Transcript::None,
            // No failure event: a refused or failed call is a PostToolUse with its `error`, and the
            // transcript replay (assimilate.rs) reads the refusals.
            deny_capture: false,
            sends_pid: false,
            stop_budget: Some(Duration::from_secs(STOP_TIMEOUT_S)),
            // Antigravity documents no limit of its own.
            context_chars: CONTEXT_GUARD,
            session_env: Some(SESSION_ENV),
            pid_env: None,
            drone_wake: DroneWake::None,
            // Stop's `{"decision": "continue"}` continues the turn once (measured live).
            // No display-only hook on its screen; its questions ask for the plain lines.
            answer_fold: super::AnswerFold::None,
            declaration_fence: false,
        }
    }

    fn wiring(&self) -> Wiring {
        Wiring::CommandHooks { events: &EVENTS, timeouts: &TIMEOUTS, rewake: &[], retired: &[], through_links: true, shape: Shape::Grouped(GROUP) }
    }

    /// `~/.gemini/config/hooks.json`, global to the App, the CLI and the IDE; no variable moves it.
    fn target(&self, home: &Path, _var: &dyn Fn(&str) -> Option<PathBuf>) -> PathBuf {
        home.join(".gemini/config/hooks.json")
    }

    fn probe(&self) -> Probe {
        Probe { cli: "agy", tested: " (hooks tested with 1.5.31)" }
    }

    /// The canonical event (module docs); [`Value::Null`] for a payload that is no event (a later
    /// `PreInvocation` of the turn, a subagent's prompt or stop) or that borg cannot read.
    fn normalise(&self, mut raw: Value) -> Value {
        // A tool call's arguments are moved out first: an unmapped tool keeps them whole, uncopied.
        let args = raw.pointer_mut("/toolCall/args").map(Value::take).unwrap_or_default();
        let Ok(p) = Payload::deserialize(&raw) else { return Value::Null };
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        canonical(&p, args, &home).unwrap_or(Value::Null)
    }

    /// Always one JSON object, exit 0 (module docs); `{}` for anything Antigravity cannot take here.
    fn answer(&self, event: &str, out: Value) -> Answer {
        Answer::json(&native(event, &out))
    }

    /// The transcript the event names when it is this conversation's, else the conversation's
    /// `transcript_full.jsonl` under the first brain directory that has it.
    fn session_log(&self, home: &Path, session: &str, input: &Value) -> Option<PathBuf> {
        let named = input.get(TRANSCRIPT_KEY).and_then(Value::as_str).map(|t| expand(home, t));
        named
            .filter(|t| conversation_of(t) == Some(session) && t.is_file())
            .or_else(|| brains(home).iter().map(|b| transcript_in(b, session)).find(|t| t.is_file()))
    }
}

// ---------------------------------------------------------------- the payload

/// The fields of an Antigravity hook payload borg reads, borrowed from the parsed payload (`&Value`
/// lends every string, so `&str` always borrows); every other field is skipped unread.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Payload<'a> {
    hook_event_name: &'a str,
    conversation_id: &'a str,
    root_conversation_id: &'a str,
    cwd: &'a str,
    #[serde(borrow)]
    workspace_paths: Vec<&'a str>,
    transcript_path: &'a str,
    last_user_input: &'a str,
    invocation_num: u64,
    continuation_active: bool,
    /// Why a `Stop` fired: `NO_TOOL_CALL` when the model finished (measured); the docs add
    /// `USER_CANCELED`, `ERROR`, `MAX_INVOCATIONS`, `MAX_TOKEN_BUDGET_EXCEEDED`.
    termination_reason: &'a str,
    #[serde(borrow)]
    tool_call: Option<ToolCall<'a>>,
    #[serde(borrow)]
    result: Option<&'a str>,
    /// Optional in the docs: absent, `""` or null when the call did not fail.
    #[serde(borrow)]
    error: Option<&'a str>,
}

/// `toolCall`: the tool's name (its arguments, moved out of the payload first: [`canonical_tool`]).
#[derive(Deserialize)]
struct ToolCall<'a> {
    name: &'a str,
}

/// The arguments of a tool call borg maps, by their own names as the docs list them.
#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct Args<'a> {
    #[serde(borrow)]
    path: Option<&'a str>,
    #[serde(borrow)]
    command_line: Option<&'a str>,
    #[serde(borrow)]
    target: Option<&'a str>,
    #[serde(borrow)]
    replacement: Option<&'a str>,
    #[serde(borrow)]
    content: Option<&'a str>,
}

/// The `Stop` reason of a model that finished its turn itself.
const FINISHED: &str = "NO_TOOL_CALL";

/// How a command's `result` states its exit status (agy 1.5.31): `Command exited with code N.`
const EXITED: &str = "Command exited with code ";

impl Payload<'_> {
    /// Whether this is a subagent's conversation (its root another).
    fn sub(&self) -> bool {
        !self.root_conversation_id.is_empty() && self.root_conversation_id != self.conversation_id
    }

    /// Where the hook works: `cwd`, else the first of `workspacePaths`.
    fn cwd(&self) -> &str {
        if self.cwd.is_empty() { self.workspace_paths.first().copied().unwrap_or_default() } else { self.cwd }
    }

    /// Whether a `Stop` is a second round: the turn continued once already, or it ended otherwise than
    /// by the model finishing (cancelled, failed, out of budget), which borg never continues.
    fn second_round(&self) -> bool {
        self.continuation_active || !(self.termination_reason.is_empty() || self.termination_reason == FINISHED)
    }
}

/// Payload `p` as the canonical event, `args` its tool call's arguments; None for no event. `home`
/// expands a `~` in its transcript path (the docs' examples write one).
fn canonical(p: &Payload, args: Value, home: &Path) -> Option<Value> {
    let sub = p.sub();
    let mut ev = json!({"session_id": if sub { p.root_conversation_id } else { p.conversation_id }, "cwd": p.cwd()});
    if !p.transcript_path.is_empty() {
        ev[TRANSCRIPT_KEY] = json!(p.transcript_path);
    }
    if sub {
        ev["agent_id"] = json!(p.conversation_id);
    }
    let said = || last_text(&expand(home, p.transcript_path));
    match p.hook_event_name {
        "PreToolUse" | "PostToolUse" => tool_event(p, args, &mut ev),
        _ if sub => return None,
        "PreInvocation" if p.invocation_num > 0 => return None,
        "PreInvocation" => {
            ev["prompt"] = json!(p.last_user_input);
            ev["last_assistant_message"] = json!(said());
        }
        "Stop" => {
            ev["stop_hook_active"] = json!(p.second_round());
            ev["last_assistant_message"] = json!(said());
        }
        _ => {}
    }
    Some(ev)
}

/// A tool event's canonical tool (`tool_name`, `tool_input`) from its `args` and, after the call, its
/// outcome: a command's non-zero exit status is its `error` when Antigravity gave none.
fn tool_event(p: &Payload, args: Value, ev: &mut Value) {
    let Some(call) = &p.tool_call else { return };
    let (name, input) = canonical_tool(call.name, args, p.cwd());
    ev["tool_name"] = json!(name);
    ev["tool_input"] = input;
    if let Some(result) = p.result {
        ev["tool_response"] = json!(result);
    }
    let exited = || p.result.filter(|_| name == "Bash").and_then(failed_exit);
    if let Some(error) = p.error.filter(|e| !e.is_empty()).map(Cow::Borrowed).or_else(|| exited().map(Cow::Owned)) {
        ev["error"] = json!(error);
    }
}

/// `Exit code: N` for a command `result` that says it exited with code N, N not 0; None for success
/// or a result that names no exit status.
fn failed_exit(result: &str) -> Option<String> {
    let code = result.lines().find_map(|l| l.strip_prefix(EXITED))?.trim_end_matches('.');
    code.parse::<i64>().ok().filter(|c| *c != 0).map(|c| format!("Exit code: {c}"))
}

/// Antigravity's tool call `name` with `args` as the canonical tool and its input (module docs), for the
/// hook and the transcript replay (assimilate.rs) alike; a relative path is taken from `cwd`. A tool
/// borg does not map, or one without the arguments it maps, keeps its name and its arguments, moved.
#[must_use]
pub fn canonical_tool<'a>(name: &'a str, args: Value, cwd: &str) -> (&'a str, Value) {
    mapped(name, &args, cwd).unwrap_or_else(|| (name, if args.is_null() { json!({}) } else { args }))
}

/// A tool borg maps, as its canonical tool; None for any other ([`canonical_tool`]).
fn mapped(name: &str, args: &Value, cwd: &str) -> Option<(&'static str, Value)> {
    let a = Args::deserialize(args).unwrap_or_default();
    let file = |f: &str| abs(cwd, f);
    match (name, a.path) {
        ("run_command", _) => a.command_line.map(|c| ("Bash", json!({"command": c}))),
        ("edit_file", Some(f)) => {
            Some(("Edit", json!({"file_path": file(f), "old_string": a.target.unwrap_or_default(), "new_string": a.replacement.unwrap_or_default()})))
        }
        ("write_file", Some(f)) => Some(("Write", json!({"file_path": file(f), "content": a.content.unwrap_or_default()}))),
        ("read_file", Some(f)) => Some(("Read", json!({"file_path": file(f)}))),
        _ => None,
    }
}

/// `f`, absolute: from `cwd` when it is relative.
fn abs(cwd: &str, f: &str) -> String {
    let p = Path::new(f);
    if p.is_absolute() || cwd.is_empty() { f.to_string() } else { Path::new(cwd).join(p).display().to_string() }
}

/// `t` with a leading `~/` as `home`.
fn expand(home: &Path, t: &str) -> PathBuf {
    t.strip_prefix("~/").map_or_else(|| PathBuf::from(t), |rest| home.join(rest))
}

// ---------------------------------------------------------------- the answer

/// The parts of borg's Claude-shaped answer (hook.rs) Antigravity can take, borrowed from it.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Claude<'a> {
    #[serde(borrow)]
    decision: Option<&'a str>,
    reason: &'a str,
    #[serde(rename = "hookSpecificOutput", borrow)]
    spec: Spec<'a>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Spec<'a> {
    #[serde(borrow)]
    permission_decision: Option<&'a str>,
    permission_decision_reason: &'a str,
    additional_context: &'a str,
}

/// borg's answer `out` at canonical `event` in Antigravity's terms: a refusal before a tool call, a
/// block at the stop, context at a prompt; `{}` for anything else (none, `listen`, `shown_ids`, context
/// where Antigravity has no way to show it).
fn native(event: &str, out: &Value) -> Value {
    let Ok(c) = Claude::deserialize(out) else { return json!({}) };
    match event {
        "pre_tool" if c.spec.permission_decision == Some("deny") => json!({"decision": "deny", "reason": c.spec.permission_decision_reason}),
        "stop" if c.decision == Some("block") => json!({"decision": "continue", "reason": c.reason}),
        "prompt" | "start" if !c.spec.additional_context.is_empty() => {
            json!({"injectSteps": [{"systemMessage": {"systemMessage": c.spec.additional_context}}]})
        }
        _ => json!({}),
    }
}

// ---------------------------------------------------------------- transcripts

/// One transcript step as [`last_text`] reads it.
#[derive(Deserialize)]
struct Said<'a> {
    #[serde(rename = "type", borrow)]
    kind: std::borrow::Cow<'a, str>,
    #[serde(default, borrow)]
    content: Option<Cow<'a, str>>,
}

/// The drone's last text in transcript `path`: its newest `PLANNER_RESPONSE`'s `content` among the
/// last [`TAIL_BYTES`]; empty when there is none (a turn's first call, a missing file).
#[must_use]
pub fn last_text(path: &Path) -> String {
    let Ok(mut f) = std::fs::File::open(path) else { return String::new() };
    let from = f.metadata().map_or(0, |m| m.len()).saturating_sub(TAIL_BYTES);
    if f.seek(SeekFrom::Start(from)).is_err() {
        return String::new();
    }
    // A read from the middle starts inside a line: that line is skipped.
    let lines = BufReader::new(f).split(b'\n').map_while(Result::ok).skip(usize::from(from > 0));
    let mut last = String::new();
    for l in lines.filter(|l| l.windows(18).any(|w| w == b"\"PLANNER_RESPONSE\"")) {
        // Owned only when it is the newest text so far: a step's text borrows from its line when it can.
        if let Ok(Said { kind, content: Some(c) }) = serde_json::from_slice::<Said>(&l)
            && kind == "PLANNER_RESPONSE"
            && !c.trim().is_empty()
        {
            last = c.into_owned();
        }
    }
    last
}

/// Where Antigravity keeps its conversations (`<app_data_dir>/brain`): `$ANTIGRAVITY_APP_DATA_DIR`'s
/// first, then the CLI's (`~/.gemini/antigravity-cli`), the App's (`~/.gemini/antigravity`) and the
/// IDE's (`~/.gemini/antigravity-ide`); each once.
#[must_use]
pub fn brains(home: &Path) -> Vec<PathBuf> {
    let gemini = home.join(".gemini");
    let mut out: Vec<PathBuf> = super::env_dir("ANTIGRAVITY_APP_DATA_DIR").map(|d| d.join("brain")).into_iter().collect();
    for app in ["antigravity-cli", "antigravity", "antigravity-ide"] {
        let b = gemini.join(app).join("brain");
        if !out.contains(&b) {
            out.push(b);
        }
    }
    out
}

/// Conversation `id`'s transcript under `brain`.
#[must_use]
pub fn transcript_in(brain: &Path, id: &str) -> PathBuf {
    brain.join(id).join(".system_generated/logs/transcript_full.jsonl")
}

/// The conversation transcript `path` records: its brain directory's name (`<brain>/<id>/.system_generated/logs/<file>`).
#[must_use]
pub fn conversation_of(path: &Path) -> Option<&str> {
    path.ancestors().nth(3)?.file_name()?.to_str()
}

/// Every conversation's transcript under the `brains` that exist, in name order per brain.
#[must_use]
pub fn transcripts(brains: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for b in brains {
        let mut ids: Vec<PathBuf> = std::fs::read_dir(b).into_iter().flatten().filter_map(|e| e.ok().map(|e| e.path())).collect();
        ids.sort();
        out.extend(ids.iter().filter_map(|d| Some(transcript_in(b, &d.file_name()?.to_string_lossy())).filter(|t| t.is_file())));
    }
    out
}

/// The workspace the conversation of transcript `path` ran in, as far as Antigravity records it: its
/// app data dir's `cache/last_conversations.json` (`{<workspace>: <conversation>}`) names the last
/// conversation of each workspace, so an older one has none. The transcript itself names no cwd.
#[must_use]
pub fn workspace(path: &Path) -> Option<String> {
    let id = conversation_of(path)?;
    let cache = path.ancestors().nth(5)?.join("cache/last_conversations.json");
    WorkspaceOf(id).deserialize(&mut serde_json::Deserializer::from_slice(&std::fs::read(cache).ok()?)).ok()?
}

/// The key of `last_conversations.json` whose value is conversation `.0`, read in one pass over its
/// map: each key and value borrowed from the file's bytes, only the key found copied.
struct WorkspaceOf<'i>(&'i str);

/// A string of the file, borrowed unless it has escapes.
#[derive(Deserialize)]
struct Text<'a>(#[serde(borrow)] Cow<'a, str>);

impl<'de> DeserializeSeed<'de> for WorkspaceOf<'_> {
    type Value = Option<String>;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for WorkspaceOf<'_> {
    type Value = Option<String>;

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a map of workspaces to conversations")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> Result<Self::Value, A::Error> {
        let mut found = None;
        while let Some((Text(w), Text(c))) = m.next_entry::<Text, Text>()? {
            if found.is_none() && c == self.0 {
                found = Some(w.into_owned());
            }
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A recorded payload of tests/fixtures/antigravity/, its `{{…}}` filled in.
    fn fixture(name: &str, transcript: &str) -> Value {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/antigravity").join(format!("{name}.json"));
        let text = std::fs::read_to_string(path).unwrap();
        serde_json::from_str(&text.replace("{{session}}", "conv-1").replace("{{cwd}}", "/work/repo").replace("{{transcript}}", transcript)).unwrap()
    }

    /// The recorded conversations: a fix with a cancelled call, and one with a hook's refusal.
    const FIX: &str = "7f3d2c1a-8b4e-4a6f-9c2d-1e5b0a7c3f68";
    const DENY: &str = "3e8b1f4c-6a2d-4c7e-b5f9-2d0a8c6e4b17";

    fn transcript(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/antigravity/brain").join(name).join(".system_generated/logs/transcript_full.jsonl")
    }

    #[test]
    fn the_file_is_the_global_hooks_json_and_borg_owns_one_group() {
        let none = |_: &str| None;
        assert_eq!(Antigravity.target(Path::new("/h"), &none), Path::new("/h/.gemini/config/hooks.json"));
        assert!(matches!(Antigravity.wiring(), Wiring::CommandHooks { shape: Shape::Grouped("borg"), .. }));
        assert_eq!(Antigravity.skill_dir(Path::new("/h/.gemini/config/hooks.json")), Some(PathBuf::from("/h/.gemini/config/skills/borg")));
    }

    #[test]
    fn a_payload_names_its_session_and_cwd_and_keeps_its_transcript_aside() {
        let raw = json!({"hookEventName": "SessionStart", "conversationId": "c1", "cwd": "", "workspacePaths": ["/work/repo"], "transcriptPath": "/x/t.jsonl"});
        let ev = Antigravity.normalise(raw);
        assert_eq!(ev, json!({"session_id": "c1", "cwd": "/work/repo", TRANSCRIPT_KEY: "/x/t.jsonl"}));
        assert!(ev.get("transcript_path").is_none(), "no Claude transcript");
    }

    #[test]
    fn the_first_model_call_of_a_turn_is_the_prompt_with_the_drones_last_text() {
        let t = transcript(FIX);
        let ev = Antigravity.normalise(fixture("prompt", &t.display().to_string()));
        assert_eq!(
            (&ev["session_id"], &ev["cwd"], &ev["prompt"]),
            (&json!("conv-1"), &json!("/work/repo"), &json!("Tidy the budget handling of the Orion net"))
        );
        assert!(ev["last_assistant_message"].as_str().unwrap().starts_with("Fixed `add()`"), "{ev}");
        // The turn's later model calls are no event: nothing is captured or delivered twice.
        assert_eq!(Antigravity.normalise(fixture("prompt_again", "")), Value::Null);
    }

    #[test]
    fn the_stop_says_whether_it_already_continued() {
        let ev = Antigravity.normalise(fixture("stop", "/nowhere/t.jsonl"));
        assert_eq!((&ev["stop_hook_active"], &ev["last_assistant_message"]), (&json!(false), &json!("")));
        assert_eq!(Antigravity.normalise(fixture("stop_again", ""))["stop_hook_active"], json!(true));
        // A turn the engineer cancelled, or that failed, is never continued: a second round at once.
        for (reason, again) in [("NO_TOOL_CALL", false), ("", false), ("USER_CANCELED", true), ("ERROR", true), ("MAX_INVOCATIONS", true)] {
            let mut stop = fixture("stop", "");
            stop["terminationReason"] = json!(reason);
            assert_eq!(Antigravity.normalise(stop)["stop_hook_active"], json!(again), "{reason}");
        }
    }

    #[test]
    fn a_commands_non_zero_exit_is_its_error_unless_antigravity_gave_one() {
        let post = |name: &str, args: Value, result: &str, error: &str| {
            Antigravity.normalise(json!({"hookEventName": "PostToolUse", "conversationId": "c", "cwd": "/w", "toolCall": {"name": name, "args": args}, "result": result, "error": error}))
        };
        let cmd = json!({"CommandLine": "make test"});
        let failed = post("run_command", cmd.clone(), "Command exited with code 2.\n\nCommand output:\nmake: *** Error 2", "");
        assert_eq!(failed["error"], json!("Exit code: 2"));
        assert!(post("run_command", cmd.clone(), "Command exited with code 0.\n\nCommand output:\nok", "").get("error").is_none());
        assert_eq!(
            post("run_command", cmd.clone(), "Command exited with code 1.", "runtime failure")["error"],
            json!("runtime failure"),
            "Antigravity's own error first"
        );
        assert!(post("run_command", cmd, "no exit status here", "").get("error").is_none());
        // Only a command's result states an exit status.
        assert!(post("read_file", json!({"Path": "/w/a"}), "Command exited with code 1.", "").get("error").is_none());
    }

    #[test]
    fn each_mapped_tool_becomes_its_canonical_tool() {
        let ev = |f: &str| Antigravity.normalise(fixture(f, ""));
        let read = ev("read");
        assert_eq!((&read["tool_name"], &read["tool_input"]), (&json!("Read"), &json!({"file_path": "/work/repo/calc.py"})));
        assert_eq!(read["tool_response"], json!("Showing lines 1-2 of 2\n1: def add(a, b):\n2:     return a - b"));
        assert!(read.get("error").is_none(), "an empty error is none");
        let edit = ev("edit");
        assert_eq!(
            (&edit["tool_name"], &edit["tool_input"]),
            (&json!("Edit"), &json!({"file_path": "/work/repo/calc.py", "old_string": "    return a - b", "new_string": "    return a + b"}))
        );
        let bash = ev("bash");
        assert_eq!((&bash["tool_name"], &bash["tool_input"]), (&json!("Bash"), &json!({"command": "python3 -c 'import calc; print(calc.add(2,3))'"})));
        assert_eq!(bash["tool_response"], json!("Command exited with code 0.\n\nCommand output:\n5\r\n"));
        let pre = ev("pre_tool");
        assert_eq!((&pre["tool_name"], pre.get("tool_response")), (&json!("Bash"), None));
    }

    #[test]
    fn a_write_a_relative_path_an_error_and_an_unmapped_tool() {
        let call = |name: &str, args: Value, error: &str| {
            Antigravity.normalise(json!({"hookEventName": "PostToolUse", "conversationId": "c", "cwd": "/work/repo", "toolCall": {"id": "x", "name": name, "args": args}, "result": "", "error": error}))
        };
        let w = call("write_file", json!({"Path": "notes/a.md", "Content": "hi", "Overwrite": true}), "");
        assert_eq!((&w["tool_name"], &w["tool_input"]), (&json!("Write"), &json!({"file_path": "/work/repo/notes/a.md", "content": "hi"})));
        let failed = call("run_command", json!({"CommandLine": "false"}), "exit status 1");
        assert_eq!(failed["error"], json!("exit status 1"));
        let null_error = Antigravity.normalise(
            json!({"hookEventName": "PostToolUse", "conversationId": "c", "toolCall": {"name": "read_file", "args": {"Path": "/a"}}, "error": null}),
        );
        assert_eq!((&null_error["tool_name"], null_error.get("error")), (&json!("Read"), None));
        // An MCP call keeps its name and arguments: a fence still reads its paths, borg records no edit.
        let mcp = call("call_mcp_tool", json!({"ServerName": "fs", "ToolName": "write", "Arguments": {"path": "/work/repo/x"}}), "");
        assert_eq!((&mcp["tool_name"], &mcp["tool_input"]["Arguments"]["path"]), (&json!("call_mcp_tool"), &json!("/work/repo/x")));
        // A file tool without its path is not mapped either.
        assert_eq!(call("read_file", json!({}), "")["tool_name"], json!("read_file"));
    }

    #[test]
    fn a_subagents_tool_calls_are_its_roots_and_its_prompt_and_stop_no_event() {
        let ev = |event: &str| {
            Antigravity.normalise(json!({"hookEventName": event, "conversationId": "sub", "rootConversationId": "root", "cwd": "/w", "invocationNum": 0, "toolCall": {"name": "run_command", "args": {"CommandLine": "ls"}}}))
        };
        let pre = ev("PreToolUse");
        assert_eq!((&pre["session_id"], &pre["agent_id"], &pre["tool_name"]), (&json!("root"), &json!("sub"), &json!("Bash")));
        assert_eq!((ev("PreInvocation"), ev("Stop"), ev("SessionStart")), (Value::Null, Value::Null, Value::Null));
        // A top-level conversation names itself as its root.
        let top = Antigravity.normalise(json!({"hookEventName": "Stop", "conversationId": "c", "rootConversationId": "c"}));
        assert!(top.get("agent_id").is_none() && top["session_id"] == "c");
    }

    #[test]
    fn a_payload_borg_cannot_read_is_no_event() {
        assert_eq!(Antigravity.normalise(json!({"conversationId": 7})), Value::Null);
        assert_eq!(Antigravity.normalise(json!("text")), Value::Null);
    }

    #[test]
    fn answers_are_antigravitys_own_and_always_exit_0() {
        let a = |event: &str, out: Value| Antigravity.answer(event, out);
        let line = |v: Value| Answer { stdout: Some(v.to_string()) };
        let context =
            json!({"hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "additionalContext": "[borg] lesson"}, "shown_ids": ["m1"], "listen": true});
        assert_eq!(a("prompt", context.clone()), line(json!({"injectSteps": [{"systemMessage": {"systemMessage": "[borg] lesson"}}]})));
        assert_eq!(a("stop", json!({"decision": "block", "reason": "two questions"})), line(json!({"decision": "continue", "reason": "two questions"})));
        let deny = json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": "[borg] paused"}});
        assert_eq!(a("pre_tool", deny), line(json!({"decision": "deny", "reason": "[borg] paused"})));
        // Nothing, a listen flag, context where Antigravity shows none, a block off the stop: no effect.
        for (event, out) in
            [("stop", Value::Null), ("stop", json!({"listen": true})), ("post_tool", context), ("prompt", json!({"decision": "block", "reason": "r"}))]
        {
            assert_eq!(a(event, out.clone()), line(json!({})), "{event} {out}");
        }
        assert_eq!(a("prompt", json!("not an answer")).stdout.as_deref(), Some("{}"));
    }

    #[test]
    fn the_session_log_is_the_events_own_transcript_else_the_conversations_in_a_brain() {
        let home = std::env::temp_dir().join(format!("borg-agy-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let t = transcript_in(&home.join(".gemini/antigravity-cli/brain"), "conv-1");
        std::fs::create_dir_all(t.parent().unwrap()).unwrap();
        std::fs::write(&t, "{}\n").unwrap();
        let given = json!({TRANSCRIPT_KEY: "~/.gemini/antigravity-cli/brain/conv-1/.system_generated/logs/transcript_full.jsonl"});
        assert_eq!(Antigravity.session_log(&home, "conv-1", &given), Some(t.clone()));
        assert_eq!(Antigravity.session_log(&home, "conv-1", &Value::Null), Some(t.clone()), "found by its id");
        // A subagent's transcript is not its root session's.
        let sub = json!({TRANSCRIPT_KEY: "/x/brain/sub/.system_generated/logs/transcript_full.jsonl"});
        assert_eq!(Antigravity.session_log(&home, "conv-1", &sub), Some(t));
        assert_eq!(Antigravity.session_log(&home, "conv-2", &Value::Null), None);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_last_text_is_the_newest_planner_response_with_words_and_a_tail_read_skips_its_cut_line() {
        assert_eq!(
            last_text(&transcript(DENY)),
            "The command `python3 -c 'print(42)'` remains blocked by the pre-tool hook (`BLOCKED-SEEN`), so no output was produced.\n\nPAPAYA\n\nKUMQUAT"
        );
        assert_eq!(last_text(Path::new("/nowhere")), "");
        let dir = std::env::temp_dir().join(format!("borg-agy-tail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("t.jsonl");
        let step = |c: &str| json!({"type": "PLANNER_RESPONSE", "content": c}).to_string() + "\n";
        let filler = json!({"type": "GENERIC", "content": "x".repeat(usize::try_from(TAIL_BYTES).unwrap())}).to_string() + "\n";
        std::fs::write(&f, step("long ago") + &filler + &step("now") + &step("") + &json!({"type": "PLANNER_RESPONSE"}).to_string()).unwrap();
        assert_eq!(last_text(&f), "now", "an empty or missing content is no text; the last line need not end");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_workspace_is_the_one_whose_last_conversation_it_was() {
        let app = std::env::temp_dir().join(format!("borg-agy-ws-{}", std::process::id()));
        std::fs::create_dir_all(app.join("cache")).unwrap();
        std::fs::write(app.join("cache/last_conversations.json"), json!({"/work/repo": "conv-1", "/work/other": "conv-9"}).to_string()).unwrap();
        let t = transcript_in(&app.join("brain"), "conv-1");
        assert_eq!(conversation_of(&t), Some("conv-1"));
        assert_eq!(workspace(&t).as_deref(), Some("/work/repo"));
        assert_eq!(workspace(&transcript_in(&app.join("brain"), "conv-2")), None);
        // A key with escapes (Go's encoder writes `&` as `\u0026`) is read too; a broken file names none.
        std::fs::write(app.join("cache/last_conversations.json"), r#"{"/work/a\u0026b": "conv-1", "/work/c": "conv-9"}"#).unwrap();
        assert_eq!(workspace(&t).as_deref(), Some("/work/a&b"));
        std::fs::write(app.join("cache/last_conversations.json"), "[1, 2]").unwrap();
        assert_eq!(workspace(&t), None);
        let _ = std::fs::remove_dir_all(&app);
    }
}
