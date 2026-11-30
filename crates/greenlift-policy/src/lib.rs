//! greenlift-policy: the policy layer of relais — the repository and machine
//! policy (`relais.toml`, `machine.toml`), the model catalog, the outcome
//! vocabulary, the integration-tool probes and the worker backends. It
//! depends only on `greenlift-core`. It is internal to relais
//! (`publish = false`): every module is `pub` so the crate above can reach it,
//! and none of that surface is stable for outside callers.

pub mod backend;
pub mod catalog;
pub mod outcome;
pub mod policy;
pub mod tooling;
