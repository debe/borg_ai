//! A reviewed selection is a byte snapshot, not just three booleans: a concurrent cap edit must
//! invalidate an install too. All writers serialize on the sibling, never on the replaced inode.

use std::num::{NonZeroU32, NonZeroU64};
use std::path::Path;
use std::str::FromStr;

use super::{Action, Change, Targets, diff, writes};
use crate::evolution::{self, EvolutionError, Features, Guard, Policy};
use crate::harness::Harness;

pub(super) const FLAGS: &[&str] = &["--features", "--max-cpu", "--max-memory-mib"];

pub(super) const RELOAD: &str =
    "Reload wired harnesses for the selected guidance and wake policy. Older, unstamped streams cannot cancel a queued wake after a change.";

impl Targets {
    pub(super) fn selected(home: Option<&Path>, features: Features) -> Self {
        match home {
            Some(path) => Self { features, ..Self::under(path).probing() },
            None => Self::from_env(features),
        }
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Options {
    pub features: Option<Features>,
    cpu: Cap<NonZeroU32>,
    memory: Cap<NonZeroU64>,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
enum Cap<T> {
    #[default]
    Keep,
    Auto,
    Limit(T),
}

impl<T: FromStr> Cap<T> {
    fn parse(value: &str) -> Result<Self, &'static str> {
        if value == "auto" {
            return Ok(Self::Auto);
        }
        if value.bytes().all(|c| c.is_ascii_digit())
            && let Ok(n) = value.parse()
        {
            return Ok(Self::Limit(n));
        }
        Err("expected a positive integer or auto")
    }
}

impl<T> Cap<T> {
    fn resolve(self, previous: Option<T>) -> Option<T> {
        match self {
            Self::Keep => previous,
            Self::Auto => None,
            Self::Limit(n) => Some(n),
        }
    }
}

impl Options {
    pub fn set(&mut self, flag: &str, value: &str) -> Result<(), &'static str> {
        match flag {
            "--features" if self.features.is_none() => self.features = Some(value.parse()?),
            "--max-cpu" if matches!(self.cpu, Cap::Keep) => self.cpu = Cap::parse(value)?,
            "--max-memory-mib" if matches!(self.memory, Cap::Keep) => self.memory = Cap::parse(value)?,
            _ => return Err("unknown or repeated option"),
        }
        Ok(())
    }

    fn merged(self, p: Policy) -> Policy {
        Policy { features: self.features.unwrap_or(p.features), max_cpu: self.cpu.resolve(p.max_cpu), max_memory_mib: self.memory.resolve(p.max_memory_mib) }
    }
}

pub(super) struct Review {
    pub policy: Policy,
    // `after` is Some only for an actual edit. The policy is never deleted by a command.
    file: Change,
}

impl Review {
    pub fn read(path: std::path::PathBuf) -> Result<Self, EvolutionError> {
        let before = evolution::source(&path)?;
        let policy = evolution::parse(&path, before.as_deref())?;
        Ok(Self { policy, file: Change { path, before, after: None, through_links: true, backup: true } })
    }

    pub fn select(&mut self, options: Options) -> Result<(), EvolutionError> {
        let policy = options.merged(self.policy);
        if policy != self.policy || (self.file.before.is_none() && options != Options::default()) {
            let text = serde_json::to_string_pretty(&policy).map_err(|source| EvolutionError::Invalid { path: self.file.path.clone(), source })?;
            self.file.after = Some(text + "\n");
            self.policy = policy;
        }
        Ok(())
    }

    pub fn show(&self) -> bool {
        let source = if self.file.before.is_none() { " (absent: legacy defaults)" } else { "" };
        let p = self.policy;
        let cpu = p.max_cpu.map_or_else(|| "auto".into(), |n| n.to_string());
        let memory = p.max_memory_mib.map_or_else(|| "auto".into(), |n| n.to_string());
        println!("evolution: {}{source}\n  features: {}  max_cpu: {cpu}  max_memory_mib: {memory}", self.file.path.display(), p.features);
        if self.changed() {
            print!("{}", diff(&self.file.path, self.file.before.as_deref(), self.file.after.as_deref()));
        }
        self.changed()
    }

    pub fn changed(&self) -> bool {
        self.file.after.is_some()
    }

    fn lock(&self, expected: Option<&str>) -> Result<Guard, EvolutionError> {
        let lock = Guard::acquire(&self.file.path)?;
        if evolution::source(&self.file.path)?.as_deref() != expected {
            return Err(EvolutionError::Conflict(self.file.path.clone()));
        }
        Ok(lock)
    }

    /// The required collective config is first, but only after the selection has been revalidated.
    pub fn begin(&self, stamp: &str, configure: impl FnOnce() -> i32) -> Result<Option<Guard>, EvolutionError> {
        let guard = self.lock(self.file.before.as_deref())?;
        if configure() != 0 {
            return Ok(None);
        }
        if self.changed() {
            let landed = writes::land::<EvolutionError>(&self.file, stamp, || Ok((Some(self.file.clone()), Vec::new())));
            if writes::report("", &self.file.path, &landed) != 0 {
                return Ok(None);
            }
        }
        Ok(Some(guard))
    }

