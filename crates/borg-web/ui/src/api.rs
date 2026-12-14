//! borg-web's JSON API, parsed into typed views, and the live change stream that keeps them fresh.

use std::collections::BTreeMap;

use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::Value;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;

use crate::util::day_num;

pub async fn get(url: String) -> Option<Value> {
    fetch(url).await.ok()
}

/// Why a GET gave no JSON.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Miss {
    /// 404: the server has no such view (older than the page) or no such collective.
    Gone,
    /// Anything else: a network error (the server restarting), a server error, a body that is not JSON.
    Failed,
}

/// The JSON body of a GET, or why there is none: a page tells an older server apart from a read that
/// failed this time.
pub async fn fetch(url: String) -> Result<Value, Miss> {
    let r = gloo_net::http::Request::get(&url).send().await.map_err(|_| Miss::Failed)?;
    match r.status() {
        404 => Err(Miss::Gone),
        _ if !r.ok() => Err(Miss::Failed),
        _ => r.json::<Value>().await.map_err(|_| Miss::Failed),
    }
}

/// The body of a GET as text, for a view that parses it borrowed (model.rs).
pub async fn text(url: String) -> Option<String> {
    let r = gloo_net::http::Request::get(&url).send().await.ok()?;
    if !r.ok() {
        return None;
    }
    r.text().await.ok()
}

/// POSTs `body` as JSON (a CORS preflight from any other site's page, which borg web never answers);
/// whether the server took it.
pub async fn post(url: String, body: &Value) -> bool {
    let Ok(req) = gloo_net::http::Request::post(&url).json(body) else { return false };
    req.send().await.is_ok_and(|r| r.ok())
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}

fn map(v: &Value) -> BTreeMap<String, f64> {
    v.as_object().into_iter().flatten().map(|(k, x)| (k.clone(), f(x))).collect()
}

/// Counts, cost and time of a set of events.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Totals {
    pub counts: BTreeMap<String, f64>,
    pub usd: f64,
    pub usd_by: BTreeMap<String, f64>,
    /// The conscience's check cost per mode (`hook` at the stop, `async` detached, `live` before 0.7.6):
    /// part of `usd`, never stacked with `usd_by`.
    pub usd_mode: BTreeMap<String, f64>,
    /// Events per `<kind>@<channel>` (`changed@live`, `block@stop`).
    pub channels: BTreeMap<String, f64>,
    pub dur_ms: f64,
}

impl Totals {
    fn parse(v: &Value) -> Self {
        Totals {
            counts: map(&v["counts"]),
            usd: f(&v["usd"]),
            usd_by: map(&v["usd_by"]),
            usd_mode: map(&v["usd_mode"]),
            channels: map(&v["channels"]),
            dur_ms: f(&v["dur_ms"]),
        }
    }

    pub fn n(&self, kind: &str) -> f64 {
        self.counts.get(kind).copied().unwrap_or(0.0)
    }

    /// Events of `kind` that came through `channel` (`live`, `stop`).
    pub fn via(&self, kind: &str, channel: &str) -> f64 {
        self.channels.get(&format!("{kind}@{channel}")).copied().unwrap_or(0.0)
    }

