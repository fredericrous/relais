//! The lifecycle vocabulary (SPEC §9): the states a run passes through
//! and the reasons it moves between them.
//!
//! A leaf module on purpose. `State` and `Reason` are the names the
//! ledger stores, the report prints and the learning dataset labels
//! with, so every one of those modules needs them — and none of them
//! has any business depending on the runner that drives the lifecycle.
//! They live here, depend on nothing, and `runner` re-exports them so
//! its own callers read as before.

use serde::{Deserialize, Serialize};

/// A stored name that is not one of this binary's variants: a value a
/// newer greenlift wrote, a truncated write, a hand edit. Parsing a stored
/// name is fallible, so callers say what they do about it — the ledger
/// turns it into `LedgerError::Corrupt` rather than reading it as "no
/// such run".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownVariant {
    /// What was being read: `run state`, `transition reason`.
    pub what: &'static str,
    /// The name as it was stored.
    pub found: String,
}

impl std::fmt::Display for UnknownVariant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "`{}` is not a {} this greenlift knows",
            self.found, self.what
        )
    }
}

impl std::error::Error for UnknownVariant {}

/// Why a transition happened. Stored by name in the ledger, so the
/// spelling is the wire format and `parse` is its inverse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    ChecksAndReviewPassed,
    BehavioralFailure,
    RepairExhausted,
    CriteriaUnmet,
    AmbiguousDiagnosis,
    SameFailureRecurrence,
    /// A native worker was stopped for repeating one failing command.
    WorkerLooped,
    EnvMissing,
    ArchitectureUnresolved,
    ScopeExceeded,
    ReviewUnavailable,
    LimitReached,
    ProcessCrash,
    CancelledByUser,
    ReconciledInterrupted,
    /// The driving `greenlift run` of a non-terminal run is gone: its
    /// `events.jsonl` stayed silent past the attempt wall time plus a
    /// margin, and no live driver would (SPEC §12).
    DriverGone,
    /// `greenlift coordinator cancel --run` found no bound worker process to
    /// signal, so nothing else would ever end the run.
    CancelledWithoutWorker,
    BlockedPreflight,
    EscalationNotAuthorized,
    ModelUnavailable,
    UnapprovedSubstitution,
    ArchitectureContradiction,
    VerificationGap,
    BaselineFailureNotWaived,
    ReviewFindings,
    /// A review's findings were all medium or low: the worker is sent back
    /// once to repair them.
    ReviewRepair,
    VerificationInputsChanged,
    /// A candidate wrote a resolved holdout's overlay path: the run ends
    /// failed, with no repair (ADR-0045).
    HoldoutOverlayCollision,
    /// The attempts ran out and every remaining failure is a holdout
    /// gap: a person decides (ADR-0045).
    HoldoutFailed,
    AdmissionUnavailable,
    PlanAccepted,
    PlanRejected,
    PackageStarted,
    PackageFinished,
    IntegrationConflict,
    IntegrationFailed,
    AdmissionRefused,
    DuplicateDispatch,
    /// The harness refused the worker a tool it needed (SPEC §8). Nothing
    /// produces it any more; a ledger written by a headless greenlift holds it.
    PermissionDenied,
    /// Nothing produces this any more (it came from the OS sandbox's denial
    /// classification); the ledger may still hold it.
    ShapeRefused,
    /// The candidate carries the base tree: verification is the
    /// baseline's, not re-run.
    CandidateIdenticalToBase,
    /// The model that reviewed is the model that wrote the candidate, so
    /// the review was not an independent opinion (SPEC §10). Ledgers
    /// written before the comparison was by model spell it
    /// `reviewer_same_tier`.
    #[serde(alias = "reviewer_same_tier")]
    ReviewerSameModel,
    /// A run's worktree could not be retired at its terminal state: the
    /// directory stays, and whatever it holds that no patch has is in it.
    WorktreeNotReleased,
    /// A run's worktree was retired at its terminal state (SPEC §8):
    /// anything tracked that no named candidate held was named
    /// `…/final` and exported, then the directory went, ignored build
    /// output included. The detail carries the ref, the patch and the
    /// bytes reclaimed.
    WorktreeRetired,
    /// Verification had to wait for a worktree's writer to relinquish
    /// its lease before snapshotting (SPEC §23).
    WriteLeaseWait,
    /// A dispatch of this run could not give back the write lease it
    /// took: the coordinator refused or was unreachable twice. The lease
    /// is this run's own, so verification does not wait on it.
    WriteLeaseNotReleased,
    /// Verification of a candidate started: the tree is snapshotted, in
    /// scope, and the profile's checks are about to run (SPEC §10).
    VerificationStarted,
    /// The coordinator stopped answering heartbeats while a worker ran.
    /// Cancellation travels on the heartbeat, so a run that cannot hear
    /// it is no longer supervised (SPEC §23).
    CoordinatorUnreachable,
    /// A writer still held the worktree when the run's clock ran out:
    /// nothing was snapshotted, the tree is preserved.
    WriteLeaseHeld,
    /// The run ended because the runner itself could not go on — a
    /// ledger or filesystem failure — not because of anything a worker
    /// did (SPEC §12: uncertain state is interrupted, never retried).
    RunnerFailure,
    /// A worker was launched: the run entered `running` because a
    /// dispatch — initial, repair, escalation or a decomposed package's
    /// own attempt — is about to execute, not because something else
    /// happened to it (SPEC §9).
    WorkerDispatched,
    /// A person approved the run's candidate: `needs_review`'s answer.
    DecisionApproved,
    /// A person rejected the run's candidate: `needs_review`'s answer.
    DecisionRejected,
    /// A person answered a decision by revising the task; `successor_run`
    /// on the decision row names the run that carries the revision, when
    /// one is given.
    DecisionRevised,
    /// A person recorded an answer that is neither an approval, a
    /// rejection nor a revision — the generic `decided`.
    DecisionRecorded,
    /// A person gave up on the run rather than answering it.
    DecisionAbandoned,
    /// A person finished and merged the candidate a terminal run left
    /// behind, for a reason unrelated to the work itself
    /// (`greenlift decide --answer salvaged --candidate <sha>`). The run's
    /// own terminal reason is untouched by this — it is recorded
    /// alongside, on the same decision row, not replaced.
    DecisionSalvaged,
    /// A substitution `machine.toml` authorised in advance was accepted:
    /// the run carried on, and this is the record that it did. Without
    /// it the fact lives only in two usage-event columns nobody reads
    /// side by side, and `greenlift explain` would show a run that quietly
    /// ran on a model nobody asked it for.
    ModelSubstitutionApproved,
    /// A `kind: verify` contract names a candidate whose run has not ended:
    /// what it will leave is not known yet (SPEC §8). Blocked in preflight.
    CandidateSourceRunning,
    /// The named run has no candidate, or the commit object the ledger
    /// recorded for it is gone.
    CandidateMissing,
    /// The named run belongs to another repository.
    CandidateForeignRepo,
    /// The candidate conflicts with the target base: detected in preflight,
    /// before the baseline, so nothing was run.
    CandidateDoesNotApply,
    /// The candidate's patch file no longer matches the digest recorded
    /// when the candidate was resolved.
    CandidateDigestMismatch,
    /// The run's cumulative time queued for a lease reached
    /// `admission_wait_seconds` (ADR-0010): the machine had no room for it
    /// in the time it was given. A block (exit 3), not a verdict on the work.
    AdmissionWaitExhausted,
    /// The run's cumulative time waiting for the disk floor reached
    /// `disk_wait_seconds` (ADR-0010). A block (exit 3), not a verdict on
    /// the work.
    DiskLow,
    /// A candidate's failed check showed exhaustion of the machine (a full
    /// disk, no memory): evidence for a person, never a repair and never a
    /// verdict that the code is innocent (SPEC §10).
    ResourceExhausted,
    /// The base's failed check showed exhaustion: the baseline gave no
    /// verdict, so the run is blocked and the base is never called red.
    BaselineResourceExhausted,
    /// greenlift's own write met a full disk: new launches stopped, running
    /// checks were killed and what could be persisted was (SPEC §10).
    GreenliftStorageFull,
    /// The candidate patch is larger than one reviewer is given to read
    /// (`REVIEW_PATCH_BUDGET_BYTES`): no reviewer was dispatched and the run
    /// waits on a person (SPEC §10).
    ReviewOverBudget,
}

