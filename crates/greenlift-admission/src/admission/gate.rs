//! The boundary the runner talks to admission through: the `Gate` trait
//! and the error every call can fail with.

use std::time::Duration;

use super::{
    AgentSettleOutcome, BindNativeOutcome, BindOutcome, BoundOutcome, ClaimOutcome, Decision,
    DispatchRequest, Enforcement, HeartbeatStatus, LifecycleOutcome, NativeAsk, NativeProgress,
    OrphanRegistration, OrphanReport, Provenance, RegisterOutcome, ReleaseWriteOutcome,
    ResumeOutcome, RunRegistration, StopNativeOutcome, StoppedOutcome, StoppedReport, WaitOutcome,
    WithdrawOutcome, WorktreeOutcome, WriteLeaseOutcome,
};

/// How the runner talks to admission: in-process for tests and observed
/// mode, over the coordinator socket for managed runs. Every call can
/// fail with the coordinator unreachable, which a strict run reports as
/// unavailable admission rather than proceeding unmanaged (SPEC §23).
pub trait Gate {
    fn register_run(&self, registration: &RunRegistration) -> Result<(), GateError>;
    fn admit(&self, request: &DispatchRequest) -> Result<Decision, GateError>;
    /// Bind the agent identity and the launched process to the
    /// reservation. The outcome is the caller's to act on: a bind the
    /// coordinator does not recognise means this worker holds no seat
    /// and no reservation — after a re-election, for instance — and
    /// running on is exactly the unmanaged launch SPEC §23 forbids.
    fn bind(
        &self,
        dispatch_id: &str,
        agent_id: Option<&str>,
        pid: Option<u32>,
    ) -> Result<BindOutcome, GateError>;
    fn heartbeat(&self, dispatch_id: &str) -> Result<HeartbeatStatus, GateError>;
    /// Tie a heavy lease to the process group its runner spawned (see
    /// `AdmissionState::bind_group`). The default has no such lease.
    fn bind_group(
        &self,
        _dispatch_id: &str,
        _runner: u32,
        _pgid: u32,
    ) -> Result<BindOutcome, GateError> {
        Ok(BindOutcome::UnknownDispatch)
    }
    /// The worker saw `cancelled` on a heartbeat and is stopping. The
    /// seat and the reservation go now, instead of waiting out the lease
    /// grace with a worker that is already leaving (C5). Idempotent, and
    /// a no-op by default so a gate that tracks no lifetime still
    /// compiles.
    fn acknowledge_cancel(&self, _dispatch_id: &str) -> Result<LifecycleOutcome, GateError> {
        Ok(LifecycleOutcome::Applied)
    }
    fn mark_waiting(&self, dispatch_id: &str) -> Result<WaitOutcome, GateError>;
    fn resume(&self, dispatch_id: &str) -> Result<ResumeOutcome, GateError>;
    fn release(&self, dispatch_id: &str) -> Result<LifecycleOutcome, GateError>;
    fn settle(
        &self,
        dispatch_id: &str,
        spent_micros: Option<i64>,
    ) -> Result<LifecycleOutcome, GateError>;
    /// Abandon a request that was never launched.
    fn withdraw(&self, dispatch_id: &str) -> Result<WithdrawOutcome, GateError>;
    /// Bind a hook-admitted agent to its dispatch on a lease, with no
    /// process id (see `AdmissionState::bind_agent_lease`). The default
    /// binds nothing and says so: a gate that tracks no hook-admitted
    /// agents holds no dispatch to bind one to.
    fn bind_agent_lease(
        &self,
        _dispatch_id: &str,
        _agent_id: &str,
        _provenance: &Provenance,
    ) -> Result<BindOutcome, GateError> {
        Ok(BindOutcome::UnknownDispatch)
    }
    /// An agent ended: settle and release whatever dispatch is bound to
    /// it (see `AdmissionState::settle_by_agent`). The default has
    /// nothing bound to any agent, for the same reason as above.
    fn settle_by_agent(
        &self,
        _session_id: &str,
        _agent_id: &str,
        _spent_micros: Option<i64>,
    ) -> Result<AgentSettleOutcome, GateError> {
        Ok(AgentSettleOutcome::NothingBound)
    }
    /// A run lost the worker of an in-place dispatch (see
    /// `AdmissionState::report_orphan`). The default holds nothing, so a gate
    /// that tracks no agents leaves the marker's fence to the person.
    fn report_orphan(&self, _report: &OrphanReport) -> Result<OrphanRegistration, GateError> {
        Ok(OrphanRegistration::Held)
    }
    /// Record what greenlift asked the parent session to run for an
    /// admitted dispatch (see `AdmissionState::register_native`). The
    /// native calls below default to a gate that holds no native
    /// dispatches: nothing is registered, claimed or bound.
    fn register_native(
        &self,
        _session_id: &str,
        _dispatch_id: &str,
        _ask: &NativeAsk,
    ) -> Result<RegisterOutcome, GateError> {
        Ok(RegisterOutcome::UnknownDispatch)
    }
    /// A marked call asks what to run (see `AdmissionState::claim_native`).
    fn claim_native(
        &self,
        _session_id: &str,
        _dispatch_id: &str,
        _to: Option<&str>,
    ) -> Result<ClaimOutcome, GateError> {
        Ok(ClaimOutcome::UnknownDispatch)
    }
    /// `WorktreeCreate`: the tree of the spawn just claimed, if any (see
    /// `AdmissionState::native_worktree`).
    fn native_worktree(
        &self,
        _session_id: &str,
        _name: &str,
    ) -> Result<WorktreeOutcome, GateError> {
        Ok(WorktreeOutcome::NotNative)
    }
    /// A marked spawn returned and named its agent (see
    /// `AdmissionState::bind_native`).
    fn bind_native(
        &self,
        _session_id: &str,
        _dispatch_id: &str,
        _agent_id: &str,
    ) -> Result<BindNativeOutcome, GateError> {
        Ok(BindNativeOutcome::NotNative)
    }
    /// A subagent ended (see `AdmissionState::stop_native`).
    fn stop_native(
        &self,
        _session_id: &str,
        _agent_id: &str,
        _last_assistant_message: Option<&str>,
    ) -> Result<StopNativeOutcome, GateError> {
        Ok(StopNativeOutcome::NotNative)
    }
    /// The session's greenlift plugin said hello (see
    /// `AdmissionState::native_hello`).
    fn native_hello(&self, _session_id: &str) -> Result<(), GateError> {
        Ok(())
    }
    /// How long ago the session's plugin last said hello; `None` if it
    /// never did (see `AdmissionState::native_hello_age`).
    fn native_hello_age(&self, _session_id: &str) -> Result<Option<Duration>, GateError> {
        Ok(None)
    }
    /// The plugin bound a dispatch to its agent (see
    /// `AdmissionState::bind_native_agent`).
    fn native_bound(&self, _dispatch_id: &str, _agent_id: &str) -> Result<BoundOutcome, GateError> {
        Ok(BoundOutcome::NotNative)
    }
    /// The plugin reports a dispatch's agent ended (see
    /// `AdmissionState::stopped_native`).
    fn native_stopped(
        &self,
        _dispatch_id: &str,
        _report: &StoppedReport,
    ) -> Result<StoppedOutcome, GateError> {
        Ok(StoppedOutcome::NotNative)
    }
    /// Is the agent bound, or was it, to a native dispatch on record?
    fn is_native_agent(&self, _session_id: &str, _agent_id: &str) -> Result<bool, GateError> {
        Ok(false)
    }
    /// Where a native dispatch is: what the backend polls.
    fn native_status(&self, _dispatch_id: &str) -> Result<NativeProgress, GateError> {
        Ok(NativeProgress::Unknown)
    }
    /// The run reached an end state and will dispatch nothing more. Until
    /// a root runner says so, a registered run keeps the coordinator from
    /// idling out (see `AdmissionState::is_idle`), so a runner that owns a
    /// run's lifecycle should call this on every terminal path. The
    /// default is a no-op for gates that do not track run lifetime.
    fn finish_run(&self, _run_id: &str) -> Result<LifecycleOutcome, GateError> {
        Ok(LifecycleOutcome::Applied)
    }
    /// Take the exclusive write lease on a worktree for a dispatch that
    /// is about to write it (SPEC §23). `HeldBy` names the other writer;
    /// the caller must not launch a second one into that tree. Gates that
    /// track no leases grant every request.
    fn acquire_write(
        &self,
        _dispatch_id: &str,
        _worktree: &str,
    ) -> Result<WriteLeaseOutcome, GateError> {
        Ok(WriteLeaseOutcome::Taken)
    }
    /// The dispatch has stopped writing the worktree. Only the holder can
    /// release; a mismatched release frees nothing and says so, rather
    /// than somebody else's lease being freed.
    fn release_write(
        &self,
        _dispatch_id: &str,
        _worktree: &str,
    ) -> Result<ReleaseWriteOutcome, GateError> {
        Ok(ReleaseWriteOutcome::Released)
    }
    /// Who holds a worktree's write lease, if anyone: what verification
    /// waits to become `None` before it snapshots (SPEC §23: "root
    /// verification waits for all relevant write leases to be released").
    fn write_lease_holder(&self, _worktree: &str) -> Result<Option<String>, GateError> {
        Ok(None)
    }
    /// Whether the run was cancelled at the coordinator: what a driver
    /// with no dispatch heartbeat running asks to learn of a run-level
    /// cancel. A run the gate does not know is not cancelled.
    fn run_cancelled(&self, _run_id: &str) -> Result<bool, GateError> {
        Ok(false)
    }
    /// What this gate can enforce, for reports (SPEC §23: observed-only
    /// paths are labelled, never claimed as guarantees).
    fn enforcement(&self) -> Enforcement;
}

