//! The run-owned half of the ledger as ports: what the runner records and
//! reads about a run, split by what it records, and the values those traits
//! name. `greenlift-ledger` implements them for `Ledger` and re-exports the
//! values, so a consumer's paths do not change.
//!
//! `RunLedger` is deliberately not `Sync` (a `Ledger` holds a rusqlite
//! `Connection`, which is `Send` but not `Sync`) and does not require
//! `Send`: it has the auto-trait profile of `&Ledger`. Adding either bound
//! is a decision of its own.

use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::{Clock, EvidenceKind, RoutedBy, Transition};
use greenlift_core::contract::{ResolvedCandidate, TaskType};
use greenlift_core::ids::{DispatchId, PackageId, Pid, RunId, TaskId};
use greenlift_core::lifecycle::{RunPurpose, State, UsagePhase};
use greenlift_core::money::{CostCompleteness, CostKind, MicroUsd};

type Result<T> = std::result::Result<T, crate::LedgerError>;

/// A work package's run as the ledger holds it (SPEC §19). Rows leave
/// the adapter typed: the status is a `State`, not a string a caller
/// re-parses or compares to a literal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildRun {
    pub run: RunId,
    pub package: PackageId,
    pub status: State,
}

/// A work package run's place in its parent's tree: the run it belongs
/// under and the package it is. Grouped so `insert_child_run` carries one
/// argument for both instead of two more positional ones.
pub struct ChildOf<'a> {
    pub parent_run: &'a RunId,
    pub package_id: &'a PackageId,
}

/// What `publish_candidate` makes selectable.
pub struct CandidatePublication<'a> {
    pub run_id: &'a RunId,
    pub attempt_id: i64,
    /// The attempt's end state.
    pub state: State,
    pub worktree: Option<&'a str>,
    pub candidate_sha: &'a str,
    pub patch_path: &'a std::path::Path,
    pub patch_sha256: &'a str,
}

/// A dispatch that claimed to launch and never recorded a terminal
/// state: what reconciliation looks at after a crash or restart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveDispatch {
    pub dispatch: DispatchId,
    pub run: RunId,
    /// The bound process, when one was recorded. `None` is "no pid on
    /// record" and nothing else — a value no process could have is a
    /// corrupt row and reported as one.
    pub pid: Option<Pid>,
    /// The session this dispatch was launched for, set the moment the
    /// process was bound (`attach_dispatch_process`) — the same fact a
    /// fresh admission already carries.
    pub session_id: Option<String>,
    /// What was reserved from the run's budget before launch (SPEC §12).
    pub reserve_micros: i64,
    /// `Some("managed_run")` on every row this crate ever wrote; `None`
    /// only for a row from before the migration that added this column —
    /// the signal `attribution` in `coordinator` reads to tell a fully
    /// recorded row from one it cannot.
    pub source: Option<String>,
    /// The agent bound to this dispatch, when the binding reached the
    /// ledger before this row stopped being live. Genuinely optional on
    /// every row, migration or not: nothing currently writes it while a
    /// dispatch is still `launched`.
    pub agent_id: Option<String>,
    /// The dispatch this one descends from. `None` on a post-migration
    /// row is a fact — this crate only ever writes root dispatches — not
    /// an unrecorded parent; a pre-migration row (`source` is `None`)
    /// carries no such fact either way.
    pub parent_dispatch: Option<String>,
    /// `Some(0)` on every post-migration row (this crate only ever
    /// writes root dispatches); `None` only on a pre-migration one.
    pub depth: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageEvent {
    pub event_id: String,
    pub run_id: RunId,
    pub attempt_id: Option<i64>,
    pub parent_event_id: Option<String>,
    pub model: Option<String>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub cache_read_tokens: Option<i64>,
    pub cache_write_tokens: Option<i64>,
    /// `None` = the harness reported no cost. Unknown, never zero (SPEC
    /// §11): it is stored as NULL, left out of every sum, and makes the
    /// run's completeness `unknown`.
    pub cost: Option<MicroUsd>,
    pub cost_kind: CostKind,
    pub completeness: CostCompleteness,
    /// True when this event's total already includes its descendants:
    /// an inclusive parent is never added to its children (SPEC §11).
    /// Set by the adapter when the harness reports subagents in the
    /// session; no producer records the descendants as rows of their
    /// own today (native subagents are observed, not dispatched), so
    /// `parent_event_id` stays `None` until managed nested dispatch
    /// exists. The dedup in `run_cost` walks the whole ancestor chain,
    /// so it is ready for one at any depth.
    pub inclusive: bool,
    pub at: String,
    /// Which phase of the run spent this money — a worker attempt at one
    /// of its three kinds, the reviewer, the planner, or a package's
    /// integration. `None` for a row written before this column existed,
    /// never a guess (SPEC §11: absent is absent).
    pub phase: Option<UsagePhase>,
    /// The dispatch's own elapsed wall time, measured with a monotonic
    /// clock around the launch that produced this event — not derived
    /// from any stored timestamp, and not the run's own elapsed time.
    pub duration_ms: Option<i64>,
    /// The model the route asked for, beside `model` (what the harness
    /// reported running): a substitution is visible in the row, not only
    /// at the moment it happened.
    pub requested_model: Option<String>,
    /// The effort the route asked for.
    pub requested_effort: Option<String>,
    /// The harness identity the run probed.
    pub harness: Option<String>,
}