impl Reason {
    /// Every variant, for a caller that has to enumerate them — the
    /// round-trip property test, and anything rendering a legend.
    ///
    /// The length is fixed, so a variant added to the enum without being
    /// added here does not compile the `match` that walks it.
    pub const ALL: [Self; 69] = [
        Self::ChecksAndReviewPassed,
        Self::BehavioralFailure,
        Self::RepairExhausted,
        Self::CriteriaUnmet,
        Self::AmbiguousDiagnosis,
        Self::SameFailureRecurrence,
        Self::WorkerLooped,
        Self::EnvMissing,
        Self::ArchitectureUnresolved,
        Self::ScopeExceeded,
        Self::ReviewUnavailable,
        Self::LimitReached,
        Self::ProcessCrash,
        Self::CancelledByUser,
        Self::ReconciledInterrupted,
        Self::DriverGone,
        Self::CancelledWithoutWorker,
        Self::BlockedPreflight,
        Self::EscalationNotAuthorized,
        Self::ModelUnavailable,
        Self::UnapprovedSubstitution,
        Self::ArchitectureContradiction,
        Self::VerificationGap,
        Self::BaselineFailureNotWaived,
        Self::ReviewFindings,
        Self::ReviewRepair,
        Self::VerificationInputsChanged,
        Self::HoldoutOverlayCollision,
        Self::HoldoutFailed,
        Self::AdmissionUnavailable,
        Self::PlanAccepted,
        Self::PlanRejected,
        Self::PackageStarted,
        Self::PackageFinished,
        Self::IntegrationConflict,
        Self::IntegrationFailed,
        Self::AdmissionRefused,
        Self::DuplicateDispatch,
        Self::PermissionDenied,
        Self::ShapeRefused,
        Self::CandidateIdenticalToBase,
        Self::ReviewerSameModel,
        Self::WorktreeNotReleased,
        Self::WorktreeRetired,
        Self::WriteLeaseWait,
        Self::WriteLeaseNotReleased,
        Self::VerificationStarted,
        Self::CoordinatorUnreachable,
        Self::WriteLeaseHeld,
        Self::RunnerFailure,
        Self::WorkerDispatched,
        Self::DecisionApproved,
        Self::DecisionRejected,
        Self::DecisionRevised,
        Self::DecisionRecorded,
        Self::DecisionAbandoned,
        Self::DecisionSalvaged,
        Self::ModelSubstitutionApproved,
        Self::CandidateSourceRunning,
        Self::CandidateMissing,
        Self::CandidateForeignRepo,
        Self::CandidateDoesNotApply,
        Self::CandidateDigestMismatch,
        Self::AdmissionWaitExhausted,
        Self::DiskLow,
        Self::ResourceExhausted,
        Self::BaselineResourceExhausted,
        Self::GreenliftStorageFull,
        Self::ReviewOverBudget,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ChecksAndReviewPassed => "checks_and_review_passed",
            Self::BehavioralFailure => "behavioral_failure",
            Self::RepairExhausted => "repair_exhausted",
            Self::CriteriaUnmet => "criteria_unmet",
            Self::AmbiguousDiagnosis => "ambiguous_diagnosis",
            Self::SameFailureRecurrence => "same_failure_recurrence",
            Self::WorkerLooped => "worker_looped",
            Self::EnvMissing => "env_missing",
            Self::ArchitectureUnresolved => "architecture_unresolved",
            Self::ScopeExceeded => "scope_exceeded",
            Self::ReviewUnavailable => "review_unavailable",
            Self::LimitReached => "limit_reached",
            Self::ProcessCrash => "process_crash",
            Self::CancelledByUser => "cancelled_by_user",
            Self::ReconciledInterrupted => "reconciled_interrupted",
            Self::DriverGone => "driver_gone",
            Self::CancelledWithoutWorker => "cancelled_without_worker",
            Self::BlockedPreflight => "blocked_preflight",
            Self::EscalationNotAuthorized => "escalation_not_authorized",
            Self::ModelUnavailable => "model_unavailable",
            Self::UnapprovedSubstitution => "unapproved_substitution",
            Self::ArchitectureContradiction => "architecture_contradiction",
            Self::VerificationGap => "verification_gap",
            Self::BaselineFailureNotWaived => "baseline_failure_not_waived",
            Self::ReviewFindings => "review_findings",
            Self::ReviewRepair => "review_repair",
            Self::VerificationInputsChanged => "verification_inputs_changed",
            Self::HoldoutOverlayCollision => "holdout_overlay_collision",
            Self::HoldoutFailed => "holdout_failed",
            Self::AdmissionUnavailable => "admission_unavailable",
            Self::PlanAccepted => "plan_accepted",
            Self::PlanRejected => "plan_rejected",
            Self::PackageStarted => "package_started",
            Self::PackageFinished => "package_finished",
            Self::IntegrationConflict => "integration_conflict",
            Self::IntegrationFailed => "integration_failed",
            Self::AdmissionRefused => "admission_refused",
            Self::DuplicateDispatch => "duplicate_dispatch",
            Self::PermissionDenied => "permission_denied",
            Self::ShapeRefused => "shape_refused",
            Self::CandidateIdenticalToBase => "candidate_identical_to_base",
            Self::ReviewerSameModel => "reviewer_same_model",
            Self::WorktreeNotReleased => "worktree_not_released",
            Self::WorktreeRetired => "worktree_retired",
            Self::WriteLeaseWait => "write_lease_wait",
            Self::WriteLeaseNotReleased => "write_lease_not_released",
            Self::VerificationStarted => "verification_started",
            Self::CoordinatorUnreachable => "coordinator_unreachable",
            Self::WriteLeaseHeld => "write_lease_held",
            Self::RunnerFailure => "runner_failure",
            Self::WorkerDispatched => "worker_dispatched",
            Self::DecisionApproved => "decision_approved",
            Self::DecisionRejected => "decision_rejected",
            Self::DecisionRevised => "decision_revised",
            Self::DecisionRecorded => "decision_recorded",
            Self::DecisionAbandoned => "decision_abandoned",
            Self::DecisionSalvaged => "decision_salvaged",
            Self::ModelSubstitutionApproved => "model_substitution_approved",
            Self::CandidateSourceRunning => "candidate_source_running",
            Self::CandidateMissing => "candidate_missing",
            Self::CandidateForeignRepo => "candidate_foreign_repo",
            Self::CandidateDoesNotApply => "candidate_does_not_apply",
            Self::CandidateDigestMismatch => "candidate_digest_mismatch",
            Self::AdmissionWaitExhausted => "admission_wait_exhausted",
            Self::DiskLow => "disk_low",
            Self::ResourceExhausted => "resource_exhausted",
            Self::BaselineResourceExhausted => "baseline_resource_exhausted",
            Self::GreenliftStorageFull => "greenlift_storage_full",
            Self::ReviewOverBudget => "review_over_budget",
        }
    }

    /// Spellings older ledgers wrote for a reason that has since been
    /// renamed, each with the reason it now parses as. The complete list:
    /// `parse` accepts exactly `ALL`'s own spellings and these.
    pub const LEGACY_SPELLINGS: [(&'static str, Reason); 1] =
        [("reviewer_same_tier", Reason::ReviewerSameModel)];

    /// The inverse of [`Reason::as_str`], plus [`Reason::LEGACY_SPELLINGS`].
    /// A name this binary does not know is an error the caller must decide
    /// about, never a silently dropped reason.
    pub fn parse(text: &str) -> Result<Self, UnknownVariant> {
        serde_json::from_value(serde_json::Value::String(text.to_string())).map_err(|_| {
            UnknownVariant {
                what: "transition reason",
                found: text.to_string(),
            }
        })
    }
}

impl std::fmt::Display for Reason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The lifecycle states (SPEC §9). Stored as their snake_case names in
/// the ledger. The runner assigns every terminal state on its own; a
/// person's answer to `greenlift decide` can also assign exactly two —
/// `Accepted` for `approve`, `Cancelled` for every other answer — and
/// what was answered lives on the decision row (SPEC's decision spine:
/// `ledger::DecisionRecord`), not on the transition detail a
/// runner-driven terminal state carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Prepared,
    Running,
    Verifying,
    Repairing,
    Escalating,
    Accepted,
    NeedsReview,
    NeedsDecision,
    Blocked,
    Failed,
    BudgetExhausted,
    Cancelled,
    Interrupted,
    /// A person finished and merged the candidate a terminal run left
    /// behind (`greenlift decide --answer salvaged`) — accepted, but never
    /// by the runner's own verification, so it is a distinct state from
    /// [`State::Accepted`] rather than the same one reached a second way.
    AcceptedByPerson,
}

