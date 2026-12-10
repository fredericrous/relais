//! `RemoteGate`, the managed `Gate`: every admission call crosses the
//! socket, and every reply is matched exhaustively.

use std::path::PathBuf;
use std::time::Duration;

use greenlift_admission::admission::{
    AgentSettleOutcome, BindNativeOutcome, BindOutcome, BoundOutcome, ClaimOutcome, Decision,
    DispatchRequest, Enforcement, Gate, GateError, HeartbeatStatus, LifecycleOutcome, NativeAnswer,
    NativeAsk, NativeProgress, OrphanRegistration, OrphanReport, Provenance, RegisterOutcome,
    ReleaseWriteOutcome, ResumeOutcome, RunRegistration, StopNativeOutcome, StoppedOutcome,
    StoppedReport, WaitOutcome, WithdrawOutcome, WorktreeOutcome, WriteLeaseOutcome,
};

use super::client::Client;
use super::wire::{CoordinatorError, Refused, Request, Response};

/// The managed gate: every admission call crosses the socket. Failure is
/// `GateError`, which the runner turns into `blocked:admission_unavailable`
/// — never into an unmanaged launch.
pub struct RemoteGate {
    client: Client,
}

impl RemoteGate {
    pub fn new(socket_path: PathBuf) -> Self {
        Self {
            client: Client::new(socket_path),
        }
    }

    fn call(&self, operation: &'static str, request: Request) -> Result<Response, GateError> {
        self.client.request(&request).map_err(|e| match e {
            // The coordinator answered and refused the request itself —
            // an unknown method, an over-long line. That is a protocol
            // disagreement, not an outage.
            CoordinatorError::Rejected { detail } | CoordinatorError::Protocol { detail, .. } => {
                GateError::Protocol { operation, detail }
            }
            other => GateError::Unavailable {
                operation,
                socket: self.client.socket().display().to_string(),
                cause: Box::new(other),
            },
        })
    }

    /// An answer this call cannot act on.
    fn unexpected(operation: &'static str, response: &Response) -> GateError {
        GateError::Protocol {
            operation,
            detail: format!("unexpected reply: {response:?}"),
        }
    }

    /// A native-dispatch call: every one answers with `Response::Native`,
    /// and `pick` reads the answer this call expects out of it. Anything
    /// else is a daemon this build does not understand.
    fn native_call<T>(
        &self,
        operation: &'static str,
        request: Request,
        pick: fn(NativeAnswer) -> Option<T>,
    ) -> Result<T, GateError> {
        match self.call(operation, request)? {
            Response::Native { answer } => {
                let kept = answer.clone();
                pick(answer).ok_or_else(|| GateError::Protocol {
                    operation,
                    detail: format!("unexpected native answer: {kept:?}"),
                })
            }
            Response::Refused { refusal } => {
                Err(Self::refused(operation, "native dispatch", &refusal))
            }
            unexpected @ (Response::Ack
            | Response::Unknown { .. }
            | Response::Error { .. }
            | Response::ShuttingDown
            | Response::Pong { .. }
            | Response::Decision { .. }
            | Response::Training { .. }
            | Response::AgentSettled { .. }
            | Response::Heartbeat { .. }
            | Response::WriteLease { .. }
            | Response::Cancelled { .. }
            | Response::Status { .. }) => Err(Self::unexpected(operation, &unexpected)),
        }
    }

    /// A refusal, as an error naming what was refused and why.
    fn refused(operation: &'static str, entity: &str, refusal: &Refused) -> GateError {
        GateError::Refused {
            operation,
            entity: entity.to_string(),
            detail: refusal.describe(),
        }
    }
}

/// Every reply is matched exhaustively, and `Unknown` is never one of
/// the arms that mean success: a worker that binds after a re-election
/// gets an outcome its caller has to handle, not a silent `Ok(())` (A2).
impl Gate for RemoteGate {
    fn register_run(&self, registration: &RunRegistration) -> Result<(), GateError> {
        let run_id = registration.run_id.clone();
        match self.call(
            "register_run",
            Request::RegisterRun {
                registration: registration.clone(),
            },
        )? {
            Response::Ack => Ok(()),
            Response::Refused { refusal } => Err(Self::refused(
                "register_run",
                &format!("run {run_id}"),
                &refusal,
            )),
            other => Err(Self::unexpected("register_run", &other)),
        }
    }

