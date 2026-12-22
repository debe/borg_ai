//! Messaging, learning and scheduling for Borg's CLI, mesh, web and evals. **Internal API, no semver.**
//! Borg's crates pin this version. Depend on the `borg` binary and its documented files instead.

#[cfg(not(unix))]
compile_error!("borg supports Unix only (Linux, macOS): it relies on process groups, signals and Unix file modes");

pub mod absorb;
pub mod assimilate;
pub mod assimilate_dir;
mod attention;
pub mod check_async;
pub mod clock;
pub mod collective;
pub mod completions;
pub mod conscience;
pub mod cues;
pub mod escalation;
pub mod evolution;
pub mod expert;
mod expert_route;
pub mod facets;
pub mod facts;
pub mod fence;
mod fold;
pub mod follow;
pub mod forget;
mod glmm;
pub mod handoff;
pub mod harness;
pub mod hook;
pub mod install;
pub mod jsonl;
pub mod judge_length;
pub mod learn;
pub mod listen;
pub mod live;
pub mod memory;
pub mod memory_export;
pub mod mesh;
pub mod moves;
pub mod msg;
pub mod names;
pub mod notes;
mod notify;
pub mod ope;
pub mod outcome;
pub mod pools;
#[doc(hidden)]
pub mod predict;
pub mod prefilter;
pub mod presence;
mod procs;
pub mod protocol;
pub mod queen;
pub mod rank;
mod rank_ope;
pub mod rank_view;
pub mod reach;
pub mod reexec;
pub mod review_fix;
#[doc(hidden)]
pub mod runner;
pub mod schedule;
pub mod select;
pub mod service;
pub mod stats;
pub mod steer;
pub mod sweep;
#[doc(hidden)]
pub mod systems;
pub mod top;
mod top_live;
pub mod trust;
pub mod update;
pub mod variants;
pub mod vectors;
pub mod veto;
#[doc(hidden)]
pub mod whole;
pub mod why;
pub mod wording_replay;
mod worktree;
