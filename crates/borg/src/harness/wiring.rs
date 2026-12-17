//! Command hooks merged into a harness's JSON config, in one of two shapes ([`Shape`]):
//! - Claude: `{"hooks": {<native event>: [{"hooks": [{"type": "command", "command": …}]}]}}` (Claude
//!   Code's settings.json, Codex's hooks.json);
//! - Grouped: a top-level object of named groups (Antigravity's hooks.json); borg writes its own group
//!   whole (keeping an engineer's `"enabled": false`), and takes its commands out of every other group,
//!   whose other hooks stay untouched; a group of borg's name holding someone else's hook is refused.
//!
//! Someone else's config is precious: merging keeps every other key, group and hook as it was (and
//! their order), re-running changes nothing, and uninstall removes only borg's own commands,
//! `<…/borg> hook <harness> <event>`, recognised by the binary's name `borg`, in
//! whichever list or group they are. A hook an older borg installed and this one does not (`retired`)
//! goes at install and uninstall alike, so an upgrade needs nothing but the reinstall it already does.
//! A hook that needs a newer CLI (`since`, [`Harness::since`]) is written only when the CLI version the
//! hooks are `Hooks::at` meets it, and taken out when it does not, so a reinstall after a downgrade
//! removes it too. A file that is not shaped as the harness reads it is refused, never rewritten. Every path is
//! O(file): one parse, one pass over the event lists (of every group) borg's events name, one render.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use super::version::{self, Version};
use super::{Harness, Shape, Wiring};

/// Protocol (Antigravity's hooks.json, antigravity.google/docs/hooks.md): in a grouped file the tool
/// events take matcher groups (`{"matcher": "", "hooks": [...]}`, `""` matching every tool); every other
/// event a list of handlers directly.
const MATCHED: [&str; 2] = ["PreToolUse", "PostToolUse"];

/// One harness's command hooks: its name (in the command), its event table and its file's shape.
#[derive(Debug, Clone)]
pub struct Hooks {
    pub harness: &'static str,
    /// (native event, canonical event)
    pub events: &'static [(&'static str, &'static str)],
    /// (canonical event, `timeout` in seconds) for the events given one.
    pub timeouts: &'static [(&'static str, u64)],
    /// The canonical events whose hook runs in the background and wakes the model on exit code 2.
    pub rewake: &'static [&'static str],
    /// (native event, canonical event) an older borg installed and this one removes.
    pub retired: &'static [(&'static str, &'static str)],
    /// (canonical event, the first CLI version that has it) for the events that need one.
    pub(crate) since: &'static [(&'static str, Version)],
    /// The harness CLI's version, which `since` is compared with ([`Hooks::at`]); None: unknown, so no
    /// event that needs a version is wanted.
    cli: Option<Version>,
    /// The config file's name, for messages ("settings.json").
    pub file: String,
    pub shape: Shape,
}

fn shell_quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+:@%".contains(c)) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    match s.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')) {
        Some(inner) => inner.replace(r"'\''", "'"),
        None => s.to_string(),
    }
}

/// Whether `bin` is named `borg`: that basename is how [`Hooks::recognise`] knows its own hooks.
#[must_use]
pub fn named_borg(bin: &Path) -> bool {
    let base = bin.file_name().map(|b| b.to_string_lossy().into_owned()).unwrap_or_default();
    base == "borg" || base == "borg.exe"
}

/// Serialises like Claude Code does (2-space JSON), keeping the original's trailing newline.
#[must_use]
pub fn render(m: Map<String, Value>, original: Option<&str>) -> String {
    let mut s = serde_json::to_string_pretty(&Value::Object(m)).unwrap_or_default();
    if original.is_none_or(|o| o.trim().is_empty() || o.ends_with('\n')) {
        s.push('\n');
    }
    s
}

/// One item of an event list as hook entries: a group's `hooks` (Claude, a grouped tool event), else
/// the item itself (a grouped handler).
fn entries(item: &Value) -> &[Value] {
    item.get("hooks").and_then(Value::as_array).map_or(std::slice::from_ref(item), Vec::as_slice)
}

/// [`entries`], to change them.
fn entries_mut(item: &mut Value) -> &mut [Value] {
    if item.get("hooks").is_some_and(Value::is_array) {
        match item.get_mut("hooks") {
            Some(Value::Array(h)) => h,
            _ => &mut [],
        }
    } else {
        std::slice::from_mut(item)
    }
}

/// A hook entry's `command`.
fn command_of(entry: &Value) -> Option<&str> {
    entry.get("command").and_then(Value::as_str)
}

/// Whether a grouped file's group is switched off (`"enabled": false`): the harness runs none of it.
fn switched_off(group: &Map<String, Value>) -> bool {
    group.get("enabled") == Some(&Value::Bool(false))
}