    fn admit(&self, request: &DispatchRequest) -> Result<Decision, GateError> {
        match self.call(
            "admit",
            Request::RequestAdmission {
                request: request.clone(),
            },
        )? {
            Response::Decision { decision } => Ok(decision),
            other => Err(Self::unexpected("admit", &other)),
        }
    }

    fn bind(
        &self,
        dispatch_id: &str,
        agent_id: Option<&str>,
        pid: Option<u32>,
    ) -> Result<BindOutcome, GateError> {
        match self.call(
            "bind",
            Request::Bind {
                dispatch_id: dispatch_id.into(),
                agent_id: agent_id.map(str::to_string),
                pid,
            },
        )? {
            Response::Ack => Ok(BindOutcome::Bound),
            // The coordinator has no such dispatch: this worker holds no
            // seat and no reservation. The caller decides what that
            // means; it is never success.
            Response::Unknown { .. } => Ok(BindOutcome::UnknownDispatch),
            Response::Refused {
                refusal: Refused::PidNotAlive { .. },
            } => Ok(BindOutcome::PidNotAlive),
            Response::Refused { refusal } => Err(Self::refused(
                "bind",
                &format!("dispatch {dispatch_id}"),
                &refusal,
            )),
            other => Err(Self::unexpected("bind", &other)),
        }
    }

    fn bind_group(
        &self,
        dispatch_id: &str,
        runner: u32,
        pgid: u32,
    ) -> Result<BindOutcome, GateError> {
        match self.call(
            "bind_group",
            Request::BindGroup {
                dispatch_id: dispatch_id.into(),
                runner,
                pgid,
            },
        )? {
            Response::Ack => Ok(BindOutcome::Bound),
            Response::Unknown { .. } => Ok(BindOutcome::UnknownDispatch),
            Response::Refused {
                refusal: Refused::PidNotAlive { .. },
            } => Ok(BindOutcome::PidNotAlive),
            Response::Refused { refusal } => Err(Self::refused(
                "bind_group",
                &format!("dispatch {dispatch_id}"),
                &refusal,
            )),
            other => Err(Self::unexpected("bind_group", &other)),
        }
    }

    fn heartbeat(&self, dispatch_id: &str) -> Result<HeartbeatStatus, GateError> {
        match self.call(
            "heartbeat",
            Request::Heartbeat {
                dispatch_id: dispatch_id.into(),
            },
        )? {
            Response::Heartbeat { status } => Ok(status),
            other => Err(Self::unexpected("heartbeat", &other)),
        }
    }

    fn acknowledge_cancel(&self, dispatch_id: &str) -> Result<LifecycleOutcome, GateError> {
        self.lifecycle_call(
            "acknowledge_cancel",
            dispatch_id,
            Request::AcknowledgeCancel {
                dispatch_id: dispatch_id.into(),
            },
        )
    }

    fn mark_waiting(&self, dispatch_id: &str) -> Result<WaitOutcome, GateError> {
        match self.call(
            "mark_waiting",
            Request::MarkWaiting {
                dispatch_id: dispatch_id.into(),
            },
        )? {
            Response::Ack => Ok(WaitOutcome::Waiting),
            Response::Unknown { .. } => Ok(WaitOutcome::UnknownDispatch),
            Response::Refused {
                refusal: Refused::UnverifiableWait { .. },
            } => Ok(WaitOutcome::NoLiveProcess),
            Response::Refused {
                refusal: Refused::DispatchEnded,
            } => Ok(WaitOutcome::Ended),
            Response::Refused { refusal } => Err(Self::refused(
                "mark_waiting",
                &format!("dispatch {dispatch_id}"),
                &refusal,
            )),
            other => Err(Self::unexpected("mark_waiting", &other)),
        }
    }

    fn resume(&self, dispatch_id: &str) -> Result<ResumeOutcome, GateError> {
        match self.call(
            "resume",
            Request::Resume {
                dispatch_id: dispatch_id.into(),
            },
        )? {
            Response::Ack => Ok(ResumeOutcome::Resumed),
            Response::Unknown { .. } => Ok(ResumeOutcome::UnknownDispatch),
            // Over the over-admission ceiling: the parent stays waiting
            // and the caller polls again (C8). A delay, and the caller
            // can tell it from an outage.
            Response::Refused {
                refusal: Refused::OverAdmitted { over, max },
            } => Ok(ResumeOutcome::OverAdmitted { over, max }),
            Response::Refused { refusal } => Err(Self::refused(
                "resume",
                &format!("dispatch {dispatch_id}"),
                &refusal,
            )),
            other => Err(Self::unexpected("resume", &other)),
        }
    }

