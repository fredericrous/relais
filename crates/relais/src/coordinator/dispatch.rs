//! One request against the admission state: `handle` turns a `Request`
//! into a `Response` and the signals to deliver once the guard is gone.

use std::time::Instant;

use greenlift_admission::admission::{
    AdmissionState, BindOutcome, LifecycleOutcome, NativeAnswer, PendingSignal,
    ReleaseWriteOutcome, ResumeOutcome, WaitOutcome, WithdrawOutcome, WriteLeaseOutcome,
};
use greenlift_core::procs::alive as process_alive;

use super::wire::{Entity, Refused, Request, Response, PROTOCOL_VERSION};

/// A lifecycle answer: applied, or the coordinator has no such subject.
fn lifecycle(outcome: LifecycleOutcome, entity: Entity, id: &str) -> Response {
    match outcome {
        LifecycleOutcome::Applied => Response::Ack,
        LifecycleOutcome::Unknown => Response::Unknown {
            entity,
            id: id.to_string(),
        },
    }
}

/// The cancellation answer: which dispatches were cancelled, and the
/// signals their caller must deliver.
fn cancelled(signals: Vec<PendingSignal>) -> (Response, Vec<PendingSignal>) {
    let dispatches = signals
        .iter()
        .map(|pending| pending.dispatch_id.clone())
        .collect();
    (Response::Cancelled { dispatches }, signals)
}