    pub fn add(&mut self, o: &Totals) {
        for (k, v) in &o.counts {
            *self.counts.entry(k.clone()).or_default() += v;
        }
        for (k, v) in &o.usd_by {
            *self.usd_by.entry(k.clone()).or_default() += v;
        }
        for (k, v) in &o.usd_mode {
            *self.usd_mode.entry(k.clone()).or_default() += v;
        }
        for (k, v) in &o.channels {
            *self.channels.entry(k.clone()).or_default() += v;
        }
        self.usd += o.usd;
        self.dur_ms += o.dur_ms;
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Day {
    pub day: i64,
    pub t: Totals,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Engineer {
    pub name: String,
    pub t: Totals,
    pub days: Vec<Day>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub totals: Totals,
    /// Every day from the first to the last, zero-filled.
    pub days: Vec<Day>,
    pub engineers: Vec<Engineer>,
    pub nodes: u64,
    /// `borg debug ope`'s support: logged Thompson decisions with a pool, asked lessons without p, asked
    /// records with p but no pool.
    pub ope: (u64, u64, u64),
}

impl Stats {
    /// The totals of the last `n` days (all days when fewer).
    pub fn last(&self, n: usize) -> Totals {
        let mut t = Totals::default();
        for d in self.days.iter().rev().take(n) {
            t.add(&d.t);
        }
        t
    }

    /// The totals of the `n` days before the last `n`.
    pub fn before_last(&self, n: usize) -> Totals {
        let mut t = Totals::default();
        for d in self.days.iter().rev().skip(n).take(n) {
            t.add(&d.t);
        }
        t
    }

    /// A kind's daily values over the last `n` days, oldest first.
    pub fn series(&self, kind: &str, n: usize) -> Vec<f64> {
        let k = self.days.len().saturating_sub(n);
        self.days[k..].iter().map(|d| d.t.n(kind)).collect()
    }
}

fn days(v: &Value) -> Vec<Day> {
    let mut parsed: Vec<Day> =
        v.as_array().into_iter().flatten().filter_map(|d| Some(Day { day: day_num(d["day"].as_str()?)?, t: Totals::parse(&d["totals"]) })).collect();
    parsed.sort_by_key(|d| d.day);
    // Zero-fill: a chart's x axis is time, not the days that happened to have events.
    let (Some(first), Some(last)) = (parsed.first().map(|d| d.day), parsed.last().map(|d| d.day)) else { return parsed };
    let by: BTreeMap<i64, Totals> = parsed.into_iter().map(|d| (d.day, d.t)).collect();
    (first..=last).map(|day| Day { day, t: by.get(&day).cloned().unwrap_or_default() }).collect()
}

pub fn parse_stats(v: &Value) -> Stats {
    let engineers = v["engineers"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| Engineer { name: s(&e["engineer"]), t: Totals::parse(&e["totals"]), days: days(&e["days"]) })
        .collect();
    let ope = &v["ope"];
    let n = |k: &str| ope[k].as_u64().unwrap_or(0);
    Stats {
        totals: Totals::parse(&v["totals"]),
        days: days(&v["days"]),
        engineers,
        nodes: v["nodes"].as_u64().unwrap_or(0),
        ope: (n("decisions"), n("no_p"), n("no_pool")),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lesson {
    pub id: String,
    pub question: String,
    pub situations: Vec<String>,
    pub consequence: String,
    pub area: String,
    pub scope: Vec<String>,
    pub source: String,
    pub origin_ms: f64,
    pub repo: String,
    pub version: u64,
    pub engineers: Vec<String>,
    pub activation: f64,
    pub changed: f64,
    pub ignored: f64,
    pub corrected: f64,
    /// Sessions whose work the engineer vetoed after it was shown (`borg no`).
    pub vetoed: f64,
    /// The weighted share of later fixes (or review findings) of decisions it was asked before.
    pub regretted: f64,
    /// Sessions whose own tests went green after it was asked.
    pub tested: f64,
    pub dormant: bool,
    pub consolidated: bool,
    pub usage: BTreeMap<String, f64>,
    /// Who hears it: empty for the team, `repo` for its repo only (reach.rs in borg).
    pub reach: String,
    /// Held by an outside store and no longer delivered to drones (`borg memory absorb`), from `/api/memory`.
    pub absorbed: Option<Absorbed>,
}

/// A lesson's absorb (borg memory_export.rs `Absorbed`) and its recurrence.
#[derive(Clone, Debug, PartialEq)]
pub struct Absorbed {
    /// The engineer's label of where it is held now: shown as given, never read.
    pub note: String,
    pub ms: f64,
    pub by: String,
    /// Corrections merged into the lesson since its absorb; None when the export cannot tell.
    pub recurrence: Option<f64>,
}

/// The absorbed lessons of an `/api/memory` document, by id.
pub fn parse_absorbed(v: &Value) -> BTreeMap<String, Absorbed> {
    v["lessons"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|l| l["absorbed"].is_object())
        .map(|l| {
            let a = &l["absorbed"];
            (s(&l["id"]), Absorbed { note: s(&a["note"]), ms: f(&a["ms"]), by: s(&a["by"]), recurrence: l["recurrence"].as_f64() })
        })
        .collect()
}

impl Lesson {
    /// The system it belongs to: its first scope, or "general".
    pub fn system(&self) -> String {
        self.scope.first().cloned().unwrap_or_else(|| "general".into())
    }

    pub fn area(&self) -> String {
        if self.area.is_empty() { "other".into() } else { self.area.clone() }
    }

    /// Mean of the usefulness belief (memory.rs: Beta(1 + changed + ½ tested, 1 + ignored + 2 corrected
    /// + 3 vetoed + regretted)).
    pub fn usefulness(&self) -> f64 {
        let a = 1.0 + self.changed + 0.5 * self.tested;
        let b = 1.0 + self.ignored + 2.0 * self.corrected + 3.0 * self.vetoed + self.regretted;
        a / (a + b)
    }

    /// Times asked: in a turn-end block, or with the next prompt (a detached check's, or a live check's
    /// before 0.7.6).
    pub fn asked(&self) -> f64 {
        self.usage.get("block").copied().unwrap_or(0.0) + self.usage.get("live_ask").copied().unwrap_or(0.0)
    }

    pub fn source_label(&self) -> &'static str {
        match self.source.as_str() {
            "import" => "imported",
            "queen" => "queen answer",
            _ => "learned in session",
        }
    }

    /// Words the search box matches against (an absorbed lesson's note too).
    pub fn haystack(&self) -> String {
        let mut h =
            format!("{} {} {} {} {} {}", self.question, self.consequence, self.situations.join(" "), self.scope.join(" "), self.area, self.engineers.join(" "));
        if let Some(a) = &self.absorbed {
            h = format!("{h} {}", a.note);
        }
        h.to_lowercase()
    }
}

/// The lessons of `/api/lessons`, each marked with its absorb from `memory` (`parse_absorbed`).
pub fn parse_lessons(v: &Value, memory: &BTreeMap<String, Absorbed>) -> Vec<Lesson> {
    v["lessons"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|l| Lesson {
            id: s(&l["id"]),
            question: s(&l["question"]),
            situations: strs(&l["situations"]),
            consequence: s(&l["consequence"]),
            area: s(&l["area"]),
            scope: strs(&l["scope"]),
            source: s(&l["source"]),
            origin_ms: f(&l["origin_ms"]),
            repo: s(&l["repo"]),
            version: l["version"].as_u64().unwrap_or(1),
            engineers: strs(&l["engineers"]),
            activation: f(&l["activation"]),
            changed: f(&l["changed"]),
            ignored: f(&l["ignored"]),
            corrected: f(&l["corrected"]),
            vetoed: f(&l["vetoed"]),
            regretted: f(&l["regretted"]),
            tested: f(&l["tested"]),
            dormant: l["dormant"].as_bool().unwrap_or(false),
            consolidated: l["consolidated"].as_bool().unwrap_or(false),
            usage: map(&l["usage"]),
            reach: s(&l["reach"]),
            absorbed: memory.get(&s(&l["id"])).cloned(),
        })
        // In lessons.jsonl a personal lesson is a tombstone (the lesson itself stays in the store's
        // local personal.jsonl, never served here): nothing to show.
        .filter(|l| l.reach != "personal")
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct FeedEvent {
    pub ms: f64,
    pub kind: String,
    pub engineer: String,
    pub repo: String,
    pub lessons: Vec<String>,
    pub n: f64,
    pub usd: f64,
    pub dur_ms: f64,
    pub why: String,
    pub text: String,
    /// On a correction: the harness (and version) whose transcript it was read from; empty when a hook
    /// captured it, or an import from before 0.7.2.
    pub source: String,
}

pub fn parse_feed(v: &Value) -> Vec<FeedEvent> {
    v["events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| FeedEvent {
            ms: f(&e["ms"]),
            kind: s(&e["kind"]),
            engineer: s(&e["engineer"]),
            repo: s(&e["repo"]),
            lessons: strs(&e["lessons"]),
            n: f(&e["n"]),
            usd: f(&e["usd"]),
            dur_ms: f(&e["dur_ms"]),
            why: s(&e["why"]),
            text: s(&e["text"]),
            source: s(&e["source"]),
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct QueenEntry {
    pub id: String,
    pub question: String,
    pub options: Vec<String>,
    pub default: String,
    pub answer: String,
    pub answered_by: String,
    pub answered_ms: f64,
    pub ms: f64,
    pub dismissed: bool,
    pub repo: String,
    pub kind: String,
    pub engineer: String,
}

impl QueenEntry {
    pub fn state(&self) -> &'static str {
        if self.dismissed {
            "dismissed"
        } else if !self.answer.is_empty() {
            "answered"
        } else {
            "open"
        }
    }
}

fn option_text(v: &Value) -> String {
    match v {
        Value::String(t) => t.clone(),
        Value::Object(o) => o.get("label").or_else(|| o.get("text")).and_then(Value::as_str).unwrap_or_default().to_string(),
        _ => String::new(),
    }
}

pub fn parse_queen(v: &Value) -> Vec<QueenEntry> {
    v["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|q| QueenEntry {
            id: s(&q["id"]),
            question: s(&q["question"]),
            options: q["options"].as_array().into_iter().flatten().map(option_text).filter(|t| !t.is_empty()).collect(),
            default: match &q["default"] {
                Value::String(t) => t.clone(),
                other => option_text(other),
            },
            answer: s(&q["answer"]),
            answered_by: s(&q["answered_by"]),
            answered_ms: f(&q["answered_ms"]),
            ms: f(&q["ms"]),
            dismissed: q["dismissed"].as_bool().unwrap_or(false) || q["dismissed"].is_string(),
            repo: s(&q["repo"]),
            kind: s(&q["kind"]),
            engineer: s(&q["engineer"]),
        })
        .collect()
}

/// The queen's attention reward (borg escalation.rs), the team's: escalations answered "no" (+1),
/// rubber-stamped (−alpha), and "no"s after merge never escalated (−beta).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Attention {
    pub answered: f64,
    pub no: f64,
    pub stamps: f64,
    pub missed: f64,
    /// The share of answered escalations that ended in a "no"; None before any answer.
    pub share: Option<f64>,
    pub reward: f64,
    pub alpha: f64,
    pub beta: f64,
    /// The server sent it (an older one does not).
    pub known: bool,
}

pub fn parse_attention(v: &Value) -> Attention {
    let a = &v["attention"];
    Attention {
        answered: f(&a["answered"]),
        no: f(&a["no"]),
        stamps: f(&a["stamps"]),
        missed: f(&a["missed"]),
        share: a["share"].as_f64(),
        reward: f(&a["reward"]),
        alpha: f(&a["alpha"]),
        beta: f(&a["beta"]),
        known: a.is_object(),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Drone {
    /// Its label, "Ann Example · borg-ai · claude" (borg top.rs `label`), and its number, the handle
    /// `borg tell` and `borg pause` take.
    pub designation: String,
    pub number: f64,
    pub state: String,
    pub paused: bool,
    pub engineer: String,
    pub repo: String,
    pub prompt: String,
    pub files: Vec<String>,
    pub harness: String,
    pub started: f64,
    pub ms: f64,
    pub remote: bool,
    /// The node it runs on (empty: this one) and its session, which hand-offs name.
    pub node: String,
    pub session: String,
    /// The machine it runs on, by hostname (empty: this one).
    pub host: String,
    /// Messages not shown to it yet; `None` for a remote drone (its reads are claimed on its node).
    pub unread: Option<f64>,
}

pub fn parse_drones(v: &Value) -> Vec<Drone> {
    v["drones"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|d| Drone {
            designation: s(&d["designation"]),
            number: f(&d["number"]),
            state: s(&d["state"]),
            paused: d["paused"].as_bool().unwrap_or(false),
            engineer: s(&d["engineer"]),
            repo: s(&d["repo"]),
            prompt: s(&d["prompt"]),
            files: strs(&d["files"]),
            harness: s(&d["harness"]),
            started: f(&d["started"]),
            ms: f(&d["ms"]),
            remote: !s(&d["node"]).is_empty(),
            node: s(&d["node"]),
            session: s(&d["session"]),
            host: s(&d["host"]),
            unread: d["unread"].as_f64(),
        })
        .collect()
}

/// A hand-off (borg handoff/), as `/api/handoffs` lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct HandOff {
    pub id: String,
    /// `open`, `asked`, `declined`, `contested`, `taken` or `taken back`.
    pub state: String,
    pub engineer: String,
    pub node: String,
    pub session: String,
    pub repos: Vec<String>,
    pub note: String,
    /// The offering node's clock; 0 when its line names none.
    pub ms: f64,
    /// Whom it asks, empty for none.
    pub to: String,
    /// Who took it (engineer, node, session), when a claim holds.
    pub by: Option<(String, String, String)>,
    pub claim: String,
    /// Whether the remote was seen holding the claim (else a line says so).
    pub confirmed: bool,
    pub declined: Vec<String>,
    /// Engineers with a machine that could take it.
    pub takers: Vec<String>,
    /// Whether this machine refuses the original's edits.
    pub fenced: bool,
}

/// A machine of the team as the presence shows it: who works on it, its borg and the repos it holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Host {
    pub node: String,
    /// Its hostname; empty from a borg before 0.9.
    pub host: String,
    pub engineers: Vec<String>,
    /// Empty for a borg that tells no machine record (one without hand-offs).
    pub borg: String,
    pub handoff: f64,
    pub repos: Vec<String>,
}

/// `/api/handoffs`: this node's key, the hand-offs and the machines.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HandOffs {
    pub here: String,
    pub list: Vec<HandOff>,
    pub hosts: Vec<Host>,
}

pub fn parse_handoffs(v: &Value) -> HandOffs {
    HandOffs {
        here: s(&v["here"]),
        list: list(&v["handoffs"], |h| HandOff {
            id: s(&h["id"]),
            state: s(&h["state"]),
            engineer: s(&h["engineer"]),
            node: s(&h["node"]),
            session: s(&h["session"]),
            repos: strs(&h["repos"]),
            note: s(&h["note"]),
            ms: f(&h["ms"]),
            to: s(&h["to"]),
            by: h["by"].as_object().map(|_| (s(&h["by"]["engineer"]), s(&h["by"]["node"]), s(&h["by"]["session"]))),
            claim: s(&h["claim"]),
            confirmed: h["confirmed"].as_bool().unwrap_or(false),
            declined: list(&h["declined"], |d| s(&d["engineer"])),
            takers: strs(&h["takers"]),
            fenced: h["fenced"].as_bool().unwrap_or(false),
        }),
        hosts: list(&v["machines"], |m| Host {
            node: s(&m["node"]),
            host: s(&m["host"]),
            engineers: strs(&m["engineers"]),
            borg: s(&m["borg"]),
            handoff: f(&m["handoff"]),
            repos: strs(&m["repos"]),
        }),
    }
}

/// A message between sessions (borg msg.rs), as `/api/messages` lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub id: String,
    /// `tell` or `ask`.
    pub kind: String,
    /// The sender and recipient as `borg top` names them (a drone's label, `all`, the engineer by name);
    /// a sender from another node with that node's machine.
    pub from: String,
    pub to: String,
    /// What the recipient is, as borg msg.rs `Address` parses it: `all`, `engineer` or `session`.
    pub to_kind: String,
    pub harness: String,
    pub re: String,
    pub ms: f64,
    pub text: String,
    /// How many sessions on this node it was shown to.
    pub shown_to: f64,
    /// How many running sessions on this node it still waits for (a broadcast can wait for several);
    /// the rows sum to the view's unread total.
    pub unread: f64,
    /// The sender's session id, or its engineer address, to answer with `borg tell`.
    pub by: String,
    /// Whether it was sent from this machine.
    pub mine: bool,
    /// The sender's stable key: `<session>@<node>` or the engineer address.
    pub from_key: String,
    /// The recipient's conversation key: `<session>@<node>`, `engineer`, or the broadcast address.
    pub to_key: String,
    /// The conversation it belongs to: the sorted participant pair, or the broadcast address.
    pub conversation: String,
    /// `broadcast`, `engineer`, `read`, `unread`, `missed` or `elsewhere`.
    pub status: String,
    /// The sender's repo, when borg top lists it.
    pub from_repo: String,
    /// The sender's engineer, by name.
    pub from_engineer: String,
    /// The sender's presence state (`working`, `waiting`, `idle`, `ended`).
    pub from_state: String,
    /// The recipient's repo, when borg top lists it.
    pub to_repo: String,
    /// The recipient's engineer, by name.
    pub to_engineer: String,
    /// The recipient's presence state.
    pub to_state: String,
}

pub fn parse_messages(v: &Value) -> Vec<Message> {
    v["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| Message {
            id: s(&m["id"]),
            kind: s(&m["kind"]),
            from: s(&m["from"]),
            to: s(&m["to_name"]),
            to_kind: s(&m["to_kind"]),
            harness: s(&m["harness"]),
            re: s(&m["re"]),
            ms: f(&m["ms"]),
            text: s(&m["text"]),
            shown_to: f(&m["shown_to"]),
            // An older borg web sends no count: its direct `unread` status is one waiting session.
            unread: m["unread"].as_f64().unwrap_or(if m["status"] == "unread" { 1.0 } else { 0.0 }),
            by: s(&m["by"]),
            mine: m["mine"].as_bool().unwrap_or(false),
            from_key: s(&m["from_key"]),
            to_key: s(&m["to_key"]),
            conversation: s(&m["conversation"]),
            status: s(&m["status"]),
            from_repo: s(&m["from_repo"]),
            from_engineer: s(&m["from_engineer"]),
            from_state: s(&m["from_state"]),
            to_repo: s(&m["to_repo"]),
            to_engineer: s(&m["to_engineer"]),
            to_state: s(&m["to_state"]),
        })
        .map(|mut m| {
            // An older borg web sends none of the keys: fall back to the names it does send.
            if m.from_key.is_empty() {
                m.from_key = m.from.clone();
            }
            if m.to_key.is_empty() {
                m.to_key = m.to.clone();
            }
            if m.conversation.is_empty() {
                m.conversation = format!("{} {}", m.from, m.to);
            }
            m
        })
        .collect()
}

/// A member of the collective by version, as `/api/update` lists it (borg protocol.rs).
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    /// Its engineer when known, else its short node key.
    pub name: String,
    /// Its borg version; empty when it sent none (older than 0.7).
    pub borg: String,
    /// The protocol its last session agreed on, or the one it speaks when nothing syncs with it.
    pub protocol: f64,
    /// False when nothing syncs with it: it speaks a protocol this node does not.
    pub syncs: bool,
    /// What it misses on an older protocol, or why nothing syncs; empty on this node's footing.
    pub note: String,
}

