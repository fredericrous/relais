//! Verification for relais: running a task's checks (`verify`), finding what a
//! repository declares (`repo`) and telling an exhausted attempt from a failed
//! one (`exhaustion`).
//!
//! It sits on `greenlift-core`, `greenlift-policy`, `greenlift-admission`,
//! `greenlift-ledger` and `greenlift-routing` and names nothing above them.

pub mod exhaustion;
pub mod repo;
pub mod verify;

/// Crate version, which is the workspace's.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