impl State {
    /// Every variant, for a caller that has to enumerate them — the
    /// round-trip property test, and anything rendering a legend.
    ///
    /// The length is fixed, so a variant added to the enum without being
    /// added here does not compile the `match` that walks it.
    pub const ALL: [Self; 14] = [
        Self::Prepared,
        Self::Running,
        Self::Verifying,
        Self::Repairing,
        Self::Escalating,
        Self::Accepted,
        Self::NeedsReview,
        Self::NeedsDecision,
        Self::Blocked,
        Self::Failed,
        Self::BudgetExhausted,
        Self::Cancelled,
        Self::Interrupted,
        Self::AcceptedByPerson,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Prepared => "prepared",
            Self::Running => "running",
            Self::Verifying => "verifying",
            Self::Repairing => "repairing",
            Self::Escalating => "escalating",
            Self::Accepted => "accepted",
            Self::NeedsReview => "needs_review",
            Self::NeedsDecision => "needs_decision",
            Self::Blocked => "blocked",
            Self::Failed => "failed",
            Self::BudgetExhausted => "budget_exhausted",
            Self::Cancelled => "cancelled",
            Self::Interrupted => "interrupted",
            Self::AcceptedByPerson => "accepted_by_person",
        }
    }

    /// The inverse of [`State::as_str`]. A stored name this binary does
    /// not know is a corrupt row, and the ledger reports it as one.
    pub fn parse(text: &str) -> Result<Self, UnknownVariant> {
        serde_json::from_value(serde_json::Value::String(text.to_string())).map_err(|_| {
            UnknownVariant {
                what: "run state",
                found: text.to_string(),
            }
        })
    }

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Accepted
                | Self::NeedsReview
                | Self::NeedsDecision
                | Self::Blocked
                | Self::Failed
                | Self::BudgetExhausted
                | Self::Cancelled
                | Self::Interrupted
                | Self::AcceptedByPerson
        )
    }

    /// Whether a run's own state counts as an accepted candidate (SPEC
    /// §20): the runner's own verification (`Accepted`), or a person's
    /// salvage of a terminal run's work (`AcceptedByPerson`) — the
    /// candidate `greenlift decide --answer approve`/`salvaged` accepted
    /// either way, never a state still in flight or one that ended
    /// without one. The single definition both `greenlift feedback` (the
    /// per-run path and the `--task` lookup) and `greenlift report` read, so
    /// the two cannot drift apart (#118).
    ///
    /// Spelled out, not `matches!`: that macro expands to a wildcard arm,
    /// so a state added later would answer `false` here without the
    /// compiler ever mentioning it.
    pub fn is_accepted(self) -> bool {
        match self {
            Self::Accepted | Self::AcceptedByPerson => true,
            Self::Prepared
            | Self::Running
            | Self::Verifying
            | Self::Repairing
            | Self::Escalating
            | Self::NeedsReview
            | Self::NeedsDecision
            | Self::Blocked
            | Self::Failed
            | Self::BudgetExhausted
            | Self::Cancelled
            | Self::Interrupted => false,
        }
    }

    /// Whether a run's final state leaves a person something to do: the
    /// quality bar held and a human is owed a look (`needs_review`,
    /// `needs_decision`), or the run's own state is uncertain and is
    /// never retried on its own (`interrupted`, SPEC §12). Total over
    /// `State`, so a new state is a decision made here rather than a
    /// silent omission — the single definition `record_transition` opens
    /// a decision row for and `report`/`greenlift decide` read back.
    pub fn awaits_a_person(self) -> bool {
        // Spelled out, not `matches!`: that macro expands to a wildcard
        // arm, so a state added later would answer `false` here without
        // the compiler ever mentioning it — which is the opposite of
        // what this function's doc promises.
        match self {
            Self::NeedsReview | Self::NeedsDecision | Self::Interrupted => true,
            Self::Prepared
            | Self::Running
            | Self::Verifying
            | Self::Repairing
            | Self::Escalating
            | Self::Accepted
            | Self::Failed
            | Self::Blocked
            | Self::BudgetExhausted
            | Self::Cancelled
            | Self::AcceptedByPerson => false,
        }
    }
}