/// borg itself (`/api/update`): this borg, the last release check and the members by version.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Update {
    pub borg: String,
    /// This node's mesh protocol (`borg/mesh/<n>`).
    pub protocol: f64,
    /// The latest release; empty before the first check.
    pub latest: String,
    pub checked_ms: f64,
    pub error: String,
    /// A newer release exists (and the check is on).
    pub update: bool,
    pub members: Vec<Member>,
}

impl Update {
    /// The members whose protocol differs from this node's: on an older one, or one nothing syncs with.
    pub fn differ(&self) -> Vec<&Member> {
        self.members.iter().filter(|m| !m.syncs || m.protocol != self.protocol).collect()
    }

    /// Whether the page shows its banner: a newer release, or a member on another protocol.
    pub fn shown(&self) -> bool {
        self.update || !self.differ().is_empty()
    }
}

pub fn parse_update(v: &Value) -> Update {
    Update {
        borg: s(&v["borg"]),
        protocol: f(&v["protocol"]),
        latest: s(&v["latest"]),
        checked_ms: f(&v["checked_ms"]),
        error: s(&v["error"]),
        update: v["update"].as_bool().unwrap_or(false),
        members: v["members"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| Member {
                name: s(&m["name"]),
                borg: s(&m["borg"]),
                protocol: f(&m["protocol"]),
                syncs: m["syncs"].as_bool().unwrap_or(true),
                note: s(&m["note"]),
            })
            .collect(),
    }
}

