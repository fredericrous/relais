//! `Ledger` as the run-owned ports: every method forwards to the inherent
//! method of the same name, written `Ledger::method(self, ..)` so a renamed
//! or privatised inherent method fails to compile instead of recursing into
//! the trait method.

use std::path::Path;
use std::sync::Arc;

use greenlift_core::contract::{ResolvedCandidate, TaskType};
use greenlift_core::ids::{DispatchId, Pid, RunId, TaskId};
use greenlift_core::lifecycle::{RunPurpose, State, UsagePhase};
use greenlift_core::money::{CostCompleteness, MicroUsd};
use greenlift_ports::{
    Booking, CandidatePublication, CheckTimingRow, ChildOf, ChildRun, Clock, EvidenceKind,
    EvidenceLog, EvidenceOrigin, LedgerClock, LiveDispatch, RoutedBy, RunRecords, Transition,
    TransitionLog, UsageBooks, UsageEvent, VerificationSnapshot,
};

use crate::{Ledger, Result};

impl RunRecords for Ledger {
    fn attempt_count(&self, run_id: &RunId) -> Result<usize> {
        Ledger::attempt_count(self, run_id)
    }
    fn candidate_input(&self, run: &RunId) -> Result<Option<ResolvedCandidate>> {
        Ledger::candidate_input(self, run)
    }
    fn child_runs(&self, parent_run: &RunId) -> Result<Vec<ChildRun>> {
        Ledger::child_runs(self, parent_run)
    }
    fn efforts_used(&self, run_id: &RunId) -> Result<Vec<String>> {
        Ledger::efforts_used(self, run_id)
    }
    fn finish_attempt(
        &self,
        attempt_id: i64,
        state: State,
        worktree: Option<&str>,
        candidate_sha: Option<&str>,
    ) -> Result<()> {
        Ledger::finish_attempt(self, attempt_id, state, worktree, candidate_sha)
    }
    fn insert_attempt(
        &self,
        run_id: &RunId,
        revision_id: i64,
        attempt_index: i64,
        tier: &str,
        phase: UsagePhase,
    ) -> Result<i64> {
        Ledger::insert_attempt(self, run_id, revision_id, attempt_index, tier, phase)
    }
    fn insert_child_run(
        &self,
        id: &RunId,
        repo_path: &str,
        root_session: Option<&str>,
        child: ChildOf<'_>,
        task: &TaskId,
        repo_key: &str,
    ) -> Result<()> {
        Ledger::insert_child_run(self, id, repo_path, root_session, child, task, repo_key)
    }
    fn insert_contract_revision(
        &self,
        run_id: &RunId,
        hash: &str,
        contract_json: &str,
        base_ref: &str,
        base_sha: Option<&str>,
    ) -> Result<i64> {
        Ledger::insert_contract_revision(self, run_id, hash, contract_json, base_ref, base_sha)
    }
    fn insert_typed_run(
        &self,
        id: &RunId,
        repo_path: &str,
        root_session: Option<&str>,
        task: &TaskId,
        repo_key: &str,
        declared: Option<TaskType>,
    ) -> Result<()> {
        Ledger::insert_typed_run(self, id, repo_path, root_session, task, repo_key, declared)
    }
    fn models_used(&self, run_id: &RunId) -> Result<Vec<String>> {
        Ledger::models_used(self, run_id)
    }
    fn publish_candidate(&self, published: &CandidatePublication<'_>) -> Result<()> {
        Ledger::publish_candidate(self, published)
    }
    fn record_candidate_input(&self, run: &RunId, candidate: &ResolvedCandidate) -> Result<()> {
        Ledger::record_candidate_input(self, run, candidate)
    }
    fn run_status(&self, id: &RunId) -> Result<Option<State>> {
        Ledger::run_status(self, id)
    }
    fn set_run_purpose(&self, id: &RunId, purpose: RunPurpose) -> Result<()> {
        Ledger::set_run_purpose(self, id, purpose)
    }
    fn task_of_run(&self, run_id: &RunId) -> Result<Option<TaskId>> {
        Ledger::task_of_run(self, run_id)
    }
}

impl UsageBooks for Ledger {
    fn attach_dispatch_process(
        &self,
        dispatch_id: &DispatchId,
        pid: Option<Pid>,
        session_id: Option<&str>,
    ) -> Result<()> {
        Ledger::attach_dispatch_process(self, dispatch_id, pid, session_id)
    }
    fn dispatch_count(&self, run_id: &RunId) -> Result<u32> {
        Ledger::dispatch_count(self, run_id)
    }
    fn finish_dispatch(&self, dispatch_id: &DispatchId, state: &str) -> Result<()> {
        Ledger::finish_dispatch(self, dispatch_id, state)
    }
    fn live_dispatches(&self) -> Result<Vec<LiveDispatch>> {
        Ledger::live_dispatches(self)
    }
    fn record_dispatch_intent(
        &self,
        dispatch_id: &DispatchId,
        run_id: &RunId,
        attempt_id: Option<i64>,
        intent: &serde_json::Value,
        reserved_micros: i64,
        routed_by: RoutedBy,
    ) -> Result<bool> {
        Ledger::record_dispatch_intent(
            self,
            dispatch_id,
            run_id,
            attempt_id,
            intent,
            reserved_micros,
            routed_by,
        )
    }
    fn record_native_dispatch(
        &self,
        dispatch_id: &DispatchId,
        agent_id: Option<&str>,
    ) -> Result<()> {
        Ledger::record_native_dispatch(self, dispatch_id, agent_id)
    }
    fn record_usage_delta(
        &self,
        event: &UsageEvent,
        message_ids: &[String],
        booking: Booking,
    ) -> Result<Option<UsageEvent>> {
        Ledger::record_usage_delta(self, event, message_ids, booking)
    }
    fn run_cost(&self, run_id: &RunId) -> Result<MicroUsd> {
        Ledger::run_cost(self, run_id)
    }
    fn run_cost_completeness(&self, run_id: &RunId) -> Result<CostCompleteness> {
        Ledger::run_cost_completeness(self, run_id)
    }
}