impl std::fmt::Display for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What phase of a run a usage event's cost belongs to: a worker attempt
/// at one of its three kinds, the reviewer, the planner, or a package's
/// integration. Stored on `usage_events` (and, for attempts, on
/// `attempts.phase` via `ledger::Ledger::insert_attempt`) so an
/// attempt's phase and a usage event's phase are the same typed value,
/// never two strings that can drift apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsagePhase {
    Initial,
    Repair,
    Escalation,
    Review,
    /// An inspection's report review: not the patch review, and the
    /// ledger does not count it as one.
    ReportReview,
    Planning,
    Integration,
}

impl UsagePhase {
    /// Every variant, for a caller that has to enumerate them — the
    /// round-trip property test, and anything rendering a legend.
    ///
    /// The length is fixed, so a variant added to the enum without being
    /// added here does not compile the `match` that walks it.
    pub const ALL: [Self; 7] = [
        Self::Initial,
        Self::Repair,
        Self::Escalation,
        Self::Review,
        Self::ReportReview,
        Self::Planning,
        Self::Integration,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Initial => "initial",
            Self::Repair => "repair",
            Self::Escalation => "escalation",
            Self::Review => "review",
            Self::ReportReview => "report_review",
            Self::Planning => "planning",
            Self::Integration => "integration",
        }
    }

    /// The inverse of [`UsagePhase::as_str`]. A stored name this binary
    /// does not know is a corrupt row, and the ledger reports it as one.
    pub fn parse(text: &str) -> Result<Self, UnknownVariant> {
        serde_json::from_value(serde_json::Value::String(text.to_string())).map_err(|_| {
            UnknownVariant {
                what: "usage phase",
                found: text.to_string(),
            }
        })
    }
}

