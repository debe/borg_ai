//! The ring round this machine's cube: a segment for each CPU jobs may use, in the colour of the drone whose job
//! holds it, as far as it is used brighter, and lines from the drones to the CPUs their jobs hold. Jobs that wait,
//! and those that borrow idle CPUs, are dots outside it. Pure: `views/cube/local.rs` says what the jobs hold,
//! `scene.rs` projects it, `paint.rs` draws it.
//!
//! All of its shape is worked out once, when the jobs change (`Ring::set`), in units of the machine's place; a frame
//! only projects the points (`Ring::place`), so it allocates nothing.

#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::suboptimal_flops,
    reason = "f32 graphics over counts of CPUs and jobs; f32::mul_add is a libm call on wasm32 without FMA"
)]

use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, TAU};

use crate::scene::{P2, Tone, ix};

/// Display: the ring's inner edge, world units: outside the drones' own ring, which widens with them.
const RADIUS: f32 = 0.62;
const CLEAR: f32 = 0.12;
/// Display: how thick a held and a free CPU is, how far out the dots are, and the names of CPUs and jobs when the
/// view is near.
const HELD: f32 = 0.12;
const FREE: f32 = 0.07;
const DOTS: f32 = 0.24;
const NUMBERS: f32 = -0.07;
const NAMES: f32 = 0.32;
/// Display: the gap between two jobs and between two CPUs of one, radians, and at most this part of a CPU.
const GAP: (f32, f32) = (0.05, 0.2);
const SEAM: (f32, f32) = (0.008, 0.06);
/// Display: the ring's roundness: this many straight pieces, or one for each CPU.
const PIECES: usize = 96;
/// Display: the angle between two dots.
const DOT_STEP: f32 = 0.1;
/// Display: a light runs down a drone's line once in this many seconds: about as fast as an idle view turns, so it
/// asks for no more frames.
pub const FLOW_S: f32 = 4.0;
/// Guard: the most CPUs drawn; past it each would be under a pixel.
const MOST: usize = 1024;

/// What a job does on the ring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stand {
    Holds,
    /// The command ended, and what it left behind holds the share.
    LeftOver,
    /// It runs on idle CPUs without a share: none of the ring is its own.
    Borrows,
    Waits,
}

/// A job as the ring takes it.
#[derive(Clone, Debug)]
pub struct Load {
    pub stand: Stand,
    pub tone: Tone,
    /// Its drone, by the model's string id of the session.
    pub session: Option<u32>,
    /// Its places on the ring.
    pub seats: Vec<u32>,
    /// CPUs in use, if known.
    pub used: Option<f32>,
    pub name: String,
}

/// The CPUs jobs may use, and the jobs.
#[derive(Clone, Debug, Default)]
pub struct Loads {
    /// The number of each place's CPU, where known.
    pub cpus: Vec<Option<u32>>,
    /// Places held by a job that is not known.
    pub taken: Vec<u32>,
    /// How many of the free ones Borg leaves free.
    pub spare: usize,
    /// A job may have held more than its `seats`, so none of the others is free for sure.
    pub unsure: bool,
    pub jobs: Vec<Load>,
}

/// How a segment is drawn, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Look {
    Spare,
    /// Free as far as is known.
    Unsure,
    Free,
    /// Held by a job that is not known.
    Taken,
    LeftOver,
    /// Held, and how much of it is used is not known.
    Held,
    /// Held; what is used of it is drawn over it.
    Part,
    Used,
}

impl Look {
    /// How strongly it is filled and outlined.
    #[must_use]
    pub const fn ink(self) -> (f32, f32) {
        match self {
            Self::Spare => (0.0, 0.16),
            Self::Unsure => (0.0, 0.32),
            Self::Free => (0.07, 0.32),
            Self::Taken => (0.45, 0.0),
            Self::LeftOver => (0.14, 0.7),
            Self::Held => (0.6, 0.0),
            Self::Part => (0.3, 0.0),
            Self::Used => (0.95, 0.0),
        }
    }
}

