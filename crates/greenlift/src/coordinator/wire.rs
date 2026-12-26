//! The wire protocol: one JSON request and one JSON response per
//! connection, the version both ends speak, and the errors a call returns.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use greenlift_admission::admission::{
    AgentSettleOutcome, Decision, DispatchRequest, HeartbeatStatus, NativeAnswer, NativeAsk,
    OrphanReport, Provenance, RunRegistration, StatusSnapshot, StoppedReport, TrainingDecision,
};

/// The wire protocol this build speaks, independent of the crate
/// version: bumped whenever a request or a response changes shape.
///
/// A daemon left running from an older install answers perfectly well
/// and means something different by the same words — v1 said
/// `{"kind":"ok","known":false}` for "I have never heard of that
/// dispatch", which a v1 client read as success. A `Pong` carries this
/// number so the skew is named at the first call instead of becoming a
/// worker with no seat (A2).
///
/// v3 added `bind_agent_lease` and `settle_by_agent`: a hook-admitted
/// agent's seat is bound on its `PostToolUse` and given back on its
/// `SubagentStop`, and a v2 daemon has neither call.
///
/// v4 added the native-dispatch calls (`register_native`, `claim_native`,
/// `native_worktree`, `bind_native`, `stop_native`, `is_native_agent`,
/// `native_status`) and their one `native` reply: a v3 daemon has none of
/// them, and a marked call it cannot answer must be refused, not guessed.
///
/// v5 added the greenlift plugin's calls (`native_hello`, `native_hello_age`,
/// `native_bound`, `native_stopped`) and dropped `transcript_path` from
/// `stop_native`: a v4 daemon would refuse them.
///
/// v6 added the Training lease (`acquire_training`, `end_training`) and
/// its `training` reply: a v5 daemon would refuse both, and a learning
/// cycle that cannot ask for the lease must not run without one.
///
/// v7 added `report_orphan`: a run reports the in-place worker it lost, and
/// a v6 daemon would refuse the call and leave the fence to the marker alone.
pub const PROTOCOL_VERSION: u32 = 7;

/// Why a coordinator call, election or startup failed. Every variant
/// names the operation and the entity it was about, so a caller can tell
/// an unreachable daemon from one that answered and refused.
#[derive(Debug)]
pub enum CoordinatorError {
    /// The endpoint could not be reached or bound: no daemon, a stale
    /// socket, a path that cannot be created.
    Connect {
        socket: PathBuf,
        cause: std::io::Error,
    },
    /// An I/O failure on an established connection, or while serving.
    Io {
        operation: &'static str,
        cause: std::io::Error,
    },
    /// The bytes on the wire were not something this version speaks.
    Protocol {
        operation: &'static str,
        detail: String,
    },
    /// The daemon on the other end speaks a different wire protocol.
    /// Stopping it (`greenlift coordinator stop`) is the whole fix.
    VersionSkew {
        socket: PathBuf,
        ours: u32,
        theirs: u32,
        daemon_version: String,
    },
    /// The coordinator answered, and refused.
    Rejected { detail: String },
    /// The coordinator is on its way out and applied nothing. The caller
    /// retries, which starts a fresh daemon (A11).
    ShuttingDown { socket: PathBuf },
    /// Another coordinator holds the election lock, or the lock could
    /// not be taken at all.
    Election { detail: String },
    /// The set of dispatches the ledger records as live could not be
    /// read. A coordinator that cannot see what is already running must
    /// not start granting seats: every seat would be handed out twice
    /// and every reservation lost (A1).
    LiveSetUnreadable {
        cause: greenlift_ledger::LedgerError,
    },
}

impl std::fmt::Display for CoordinatorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Connect { socket, cause } => {
                write!(f, "coordinator: endpoint {}: {cause}", socket.display())
            }
            Self::Io { operation, cause } => write!(f, "coordinator: {operation}: {cause}"),
            Self::Protocol { operation, detail } => {
                write!(f, "coordinator: {operation}: {detail}")
            }
            Self::VersionSkew {
                socket,
                ours,
                theirs,
                daemon_version,
            } => write!(
                f,
                "coordinator: the daemon on {} (greenlift {daemon_version}) speaks wire protocol \
                 {theirs} and this greenlift speaks {ours}; stop it with `greenlift coordinator stop` \
                 and the next command starts one that matches",
                socket.display()
            ),
            Self::Rejected { detail } => write!(f, "coordinator: {detail}"),
            Self::ShuttingDown { socket } => write!(
                f,
                "coordinator: the daemon on {} is shutting down and applied nothing; retry",
                socket.display()
            ),
            Self::Election { detail } => write!(f, "coordinator: election: {detail}"),
            Self::LiveSetUnreadable { cause } => write!(
                f,
                "coordinator: the ledger's live dispatches could not be read ({cause}); a \
                 coordinator that cannot see what is running will not start"
            ),
        }
    }
}