impl std::fmt::Display for UsagePhase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why a run exists, when it is not ordinary work (SPEC §17: a
/// controlled comparison needs somewhere to record which arm a run is,
/// distinct from a task dispatched in the ordinary way).
///
/// `None` — no column value — means ordinary work: the overwhelming
/// majority of runs, and every run that already exists before this type
/// did. It is never confused with either variant here; a run either has
/// a recorded purpose or it does not, and "does not" is not a third
/// purpose to enumerate. Nothing in this package sets this on a run —
/// assignment is a later package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunPurpose {
    /// A completed task replayed on an alternative profile, from its
    /// original input snapshot, in an isolated workspace (SPEC §17).
    Replay,
    /// One arm of a live, randomly-assigned routing trial (SPEC §17).
    TrialArm,
}

impl RunPurpose {
    /// Every variant, for a caller that has to enumerate them. Same
    /// shape as [`UsagePhase::ALL`].
    pub const ALL: [Self; 2] = [Self::Replay, Self::TrialArm];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Replay => "replay",
            Self::TrialArm => "trial_arm",
        }
    }

    /// The inverse of [`RunPurpose::as_str`]. A stored name this binary
    /// does not know is a corrupt row, never silently read as ordinary
    /// work.
    pub fn parse(text: &str) -> Result<Self, UnknownVariant> {
        serde_json::from_value(serde_json::Value::String(text.to_string())).map_err(|_| {
            UnknownVariant {
                what: "run purpose",
                found: text.to_string(),
            }
        })
    }
}