/// A named share, `part` of `whole`: a deviation from the fixed rule, a label rate.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Count {
    pub name: String,
    pub part: f64,
    pub whole: f64,
}

/// One cost source's spend over the sessions folded.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spend {
    pub source: String,
    pub calls: f64,
    /// Extra rounds it cost the sessions (a stop block is one).
    pub rounds: f64,
    pub usd: f64,
}

/// An engineer's budget for the collective: pool tokens per session, those read per session, and the
/// price per pool token the policy weighs a larger pool against.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Budget {
    pub tokens: f64,
    pub spent: f64,
    pub price: f64,
}

/// An effect and its interval, as the policy reports them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Estimate {
    pub name: String,
    /// `points` (percentage points of P(changed and avoids)), `coefficient` (a value-model
    /// coefficient, logit scale) or `logit` (a spread).
    pub unit: String,
    pub mean: f64,
    pub lo: f64,
    pub hi: f64,
    pub n: f64,
}

/// The monitor's weighted estimate (the auto-revert's evidence) and how far it can be trusted.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Evaluation {
    /// The learned policy's sessions it read.
    pub sessions: f64,
    /// Per apply, (policy − fixed rule) + α × the fixed rule's value, and its upper bound (None until
    /// enough sessions): below 0 the store reverts to the fixed rule.
    pub mean: f64,
    pub ucb: Option<f64>,
    /// The labelled units weighed, their effective number, the largest weight against the mean, and the
    /// units whose weight was truncated.
    pub units: f64,
    pub ess: f64,
    pub max_weight: f64,
    pub truncated: f64,
}

/// The delivery rates the fit learned: a stop's and a live check's free lesson delivered, a live
/// question delivered (`ask_live`), which weigh a route's value; a lesson a live check left for later
/// delivered later and a live question still waiting at the stop (`later`, `wait`, only shown).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rates {
    pub free_stop: f64,
    pub free_live: f64,
    pub ask_live: f64,
    pub later: f64,
    pub wait: f64,
}

/// What the checks measure for the learned policy at no cost to the fixed rule's quality: the placebos
/// drawn (applies no route delivered, judged blindly) and those judged; of them the ones withheld from a
/// delivery (0.10.0), the mean chance of being withheld over the lessons with one (`pw`: ψ thinned by the
/// subsets the gate refuses; 0: none or an older server), and the withheld ones whose point arose
/// against the number that makes the lift readout due (0: an older server).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Measurement {
    pub placebos: f64,
    pub judged: f64,
    pub withheld: f64,
    pub psi: f64,
    pub arisen: f64,
    pub arisen_needed: f64,
    pub tail_shown: f64,
    pub tail_applied: f64,
    /// The judged placebos needed before not now is learned (0: an older server, which names none).
    pub placebos_needed: f64,
}

/// The pool's yield at fill positions `from..to` (0 first).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Yield {
    pub from: f64,
    pub to: f64,
    pub shown: f64,
    pub applied: f64,
    pub rate: f64,
}

/// One harness's check latency against its stop budget (None: it names none).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Latency {
    pub harness: String,
    pub checks: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub budget_ms: Option<f64>,
    pub over: f64,
    /// The newest check's time (epoch ms; 0: none logged one).
    pub last_ms: f64,
}

/// The learned policy's randomised question-count test (borg top.rs `Test`), all-time as the summary
/// counts it: the risk share in force (`set`: the collective's own, else the default), the checks the
/// test drew a count for (played or refused by the gate), of them the controls (s the fixed rule's own
/// count) and those the gate refused, the sessions with one, and per k the draws of each s.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Test {
    pub risk: f64,
    pub set: bool,
    pub ran: f64,
    pub control: f64,
    pub refused: f64,
    pub sessions: f64,
    /// Of `ran`, the drawn checks the summary still holds, which the readout's estimates read:
    /// compaction drops the oldest checks, never the counts.
    pub kept: f64,
    pub by_k: Vec<Draws>,
    /// The readout: due after `due_checks` checks drawn in `due_min_sessions` sessions with one, or
    /// `due_sessions` sessions alone (amendment 2026-10-31), and only then
    /// estimated: per number asked, the share of judged questions that changed the work (`percent
    /// changed`), and a grade 2 asked against handed over (`points changed`).
    pub due: bool,
    pub due_checks: f64,
    pub due_sessions: f64,
    pub due_min_sessions: f64,
    pub dilution: Vec<Estimate>,
    pub ask_free: Option<Estimate>,
}

/// The test's checks at one k: how often each s from 0 to k was drawn, and those refused at that k.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draws {
    pub k: f64,
    pub draws: Vec<f64>,
    pub refused: f64,
}

/// Lesson selection as borg's monitor reads it from the store's selection summary (`/api/select`, borg
/// top.rs `Selection`). An empty section is not measured yet, never a 0.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    /// The policy in force (`fixed`, `learned`, `cap`, `attention`), the one a hook runs without a switch,
    /// and what decides (the policy, or `reverted`).
    pub policy: String,
    pub default: String,
    pub source: String,
    /// The conservative gate's budget: the quality the learned policy may still risk below the fixed rule.
    pub gate: f64,
    /// The gate's two parts: the allowance the fixed rule's value accrued and the ledger's 5% quantile.
    /// A gate of 0 with an allowance is spent, not a cold start.
    pub allowance: f64,
    pub ledger: f64,
    pub fit: String,
    pub checks: f64,
    pub sessions: f64,
    pub deviations: Vec<Count>,
    /// Per reason a learned decision fell back to the fixed rule (`lock_busy`, `lock_failed`,
    /// `unrecorded`), of the graded checks folded.
    pub fallbacks: Vec<Count>,
    pub spend: Vec<Spend>,
    /// Only where an engineer set one.
    pub budget: Option<Budget>,
    pub effects: Vec<Estimate>,
    /// In session ticks; `Some(0)`: no forgetting.
    pub half_life: Option<f64>,
    pub labels: Vec<Count>,
    pub declaration: Option<Estimate>,
    /// None before a fit.
    pub delivery: Option<Rates>,
    pub evaluation: Option<Evaluation>,
    /// None before a graded check is folded.
    pub measurement: Option<Measurement>,
    pub pool: Vec<Yield>,
    pub latency: Vec<Latency>,
    /// None under another policy while the summary counts none of the test's checks.
    pub test: Option<Test>,
    /// Label health: the judge's effective length per model, the session-end judge's budget (borg
    /// judge_length.rs).
    pub judge: Vec<JudgeLength>,
    /// The pool's exploration share (0: off), and the miss causes of the pool log (borg pools.rs
    /// `Misses`); None before a detached check logged its pool.
    pub boundary: f64,
    pub misses: Option<Misses>,
}

