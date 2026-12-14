//! The ports of relais: traits that application code (runner, routing,
//! report) holds in place of an adapter, and the values those traits name.
//! This crate depends on `greenlift-core` and `greenlift-policy` only: it
//! never names SQLite or an operating-system binding.

mod clock;
mod error;
mod records;
mod routed_by;

pub use clock::{now_rfc3339, Clock, FixedClock, SystemClock};
pub use error::{BackendError, LedgerError};
pub use records::{Actor, DecisionAnswer, EvidenceKind, RecordedVia, Transition, LEGACY_ACTORS};
pub use routed_by::RoutedBy;
