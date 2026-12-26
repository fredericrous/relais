//! Routing and learning for greenlift: what a task is routed to (`route`,
//! `router`), what the machine trusts (`trust`), how a review settles
//! (`review_outcome`) and what the learner derives from recorded runs
//! (`learn`).
//!
//! It sits on `greenlift-core`, `greenlift-policy`, `greenlift-admission` and
//! `greenlift-ledger` and names nothing above them.

pub mod learn;
pub mod review_outcome;
pub mod route;
pub mod router;
pub mod trust;

/// Crate version, which is the workspace's: the learner stamps it on every
/// artifact it writes as `greenlift_version`.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
