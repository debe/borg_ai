//! The coding agents borg runs in ("harnesses"), each one module behind one trait.
//!
//! Every harness already speaks one canonical, Claude-shaped hook event and gets a Claude-shaped answer
//! back (hook.rs `dispatch`): a TS adapter translates for omp and opencode, Claude Code's command hooks need
//! none, and Codex's need only its patch tool turned into an edit (`Harness::normalise`).
//! So the core differs per harness only in data: how `borg install` wires it ([`Wiring`], `target`),
//! what reaches its model and when ([`Caps`]), where the turn's work and the drone's last message come
//! from ([`Transcript`]), the stop's time budget, and how a stop that continues the turn is answered
//! ([`Harness::continue_stop`], read back by [`continues`]). The hook (hook.rs), install (install.rs) and
//! every other module ask these, never the harness's name.
//!
//! Adding a harness: one module here, a line in [`ALL`], and an adapter where the harness has no command
//! hooks (docs/harnesses.md has the checklist; the conformance suites prove the basics).

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod display;
pub mod omp;
pub mod opencode;
pub mod sim;
pub mod version;
pub mod wiring;

/// One coding agent borg can run in.
pub trait Harness: Sync {
    /// The CLI argument (`borg hook <name>`, `borg install <name>`), `BORG_HARNESS` and presence's `harness`.
    fn name(&self) -> &'static str;
    fn caps(&self) -> Caps;
    /// What `borg install` writes.
    fn wiring(&self) -> Wiring;
    /// Files copied whole beside a [`Wiring::AdapterFile`] ([`AdapterPart`]: opencode 2's TUI plugin,
    /// `borg-tui/tui.tsx`): `borg install` writes each its CLI loads, uninstalls each (then the directory
    /// holding it, once empty) and checks each as it does the adapter. Default: none.
    fn adapter_parts(&self) -> &'static [AdapterPart] {
        &[]
    }
    /// The canonical events of [`Wiring::CommandHooks`] whose hook needs the harness's CLI at or past a
    /// version (Claude Code's `MessageDisplay`, which an older one warns about at every start): `borg
    /// install` writes such a hook only when the probed CLI meets it (`version::meets`: an unknown
    /// version does not), and removes it otherwise; uninstall removes it and asks no CLI; `borg doctor`
    /// warns about one wired on a CLI that does not meet it and one missing on a CLI that does. Default:
    /// none.
    fn since(&self) -> &'static [(&'static str, version::Version)] {
        &[]
    }
    /// The config file `borg install` writes, under `home`; `var` reads the harness's own config-dir
    /// variables (`--home` gives none, so nothing outside `home` is reached).
    fn target(&self, home: &Path, var: &dyn Fn(&str) -> Option<PathBuf>) -> PathBuf;
    /// What `borg doctor` asks of the harness's CLI.
    fn probe(&self) -> Probe;
    /// Left out of help, completions, `all`, status and doctor (the simulated harness).
    fn hidden(&self) -> bool {
        false
    }
    /// The native hook payload as the canonical event; [`Value::Null`] for a payload that is no event
    /// (Antigravity's later `PreInvocation`s of a turn), which the hook leaves unanswered. Default: it
    /// is one already.
    fn normalise(&self, raw: Value) -> Value {
        raw
    }
    /// What `borg doctor` checks beyond the CLI's version line ([`Probe`]), e.g. that the harness trusts
    /// borg's hooks; `target` is the config `borg install` writes. Default: nothing more.
    fn checks(&self, _target: &Path) -> Vec<(Level, String)> {
        Vec::new()
    }
    /// What `borg install` tells the engineer to do in the harness itself (e.g. trust the new hooks).
    fn install_notes(&self) -> Vec<String> {
        Vec::new()
    }
    /// The groups of sub-agents its sessions ran under `home` (review_fix.rs), oldest first: of
    /// `session` only (as its end hook names it), else of every session, from runs that started at
    /// or after `since` (epoch ms). Default: none.
    fn sub_runs(&self, _home: &Path, _session: Option<&str>, _since: Option<i64>) -> Vec<Run> {
        Vec::new()
    }
    /// The file its own transcript of main session `session` is in, which the turn-end sweep reads
    /// (sweep.rs): under `home` (`$HOME`, its config-dir variable honoured), or as the hook's `input`
    /// names it. Default: none (opencode keeps no file borg reads; its CLI exports a session at its end).
    fn session_log(&self, _home: &Path, _session: &str, _input: &Value) -> Option<PathBuf> {
        None
    }
    /// What its adapter waits for each answer ([`Budgets`]); None where the harness runs borg's hooks
    /// itself, under the `timeout` borg installs or its own default (Claude Code, Codex). Default: None.
    fn budgets(&self) -> Option<Budgets> {
        None
    }
    /// The answer to a stop (`ev`) that continues the turn with `reason` for the model: one more round
    /// of the same turn, in the shape this harness reads, which [`continues`] reads back. Every writer
    /// of such an answer (the conscience's and the queen's questions, the experts' `expert_route::merge`,
    /// `BORG_CRITIC`) writes the canonical `block`; hook.rs `main` passes every stop answer that
    /// continues the turn through this, once, before anything else reads it. Default: the `block`,
    /// which every harness's hook or adapter takes.
    fn continue_stop(&self, reason: String, _ev: &Value) -> Value {
        block(reason)
    }
    /// Where the harness loads the `borg` skill from, given `target`, the config `borg install` writes
    /// (install/skill.rs `dir`). Default: `skills/borg` in its config directory, the one holding its hook
    /// config or its adapter's directory (Claude Code, codex-cli 0.154.0, omp 17.3.5,
    /// opencode.ai/docs/skills).
    fn skill_dir(&self, target: &Path) -> Option<PathBuf> {
        let up = 1 + usize::from(!self.wiring().adapter().is_empty());
        Some(target.ancestors().nth(up)?.join("skills/borg"))
    }
    /// borg's answer `out` at canonical `event` (Claude-shaped, hook.rs; [`Value::Null`]: none) as the
    /// harness reads it: what `borg hook` writes to stdout (main.rs), which always exits 0 (fail open).
    /// Default: `out` as one JSON line ([`for_harness`]); nothing for none. O(answer).
    fn answer(&self, _event: &str, out: Value) -> Answer {
        if out.is_null() { Answer::default() } else { Answer::json(&for_harness(self.wiring(), out)) }
    }
}