/// Dispatch one request against the state, and say what has to be
/// signalled afterwards.
///
/// It sends nothing itself. Signalling under the admission guard held
/// every other connection for the length of a syscall on a process that
/// may be stopped, and skipped the liveness check `reconcile` does (A6),
/// so the decision comes back as a list and the caller delivers it once
/// the guard is gone. The clock is a parameter; the only ambient fact
/// read here is this process's own PID, which a `Pong` is about.
pub fn handle(
    request: Request,
    state: &mut AdmissionState,
    now: Instant,
) -> (Response, Vec<PendingSignal>) {
    let response = match request {
        Request::Ping => Response::Pong {
            pid: std::process::id(),
            version: crate::version().to_string(),
            protocol: PROTOCOL_VERSION,
        },
        Request::RegisterSession { session_id } => {
            state.register_session(&session_id);
            Response::Ack
        }
        Request::RegisterRun { registration } => {
            state.register_run(&registration, now);
            Response::Ack
        }
        Request::RequestAdmission { request } => Response::Decision {
            decision: state.request(&request, now),
        },
        Request::AcquireTraining {
            registration,
            request,
            pid,
            started_at,
        } => {
            state.register_run(&registration, now);
            Response::Training {
                decision: state.request_training(&request, pid, &started_at, now, &process_alive),
            }
        }
        Request::EndTraining {
            dispatch_id,
            run_id,
        } => {
            state.end_training(&dispatch_id, &run_id, now);
            Response::Ack
        }
        Request::Bind {
            dispatch_id,
            agent_id,
            pid,
        } => match state.bind(&dispatch_id, agent_id.as_deref(), pid, now, &process_alive) {
            BindOutcome::Bound => Response::Ack,
            BindOutcome::UnknownDispatch => Response::Unknown {
                entity: Entity::Dispatch,
                id: dispatch_id,
            },
            // C6: the PID comes off the wire. One that is not running
            // cannot be this client's worker, and once the OS reuses the
            // number it would be somebody else's process — which
            // reconcile would later terminate as a cancelled worker.
            // Only a lease can hit this, and `bind` is the pid path, so
            // reaching it here would mean a dispatch was bound by pid
            // twice. Refused with the same shape rather than acked: a
            // bind that did not happen must not read as one that did.
            BindOutcome::AlreadyBoundToProcess => Response::Refused {
                refusal: Refused::PidNotAlive {
                    pid,
                    detail: format!(
                        "dispatch {dispatch_id} is already bound to a live process; a second \
                         binding would leave the first unsignalable"
                    ),
                },
            },
            BindOutcome::PidNotAlive => Response::Refused {
                refusal: Refused::PidNotAlive {
                    pid,
                    detail: format!(
                        "pid {} is not a live process; dispatch {dispatch_id} keeps no process \
                         binding",
                        pid.unwrap_or(0)
                    ),
                },
            },
        },
        Request::BindGroup {
            dispatch_id,
            runner,
            pgid,
        } => match state.bind_group(
            &dispatch_id,
            runner,
            pgid,
            now,
            &process_alive,
            &greenlift_core::procs::start_time,
        ) {
            BindOutcome::Bound => Response::Ack,
            BindOutcome::UnknownDispatch => Response::Unknown {
                entity: Entity::Dispatch,
                id: dispatch_id,
            },
            BindOutcome::PidNotAlive | BindOutcome::AlreadyBoundToProcess => Response::Refused {
                refusal: Refused::PidNotAlive {
                    pid: Some(runner),
                    detail: format!(
                        "runner {runner} is not live, or group {pgid} is not one a runner can own; \
                         dispatch {dispatch_id} keeps no group binding"
                    ),
                },
            },
        },
        Request::Heartbeat { dispatch_id } => Response::Heartbeat {
            status: state.heartbeat(&dispatch_id, now),
        },
        Request::AcknowledgeCancel { dispatch_id } => lifecycle(
            state.acknowledge_cancel(&dispatch_id, now),
            Entity::Dispatch,
            &dispatch_id,
        ),
        Request::MarkWaiting { dispatch_id } => {
            match state.mark_waiting(&dispatch_id, now, &process_alive) {
                WaitOutcome::Waiting => Response::Ack,
                WaitOutcome::UnknownDispatch => Response::Unknown {
                    entity: Entity::Dispatch,
                    id: dispatch_id,
                },
                // C8: waiting is a self-report. The least it has to be is
                // a live, bound process making it.
                WaitOutcome::NoLiveProcess => Response::Refused {
                    refusal: Refused::UnverifiableWait {
                        detail: format!(
                            "dispatch {dispatch_id} has no live bound process to be waiting; the \
                             seat is not given back on an unverifiable claim"
                        ),
                    },
                },
                WaitOutcome::Ended => Response::Refused {
                    refusal: Refused::DispatchEnded,
                },
            }
        }
        Request::Resume { dispatch_id } => match state.resume(&dispatch_id, now) {
            ResumeOutcome::Resumed => Response::Ack,
            ResumeOutcome::UnknownDispatch => Response::Unknown {
                entity: Entity::Dispatch,
                id: dispatch_id,
            },
            ResumeOutcome::OverAdmitted { over, max } => Response::Refused {
                refusal: Refused::OverAdmitted { over, max },
            },
        },
        Request::Release { dispatch_id } => lifecycle(
            state.release(&dispatch_id, now),
            Entity::Dispatch,
            &dispatch_id,
        ),
        Request::Settle {
            dispatch_id,
            spent_micros,
        } => lifecycle(
            state.settle(&dispatch_id, spent_micros, now),
            Entity::Dispatch,
            &dispatch_id,
        ),
        Request::Withdraw { dispatch_id } => match state.withdraw(&dispatch_id, now) {
            WithdrawOutcome::Withdrawn => Response::Ack,
            WithdrawOutcome::UnknownDispatch => Response::Unknown {
                entity: Entity::Dispatch,
                id: dispatch_id,
            },
            WithdrawOutcome::Claimed => Response::Refused {
                refusal: Refused::AlreadyClaimed,
            },
        },
        Request::BindAgentLease {
            dispatch_id,
            agent_id,
            provenance,
        } => match state.bind_agent_lease(&dispatch_id, &agent_id, provenance, now) {
            BindOutcome::Bound => Response::Ack,
            BindOutcome::UnknownDispatch => Response::Unknown {
                entity: Entity::Dispatch,
                id: dispatch_id,
            },
            BindOutcome::AlreadyBoundToProcess => Response::Refused {
                refusal: Refused::AlreadyBoundToProcess {
                    detail: format!(
                        "dispatch {dispatch_id} is already bound to a live process; a lease for \
                         agent {agent_id} would leave it unsignalable"
                    ),
                },
            },
            // A lease names no pid, so `bind_agent_lease` never checks
            // one; answered in the pid path's own shape all the same,
            // because a bind that did not happen must not read as one
            // that did.
            BindOutcome::PidNotAlive => Response::Refused {
                refusal: Refused::PidNotAlive {
                    pid: None,
                    detail: format!("dispatch {dispatch_id} keeps no binding"),
                },
            },
        },
        Request::SettleByAgent {
            session_id,
            agent_id,
            spent_micros,
        } => Response::AgentSettled {
            outcome: state.settle_by_agent(&session_id, &agent_id, spent_micros, now),
        },
        Request::RegisterNative {
            session_id,
            dispatch_id,
            ask,
        } => Response::Native {
            answer: NativeAnswer::Registered {
                outcome: state.register_native(&session_id, &dispatch_id, &ask),
            },
        },
        Request::ClaimNative {
            session_id,
            dispatch_id,
            to,
        } => Response::Native {
            answer: NativeAnswer::Claimed {
                outcome: state.claim_native(&session_id, &dispatch_id, to.as_deref(), now),
            },
        },
        Request::NativeWorktree { session_id, name } => Response::Native {
            answer: NativeAnswer::Worktree {
                outcome: state.native_worktree(&session_id, &name),
            },
        },
        Request::BindNative {
            session_id,
            dispatch_id,
            agent_id,
        } => Response::Native {
            answer: NativeAnswer::Bound {
                outcome: state.bind_native(&session_id, &dispatch_id, &agent_id, now),
            },
        },
        Request::StopNative {
            session_id,
            agent_id,
            last_assistant_message,
        } => Response::Native {
            answer: NativeAnswer::Stopped {
                outcome: state.stop_native(&session_id, &agent_id, last_assistant_message),
            },
        },
        Request::NativeHello { session_id } => {
            state.native_hello(&session_id, now);
            Response::Ack
        }
        Request::NativeHelloAge { session_id } => Response::Native {
            answer: NativeAnswer::HelloAge {
                age_ms: state
                    .native_hello_age(&session_id, now)
                    .map(|age| u64::try_from(age.as_millis()).unwrap_or(u64::MAX)),
            },
        },
        Request::NativeBound {
            dispatch_id,
            agent_id,
        } => Response::Native {
            answer: NativeAnswer::BoundAgent {
                outcome: state.bind_native_agent(&dispatch_id, &agent_id, now),
            },
        },
        Request::NativeStopped {
            dispatch_id,
            report,
        } => Response::Native {
            answer: NativeAnswer::StoppedAgent {
                outcome: state.stopped_native(&dispatch_id, &report),
            },
        },
        Request::IsNativeAgent {
            session_id,
            agent_id,
        } => Response::Native {
            answer: NativeAnswer::Agent {
                native: state.is_native_agent(&session_id, &agent_id),
            },
        },
        Request::ReportOrphan { report } => Response::Native {
            answer: NativeAnswer::Orphan {
                outcome: state.report_orphan(report),
            },
        },
        Request::NativeStatus { dispatch_id } => Response::Native {
            answer: NativeAnswer::Progress {
                progress: state.native_status(&dispatch_id),
            },
        },
        Request::FinishRun { run_id } => lifecycle(state.finish_run(&run_id), Entity::Run, &run_id),
        Request::AcquireWrite {
            dispatch_id,
            worktree,
        } => match state.acquire_write(&worktree, &dispatch_id, now) {
            WriteLeaseOutcome::Taken => Response::Ack,
            WriteLeaseOutcome::HeldBy { holder } => Response::Refused {
                refusal: Refused::WorktreeHeld { worktree, holder },
            },
        },
        Request::ReleaseWrite {
            dispatch_id,
            worktree,
        } => match state.release_write(&worktree, &dispatch_id) {
            ReleaseWriteOutcome::Released => Response::Ack,
            ReleaseWriteOutcome::NotTheHolder => Response::Refused {
                refusal: Refused::NotTheLeaseHolder { worktree },
            },
        },
        Request::WriteLeaseHolder { worktree } => Response::WriteLease {
            holder: state
                .write_lease_holder(&worktree)
                .map(|(holder, _)| holder.to_string()),
        },
        Request::CancelDispatch { dispatch_id } => {
            return cancelled(state.cancel_dispatch(&dispatch_id, now))
        }
        Request::CancelRun { run_id } => return cancelled(state.cancel_run(&run_id, now)),
        Request::CancelSession { session_id } => {
            return cancelled(state.cancel_session(&session_id, now))
        }
        Request::Status => Response::Status {
            snapshot: Box::new(state.status(now)),
        },
        Request::Shutdown => Response::Ack,
    };
    (response, Vec::new())
}
