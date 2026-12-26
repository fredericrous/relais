//! greenlift-admission: the host-scheduling layer of greenlift — admission
//! (leases, host slots, orphan fencing), task workspaces (isolated, in place
//! and reused) and holdouts. It depends only on `greenlift-core` and
//! `greenlift-policy`. It is internal to greenlift (`publish = false`): every
//! module is `pub` so the crate above can reach it, and none of that surface
//! is stable for outside callers.

pub mod admission;
pub mod holdout;
pub mod workspace;