impl std::error::Error for CoordinatorError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Connect { cause, .. } | Self::Io { cause, .. } => Some(cause),
            Self::LiveSetUnreadable { cause } => Some(cause),
            Self::Protocol { .. }
            | Self::VersionSkew { .. }
            | Self::Rejected { .. }
            | Self::ShuttingDown { .. }
            | Self::Election { .. } => None,
        }
    }
}

/// Wire protocol: one JSON request per line, one JSON response per
/// line, one request per connection. Unknown methods are rejected so a
/// version skew between CLI and daemon is loud.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Ping,
    RegisterSession {
        session_id: String,
    },
    RegisterRun {
        registration: RunRegistration,
    },
    RequestAdmission {
        request: DispatchRequest,
    },
    Bind {
        dispatch_id: String,
        agent_id: Option<String>,
        pid: Option<u32>,
    },
    Heartbeat {
        dispatch_id: String,
    },
    /// A heavy lease's runner spawned its check in process group `pgid`:
    /// the lease now lasts as long as the runner lives, and after that as
    /// long as a member of the group runs (SPEC §23).
    BindGroup {
        dispatch_id: String,
        runner: u32,
        pgid: u32,
    },
    /// The worker saw its cancellation on a heartbeat and is stopping:
    /// the seat and the reservation go now rather than at lease grace
    /// (C5). Without this on the wire, `acknowledge_cancel` existed and
    /// nothing could ever call it.
    AcknowledgeCancel {
        dispatch_id: String,
    },
    MarkWaiting {
        dispatch_id: String,
    },
    Resume {
        dispatch_id: String,
    },
    Release {
        dispatch_id: String,
    },
    /// `spent_micros: None` = unknown usage, which stays uncertain
    /// rather than becoming zero (SPEC §23).
    Settle {
        dispatch_id: String,
        spent_micros: Option<i64>,
    },
    Withdraw {
        dispatch_id: String,
    },
    /// Bind a hook-admitted agent to its dispatch on a lease, with no
    /// process id: the hook path reports the agent a spawn launched
    /// (`PostToolUse`'s `tool_response.agentId`) and never a pid.
    BindAgentLease {
        dispatch_id: String,
        agent_id: String,
        provenance: Provenance,
    },
    /// An agent ended (`SubagentStop`): settle and release whatever
    /// dispatch is bound to it. Named by session and agent because that
    /// payload names no tool call to derive a dispatch id from.
    /// `spent_micros: None` = unknown usage, as for `Settle`.
    SettleByAgent {
        session_id: String,
        agent_id: String,
        spent_micros: Option<i64>,
    },
    /// Greenlift asked the parent session to run this admitted dispatch as a
    /// native subagent (`admission::AdmissionState::register_native`).
    RegisterNative {
        session_id: String,
        dispatch_id: String,
        ask: NativeAsk,
    },
    /// The hook's question on a marked `PreToolUse`; `to` is a
    /// `SendMessage`'s recipient and absent for a spawn.
    ClaimNative {
        session_id: String,
        dispatch_id: String,
        to: Option<String>,
    },
    /// `WorktreeCreate`: the tree of the spawn just claimed, if any.
    NativeWorktree {
        session_id: String,
        name: String,
    },
    /// A marked spawn returned and named its agent.
    BindNative {
        session_id: String,
        dispatch_id: String,
        agent_id: String,
    },
    /// A subagent ended: the native dispatch bound to it stops, unsettled.
    StopNative {
        session_id: String,
        agent_id: String,
        last_assistant_message: Option<String>,
    },
    /// The session's greenlift plugin is alive (`greenlift native hello`).
    NativeHello {
        session_id: String,
    },
    /// How long ago the session's plugin last said hello.
    NativeHelloAge {
        session_id: String,
    },
    /// The plugin bound a dispatch to its agent (`greenlift native bound`).
    NativeBound {
        dispatch_id: String,
        agent_id: String,
    },
    /// The plugin reports a dispatch's agent ended (`greenlift native stopped`).
    NativeStopped {
        dispatch_id: String,
        report: StoppedReport,
    },
    IsNativeAgent {
        session_id: String,
        agent_id: String,
    },
    /// A run lost the worker of an in-place dispatch: hold the fence until
    /// its agent's stop is seen.
    ReportOrphan {
        report: OrphanReport,
    },
    /// Where a native dispatch is.
    NativeStatus {
        dispatch_id: String,
    },
    /// The run reached an end state; nothing is cancelled or signalled.
    /// Until a run is finished (or cancelled) it keeps the daemon from
    /// idle-exiting under a run that is merely verifying.
    FinishRun {
        run_id: String,
    },
    /// Exclusive write access to a worktree for a dispatch about to write
    /// it (SPEC §23). Refused, with the holder named, when another
    /// dispatch holds it.
    AcquireWrite {
        dispatch_id: String,
        worktree: String,
    },
    /// The dispatch stopped writing; only the holder's release counts.
    ReleaseWrite {
        dispatch_id: String,
        worktree: String,
    },
    /// Who is writing a worktree, for verification to wait on.
    WriteLeaseHolder {
        worktree: String,
    },
    /// The learning cycle's Training lease (SPEC §17): the run is
    /// registered and the seat asked for in one call, WITHOUT queueing.
    /// `pid` is the caller's own, bound to the seat; `started_at` is what a
    /// refused second cycle will say about this holder.
    AcquireTraining {
        registration: RunRegistration,
        request: DispatchRequest,
        pid: u32,
        started_at: String,
    },
    /// The cycle is over: seat and run released.
    EndTraining {
        dispatch_id: String,
        run_id: String,
    },
    CancelDispatch {
        dispatch_id: String,
    },
    CancelRun {
        run_id: String,
    },
    CancelSession {
        session_id: String,
    },
    Status,
    Shutdown,
}

