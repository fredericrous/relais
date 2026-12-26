//! Why a map's ready tickets were not started: shared by the walk that finds
//! the reason and the judgement of the bumps that reads it.

use greenlift_programme::programme::bumps::waits::Reason;

/// Why a ready ticket was not started when nothing more precise is known.
pub(super) const NOT_STARTED: &str = "not started; see the skipped lines above";

/// A reason with the words the pass's summary prints for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Cause {
    pub(super) reason: Reason,
    pub(super) said: String,
}

impl Cause {
    pub(super) fn new(reason: Reason, said: &str) -> Self {
        Self {
            reason,
            said: said.to_string(),
        }
    }
}

/// What ended the walk before its list did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Halt {
    Stopped,
    Interrupted,
}

impl Halt {
    pub(super) fn cause(self) -> Cause {
        let reason = match self {
            Self::Stopped => Reason::Stopped,
            Self::Interrupted => Reason::Interrupted,
        };
        Cause::new(reason, self.reason())
    }

    pub(super) fn reason(self) -> &'static str {
        match self {
            Self::Stopped => "stopped: run 'greenlift orchestrator start' to lift",
            Self::Interrupted => "interrupted",
        }
    }
}