/// A part of the ring: `2 * n` points from `first` on, its outer edge and back along the inner one.
#[derive(Clone, Copy, Debug)]
pub struct Seg {
    pub look: Look,
    pub tone: Tone,
    pub first: u32,
    pub n: u32,
    /// The job that holds it.
    pub job: Option<u32>,
}

/// A CPU's place: the point in its middle, who holds it, or whether Borg leaves it free.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seat {
    pub at: u32,
    pub job: Option<u32>,
    pub free: bool,
    pub spare: bool,
    /// A free one that a job may have held: that is not on record.
    pub unsure: bool,
    pub cpu: Option<u32>,
}

/// A job's own point: the middle of its CPUs, or its dot.
#[derive(Clone, Debug)]
pub struct Spot {
    /// None: it holds CPUs, and none of them is known.
    pub at: Option<u32>,
    /// Where its name goes.
    name_at: Option<u32>,
    pub name: String,
    pub stand: Stand,
    pub tone: Tone,
    session: Option<u32>,
    /// Its drone, by its index in the scene.
    pub drone: Option<u32>,
}

impl Spot {
    /// The drone a line leads from, with a light that runs along it, and the point it leads to. A waiting job has none.
    #[must_use]
    pub fn line(&self) -> Option<(u32, u32)> {
        self.drone.zip(self.at).filter(|_| self.stand != Stand::Waits)
    }
}

/// A number or name beside the ring, for the near view.
#[derive(Clone, Debug)]
pub struct Text {
    pub at: u32,
    pub text: String,
    pub tone: Tone,
}

#[derive(Default)]
pub struct Ring {
    pts: Vec<[f32; 3]>,
    /// The points as last projected.
    pub p: Vec<P2>,
    /// In drawing order: by look, then colour.
    pub segs: Vec<Seg>,
    pub seats: Vec<Seat>,
    pub spots: Vec<Spot>,
    pub texts: Vec<Text>,
    /// The job under the pointer: all of its CPUs show it.
    pub hot: Option<u32>,
}

/// The shape as it is worked out.
struct Build<'a> {
    ring: &'a mut Ring,
    radius: f32,
    step: f32,
}

/// Where a place lies: the ring is tilted, so that it is seen from the front and from above.
fn round(angle: f32, r: f32) -> [f32; 3] {
    let (sin, cos) = angle.sin_cos();
    [cos * r, sin * r * 0.62, sin * r * 0.78]
}