/// The canonical stop answer that continues the turn with `reason`: `{"decision":"block","reason"}`,
/// what every harness's hook or adapter takes and the one shape borg's writers spell
/// ([`Harness::continue_stop`] gives it the harness's own).
#[must_use]
pub(crate) fn block(reason: String) -> Value {
    // Built by hand so `reason` moves in (`json!` would copy it); the keys in this order.
    let mut m = serde_json::Map::new();
    m.insert("decision".into(), Value::from("block"));
    m.insert("reason".into(), Value::String(reason));
    Value::Object(m)
}

/// A file copied whole beside a harness's adapter ([`Harness::adapter_parts`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdapterPart {
    /// Its path under the adapter's directory (`borg-tui/tui.tsx`).
    pub(crate) path: &'static str,
    /// Its content.
    pub(crate) source: &'static str,
    /// The first version of the harness's CLI ([`Harness::probe`]) that loads it: `borg install` writes
    /// it only for a CLI that meets it ([`version::meets`]: an unknown version does not) and takes this
    /// borg's copy out otherwise, so a reinstall after a downgrade removes it; uninstall removes it and
    /// asks no CLI; `borg doctor` warns about one installed on a CLI that does not meet it and one
    /// missing on a CLI that does. None: every version.
    pub(crate) since: Option<version::Version>,
}

/// The text a stop answer `out` continues the turn with, in any shape a [`Harness::continue_stop`]
/// writes: a block's `reason` (`""` for a block without one: it still holds the turn), or a Stop's
/// `hookSpecificOutput.additionalContext` (Claude Code's other shape). None: the answer lets the turn
/// end. The one test of "this stop was the turn's round" (listen.rs, the expert route's first round,
/// the tests): no reader matches a shape on its own.
#[must_use]
pub fn continues(out: &Value) -> Option<&str> {
    if out.get("decision").and_then(Value::as_str) == Some("block") {
        return Some(out.get("reason").and_then(Value::as_str).unwrap_or_default());
    }
    let h = out.get("hookSpecificOutput")?;
    if h.get("hookEventName").and_then(Value::as_str) != Some("Stop") {
        return None;
    }
    h.get("additionalContext").and_then(Value::as_str)
}

/// What `borg hook` gives the harness back ([`Harness::answer`]): main.rs writes `stdout` followed by
/// a newline, and exits 0. Default: silence.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answer {
    pub stdout: Option<String>,
}

impl Answer {
    /// `v` as one JSON line on stdout.
    #[must_use]
    pub fn json(v: &Value) -> Answer {
        Answer { stdout: Some(v.to_string()) }
    }
}

/// The answer as a harness wired by `wiring` reads it: `"shown_ids"` (which messages it showed) is for
/// an adapter, which drops a held wake (listen.rs) once every message it names was shown; a harness that
/// parses the answer itself (Claude Code, Codex) gets only the keys it defines.
#[must_use]
pub fn for_harness(wiring: Wiring, mut out: Value) -> Value {
    if matches!(wiring, Wiring::CommandHooks { .. })
        && let Some(o) = out.as_object_mut()
    {
        o.shift_remove("shown_ids");
    }
    out
}

/// One sub-agent of a [`Run`], as its transcript shows it.
#[derive(Debug, Clone, Default)]
pub struct SubAgent {
    /// Its own id (a Claude Code agent id, a Codex thread id); empty where the harness gives none.
    pub id: String,
    /// The id of the sub-agent that started it; empty when the session's own agent did.
    pub parent: String,
    /// What the run calls it (`review:rust`, `MappingReview`, a task's description).
    pub label: String,
    /// Its workflow phase (`Review`, `Fix`); empty where the harness has none.
    pub phase: String,
    /// Its agent type (`reviewer`, `task`, `explore`); empty where the harness has none.
    pub kind: String,
    /// Epoch ms.
    pub started: i64,
    pub cwd: String,
    pub prompt: String,
    /// Every tool input and text it produced.
    pub work: String,
    /// Its last text to whoever started it: its answer (where a harness has no structured output, the
    /// only place findings can be).
    pub final_text: String,
    /// Its structured output; None where it gave text only.
    pub output: Option<Value>,
}

impl SubAgent {
    /// A tool call's input, part of its work.
    pub fn called(&mut self, input: &Value) {
        self.work.push_str(&format!("{input}\n"));
    }

    /// A text it said: part of its work, and its final text until it says another.
    pub fn said(&mut self, t: &str) {
        self.work.push_str(&format!("{t}\n"));
        self.final_text = t.to_string();
    }
}

/// The sub-agents one session ran together: a Claude Code workflow run or a session's Agent-tool
/// sub-agents, an omp session's task agents, an opencode session's subagents, a Codex session's
/// spawned agents.
#[derive(Debug, Clone, Default)]
pub struct Run {
    pub id: String,
    pub session: String,
    /// The workflow's or the session's name; may be empty.
    pub name: String,
    pub started: i64,
    /// Its agents are the ones a plain session started one by one (Claude Code's Agent tool, Codex's
    /// spawns), not one orchestrated run: the session's own agent built, so no sub-agent is the
    /// builder, and they finish in any order, so a finding is named by its agent.
    pub loose: bool,
    /// In start order.
    pub agents: Vec<SubAgent>,
}