impl std::fmt::Display for RunPurpose {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Codes a greenlift settle ends its run with.
pub const CODE_WIDENED_FOR_TESTS: &str = "scope_widened_for_tests";
pub const CODE_WIDENED_SMALL: &str = "scope_widened_small";
pub const CODE_TIMED_OUT_VERIFY_QUEUED: &str = "timed_out_verify_queued";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_and_states_round_trip_through_their_names() {
        for reason in [
            Reason::ChecksAndReviewPassed,
            Reason::SameFailureRecurrence,
            Reason::WorkerLooped,
            Reason::VerificationInputsChanged,
            Reason::RunnerFailure,
        ] {
            assert_eq!(Reason::parse(reason.as_str()), Ok(reason));
        }
        for state in [State::Prepared, State::NeedsDecision, State::Interrupted] {
            assert_eq!(State::parse(state.as_str()), Ok(state));
        }
        assert!(State::Accepted.is_terminal() && !State::Verifying.is_terminal());
        for phase in UsagePhase::ALL {
            assert_eq!(UsagePhase::parse(phase.as_str()), Ok(phase));
        }
        for purpose in [RunPurpose::Replay, RunPurpose::TrialArm] {
            assert_eq!(RunPurpose::parse(purpose.as_str()), Ok(purpose));
        }
        assert_ne!(RunPurpose::Replay, RunPurpose::TrialArm);
        assert!(RunPurpose::parse("ordinary").is_err());
    }

