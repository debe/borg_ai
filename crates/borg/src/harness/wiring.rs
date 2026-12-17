//! Command hooks merged into a harness's JSON config (Claude Code's settings.json, and any harness with
//! the same shape: `{"hooks": {<native event>: [{"hooks": [{"type": "command", "command": …}]}]}}`).
//!
//! Someone else's config is precious: merging keeps every other key and hook as it was (and their
//! order), re-running changes nothing, and uninstall removes only borg's own commands,
//! `<…/borg> hook <harness> <event>`, recognised by the binary's name `borg`. A hook an older borg
//! installed and this one does not (`retired`) goes at install and uninstall alike, so an upgrade
//! needs nothing but the reinstall it already does. A hook that needs a newer CLI (`since`,
//! [`Harness::since`]) is written only when the CLI version the hooks are `Hooks::at` meets it, and
//! taken out when it does not, so a reinstall after a downgrade removes it too.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use super::version::{self, Version};
use super::{Harness, Wiring};

/// One harness's command hooks: its name (in the command) and its event table.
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
pub fn named_borg(bin: &Path) -> bool {
    let base = bin.file_name().map(|b| b.to_string_lossy().into_owned()).unwrap_or_default();
    base == "borg" || base == "borg.exe"
}

/// Serialises like Claude Code does (2-space JSON), keeping the original's trailing newline.
pub fn render(m: Map<String, Value>, original: Option<&str>) -> String {
    let mut s = serde_json::to_string_pretty(&Value::Object(m)).unwrap_or_default();
    if original.is_none_or(|o| o.trim().is_empty() || o.ends_with('\n')) {
        s.push('\n');
    }
    s
}

impl Hooks {
    /// `h`'s command hooks; None for a harness wired otherwise.
    pub fn of(h: &dyn Harness) -> Option<Hooks> {
        let Wiring::CommandHooks { events, timeouts, rewake, retired, .. } = h.wiring() else { return None };
        let file = h.target(Path::new(""), &|_| None).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        Some(Hooks { harness: h.name(), events, timeouts, rewake, retired, since: h.since(), cli: None, file })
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

    pub fn command(&self, bin: &Path, event: &str) -> String {
        format!("{} hook {} {event}", shell_quote(&bin.display().to_string()), self.harness)
    }

    /// `(binary, canonical event)` if this hook command is one borg installs or once installed:
    /// `<…/borg> hook <harness> <event>`.
    pub fn recognise(&self, cmd: &str) -> Option<(PathBuf, &'static str)> {
        self.events.iter().chain(self.retired).find_map(|(_, ev)| {
            let prog = cmd.trim().strip_suffix(&format!(" hook {} {ev}", self.harness))?;
            let prog = PathBuf::from(unquote(prog));
            named_borg(&prog).then_some((prog, *ev))
        })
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

    /// Removes borg's hook entries for `ev` from one event's groups; a group left empty by that goes too.
    fn remove_borg(&self, groups: &mut Vec<Value>, ev: &str) -> usize {
        let mut removed = 0;
        groups.retain_mut(|g| {
            let Some(hooks) = g.get_mut("hooks").and_then(Value::as_array_mut) else { return true };
            let n = hooks.len();
            hooks.retain(|h| h.get("command").and_then(Value::as_str).and_then(|c| self.recognise(c)).is_none_or(|(_, e)| e != ev));
            removed += n - hooks.len();
            !(hooks.is_empty() && n > 0)
        });
        removed
    }

    /// borg's (first) hook entry for `ev` among one event's groups.
    fn slot_of<'a>(&self, groups: &'a mut [Value], ev: &str) -> Option<&'a mut Value> {
        groups
            .iter_mut()
            .filter_map(|g| g.get_mut("hooks").and_then(Value::as_array_mut))
            .flatten()
            .find(|h| h.get("command").and_then(Value::as_str).and_then(|c| self.recognise(c)).is_some_and(|(_, e)| e == ev))
    }

    /// The config with borg's hooks merged in (`Ok(None)`: already exactly so).
    ///
    /// `bin` must be named `borg`: that basename is how [`Hooks::recognise`] knows its own hooks, so a
    /// binary named otherwise would be duplicated on every install and never removed by uninstall.
    ///
    /// # Errors
    ///
    /// `bin` not named `borg`, or a config that is no JSON object or whose `hooks` are not shaped as
    /// the harness reads them.
    pub fn install(&self, text: Option<&str>, bin: &Path) -> Result<Option<String>, WiringError> {
        if !named_borg(bin) {
            return Err(WiringError::NotNamedBorg { bin: bin.to_path_buf() });
        }
        let mut m = self.parse(text)?;
        let orig = m.clone();
        let hooks = m.entry("hooks").or_insert_with(|| json!({}));
        let Some(hooks) = hooks.as_object_mut() else { return Err(WiringError::HooksNotObject { file: self.file.clone() }) };
        for (event, ev) in self.events {
            if self.wants(ev) {
                self.merge_event(hooks, event, ev, bin)?;
            } else {
                // A CLI too old for it, or of an unknown version: never written, and taken out.
                self.remove_event(hooks, event, ev);
            }
        }
        self.remove_retired(hooks);
        Ok((m != orig).then(|| render(m, text)))
    }