/// A store's ranking (borg top.rs `Ranking`): the order its pools fill in, what it was fit on, how far it
/// moved the pools from today's order, and its value against today's once measured.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ranking {
    /// Whether the pools fill in the learned order (borg rank.rs `RankModel::in_use`); else why today's
    /// does (borg top.rs `today_because`: no change label yet, a failed fit, or measured worse), and
    /// whether that is a revert.
    pub learned: bool,
    pub because: Option<String>,
    pub reverted: bool,
    pub half_life: Option<f64>,
    pub moved: f64,
    pub features: f64,
    pub sessions: f64,
    /// The shown lessons the fit read, the rows it fit (every positive and the sampled negatives), the
    /// changes among them, and whether the fit converged.
    pub shown: f64,
    pub rows: f64,
    pub positives: f64,
    pub converged: bool,
    /// When it was fit (epoch ms; 0: the server names no time).
    pub at_ms: f64,
    pub checks: f64,
    pub differs: f64,
    /// The orders that filled the pools against today's since a learned one first did: logged − today
    /// in changes per check (`n` the checks), measured at the refit.
    pub value: Option<Estimate>,
}

/// The pool log's miss causes (borg pools.rs `Misses`): of the first applies at grade ≥ 2, those the fill
/// order ranked low, per cause; the log's size.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Misses {
    pub bytes: f64,
    pub checks: f64,
    pub positives: f64,
    pub low: f64,
    pub drawn: f64,
    pub causes: Vec<(String, f64)>,
}

/// One judge's effective length (borg judge_length.rs `Length`): the session-end budget, whether it is
/// still the start, the line a step must hold, the answered share per prompt-size step, and the step a
/// share of passes explores with that share.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JudgeLength {
    pub model: String,
    pub chars: f64,
    pub start: bool,
    pub line: Option<f64>,
    pub steps: Vec<JudgeStep>,
    pub explore: Option<f64>,
    pub psi: f64,
}

/// One prompt-size step: prompts up to `upto` characters, the lessons sent and answered (a verdict
/// other than unclear), the share's 95% interval, and what it decided (`reference`, `below`, `holds`,
/// `fails`, `open`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JudgeStep {
    pub upto: f64,
    pub sent: f64,
    pub answered: f64,
    /// The judge calls that sent them.
    pub calls: f64,
    pub lo: f64,
    pub hi: f64,
    pub decision: String,
}

fn list<T>(v: &Value, one: impl Fn(&Value) -> T) -> Vec<T> {
    v.as_array().into_iter().flatten().map(one).collect()
}

fn count(c: &Value) -> Count {
    Count { name: s(&c["name"]), part: f(&c["part"]), whole: f(&c["whole"]) }
}

fn estimate(e: &Value) -> Estimate {
    Estimate { name: s(&e["name"]), unit: s(&e["unit"]), mean: f(&e["mean"]), lo: f(&e["lo"]), hi: f(&e["hi"]), n: f(&e["n"]) }
}

pub fn parse_select(v: &Value) -> Selection {
    let x = &v["selection"];
    Selection {
        policy: s(&x["policy"]),
        default: s(&x["default"]),
        source: s(&x["source"]),
        gate: f(&x["gate"]),
        allowance: f(&x["allowance"]),
        ledger: f(&x["ledger"]),
        fit: s(&x["fit"]),
        checks: f(&x["checks"]),
        sessions: f(&x["sessions"]),
        deviations: list(&x["deviations"], count),
        fallbacks: list(&x["fallbacks"], count),
        spend: list(&x["spend"], |c| Spend { source: s(&c["source"]), calls: f(&c["calls"]), rounds: f(&c["rounds"]), usd: f(&c["usd"]) }),
        budget: x["budget"].as_object().map(|_| {
            let b = &x["budget"];
            Budget { tokens: f(&b["tokens"]), spent: f(&b["spent"]), price: f(&b["price"]) }
        }),
        effects: list(&x["effects"], estimate),
        half_life: x["half_life"].as_f64(),
        labels: list(&x["labels"], count),
        declaration: x["declaration"].as_object().map(|_| estimate(&x["declaration"])),
        delivery: x["delivery"].as_object().map(|_| {
            let r = &x["delivery"];
            Rates { free_stop: f(&r["free_stop"]), free_live: f(&r["free_live"]), ask_live: f(&r["ask_live"]), later: f(&r["later"]), wait: f(&r["wait"]) }
        }),
        evaluation: x["evaluation"].as_object().map(|_| {
            let e = &x["evaluation"];
            Evaluation {
                sessions: f(&e["sessions"]),
                mean: f(&e["mean"]),
                ucb: e["ucb"].as_f64(),
                units: f(&e["units"]),
                ess: f(&e["ess"]),
                max_weight: f(&e["max_weight"]),
                truncated: f(&e["truncated"]),
            }
        }),
        measurement: x["measurement"].as_object().map(|_| {
            let m = &x["measurement"];
            Measurement {
                placebos: f(&m["placebos"]),
                judged: f(&m["judged"]),
                withheld: f(&m["withheld"]),
                psi: f(&m["psi"]),
                arisen: f(&m["arisen"]),
                arisen_needed: f(&m["arisen_needed"]),
                tail_shown: f(&m["tail_shown"]),
                tail_applied: f(&m["tail_applied"]),
                placebos_needed: f(&m["placebos_needed"]),
            }
        }),
        pool: list(&x["pool"], |y| Yield { from: f(&y["from"]), to: f(&y["to"]), shown: f(&y["shown"]), applied: f(&y["applied"]), rate: f(&y["rate"]) }),
        latency: list(&x["latency"], |l| Latency {
            harness: s(&l["harness"]),
            checks: f(&l["checks"]),
            p50_ms: f(&l["p50_ms"]),
            p95_ms: f(&l["p95_ms"]),
            budget_ms: l["budget_ms"].as_f64(),
            over: f(&l["over"]),
            last_ms: f(&l["last_ms"]),
        }),
        judge: list(&x["judge"], |j| JudgeLength {
            model: s(&j["model"]),
            chars: f(&j["chars"]),
            start: j["start"].as_bool().unwrap_or(false),
            line: j["line"].as_f64(),
            steps: list(&j["steps"], |t| JudgeStep {
                upto: f(&t["upto"]),
                sent: f(&t["sent"]),
                answered: f(&t["answered"]),
                calls: f(&t["calls"]),
                lo: f(&t["lo"]),
                hi: f(&t["hi"]),
                decision: s(&t["decision"]),
            }),
            explore: j["explore"].as_f64(),
            psi: f(&j["psi"]),
        }),
        test: x["test"].as_object().map(|_| {
            let t = &x["test"];
            Test {
                risk: f(&t["risk"]),
                set: t["set"].as_bool().unwrap_or(false),
                ran: f(&t["ran"]),
                control: f(&t["control"]),
                refused: f(&t["refused"]),
                sessions: f(&t["sessions"]),
                kept: f(&t["kept"]),
                by_k: list(&t["by_k"], |d| Draws { k: f(&d["k"]), draws: list(&d["draws"], f), refused: f(&d["refused"]) }),
                due: t["due"].as_bool().unwrap_or(false),
                due_checks: f(&t["due_checks"]),
                due_sessions: f(&t["due_sessions"]),
                due_min_sessions: f(&t["due_min_sessions"]),
                dilution: list(&t["dilution"], estimate),
                ask_free: t["ask_free"].as_object().map(|_| estimate(&t["ask_free"])),
            }
        }),
        boundary: f(&x["boundary"]),
        misses: x["misses"].as_object().map(|_| {
            let m = &x["misses"];
            Misses {
                bytes: f(&m["at"]),
                checks: f(&m["checks"]),
                positives: f(&m["positives"]),
                low: f(&m["low"]),
                drawn: f(&m["drawn"]),
                causes: list(&m["causes"], |c| (s(&c[0]), f(&c[1]))),
            }
        }),
    }
}