    /// The states `ledger`'s decision-backfill migration names by their
    /// stored spelling are exactly the states this answers true for —
    /// the ledger's test asserts the converse, that the migration names
    /// no other state.
    #[test]
    fn awaits_a_person_is_exactly_needs_review_needs_decision_and_interrupted() {
        for state in State::ALL {
            let expected = matches!(
                state,
                State::NeedsReview | State::NeedsDecision | State::Interrupted
            );
            assert_eq!(state.awaits_a_person(), expected, "{state}");
        }
    }

    /// X5: a name this binary does not know is an error that names what
    /// was read and what was found — not a `None` a caller can mistake
    /// for "nothing recorded".
    #[test]
    fn an_unknown_name_is_a_typed_error_naming_it() {
        let error = State::parse("hibernating").expect_err("not a known state");
        assert_eq!(error.what, "run state");
        assert_eq!(error.found, "hibernating");
        assert!(error.to_string().contains("hibernating"), "{error}");
        let error = Reason::parse("nope").expect_err("not a known reason");
        assert_eq!(error.what, "transition reason");
    }

    proptest::proptest! {
        /// Every state and every reason survives the round trip through
        /// the ledger: `as_str` writes the row, `parse` reads it back,
        /// and a variant that lost its spelling would come back as a
        /// corrupt row on a ledger this binary wrote itself.
        #[test]
        fn every_state_round_trips_through_its_stored_spelling(index in 0usize..State::ALL.len()) {
            use proptest::prelude::*;
            let state = State::ALL[index];
            prop_assert_eq!(State::parse(state.as_str()).expect("its own spelling"), state);
        }

        #[test]
        fn every_reason_round_trips_through_its_stored_spelling(index in 0usize..Reason::ALL.len()) {
            use proptest::prelude::*;
            let reason = Reason::ALL[index];
            prop_assert_eq!(Reason::parse(reason.as_str()).expect("its own spelling"), reason);
        }

        #[test]
        fn every_usage_phase_round_trips_through_its_stored_spelling(index in 0usize..UsagePhase::ALL.len()) {
            use proptest::prelude::*;
            let phase = UsagePhase::ALL[index];
            prop_assert_eq!(UsagePhase::parse(phase.as_str()).expect("its own spelling"), phase);
        }

        #[test]
        fn every_run_purpose_round_trips_through_its_stored_spelling(index in 0usize..RunPurpose::ALL.len()) {
            use proptest::prelude::*;
            let purpose = RunPurpose::ALL[index];
            prop_assert_eq!(RunPurpose::parse(purpose.as_str()).expect("its own spelling"), purpose);
        }

        /// …and a spelling no variant has, and no documented legacy
        /// spelling names, is refused, never guessed into the nearest one.
        #[test]
        fn an_unknown_spelling_is_refused(text in "[a-z_]{0,24}") {
            use proptest::prelude::*;
            let known_state = State::ALL.iter().any(|state| state.as_str() == text);
            prop_assert_eq!(State::parse(&text).is_ok(), known_state, "{}", text);
            let known_reason = Reason::ALL.iter().any(|reason| reason.as_str() == text)
                || Reason::LEGACY_SPELLINGS.iter().any(|(legacy, _)| *legacy == text);
            prop_assert_eq!(Reason::parse(&text).is_ok(), known_reason, "{}", text);
            let known_phase = UsagePhase::ALL.iter().any(|phase| phase.as_str() == text);
            prop_assert_eq!(UsagePhase::parse(&text).is_ok(), known_phase, "{}", text);
        }
    }

    /// Each documented legacy spelling parses to the reason it was renamed
    /// to, explicitly: the property test samples `[a-z_]{0,24}` at random
    /// and would almost never draw one. Falsified: without the serde alias
    /// `reviewer_same_tier` stopped parsing and this failed; restored.
    #[test]
    fn documented_legacy_spellings_parse_to_their_renamed_reason() {
        for (legacy, reason) in Reason::LEGACY_SPELLINGS {
            assert_eq!(Reason::parse(legacy), Ok(reason), "{legacy}");
        }
    }
}
