//! The CLI-side client: connect, send one line, read one line, close.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use crate::ipc::Stream;
use greenlift_admission::admission::{
    DispatchRequest, DispatchSource, ResourceClass, RunRegistration, StatusSnapshot,
    TrainingDecision,
};

use super::wire::{CoordinatorError, Request, Response, PROTOCOL_VERSION};
use super::{REQUEST_TIMEOUT, WRITE_RESPONSE_TIMEOUT};

/// What [`Client::acquire_training`] came back with: the decision, and the
/// names the lease is released by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrainingLease {
    pub decision: TrainingDecision,
    pub dispatch_id: String,
    pub run_id: String,
}

/// The CLI-side client: connect, send one line, read one line, close.
pub struct Client {
    socket: PathBuf,
}

impl Client {
    pub fn new(socket_path: PathBuf) -> Self {
        Self {
            socket: socket_path,
        }
    }

    /// The endpoint this client connects to, for an error that names it.
    pub(super) fn socket(&self) -> &Path {
        &self.socket
    }

    pub fn request(&self, request: &Request) -> Result<Response, CoordinatorError> {
        let connect = |cause| CoordinatorError::Connect {
            socket: self.socket.clone(),
            cause,
        };
        let io = |operation: &'static str| {
            move |cause: std::io::Error| CoordinatorError::Io { operation, cause }
        };
        let mut stream = Stream::connect(&self.socket).map_err(connect)?;
        let response_timeout = match request {
            Request::BindGroup { .. }
            | Request::Release { .. }
            | Request::Settle { .. }
            | Request::AcknowledgeCancel { .. }
            | Request::EndTraining { .. } => WRITE_RESPONSE_TIMEOUT,
            _ => REQUEST_TIMEOUT,
        };
        stream
            .set_read_timeout(Some(response_timeout))
            .map_err(io("setting the read timeout"))?;
        stream
            .set_write_timeout(Some(REQUEST_TIMEOUT))
            .map_err(io("setting the write timeout"))?;
        let payload = serde_json::to_string(request).map_err(|e| CoordinatorError::Protocol {
            operation: "serializing the request",
            detail: e.to_string(),
        })?;
        writeln!(stream, "{payload}").map_err(io("writing the request"))?;
        stream.flush().map_err(io("flushing the request"))?;
        let mut line = String::new();
        BufReader::new(stream)
            .read_line(&mut line)
            .map_err(io("reading the response"))?;
        match serde_json::from_str::<Response>(line.trim()) {
            Ok(Response::Error { detail }) => Err(CoordinatorError::Rejected { detail }),
            Ok(Response::ShuttingDown) => Err(CoordinatorError::ShuttingDown {
                socket: self.socket.clone(),
            }),
            Ok(response) => Ok(response),
            // A daemon from another install answers in a shape this
            // build cannot read. That is the point of failing here
            // rather than guessing (A2).
            Err(e) => Err(CoordinatorError::Protocol {
                operation: "reading the response",
                detail: format!("unparseable coordinator response: {e}"),
            }),
        }
    }

    /// The daemon's PID, and proof that it speaks this wire protocol.
    /// A version skew is named here — at the first call of every CLI
    /// command — instead of turning into calls that are understood as
    /// something else (A2).
    pub fn ping(&self) -> Result<u32, CoordinatorError> {
        match self.request(&Request::Ping)? {
            Response::Pong {
                pid,
                version,
                protocol,
            } => {
                if protocol == PROTOCOL_VERSION {
                    Ok(pid)
                } else {
                    Err(CoordinatorError::VersionSkew {
                        socket: self.socket.clone(),
                        ours: PROTOCOL_VERSION,
                        theirs: protocol,
                        daemon_version: version,
                    })
                }
            }
            other => Err(CoordinatorError::Protocol {
                operation: "ping",
                detail: format!("unexpected reply: {other:?}"),
            }),
        }
    }

    /// Ask for the Training lease without queueing. The registration and
    /// the seat travel in one call; the lease is the caller's until
    /// [`Self::end_training`] or until its process is gone.
    pub fn acquire_training(
        &self,
        session_id: &str,
        pid: u32,
        started_at: &str,
    ) -> Result<TrainingLease, CoordinatorError> {
        let run_id = format!("learn-cycle-{pid}");
        let dispatch_id = format!("learn-cycle-{pid}-{started_at}");
        let request = Request::AcquireTraining {
            registration: RunRegistration {
                run_id: run_id.clone(),
                session_id: session_id.to_string(),
                budget_micros: None,
                max_agents: None,
                max_depth: None,
            },
            request: DispatchRequest {
                dispatch_id: dispatch_id.clone(),
                run_id: run_id.clone(),
                session_id: session_id.to_string(),
                parent_dispatch: None,
                depth: 0,
                resource: ResourceClass::Training,
                reserve_micros: 0,
                source: DispatchSource::ManagedRun,
                caller_agent_id: None,
                weight: 1,
                disk: None,
            },
            pid,
            started_at: started_at.to_string(),
        };
        match self.request(&request)? {
            Response::Training { decision } => Ok(TrainingLease {
                decision,
                dispatch_id,
                run_id,
            }),
            other => Err(CoordinatorError::Protocol {
                operation: "acquire_training",
                detail: format!("unexpected reply: {other:?}"),
            }),
        }
    }

    /// Give the Training lease back.
    pub fn end_training(&self, lease: &TrainingLease) -> Result<(), CoordinatorError> {
        match self.request(&Request::EndTraining {
            dispatch_id: lease.dispatch_id.clone(),
            run_id: lease.run_id.clone(),
        })? {
            Response::Ack => Ok(()),
            other => Err(CoordinatorError::Protocol {
                operation: "end_training",
                detail: format!("unexpected reply: {other:?}"),
            }),
        }
    }

    pub fn status(&self) -> Result<StatusSnapshot, CoordinatorError> {
        match self.request(&Request::Status)? {
            Response::Status { snapshot } => Ok(*snapshot),
            other => Err(CoordinatorError::Protocol {
                operation: "status",
                detail: format!("unexpected reply: {other:?}"),
            }),
        }
    }
}
