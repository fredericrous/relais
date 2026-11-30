//! relais — a coding-agent execution companion. See `docs/SPEC.md`.
//!
//! The core unit is a task with an immutable contract and a sequence of
//! recorded attempts. The runner, not a model, owns transitions and
//! acceptance (SPEC §1). Nothing in this crate equates a check pass with
//! semantic correctness, or a worker's completion message with acceptance.

pub mod adapter;
pub mod admission;
pub mod backend;
pub mod catalog;
pub mod context;
pub mod coordinator;
pub mod doctor;
pub mod exhaustion;
pub mod holdout;
pub mod hook;
pub mod install;
pub mod ipc;
pub mod learn;
pub mod ledger;
pub mod native_pricing;
pub mod outcome;
pub mod policy;
pub mod programme;
pub mod prune;
pub mod quiet;
pub mod reap;
pub mod repo;
pub mod report;
pub mod resume;
pub mod review_outcome;
pub mod route;
pub mod router;
pub mod runner;
pub mod seed;
pub mod shared_state;
pub mod tooling;
pub mod trust;
pub mod verify;
pub mod workspace;

/// Crate version as reported by `relais --version`.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
