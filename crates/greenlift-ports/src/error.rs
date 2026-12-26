//! The ledger's error type, free of any storage engine's own.

/// A failure of the storage engine behind a ledger, with the three facts a
/// caller acts on read once, at conversion, so no consumer downcasts to an
/// engine's error type. `LedgerError` has no `source()` chain, as before the
/// move: the three flags and the message are the contract.
#[derive(Debug)]
#[non_exhaustive]
pub struct BackendError {
    pub source: Box<dyn std::error::Error + Send + Sync>,
    /// Another connection holds a lock: retry after a wait.
    pub busy: bool,
    /// A uniqueness, foreign-key or check constraint refused the write.
    pub constraint: bool,
    /// The disk is full (SPEC §10).
    pub storage_full: bool,
}

impl BackendError {
    /// A backend failure with the three flags a caller acts on, read by the
    /// adapter that converts its own error. Outside this crate this is the
    /// only way to build one: the struct may gain a flag. The flags are, in
    /// order, `busy`, `constraint`, `storage_full`.
    pub fn new(
        source: Box<dyn std::error::Error + Send + Sync>,
        busy: bool,
        constraint: bool,
        storage_full: bool,
    ) -> Self {
        Self {
            source,
            busy,
            constraint,
            storage_full,
        }
    }
}

#[derive(Debug)]
pub enum LedgerError {
    /// The storage engine failed.
    Backend(BackendError),
    Io(std::io::Error),
    /// A stored row this binary cannot read: an unknown state string, a
    /// receipt that is not JSON. A ledger is external state — truncated,
    /// hand-edited or written by another version — so reading one is a
    /// fallible operation, never an assertion about what SQLite holds.
    Corrupt {
        what: String,
        detail: String,
    },
    /// The ledger carries more applied migrations than this binary knows:
    /// a newer greenlift wrote it, and writing it back could lose what that
    /// version recorded.
    SchemaAhead {
        found: u64,
        known: u64,
    },
    /// A read-only open met a ledger on another schema than this binary's,
    /// older or newer. A reader that cannot migrate cannot tell what the
    /// columns mean, so it does not read.
    SchemaMismatch {
        found: u64,
        known: u64,
    },
    /// Another connection holds the ledger, so a write-ahead-log checkpoint
    /// could not finish. The file is intact; closing it again once that
    /// connection ends succeeds. Not the same as `Backend` with `busy` set
    /// ([`LedgerError::is_busy`]): that is a statement refused for a lock and
    /// retried by the caller; this is a close that could not checkpoint.
    Busy {
        what: String,
    },
}

impl LedgerError {
    /// Does this error say the disk is full (SPEC §10)?
    pub fn is_storage_full(&self) -> bool {
        match self {
            LedgerError::Io(e) => greenlift_core::storage_full::is_full(e),
            LedgerError::Backend(b) => b.storage_full,
            LedgerError::Corrupt { .. }
            | LedgerError::SchemaAhead { .. }
            | LedgerError::SchemaMismatch { .. }
            | LedgerError::Busy { .. } => false,
        }
    }

    /// Did the storage engine refuse because another connection holds a lock?
    pub fn is_busy(&self) -> bool {
        matches!(self, LedgerError::Backend(b) if b.busy)
    }

    /// Did a constraint refuse the write?
    pub fn is_constraint(&self) -> bool {
        matches!(self, LedgerError::Backend(b) if b.constraint)
    }
}

impl std::fmt::Display for LedgerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LedgerError::Backend(b) => write!(f, "ledger: {}", b.source),
            LedgerError::Io(e) => write!(f, "ledger: {e}"),
            LedgerError::Corrupt { what, detail } => {
                write!(f, "ledger: {what} cannot be read: {detail}")
            }
            LedgerError::SchemaAhead { found, known } => write!(
                f,
                "ledger: {found} applied migration(s), this greenlift knows {known} — \
                 a newer greenlift wrote this ledger; upgrade greenlift or point \
                 GREENLIFT_STATE_DIR at another one"
            ),
            LedgerError::SchemaMismatch { found, known } => write!(
                f,
                "ledger: {found} applied migration(s), this greenlift reads {known} — \
                 not read; the next greenlift that writes it migrates it"
            ),
            LedgerError::Busy { what } => write!(
                f,
                "ledger: busy: {what}; another connection is using it — \
                 retry once it has finished"
            ),
        }
    }
}

impl std::error::Error for LedgerError {}

impl From<std::io::Error> for LedgerError {
    fn from(e: std::io::Error) -> Self {
        LedgerError::Io(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_constructor_sets_the_flags_and_the_messages_are_pinned() {
        let b = LedgerError::Backend(BackendError::new("locked".into(), true, false, false));
        assert_eq!(b.to_string(), "ledger: locked");
        assert!(b.is_busy() && !b.is_constraint() && !b.is_storage_full());
        let busy = LedgerError::Busy { what: "wal".into() };
        assert_eq!(
            busy.to_string(),
            "ledger: busy: wal; another connection is using it — retry once it has finished"
        );
        assert!(
            !busy.is_busy(),
            "Busy is a failed close, not a Backend lock refusal"
        );
    }

    #[test]
    fn a_backend_error_keeps_the_ledger_prefix_and_its_flags() {
        let full = LedgerError::Backend(BackendError {
            source: "database or disk is full".into(),
            busy: false,
            constraint: false,
            storage_full: true,
        });
        assert_eq!(full.to_string(), "ledger: database or disk is full");
        assert!(full.is_storage_full());
        assert!(!full.is_busy());
        assert!(!full.is_constraint());
    }
}
