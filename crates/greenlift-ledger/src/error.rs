//! The ledger's error type and the parsers that turn stored text into typed values.

use crate::RoutedBy;
use greenlift_core::lifecycle::{RunPurpose, State};
use greenlift_core::money::CostCompleteness;
use greenlift_policy::policy::Tier;
pub use greenlift_ports::{BackendError, LedgerError};

/// Turn a SQLite error into the ledger's own, reading what a caller acts on
/// once. The orphan rule keeps `From<rusqlite::Error> for LedgerError` out
/// of this crate, so a `?` on a rusqlite result goes through [`SqlResultExt::db`].
pub(crate) fn backend(error: rusqlite::Error) -> LedgerError {
    let busy = crate::is_busy(&error);
    let constraint = matches!(
        &error,
        rusqlite::Error::SqliteFailure(failure, _)
            if failure.code == rusqlite::ErrorCode::ConstraintViolation
    );
    let storage_full = greenlift_core::storage_full::sqlite_full(&error);
    LedgerError::Backend(BackendError::new(
        Box::new(error),
        busy,
        constraint,
        storage_full,
    ))
}

pub(crate) trait SqlResultExt<T> {
    fn db(self) -> std::result::Result<T, LedgerError>;
}

impl<T> SqlResultExt<T> for std::result::Result<T, rusqlite::Error> {
    fn db(self) -> std::result::Result<T, LedgerError> {
        self.map_err(backend)
    }
}

pub(super) type Result<T> = std::result::Result<T, LedgerError>;

/// A state string as the ledger stored it. An unrecognised one is a
/// corrupt row — a value from a newer greenlift, a truncated write, a hand
/// edit — and the caller is told, rather than the state silently reading
/// as "no such run" or the process aborting mid-report.
pub(super) fn parse_state(stored: &str) -> Result<State> {
    State::parse(stored).map_err(|unknown| LedgerError::Corrupt {
        what: unknown.what.into(),
        detail: unknown.to_string(),
    })
}

/// A tier string as an attempt row stored it.
pub(super) fn parse_tier(stored: &str) -> Result<Tier> {
    Tier::parse(stored).ok_or_else(|| LedgerError::Corrupt {
        what: "attempt tier".into(),
        detail: format!("`{stored}` is not a tier this greenlift knows"),
    })
}

/// A `routed_by` string as a dispatch row stored it. An unparseable value
/// is a corrupt row, never silently read as `ConservativeBaseline` — that
/// would assert a decision was actually made when the string just names
/// nothing this greenlift knows.
pub(super) fn parse_routed_by(stored: &str) -> Result<RoutedBy> {
    RoutedBy::parse(stored).ok_or_else(|| LedgerError::Corrupt {
        what: "dispatch routed_by".into(),
        detail: format!("`{stored}` is not a routing decision this greenlift knows"),
    })
}

/// A run purpose string as a run row stored it.
pub(super) fn parse_run_purpose(stored: &str) -> Result<RunPurpose> {
    RunPurpose::parse(stored).map_err(|unknown| LedgerError::Corrupt {
        what: unknown.what.into(),
        detail: unknown.to_string(),
    })
}

/// A cost completeness string as a trial row stored it — the same
/// quoted-JSON spelling `record_usage` writes (SPEC §11): `NULL` means
/// "not settled yet", never `Unknown`, which is a positive claim that
/// settlement happened and reported no usage.
pub(super) fn parse_cost_completeness(stored: &str) -> Result<CostCompleteness> {
    serde_json::from_str(stored).map_err(|e| LedgerError::Corrupt {
        what: "trial cost completeness".into(),
        detail: e.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error as _;

    fn sqlite(code: i32) -> rusqlite::Error {
        rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(code),
            Some("database or disk is full".into()),
        )
    }

    #[test]
    fn a_converted_sqlite_error_keeps_its_flags_message_and_source() {
        // (code, busy, constraint, storage_full)
        let table = [
            (rusqlite::ffi::SQLITE_BUSY, true, false, false),
            (rusqlite::ffi::SQLITE_LOCKED, false, false, false),
            (rusqlite::ffi::SQLITE_CONSTRAINT, false, true, false),
            (rusqlite::ffi::SQLITE_READONLY, false, false, false),
            (rusqlite::ffi::SQLITE_CANTOPEN, false, false, false),
            (rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE, false, true, false),
            (rusqlite::ffi::SQLITE_BUSY_SNAPSHOT, true, false, false),
            (rusqlite::ffi::SQLITE_FULL, false, false, true),
        ];
        for (code, busy, constraint, full) in table {
            let error = backend(sqlite(code));
            assert_eq!(error.is_busy(), busy, "busy for {code}");
            assert_eq!(error.is_constraint(), constraint, "constraint for {code}");
            assert_eq!(error.is_storage_full(), full, "storage full for {code}");
            assert!(error.to_string().starts_with("ledger: "), "{error}");
            let source = match &error {
                LedgerError::Backend(b) => b.source.downcast_ref::<rusqlite::Error>(),
                other => panic!("not a backend error: {other:?}"),
            };
            assert!(source.is_some(), "source reaches the rusqlite error");
        }
        let full = backend(sqlite(rusqlite::ffi::SQLITE_FULL));
        assert!(
            full.source().is_none(),
            "the variant itself has no chained source"
        );
        assert_eq!(full.to_string(), "ledger: database or disk is full");
    }
}