/// Which booking of a dispatch's usage a row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Booking {
    /// A turn while the dispatch runs (`native usage`): keyed
    /// `<dispatch>#<n>`, never by the bare id.
    Turn,
    /// The booking at the dispatch's end (`native stopped`, the runner):
    /// the one row keyed by the bare dispatch id, written even at a zero
    /// delta. Its presence is what says the dispatch reported
    /// (`run_dispatch_report_counts`), so a dispatch killed mid-flight
    /// with per-turn rows still reads as not reported.
    Final,
}

/// Where a piece of evidence came from and what it is about — every
/// field optional, so a row `record_evidence` writes (nothing here) and
/// a row `attach_evidence` writes (whatever the caller names) share one
/// column set without one implying the other.
#[derive(Debug, Clone, Copy, Default)]
pub struct EvidenceOrigin<'a> {
    /// The tool that produced this evidence.
    pub tool: Option<&'a str>,
    /// That tool's own identifier for this evidence.
    pub external_id: Option<&'a str>,
    /// The subject this evidence attests to.
    pub subject: Option<&'a str>,
    /// The acceptance criterion this evidence answers, when it answers
    /// one.
    pub criterion_id: Option<&'a str>,
}

/// One saved snapshot, as the ledger stores it.
#[derive(Debug, Clone, PartialEq)]
pub struct VerificationSnapshot {
    pub candidate_sha: String,
    pub base_sha: String,
    pub contract_hash: String,
    pub policy_hash: String,
    /// The `Reason` the run stopped for (`review_over_budget`,
    /// `review_unavailable`).
    pub stop_reason: String,
    /// The receipt the run would have sealed, outcome `needs_decision`.
    pub receipt: serde_json::Value,
}

/// One run of one verification command, as the ledger keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckTimingRow<'a> {
    /// The log prefix the run was verified under: `base`, `attempt1`, ...
    pub phase: &'a str,
    pub label: &'a str,
    /// 0 for the first run, n for the n-th retry.
    pub attempt_index: u32,
    pub queued_at: &'a str,
    pub admitted_at: Option<&'a str>,
    pub started_at: Option<&'a str>,
    pub ended_at: &'a str,
    pub slot_wait_ms: u64,
    pub run_ms: u64,
    /// Reused, not run now: a report never counts it as work.
    pub cached: bool,
    /// Carried from the attempt that ran it (its log prefix), not run in
    /// this phase: a report counts it apart from a base reuse.
    pub carried_from: Option<&'a str>,
}

