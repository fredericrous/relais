//! Deferring `SIGINT` and `SIGTERM` for the verbs that must finish a step.

use greenlift_core::procs::interrupt;

use super::CliError;

/// Defers SIGINT and SIGTERM so work already begun (a reservation pushed, a
/// ticket being committed) is carried to its end instead of being left
/// behind by a dying process.
pub(super) fn defer_signals(operation: &'static str) -> Result<(), CliError> {
    interrupt::defer().map_err(|cause| CliError::Operational {
        operation,
        cause: Box::new(cause),
    })
}