impl Request {
    /// The request's wire name, its `method` tag: what the slow-request
    /// log calls it. Exhaustive, so a new request kind is named here.
    pub fn method(&self) -> &'static str {
        match self {
            Request::Ping => "ping",
            Request::RegisterSession { .. } => "register_session",
            Request::RegisterRun { .. } => "register_run",
            Request::RequestAdmission { .. } => "request_admission",
            Request::Bind { .. } => "bind",
            Request::Heartbeat { .. } => "heartbeat",
            Request::BindGroup { .. } => "bind_group",
            Request::AcknowledgeCancel { .. } => "acknowledge_cancel",
            Request::MarkWaiting { .. } => "mark_waiting",
            Request::Resume { .. } => "resume",
            Request::Release { .. } => "release",
            Request::Settle { .. } => "settle",
            Request::Withdraw { .. } => "withdraw",
            Request::BindAgentLease { .. } => "bind_agent_lease",
            Request::SettleByAgent { .. } => "settle_by_agent",
            Request::RegisterNative { .. } => "register_native",
            Request::ClaimNative { .. } => "claim_native",
            Request::NativeWorktree { .. } => "native_worktree",
            Request::BindNative { .. } => "bind_native",
            Request::StopNative { .. } => "stop_native",
            Request::NativeHello { .. } => "native_hello",
            Request::NativeHelloAge { .. } => "native_hello_age",
            Request::NativeBound { .. } => "native_bound",
            Request::NativeStopped { .. } => "native_stopped",
            Request::IsNativeAgent { .. } => "is_native_agent",
            Request::ReportOrphan { .. } => "report_orphan",
            Request::NativeStatus { .. } => "native_status",
            Request::FinishRun { .. } => "finish_run",
            Request::AcquireWrite { .. } => "acquire_write",
            Request::ReleaseWrite { .. } => "release_write",
            Request::WriteLeaseHolder { .. } => "write_lease_holder",
            Request::AcquireTraining { .. } => "acquire_training",
            Request::EndTraining { .. } => "end_training",
            Request::CancelDispatch { .. } => "cancel_dispatch",
            Request::CancelRun { .. } => "cancel_run",
            Request::CancelSession { .. } => "cancel_session",
            Request::Status => "status",
            Request::Shutdown => "shutdown",
        }
    }
}

/// What a call names, when the coordinator has never heard of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Entity {
    Dispatch,
    Run,
}

