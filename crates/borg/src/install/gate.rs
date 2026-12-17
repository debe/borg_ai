//! The harness CLI's version behind `borg install` and `borg doctor`: a hook (`Harness::since`) or an
//! adapter part (`AdapterPart::since`) that needs one is written only for a CLI that meets it, and
//! doctor compares what is wired with the CLI that answered.
//!
//! Where the version comes from ([`Cli`]): `<cli> --version`, asked once per `plan` and only for an
//! install of a harness with such a gate (an uninstall removes everything and asks nothing), or one given
//! version, with no process (tests). Cost: one process per gated harness per install, cut off after 5 s
//! (`super::version`); doctor asks no more than it already did. The checks are O(events + parts).

use crate::harness::version::Version;
use crate::harness::wiring::Hooks;
use crate::harness::{Harness, Level};

use super::{Action, Targets, change::read, parts, version, which};

/// Where [`Targets`] gets a harness CLI's version.
#[derive(Debug, Clone, Copy)]
pub(super) enum Cli {
    /// Its `--version` (`super::version`), asked only for a harness with a gate.
    Probe,
    /// Every harness's CLI is at this version (None: unknown): no process runs.
    Given(Option<Version>),
}

impl Targets {
    /// The same locations, each CLI's version asked (`borg install --home`, `borg setup --home`).
    #[must_use]
    pub(super) fn probing(self) -> Self {
        Targets { cli: Cli::Probe, ..self }
    }

    /// The same locations for `h` alone, its CLI's version asked once now ([`cli_version`]; never for an
    /// uninstall, which asks nothing): `borg install` plans `h` with it and replans every file before its
    /// write (install/writes.rs), so one process runs per gated harness, not one per file. A given
    /// version stays as it is, with no process.
    #[must_use]
    pub(super) fn pinned(&self, action: Action, h: &dyn Harness) -> Targets {
        let cli = if action == Action::Install { cli_version(self, h) } else { None };
        Targets { cli: Cli::Given(cli), ..self.clone() }
    }
}

/// The version of `h`'s CLI under `t` that its gates are compared with: None for a harness with none
/// (no process runs), and when the CLI is missing, silent or names no version.
pub(super) fn cli_version(t: &Targets, h: &dyn Harness) -> Option<Version> {
    if !gated(h) {
        return None;
    }
    match t.cli {
        Cli::Given(v) => v,
        Cli::Probe => which(h.probe().cli).and_then(|p| version(&p)).and_then(|l| Version::in_line(&l)),
    }
}

/// Whether anything `borg install` writes for `h` needs a CLI version: a hook or an adapter part.
fn gated(h: &dyn Harness) -> bool {
    !h.since().is_empty() || h.adapter_parts().iter().any(|p| p.since.is_some())
}

/// `h`'s hooks and adapter parts that need a CLI version against `cli`, the version its CLI answered
/// (None: a line with no version): one installed that the CLI does not meet (install takes it out), one
/// missing that it does; for a part also one of another text, each named with the fix that clears it
/// (`parts::gate_checks`).
pub(super) fn checks(h: &dyn Harness, t: &Targets, cli: Option<Version>) -> Vec<(Level, String)> {
    let mut out = hook_checks(h, t, cli);
    out.extend(parts::gate_checks(h, t, cli));
    out
}

/// What [`checks`] says of `h`'s CLI version: `2.1.350`, or that it is unknown.
pub(super) fn have(cli: Option<Version>) -> String {
    cli.map_or_else(|| "of an unknown version".to_string(), |v| v.to_string())
}

/// [`checks`] for `h`'s hooks. Nothing when borg is not wired there or the config cannot be read (the
/// wiring checks say so).
fn hook_checks(h: &dyn Harness, t: &Targets, cli: Option<Version>) -> Vec<(Level, String)> {
    let Some(k) = Hooks::of(h).filter(|k| !k.since.is_empty()).map(|k| k.at(cli)) else { return Vec::new() };
    let Ok(text) = read(&t.path(h)) else { return Vec::new() };
    let wired = k.wired(text.as_deref());
    if wired.is_empty() {
        return Vec::new();
    }
    let (name, bin, have) = (h.name(), h.probe().cli, have(cli));
    let mut out: Vec<(Level, String)> = k
        .unmet(&wired)
        .into_iter()
        .map(|(ev, since)| {
            (Level::Warn, format!("{name}: hook {ev} needs {bin} {since} or later, this one is {have} (borg install {name} --apply takes it out)"))
        })
        .collect();
    let late: Vec<&str> = k.missing(&wired).into_iter().filter(|e| k.gate(e).is_some()).collect();
    if !late.is_empty() {
        out.push((Level::Warn, format!("{name}: hooks missing for {}, which {bin} {have} has (borg install {name} --apply)", late.join(", "))));
    }
    out
}
