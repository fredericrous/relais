//! `LocalGate`: the in-process `Gate` over one shared state, for tests and
//! single-process scheduling.

use std::time::{Duration, Instant};

use greenlift_policy::policy::ConcurrencyLimits;

use super::{
    released_orphans, AdmissionState, AgentSettleOutcome, BindNativeOutcome, BindOutcome,
    BoundOutcome, ClaimOutcome, Decision, DispatchRequest, Enforcement, Gate, GateError,
    HeartbeatStatus, LifecycleOutcome, NativeAsk, NativeProgress, OrphanFence, OrphanRegistration,
    OrphanReport, Provenance, RegisterOutcome, ReleaseWriteOutcome, ResumeOutcome, RunRegistration,
    StatusSnapshot, StopNativeOutcome, StoppedOutcome, StoppedReport, WaitOutcome, WithdrawOutcome,
    WorktreeOutcome, WriteLeaseOutcome,
};

/// In-process gate over a shared state: tests, and single-process
/// scheduling that does not need cross-tab coordination.
pub struct LocalGate {
    state: std::sync::Mutex<AdmissionState>,
    /// The clock, RFC 3339, that stamps stop confirmations.
    now_rfc3339: fn() -> String,
}

/// Lock the admission state after dropping the held orphans whose markers
/// no longer fence their trees. The markers are read with no lock held; the
/// returned guard is the one the caller goes on to use. Every holder of an
/// admission state releases orphans through this one sequence.
pub fn lock_releasing_orphans(
    state: &std::sync::Mutex<AdmissionState>,
) -> std::sync::MutexGuard<'_, AdmissionState> {
    let lock = || {
        state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    };
    let (held, fence) = lock().orphan_sweep_input();
    let released = released_orphans(&held, fence.as_ref());
    let mut guard = lock();
    guard.release_orphans(&released);
    guard
}

impl LocalGate {
    /// `now_rfc3339` stamps stop confirmations.
    pub fn new(limits: ConcurrencyLimits, now_rfc3339: fn() -> String) -> Self {
        Self {
            state: std::sync::Mutex::new(AdmissionState::new(limits)),
            now_rfc3339,
        }
    }

    /// Hold heavy leases that ask about the disk to `floor` bytes, measured
    /// with `probe` (SPEC §23).
    pub fn with_disk(
        self,
        floor: u64,
        probe: std::sync::Arc<dyn greenlift_core::disk::DiskProbe>,
    ) -> Self {
        self.admission().set_disk(floor, probe);
        self
    }

    /// Read and write in-place markers through `fence`.
    pub fn with_orphan_fence(self, fence: std::sync::Arc<dyn OrphanFence>) -> Self {
        self.admission().set_orphan_fence(fence);
        self
    }

    /// The admission state, recovering a lock a panicking caller
    /// poisoned instead of propagating it. One failed call must not
    /// wedge every later one: the state machine mutates one field at a
    /// time and every write path is total, so the worst a recovered lock
    /// carries is one half-applied lifecycle event — against a gate that
    /// answers nothing at all. The coordinator recovers the same way.
    fn admission(&self) -> std::sync::MutexGuard<'_, AdmissionState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The state's lock, for a sibling module's tests (`native`): production
    /// code goes through the gate, which sweeps orphans on the way.
    #[cfg(test)]
    pub(super) fn admission_for_test(&self) -> std::sync::MutexGuard<'_, AdmissionState> {
        self.admission()
    }

    pub fn status(&self) -> StatusSnapshot {
        self.admission().status(Instant::now())
    }

    pub fn cancel_run(&self, run_id: &str) {
        self.admission().cancel_run(run_id, Instant::now());
    }

    /// Write what the orphan table asked for, with the lock released.
    fn apply_orphan_effects(&self, at: &str) {
        let effects = self.admission().take_orphan_effects();
        effects.apply(at);
    }

    /// The same, after dropping the held orphans whose markers are
    /// confirmed and owing the confirmation again to those still fenced.
    fn sweep_and_apply_orphan_effects(&self, at: &str) {
        let effects = lock_releasing_orphans(&self.state).take_orphan_effects();
        effects.apply(at);
    }
}

impl Gate for LocalGate {
    fn register_run(&self, registration: &RunRegistration) -> Result<(), GateError> {
        self.admission().register_run(registration, Instant::now());
        Ok(())
    }

    fn admit(&self, request: &DispatchRequest) -> Result<Decision, GateError> {
        Ok(self.admission().request(request, Instant::now()))
    }