/// A call the coordinator understood and deliberately did not apply.
/// Each variant carries what the caller needs to decide what to do next
/// — retry, stay waiting, or stop — instead of a sentence to match on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "refusal", rename_all = "snake_case")]
pub enum Refused {
    /// C6: the PID came off the wire and is not a live process, so
    /// nothing was bound to the lease.
    PidNotAlive { pid: Option<u32>, detail: String },
    /// C8: waiting is a self-report, and this one has no live bound
    /// process behind it. The seat is not given back.
    UnverifiableWait { detail: String },
    /// C8: resuming would hold more seats beyond the cap than the
    /// ceiling allows. The parent stays waiting and can poll again.
    OverAdmitted { over: u32, max: u32 },
    /// The dispatch has already ended; there is nothing to relinquish.
    DispatchEnded,
    /// SPEC §23: another dispatch is writing that worktree.
    WorktreeHeld { worktree: String, holder: String },
    /// Only a lease's holder can release it.
    NotTheLeaseHolder { worktree: String },
    /// The caller already received `Granted` for this dispatch: its
    /// launch may be in flight, so the request cannot be abandoned.
    AlreadyClaimed,
    /// A lease was offered for a dispatch already bound to a live
    /// process; a lease carries no pid to signal or check, so it is not
    /// applied over one.
    AlreadyBoundToProcess { detail: String },
}

impl Refused {
    pub(super) fn describe(&self) -> String {
        match self {
            Self::PidNotAlive { detail, .. }
            | Self::UnverifiableWait { detail }
            | Self::AlreadyBoundToProcess { detail } => detail.clone(),
            Self::OverAdmitted { over, max } => format!(
                "resuming would hold {over} seats beyond the class cap, past the configured \
                 maximum of {max}; it stays waiting and can poll again"
            ),
            Self::DispatchEnded => {
                "the dispatch has already ended; there is nothing to relinquish".to_string()
            }
            Self::WorktreeHeld { worktree, holder } => {
                format!("worktree {worktree} is being written by dispatch {holder}")
            }
            Self::NotTheLeaseHolder { worktree } => {
                format!("this dispatch does not hold the write lease on {worktree}")
            }
            Self::AlreadyClaimed => {
                "the dispatch was already granted to a caller; its launch may be in flight"
                    .to_string()
            }
        }
    }
}