/// What a harness can do with borg's answers, and what it sends. Each flag gates one behaviour of the
/// core; a flag changes only with an evaluation behind it (docs/harnesses.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Caps {
    /// Context returned at a prompt reaches the model.
    pub prompt_context: bool,
    /// Context returned after a tool call reaches the model before its next step (waiting hand-overs, messages).
    pub tool_context: bool,
    /// Early delivery: a prompt or touch naming a lesson's scope gets that scope's lessons at once (hook.rs `early`).
    pub early_delivery: bool,
    /// A queen question is asked with a dialog (AskUserQuestion), else inline (queen.rs `render_delivery`).
    pub question_dialog: bool,
    pub transcript: Transcript,
    /// `post_tool_failure` carries the engineer's denials, which become episodes (hook.rs
    /// `capture_rejection`); without it the event is ignored.
    pub deny_capture: bool,
    /// Events carry the harness's pid, so a gone process reads as ended (presence.rs `state`); without
    /// it an event's `pid` is dropped (hook.rs `main`).
    pub sends_pid: bool,
    /// The stop's budget when the event names none (`BORG_STOP_BUDGET_MS`, which an adapter sets to its
    /// [`Budgets::stop`]): the stop's model call and the expert drone keep inside it
    /// (expert_route.rs `stop_budget`). None: the expert drone keeps inside [`DEFAULT_STOP_BUDGET`], the
    /// model call inside the model's own limit.
    pub stop_budget: Option<Duration>,
    /// The characters of context one hook answer may inject into the harness's model and have it
    /// arrive whole, shared by everything delivered in that event (messages, lessons). Derived: the
    /// harness's own limit where it has one (cited in its module), else [`CONTEXT_GUARD`].
    pub context_chars: usize,
    /// The variable the harness sets to its session's id in every command its model runs; None: the
    /// harness gives its shell no id (opencode).
    pub session_env: Option<&'static str>,
    /// The variable the harness sets to its own pid in every command its model runs, for a harness
    /// whose shell has no session id: its events carry that pid (`sends_pid`), so presence names the
    /// session (opencode's `OPENCODE_PID`, set by its CLI).
    pub pid_env: Option<&'static str>,
    /// How an idle session of the harness can be woken with a message.
    pub drone_wake: DroneWake,
    /// What folds the drone's declaration lines and borg's answers on its screen ([`AnswerFold`]).
    /// Display only: the model's text and the stored transcript stay as they are.
    pub(crate) answer_fold: AnswerFold,
    /// Borg's questions ask for the declaration lines inside a fenced ```` ```borg ```` block, which the
    /// harness's screen renders folded (opencode 2.x's code-block renderer), wherever they are asked
    /// (conscience.rs `render_for` and `render_late_for`: the stop's answer, the next prompt's queued
    /// questions, the queen's stop, a `borg listen` wake). The one change to the model's text the folds
    /// make.
    pub declaration_fence: bool,
}

impl Caps {
    /// [`Caps::context_chars`], for callers that read it as a method.
    #[must_use]
    pub const fn context_chars(self) -> usize {
        self.context_chars
    }
}

/// Guard: the context one hook answer injects into a harness that sets no limit of its own (omp,
/// opencode), so one event (a flood of messages, a long pool of lessons) cannot fill the model's
/// context. Derived: the strictest limit a harness does set ([`claude::CONTEXT_CHARS`],
/// [`codex::CONTEXT_CHARS`]), so every harness gets at most what any of them would take whole.
pub const CONTEXT_GUARD: usize = if claude::CONTEXT_CHARS < codex::CONTEXT_CHARS { claude::CONTEXT_CHARS } else { codex::CONTEXT_CHARS };

/// Guard: the seconds borg gives a stop where it sets the limit itself (Claude Code's and Codex's Stop
/// hook `timeout`, opencode's adapter budget, which opencode does not limit): it bounds how long a stuck
/// stop can hold the engineer's turn, and leaves room for the
/// model call (`BORG_PREDICT_TIMEOUT_S`, 45 s) and an expert drone. Changing it makes every Codex
/// engineer trust borg's hooks again (codex.rs `TIMEOUTS`).
pub const STOP_TIMEOUT_S: u64 = 90;

/// Guard: the characters of a shell call's output an adapter sends borg (its end, where a test run's
/// summary is, which is what borg reads it for: hook.rs `capture_test`), so a build log of megabytes
/// is never piped through every hook.
pub const OUTPUT_TAIL: usize = 4000;

/// How long an adapter waits for borg's answer at each event before it fails open (borg is killed and
/// the harness carries on as if it said nothing), for a harness whose hooks are an adapter's. borg's
/// answer carries them to an adapter that asks ([`with_budgets`]), so this table is their one
/// definition: the adapter's own copy is only its fallback until such an answer came (a test here keeps
/// the two equal).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budgets {
    /// The engineer's prompt: how long it waits for borg's context.
    pub prompt: Duration,
    /// Before every tool call (only steering reads there: a stat when nobody steers).
    pub pre_tool: Duration,
    /// After a tool call: how long its result waits for borg's context.
    pub post_tool: Duration,
    /// The stop, the one hook that may call a model: also its [`Caps::stop_budget`].
    pub stop: Duration,
    /// The session's end.
    pub end: Duration,
}

impl Budgets {
    /// As the answer carries them: milliseconds, and the output tail ([`OUTPUT_TAIL`]) in characters.
    #[must_use]
    pub fn json(self) -> Value {
        let ms = |d: Duration| u64::try_from(d.as_millis()).unwrap_or(u64::MAX);
        serde_json::json!({
            "prompt_ms": ms(self.prompt),
            "pre_ms": ms(self.pre_tool),
            "post_ms": ms(self.post_tool),
            "stop_ms": ms(self.stop),
            "end_ms": ms(self.end),
            "tail_chars": OUTPUT_TAIL,
        })
    }
}