impl Build<'_> {
    fn point(&mut self, angle: f32, out: f32) -> u32 {
        self.ring.pts.push(round(angle, self.radius + out));
        ix(self.ring.pts.len() - 1)
    }

    fn middle(&self, seat: usize) -> f32 {
        (seat as f32 + 0.5) * self.step - FRAC_PI_2
    }

    /// A part of the ring from angle `a` to `b`.
    fn seg(&mut self, (a, b): (f32, f32), thick: f32, look: Look, tone: Tone, job: Option<u32>) {
        let pieces = ((b - a) / TAU * PIECES as f32).ceil().clamp(1.0, PIECES as f32) as u32;
        let first = ix(self.ring.pts.len());
        let at = |k: u32| a + (b - a) * k as f32 / pieces as f32;
        for k in 0..=pieces {
            self.point(at(k), thick);
        }
        for k in (0..=pieces).rev() {
            self.point(at(k), 0.0);
        }
        self.ring.segs.push(Seg { look, tone, first, n: pieces + 1, job });
    }

    /// Where the place `i` begins and ends; the gap to the next job is wider than that to a CPU of the same one.
    fn span(&self, i: usize) -> (f32, f32) {
        let (seats, n) = (&self.ring.seats, self.ring.seats.len());
        let gap = |other: usize| {
            let same = seats[i].job.is_some() && seats[i].job == seats[other].job;
            let (most, part) = if same { SEAM } else { GAP };
            0.5 * most.min(self.step * part)
        };
        let start = i as f32 * self.step - FRAC_PI_2;
        (start + gap((i + n - 1) % n), start + self.step - gap((i + 1) % n))
    }

    fn seat(&mut self, i: usize, jobs: &[Load]) {
        let (seat, span) = (self.ring.seats[i], self.span(i));
        match seat.job.and_then(|job| jobs.get(job as usize)) {
            Some(job) => {
                let look = match (job.stand, job.used) {
                    (Stand::LeftOver, _) => Look::LeftOver,
                    (_, None) => Look::Held,
                    _ => Look::Part,
                };
                self.seg(span, HELD, look, job.tone, seat.job);
                // What a job uses fills its CPUs one after the other: which one is busy is not known.
                let before = job.seats.iter().position(|s| *s as usize == i).unwrap_or(0);
                let part = (job.used.unwrap_or(0.0) - before as f32).clamp(0.0, 1.0);
                if part > 0.0 {
                    self.seg((span.0, span.0 + (span.1 - span.0) * part), HELD, Look::Used, job.tone, seat.job);
                }
            }
            None if seat.spare => self.seg(span, FREE, Look::Spare, Tone::Green, None),
            None if seat.free && seat.unsure => self.seg(span, FREE, Look::Unsure, Tone::Green, None),
            None if seat.free => self.seg(span, FREE, Look::Free, Tone::Green, None),
            None => self.seg(span, HELD, Look::Taken, Tone::Dim, None),
        }
    }

    /// The jobs' own points: in the middle of their CPUs; for those without, side by side outside the ring.
    fn spots(&mut self, jobs: Vec<Load>) {
        let outside = |job: &Load| matches!(job.stand, Stand::Waits | Stand::Borrows);
        let step = DOT_STEP.min(TAU / jobs.iter().filter(|job| outside(job)).count().max(1) as f32);
        let mut dots = 0u16;
        for job in jobs {
            let angle = if outside(&job) {
                dots = dots.saturating_add(1);
                Some((f32::from(dots - 1) * step - FRAC_PI_2, DOTS))
            } else {
                job.seats.get(job.seats.len() / 2).map(|seat| (self.middle(*seat as usize), HELD))
            };
            let at = angle.map(|(angle, out)| self.point(angle, out));
            let name_at = angle.filter(|_| !outside(&job)).map(|(angle, _)| self.point(angle, NAMES));
            self.ring.spots.push(Spot { at, name_at, name: job.name, stand: job.stand, tone: job.tone, session: job.session, drone: None });
        }
    }

    fn texts(&mut self) {
        for i in 0..self.ring.seats.len() {
            if let Some(cpu) = self.ring.seats[i].cpu {
                let (at, tone) = (self.point(self.middle(i), NUMBERS), if self.ring.seats[i].job.is_some() { Tone::Bright } else { Tone::Dim });
                self.ring.texts.push(Text { at, text: cpu.to_string(), tone });
            }
        }
        let names = self.ring.spots.iter().filter_map(|spot| Some(Text { at: spot.name_at?, text: spot.name.clone(), tone: spot.tone }));
        self.ring.texts.extend(names.collect::<Vec<_>>());
    }
}

fn seats(loads: &Loads) -> Vec<Seat> {
    let mut seats: Vec<Seat> =
        loads.cpus.iter().take(MOST).map(|cpu| Seat { at: 0, job: None, free: true, spare: false, unsure: loads.unsure, cpu: *cpu }).collect();
    for (j, job) in loads.jobs.iter().enumerate() {
        for &i in &job.seats {
            if let Some(seat) = seats.get_mut(i as usize) {
                (seat.job, seat.free) = (Some(ix(j)), false);
            }
        }
    }
    for &i in &loads.taken {
        if let Some(seat) = seats.get_mut(i as usize) {
            seat.free = false;
        }
    }
    seats.iter_mut().rev().filter(|seat| seat.free).take(loads.spare).for_each(|seat| seat.spare = true);
    seats
}

