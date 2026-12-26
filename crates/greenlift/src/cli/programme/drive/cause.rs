//! Why a map's ready tickets were not started: shared by the walk that finds
//! the reason and the judgement of the bumps that reads it.

use greenlift_programme::programme::bumps::waits::Reason;
use greenlift_programme::programme::orchestrator::{Source, Stop};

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

/// Who a stop holds back, as far as the way to lift it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StoppedBy {
    /// This node's own stop.
    Node,
    /// A stop every node shares.
    Fleet,
    /// The shared switch did not answer.
    Unread,
}

impl StoppedBy {
    pub(super) fn of(stop: &Stop) -> Self {
        match stop.source {
            Source::Unread => Self::Unread,
            Source::Person | Source::Ceiling | Source::Unreadable if stop.shared => Self::Fleet,
            Source::Person | Source::Ceiling | Source::Unreadable => Self::Node,
        }
    }

    /// What the drive says after `stopped`: [`Stop::hint`], with this node's
    /// stop in the drive's own words.
    pub(super) fn words(self) -> &'static str {
        match self {
            Self::Node => "run 'greenlift orchestrator start' to lift",
            Self::Fleet => "lift on every node with: greenlift orchestrator start",
            Self::Unread => "starts again when the primary answers",
        }
    }
}

/// What ended the walk before its list did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Halt {
    Stopped(StoppedBy),
    Interrupted,
}

impl Halt {
    pub(super) fn cause(self) -> Cause {
        let reason = match self {
            Self::Stopped(_) => Reason::Stopped,
            Self::Interrupted => Reason::Interrupted,
        };
        Cause::new(reason, self.reason())
    }

    pub(super) fn reason(self) -> &'static str {
        match self {
            Self::Stopped(StoppedBy::Node) => "stopped: run 'greenlift orchestrator start' to lift",
            Self::Stopped(StoppedBy::Fleet) => {
                "stopped: lift on every node with: greenlift orchestrator start"
            }
            Self::Stopped(StoppedBy::Unread) => "stopped: starts again when the primary answers",
            Self::Interrupted => "interrupted",
        }
    }
}