/// `out` with `"budgets"` ([`Budgets::json`]) when the event asked for them (`"budgets": true`, which an
/// adapter sends until an answer carried them) and `h`'s hooks are an adapter's; anything else as it
/// was. hook.rs `main` passes every answer it prints through this, so an adapter learns its budgets
/// from its first answer.
pub fn with_budgets(h: &dyn Harness, input: &Value, out: Option<Value>) -> Option<Value> {
    let Some(b) = h.budgets().filter(|_| input.get("budgets") == Some(&Value::Bool(true))) else { return out };
    let mut o = out.filter(Value::is_object).unwrap_or_else(|| serde_json::json!({}));
    o["budgets"] = b.json();
    Some(o)
}

/// The longest a stop hook of any harness may run: the largest stop budget borg keeps inside
/// ([`Caps::stop_budget`], else [`DEFAULT_STOP_BUDGET`]) and the largest stop `timeout` it installs
/// ([`Wiring::CommandHooks`]).
pub fn longest_stop() -> Duration {
    let stop_timeout = |h: &dyn Harness| match h.wiring() {
        Wiring::CommandHooks { timeouts, .. } => timeouts.iter().filter(|(e, _)| *e == "stop").map(|(_, s)| Duration::from_secs(*s)).max(),
        Wiring::AdapterFile { .. } => None,
    };
    ALL.iter().flat_map(|h| [Some(h.caps().stop_budget.unwrap_or(DEFAULT_STOP_BUDGET)), stop_timeout(*h)]).flatten().max().unwrap_or(DEFAULT_STOP_BUDGET)
}

/// How an idle session of a harness is woken with a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DroneWake {
    /// A hook of its stop runs the waiter in the background, and its exit starts the next turn
    /// (Claude Code's `asyncRewake`: the hook's exit code 2 wakes the model with its stderr). No model
    /// call starts it, so it runs whatever the model does.
    Rewake,
    /// Its adapter keeps a waiter for the session's life and wakes the session by the harness's own
    /// path (omp `pi.sendMessage`, opencode `session.promptAsync`/`prompt`).
    Plugin,
    /// No hook can wake an idle session: its stop starts a waiter detached, which wakes the session
    /// through the harness's CLI (codex `codex queue --thread`). Its hooks run as children of the harness
    /// process, which sends no pid of its own.
    Queue,
    /// Nothing can wake an idle session, and borg starts no waiter: messages wait for its next hook that
    /// shows context (a prompt, with `prompt_context`).
    None,
}

/// What folds borg's text on a harness's screen (the declaration lines by [`crate::fold`]'s grammar).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AnswerFold {
    /// Nothing: the screen shows the text as the model wrote it.
    None,
    /// borg's own display hook (`borg hook <name> display`, Claude Code's `MessageDisplay`).
    DisplayHook,
    /// The adapter's renderers (omp, opencode).
    Adapter,
}

/// Where the turn's work and the drone's last message come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transcript {
    /// The event's `transcript_path` is a Claude Code JSONL transcript.
    Claude,
    /// None: the event's own `last_assistant_message`, and the tool calls the hook logs (`.turn`).
    None,
}

/// The shape of a command-hook config file (harness/wiring.rs merges each).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// `{"hooks": {<native>: [{"hooks": [{"type": "command", "command", …}]}]}}` (Claude Code, Codex).
    Claude,
    /// A top-level object of named groups, each `{<native>: [...]}` (Antigravity's hooks.json): borg
    /// writes the group named here whole (keeping an engineer's `"enabled": false`), refuses one of that
    /// name holding someone else's hook, and recognises its commands in any group: install takes them out
    /// of every other group, uninstall out of all. Tool events take matcher groups (`{"matcher": "",
    /// "hooks": [...]}`), the others a list of handlers.
    Grouped(&'static str),
}

/// How `borg install` wires a harness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wiring {
    /// Command hooks merged into a JSON file: one hook group per native event (native name, canonical
    /// event), each running `<borg> hook <name> <event>`; `timeouts` gives a canonical event's hook a
    /// `timeout` in seconds (the others get the harness's own default). `retired`: the hooks an older
    /// borg installed and this one does not, which install and uninstall remove. `through_links`: the
    /// file is often a symlink into a dotfiles repo, written through.
    CommandHooks {
        events: &'static [(&'static str, &'static str)],
        timeouts: &'static [(&'static str, u64)],
        /// The canonical events whose hook runs in the background and wakes the model on exit code 2
        /// (Claude Code's `asyncRewake`).
        rewake: &'static [&'static str],
        retired: &'static [(&'static str, &'static str)],
        through_links: bool,
        /// The file's shape.
        shape: Shape,
    },
    /// A compiled-in adapter copied whole; a symlink is replaced, never written through, and uninstall
    /// removes only a file with exactly this content.
    AdapterFile { source: &'static str },
}

impl Wiring {
    /// The adapter `borg install` copies whole ("" for command hooks).
    pub fn adapter(self) -> &'static str {
        match self {
            Wiring::AdapterFile { source } => source,
            Wiring::CommandHooks { .. } => "",
        }
    }
}

/// What `borg doctor` asks: the CLI whose `--version` it prints, and the versions borg was verified on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Probe {
    pub cli: &'static str,
    /// Appended to the version line, e.g. " (adapter tested with …)"; empty for none.
    pub tested: &'static str,
}

/// How bad a `borg doctor` finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Ok,
    Warn,
    Fail,
}

impl Level {
    /// The tag `borg doctor` prints before a finding.
    #[must_use]
    pub fn tag(self) -> &'static str {
        match self {
            Level::Ok => "ok  ",
            Level::Warn => "WARN",
            Level::Fail => "FAIL",
        }
    }
}

/// Guard: the stop's budget assumed where a harness names none: 60 s, Claude Code's default command-hook
/// timeout before it became 600 s (claude.rs), so a hook installed with no `timeout` on an older Claude
/// Code is never cut off. A safe floor, not a measured limit: `borg install` gives the Stop hook
/// [`STOP_TIMEOUT_S`].
pub const DEFAULT_STOP_BUDGET: Duration = Duration::from_secs(60);

