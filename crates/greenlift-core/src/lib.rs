//! greenlift-core: the lowest layer of relais — ids, contract, acceptance, money,
//! host process facts, filesystem helpers, the coordinator wire protocol and the
//! lifecycle. It depends on no other workspace member.

pub mod acceptance;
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

/// Scratch-directory test helpers. `pub`, not `#[cfg(test)]`: the
/// integration suites under `tests/` build this crate as an ordinary
/// dependency and cannot see `pub`, so this is the one
/// visibility that lets the library helper and the suites share one
/// guard and one prefix instead of each rolling their own.
#[doc(hidden)]
pub mod test_support;