    /// Exactly one borg hook for canonical event `ev` under native `event`, running `bin`.
    fn merge_event(&self, hooks: &mut Map<String, Value>, event: &'static str, ev: &str, bin: &Path) -> Result<(), WiringError> {
        let want = self.entry(bin, ev);
        let groups = hooks.entry(event).or_insert_with(|| json!([]));
        let Some(groups) = groups.as_array_mut() else { return Err(WiringError::EventNotArray { file: self.file.clone(), event }) };
        let ours: Vec<Value> = groups
            .iter()
            .flat_map(|g| g.get("hooks").and_then(Value::as_array).cloned().unwrap_or_default())
            .filter(|h| h.get("command").and_then(Value::as_str).and_then(|c| self.recognise(c)).is_some_and(|(_, e)| e == ev))
            .collect();
        if ours == [want.clone()] {
            return Ok(()); // already wired to this binary, with this timeout
        }
        // A stale binary or timeout: replaced where it stands, so no other hook changes position (Codex
        // keys its trust by a hook's index).
        if let Some(slot) = (ours.len() == 1).then(|| self.slot_of(groups, ev)).flatten() {
            *slot = want;
            return Ok(());
        }
        self.remove_borg(groups, ev); // none yet, or duplicates: exactly one, after everything else
        groups.push(json!({"hooks": [want]}));
        Ok(())
    }

    /// Removes borg's hooks for canonical event `ev` under native `event`; an event list they alone
    /// filled goes with them. How many went.
    fn remove_event(&self, hooks: &mut Map<String, Value>, event: &str, ev: &str) -> usize {
        let Some(groups) = hooks.get_mut(event).and_then(Value::as_array_mut) else { return 0 };
        let n = self.remove_borg(groups, ev);
        if n > 0 && groups.is_empty() {
            hooks.shift_remove(event);
        }
        n
    }

    /// Removes borg's retired hooks ([`Hooks::remove_event`]). How many went.
    fn remove_retired(&self, hooks: &mut Map<String, Value>) -> usize {
        self.retired.iter().map(|(event, ev)| self.remove_event(hooks, event, ev)).sum()
    }

    /// The config without borg's hooks (`Ok(None)`: there were none; `Ok(Some(None))`: nothing else
    /// was in it, so the file goes). An event list or `hooks` object that only borg filled goes with them.
    ///
    /// # Errors
    ///
    /// A config that is no JSON object ([`Hooks::parse`]).
    pub fn uninstall(&self, text: Option<&str>) -> Result<Option<Option<String>>, WiringError> {
        if text.is_none() {
            return Ok(None);
        }
        let mut m = self.parse(text)?;
        let Some(hooks) = m.get_mut("hooks").and_then(Value::as_object_mut) else { return Ok(None) };
        let mut removed: usize = self.events.iter().map(|(event, ev)| self.remove_event(hooks, event, ev)).sum();
        removed += self.remove_retired(hooks);
        if removed == 0 {
            return Ok(None);
        }
        if hooks.is_empty() {
            m.shift_remove("hooks");
        }
        Ok(Some((!m.is_empty()).then(|| render(m, text))))
    }

    /// Which canonical events the config sends to borg, and to which binary.
    pub fn wired(&self, text: Option<&str>) -> Vec<(&'static str, PathBuf)> {
        let Ok(m) = self.parse(text) else { return Vec::new() };
        let mut out = Vec::new();
        // Each native event once: two canonical events may share one (Claude Code's Stop: stop, wait).
        let mut natives: Vec<&str> = self.events.iter().map(|(e, _)| *e).collect();
        natives.dedup();
        for event in natives {
            for g in m.get("hooks").and_then(|h| h.get(event)).and_then(Value::as_array).into_iter().flatten() {
                for h in g.get("hooks").and_then(Value::as_array).into_iter().flatten() {
                    if let Some((bin, ev)) = h.get("command").and_then(Value::as_str).and_then(|c| self.recognise(c)) {
                        out.push((ev, bin));
                    }
                }
            }
        }
        out
    }

    /// The retired events the config still sends to borg, in table order.
    pub fn leftover(&self, text: Option<&str>) -> Vec<&'static str> {
        let Ok(m) = self.parse(text) else { return Vec::new() };
        let ours = |event: &str, ev: &str| {
            m.get("hooks").and_then(|h| h.get(event)).and_then(Value::as_array).into_iter().flatten().any(|g| {
                g.get("hooks")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .any(|h| h.get("command").and_then(Value::as_str).and_then(|c| self.recognise(c)).is_some_and(|(_, e)| e == ev))
            })
        };
        self.retired.iter().filter(|(event, ev)| ours(event, ev)).map(|(_, ev)| *ev).collect()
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