impl Hooks {
    /// `h`'s command hooks; None for a harness wired otherwise.
    #[must_use]
    pub fn of(h: &dyn Harness) -> Option<Hooks> {
        let Wiring::CommandHooks { events, timeouts, rewake, retired, shape, .. } = h.wiring() else { return None };
        let file = h.target(Path::new(""), &|_| None).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        Some(Hooks { harness: h.name(), events, timeouts, rewake, retired, since: h.since(), cli: None, file, shape })
    }

    /// These hooks for a CLI at version `cli` (None: unknown).
    #[must_use]
    pub(crate) fn at(self, cli: Option<Version>) -> Hooks {
        Hooks { cli, ..self }
    }

    /// The first CLI version canonical event `ev`'s hook needs; None: any.
    #[must_use]
    pub(crate) fn gate(&self, ev: &str) -> Option<Version> {
        self.since.iter().find(|(e, _)| *e == ev).map(|(_, v)| *v)
    }

    /// Whether `ev`'s hook belongs in the config for this CLI ([`version::meets`]).
    #[must_use]
    fn wants(&self, ev: &str) -> bool {
        version::meets(self.cli, self.gate(ev))
    }

    /// borg's command for canonical `event`: `<bin> hook <harness> <event>`.
    #[must_use]
    pub fn command(&self, bin: &Path, event: &str) -> String {
        format!("{} hook {} {event}", shell_quote(&bin.display().to_string()), self.harness)
    }

    /// `(binary, canonical event)` if this hook command is one borg installs or once installed:
    /// `<…/borg> hook <harness> <event>`.
    #[must_use]
    pub fn recognise(&self, cmd: &str) -> Option<(PathBuf, &'static str)> {
        let cmd = cmd.trim();
        self.events.iter().chain(self.retired).find_map(|(_, ev)| {
            let prog = cmd.strip_suffix(&format!(" hook {} {ev}", self.harness))?;
            let prog = PathBuf::from(unquote(prog));
            named_borg(&prog).then_some((prog, *ev))
        })
    }

    /// Whether hook entry `e` is borg's for canonical event `ev`.
    fn is_ours(&self, e: &Value, ev: &str) -> bool {
        command_of(e).and_then(|c| self.recognise(c)).is_some_and(|(_, x)| x == ev)
    }

    /// borg's hook entry for one canonical event.
    fn entry(&self, bin: &Path, ev: &str) -> Value {
        let mut e = json!({"type": "command", "command": self.command(bin, ev)});
        if let Some((_, s)) = self.timeouts.iter().find(|(x, _)| *x == ev) {
            e["timeout"] = json!(s);
        }
        if self.rewake.contains(&ev) {
            e["asyncRewake"] = json!(true);
        }
        e
    }