/// Set (to anything) by the conformance suites: only then are the hidden harnesses found by name, so
/// `borg install sim` and `borg hook sim …` are unknown to everyone else.
pub const TEST_ENV: &str = "BORG_TEST_HARNESS";

/// Every harness, in the order help, status and `all` list them. Adding one is a line here.
pub static ALL: &[&dyn Harness] = &[&claude::Claude, &omp::Omp, &opencode::Opencode, &codex::Codex, &antigravity::Antigravity, &sim::Sim];

/// The harness called `name`; a hidden one only under [`TEST_ENV`].
pub fn by_name(name: &str) -> Option<&'static dyn Harness> {
    let hidden_too = std::env::var_os(TEST_ENV).is_some();
    ALL.iter().copied().find(|h| h.name() == name && (hidden_too || !h.hidden()))
}

/// The harnesses people see (help, completions, `all`, status, doctor).
pub fn visible() -> impl Iterator<Item = &'static dyn Harness> {
    ALL.iter().copied().filter(|h| !h.hidden())
}

/// `claude|omp|opencode|codex|antigravity`: the visible names, for usage lines.
pub fn names(sep: &str) -> String {
    visible().map(|h| h.name()).collect::<Vec<_>>().join(sep)
}

/// The drone's harness in a process its hook started (`BORG_HARNESS`, `borg learn`), else the first.
pub fn current() -> &'static dyn Harness {
    named_current().unwrap_or(ALL[0])
}

/// The drone's harness when its hook named it (`BORG_HARNESS`), else None.
pub fn named_current() -> Option<&'static dyn Harness> {
    std::env::var("BORG_HARNESS").ok().and_then(|n| by_name(&n))
}

/// The variables harnesses set to their session's id in every command their model runs and every hook
/// they run (`Caps::session_env`), each with its harness, in [`ALL`]'s order: Claude Code's
/// (`CLAUDE_CODE_SESSION_ID`) equals the hook input's `session_id` and follows `/clear`, but under
/// `--continue` or `--resume` without an id it may be the startup id instead (its env-vars docs); omp's
/// (`PI_SESSION_ID`) is its session manager's id, the one its extension sends; codex's
/// (`CODEX_THREAD_ID`, 0.153.2, also inside its sandbox) is the thread id its hooks carry as
/// `session_id` and `codex queue --thread` takes. opencode gives its shell no session id.
pub fn session_vars() -> Vec<(&'static str, &'static str)> {
    ALL.iter().filter_map(|h| h.caps().session_env.map(|v| (v, h.name()))).collect()
}

/// The variables harnesses set to their own pid in every command their model runs (`Caps::pid_env`), each
/// with its harness, in [`ALL`]'s order.
pub fn pid_vars() -> Vec<(&'static str, &'static str)> {
    ALL.iter().filter_map(|h| h.caps().pid_env.map(|v| (v, h.name()))).collect()
}

/// Every session id set in this process's environment (`session_vars`, trimmed, non-empty), each with
/// its harness, in `session_vars`' order. More than one when a harness runs inside another's shell (omp
/// in a Claude Code session): it inherits the outer one's variable too.
pub fn env_sessions() -> Vec<(String, &'static str)> {
    let var = |k: &str| std::env::var(k).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    session_vars().into_iter().filter_map(|(k, h)| var(k).map(|v| (v, h))).collect()
}