    fn release(&self, dispatch_id: &str) -> Result<LifecycleOutcome, GateError> {
        self.lifecycle_call(
            "release",
            dispatch_id,
            Request::Release {
                dispatch_id: dispatch_id.into(),
            },
        )
    }

    fn settle(
        &self,
        dispatch_id: &str,
        spent_micros: Option<i64>,
    ) -> Result<LifecycleOutcome, GateError> {
        self.lifecycle_call(
            "settle",
            dispatch_id,
            Request::Settle {
                dispatch_id: dispatch_id.into(),
                spent_micros,
            },
        )
    }

    fn withdraw(&self, dispatch_id: &str) -> Result<WithdrawOutcome, GateError> {
        match self.call(
            "withdraw",
            Request::Withdraw {
                dispatch_id: dispatch_id.into(),
            },
        )? {
            Response::Ack => Ok(WithdrawOutcome::Withdrawn),
            Response::Unknown { .. } => Ok(WithdrawOutcome::UnknownDispatch),
            Response::Refused {
                refusal: Refused::AlreadyClaimed,
            } => Ok(WithdrawOutcome::Claimed),
            Response::Refused { refusal } => Err(Self::refused(
                "withdraw",
                &format!("dispatch {dispatch_id}"),
                &refusal,
            )),
            other => Err(Self::unexpected("withdraw", &other)),
        }
    }

    fn bind_agent_lease(
        &self,
        dispatch_id: &str,
        agent_id: &str,
        provenance: &Provenance,
    ) -> Result<BindOutcome, GateError> {
        match self.call(
            "bind_agent_lease",
            Request::BindAgentLease {
                dispatch_id: dispatch_id.into(),
                agent_id: agent_id.into(),
                provenance: provenance.clone(),
            },
        )? {
            Response::Ack => Ok(BindOutcome::Bound),
            // No such dispatch: nothing was bound, and never success.
            Response::Unknown { .. } => Ok(BindOutcome::UnknownDispatch),
            Response::Refused {
                refusal: Refused::AlreadyBoundToProcess { .. },
            } => Ok(BindOutcome::AlreadyBoundToProcess),
            Response::Refused {
                refusal: Refused::PidNotAlive { .. },
            } => Ok(BindOutcome::PidNotAlive),
            Response::Refused { refusal } => Err(Self::refused(
                "bind_agent_lease",
                &format!("dispatch {dispatch_id}"),
                &refusal,
            )),
            // Listed rather than caught by a wildcard, so a reply added
            // later has to be placed here on purpose.
            unexpected @ (Response::AgentSettled { .. }
            | Response::Error { .. }
            | Response::ShuttingDown
            | Response::Pong { .. }
            | Response::Decision { .. }
            | Response::Training { .. }
            | Response::Heartbeat { .. }
            | Response::Native { .. }
            | Response::WriteLease { .. }
            | Response::Cancelled { .. }
            | Response::Status { .. }) => Err(Self::unexpected("bind_agent_lease", &unexpected)),
        }
    }

    fn settle_by_agent(
        &self,
        session_id: &str,
        agent_id: &str,
        spent_micros: Option<i64>,
    ) -> Result<AgentSettleOutcome, GateError> {
        match self.call(
            "settle_by_agent",
            Request::SettleByAgent {
                session_id: session_id.into(),
                agent_id: agent_id.into(),
                spent_micros,
            },
        )? {
            Response::AgentSettled { outcome } => Ok(outcome),
            Response::Refused { refusal } => Err(Self::refused(
                "settle_by_agent",
                &format!("agent {agent_id} of session {session_id}"),
                &refusal,
            )),
            // `Unknown` included: nothing bound to an agent is
            // `AgentSettled { NothingBound }`, never `Unknown`, so a daemon
            // answering `Unknown` is not one this build understands.
            unexpected @ (Response::Ack
            | Response::Unknown { .. }
            | Response::Error { .. }
            | Response::ShuttingDown
            | Response::Pong { .. }
            | Response::Decision { .. }
            | Response::Training { .. }
            | Response::Heartbeat { .. }
            | Response::Native { .. }
            | Response::WriteLease { .. }
            | Response::Cancelled { .. }
            | Response::Status { .. }) => Err(Self::unexpected("settle_by_agent", &unexpected)),
        }
    }