    /// The objects event lists are in, as the harness runs them: `hooks` (Claude), or every group of a
    /// grouped file not switched off (`"enabled": false`).
    fn containers<'m>(&self, m: &'m Map<String, Value>) -> Vec<&'m Map<String, Value>> {
        match self.shape {
            Shape::Grouped(_) => m.values().filter_map(Value::as_object).filter(|g| !switched_off(g)).collect(),
            Shape::Claude => m.get("hooks").and_then(Value::as_object).into_iter().collect(),
        }
    }

    /// Whether borg's own group is there and switched off (`"enabled": false`, Antigravity's `/hooks`):
    /// it runs nothing then, and install keeps it off. False for any other shape.
    #[must_use]
    pub fn switched_off(&self, text: Option<&str>) -> bool {
        let Shape::Grouped(group) = self.shape else { return false };
        self.parse(text).ok().and_then(|m| m.get(group).and_then(Value::as_object).map(switched_off)).unwrap_or(false)
    }

    /// The config's top-level object; an empty or missing config is an empty one.
    ///
    /// # Errors
    ///
    /// [`WiringError::Json`] or [`WiringError::NotObject`] when `text` is no JSON object.
    pub fn parse(&self, text: Option<&str>) -> Result<Map<String, Value>, WiringError> {
        match text.filter(|t| !t.trim().is_empty()) {
            None => Ok(Map::new()),
            Some(t) => match serde_json::from_str(t) {
                Ok(Value::Object(m)) => Ok(m),
                Ok(_) => Err(WiringError::NotObject { file: self.file.clone() }),
                Err(source) => Err(WiringError::Json { file: self.file.clone(), source }),
            },
        }
    }

    /// Removes borg's hook entries for `ev` from one event's list; a group left empty by that goes too.
    fn remove_borg(&self, list: &mut Vec<Value>, ev: &str) -> usize {
        let mut removed = 0;
        list.retain_mut(|g| {
            let Some(hooks) = g.get_mut("hooks").and_then(Value::as_array_mut) else {
                let mine = self.is_ours(g, ev);
                removed += usize::from(mine);
                return !mine;
            };
            let n = hooks.len();
            hooks.retain(|h| !self.is_ours(h, ev));
            removed += n - hooks.len();
            !(hooks.is_empty() && n > 0)
        });
        removed
    }

    /// borg's (first) hook entry for `ev` in one event's list.
    fn slot_of<'a>(&self, list: &'a mut [Value], ev: &str) -> Option<&'a mut Value> {
        list.iter_mut().flat_map(entries_mut).find(|h| self.is_ours(h, ev))
    }

    /// Merges `want`, borg's entry for `ev`, into one event's list: already there, nothing; a stale one
    /// (another binary, timeout) is replaced where it stands, so no other hook changes position (Codex
    /// keys its trust by a hook's index); none yet, or duplicates: exactly one, after everything else,
    /// in a group of its own.
    fn merge(&self, list: &mut Vec<Value>, ev: &str, want: Value) {
        let ours: Vec<&Value> = list.iter().flat_map(entries).filter(|h| self.is_ours(h, ev)).collect();
        let (one, same) = (ours.len() == 1, ours.first().is_some_and(|o| **o == want));
        if one && same {
            return;
        }
        if one && let Some(slot) = self.slot_of(list, ev) {
            *slot = want;
            return;
        }
        self.remove_borg(list, ev);
        list.push(json!({"hooks": [want]}));
    }

    /// The config with borg's hooks merged in (`Ok(None)`: already exactly so).
    ///
    /// `bin` must be named `borg`: that basename is how [`Hooks::recognise`] knows its own hooks, so a
    /// binary named otherwise would be duplicated on every install and never removed by uninstall.
    ///
    /// # Errors
    ///
    /// `bin` not named `borg`, or a config that is no JSON object or whose hooks are not shaped as the
    /// harness reads them.
    pub fn install(&self, text: Option<&str>, bin: &Path) -> Result<Option<String>, WiringError> {
        if !named_borg(bin) {
            return Err(WiringError::NotNamedBorg { bin: bin.to_path_buf() });
        }
        let mut m = self.parse(text)?;
        let orig = m.clone();
        match self.shape {
            Shape::Grouped(group) => self.install_group(&mut m, group, bin)?,
            Shape::Claude => self.install_lists(&mut m, bin)?,
        }
        Ok((m != orig).then(|| render(m, text)))
    }

    /// Claude: borg's entry merged into each native event's list of `hooks`.
    fn install_lists(&self, m: &mut Map<String, Value>, bin: &Path) -> Result<(), WiringError> {
        let hooks = m.entry("hooks").or_insert_with(|| json!({}));
        let Some(hooks) = hooks.as_object_mut() else { return Err(WiringError::HooksNotObject { file: self.file.clone() }) };
        for (event, ev) in self.events {
            if !self.wants(ev) {
                // A CLI too old for it, or of an unknown version: never written, and taken out.
                self.remove_event(hooks, event, ev);
                continue;
            }
            let list = hooks.entry(*event).or_insert_with(|| json!([]));
            let Some(list) = list.as_array_mut() else { return Err(WiringError::EventNotArray { file: self.file.clone(), event }) };
            self.merge(list, ev, self.entry(bin, ev));
        }
        self.remove_retired(hooks);
        Ok(())
    }

    /// Whether every hook entry of `group` is borg's (any event of its table, retired ones too).
    fn all_ours(&self, group: &Map<String, Value>) -> bool {
        group.values().filter_map(Value::as_array).flatten().flat_map(entries).all(|e| command_of(e).and_then(|c| self.recognise(c)).is_some())
    }

    /// Grouped: borg's commands out of every group but `skip` (a group they alone filled goes with
    /// them; a hand-wired copy would run each event twice). How many went.
    fn strip_groups(&self, m: &mut Map<String, Value>, skip: Option<&str>) -> usize {
        let mut removed = 0;
        let mut emptied = Vec::new();
        for (name, g) in m.iter_mut().filter(|(name, _)| Some(name.as_str()) != skip) {
            let Some(g) = g.as_object_mut() else { continue };
            let n: usize = self.events.iter().chain(self.retired).map(|(event, ev)| self.remove_event(g, event, ev)).sum();
            if n > 0 && !g.values().any(Value::is_array) {
                emptied.push(name.clone());
            }
            removed += n;
        }
        for name in emptied {
            m.shift_remove(&name);
        }
        removed
    }

    /// Grouped: borg's own group written whole, where it stands (or last), switched off still if the
    /// engineer switched it off; borg's commands out of every other group, their other hooks untouched.
    /// A group of borg's name that holds someone else's hook is refused, never overwritten.
    fn install_group(&self, m: &mut Map<String, Value>, group: &'static str, bin: &Path) -> Result<(), WiringError> {
        let off = match m.get(group) {
            None => false,
            Some(Value::Object(g)) if self.all_ours(g) => switched_off(g),
            Some(Value::Object(_)) => return Err(WiringError::GroupNotOurs { file: self.file.clone(), group }),
            Some(_) => return Err(WiringError::GroupNotObject { file: self.file.clone(), group }),
        };
        self.strip_groups(m, Some(group));
        let mut built = Map::new();
        if off {
            built.insert("enabled".into(), Value::Bool(false));
        }
        // A CLI too old for an event's hook, or of an unknown version: not in the group (built whole).
        for (event, ev) in self.events.iter().filter(|(_, ev)| self.wants(ev)) {
            let e = self.entry(bin, ev);
            let item = if MATCHED.contains(event) { json!({"matcher": "", "hooks": [e]}) } else { e };
            if let Some(list) = built.entry(*event).or_insert_with(|| json!([])).as_array_mut() {
                list.push(item);
            }
        }
        m.insert(group.to_string(), Value::Object(built));
        Ok(())
    }

    /// Removes borg's entries for `ev` from native event `event`'s list; a list they alone filled goes
    /// with them. How many went.
    fn remove_event(&self, hooks: &mut Map<String, Value>, event: &str, ev: &str) -> usize {
        let Some(list) = hooks.get_mut(event).and_then(Value::as_array_mut) else { return 0 };
        let n = self.remove_borg(list, ev);
        if n > 0 && list.is_empty() {
            hooks.shift_remove(event);
        }
        n
    }

    /// Removes borg's retired hooks. How many went.
    fn remove_retired(&self, hooks: &mut Map<String, Value>) -> usize {
        self.retired.iter().map(|(event, ev)| self.remove_event(hooks, event, ev)).sum()
    }

    /// The config without borg's hooks (`Ok(None)`: there were none; `Ok(Some(None))`: nothing else
    /// was in it, so the file goes). An event list, group or `hooks` object that only borg filled goes
    /// with them; a grouped file's hooks of someone else stay, in borg's group too.
    ///
    /// # Errors
    ///
    /// A config that is no JSON object ([`Hooks::parse`]).
    pub fn uninstall(&self, text: Option<&str>) -> Result<Option<Option<String>>, WiringError> {
        if text.is_none() {
            return Ok(None);
        }
        let mut m = self.parse(text)?;
        let removed = match self.shape {
            Shape::Grouped(_) => self.strip_groups(&mut m, None),
            Shape::Claude => self.uninstall_lists(&mut m),
        };
        if removed == 0 {
            return Ok(None);
        }
        Ok(Some((!m.is_empty()).then(|| render(m, text))))
    }

    /// Claude: borg's entries out of `hooks`, which goes when nothing else is left in it.
    fn uninstall_lists(&self, m: &mut Map<String, Value>) -> usize {
        let Some(hooks) = m.get_mut("hooks").and_then(Value::as_object_mut) else { return 0 };
        let removed: usize = self.events.iter().chain(self.retired).map(|(event, ev)| self.remove_event(hooks, event, ev)).sum();
        if removed > 0 && hooks.is_empty() {
            m.shift_remove("hooks");
        }
        removed
    }

    /// borg's hook commands under native `event`, each as `(canonical event, binary)`.
    fn ours_under<'m>(&'m self, lists: &'m Map<String, Value>, event: &str) -> impl Iterator<Item = (&'static str, PathBuf)> + 'm {
        let list = lists.get(event).and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
        list.iter().flat_map(entries).filter_map(|h| command_of(h).and_then(|c| self.recognise(c))).map(|(bin, ev)| (ev, bin))
    }

    /// Which canonical events the config sends to borg, and to which binary (in any group, grouped).
    #[must_use]
    pub fn wired(&self, text: Option<&str>) -> Vec<(&'static str, PathBuf)> {
        let Ok(m) = self.parse(text) else { return Vec::new() };
        // Each native event once: two canonical events may share one (Claude Code's Stop: stop, wait).
        let mut natives: Vec<&str> = self.events.iter().map(|(e, _)| *e).collect();
        natives.dedup();
        let containers = self.containers(&m);
        natives.into_iter().flat_map(|event| containers.iter().flat_map(move |c| self.ours_under(c, event))).collect()
    }

    /// The retired events the config still sends to borg, in table order.
    #[must_use]
    pub fn leftover(&self, text: Option<&str>) -> Vec<&'static str> {
        let Ok(m) = self.parse(text) else { return Vec::new() };
        let containers = self.containers(&m);
        let sent = |event: &str, ev: &str| containers.iter().any(|c| self.ours_under(c, event).any(|(e, _)| e == ev));
        self.retired.iter().filter(|(event, ev)| sent(event, ev)).map(|(_, ev)| *ev).collect()
    }

    /// The canonical events missing from `wired` that belong in the config for this CLI
    /// (`Hooks::wants`), in table order.
    #[must_use]
    pub fn missing(&self, wired: &[(&'static str, PathBuf)]) -> Vec<&'static str> {
        self.events.iter().map(|(_, e)| *e).filter(|e| self.wants(e) && !wired.iter().any(|(x, _)| x == e)).collect()
    }

    /// The events in `wired` whose hook needs a newer CLI than this one (or this one's version is
    /// unknown), each with the version it needs, in `wired`'s order: what install would take out.
    #[must_use]
    pub(crate) fn unmet(&self, wired: &[(&'static str, PathBuf)]) -> Vec<(&'static str, Version)> {
        wired.iter().filter_map(|(e, _)| self.gate(e).filter(|_| !self.wants(e)).map(|v| (*e, v))).collect()
    }
}

/// Why borg's hooks cannot be merged into, or taken out of, a harness's config (`file`): nothing is
/// changed then.
#[derive(Debug, thiserror::Error)]
pub enum WiringError {
    #[error("{file} is not a JSON object")]
    NotObject { file: String },
    #[error("{file} is not valid JSON ({source}); fix it first, nothing was changed")]
    Json {
        file: String,
        #[source]
        source: serde_json::Error,
    },
    #[error(
        "{} is not named borg, so its hooks could not be recognised again (duplicates, no uninstall); point BORG_BIN at a binary named borg (a symlink will do)",
        bin.display()
    )]
    NotNamedBorg { bin: PathBuf },
    #[error("{file}: \"hooks\" is not an object")]
    HooksNotObject { file: String },
    #[error("{file}: hooks.{event} is not an array")]
    EventNotArray { file: String, event: &'static str },
    #[error("{file}: \"{group}\" is not an object")]
    GroupNotObject { file: String, group: &'static str },
    #[error("{file}: group \"{group}\" holds hooks that are not borg's; rename that group, then install again (nothing was changed)")]
    GroupNotOurs { file: String, group: &'static str },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_carries_the_harness_name_and_only_its_own_is_recognised() {
        let sim = Hooks::of(&crate::harness::sim::Sim).unwrap();
        assert_eq!(sim.file, "hooks.json");
        let bin = Path::new("/opt/borg dir/borg");
        assert_eq!(sim.command(bin, "stop"), "'/opt/borg dir/borg' hook sim stop");
        assert_eq!(sim.recognise("'/opt/borg dir/borg' hook sim stop"), Some((bin.to_path_buf(), "stop")));
        assert_eq!(sim.recognise("/b/borg hook claude stop"), None, "another harness's hook is not this one's");
        let text = sim.install(None, Path::new("/b/borg")).unwrap().unwrap();
        assert!(text.contains("\"SimStop\"") && text.contains("/b/borg hook sim stop"), "{text}");
        assert_eq!(sim.missing(&sim.wired(Some(&text))), Vec::<&str>::new());
        assert_eq!(sim.uninstall(Some(&text)).unwrap(), Some(None), "nothing else was in it: the file goes");
    }

    #[test]
    fn each_event_named_in_the_timeouts_gets_its_own() {
        let k = Hooks { timeouts: &[("prompt", 30), ("stop", 90)], ..Hooks::of(&crate::harness::sim::Sim).unwrap() };
        let v: Value = serde_json::from_str(&k.install(None, Path::new("/b/borg")).unwrap().unwrap()).unwrap();
        let timeout = |native: &str| v["hooks"][native][0]["hooks"][0].get("timeout").cloned();
        assert_eq!((timeout("SimPrompt"), timeout("SimStop"), timeout("SimEnd")), (Some(json!(30)), Some(json!(90)), None));
    }

    #[test]
    fn a_rewake_hook_is_a_second_group_of_its_native_event_and_a_stale_one_is_replaced() {
        let k = Hooks {
            events: &[("SimStop", "stop"), ("SimStop", "wait")],
            timeouts: &[("wait", 600)],
            rewake: &["wait"],
            ..Hooks::of(&crate::harness::sim::Sim).unwrap()
        };
        let text = k.install(None, Path::new("/b/borg")).unwrap().unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            v["hooks"]["SimStop"],
            json!([
                {"hooks": [{"type": "command", "command": "/b/borg hook sim stop"}]},
                {"hooks": [{"type": "command", "command": "/b/borg hook sim wait", "timeout": 600, "asyncRewake": true}]}
            ])
        );
        assert_eq!(k.install(Some(&text), Path::new("/b/borg")).unwrap(), None, "then nothing to do");
        // An install from before the flag: its entry is replaced where it stands.
        let old = text.replace(",\n            \"asyncRewake\": true", "");
        assert_ne!(old, text);
        assert_eq!(k.install(Some(&old), Path::new("/b/borg")).unwrap().as_deref(), Some(text.as_str()));
        assert_eq!(k.wired(Some(&text)).len(), 2, "each hook once, though they share their native event");
        assert_eq!(k.missing(&k.wired(Some(&text))), Vec::<&str>::new());
        assert_eq!(k.uninstall(Some(&text)).unwrap(), Some(None), "both go, and the file with them");
    }

    #[test]
    fn a_reinstall_from_another_path_replaces_borgs_hook_where_it_stands() {
        let sim = Hooks::of(&crate::harness::sim::Sim).unwrap();
        let text = sim.install(None, Path::new("/old/borg")).unwrap().unwrap();
        let mut v: Value = serde_json::from_str(&text).unwrap();
        v["hooks"]["SimStop"].as_array_mut().unwrap().push(json!({"hooks": [{"type": "command", "command": "echo user-after"}]}));
        let text = serde_json::to_string_pretty(&v).unwrap();
        let v: Value = serde_json::from_str(&sim.install(Some(&text), Path::new("/new/borg")).unwrap().unwrap()).unwrap();
        let commands = |native: &str| -> Vec<String> {
            v["hooks"][native].as_array().unwrap().iter().map(|g| g["hooks"][0]["command"].as_str().unwrap().to_string()).collect()
        };
        assert_eq!(commands("SimStop"), ["/new/borg hook sim stop", "echo user-after"], "the user's hook keeps its index");
        assert_eq!(commands("SimEnd"), ["/new/borg hook sim end"]);
    }

    #[test]
    fn a_retired_hook_goes_at_install_and_uninstall_and_someone_elses_stays() {
        let k = Hooks { retired: &[("SimStart", "start")], ..Hooks::of(&crate::harness::sim::Sim).unwrap() };
        let mut v: Value = serde_json::from_str(&k.install(None, Path::new("/b/borg")).unwrap().unwrap()).unwrap();
        v["hooks"]["SimStart"] = json!([{"hooks": [{"type": "command", "command": "/old/borg hook sim start"}]}]);
        let old = serde_json::to_string_pretty(&v).unwrap();
        let up: Value = serde_json::from_str(&k.install(Some(&old), Path::new("/b/borg")).unwrap().unwrap()).unwrap();
        assert!(up["hooks"].get("SimStart").is_none(), "{up}");
        assert_eq!(k.install(Some(&render(up.as_object().unwrap().clone(), None)), Path::new("/b/borg")).unwrap(), None, "then nothing to do");
        v["hooks"]["SimStart"][0]["hooks"].as_array_mut().unwrap().push(json!({"type": "command", "command": "echo mine"}));
        let mixed = serde_json::to_string_pretty(&v).unwrap();
        let up: Value = serde_json::from_str(&k.install(Some(&mixed), Path::new("/b/borg")).unwrap().unwrap()).unwrap();
        assert_eq!(up["hooks"]["SimStart"][0]["hooks"], json!([{"type": "command", "command": "echo mine"}]));
        let down: Value = serde_json::from_str(&k.uninstall(Some(&mixed)).unwrap().unwrap().unwrap()).unwrap();
        assert_eq!(down["hooks"].as_object().unwrap().keys().collect::<Vec<_>>(), ["SimStart"], "{down}");
        assert_eq!(k.missing(&k.wired(Some(&old))), Vec::<&str>::new(), "a retired hook is never missing");
        assert_eq!((k.leftover(Some(&old)), k.leftover(Some(&k.install(Some(&old), Path::new("/b/borg")).unwrap().unwrap()))), (vec!["start"], vec![]));
    }

    /// An event that needs a CLI version is written only for a CLI that meets it, taken out of one that
    /// does not, missing only where it is wanted, and named by `unmet` where it is wired but not wanted.
    #[test]
    fn a_hook_that_needs_a_cli_version_follows_the_cli() {
        const GATED: [(&str, Version); 1] = [("end", Version::new(2, 1, 152))];
        let k = |cli| Hooks { since: &GATED, ..Hooks::of(&crate::harness::sim::Sim).unwrap() }.at(cli);
        let (old, new) = (Some(Version::new(2, 1, 150)), Some(Version::new(2, 1, 152)));
        let with = k(new).install(None, Path::new("/b/borg")).unwrap().unwrap();
        assert!(with.contains("hook sim end"), "{with}");
        assert_eq!(k(new).install(Some(&with), Path::new("/b/borg")).unwrap(), None, "then nothing to do");
        for cli in [old, None] {
            let without = k(cli).install(Some(&with), Path::new("/b/borg")).unwrap().unwrap();
            assert!(!without.contains("hook sim end") && !without.contains("SimEnd"), "{cli:?}: taken out, its event list too: {without}");
            assert_eq!(k(cli).install(None, Path::new("/b/borg")).unwrap().as_deref(), Some(without.as_str()), "{cli:?}: never written");
            assert_eq!(k(cli).missing(&k(cli).wired(Some(&without))), Vec::<&str>::new(), "{cli:?}: not missing where not wanted");
            assert_eq!(k(cli).unmet(&k(cli).wired(Some(&with))), [("end", Version::new(2, 1, 152))], "{cli:?}");
            assert_eq!(k(new).missing(&k(new).wired(Some(&without))), ["end"], "{cli:?}: missing on a CLI that has it");
            assert_eq!(k(cli).uninstall(Some(&with)).unwrap(), Some(None), "{cli:?}: uninstall takes it whatever the CLI");
        }
        assert_eq!(k(new).unmet(&k(new).wired(Some(&with))), Vec::<(&str, Version)>::new());
        assert_eq!((k(None).gate("end"), k(None).gate("stop")), (Some(Version::new(2, 1, 152)), None));
    }

    /// Antigravity's file: borg owns its group alone. Install writes it whole where it stands, every
    /// other group (a second one with a PreToolUse of its own) and top-level key kept; a stale borg group
    /// (another binary, switched off) is replaced; uninstall takes the group out and nothing else.
    #[test]
    fn a_grouped_file_gets_borgs_group_whole_and_keeps_every_other_group() {
        let k = Hooks::of(&crate::harness::antigravity::Antigravity).unwrap();
        let theirs = json!({
            "safety-gate": {"enabled": false, "PreToolUse": [{"matcher": "run_command", "hooks": [{"command": "./safety.sh"}]}]},
            "reminder": {"PreInvocation": [{"type": "command", "command": "./reminder.sh"}]}
        });
        let text = serde_json::to_string_pretty(&theirs).unwrap();
        let installed = k.install(Some(&text), Path::new("/b/borg")).unwrap().unwrap();
        let v: Value = serde_json::from_str(&installed).unwrap();
        assert_eq!((&v["safety-gate"], &v["reminder"]), (&theirs["safety-gate"], &theirs["reminder"]), "{v}");
        assert_eq!(v.as_object().unwrap().keys().collect::<Vec<_>>(), ["safety-gate", "reminder", "borg"]);
        let entry = |ev: &str, t: u64| json!({"type": "command", "command": format!("/b/borg hook antigravity {ev}"), "timeout": t});
        assert_eq!(v["borg"]["PreToolUse"], json!([{"matcher": "", "hooks": [entry("pre_tool", 10)]}]), "a tool event takes a matcher group");
        assert_eq!(v["borg"]["PostToolUse"], json!([{"matcher": "", "hooks": [entry("post_tool", 30)]}]));
        assert_eq!(v["borg"]["SessionStart"], json!([entry("start", 10)]), "the others a list of handlers");
        assert_eq!((&v["borg"]["PreInvocation"], &v["borg"]["Stop"]), (&json!([entry("prompt", 30)]), &json!([entry("stop", 90)])));
        assert_eq!(k.missing(&k.wired(Some(&installed))), Vec::<&str>::new());
        assert_eq!(k.install(Some(&installed), Path::new("/b/borg")).unwrap(), None, "then nothing to do");
        // A stale group: another binary. Replaced whole, where it stands.
        let stale = installed.replace("/b/borg", "/old/borg");
        assert_eq!(k.install(Some(&stale), Path::new("/b/borg")).unwrap().as_deref(), Some(installed.as_str()), "replaced whole, in its place");
        // Switched off by the engineer (/hooks): not wired while off, and install keeps it off.
        let mut off = v.clone();
        off["borg"]["enabled"] = json!(false);
        let off = serde_json::to_string_pretty(&off).unwrap();
        assert!(k.switched_off(Some(&off)) && !k.switched_off(Some(&installed)));
        assert_eq!(k.wired(Some(&off)), Vec::new(), "a group switched off runs nothing");
        let kept = k.install(Some(&off.replace("/b/borg", "/old/borg")), Path::new("/b/borg")).unwrap().unwrap();
        assert_eq!(serde_json::from_str::<Value>(&kept).unwrap(), serde_json::from_str::<Value>(&off).unwrap(), "rebuilt with this binary, still off");
        assert_eq!(k.install(Some(&off), Path::new("/b/borg")).unwrap(), None, "then nothing to do");
        let down: Value = serde_json::from_str(&k.uninstall(Some(&installed)).unwrap().unwrap().unwrap()).unwrap();
        assert_eq!(down, theirs, "only borg's group goes");
        assert_eq!(k.uninstall(Some(&text)).unwrap(), None, "no borg group, nothing to do");
        let alone = k.install(None, Path::new("/b/borg")).unwrap().unwrap();
        assert_eq!(k.uninstall(Some(&alone)).unwrap(), Some(None), "nothing else was in it: the file goes");
        let e = k.install(Some(r#"{"borg": []}"#), Path::new("/b/borg")).unwrap_err();
        assert_eq!(e.to_string(), r#"hooks.json: "borg" is not an object"#, "never clobbered");
    }

    /// Antigravity's file, borg's commands outside borg's group (hand-wired with /hooks): install takes
    /// them out, so no event runs twice, and leaves that group's other hooks; uninstall takes them out
    /// too; `wired` sees them; a group of borg's name with someone else's hook is refused.
    #[test]
    fn a_grouped_file_finds_borgs_commands_in_any_group() {
        let k = Hooks::of(&crate::harness::antigravity::Antigravity).unwrap();
        let mine = json!({
            "mine": {"Stop": [{"type": "command", "command": "/b/borg hook antigravity stop"}, {"type": "command", "command": "./notify.sh"}]},
            "only": {"PreToolUse": [{"matcher": "", "hooks": [{"type": "command", "command": "/b/borg hook antigravity pre_tool"}]}]}
        });
        assert_eq!(k.wired(Some(&mine.to_string())).len(), 2, "recognised by command, in whichever group");
        let v: Value = serde_json::from_str(&k.install(Some(&mine.to_string()), Path::new("/b/borg")).unwrap().unwrap()).unwrap();
        assert_eq!(v["mine"], json!({"Stop": [{"type": "command", "command": "./notify.sh"}]}), "their hook stays: {v}");
        assert!(v.get("only").is_none(), "a group borg's command alone filled goes: {v}");
        let all: Vec<_> = k.wired(Some(&v.to_string())).into_iter().map(|(e, _)| e).collect();
        assert_eq!(all, ["start", "prompt", "pre_tool", "post_tool", "stop"], "each event once");
        let down: Value = serde_json::from_str(&k.uninstall(Some(&mine.to_string())).unwrap().unwrap().unwrap()).unwrap();
        assert_eq!(down, json!({"mine": {"Stop": [{"type": "command", "command": "./notify.sh"}]}}));
        let foreign = json!({"borg": {"Stop": [{"type": "command", "command": "./theirs.sh"}]}});
        let e = k.install(Some(&foreign.to_string()), Path::new("/b/borg")).unwrap_err();
        assert!(matches!(e, WiringError::GroupNotOurs { .. }), "{e}");
        let down: Value = serde_json::from_str(&k.uninstall(Some(&v.to_string())).unwrap().unwrap().unwrap()).unwrap();
        assert!(down.get("borg").is_none() && down["mine"]["Stop"][0]["command"] == "./notify.sh", "{down}");
    }

    /// The engineer-style Claude settings: a foreign PreToolUse guard and someone's Stop group are kept
    /// in place by install and uninstall alike (the shape every existing harness has).
    #[test]
    fn a_claude_shaped_file_keeps_a_foreign_guard_in_place() {
        let k = Hooks::of(&crate::harness::claude::Claude).unwrap();
        let guard = json!({"matcher": "Bash", "hooks": [{"type": "command", "command": "/usr/bin/python3 /home/dev/guard.py", "timeout": 10}]});
        let theirs = json!({"model": "m", "hooks": {"PreToolUse": [guard.clone()]}});
        let installed = k.install(Some(&theirs.to_string()), Path::new("/b/borg")).unwrap().unwrap();
        let v: Value = serde_json::from_str(&installed).unwrap();
        assert_eq!(v["hooks"]["PreToolUse"][0], guard);
        assert_eq!(v["hooks"]["PreToolUse"][1], json!({"hooks": [{"type": "command", "command": "/b/borg hook claude pre_tool"}]}));
        let down: Value = serde_json::from_str(&k.uninstall(Some(&installed)).unwrap().unwrap().unwrap()).unwrap();
        assert_eq!(down, theirs);
    }

    /// Each refusal keeps its text, and nothing is merged: a binary not named borg, a config that is
    /// no object, invalid JSON, or hooks of another shape.
    #[test]
    fn refusals_name_the_file_and_what_is_wrong() {
        let sim = Hooks::of(&crate::harness::sim::Sim).unwrap();
        let e = sim.install(None, Path::new("/b/borg-dev")).unwrap_err();
        assert!(matches!(e, WiringError::NotNamedBorg { .. }) && e.to_string().starts_with("/b/borg-dev is not named borg"), "{e}");
        assert_eq!(sim.install(Some("[]"), Path::new("/b/borg")).unwrap_err().to_string(), "hooks.json is not a JSON object");
        let e = sim.uninstall(Some("{ nope")).unwrap_err();
        assert!(matches!(e, WiringError::Json { .. }) && e.to_string().ends_with("; fix it first, nothing was changed"), "{e}");
        assert_eq!(sim.install(Some(r#"{"hooks": []}"#), Path::new("/b/borg")).unwrap_err().to_string(), r#"hooks.json: "hooks" is not an object"#);
        let (event, _) = sim.events[0];
        let bad = format!(r#"{{"hooks": {{"{event}": {{}}}}}}"#);
        assert_eq!(sim.install(Some(&bad), Path::new("/b/borg")).unwrap_err().to_string(), format!("hooks.json: hooks.{event} is not an array"));
    }
}
