//! What `borg setup` does once the engineer confirmed: the config (a backup first), the team's mesh
//! command, the vector model and indexes, the wiring, an optional import. Only a failed write is an
//! error; a mesh or vector step that fails is a WARN with its fix in the summary, never the end of setup.

use crate::collective;
use crate::evolution::EvolutionError;
use crate::install::selection::Review;
use crate::install::{self, Change};
use crate::learn;

use super::collectives::Mesh;
use super::prompt::Prompt;

/// Writes the config change, reported on one line (`install::writes`, as for every file borg writes);
/// 1 if it failed. The change is planned again on the config as it is now (`config::change`), so a
/// config edited while setup waited for the confirmation keeps the edit, and the line says so.
#[must_use]
pub fn config(planned: &Change, want: &super::config::Want, stamp: &str) -> i32 {
    let landed = install::writes::land(planned, stamp, || super::config::change(&planned.path, want).map(|c| (c, Vec::new())));
    install::writes::report("", &planned.path, &landed)
}

/// Runs `borg mesh <args>`; a missing borg-mesh or a failure becomes a WARN in `warns`.
fn run_mesh(args: &[String], warns: &mut Vec<String>) -> bool {
    let line = format!("borg mesh {}", args.join(" "));
    let Some(bin) = install::sibling("mesh") else {
        warns.push(format!("borg-mesh is not installed: cargo install borg-mesh --locked, then `{line}`"));
        return false;
    };
    println!("running: {line}");
    let ok = std::process::Command::new(bin).args(args).status().is_ok_and(|s| s.success());
    if !ok {
        warns.push(format!("`{line}` did not finish: fix what it printed and run it again"));
    }
    ok
}

/// The team's mesh command; whether it finished. Its admin may print a first invite right away, unless
/// the collective's relay is `disabled`: an invite then needs the mesh daemon running first
/// (`direct_note`; `services`: setup's services step starts it).
pub fn mesh(m: &Mesh, services: bool, ask: &mut Prompt, warns: &mut Vec<String>, review: &Review) -> Result<bool, EvolutionError> {
    let ok = run_mesh(&m.args(), warns);
    let Mesh::Init(name) = m else { return Ok(ok) };
    if ok && direct_only(name) {
        println!("{}", direct_note(name, services));
    } else if ok && ask.yes_no("Print an invite ticket for a teammate now?", false) {
        drop(review.batch()?);
        run_mesh(&["invite".into(), "--collective".into(), name.clone()], warns);
    }
    Ok(ok)
}

/// Why a founded collective with relays disabled gets no invite yet, and what comes first: with the
/// services step (`services`), the daemon it starts; without, `borg mesh serve` by hand. Never a
/// second daemon beside the service's for the same key.
fn direct_note(name: &str, services: bool) -> String {
    let invite = format!("borg mesh invite --collective {name}");
    if services {
        format!("relay disabled: an invite needs the mesh daemon running; setup starts it as a service at its end (or says to run it by hand), then `{invite}`")
    } else {
        format!("relay disabled: start `borg mesh serve --collective {name}` first, then `{invite}`")
    }
}

/// Whether the configured collective `name` reaches its members by direct addresses only.
fn direct_only(name: &str) -> bool {
    let cfg = collective::load().ok().flatten();
    cfg.is_some_and(|c| c.collectives.iter().any(|e| e.name == name && e.relay.as_deref() == Some("disabled")))
}

/// Whether `m` is done already: a collective is founded once, and its membership in the store
/// (borg-mesh's `mesh/membership.json`) is the mark. A join always runs (it changes nothing twice).
#[must_use]
pub fn done(m: &Mesh) -> bool {
    matches!(m, Mesh::Init(name) if collective::store(&learn::home(), name).join("mesh/membership.json").is_file())
}

/// Writes each harness's changes (`install::write`: each file planned again right before its write,
/// reported as such when it changed since the plan, then the directories it emptied tidied as `borg install`
/// tidies them); 1 if any failed.
#[must_use]
pub fn wire(wiring: &[super::Wire], t: &install::Targets, stamp: &str) -> i32 {
    let bin = install::bin();
    let r = install::Replan { action: install::Action::Install, targets: t, bin: &bin };
    wiring.iter().map(|(h, changes)| install::write(&r, *h, changes, stamp)).max().unwrap_or(0)
}

/// How many past corrections setup imports. Guard: setup ends within minutes, one model call per
/// correction; `borg assimilate --apply` imports the rest whenever the engineer runs it.
const IMPORT_LIMIT: &str = "50";

/// Offers to import corrections from past sessions (model calls, so never under `--yes`).
pub fn import(ask: &mut Prompt, review: &Review) -> Result<(), EvolutionError> {
    let question = format!("Import corrections from your past sessions now (borg assimilate --apply --limit {IMPORT_LIMIT}; model calls)?");
    if ask.yes_no(&question, false) {
        drop(review.batch()?);
        crate::assimilate::main(&["--apply", "--limit", IMPORT_LIMIT], &learn::ask_claude);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_founder_without_relays_is_not_sent_to_run_a_second_daemon() {
        let with = direct_note("acme", true);
        assert!(!with.contains("mesh serve") && with.contains("borg mesh invite --collective acme"), "the service is the daemon: {with}");
        let without = direct_note("acme", false);
        assert!(without.contains("borg mesh serve --collective acme"), "no services step: by hand: {without}");
    }
}