    fn bind(
        &self,
        dispatch_id: &str,
        agent_id: Option<&str>,
        pid: Option<u32>,
    ) -> Result<BindOutcome, GateError> {
        // Every outcome comes back as an outcome, exactly as it does
        // over the socket: what a refused bind means is the caller's to
        // decide, and the two gates must not disagree about it.
        Ok(self.admission().bind(
            dispatch_id,
            agent_id,
            pid,
            Instant::now(),
            &greenlift_core::procs::alive,
        ))
    }

    fn bind_group(
        &self,
        dispatch_id: &str,
        runner: u32,
        pgid: u32,
    ) -> Result<BindOutcome, GateError> {
        Ok(self.admission().bind_group(
            dispatch_id,
            runner,
            pgid,
            Instant::now(),
            &greenlift_core::procs::alive,
            &greenlift_core::procs::start_time,
        ))
    }

    fn heartbeat(&self, dispatch_id: &str) -> Result<HeartbeatStatus, GateError> {
        Ok(self.admission().heartbeat(dispatch_id, Instant::now()))
    }

    fn acknowledge_cancel(&self, dispatch_id: &str) -> Result<LifecycleOutcome, GateError> {
        Ok(self
            .admission()
            .acknowledge_cancel(dispatch_id, Instant::now()))
    }

    fn mark_waiting(&self, dispatch_id: &str) -> Result<WaitOutcome, GateError> {
        Ok(self.admission().mark_waiting(
            dispatch_id,
            Instant::now(),
            &greenlift_core::procs::alive,
        ))
    }

    fn resume(&self, dispatch_id: &str) -> Result<ResumeOutcome, GateError> {
        Ok(self.admission().resume(dispatch_id, Instant::now()))
    }

    fn release(&self, dispatch_id: &str) -> Result<LifecycleOutcome, GateError> {
        Ok(self.admission().release(dispatch_id, Instant::now()))
    }

    fn settle(
        &self,
        dispatch_id: &str,
        spent_micros: Option<i64>,
    ) -> Result<LifecycleOutcome, GateError> {
        Ok(self
            .admission()
            .settle(dispatch_id, spent_micros, Instant::now()))
    }

    fn withdraw(&self, dispatch_id: &str) -> Result<WithdrawOutcome, GateError> {
        Ok(self.admission().withdraw(dispatch_id, Instant::now()))
    }

    fn bind_agent_lease(
        &self,
        dispatch_id: &str,
        agent_id: &str,
        provenance: &Provenance,
    ) -> Result<BindOutcome, GateError> {
        Ok(self.admission().bind_agent_lease(
            dispatch_id,
            agent_id,
            provenance.clone(),
            Instant::now(),
        ))
    }

    fn settle_by_agent(
        &self,
        session_id: &str,
        agent_id: &str,
        spent_micros: Option<i64>,
    ) -> Result<AgentSettleOutcome, GateError> {
        let outcome =
            self.admission()
                .settle_by_agent(session_id, agent_id, spent_micros, Instant::now());
        self.sweep_and_apply_orphan_effects(&(self.now_rfc3339)());
        Ok(outcome)
    }

    fn report_orphan(&self, report: &OrphanReport) -> Result<OrphanRegistration, GateError> {
        let outcome = self.admission().report_orphan(report.clone());
        self.sweep_and_apply_orphan_effects(&(self.now_rfc3339)());
        Ok(outcome)
    }

    fn register_native(
        &self,
        session_id: &str,
        dispatch_id: &str,
        ask: &NativeAsk,
    ) -> Result<RegisterOutcome, GateError> {
        Ok(self
            .admission()
            .register_native(session_id, dispatch_id, ask))
    }

    fn claim_native(
        &self,
        session_id: &str,
        dispatch_id: &str,
        to: Option<&str>,
    ) -> Result<ClaimOutcome, GateError> {
        Ok(self
            .admission()
            .claim_native(session_id, dispatch_id, to, Instant::now()))
    }

    fn native_worktree(&self, session_id: &str, name: &str) -> Result<WorktreeOutcome, GateError> {
        Ok(self.admission().native_worktree(session_id, name))
    }

    fn bind_native(
        &self,
        session_id: &str,
        dispatch_id: &str,
        agent_id: &str,
    ) -> Result<BindNativeOutcome, GateError> {
        Ok(self
            .admission()
            .bind_native(session_id, dispatch_id, agent_id, Instant::now()))
    }

    fn stop_native(
        &self,
        session_id: &str,
        agent_id: &str,
        last_assistant_message: Option<&str>,
    ) -> Result<StopNativeOutcome, GateError> {
        let outcome = self.admission().stop_native(
            session_id,
            agent_id,
            last_assistant_message.map(str::to_string),
        );
        self.apply_orphan_effects(&(self.now_rfc3339)());
        Ok(outcome)
    }

