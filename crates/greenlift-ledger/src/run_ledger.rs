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
    use crate::test_support::{dispatch, run, task, temp_ledger};
    use greenlift_core::lifecycle::State;
    use greenlift_ports::RunLedger;

    /// A write and a read of the run-owned parts through `&dyn RunLedger`
    /// agree with the inherent calls: a forwarding body that recursed into
    /// the trait method would overflow the stack here.
    #[test]
    fn the_ports_forward_to_the_ledger_through_a_trait_object() {
        let (ledger, _dir) = temp_ledger();
        let port: &dyn RunLedger = &ledger;
        let id = run("run-port");

        port.insert_typed_run(&id, "/repo", None, &task("port"), "repo-key", None)
            .expect("run inserted through the port");
        assert_eq!(
            port.run_status(&id).unwrap(),
            Ledger::run_status(&ledger, &id).unwrap()
        );
        assert_eq!(port.task_of_run(&id).unwrap(), Some(task("port")));

        let revision = port
            .insert_contract_revision(&id, "hash", "{}", "main", Some("abc"))
            .unwrap();
        let attempt = port
            .insert_attempt(
                &id,
                revision,
                0,
                "small",
                greenlift_core::lifecycle::UsagePhase::Initial,
            )
            .unwrap();
        assert_eq!(port.attempt_count(&id).unwrap(), 1);
        port.finish_attempt(attempt, State::Failed, None, None)
            .unwrap();

        let d = dispatch("dispatch-port");
        assert!(port
            .record_dispatch_intent(
                &d,
                &id,
                Some(attempt),
                &serde_json::json!({}),
                5,
                RoutedBy::ConservativeBaseline,
            )
            .unwrap());
        assert_eq!(port.dispatch_count(&id).unwrap(), 1);
        assert_eq!(
            port.run_cost(&id).unwrap(),
            Ledger::run_cost(&ledger, &id).unwrap()
        );
        assert!(port.human_signoffs(&id).unwrap().is_empty());
        assert_eq!(port.now().len(), Ledger::now(&ledger).len());
    }
}