    fn register_native(
        &self,
        session_id: &str,
        dispatch_id: &str,
        ask: &NativeAsk,
    ) -> Result<RegisterOutcome, GateError> {
        self.native_call(
            "register_native",
            Request::RegisterNative {
                session_id: session_id.into(),
                dispatch_id: dispatch_id.into(),
                ask: ask.clone(),
            },
            NativeAnswer::registered,
        )
    }

    fn claim_native(
        &self,
        session_id: &str,
        dispatch_id: &str,
        to: Option<&str>,
    ) -> Result<ClaimOutcome, GateError> {
        self.native_call(
            "claim_native",
            Request::ClaimNative {
                session_id: session_id.into(),
                dispatch_id: dispatch_id.into(),
                to: to.map(str::to_string),
            },
            NativeAnswer::claimed,
        )
    }

    fn native_worktree(&self, session_id: &str, name: &str) -> Result<WorktreeOutcome, GateError> {
        self.native_call(
            "native_worktree",
            Request::NativeWorktree {
                session_id: session_id.into(),
                name: name.into(),
            },
            NativeAnswer::worktree,
        )
    }

    fn bind_native(
        &self,
        session_id: &str,
        dispatch_id: &str,
        agent_id: &str,
    ) -> Result<BindNativeOutcome, GateError> {
        self.native_call(
            "bind_native",
            Request::BindNative {
                session_id: session_id.into(),
                dispatch_id: dispatch_id.into(),
                agent_id: agent_id.into(),
            },
            NativeAnswer::bound,
        )
    }

    fn stop_native(
        &self,
        session_id: &str,
        agent_id: &str,
        last_assistant_message: Option<&str>,
    ) -> Result<StopNativeOutcome, GateError> {
        self.native_call(
            "stop_native",
            Request::StopNative {
                session_id: session_id.into(),
                agent_id: agent_id.into(),
                last_assistant_message: last_assistant_message.map(str::to_string),
            },
            NativeAnswer::stopped,
        )
    }

    fn native_hello(&self, session_id: &str) -> Result<(), GateError> {
        match self.call(
            "native_hello",
            Request::NativeHello {
                session_id: session_id.into(),
            },
        )? {
            Response::Ack => Ok(()),
            Response::Refused { refusal } => {
                Err(Self::refused("native_hello", "native dispatch", &refusal))
            }
            unexpected @ (Response::Unknown { .. }
            | Response::Error { .. }
            | Response::ShuttingDown
            | Response::Pong { .. }
            | Response::Decision { .. }
            | Response::Training { .. }
            | Response::AgentSettled { .. }
            | Response::Heartbeat { .. }
            | Response::Native { .. }
            | Response::WriteLease { .. }
            | Response::Cancelled { .. }
            | Response::Status { .. }) => Err(Self::unexpected("native_hello", &unexpected)),
        }
    }

    fn native_hello_age(&self, session_id: &str) -> Result<Option<Duration>, GateError> {
        self.native_call(
            "native_hello_age",
            Request::NativeHelloAge {
                session_id: session_id.into(),
            },
            NativeAnswer::hello_age,
        )
    }

    fn native_bound(&self, dispatch_id: &str, agent_id: &str) -> Result<BoundOutcome, GateError> {
        self.native_call(
            "native_bound",
            Request::NativeBound {
                dispatch_id: dispatch_id.into(),
                agent_id: agent_id.into(),
            },
            NativeAnswer::bound_agent,
        )
    }

    fn native_stopped(
        &self,
        dispatch_id: &str,
        report: &StoppedReport,
    ) -> Result<StoppedOutcome, GateError> {
        self.native_call(
            "native_stopped",
            Request::NativeStopped {
                dispatch_id: dispatch_id.into(),
                report: report.clone(),
            },
            NativeAnswer::stopped_agent,
        )
    }

    fn is_native_agent(&self, session_id: &str, agent_id: &str) -> Result<bool, GateError> {
        self.native_call(
            "is_native_agent",
            Request::IsNativeAgent {
                session_id: session_id.into(),
                agent_id: agent_id.into(),
            },
            NativeAnswer::agent,
        )
    }

