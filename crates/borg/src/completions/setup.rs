//! Automation choices, harness installation, local scheduling and service management.

use super::{Command, HARNESSES, cmd};

pub(super) const COMMANDS: &[Command] = &[
    cmd(
        "setup",
        &[("[--features LIST] [--yes] [--no-vectors]", "guided setup: automation, collectives, team, vectors, wiring")],
        &[],
        crate::install::setup::FLAGS,
    ),
    cmd(
        "evolution",
        &[(
            "[--features LIST] [--max-cpu N|auto] [--max-memory-mib N|auto] [--home DIR] [--apply]",
            "select messaging, learning, scheduling or none; preview before applying",
        )],
        &[],
        crate::install::FLAGS,
    ),
    cmd(
        "install",
        &[("<HARNESS|all> [--features LIST] [--apply]", "wire hooks and selected guidance; also accepts evolution caps")],
        &[HARNESSES, "all"],
        crate::install::FLAGS,
    ),
    cmd("uninstall", &[("<HARNESS|all> [--apply]", "unwire them")], &[HARNESSES, "all"], &["--apply", "--home"]),
    cmd(
        "schedule",
        &[
            ("estimate|run [options] -- PROGRAM [ARG...]", "estimate or supervise a local ready command"),
            ("status [--json]", "local capacity, reservations and I/O per non-rotational device"),
            ("resize TICKET (--cpu N | --memory-mib N) [--json]", "request one verified change to a running job"),
        ],
        &["estimate", "run", "status", "resize"],
        &["--cpu", "--memory-mib", "--wait-seconds", "--label", "--no-borrow", "--json"],
    ),
    cmd("status", &[("", "each collective's lessons, outcomes and wiring")], &[], &["--home"]),
    cmd("doctor", &[("", "what is broken: config, hooks, adapters, the model CLI")], &[], &["--home"]),
    cmd(
        "service",
        &[("[status|install|restart|remove]", "borg's background services: a mesh daemon per team collective, and borg web")],
        crate::service::SUBS,
        &[],
    ),
    Command { path: true, ..cmd("collective", &[("[DIR]", "which collective a directory belongs to")], &[], &[]) },
    cmd("vectors", &[("[--fetch|--rebuild] [--store LESSONS]", "the vector model and index")], &[], &["--fetch", "--rebuild", "--store"]),
    cmd("completions", &[("<bash|zsh|fish>", "a shell completion script")], &["bash", "zsh", "fish"], &[]),
    cmd("version", &[("", "borg's version (also --version, -V)")], &[], &[]),
    cmd(
        "update",
        &[("[--check] [--quiet] [--json]", "install the latest release and refresh the wiring; --check: is there one (exit 10), who runs what")],
        &[],
        &["--check", "--quiet", "--json"],
    ),
];