impl TransitionLog for Ledger {
    fn human_signoffs(&self, run_id: &RunId) -> Result<Vec<(String, String)>> {
        Ledger::human_signoffs(self, run_id)
    }
    fn transition_if(&self, expected_from: State, transition: &Transition) -> Result<bool> {
        Ledger::transition_if(self, expected_from, transition)
    }
}

impl EvidenceLog for Ledger {
    fn attach_evidence(
        &self,
        run_id: &RunId,
        path: &Path,
        sha256: Option<&str>,
        origin: EvidenceOrigin<'_>,
    ) -> Result<()> {
        Ledger::attach_evidence(self, run_id, path, sha256, origin)
    }
    fn record_evidence(
        &self,
        run_id: &RunId,
        attempt_id: Option<i64>,
        kind: EvidenceKind,
        path: &Path,
        sha256: Option<&str>,
    ) -> Result<()> {
        Ledger::record_evidence(self, run_id, attempt_id, kind, path, sha256)
    }
    fn store_receipt(
        &self,
        run_id: &RunId,
        receipt_json: &serde_json::Value,
        hash: &str,
    ) -> Result<()> {
        Ledger::store_receipt(self, run_id, receipt_json, hash)
    }
    fn save_verification_snapshot(
        &self,
        run_id: &RunId,
        snapshot: &VerificationSnapshot,
    ) -> Result<()> {
        Ledger::save_verification_snapshot(self, run_id, snapshot)
    }
    fn record_check_timing(&self, run_id: &RunId, row: &CheckTimingRow<'_>) -> Result<()> {
        Ledger::record_check_timing(self, run_id, row)
    }
}

