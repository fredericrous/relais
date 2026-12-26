//! Reports for greenlift: what the ledger says about runs, the harness, holdouts,
//! reviewers and repairs (`report`).
//!
//! It sits on `greenlift-core`, `greenlift-policy`, `greenlift-admission`,
//! `greenlift-ledger`, `greenlift-routing` and `greenlift-verify` and names
//! nothing above them.

pub mod report;

/// Crate version, which is the workspace's.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