/// A store's ranking as borg top.rs serialises it (`Ranking`, also `/api/select`'s `selection.ranking`);
/// None for null (no model) or anything else that is not an object.
fn ranking(r: &Value) -> Option<Ranking> {
    r.as_object()?;
    Some(Ranking {
        learned: r["learned"].as_bool().unwrap_or(false),
        because: r["because"].as_str().map(str::to_string),
        reverted: r["reverted"].as_bool().unwrap_or(false),
        half_life: r["half_life"].as_f64(),
        moved: f(&r["moved"]),
        features: f(&r["features"]),
        sessions: f(&r["sessions"]),
        shown: f(&r["shown"]),
        rows: f(&r["rows"]),
        positives: f(&r["positives"]),
        converged: r["converged"].as_bool().unwrap_or(true),
        at_ms: f(&r["at_ms"]),
        checks: f(&r["checks"]),
        differs: f(&r["differs"]),
        value: r["value"].as_object().map(|_| estimate(&r["value"])),
    })
}

/// A mean and its 95% interval.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Band {
    pub mean: f64,
    pub lo: f64,
    pub hi: f64,
}

fn band(v: &Value) -> Band {
    Band { mean: f(&v["mean"]), lo: f(&v["lo"]), hi: f(&v["hi"]) }
}

/// The learned order's live value (borg rank_ope.rs `monitor`): logged − today in changes per check over
/// the checks a learned order filled in the newest sessions the fit reads, with its 95% interval; today's
/// own mean changes per check on those checks, and how many checks, sessions and differing sessions.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OrderValue {
    pub gain: Band,
    pub today: f64,
    pub checks: f64,
    pub sessions: f64,
    pub differed: f64,
}

/// The running sum of logged − today since a learned order first filled a list: after `n` checks, `v`
/// and its 95% session-bootstrap interval.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cumulative {
    pub ms: f64,
    pub n: f64,
    pub v: f64,
    pub lo: f64,
    pub hi: f64,
}

/// One UTC week of the whole pool log: its checks and sessions, those a learned order filled, and the
/// value per check of the order that filled them (`used`) and of today's (`today`, the same checks).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Week {
    pub start_ms: f64,
    pub checks: f64,
    pub learned: f64,
    pub sessions: f64,
    pub used: Band,
    pub today: Band,
}

/// One ranking factor (borg rank.rs `NAMES`): the change in ln(priority per token) a typical step in it
/// (`step`) causes in today's order and in the learned one, and the learned effect's standard deviation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Factor {
    pub name: String,
    pub today: f64,
    pub learned: f64,
    pub sd: f64,
    pub step: f64,
}

/// One lesson of a pool check: its 0-based place in today's order and in the order that filled, its
/// tokens, how it was shown (borg pools.rs role: 0 not, 1 the list, 2 and 3 a random draw past it) and
/// graded, whether it changed the work, and whether each order's list (the budget filled) holds it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PoolMember {
    pub id: String,
    pub today: f64,
    pub learned: f64,
    pub tokens: f64,
    pub role: u8,
    pub grade: u8,
    pub changed: bool,
    pub in_today: bool,
    pub in_learned: bool,
}

/// A pool check a learned order filled: its token budget, whether its list differs from today's, and
/// its lessons.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PoolCheck {
    pub check: String,
    pub ms: f64,
    pub budget: f64,
    pub moved: bool,
    pub members: Vec<PoolMember>,
}

/// One lesson over the shown checks: its mean 0-based place in each order, the checks it was in, the
/// times it was shown and changed the work, and the times the learned order brought it into the list or
/// pushed it out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub id: String,
    pub today: f64,
    pub learned: f64,
    pub checks: f64,
    pub shown: f64,
    pub changed: f64,
    pub into: f64,
    pub out: f64,
}

/// `/api/ranking`: the store's ranking and what its pool log shows of it. Every list is empty and every
/// option None when the log holds nothing for it (or the server sent none).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RankingView {
    pub ranking: Option<Ranking>,
    /// Why the store's model file is refused (borg top.rs `Selection::ranking_refused`); `ranking` is
    /// None then.
    pub ranking_refused: Option<String>,
    pub value: Option<OrderValue>,
    /// The first check a learned order filled.
    pub since_ms: Option<f64>,
    pub cumulative: Vec<Cumulative>,
    pub weeks: Vec<Week>,
    pub factors: Vec<Factor>,
    /// The newest checks a learned order filled, oldest first.
    pub checks: Vec<PoolCheck>,
    pub lessons: Vec<Place>,
}

fn small(v: &Value) -> u8 {
    v.as_u64().map_or(0, |n| u8::try_from(n).unwrap_or(u8::MAX))
}

pub fn parse_ranking(v: &Value) -> RankingView {
    let x = &v["view"];
    RankingView {
        ranking: ranking(&v["ranking"]),
        ranking_refused: v["ranking_refused"].as_str().map(str::to_string),
        value: x["value"].as_object().map(|_| {
            let e = &x["value"];
            OrderValue { gain: band(e), today: f(&e["today"]), checks: f(&e["checks"]), sessions: f(&e["sessions"]), differed: f(&e["differed"]) }
        }),
        since_ms: x["since_ms"].as_f64(),
        cumulative: list(&x["cumulative"], |p| Cumulative { ms: f(&p["ms"]), n: f(&p["n"]), v: f(&p["v"]), lo: f(&p["lo"]), hi: f(&p["hi"]) }),
        weeks: list(&x["weeks"], |w| Week {
            start_ms: f(&w["start_ms"]),
            checks: f(&w["checks"]),
            learned: f(&w["learned"]),
            sessions: f(&w["sessions"]),
            used: band(&w["used"]),
            today: band(&w["today"]),
        }),
        factors: list(&x["factors"], |k| Factor {
            name: s(&k["name"]),
            today: f(&k["today"]),
            learned: f(&k["learned"]),
            sd: f(&k["sd"]),
            step: f(&k["step"]),
        }),
        checks: list(&x["checks"], |c| PoolCheck {
            check: s(&c["check"]),
            ms: f(&c["ms"]),
            budget: f(&c["budget"]),
            moved: c["moved"].as_bool().unwrap_or(false),
            members: list(&c["members"], |m| PoolMember {
                id: s(&m["id"]),
                today: f(&m["today"]),
                learned: f(&m["learned"]),
                tokens: f(&m["tokens"]),
                role: small(&m["role"]),
                grade: small(&m["grade"]),
                changed: m["changed"].as_bool().unwrap_or(false),
                in_today: m["in_today"].as_bool().unwrap_or(false),
                in_learned: m["in_learned"].as_bool().unwrap_or(false),
            }),
        }),
        lessons: list(&x["lessons"], |l| Place {
            id: s(&l["id"]),
            today: f(&l["today"]),
            learned: f(&l["learned"]),
            checks: f(&l["checks"]),
            shown: f(&l["shown"]),
            changed: f(&l["changed"]),
            into: f(&l["into"]),
            out: f(&l["out"]),
        }),
    }
}