impl LedgerClock for Ledger {
    fn now(&self) -> String {
        Ledger::now(self)
    }
    fn clock(&self) -> Arc<dyn Clock> {
        Ledger::clock(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{dispatch, event, package, run, task, temp_ledger};
    use greenlift_core::lifecycle::{RunPurpose, UsagePhase};
    use greenlift_ports::RunLedger;

    /// Every method of the run-owned ports, called through `&dyn RunLedger`,
    /// and read back where the ledger has a reader (the inherent method, or
    /// the port). A forwarding body that recursed into the trait method would
    /// overflow the stack here; the write-only methods (`set_run_purpose`,
    /// `finish_attempt`, `publish_candidate`, the evidence, receipt, snapshot
    /// and timing writers) are shown to forward and succeed, not to store each
    /// argument in its own column.
    #[test]
    fn the_ports_forward_to_the_ledger_through_a_trait_object() {
        let (ledger, _dir) = temp_ledger();
        let port: &dyn RunLedger = &ledger;

        // RunRecords
        let parent = run("run-parent");
        port.insert_typed_run(&parent, "/repo", None, &task("p"), "repo-key", None)
            .expect("run inserted through the port");
        assert_eq!(
            port.run_status(&parent).unwrap(),
            Ledger::run_status(&ledger, &parent).unwrap()
        );
        assert_eq!(port.task_of_run(&parent).unwrap(), Some(task("p")));

        let pkg = package("pkg-1");
        let child = run("run-child");
        port.insert_child_run(
            &child,
            "/repo",
            Some("session-1"),
            ChildOf {
                parent_run: &parent,
                package_id: &pkg,
            },
            &task("p"),
            "repo-key",
        )
        .unwrap();
        let children = port.child_runs(&parent).unwrap();
        assert_eq!(children, Ledger::child_runs(&ledger, &parent).unwrap());
        assert_eq!(children.len(), 1);
        assert_eq!(children[0].run, child);

        port.set_run_purpose(&parent, RunPurpose::Replay).unwrap();

        let revision = port
            .insert_contract_revision(&parent, "hash-1", "{\"c\":1}", "main", Some("base-sha"))
            .unwrap();
        let attempt = port
            .insert_attempt(&parent, revision, 0, "small", UsagePhase::Initial)
            .unwrap();
        assert_eq!(port.attempt_count(&parent).unwrap(), 1);
        port.finish_attempt(attempt, State::Failed, Some("/wt"), Some("sha-1"))
            .unwrap();

        let candidate = ResolvedCandidate {
            source_run: "run-src".into(),
            index: 2,
            candidate_commit: "commit-1".into(),
            patch_sha256: "patch-sha".into(),
            source_base_sha: "base-a".into(),
            target_base_sha: "base-b".into(),
        };
        port.record_candidate_input(&parent, &candidate).unwrap();
        assert_eq!(port.candidate_input(&parent).unwrap(), Some(candidate));
        assert_eq!(
            port.models_used(&parent).unwrap(),
            Ledger::models_used(&ledger, &parent).unwrap()
        );
        assert_eq!(
            port.efforts_used(&parent).unwrap(),
            Ledger::efforts_used(&ledger, &parent).unwrap()
        );

        let second = port
            .insert_attempt(&parent, revision, 1, "small", UsagePhase::Repair)
            .unwrap();
        let patch = std::path::Path::new("/tmp/patch.diff");
        port.publish_candidate(&CandidatePublication {
            run_id: &parent,
            attempt_id: second,
            state: State::Accepted,
            worktree: Some("/wt2"),
            candidate_sha: "sha-2",
            patch_path: patch,
            patch_sha256: "patch-2",
        })
        .unwrap();

        // UsageBooks
        let d = dispatch("dispatch-port");
        assert!(port
            .record_dispatch_intent(
                &d,
                &parent,
                Some(attempt),
                &serde_json::json!({}),
                5,
                RoutedBy::ConservativeBaseline,
            )
            .unwrap());
        assert_eq!(port.dispatch_count(&parent).unwrap(), 1);
        port.attach_dispatch_process(&d, None, Some("session-9"))
            .unwrap();
        port.record_native_dispatch(&d, Some("agent-7")).unwrap();
        let live = port.live_dispatches().unwrap();
        assert_eq!(live, Ledger::live_dispatches(&ledger).unwrap());
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].session_id.as_deref(), Some("session-9"));
        assert_eq!(live[0].agent_id.as_deref(), Some("agent-7"));
        assert_eq!(live[0].reserve_micros, 5);

        let turn = event("evt-1#1", "run-parent", 40);
        assert!(port
            .record_usage_delta(&turn, &[], Booking::Turn)
            .unwrap()
            .is_some());
        assert!(port
            .record_usage_delta(&event("evt-1", "run-parent", 70), &[], Booking::Final)
            .unwrap()
            .is_some());
        assert_eq!(
            port.run_cost(&parent).unwrap(),
            Ledger::run_cost(&ledger, &parent).unwrap()
        );
        assert_eq!(
            port.run_cost_completeness(&parent).unwrap(),
            Ledger::run_cost_completeness(&ledger, &parent).unwrap()
        );
        port.finish_dispatch(&d, "finished").unwrap();
        assert!(port.live_dispatches().unwrap().is_empty());

        // TransitionLog
        let before = port.run_status(&parent).unwrap().expect("run has a state");
        let moved = port
            .transition_if(
                before,
                &Transition {
                    run_id: parent.clone(),
                    attempt_id: None,
                    from_state: Some(before),
                    to_state: State::Failed,
                    reason: "port test".into(),
                    detail: None,
                    at: port.now(),
                },
            )
            .unwrap();
        assert!(moved, "the expected state held, so the transition applied");
        assert_eq!(port.run_status(&parent).unwrap(), Some(State::Failed));
        assert_eq!(
            port.human_signoffs(&parent).unwrap(),
            Ledger::human_signoffs(&ledger, &parent).unwrap()
        );

        // EvidenceLog
        port.record_evidence(
            &parent,
            Some(attempt),
            greenlift_ports::EvidenceKind::CandidatePatch,
            patch,
            Some("sha-e"),
        )
        .unwrap();
        port.attach_evidence(
            &parent,
            patch,
            None,
            EvidenceOrigin {
                tool: Some("tool"),
                external_id: Some("ext-1"),
                subject: Some("subject"),
                criterion_id: None,
            },
        )
        .unwrap();
        port.store_receipt(&parent, &serde_json::json!({"ok": true}), "receipt-hash")
            .unwrap();
        port.save_verification_snapshot(
            &parent,
            &VerificationSnapshot {
                candidate_sha: "cand".into(),
                base_sha: "base".into(),
                contract_hash: "chash".into(),
                policy_hash: "phash".into(),
                stop_reason: "review_unavailable".into(),
                receipt: serde_json::json!({"outcome": "needs_decision"}),
            },
        )
        .unwrap();
        port.record_check_timing(
            &parent,
            &CheckTimingRow {
                phase: "base",
                label: "fmt",
                attempt_index: 0,
                queued_at: "2026-01-01T00:00:00Z",
                admitted_at: None,
                started_at: None,
                ended_at: "2026-01-01T00:00:01Z",
                slot_wait_ms: 1,
                run_ms: 2,
                cached: false,
                carried_from: None,
            },
        )
        .unwrap();

        // LedgerClock: both stamps are RFC 3339 instants.
        assert!(chrono::DateTime::parse_from_rfc3339(&port.now()).is_ok());
        assert!(chrono::DateTime::parse_from_rfc3339(&port.clock().now_rfc3339()).is_ok());
    }
}