/// Of the sessions `cands` this process's environment names (`env_sessions`, with their harnesses), the
/// one whose harness is the nearest of the ancestor processes `chain` (command names, parent first,
/// procs.rs `ancestry`): a harness started in another's shell inherits the outer one's variables, and
/// only its process, which runs nearer this command, tells it is the inner one. A harness runs as a
/// process whose command name starts with its name, or is its CLI ([`Probe::cli`]). Conclusive only:
/// None unless every candidate's harness is one of the ancestors, since an inner harness whose process
/// shows under another name (an interpreter or a wrapper running it) would otherwise lose to the outer
/// one it runs under; the caller then decides by the last hook touch. O(chain × candidates).
#[must_use]
pub fn innermost<'c>(cands: &'c [(String, &'static str)], chain: &[String]) -> Option<&'c (String, &'static str)> {
    let runs_as = |name: &str, comm: &str| ALL.iter().any(|h| h.name() == name && (comm.starts_with(name) || comm == h.probe().cli));
    let seen = |name: &str| chain.iter().any(|comm| runs_as(name, comm));
    if !cands.iter().all(|(_, name)| seen(name)) {
        return None;
    }
    chain.iter().find_map(|comm| cands.iter().find(|(_, name)| runs_as(name, comm)))
}

/// Every harness pid set in this process's environment (`pid_vars`), each with its harness, in their
/// order.
pub fn env_pids() -> Vec<(u32, &'static str)> {
    let pid = |k: &str| std::env::var(k).ok().and_then(|v| v.trim().parse::<u32>().ok());
    pid_vars().into_iter().filter_map(|(k, h)| pid(k).map(|p| (p, h))).collect()
}

/// A directory a harness's own variable names (`CLAUDE_CONFIG_DIR`, `PI_CODING_AGENT_DIR`, `CODEX_HOME`,
/// `XDG_DATA_HOME`); None when it is unset or empty. Each harness module's transcript locations start here.
pub(crate) fn env_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The event's transcript, when the harness writes one and the event names it.
pub fn transcript(caps: Caps, ev: &Value) -> Option<&str> {
    match caps.transcript {
        Transcript::Claude => ev.get("transcript_path").and_then(Value::as_str).filter(|t| !t.is_empty()),
        Transcript::None => None,
    }
}

/// This turn's work so far, its last `cap` characters (a free delivery's evidence, hook.rs `note_work`): from the transcript where the harness
/// writes one ([`Transcript`]), else the turn's tool calls the hook logged in `turn_log`.
pub fn work_so_far(caps: Caps, ev: &Value, turn_log: &Path, cap: usize) -> String {
    if let Some(t) = transcript(caps, ev).filter(|t| std::fs::metadata(t).is_ok()) {
        return claude::turn_so_far(t.as_ref(), cap);
    }
    let text = std::fs::read_to_string(turn_log).unwrap_or_default();
    let n = text.chars().count();
    text.chars().skip(n.saturating_sub(cap)).collect()
}

/// Every text the drone wrote in `session` (hook.rs `judge_session`), its last `cap` characters: from
/// its transcript where the harness writes one borg reads ([`Transcript`], found by
/// [`Harness::session_log`] under `$HOME`); empty otherwise.
pub fn session_texts(h: &dyn Harness, session: &str, cap: usize) -> String {
    if h.caps().transcript != Transcript::Claude {
        return String::new();
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    h.session_log(&home, session, &Value::Null).map(|t| claude::session_texts(&t, cap)).unwrap_or_default()
}

/// The drone's last message, whole: the event's `last_assistant_message`, else the transcript's last
/// assistant text.
pub fn last_message(caps: Caps, ev: &Value) -> String {
    match given(ev) {
        Some(t) => t.to_string(),
        None => claude::last_assistant_full(transcript(caps, ev).unwrap_or_default().as_ref()),
    }
}

/// The drone's plan, as the queen and the experts read it: [`last_message`], but a transcript's text
/// only its last 2000 characters (`claude::last_assistant_text`).
pub fn plan(caps: Caps, ev: &Value) -> String {
    match given(ev) {
        Some(t) => t.to_string(),
        None => claude::last_assistant_text(transcript(caps, ev).unwrap_or_default().as_ref()),
    }
}

/// The event's own non-blank `last_assistant_message`.
fn given(ev: &Value) -> Option<&str> {
    ev.get("last_assistant_message").and_then(Value::as_str).filter(|t| !t.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Today's flags, pinned: changing one is a product decision with an evaluation behind it, never a
    /// side effect of a refactor.
    #[test]
    fn caps_are_todays() {
        let row = |n: &str| {
            let c = by_name(n).unwrap().caps();
            (c.prompt_context, c.tool_context, c.early_delivery, c.question_dialog, c.transcript, c.deny_capture, c.sends_pid)
        };
        assert_eq!(row("claude"), (true, true, true, true, Transcript::Claude, true, false));
        for n in ["omp", "opencode"] {
            assert_eq!(row(n), (true, true, false, false, Transcript::None, true, true), "{n}");
        }
        assert_eq!(row("codex"), (true, true, false, false, Transcript::None, false, false));
        assert_eq!(row("antigravity"), (true, false, true, false, Transcript::None, false, false));
        // None: the expert drone keeps inside Claude Code's 60 s, the model call its own limit; omp: its
        // 30 s handler limit less the adapter's margin; opencode and codex: the stop timeout borg sets.
        let budgets = [("claude", None), ("omp", Some(28)), ("opencode", Some(90)), ("codex", Some(90)), ("antigravity", Some(90)), ("sim", None)];
        let got: Vec<(&str, Option<u64>)> = ALL.iter().map(|h| (h.name(), h.caps().stop_budget.map(|d| d.as_secs()))).collect();
        assert_eq!(got, budgets, "every harness's stop budget");
        let Wiring::CommandHooks { timeouts, rewake, through_links, .. } = by_name("claude").unwrap().wiring() else { panic!("claude has command hooks") };
        assert_eq!((timeouts, rewake, through_links), (&[("stop", 90), ("wait", 604_800)][..], &["wait"][..], true), "a timeout on the stop and the waiter");
        let wakes: Vec<(&str, DroneWake)> = ALL.iter().map(|h| (h.name(), h.caps().drone_wake)).collect();
        assert_eq!(
            wakes,
            [
                ("claude", DroneWake::Rewake),
                ("omp", DroneWake::Plugin),
                ("opencode", DroneWake::Plugin),
                ("codex", DroneWake::Queue),
                ("antigravity", DroneWake::None),
                ("sim", DroneWake::Rewake)
            ]
        );
        // Claude Code's and Codex's own limit; omp and opencode set none: the guard, the strictest of those.
        let chars: Vec<(&str, usize)> = ALL.iter().map(|h| (h.name(), h.caps().context_chars())).collect();
        assert_eq!(chars, [("claude", 10_000), ("omp", 10_000), ("opencode", 10_000), ("codex", 10_000), ("antigravity", 10_000), ("sim", 10_000)]);
        let shapes: Vec<(&str, Shape)> =
            ALL.iter().filter_map(|h| if let Wiring::CommandHooks { shape, .. } = h.wiring() { Some((h.name(), shape)) } else { None }).collect();
        assert_eq!(shapes, [("claude", Shape::Claude), ("codex", Shape::Claude), ("antigravity", Shape::Grouped("borg")), ("sim", Shape::Claude)]);
        // Claude Code folds through borg's display hook, omp and opencode through their adapters; only
        // opencode's questions ask for the fenced declaration block its code-block renderer needs.
        let folds: Vec<(&str, AnswerFold, bool)> = ALL.iter().map(|h| (h.name(), h.caps().answer_fold, h.caps().declaration_fence)).collect();
        assert_eq!(
            folds,
            [
                ("claude", AnswerFold::DisplayHook, false),
                ("omp", AnswerFold::Adapter, false),
                ("opencode", AnswerFold::Adapter, true),
                ("codex", AnswerFold::None, false),
                ("antigravity", AnswerFold::None, false),
                ("sim", AnswerFold::None, false)
            ]
        );
    }

    /// Every harness's continuation is read back as the turn's round, with its text whole.
    #[test]
    fn every_harness_continue_stop_is_what_continues_reads() {
        let ev = serde_json::json!({"session_id": "s", "hook_event_name": "Stop"});
        for h in ALL {
            let out = h.continue_stop("the questions".into(), &ev);
            assert_eq!(continues(&out), Some("the questions"), "{}: {out}", h.name());
        }
    }

    /// The canonical block, byte for byte as every harness's hook or adapter has read it.
    #[test]
    fn the_canonical_block_is_its_decision_then_its_reason() {
        assert_eq!(block("two \"questions\"\n".into()).to_string(), r#"{"decision":"block","reason":"two \"questions\"\n"}"#);
    }

    #[test]
    fn a_stop_continues_by_a_block_or_a_stops_additional_context_and_by_nothing_else() {
        assert_eq!(continues(&serde_json::json!({"decision": "block", "reason": "r"})), Some("r"));
        assert_eq!(continues(&serde_json::json!({"decision": "block"})), Some(""), "a block holds the turn, reason or not");
        let ctx = serde_json::json!({"hookSpecificOutput": {"hookEventName": "Stop", "additionalContext": "q"}});
        assert_eq!(continues(&ctx), Some("q"));
        for ends in [
            serde_json::json!({}),
            Value::Null,
            serde_json::json!({"decision": "approve", "reason": "r"}),
            serde_json::json!({"continue": false, "stopReason": "paused"}),
            serde_json::json!({"systemMessage": "borg: 2 messages"}),
            serde_json::json!({"hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "additionalContext": "q"}}),
            serde_json::json!({"hookSpecificOutput": {"additionalContext": "q"}}),
            serde_json::json!({"hookSpecificOutput": {"hookEventName": "Stop"}}),
            serde_json::json!({"hookSpecificOutput": "Stop"}),
        ] {
            assert_eq!(continues(&ends), None, "{ends}");
        }
    }

    /// An adapter's stop budget is the one its budgets name, and only adapters have budgets.
    #[test]
    fn only_an_adapters_harness_has_budgets_and_its_stop_is_its_caps_budget() {
        for h in ALL {
            let adapter = matches!(h.wiring(), Wiring::AdapterFile { .. });
            assert_eq!(h.budgets().is_some(), adapter, "{}", h.name());
            if let Some(b) = h.budgets() {
                assert_eq!(h.caps().stop_budget, Some(b.stop), "{}", h.name());
                assert!(b.stop <= Duration::from_secs(STOP_TIMEOUT_S) && b.pre_tool <= b.prompt, "{}: {b:?}", h.name());
            }
        }
    }

    #[test]
    fn budgets_join_an_answer_only_when_an_adapter_asked() {
        let omp = by_name("omp").unwrap();
        let asked = serde_json::json!({"session_id": "s", "budgets": true});
        let b = omp.budgets().unwrap();
        let want = serde_json::json!({"prompt_ms": 5000, "pre_ms": 2000, "post_ms": 5000, "stop_ms": 28_000, "end_ms": 1500, "tail_chars": 4000});
        assert_eq!(b.json(), want);
        assert_eq!(with_budgets(omp, &asked, None), Some(serde_json::json!({"budgets": want})), "an answer of its own when borg says nothing");
        let block = serde_json::json!({"decision": "block", "reason": "r"});
        let both = with_budgets(omp, &asked, Some(block.clone())).unwrap();
        assert_eq!((&both["decision"], &both["reason"], &both["budgets"]), (&block["decision"], &block["reason"], &want), "added to the answer");
        let plain = serde_json::json!({"session_id": "s"});
        assert_eq!(with_budgets(omp, &plain, Some(block.clone())), Some(block.clone()), "not asked: as it was");
        assert_eq!(with_budgets(omp, &plain, None), None);
        assert_eq!(with_budgets(by_name("claude").unwrap(), &asked, None), None, "no adapter, no budgets");
    }

    /// The adapter's budgets before borg's first answer (its `FALLBACK`) are the ones that answer carries.
    #[test]
    fn each_adapters_fallback_budgets_are_its_harness_budgets() {
        for h in ALL {
            let Some(b) = h.budgets() else { continue };
            let src = h.wiring().adapter();
            let line = src.lines().find(|l| l.starts_with("const FALLBACK")).unwrap_or_else(|| panic!("{}: no `const FALLBACK` line", h.name()));
            let body = line.split_once('{').and_then(|(_, r)| r.split_once('}')).map(|(b, _)| b).unwrap_or_default();
            let pairs = body
                .split(',')
                .filter_map(|kv| kv.split_once(':'))
                .map(|(k, v)| (k.trim().to_string(), serde_json::json!(v.trim().replace('_', "").parse::<u64>().unwrap())));
            assert_eq!(Value::Object(pairs.collect()), b.json(), "{}'s adapter", h.name());
        }
    }

    /// No budget an answer carries is dead: each adapter's code (comments aside) reads every one, as the
    /// `within` of a call (`"end_ms"`) or off its budgets (`budgets.tail_chars`).
    #[test]
    fn each_adapter_reads_every_budget_borg_sends_it() {
        let mut adapters = 0;
        for h in ALL {
            let Some(b) = h.budgets() else { continue };
            adapters += 1;
            let code: String = h.wiring().adapter().lines().filter(|l| !["//", "/*", "*"].iter().any(|c| l.trim_start().starts_with(c))).collect();
            let sent = b.json();
            let keys: Vec<&String> = sent.as_object().map(|o| o.keys().collect()).unwrap_or_default();
            assert!(!keys.is_empty(), "{sent}");
            for k in keys {
                assert!(code.contains(&format!("\"{k}\"")) || code.contains(&format!("budgets.{k}")), "{}'s adapter never reads {k}", h.name());
            }
        }
        assert_eq!(adapters, 2, "omp and opencode");
    }

    /// The stop mark of a listening session (listen.rs) outlives every stop: it is sized from this.
    #[test]
    fn the_longest_stop_is_the_largest_budget_or_installed_timeout() {
        assert_eq!(longest_stop(), Duration::from_secs(STOP_TIMEOUT_S));
        for h in ALL {
            assert!(h.caps().stop_budget.unwrap_or(DEFAULT_STOP_BUDGET) <= longest_stop(), "{}", h.name());
        }
    }

    #[test]
    fn names_are_unique_and_found_and_sim_is_hidden() {
        for h in visible() {
            assert_eq!(by_name(h.name()).map(|x| x.name()), Some(h.name()));
        }
        assert_eq!(ALL.iter().filter(|h| ALL.iter().filter(|x| x.name() == h.name()).count() > 1).count(), 0);
        assert_eq!(names("|"), "claude|omp|opencode|codex|antigravity");
        assert!(ALL.iter().any(|h| h.name() == "sim" && h.hidden()));
        // Known by name only under TEST_ENV (conformance_cli.rs runs `borg` with and without it).
        assert_eq!(by_name("sim").is_some(), std::env::var_os(TEST_ENV).is_some());
        assert!(by_name("nope").is_none());
    }

    /// The four existing harnesses answer exactly as before `Harness::answer`: the answer's JSON on one
    /// line (main.rs appends the newline and exits 0); the adapter-only key only for an
    /// adapter; no answer, no output. Snapshots of every answer kind the core gives (hook.rs, msg.rs,
    /// steer.rs, listen.rs, `with_budgets`).
    #[test]
    fn the_existing_harnesses_answers_are_byte_identical() {
        let answers = [
            ("prompt", r#"{"hookSpecificOutput":{"hookEventName":"UserPromptSubmit","additionalContext":"[borg] lesson"}}"#),
            (
                "post_tool",
                r#"{"hookSpecificOutput":{"hookEventName":"PostToolUse","additionalContext":"[borg] Message from s1: hi"},"shown_ids":["m0123456789ab"]}"#,
            ),
            ("stop", r#"{"decision":"block","reason":"1. Does the drain keep its arc?"}"#),
            ("pre_tool", r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"[borg] paused"}}"#),
            ("stop", r#"{"listen":true}"#),
            ("prompt", r#"{"budgets":{"prompt_ms":5000,"pre_ms":2000,"post_ms":5000,"stop_ms":28000,"end_ms":1500,"tail_chars":4000}}"#),
        ];
        for name in ["claude", "codex", "omp", "opencode"] {
            let h = by_name(name).unwrap();
            let adapter = matches!(h.wiring(), Wiring::AdapterFile { .. });
            for (event, line) in answers {
                let out: Value = serde_json::from_str(line).unwrap();
                let want = if adapter { line.to_string() } else { line.replace(r#","shown_ids":["m0123456789ab"]"#, "") };
                assert_eq!(h.answer(event, out), Answer { stdout: Some(want) }, "{name} {event}");
            }
            assert_eq!(h.answer("stop", Value::Null), Answer::default(), "{name}: no answer, nothing printed");
        }
    }

    /// A harness started in another's shell inherits the outer one's variable: the nearer harness
    /// process names the session, whatever order the variables come in.
    #[test]
    fn the_nearest_harness_process_names_the_session() {
        let cands = vec![("c1".to_string(), "claude"), ("a1".to_string(), "antigravity")];
        let reversed: Vec<_> = cands.iter().rev().cloned().collect();
        let chain = |names: &[&str]| names.iter().map(|n| (*n).to_string()).collect::<Vec<_>>();
        // Either order of the session variables: only the walk's order names one.
        let pick = |names: &[&str]| {
            let (one, other) = (innermost(&cands, &chain(names)), innermost(&reversed, &chain(names)));
            assert_eq!(one, other, "{names:?}: the variables' order decides nothing");
            one.map(|(s, _)| s.as_str())
        };
        assert_eq!(pick(&["bash", "agy", "bash", "claude", "tmux: server"]), Some("a1"), "Antigravity (its CLI) inside Claude Code");
        assert_eq!(pick(&["sh", "claude", "bash", "agy"]), Some("c1"), "Claude Code inside Antigravity");
        assert_eq!(pick(&["bash", "node", "systemd"]), None, "no harness process: the caller decides");
        assert_eq!(pick(&["bash", "node", "zsh", "claude"]), None, "the inner harness shows under another name: not conclusive, the last hook touch decides");
        assert_eq!(pick(&[]), None);
        let codex = vec![("t1".to_string(), "codex")];
        assert_eq!(innermost(&codex, &chain(&["codex-linux-x64"])).map(|(s, _)| s.as_str()), Some("t1"), "a name's prefix");
    }

    #[test]
    fn the_transcript_is_read_only_where_the_harness_writes_one() {
        let ev = serde_json::json!({"transcript_path": "/nonexistent/t.jsonl", "last_assistant_message": ""});
        assert_eq!(transcript(by_name("claude").unwrap().caps(), &ev), Some("/nonexistent/t.jsonl"));
        assert_eq!(transcript(by_name("omp").unwrap().caps(), &ev), None);
        let msg = serde_json::json!({"last_assistant_message": "done"});
        assert_eq!(last_message(by_name("opencode").unwrap().caps(), &msg), "done");
    }

    #[test]
    fn a_plan_from_a_transcript_is_its_tail_and_a_given_message_is_whole() {
        let dir = std::env::temp_dir().join(format!("borg-harness-plan-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let t = dir.join("t.jsonl");
        let long = "x".repeat(2500);
        let line = serde_json::json!({"type": "assistant", "message": {"content": [{"type": "text", "text": long}]}});
        std::fs::write(&t, format!("{line}\n")).unwrap();
        let caps = by_name("claude").unwrap().caps();
        let ev = serde_json::json!({"transcript_path": t, "last_assistant_message": ""});
        assert_eq!((last_message(caps, &ev).len(), plan(caps, &ev).len()), (2500, 2000));
        let given = serde_json::json!({"transcript_path": t, "last_assistant_message": long});
        assert_eq!(plan(caps, &given).len(), 2500, "the event's own message is the plan, whole");
        let _ = std::fs::remove_dir_all(dir);
    }
}