/// Why an admission call produced no answer this caller can act on.
///
/// The distinction that matters to a run is whether the coordinator was
/// REACHABLE: an outage means the request is preserved and nothing was
/// launched, and a refusal is a decision the run can report as such.
/// Reporting a refusal as "admission unavailable" sends the operator
/// looking for a dead daemon that is answering perfectly well (A12).
#[derive(Debug)]
pub enum GateError {
    /// The coordinator could not be reached, or the call failed in
    /// transit: no daemon answering, a stale endpoint, a timeout.
    Unavailable {
        operation: &'static str,
        socket: String,
        cause: Box<dyn std::error::Error + Send + Sync>,
    },
    /// The coordinator answered and deliberately did not apply the call.
    Refused {
        operation: &'static str,
        entity: String,
        detail: String,
    },
    /// Resuming would hold more seats beyond a cap than the ceiling
    /// allows. A delay, not a failure: the parent stays waiting and
    /// polls again (C8).
    OverCeiling { entity: String, over: u32, max: u32 },
    /// The reply was not one this version of greenlift can act on — a
    /// daemon left running from another install, or a corrupted line.
    Protocol {
        operation: &'static str,
        detail: String,
    },
}

impl GateError {
    /// Was the coordinator out of reach? A caller that blocks a run on
    /// `admission_unavailable` should say so only when this is true.
    pub fn unavailable(&self) -> bool {
        matches!(self, Self::Unavailable { .. })
    }

    /// Which admission call this is about.
    pub fn operation(&self) -> &'static str {
        match self {
            Self::Unavailable { operation, .. }
            | Self::Refused { operation, .. }
            | Self::Protocol { operation, .. } => operation,
            Self::OverCeiling { .. } => "resume",
        }
    }
}

impl std::fmt::Display for GateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable {
                operation,
                socket,
                cause,
            } => write!(
                f,
                "admission unavailable: {operation} could not reach the coordinator at {socket}: {cause}"
            ),
            Self::Refused {
                operation,
                entity,
                detail,
            } => write!(f, "admission refused: {operation} on {entity}: {detail}"),
            Self::OverCeiling { entity, over, max } => write!(
                f,
                "admission refused: resuming {entity} would hold {over} seats beyond the class \
                 cap, past the configured maximum of {max}; it stays waiting and can poll again"
            ),
            Self::Protocol { operation, detail } => {
                write!(f, "admission protocol: {operation}: {detail}")
            }
        }
    }
}

impl std::error::Error for GateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Unavailable { cause, .. } => Some(cause.as_ref()),
            Self::Refused { .. } | Self::OverCeiling { .. } | Self::Protocol { .. } => None,
        }
    }
}
