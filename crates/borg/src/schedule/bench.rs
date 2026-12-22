//! Prepared real workloads for the out-of-crate bench. The timed closures perform no setup or I/O.

/// The pure part of `admit`: fit arithmetic over the same queue, without the net.
pub fn select(rows: usize) -> impl FnMut() -> u64 {
    super::queue::bench_standing(rows)
}

pub fn admit(rows: usize) -> impl FnMut() -> u64 {
    super::queue::bench(rows)
}

pub fn estimate(samples: usize) -> impl FnMut() -> u64 {
    super::model::bench(samples)
}

/// The pure part of `estimate`.
pub fn measure(samples: usize) -> impl FnMut() -> u64 {
    super::model::bench_options(samples)
}

/// The pure part of `control`.
pub fn propose() -> impl FnMut() -> u64 {
    super::control::bench_proposals()
}

pub fn control() -> impl FnMut() -> u64 {
    super::control::bench()
}

pub fn io(disks: usize) -> impl FnMut() -> u64 {
    super::io::bench(disks)
}
