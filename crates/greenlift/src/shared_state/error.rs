//! What a [`super::SharedState`] call can come to besides its answer.

use std::path::PathBuf;

use super::types::ResourceId;
use greenlift_core::money::MicroUsd;

/// Why a shared-state call did not do what it was asked.
///
/// This is all a [`super::SharedState`] implementation returns: the shared
/// layer's own errors (an-t10, an-t11) and the three a local read of
/// `machine.toml` can raise (`Home`, `Read`, `Invalid`). What the node's own
/// ledger, claim files and registry add is [`super::node::NodeError`].
#[derive(Debug)]
pub enum SharedStateError {
    /// The fence moved: the hold expired or another acquire bumped the
    /// epoch. The holder stops new work on it (an-t11).
    LeaseLost { resource: ResourceId, epoch: u64 },
    /// A claim the caller held is no longer its own.
    ClaimLost { resource: ResourceId },
    /// A compare-and-set found another value than the one expected.
    CasConflict {
        expected: Option<String>,
        found: Option<String>,
    },
    /// The primary cannot be reached; the operation fails closed (an-t10).
    Unreachable { detail: String },
    /// The task grant's budget cannot cover the reservation (an-t10).
    SliceExhausted {
        requested: MicroUsd,
        remaining: MicroUsd,
    },
    /// The primary refused the call for a stated reason.
    Refused { reason: String },
    /// `machine.toml` selects `external`, and this build has no shared-state
    /// client (an-t06): greenlift refuses rather than split the cap.
    ExternalAbsent { machine_toml: PathBuf },
    /// No home directory, so no machine path resolves.
    Home(greenlift_core::paths::HomeUnset),
    /// A local file could not be read.
    Read {
        path: PathBuf,
        cause: std::io::Error,
    },
    /// The node's settings file could not be edited (locked, unreadable,
    /// unwritable, or not valid): the message is the local writer's own.
    SettingsWrite {
        cause: Box<dyn std::error::Error + Send + Sync>,
    },
    /// A local file was read and is not valid.
    Invalid {
        path: PathBuf,
        cause: Box<dyn std::error::Error + Send + Sync>,
    },
}

impl SharedStateError {
    /// Whether this is [`super::SharedState::holds`]'s default refusal,
    /// [`super::HOLDS_UNSUPPORTED`]. The reason text is the compatibility
    /// contract with an implementation built before the method existed, so
    /// every caller asks here instead of comparing the string itself.
    pub fn is_holds_unsupported(&self) -> bool {
        matches!(self, SharedStateError::Refused { reason } if reason == super::HOLDS_UNSUPPORTED)
    }
}

impl std::fmt::Display for SharedStateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SharedStateError::LeaseLost { resource, epoch } => {
                write!(
                    f,
                    "lease_lost: {resource} is no longer held at epoch {epoch}"
                )
            }
            SharedStateError::ClaimLost { resource } => {
                write!(f, "claim_lost: {resource} is held by another holder")
            }
            SharedStateError::CasConflict { expected, found } => write!(
                f,
                "cas_conflict: expected {}, found {}",
                expected.as_deref().unwrap_or("nothing"),
                found.as_deref().unwrap_or("nothing")
            ),
            SharedStateError::Unreachable { detail } => {
                write!(f, "the shared-state primary is unreachable: {detail}")
            }
            SharedStateError::SliceExhausted {
                requested,
                remaining,
            } => write!(
                f,
                "slice_exhausted: {} micro-USD requested, {} left in the task grant's budget",
                requested.to_micros(),
                remaining.to_micros()
            ),
            SharedStateError::Refused { reason } => write!(f, "refused: {reason}"),
            SharedStateError::ExternalAbsent { machine_toml } => write!(
                f,
                "machine.toml {} sets shared_state = \"external\", but this greenlift build \
                 has no shared-state client; set shared_state = \"local\" or install the \
                 build that has one",
                machine_toml.display()
            ),
            SharedStateError::Home(e) => write!(f, "{e}"),
            SharedStateError::Read { path, cause } => {
                write!(f, "cannot read {}: {cause}", path.display())
            }
            SharedStateError::Invalid { path, cause } => {
                write!(f, "{} is invalid: {cause}", path.display())
            }
            SharedStateError::SettingsWrite { cause } => write!(f, "{cause}"),
        }
    }
}

impl std::error::Error for SharedStateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SharedStateError::Home(e) => Some(e),
            SharedStateError::Read { cause, .. } => Some(cause),
            SharedStateError::Invalid { cause, .. } | SharedStateError::SettingsWrite { cause } => {
                Some(cause.as_ref())
            }
            SharedStateError::LeaseLost { .. }
            | SharedStateError::ClaimLost { .. }
            | SharedStateError::CasConflict { .. }
            | SharedStateError::Unreachable { .. }
            | SharedStateError::SliceExhausted { .. }
            | SharedStateError::Refused { .. }
            | SharedStateError::ExternalAbsent { .. } => None,
        }
    }
}