impl Ring {
    /// Takes the CPUs and jobs; `drones` is how many circle the machine. Allocates.
    pub fn set(&mut self, loads: Option<Loads>, drones: f32) {
        *self = Self::default();
        let Some(loads) = loads else { return };
        self.seats = seats(&loads);
        let step = TAU / self.seats.len().max(1) as f32;
        let mut build = Build { ring: self, radius: RADIUS.max(drones + CLEAR), step };
        for i in 0..build.ring.seats.len() {
            build.ring.seats[i].at = build.point(build.middle(i), 0.5 * HELD);
            build.seat(i, &loads.jobs);
        }
        build.spots(loads.jobs);
        build.texts();
        self.segs.sort_by_key(|seg| (seg.look, seg.tone.ix()));
        self.p = vec![P2::default(); self.pts.len()];
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pts.is_empty()
    }

    /// Finds each job's drone among those the scene has.
    pub fn bind(&mut self, drones: &HashMap<u32, u32>) {
        for spot in &mut self.spots {
            spot.drone = spot.session.and_then(|session| drones.get(&session)).copied();
        }
    }

    /// How far from the machine it reaches, world units.
    #[must_use]
    pub fn reach(&self) -> f32 {
        self.pts.iter().map(|p| p[0].hypot(p[1]).hypot(p[2])).fold(0.0, f32::max)
    }

    /// Projects its points round `centre`. O(points).
    pub fn place(&mut self, centre: [f32; 3], project: impl Fn([f32; 3]) -> P2) {
        for (p, at) in self.p.iter_mut().zip(&self.pts) {
            *p = project([centre[0] + at[0], centre[1] + at[1], centre[2] + at[2]]);
        }
    }

    #[must_use]
    pub fn at(&self, point: u32) -> P2 {
        self.p.get(point as usize).copied().unwrap_or_default()
    }

    /// The middle of place `i`.
    #[must_use]
    pub fn seat(&self, i: u32) -> Option<P2> {
        self.seats.get(i as usize).map(|seat| self.at(seat.at))
    }