/// One view's raw JSON, whether the server has it (old servers lack feed and queen), whether the last
/// GET failed otherwise, and how to load it.
#[derive(Clone, Copy)]
pub struct Source {
    pub raw: RwSignal<Value>,
    /// The server answered 404 (`Miss::Gone`): it has no such view.
    pub missing: RwSignal<bool>,
    /// The last GET failed for another reason (`Miss::Failed`); `raw` keeps the last good answer.
    pub failed: RwSignal<bool>,
    pub path: &'static str,
}

impl Source {
    fn new(path: &'static str) -> Self {
        Source { raw: RwSignal::new(Value::Null), missing: RwSignal::new(false), failed: RwSignal::new(false), path }
    }

    fn load(self, collective: String, newest: RwSignal<f64>) {
        spawn_local(async move {
            // The Knowledge view marks only the absorbed lessons: their evidence records are all it reads.
            let extra = match self.path {
                "feed" => "&limit=300",
                "memory" => "&absorbed=true",
                // The whole 7-day log (borg-web's `PAGE_MAX`), so conversations group all of it.
                "messages" => "&limit=2000",
                _ => "",
            };
            match fetch(format!("/api/{}?c={collective}{extra}", self.path)).await {
                Ok(v) => {
                    if self.path == "feed" {
                        // Items newer than what was shown before glow briefly.
                        let top = self.raw.get_untracked()["events"][0]["ms"].as_f64().unwrap_or(0.0);
                        newest.set(top);
                    }
                    self.missing.set(false);
                    self.failed.set(false);
                    self.raw.set(v);
                }
                Err(Miss::Gone) => self.missing.set(true),
                // A server restarting or a read error is no older server: what was shown stays.
                Err(Miss::Failed) => self.failed.set(true),
            }
        });
    }
}

/// Everything the views read, shared through context.
#[derive(Clone, Copy)]
pub struct Data {
    pub collective: RwSignal<String>,
    /// Name, share and delivery mode (`hook` or `live`) of each collective.
    pub collectives: RwSignal<Vec<(String, String)>>,
    pub live: RwSignal<bool>,
    /// The raw JSON of every view; `learning` (learning health, views/learning.rs) is read from its source,
    /// `memory` (the absorbed lessons' evidence) is joined into `lessons`.
    pub sources: [Source; 12],
    pub stats: Memo<Stats>,
    pub lessons: Memo<Vec<Lesson>>,
    pub feed: Memo<Vec<FeedEvent>>,
    pub queen: Memo<Vec<QueenEntry>>,
    /// The queen's attention reward (served with the queue).
    pub attention: Memo<Attention>,
    pub drones: Memo<Vec<Drone>>,
    /// Messages between sessions, newest first, and how many wait unread on this node.
    pub messages: Memo<Vec<Message>>,
    pub unread: Memo<f64>,
    /// Lesson selection (the Conscience tab).
    pub select: Memo<Selection>,
    /// The store's ranking and its pool log's evidence (views/ranking.rs).
    pub ranking: Memo<RankingView>,
    /// borg itself: the release check and the members by version (the banner).
    pub update: Memo<Update>,
    /// Hand-offs and the machines that could take them.
    pub handoffs: Memo<HandOffs>,
    /// The newest feed time before the last refresh: newer items are new.
    pub seen: RwSignal<f64>,
    /// The lesson open in the drawer.
    pub open: RwSignal<Option<String>>,
    /// Bumped when the stream names the Cube's files (`mesh`): views/cube.rs fetches what is new.
    pub mesh: RwSignal<u32>,
}

impl Data {
    pub fn source(&self, path: &str) -> Source {
        *self.sources.iter().find(|s| s.path == path).expect("known view")
    }

    pub fn lesson(&self, id: &str) -> Option<Lesson> {
        self.lessons.with(|ls| ls.iter().find(|l| l.id == id).cloned())
    }

    /// A lesson's question, without cloning the rest of it (charts label many lessons per draw); None
    /// while the lessons are not loaded or it is not among them.
    pub fn question(&self, id: &str) -> Option<String> {
        self.lessons.with(|ls| ls.iter().find(|l| l.id == id).map(|l| l.question.clone()))
    }
}

pub fn data() -> Data {
    expect_context::<Data>()
}