/// One answer per request, and every outcome a handler can produce has
/// its own variant.
///
/// v1 had a single `Ok { known: bool, detail: Option<String> }`, and
/// every caller matched it with a `_ =>` that read "I have never heard
/// of that dispatch" as success. A worker could bind after a
/// re-election, get `known: false`, and run with no seat, no reservation
/// and no PID on record (A2). The union below has no such arm: a caller
/// that ignores an outcome fails to compile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Response {
    /// The call applied.
    Ack,
    /// The coordinator does not know the dispatch or run named. Never
    /// success: after a re-election this is what a live worker's own
    /// lease looks like.
    Unknown {
        entity: Entity,
        id: String,
    },
    /// Understood, and deliberately not applied.
    Refused {
        refusal: Refused,
    },
    /// The request itself could not be served — unparseable, too long,
    /// a method this daemon does not have.
    Error {
        detail: String,
    },
    /// The daemon is on its way out and applied nothing (A11). The
    /// caller retries and starts a fresh one.
    ShuttingDown,
    Pong {
        pid: u32,
        version: String,
        /// The wire protocol this daemon speaks (`PROTOCOL_VERSION`).
        /// Absent from a v1 daemon, which is exactly what makes it
        /// detectable.
        #[serde(default)]
        protocol: u32,
    },
    Decision {
        decision: Decision,
    },
    /// The answer to `acquire_training`.
    Training {
        decision: TrainingDecision,
    },
    /// What ending an agent did — including that nothing was bound to
    /// it, which is an ordinary answer and not `Unknown`.
    AgentSettled {
        outcome: AgentSettleOutcome,
    },
    Heartbeat {
        status: HeartbeatStatus,
    },
    /// The answer to any native-dispatch call.
    Native {
        answer: NativeAnswer,
    },
    WriteLease {
        holder: Option<String>,
    },
    Cancelled {
        dispatches: Vec<String>,
    },
    Status {
        snapshot: Box<StatusSnapshot>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coordinator::tests::{registration, request};

    /// `method()` names every request as its wire tag does.
    #[test]
    fn a_request_kind_is_its_method_tag() {
        let id = || String::from("d");
        let run = || String::from("r");
        let session = || String::from("s");
        let agent = || String::from("a");
        let requests = vec![
            Request::Ping,
            Request::RegisterSession {
                session_id: session(),
            },
            Request::RegisterRun {
                registration: registration("r", "s"),
            },
            Request::RequestAdmission {
                request: request("d", "r", "s"),
            },
            Request::Bind {
                dispatch_id: id(),
                agent_id: None,
                pid: None,
            },
            Request::Heartbeat { dispatch_id: id() },
            Request::BindGroup {
                dispatch_id: id(),
                runner: 1,
                pgid: 2,
            },
            Request::AcknowledgeCancel { dispatch_id: id() },
            Request::MarkWaiting { dispatch_id: id() },
            Request::Resume { dispatch_id: id() },
            Request::Release { dispatch_id: id() },
            Request::Settle {
                dispatch_id: id(),
                spent_micros: None,
            },
            Request::Withdraw { dispatch_id: id() },
            Request::BindAgentLease {
                dispatch_id: id(),
                agent_id: agent(),
                provenance: Provenance::Known,
            },
            Request::SettleByAgent {
                session_id: session(),
                agent_id: agent(),
                spent_micros: None,
            },
            Request::RegisterNative {
                session_id: session(),
                dispatch_id: id(),
                ask: NativeAsk::Continue {
                    agent_id: agent(),
                    message: "m".into(),
                },
            },
            Request::ClaimNative {
                session_id: session(),
                dispatch_id: id(),
                to: None,
            },
            Request::NativeWorktree {
                session_id: session(),
                name: "n".into(),
            },
            Request::BindNative {
                session_id: session(),
                dispatch_id: id(),
                agent_id: agent(),
            },
            Request::StopNative {
                session_id: session(),
                agent_id: agent(),
                last_assistant_message: None,
            },
            Request::NativeHello {
                session_id: session(),
            },
            Request::NativeHelloAge {
                session_id: session(),
            },
            Request::NativeBound {
                dispatch_id: id(),
                agent_id: agent(),
            },
            Request::NativeStopped {
                dispatch_id: id(),
                report: StoppedReport {
                    agent_id: agent(),
                    status: greenlift_admission::admission::AgentStatus::Completed,
                    usage: None,
                    answer: None,
                },
            },
            Request::IsNativeAgent {
                session_id: session(),
                agent_id: agent(),
            },
            Request::NativeStatus { dispatch_id: id() },
            Request::FinishRun { run_id: run() },
            Request::AcquireWrite {
                dispatch_id: id(),
                worktree: "w".into(),
            },
            Request::ReleaseWrite {
                dispatch_id: id(),
                worktree: "w".into(),
            },
            Request::WriteLeaseHolder {
                worktree: "w".into(),
            },
            Request::AcquireTraining {
                registration: registration("r", "s"),
                request: request("d", "r", "s"),
                pid: 1,
                started_at: "t".into(),
            },
            Request::EndTraining {
                dispatch_id: id(),
                run_id: run(),
            },
            Request::CancelDispatch { dispatch_id: id() },
            Request::CancelRun { run_id: run() },
            Request::CancelSession {
                session_id: session(),
            },
            Request::Status,
            Request::Shutdown,
        ];
        assert_eq!(requests.len(), 37, "one value per variant");
        for request in &requests {
            let wire = serde_json::to_value(request).expect("serializes");
            assert_eq!(wire["method"], request.method(), "{request:?}");
        }
    }

    // A2: the hole the union closes. v1 answered "I have never heard of
    // that dispatch" as `Ok { known: false }`, and every `_ =>` arm read
    // it as success — a worker that bound after a re-election ran with
    // no seat, no reservation and no PID on record.
    #[test]
    fn a_reply_that_means_unknown_cannot_be_read_as_success() {
        // The v1 wire shape does not parse at all now, so there is no
        // arm left that could mistake it.
        let legacy = r#"{"kind":"ok","known":false}"#;
        assert!(
            serde_json::from_str::<Response>(legacy).is_err(),
            "the old ambiguous shape is not a response this build accepts"
        );
        // And the shape that replaced it is an outcome the caller has to
        // handle, never `Ok(())`.
        let unknown = Response::Unknown {
            entity: Entity::Dispatch,
            id: "d1".into(),
        };
        let round_tripped: Response =
            serde_json::from_str(&serde_json::to_string(&unknown).expect("serialize"))
                .expect("parse");
        assert_eq!(round_tripped, unknown);
    }
}