    /// The nearest place or dot within reach of a screen point, and how far it is: a place's index, or a job's.
    #[must_use]
    pub fn hit(&self, x: f32, y: f32) -> Option<(f32, Result<u32, u32>)> {
        let far = |p: P2| (p.x - x).hypot(p.y - y);
        // As wide as a place is on screen, and never so small that it is hard to point at.
        let wide = (0.5 * TAU / self.seats.len().max(1) as f32).clamp(0.5 * HELD, HELD);
        let seats = self.seats.iter().enumerate().map(|(i, seat)| {
            let p = self.at(seat.at);
            (far(p), (wide * p.s).max(6.0), seat.job.ok_or(ix(i)))
        });
        let dots = self.spots.iter().enumerate().filter(|(_, spot)| matches!(spot.stand, Stand::Waits | Stand::Borrows));
        let dots = dots.filter_map(|(j, spot)| Some((far(self.at(spot.at?)), 7.0, Ok(ix(j)))));
        seats.chain(dots).filter(|(d, reach, _)| d <= reach).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(d, _, what)| (d, what))
    }

    /// The segment's points as projected.
    #[must_use]
    pub fn outline(&self, seg: &Seg) -> &[P2] {
        self.p.get(seg.first as usize..(seg.first + 2 * seg.n) as usize).unwrap_or_default()
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn load(stand: Stand, seats: &[u32], used: Option<f32>) -> Load {
        Load { stand, tone: Tone::Job0, session: Some(1), seats: seats.to_vec(), used, name: "build".into() }
    }

    pub fn loads(n: u32, spare: usize, jobs: Vec<Load>) -> Loads {
        Loads { cpus: (0..n).map(Some).collect(), taken: Vec::new(), spare, unsure: false, jobs }
    }

    fn ring(loads: Loads) -> Ring {
        let mut ring = Ring::default();
        ring.set(Some(loads), 0.3);
        ring
    }

    fn count(ring: &Ring, look: Look) -> usize {
        ring.segs.iter().filter(|seg| seg.look == look).count()
    }

    #[test]
    fn every_cpu_is_held_or_free_or_left_free() {
        let jobs = vec![load(Stand::Holds, &[0, 1, 2], Some(1.5)), load(Stand::LeftOver, &[5], None), load(Stand::Waits, &[], None)];
        let ring = ring(Loads { taken: vec![6], ..loads(9, 1, jobs) });
        let looks = [Look::Spare, Look::Free, Look::Taken, Look::LeftOver, Look::Held, Look::Part, Look::Used].map(|look| count(&ring, look));
        assert_eq!(looks, [1, 3, 1, 1, 0, 3, 2], "one and a half of three CPUs are used");
        let unsure = super::tests::ring(Loads { unsure: true, ..loads(4, 1, vec![load(Stand::Holds, &[0], None)]) });
        assert_eq!([Look::Spare, Look::Free, Look::Unsure].map(|look| count(&unsure, look)), [1, 0, 2]);
        assert!(ring.seats[8].spare && !ring.seats[7].spare, "which one stays free is not known: the last free one is drawn so");
        assert!(ring.segs.is_sorted_by_key(|seg| (seg.look, seg.tone.ix())));
        let points: usize = ring.segs.iter().map(|seg| ring.outline(seg).len()).sum();
        assert_eq!(points, ring.segs.iter().map(|seg| 2 * seg.n as usize).sum::<usize>());
    }

    #[test]
    fn a_job_that_borrows_or_waits_holds_no_cpu() {
        let ring = ring(loads(4, 0, vec![load(Stand::Borrows, &[], Some(2.0)), load(Stand::Waits, &[], None)]));
        assert_eq!((count(&ring, Look::Free), ring.segs.len()), (4, 4));
        assert!(ring.spots.iter().all(|spot| spot.at.is_some()), "each has its dot");
    }

    /// No CPUs, one, and more than fit: no segment ends before it begins, none covers another.
    #[test]
    fn any_number_of_cpus_makes_a_ring() {
        for n in [0u32, 1, 14, 64, 256, 5000] {
            let ring = ring(loads(n, 1, vec![load(Stand::Holds, &(0..n / 2).collect::<Vec<_>>(), None)]));
            assert_eq!(ring.seats.len(), (n as usize).min(MOST));
            let build = Build { step: TAU / n.clamp(1, MOST as u32) as f32, radius: 1.0, ring: &mut { ring } };
            let spans: Vec<_> = (0..build.ring.seats.len()).map(|i| build.span(i)).collect();
            assert!(spans.iter().all(|(a, b)| a < b) && spans.windows(2).all(|two| two[0].1 < two[1].0), "{n}");
        }
        let mut none = Ring::default();
        none.set(None, 0.3);
        assert!(none.is_empty() && none.hit(0.0, 0.0).is_none());
    }

    #[test]
    fn the_ring_lies_outside_the_drones() {
        let mut ring = Ring::default();
        ring.set(Some(loads(4, 0, Vec::new())), 2.0);
        assert!(ring.reach() > 2.0 + CLEAR);
    }

    #[test]
    fn a_point_names_the_job_or_the_free_cpu() {
        let mut ring = ring(loads(8, 0, vec![load(Stand::Holds, &[0, 1], None), load(Stand::Waits, &[], None)]));
        ring.place([0.0; 3], |at| P2 { x: at[0] * 100.0, y: at[1] * 100.0, s: 100.0, z: 0.0 });
        let hit = |p: P2| ring.hit(p.x, p.y).map(|(_, what)| what);
        assert_eq!([1, 5].map(|i| hit(ring.seat(i).unwrap())), [Some(Ok(0)), Some(Err(5))]);
        assert_eq!(hit(ring.at(ring.spots[1].at.unwrap())), Some(Ok(1)));
        assert_eq!(ring.hit(0.0, 0.0), None);
    }
}