/// Creates the shared data, loads it for the shown collective and follows the change stream.
pub fn provide() -> Data {
    let sources = [
        Source::new("stats"),
        Source::new("lessons"),
        Source::new("feed"),
        Source::new("queen"),
        Source::new("drones"),
        Source::new("learning"),
        Source::new("messages"),
        Source::new("select"),
        Source::new("memory"),
        Source::new("update"),
        Source::new("handoffs"),
        Source::new("ranking"),
    ];
    let [st, le, fe, qu, dr, _, me, se, mo, up, ho, ra] = sources;
    let d = Data {
        collective: RwSignal::new(String::new()),
        collectives: RwSignal::new(Vec::new()),
        live: RwSignal::new(false),
        sources,
        stats: Memo::new(move |_| parse_stats(&st.raw.get())),
        lessons: Memo::new(move |_| parse_lessons(&le.raw.get(), &parse_absorbed(&mo.raw.get()))),
        feed: Memo::new(move |_| parse_feed(&fe.raw.get())),
        queen: Memo::new(move |_| parse_queen(&qu.raw.get())),
        attention: Memo::new(move |_| parse_attention(&qu.raw.get())),
        drones: Memo::new(move |_| parse_drones(&dr.raw.get())),
        messages: Memo::new(move |_| parse_messages(&me.raw.get())),
        unread: Memo::new(move |_| f(&me.raw.get()["unread"])),
        select: Memo::new(move |_| parse_select(&se.raw.get())),
        ranking: Memo::new(move |_| parse_ranking(&ra.raw.get())),
        update: Memo::new(move |_| parse_update(&up.raw.get())),
        handoffs: Memo::new(move |_| parse_handoffs(&ho.raw.get())),
        seen: RwSignal::new(0.0),
        open: RwSignal::new(None),
        mesh: RwSignal::new(0),
    };
    provide_context(d);

    spawn_local(async move {
        if let Some(v) = get("/api/collectives".into()).await {
            d.collectives
                .set(v["collectives"].as_array().into_iter().flatten().map(|c| (s(&c["name"]), s(&c["share"]))).filter(|(n, ..)| !n.is_empty()).collect());
            d.collective.set(s(&v["first"]));
        }
    });

    let stream = StoredValue::new_local(None::<web_sys::EventSource>);
    Effect::new(move |_| {
        let c = d.collective.get();
        if c.is_empty() {
            return;
        }
        d.seen.set(0.0);
        for src in d.sources {
            src.load(c.clone(), d.seen);
        }
        stream.update_value(|slot| {
            if let Some(old) = slot.take() {
                old.close();
            }
            let Ok(es) = web_sys::EventSource::new(&format!("/api/events?c={c}")) else { return };
            let changed = Closure::<dyn Fn(web_sys::MessageEvent)>::new(move |e: web_sys::MessageEvent| {
                let which: Value = serde_json::from_str(&e.data().as_string().unwrap_or_default()).unwrap_or(Value::Null);
                let names: Vec<String> = which["changed"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
                let c = d.collective.get_untracked();
                if names.iter().any(|n| n == "mesh") {
                    d.mesh.set(d.mesh.get_untracked().wrapping_add(1));
                }
                for src in d.sources {
                    // An old server names no feed or queen view: refresh them with the lessons and stats.
                    let hit =
                        names.iter().any(|n| n == src.path) || (matches!(src.path, "feed" | "queen") && names.iter().any(|n| n == "stats" || n == "lessons"));
                    if hit {
                        src.load(c.clone(), d.seen);
                    }
                }
            });
            let _ = es.add_event_listener_with_callback("change", changed.as_ref().unchecked_ref());
            changed.forget();
            let open = Closure::<dyn Fn()>::new(move || d.live.set(true));
            es.set_onopen(Some(open.as_ref().unchecked_ref()));
            open.forget();
            let lost = Closure::<dyn Fn()>::new(move || d.live.set(false));
            es.set_onerror(Some(lost.as_ref().unchecked_ref()));
            lost.forget();
            *slot = Some(es);
        });
    });
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ranking as borg top.rs serialises it (`Ranking`: `because` a reason or null, `value` an
    /// estimate or null), and none for null (no model).
    #[test]
    fn the_ranking_view_reads_the_ranking() {
        let v = serde_json::json!({"collective": "team", "ranking": {"learned": true, "because": null, "reverted": false, "half_life": 8, "moved": 2, "features": 8,
            "sessions": 54, "shown": 44842, "rows": 10575, "positives": 485, "converged": true, "at_ms": 1797238759716_i64, "checks": 40, "differs": 10,
            "value": {"name": "logged − today", "unit": "changes per check", "mean": 0.3, "lo": 0.02, "hi": 0.6, "n": 40}}, "view": null});
        let r = parse_ranking(&v).ranking.unwrap_or_default();
        assert_eq!((r.learned, r.because.clone(), r.half_life, r.moved, r.checks, r.differs), (true, None, Some(8.0), 2.0, 40.0, 10.0));
        assert_eq!((r.shown, r.rows, r.converged, r.at_ms), (44842.0, 10575.0, true, 1_797_238_759_716.0));
        assert_eq!(r.value.map(|e| (e.mean, e.lo, e.hi)), Some((0.3, 0.02, 0.6)));
        let why = "the learned order measured worse: -0.30 [-0.60, -0.02] changes per check over 40 checks; today's holds while that evidence stays in the newest 256 sessions";
        let today = serde_json::json!({"ranking": {"learned": false, "because": why, "reverted": true, "half_life": null, "value": null}});
        let r = parse_ranking(&today).ranking.unwrap_or_default();
        assert_eq!((r.learned, r.because.as_deref(), r.reverted, r.half_life, r.value), (false, Some(why), true, None, None));
        assert_eq!(parse_ranking(&serde_json::json!({"ranking": null, "view": {}})).ranking, None);
        // A model file the hooks refuse: no ranking, and why (as /api/select's `ranking_refused`).
        let why = "/s/ranking.json: version 2 (this binary reads 1)";
        let refused = parse_ranking(&serde_json::json!({"ranking": null, "ranking_refused": why, "view": {}}));
        assert_eq!((refused.ranking, refused.ranking_refused.as_deref()), (None, Some(why)));
        assert_eq!(parse_ranking(&v).ranking_refused, None, "null: not refused");
    }

    /// The view as the contract of `/api/ranking` sends it: every part read, members' roles and grades
    /// as small numbers; nulls, missing parts and an empty body read as nothing, never as zeros that
    /// look measured.
    #[test]
    fn the_ranking_view_reads_its_evidence() {
        let v = serde_json::json!({"collective": "team", "ranking": null, "view": {
            "value": {"mean": 0.23, "lo": 0.1, "hi": 0.46, "today": 0.55, "checks": 84, "sessions": 6, "differed": 5},
            "since_ms": 1796949818946_i64,
            "cumulative": [{"ms": 1796949818946_i64, "n": 1, "v": 0, "lo": 0, "hi": 0}, {"ms": 1796951045979_i64, "n": 9, "v": 3, "lo": 1, "hi": 5}],
            "weeks": [{"start_ms": 1793664000000_i64, "checks": 87, "learned": 0, "sessions": 7, "used": {"mean": 0.62, "lo": 0.32, "hi": 1.37}, "today": {"mean": 0.62, "lo": 0.32, "hi": 1.37}}],
            "factors": [{"name": "ln_w", "today": 0.42, "learned": -0.91, "sd": 0.4, "step": 0.42}],
            "checks": [{"check": "a805", "session": "s1", "ms": 1797273489219_i64, "budget": 10200, "moved": true, "members": [
                {"id": "L1", "today": 49, "learned": 0, "tokens": 93, "role": 1, "grade": 2, "changed": true, "in_today": true, "in_learned": true},
                {"id": "L2", "today": 3, "learned": 120, "tokens": 300, "role": 300, "grade": null, "changed": false, "in_today": true, "in_learned": false}]}],
            "lessons": [{"id": "L1", "today": 141.4, "learned": 1.9, "checks": 85, "shown": 85, "changed": 1, "into": 85, "out": 0}]}});
        let r = parse_ranking(&v);
        assert_eq!(r.value.map(|x| (x.gain, x.today, x.checks, x.sessions, x.differed)), Some((Band { mean: 0.23, lo: 0.1, hi: 0.46 }, 0.55, 84.0, 6.0, 5.0)));
        assert_eq!(
            (r.since_ms, r.cumulative.len(), r.cumulative[1]),
            (Some(1_796_949_818_946.0), 2, Cumulative { ms: 1_796_951_045_979.0, n: 9.0, v: 3.0, lo: 1.0, hi: 5.0 })
        );
        assert_eq!((r.weeks[0].checks, r.weeks[0].learned, r.weeks[0].used.hi, r.weeks[0].today.mean), (87.0, 0.0, 1.37, 0.62));
        assert_eq!(r.factors, vec![Factor { name: "ln_w".into(), today: 0.42, learned: -0.91, sd: 0.4, step: 0.42 }]);
        let c = &r.checks[0];
        assert_eq!((c.check.as_str(), c.budget, c.moved, c.members.len()), ("a805", 10200.0, true, 2));
        assert_eq!((c.members[0].role, c.members[0].grade, c.members[0].changed, c.members[0].in_learned), (1, 2, true, true));
        assert_eq!(
            (c.members[1].role, c.members[1].grade, c.members[1].in_today, c.members[1].in_learned),
            (u8::MAX, 0, true, false),
            "out of range: the largest; null: 0"
        );
        assert_eq!((r.lessons[0].today, r.lessons[0].learned, r.lessons[0].into, r.lessons[0].out), (141.4, 1.9, 85.0, 0.0));

        let none = serde_json::json!({"collective": "team", "ranking": null, "view": {"value": null, "since_ms": null, "cumulative": [], "weeks": [], "factors": [], "checks": [], "lessons": []}});
        assert_eq!(parse_ranking(&none), RankingView::default());
        assert_eq!(parse_ranking(&Value::Null), RankingView::default(), "no answer yet, or an older server");
    }
}
