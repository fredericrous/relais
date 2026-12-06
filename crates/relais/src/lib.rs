//! relais — a coding-agent execution companion. See `docs/SPEC.md`.
//!
//! The core unit is a task with an immutable contract and a sequence of
//! recorded attempts. The runner, not a model, owns transitions and
//! acceptance (SPEC §1). Nothing in this crate equates a check pass with
//! semantic correctness, or a worker's completion message with acceptance.

pub mod adapter;
pub mod context;
pub mod coordinator;
pub mod doctor;
pub mod exhaustion;
pub mod hook;
pub mod install;
pub mod ipc;
pub mod native_pricing;
pub mod programme;
pub mod prune;
pub mod quiet;
pub mod reap;
pub mod repo;
pub mod report;
pub mod resume;
pub mod runner;
pub mod seed;
pub mod shared_state;
pub mod verify;

/// Crate version as reported by `relais --version`.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_routing_crate_stamps_the_version_relais_reports() {
        assert_eq!(greenlift_routing::version(), super::version());
    }
}
