//! The ports of greenlift: traits that application code (runner, routing,
//! report) holds in place of an adapter, and the values those traits name.
//! This crate depends on `greenlift-core` only (policy joins when a port needs
//! it): it never names SQLite or an operating-system binding itself.

mod clock;
mod error;
mod records;
mod routed_by;
mod run_ledger;

pub use clock::{now_rfc3339, Clock, FixedClock, SystemClock};
pub use error::{BackendError, LedgerError};
pub use records::{Actor, DecisionAnswer, EvidenceKind, RecordedVia, Transition, LEGACY_ACTORS};
pub use routed_by::RoutedBy;
pub use run_ledger::{
    Booking, CandidatePublication, CheckTimingRow, ChildOf, ChildRun, EvidenceLog, EvidenceOrigin,
    LedgerClock, LiveDispatch, RunLedger, RunRecords, TransitionLog, UsageBooks, UsageEvent,
    VerificationSnapshot,
};
