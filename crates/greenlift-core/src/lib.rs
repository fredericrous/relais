//! greenlift-core: the lowest layer of greenlift — ids, contract, acceptance, money,
//! host process facts, filesystem helpers, the coordinator wire protocol and the
//! lifecycle. It depends on no other workspace member. It is internal to
//! greenlift (`publish = false`): every module is `pub` so the crate above can
//! reach it, and none of that surface is stable for outside callers.

pub mod acceptance;
pub mod backoff;
pub mod contract;
pub mod disk;
pub mod fsclone;
pub mod fsutil;
pub mod git;
pub mod homeprint;
pub mod ids;
pub mod lifecycle;
pub mod money;
pub mod native;
pub mod orchestration;
pub mod paths;
pub mod procs;
pub mod protocol;
pub mod rng;
pub mod storage_full;
pub mod task_labels;
pub mod units;

/// Scratch-directory test helpers, compiled under `cfg(test)` or the `testing`
/// feature. `pub`, not private: the crate above this one and its integration
/// suites build this crate as an ordinary dependency and cannot see
/// `cfg(test)` items, so the `testing` feature is how they reach one guard and
/// one prefix instead of each rolling their own.
#[doc(hidden)]
#[cfg(any(test, feature = "testing"))]
pub mod test_support;
