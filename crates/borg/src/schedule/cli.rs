//! Parse the manager's options, never the wrapped program's arguments. The slice after `--` stays in
//! its original OS representation through both launches.

use std::ffi::OsString;
use std::str::FromStr;

use super::{Hints, Target};

pub(super) const HELP: &str = "usage: borg schedule estimate [--cpu N] [--memory-mib N] [--json] -- PROGRAM [ARG...]
       borg schedule run [--label NAME] [--cpu N] [--memory-mib N] [--wait-seconds N] [--no-borrow] -- PROGRAM [ARG...]
       borg schedule status [--json]
       borg schedule resize TICKET (--cpu N | --memory-mib N) [--json]";

/// Guard: a default wait of fifteen minutes bounds stalled submissions, not child runtime.
const DEFAULT_WAIT: u64 = 900;

pub(super) enum Command<'a> {
    Help,
    Estimate(Spec<'a>, bool),
    Run(Spec<'a>, u64),
    Status(bool),
    Resize(u64, Target, bool),
}

pub(super) struct Spec<'a> {
    pub argv: &'a [OsString],
    pub label: Option<&'a str>,
    pub hints: Hints,
    /// It must not start on CPUs that others may want back.
    pub no_borrow: bool,
}

#[derive(Default)]
struct Flags<'a> {
    label: Option<&'a str>,
    cpu: Option<u32>,
    memory: Option<u64>,
    wait: Option<u64>,
    json: bool,
    no_borrow: bool,
}

fn number<T: FromStr>(s: &str) -> Option<T> {
    s.bytes().all(|b| b.is_ascii_digit()).then(|| s.parse().ok()).flatten()
}

fn positive<T: FromStr + Default + PartialEq>(s: &str) -> Option<T> {
    number(s).filter(|n: &T| *n != T::default())
}

fn once<T>(field: &mut Option<T>, value: T) -> Option<()> {
    field.replace(value).is_none().then_some(())
}

impl<'a> Flags<'a> {
    fn value(&mut self, name: &str, v: &'a str, running: bool) -> Option<()> {
        match name {
            "--cpu" => once(&mut self.cpu, positive(v)?),
            "--memory-mib" => once(&mut self.memory, positive(v)?),
            "--label" if running && super::store::label_ok(v) => once(&mut self.label, v),
            "--wait-seconds" if running => once(&mut self.wait, number::<u64>(v).filter(|n| n.checked_mul(1000).is_some())?),
            _ => None,
        }
    }

    fn parse(args: &'a [OsString], running: bool) -> Option<Self> {
        let mut opts = Self::default();
        let mut iter = args.iter();
        while let Some(option) = iter.next() {
            let switch = match option.to_str()? {
                "--json" if !running => &mut opts.json,
                "--no-borrow" if running => &mut opts.no_borrow,
                name => {
                    opts.value(name, iter.next()?.to_str()?, running)?;
                    continue;
                }
            };
            if std::mem::replace(switch, true) {
                return None;
            }
        }
        Some(opts)
    }
}

pub(super) fn parse(args: &[OsString]) -> Option<Command<'_>> {
    let sep = args.iter().position(|s| s == "--").unwrap_or(args.len());
    let (before, after) = args.split_at(sep);
    if before.iter().any(|s| s == "-h" || s == "--help") {
        return Some(Command::Help);
    }
    let (name, flags) = before.split_first()?;
    match (name.to_str()?, after) {
        ("resize", []) => resize(flags),
        ("status", []) => match flags {
            [] => Some(Command::Status(false)),
            [one] if one == "--json" => Some(Command::Status(true)),
            _ => None,
        },
        ("run" | "estimate", [_, child @ ..]) => ready(name == "run", flags, child),
        _ => None,
    }
}

fn resize(args: &[OsString]) -> Option<Command<'_>> {
    let (ticket, flags) = args.split_first()?;
    let text = ticket.to_str()?;
    let number = positive(text.strip_prefix('J').unwrap_or(text))?;
    let flags = Flags::parse(flags, false)?;
    let target = match (flags.cpu, flags.memory) {
        (Some(cpu), None) => Target::Cpu(cpu),
        (None, Some(memory)) => Target::MemoryMib(memory),
        _ => return None,
    };
    Some(Command::Resize(number, target, flags.json))
}

fn ready<'a>(run: bool, flags: &'a [OsString], argv: &'a [OsString]) -> Option<Command<'a>> {
    if argv.first()?.is_empty() {
        return None;
    }
    let flags = Flags::parse(flags, run)?;
    let hints = Hints {
        cpu: flags.cpu,
        memory_mib: flags.memory,
        shared_daemon: super::daemon::starts_client(argv),
        placement: cfg!(target_os = "linux"),
        ..Hints::default()
    };
    let spec = Spec { argv, label: flags.label, hints, no_borrow: flags.no_borrow };
    Some(if run { Command::Run(spec, flags.wait.unwrap_or(DEFAULT_WAIT)) } else { Command::Estimate(spec, flags.json) })
}