/// Runs, their attempts, contract revisions and published candidates.
pub trait RunRecords {
    fn attempt_count(&self, run_id: &RunId) -> Result<usize>;
    fn candidate_input(&self, run: &RunId) -> Result<Option<ResolvedCandidate>>;
    fn child_runs(&self, parent_run: &RunId) -> Result<Vec<ChildRun>>;
    fn efforts_used(&self, run_id: &RunId) -> Result<Vec<String>>;
    fn finish_attempt(
        &self,
        attempt_id: i64,
        state: State,
        worktree: Option<&str>,
        candidate_sha: Option<&str>,
    ) -> Result<()>;
    fn insert_attempt(
        &self,
        run_id: &RunId,
        revision_id: i64,
        attempt_index: i64,
        tier: &str,
        phase: UsagePhase,
    ) -> Result<i64>;
    fn insert_child_run(
        &self,
        id: &RunId,
        repo_path: &str,
        root_session: Option<&str>,
        child: ChildOf<'_>,
        task: &TaskId,
        repo_key: &str,
    ) -> Result<()>;
    fn insert_contract_revision(
        &self,
        run_id: &RunId,
        hash: &str,
        contract_json: &str,
        base_ref: &str,
        base_sha: Option<&str>,
    ) -> Result<i64>;
    fn insert_typed_run(
        &self,
        id: &RunId,
        repo_path: &str,
        root_session: Option<&str>,
        task: &TaskId,
        repo_key: &str,
        declared: Option<TaskType>,
    ) -> Result<()>;
    fn models_used(&self, run_id: &RunId) -> Result<Vec<String>>;
    fn publish_candidate(&self, published: &CandidatePublication<'_>) -> Result<()>;
    fn record_candidate_input(&self, run: &RunId, candidate: &ResolvedCandidate) -> Result<()>;
    fn run_status(&self, id: &RunId) -> Result<Option<State>>;
    fn set_run_purpose(&self, id: &RunId, purpose: RunPurpose) -> Result<()>;
    fn task_of_run(&self, run_id: &RunId) -> Result<Option<TaskId>>;
}

/// Dispatch intents, usage bookings and the cost queries over them.
pub trait UsageBooks {
    fn attach_dispatch_process(
        &self,
        dispatch_id: &DispatchId,
        pid: Option<Pid>,
        session_id: Option<&str>,
    ) -> Result<()>;
    fn dispatch_count(&self, run_id: &RunId) -> Result<u32>;
    fn finish_dispatch(&self, dispatch_id: &DispatchId, state: &str) -> Result<()>;
    fn live_dispatches(&self) -> Result<Vec<LiveDispatch>>;
    fn record_dispatch_intent(
        &self,
        dispatch_id: &DispatchId,
        run_id: &RunId,
        attempt_id: Option<i64>,
        intent: &serde_json::Value,
        reserved_micros: i64,
        routed_by: RoutedBy,
    ) -> Result<bool>;
    fn record_native_dispatch(
        &self,
        dispatch_id: &DispatchId,
        agent_id: Option<&str>,
    ) -> Result<()>;
    fn record_usage_delta(
        &self,
        event: &UsageEvent,
        message_ids: &[String],
        booking: Booking,
    ) -> Result<Option<UsageEvent>>;
    fn run_cost(&self, run_id: &RunId) -> Result<MicroUsd>;
    fn run_cost_completeness(&self, run_id: &RunId) -> Result<CostCompleteness>;
}

/// The state transitions of a run and the decisions recorded with them.
pub trait TransitionLog {
    fn human_signoffs(&self, run_id: &RunId) -> Result<Vec<(String, String)>>;
    fn transition_if(&self, expected_from: State, transition: &Transition) -> Result<bool>;
}

/// Evidence, receipts, verification snapshots and check timings.
pub trait EvidenceLog {
    fn attach_evidence(
        &self,
        run_id: &RunId,
        path: &Path,
        sha256: Option<&str>,
        origin: EvidenceOrigin<'_>,
    ) -> Result<()>;
    fn record_evidence(
        &self,
        run_id: &RunId,
        attempt_id: Option<i64>,
        kind: EvidenceKind,
        path: &Path,
        sha256: Option<&str>,
    ) -> Result<()>;
    fn store_receipt(
        &self,
        run_id: &RunId,
        receipt_json: &serde_json::Value,
        hash: &str,
    ) -> Result<()>;
    fn save_verification_snapshot(
        &self,
        run_id: &RunId,
        snapshot: &VerificationSnapshot,
    ) -> Result<()>;
    fn record_check_timing(&self, run_id: &RunId, row: &CheckTimingRow<'_>) -> Result<()>;
}

/// The ledger's own clock: the stamp it writes and the clock behind it. Not a
/// `Clock` supertrait, which is `Send + Sync` while a ledger is not.
pub trait LedgerClock {
    fn now(&self) -> String;
    fn clock(&self) -> Arc<dyn Clock>;
}

/// What the runner takes: everything the run-owned half records. A blanket
/// impl, so a type that has the five parts is one.
pub trait RunLedger: RunRecords + UsageBooks + TransitionLog + EvidenceLog + LedgerClock {}

impl<T: RunRecords + UsageBooks + TransitionLog + EvidenceLog + LedgerClock> RunLedger for T {}

#[cfg(test)]
mod tests {
    use super::*;

    /// `RunLedger` is object safe: a reference to the bundle coerces, and
    /// narrows to a part by trait upcasting.
    #[test]
    fn the_bundle_is_object_safe_and_narrows() {
        fn narrow(l: &dyn RunLedger) -> (&dyn RunRecords, &dyn LedgerClock) {
            (l, l)
        }
        let _ = narrow;
    }
}