    fn native_hello(&self, session_id: &str) -> Result<(), GateError> {
        self.admission().native_hello(session_id, Instant::now());
        Ok(())
    }

    fn native_hello_age(&self, session_id: &str) -> Result<Option<Duration>, GateError> {
        Ok(self
            .admission()
            .native_hello_age(session_id, Instant::now()))
    }

    fn native_bound(&self, dispatch_id: &str, agent_id: &str) -> Result<BoundOutcome, GateError> {
        Ok(self
            .admission()
            .bind_native_agent(dispatch_id, agent_id, Instant::now()))
    }

    fn native_stopped(
        &self,
        dispatch_id: &str,
        report: &StoppedReport,
    ) -> Result<StoppedOutcome, GateError> {
        Ok(self.admission().stopped_native(dispatch_id, report))
    }

    fn is_native_agent(&self, session_id: &str, agent_id: &str) -> Result<bool, GateError> {
        Ok(self.admission().is_native_agent(session_id, agent_id))
    }

    fn native_status(&self, dispatch_id: &str) -> Result<NativeProgress, GateError> {
        Ok(self.admission().native_status(dispatch_id))
    }

    fn finish_run(&self, run_id: &str) -> Result<LifecycleOutcome, GateError> {
        Ok(self.admission().finish_run(run_id))
    }

    fn acquire_write(
        &self,
        dispatch_id: &str,
        worktree: &str,
    ) -> Result<WriteLeaseOutcome, GateError> {
        Ok(self
            .admission()
            .acquire_write(worktree, dispatch_id, Instant::now()))
    }

    fn release_write(
        &self,
        dispatch_id: &str,
        worktree: &str,
    ) -> Result<ReleaseWriteOutcome, GateError> {
        Ok(self.admission().release_write(worktree, dispatch_id))
    }

    fn write_lease_holder(&self, worktree: &str) -> Result<Option<String>, GateError> {
        Ok(self
            .admission()
            .write_lease_holder(worktree)
            .map(|(holder, _)| holder.to_string()))
    }

    fn run_cancelled(&self, run_id: &str) -> Result<bool, GateError> {
        Ok(self
            .status()
            .runs
            .get(run_id)
            .is_some_and(|run| run.cancelled))
    }

    fn enforcement(&self) -> Enforcement {
        Enforcement::InProcess
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::admission::tests::*;
    use crate::admission::*;

    /// The wall clock in the format ledger's `SystemClock` stamps; `ledger`
    /// sits above this crate, so the tests carry their own.
    fn now_rfc3339() -> String {
        chrono::Utc::now().to_rfc3339()
    }

    #[test]
    fn local_gate_round_trips_through_the_trait() {
        let gate = LocalGate::new(limits(), now_rfc3339);
        gate.register_run(&RunRegistration {
            run_id: "run-a".into(),
            session_id: "tab-a".into(),
            budget_micros: None,
            max_agents: None,
            max_depth: None,
        })
        .expect("register");
        assert_eq!(
            gate.admit(&req("d1", "run-a", "tab-a")).expect("admit"),
            Decision::Granted
        );
        // A real, live PID: the gate binds through the real process
        // table, and waiting requires one (C6/C8).
        gate.bind("d1", Some("agent"), Some(std::process::id()))
            .expect("bind");
        assert_eq!(
            gate.bind("d1", None, Some(u32::MAX - 7)).expect("bind"),
            BindOutcome::PidNotAlive,
            "a PID nothing is running is refused at the gate too"
        );
        assert!(gate.heartbeat("d1").expect("heartbeat").known);
        gate.mark_waiting("d1").expect("waiting");
        gate.resume("d1").expect("resume");
        gate.release("d1").expect("release");
        gate.settle("d1", Some(5)).expect("settle");
        assert_eq!(gate.status().runs["run-a"].settled_micros, 5);
        // A worker that saw its cancellation and is stopping: the seat
        // and the reservation go now, with usage unknown (C5).
        assert_eq!(
            gate.admit(&req("d2", "run-a", "tab-a")).expect("admit"),
            Decision::Granted
        );
        gate.acknowledge_cancel("d2").expect("ack");
        assert_eq!(gate.status().runs["run-a"].uncertain_settlements, 1);
        assert_eq!(gate.status().runs["run-a"].active, 0);
        gate.cancel_run("run-a");
        assert_eq!(gate.enforcement(), Enforcement::InProcess);
    }
}
