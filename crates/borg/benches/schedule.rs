//! CPU work at the scheduling boundary, not CLI startup or kernel latency. Count allocations on the
//! benchmark thread only, as the Cube's frame bench does; prepare all cases before measuring them.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable)]

mod runner;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;

use borg::schedule::bench;
use runner::Runner;

thread_local! {
    static ALLOCS: Cell<u64> = const { Cell::new(0) };
}

struct Counting;

fn count() {
    let _ = ALLOCS.try_with(|v| v.set(v.get().wrapping_add(1)));
}

// SAFETY: all requests go to System unchanged. The const-initialized thread-local count cannot allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: forwarding the caller's valid layout.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: forwarding the caller's valid layout.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count();
        // SAFETY: same pointer, layout and new size; System owns the allocation.
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: same pointer and layout as originally allocated by System.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn measure(r: &mut Runner, name: &str, work: impl FnMut() -> u64) {
    if let Some(allocations) = run(r, name, work) {
        assert_eq!(allocations, 0, "schedule/{name}");
    }
}

/// Reports what one warmed call allocates. Net reactions allocate; pure arithmetic must not.
fn run(r: &mut Runner, name: &str, mut work: impl FnMut() -> u64) -> Option<u64> {
    if !r.wants("schedule", name) {
        return None;
    }
    black_box(work());
    let before = ALLOCS.get();
    black_box(work());
    let allocations = ALLOCS.get() - before;
    eprintln!("schedule/{name}: {allocations} warmed allocations");
    r.bench("schedule", name, || black_box(work()));
    Some(allocations)
}

fn main() {
    let mut r = Runner::from_env();
    for n in [1, 32, 256] {
        measure(&mut r, &format!("select_{n}"), bench::select(n));
        run(&mut r, &format!("admit_{n}"), bench::admit(n));
    }
    for n in [0, 32] {
        measure(&mut r, &format!("measure_{n}"), bench::measure(n));
        run(&mut r, &format!("estimate_{n}"), bench::estimate(n));
    }
    measure(&mut r, "propose_20", bench::propose());
    run(&mut r, "control_20", bench::control());
    for n in [1, 32] {
        measure(&mut r, &format!("io_{n}"), bench::io(n));
    }
    r.finish();
}
