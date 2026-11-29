//! relais — a coding-agent execution companion. See `docs/SPEC.md`.
//!
//! The core unit is a task with an immutable contract and a sequence of
//! recorded attempts. The runner, not a model, owns transitions and
//! acceptance (SPEC §1). Nothing in this crate equates a check pass with
//! semantic correctness, or a worker's completion message with acceptance.

pub mod acceptance;
pub mod adapter;
pub mod admission;
pub mod backend;
pub mod catalog;
pub mod context;
pub mod contract;
pub mod coordinator;
pub mod disk;
pub mod doctor;
pub mod exhaustion;
pub mod fsclone;
pub mod fsutil;
pub mod git;
pub mod holdout;
pub mod homeprint;
pub mod hook;
pub mod ids;
pub mod install;
pub mod ipc;
pub mod learn;
pub mod ledger;
pub mod lifecycle;
pub mod money;
pub mod native;
pub mod native_pricing;
pub mod orchestration;
pub mod outcome;
pub mod paths;
pub mod policy;
pub mod procs;
pub mod programme;
pub mod protocol;
pub mod prune;
pub mod quiet;
pub mod reap;
pub mod repo;
pub mod report;
pub mod resume;
pub mod review_outcome;
pub mod rng;
pub mod route;
pub mod router;
pub mod runner;
pub mod seed;
pub mod shared_state;
pub mod storage_full;
pub mod task_labels;
/// Scratch-directory test helpers. `pub`, not `#[cfg(test)]`: the
/// integration suites under `tests/` build this crate as an ordinary
/// dependency and cannot see `pub(crate)`, so this is the one
/// visibility that lets the library helper and the suites share one
/// guard and one prefix instead of each rolling their own.
#[doc(hidden)]
pub mod test_support;
pub mod tooling;
pub mod trust;
pub mod units;
pub mod verify;
pub mod workspace;

/// Crate version as reported by `relais --version`.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