    fn report_orphan(&self, report: &OrphanReport) -> Result<OrphanRegistration, GateError> {
        self.native_call(
            "report_orphan",
            Request::ReportOrphan {
                report: report.clone(),
            },
            NativeAnswer::orphan,
        )
    }

    fn native_status(&self, dispatch_id: &str) -> Result<NativeProgress, GateError> {
        self.native_call(
            "native_status",
            Request::NativeStatus {
                dispatch_id: dispatch_id.into(),
            },
            NativeAnswer::progress,
        )
    }

    fn finish_run(&self, run_id: &str) -> Result<LifecycleOutcome, GateError> {
        match self.call(
            "finish_run",
            Request::FinishRun {
                run_id: run_id.into(),
            },
        )? {
            Response::Ack => Ok(LifecycleOutcome::Applied),
            Response::Unknown { .. } => Ok(LifecycleOutcome::Unknown),
            Response::Refused { refusal } => Err(Self::refused(
                "finish_run",
                &format!("run {run_id}"),
                &refusal,
            )),
            other => Err(Self::unexpected("finish_run", &other)),
        }
    }

    fn acquire_write(
        &self,
        dispatch_id: &str,
        worktree: &str,
    ) -> Result<WriteLeaseOutcome, GateError> {
        match self.call(
            "acquire_write",
            Request::AcquireWrite {
                dispatch_id: dispatch_id.into(),
                worktree: worktree.into(),
            },
        )? {
            Response::Ack => Ok(WriteLeaseOutcome::Taken),
            Response::Refused {
                refusal: Refused::WorktreeHeld { holder, .. },
            } => Ok(WriteLeaseOutcome::HeldBy { holder }),
            Response::Refused { refusal } => Err(Self::refused(
                "acquire_write",
                &format!("worktree {worktree}"),
                &refusal,
            )),
            other => Err(Self::unexpected("acquire_write", &other)),
        }
    }

    fn release_write(
        &self,
        dispatch_id: &str,
        worktree: &str,
    ) -> Result<ReleaseWriteOutcome, GateError> {
        match self.call(
            "release_write",
            Request::ReleaseWrite {
                dispatch_id: dispatch_id.into(),
                worktree: worktree.into(),
            },
        )? {
            Response::Ack => Ok(ReleaseWriteOutcome::Released),
            Response::Refused {
                refusal: Refused::NotTheLeaseHolder { .. },
            } => Ok(ReleaseWriteOutcome::NotTheHolder),
            Response::Refused { refusal } => Err(Self::refused(
                "release_write",
                &format!("worktree {worktree}"),
                &refusal,
            )),
            other => Err(Self::unexpected("release_write", &other)),
        }
    }

    fn write_lease_holder(&self, worktree: &str) -> Result<Option<String>, GateError> {
        match self.call(
            "write_lease_holder",
            Request::WriteLeaseHolder {
                worktree: worktree.into(),
            },
        )? {
            Response::WriteLease { holder } => Ok(holder),
            other => Err(Self::unexpected("write_lease_holder", &other)),
        }
    }

    fn run_cancelled(&self, run_id: &str) -> Result<bool, GateError> {
        match self.call("run_cancelled", Request::Status)? {
            Response::Status { snapshot } => {
                Ok(snapshot.runs.get(run_id).is_some_and(|run| run.cancelled))
            }
            other => Err(Self::unexpected("run_cancelled", &other)),
        }
    }

    fn enforcement(&self) -> Enforcement {
        Enforcement::Coordinator
    }
}

impl RemoteGate {
    /// The three lifecycle calls that answer `Ack` or `Unknown` and
    /// nothing else.
    fn lifecycle_call(
        &self,
        operation: &'static str,
        dispatch_id: &str,
        request: Request,
    ) -> Result<LifecycleOutcome, GateError> {
        match self.call(operation, request)? {
            Response::Ack => Ok(LifecycleOutcome::Applied),
            Response::Unknown { .. } => Ok(LifecycleOutcome::Unknown),
            Response::Refused { refusal } => Err(Self::refused(
                operation,
                &format!("dispatch {dispatch_id}"),
                &refusal,
            )),
            other => Err(Self::unexpected(operation, &other)),
        }
    }
}