    /// Recheck after any wait outside the transaction (notably a question or a download).
    pub fn batch(&self) -> Result<Guard, EvolutionError> {
        self.lock(self.file.after.as_deref().or(self.file.before.as_deref()))
    }
}

#[derive(Default)]
pub(super) struct Args<'a> {
    home: Option<&'a str>,
    apply: bool,
    harness: Option<&'a str>,
    options: Options,
}

impl<'a> Args<'a> {
    pub fn parse(cmd: &str, args: &[&'a str]) -> Result<Self, &'static str> {
        let mut opts = Self::default();
        let mut it = args.iter().copied();
        let allow_apply = !matches!(cmd, "doctor" | "status");
        let allow_selection = matches!(cmd, "evolution" | "install");
        while let Some(flag) = it.next() {
            if allow_selection && FLAGS.contains(&flag) {
                opts.options.set(flag, it.next().ok_or("missing value")?)?;
            } else {
                opts.argument(allow_apply, flag, &mut it)?;
            }
        }
        Ok(opts)
    }

    fn argument(&mut self, allow_apply: bool, flag: &'a str, rest: &mut impl Iterator<Item = &'a str>) -> Result<(), &'static str> {
        match flag {
            "--apply" if allow_apply && !self.apply => self.apply = true,
            "--home" if self.home.is_none() => self.set_home(rest.next())?,
            h if self.harness.is_none() && !h.starts_with('-') => self.harness = Some(h),
            _ => return Err("unknown or repeated option"),
        }
        Ok(())
    }

    fn set_home(&mut self, value: Option<&'a str>) -> Result<(), &'static str> {
        self.home = Some(value.filter(|v| !v.is_empty() && !v.starts_with('-')).ok_or("--home needs a directory")?);
        Ok(())
    }

    pub fn execute(self, cmd: &str) -> Result<i32, EvolutionError> {
        let sandbox = self.home.map(Path::new);
        if let Some(h) = sandbox {
            super::isolate(cmd, h);
        }
        let mut review = Review::read(evolution::path()?)?;
        review.select(self.options)?;
        let targets = Targets::selected(sandbox, review.policy.features);
        match cmd {
            "install" => self.wire(Action::Install, &targets, &review),
            "uninstall" => self.wire(Action::Uninstall, &targets, &review),
            _ => self.inspect_or_evolve(cmd, &targets, &review),
        }
    }

    fn wire(&self, action: Action, targets: &Targets, review: &Review) -> Result<i32, EvolutionError> {
        let Some(hs) = self.harness.and_then(super::parse) else { return Ok(super::usage()) };
        self.install(action, &hs, targets, review)
    }

    fn inspect_or_evolve(&self, cmd: &str, targets: &Targets, review: &Review) -> Result<i32, EvolutionError> {
        if self.harness.is_some() {
            return Ok(super::usage());
        }
        review.show();
        match cmd {
            "status" => {
                super::print_status(targets);
                Ok(0)
            }
            "doctor" => Ok(super::doctor(targets)),
            "evolution" if !self.apply && self.options == Options::default() => Ok(0),
            "evolution" => self.evolve(targets, review),
            _ => Ok(super::usage()),
        }
    }

    fn evolve(&self, targets: &Targets, review: &Review) -> Result<i32, EvolutionError> {
        let refresh = super::refresh::Guidance::plan(targets, &[]);
        if !self.apply {
            refresh.show();
            println!("(dry run: nothing written; add --apply to write)");
            return Ok(refresh.code());
        }
        let stamp = format!("{}Z", super::utc(crate::learn::now_ms()));
        let Some(_lock) = review.begin(&stamp, || 0)? else { return Ok(1) };
        let code = refresh.apply(targets, &stamp);
        println!("{RELOAD}");
        Ok(code)
    }

    fn install(&self, action: Action, hs: &[&dyn Harness], t: &Targets, review: &Review) -> Result<i32, EvolutionError> {
        let refresh = if self.options == Options::default() {
            super::refresh::Guidance::default()
        } else {
            review.show();
            super::refresh::Guidance::plan(t, hs)
        };
        let bin = super::bin();
        if !self.apply {
            refresh.show();
            return Ok(super::run(action, hs, t, &bin, false).max(refresh.code()));
        }
        let stamp = format!("{}Z", super::utc(crate::learn::now_ms()));
        let Some(lock) = review.begin(&stamp, || 0)? else { return Ok(1) };
        let code = super::run(action, hs, t, &bin, true).max(refresh.apply(t, &stamp));
        drop(lock);
        if code == 0 && action == Action::Install {
            finish_install(t, review)?;
        }
        Ok(code)
    }
}

fn finish_install(t: &Targets, review: &Review) -> Result<(), EvolutionError> {
    println!("{RELOAD}");
    if t.env && t.features.uses_store() {
        drop(review.batch()?);
        crate::service::auto();
    }
    Ok(())
}
