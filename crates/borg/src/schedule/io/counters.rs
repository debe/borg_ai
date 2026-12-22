use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Guard: a gap longer than two half-second samples is not live pressure evidence.
const MAX_GAP: Duration = Duration::from_secs(1);
/// Derived: counts per nanosecond are multiplied by the number of nanoseconds in a second.
const NS_PER_SECOND: u128 = Duration::from_secs(1).as_nanos();
/// Derived: 100 percentage points represent a full interval.
const PERCENT: u32 = 100;
/// Protocol: the write completions field follows read merges, read sectors and read time.
const DISK_FIELDS_BETWEEN_READS_AND_WRITES: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct Number(pub u32, pub u32);

impl Number {
    pub(super) fn parse(text: &str) -> Option<Self> {
        let (major, minor) = text.split_once(':')?;
        Some(Self(major.parse().ok()?, minor.parse().ok()?))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Generation {
    pub node: (u64, u64), // sysfs filesystem and inode
    pub sequence: Option<u64>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Device {
    pub number: Number,
    pub name: String,
    pub generation: Option<Generation>,
}

#[derive(Default)]
pub(super) struct Catalog {
    pub devices: Vec<Device>,
    pub index: HashMap<Number, usize>,
    pub available: bool,
}

impl Catalog {
    pub(super) fn reindex(&mut self) {
        self.index.clear();
        self.index.extend(self.devices.iter().enumerate().map(|(i, dev)| (dev.number, i)));
    }

    pub(super) fn same(&self, device: &Device) -> Option<usize> {
        device.generation?;
        let index = *self.index.get(&device.number)?;
        (&self.devices[index] == device).then_some(index)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Count {
    pub read: u64,
    pub write: u64,
}

impl Count {
    pub(super) fn delta(self, after: Self) -> Option<Self> {
        Some(Self { read: after.read.checked_sub(self.read)?, write: after.write.checked_sub(self.write)? })
    }

    pub(super) fn active(self) -> bool {
        self.read != 0 || self.write != 0
    }

    pub(super) fn tps(self, elapsed: Duration) -> Option<u64> {
        per_second(u128::from(self.read) + u128::from(self.write), elapsed)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Cell {
    #[default]
    Absent,
    Invalid,
    Value(Count),
}

impl Cell {
    pub(super) fn count(self, fresh: bool) -> Option<Count> {
        match self {
            Self::Value(count) => Some(count),
            Self::Absent if fresh => Some(Count::default()),
            Self::Absent | Self::Invalid => None,
        }
    }

    fn record(&mut self, count: Option<Count>) {
        *self = match (*self, count) {
            (Self::Absent, Some(count)) => Self::Value(count),
            _ => Self::Invalid,
        };
    }
}

pub(super) fn valid_gap(elapsed: Duration) -> bool {
    !elapsed.is_zero() && elapsed <= MAX_GAP
}

fn per_second(delta: u128, elapsed: Duration) -> Option<u64> {
    if !valid_gap(elapsed) {
        return None;
    }
    u64::try_from(delta * NS_PER_SECOND / elapsed.as_nanos()).ok()
}

pub(super) fn rate(before: u64, after: u64, elapsed: Duration) -> Option<u64> {
    per_second(u128::from(after.checked_sub(before)?), elapsed)
}

pub(super) fn diskstats(text: &str, catalog: &Catalog, counts: &mut [Cell]) {
    for line in text.lines() {
        let mut fields = line.split_ascii_whitespace();
        let Some((number, name)) = disk_key(&mut fields) else { continue };
        let Some(&i) = catalog.index.get(&number) else { continue };
        if catalog.devices[i].name == name {
            counts[i].record(disk_count(&mut fields));
        } else {
            counts[i] = Cell::Invalid;
        }
    }
}

fn disk_key<'a>(fields: &mut impl Iterator<Item = &'a str>) -> Option<(Number, &'a str)> {
    let number = Number(fields.next()?.parse().ok()?, fields.next()?.parse().ok()?);
    Some((number, fields.next()?))
}

fn disk_count<'a>(fields: &mut impl Iterator<Item = &'a str>) -> Option<Count> {
    let read = fields.next()?.parse().ok()?;
    let write = fields.nth(DISK_FIELDS_BETWEEN_READS_AND_WRITES)?.parse().ok()?;
    Some(Count { read, write })
}

pub(super) fn iostat(text: &str, catalog: &Catalog, counts: &mut [Cell]) {
    for line in text.lines() {
        let mut fields = line.split_ascii_whitespace();
        let Some(number) = fields.next().and_then(Number::parse) else { continue };
        let Some(&i) = catalog.index.get(&number) else { continue };
        counts[i].record(io_count(fields));
    }
}

fn set_counter(slot: &mut Option<u64>, text: &str) -> Option<()> {
    if slot.is_some() {
        return None;
    }
    *slot = Some(text.parse().ok()?);
    Some(())
}

fn io_count<'a>(fields: impl Iterator<Item = &'a str>) -> Option<Count> {
    let (mut read, mut write) = (None, None);
    for field in fields {
        if let Some(value) = field.strip_prefix("rios=") {
            set_counter(&mut read, value)?;
        } else if let Some(value) = field.strip_prefix("wios=") {
            set_counter(&mut write, value)?;
        }
    }
    Some(Count { read: read?, write: write? })
}

pub(super) fn psi(text: &str) -> Option<u64> {
    let mut some = text.lines().map(str::split_ascii_whitespace).filter_map(|mut fields| (fields.next()? == "some").then_some(fields));
    let fields = some.next()?;
    if some.next().is_some() {
        return None;
    }
    let mut result = None;
    for total in fields.filter_map(|field| field.strip_prefix("total=")) {
        set_counter(&mut result, total)?;
    }
    result
}

#[derive(Clone, Copy)]
pub(super) struct TimedPsi {
    pub at: Instant,
    pub total: u64,
}

#[derive(Clone, Copy)]
pub(super) struct Pressure {
    pub elapsed: Duration,
    stalled: Duration,
}

impl Pressure {
    pub(super) fn new(before: TimedPsi, after: TimedPsi) -> Option<Self> {
        let elapsed = after.at.checked_duration_since(before.at)?;
        let stalled = Duration::from_micros(after.total.checked_sub(before.total)?);
        (!elapsed.is_zero()).then_some(Self { elapsed, stalled })
    }

    pub(super) fn at_least(self, pct: u128) -> bool {
        self.stalled.as_nanos() * u128::from(PERCENT) >= pct * self.elapsed.as_nanos()
    }

    pub(super) fn pct(self) -> f64 {
        // PSI's accounting granularity can put a boundary's charge in the next interval.
        self.stalled.min(self.elapsed).as_secs_f64() * f64::from(PERCENT) / self.elapsed.as_secs_f64()
    }
}
