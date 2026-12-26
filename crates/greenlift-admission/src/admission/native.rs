//! The coordinator's record of native dispatches (SPEC §23).
//!
//! A native dispatch is an ordinary dispatch the runner already admitted
//! under its run, plus one record here, keyed by dispatch id, that follows
//! the subagent the parent session spawns (or continues) on greenlift's
//! behalf: asked for, claimed by the hook, given its tree, bound to its
//! agent, stopped. The record decides nothing about money or seats: the
//! dispatch settles and releases as any other, when the runner says so,
//! and the record goes with it.
//!
//! Every operation answers with an outcome enum, one variant per way it
//! can end, so the hook (and N2's backend) cannot ignore a refusal.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{AdmissionState, BindOutcome, OrphanRegistration, Provenance};

/// What greenlift asked the parent session to run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "snake_case")]
pub enum NativeAsk {
    /// A fresh subagent, in the tree greenlift prepared at `worktree`.
    Spawn {
        subagent_type: String,
        model: String,
        prompt: String,
        worktree: PathBuf,
    },
    /// Another turn for a subagent that already ran.
    Continue { agent_id: String, message: String },
}

/// How an agent's run ended, as the plugin reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatus {
    Completed,
    Failed,
    Killed,
}

/// What an agent spent over one dispatch, summed by the plugin over the
/// dispatch's turns. A figure the plugin did not report is `None`, never
/// zero.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentUsage {
    #[serde(default)]
    pub input_tokens: Option<u64>,
    #[serde(default)]
    pub output_tokens: Option<u64>,
    #[serde(default)]
    pub cache_read_input_tokens: Option<u64>,
    #[serde(default)]
    pub cache_creation_input_tokens: Option<u64>,
    /// The model that ran, as the harness names it.
    #[serde(default)]
    pub model: Option<String>,
}

/// What `greenlift native stopped` carries: how an agent's run ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoppedReport {
    #[serde(rename = "agent")]
    pub agent_id: String,
    pub status: AgentStatus,
    #[serde(default)]
    pub usage: Option<AgentUsage>,
    #[serde(default)]
    pub answer: Option<String>,
}

/// Where a native dispatch is, from the request to the agent's end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum NativeState {
    /// Registered; no call has claimed it.
    Requested { ask: NativeAsk },
    /// A marked call was told to run it. A spawn waits for its tree.
    Claimed,
    /// A spawn's tree was handed out under this name.
    TreeGiven { name: String },
    /// The agent runs under this dispatch's lease.
    Bound { agent_id: String },
    /// The agent ended. The dispatch is NOT settled: the runner settles it
    /// with the real spend.
    Stopped {
        agent_id: String,
        status: AgentStatus,
        usage: Option<AgentUsage>,
        answer: Option<String>,
    },
    /// The dispatch cannot run as asked; `reason` is a stable label.
    Failed { reason: String },
}

/// Why a native dispatch failed, as `NativeState::Failed` records it.
const TREE_MISMATCH: &str = "native_tree_mismatch";
const BIND_REFUSED: &str = "native_bind_refused";

#[derive(Debug, Clone)]
struct NativeRecord {
    session_id: String,
    state: NativeState,
    /// A spawn's prepared tree, kept after the claim so a `WorktreeCreate`
    /// can be answered with it.
    worktree: Option<PathBuf>,
    /// Which claim this was, counted from 1 across the coordinator, so
    /// "the oldest claimed spawn" is a comparison and not a clock.
    claim_seq: u64,
}

/// Every native record the coordinator holds.
#[derive(Debug, Default)]
pub(super) struct NativeRegistry {
    records: BTreeMap<String, NativeRecord>,
    claims: u64,
    /// When each session's plugin last said hello.
    hellos: BTreeMap<String, Instant>,
}

impl NativeRegistry {
    /// The dispatch reached a terminal state: its record goes with it.
    pub(super) fn forget(&mut self, dispatch_id: &str) {
        self.records.remove(dispatch_id);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum RegisterOutcome {
    Registered,
    UnknownDispatch,
    WrongSession,
    Finished,
    /// The dispatch or its run was cancelled: greenlift no longer asks for it.
    Cancelled,
    AlreadyRegistered,
}

/// The hook's question on a marked call, answered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum ClaimOutcome {
    /// Run this spawn: these fields, whatever the call asked for.
    Spawn {
        subagent_type: String,
        model: String,
        prompt: String,
    },
    /// Send this message to this agent.
    Continue {
        agent_id: String,
        message: String,
    },
    UnknownDispatch,
    WrongSession,
    /// A second call for one request: only the first claims it.
    AlreadyClaimed,
    Finished,
    /// The dispatch or its run was cancelled, and the cancellation has not
    /// been acknowledged yet: the dispatch is still on record, but greenlift
    /// no longer stands behind it, so nothing may run under it.
    Cancelled,
    /// The dispatch's last heartbeat is older than the agent lease ttl:
    /// greenlift is no longer heartbeating, so nothing may run under it.
    LeaseLapsed,
    /// The call's recipient is not the one greenlift asked for (or a spawn
    /// was addressed to someone).
    WrongRecipient,
    /// The dispatch is bound to a process, which a lease cannot replace.
    NotLeasable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum WorktreeOutcome {
    /// The tree greenlift prepared for the spawn it just claimed.
    Path { path: PathBuf },
    /// No claimed spawn is waiting for a tree in that session.
    NotNative,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum BindNativeOutcome {
    Bound,
    /// The dispatch cannot run as asked; it is recorded `Failed`.
    Failed {
        reason: String,
    },
    /// No record in a state that expects this bind.
    NotNative,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum StopNativeOutcome {
    Stopped { dispatch_id: String },
    NotNative,
}

/// What `greenlift native bound` is answered. `Bound` acknowledges, whether
/// this call bound the agent or an earlier one did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum BoundOutcome {
    Bound,
    Refused { reason: String },
    NotNative,
}

/// What `greenlift native stopped` is answered. `Recorded` and
/// `AlreadyStopped` both acknowledge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum StoppedOutcome {
    Recorded,
    /// The dispatch already holds a stop: it is not changed.
    AlreadyStopped,
    /// The dispatch is bound to another agent.
    WrongAgent,
    NotNative,
}

/// What `native_status` knows about a dispatch: what N2 polls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "progress", rename_all = "snake_case")]
pub enum NativeProgress {
    Known {
        state: NativeState,
    },
    /// The dispatch reached a terminal state and its record went.
    Finished,
    Unknown,
}

/// One answer per native request, so the wire needs one `Response` variant
/// for all of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum NativeAnswer {
    Registered {
        outcome: RegisterOutcome,
    },
    Claimed {
        outcome: ClaimOutcome,
    },
    Worktree {
        outcome: WorktreeOutcome,
    },
    Bound {
        outcome: BindNativeOutcome,
    },
    Stopped {
        outcome: StopNativeOutcome,
    },
    Agent {
        native: bool,
    },
    Progress {
        progress: NativeProgress,
    },
    BoundAgent {
        outcome: BoundOutcome,
    },
    StoppedAgent {
        outcome: StoppedOutcome,
    },
    /// Milliseconds since the session's last hello; `None`: never.
    HelloAge {
        age_ms: Option<u64>,
    },
    /// What the coordinator did with a lost in-place worker.
    Orphan {
        outcome: OrphanRegistration,
    },
}

/// One reader per answer, so a caller names the answer it expects and
/// gets `None` for any other, without a catch-all over this enum.
impl NativeAnswer {
    pub fn registered(self) -> Option<RegisterOutcome> {
        if let Self::Registered { outcome } = self {
            Some(outcome)
        } else {
            None
        }
    }

    pub fn claimed(self) -> Option<ClaimOutcome> {
        if let Self::Claimed { outcome } = self {
            Some(outcome)
        } else {
            None
        }
    }

    pub fn worktree(self) -> Option<WorktreeOutcome> {
        if let Self::Worktree { outcome } = self {
            Some(outcome)
        } else {
            None
        }
    }

    pub fn bound(self) -> Option<BindNativeOutcome> {
        if let Self::Bound { outcome } = self {
            Some(outcome)
        } else {
            None
        }
    }

    pub fn stopped(self) -> Option<StopNativeOutcome> {
        if let Self::Stopped { outcome } = self {
            Some(outcome)
        } else {
            None
        }
    }

    pub fn agent(self) -> Option<bool> {
        if let Self::Agent { native } = self {
            Some(native)
        } else {
            None
        }
    }

    pub fn progress(self) -> Option<NativeProgress> {
        if let Self::Progress { progress } = self {
            Some(progress)
        } else {
            None
        }
    }

    pub fn bound_agent(self) -> Option<BoundOutcome> {
        if let Self::BoundAgent { outcome } = self {
            Some(outcome)
        } else {
            None
        }
    }

    pub fn stopped_agent(self) -> Option<StoppedOutcome> {
        if let Self::StoppedAgent { outcome } = self {
            Some(outcome)
        } else {
            None
        }
    }

    pub fn orphan(self) -> Option<OrphanRegistration> {
        if let Self::Orphan { outcome } = self {
            Some(outcome)
        } else {
            None
        }
    }

    pub fn hello_age(self) -> Option<Option<Duration>> {
        if let Self::HelloAge { age_ms } = self {
            Some(age_ms.map(Duration::from_millis))
        } else {
            None
        }
    }
}

impl AdmissionState {
    /// Record what greenlift asked the session to run for a dispatch the
    /// runner already admitted.
    pub fn register_native(
        &mut self,
        session_id: &str,
        dispatch_id: &str,
        ask: &NativeAsk,
    ) -> RegisterOutcome {
        let Some(dispatch) = self.dispatches.get(dispatch_id) else {
            return if self.terminal.is_finished(dispatch_id) {
                RegisterOutcome::Finished
            } else {
                RegisterOutcome::UnknownDispatch
            };
        };
        if dispatch.session_id != session_id {
            return RegisterOutcome::WrongSession;
        }
        if self.cancelled_dispatch(dispatch_id) {
            return RegisterOutcome::Cancelled;
        }
        if self.native.records.contains_key(dispatch_id) {
            return RegisterOutcome::AlreadyRegistered;
        }
        let worktree = match ask {
            NativeAsk::Spawn { worktree, .. } => Some(worktree.clone()),
            NativeAsk::Continue { .. } => None,
        };
        self.native.records.insert(
            dispatch_id.to_string(),
            NativeRecord {
                session_id: session_id.to_string(),
                state: NativeState::Requested { ask: ask.clone() },
                worktree,
                claim_seq: 0,
            },
        );
        RegisterOutcome::Registered
    }

    /// A marked call asks what to run. `to` is the recipient of a
    /// `SendMessage`, `None` for a spawn.
    pub fn claim_native(
        &mut self,
        session_id: &str,
        dispatch_id: &str,
        to: Option<&str>,
        now: Instant,
    ) -> ClaimOutcome {
        let Some(dispatch) = self.dispatches.get(dispatch_id) else {
            return if self.terminal.is_finished(dispatch_id) {
                ClaimOutcome::Finished
            } else {
                ClaimOutcome::UnknownDispatch
            };
        };
        if dispatch.session_id != session_id {
            return ClaimOutcome::WrongSession;
        }
        if self.cancelled_dispatch(dispatch_id) {
            return ClaimOutcome::Cancelled;
        }
        let heartbeat_age = now.saturating_duration_since(dispatch.last_heartbeat);
        let Some(record) = self.native.records.get(dispatch_id) else {
            return ClaimOutcome::UnknownDispatch;
        };
        let NativeState::Requested { ask } = record.state.clone() else {
            return ClaimOutcome::AlreadyClaimed;
        };
        if heartbeat_age >= self.agent_lease_ttl {
            return ClaimOutcome::LeaseLapsed;
        }
        match (ask, to) {
            (
                NativeAsk::Spawn {
                    subagent_type,
                    model,
                    prompt,
                    ..
                },
                None,
            ) => {
                self.native.claims += 1;
                let seq = self.native.claims;
                self.set_native(dispatch_id, NativeState::Claimed, Some(seq));
                ClaimOutcome::Spawn {
                    subagent_type,
                    model,
                    prompt,
                }
            }
            (NativeAsk::Continue { agent_id, message }, Some(recipient))
                if recipient == agent_id =>
            {
                match self.lease_binding(dispatch_id, &agent_id, now) {
                    BindOutcome::Bound => {
                        self.native.claims += 1;
                        let seq = self.native.claims;
                        let bound = NativeState::Bound {
                            agent_id: agent_id.clone(),
                        };
                        self.set_native(dispatch_id, bound, Some(seq));
                        ClaimOutcome::Continue { agent_id, message }
                    }
                    BindOutcome::UnknownDispatch
                    | BindOutcome::PidNotAlive
                    | BindOutcome::AlreadyBoundToProcess => ClaimOutcome::NotLeasable,
                }
            }
            (NativeAsk::Spawn { .. }, Some(_)) | (NativeAsk::Continue { .. }, None | Some(_)) => {
                ClaimOutcome::WrongRecipient
            }
        }
    }

    /// The dispatch, or the run it belongs to, was cancelled. Ordinary
    /// admission refuses such a run (`RunCancelled`); a native call is
    /// refused the same way, before the cancellation is acknowledged and
    /// the dispatch leaves the map.
    fn cancelled_dispatch(&self, dispatch_id: &str) -> bool {
        self.dispatches.get(dispatch_id).is_some_and(|dispatch| {
            dispatch.cancellation.cancelled()
                || self
                    .runs
                    .get(&dispatch.run_id)
                    .is_some_and(|run| run.cancelled)
        })
    }

    /// `WorktreeCreate`: the oldest claimed spawn of the session that has
    /// no tree yet gets the name, and its prepared tree is the answer.
    pub fn native_worktree(&mut self, session_id: &str, name: &str) -> WorktreeOutcome {
        let oldest = self
            .native
            .records
            .iter()
            .filter(|(_, record)| {
                record.session_id == session_id && record.state == NativeState::Claimed
            })
            .min_by_key(|(_, record)| record.claim_seq)
            .map(|(dispatch_id, record)| (dispatch_id.clone(), record.worktree.clone()));
        let Some((dispatch_id, Some(path))) = oldest else {
            return WorktreeOutcome::NotNative;
        };
        let given = NativeState::TreeGiven {
            name: name.to_string(),
        };
        self.set_native(&dispatch_id, given, None);
        WorktreeOutcome::Path { path }
    }

    /// A marked Agent `PostToolUse` names the agent it launched.
    pub fn bind_native(
        &mut self,
        session_id: &str,
        dispatch_id: &str,
        agent_id: &str,
        now: Instant,
    ) -> BindNativeOutcome {
        let Some(record) = self.native.records.get(dispatch_id) else {
            return BindNativeOutcome::NotNative;
        };
        if record.session_id != session_id {
            return BindNativeOutcome::NotNative;
        }
        let name = match &record.state {
            NativeState::TreeGiven { name } => name.clone(),
            // The agent's `SubagentStop` was handled before this bind (two
            // hook processes race) and already stopped the record by its
            // tree's name. The lease is still bound, so the seat is
            // accounted for until the runner settles; the record keeps
            // the stop.
            NativeState::Stopped {
                agent_id: stopped, ..
            } if stopped == agent_id => {
                return match self.lease_binding(dispatch_id, agent_id, now) {
                    BindOutcome::Bound => BindNativeOutcome::Bound,
                    BindOutcome::UnknownDispatch
                    | BindOutcome::PidNotAlive
                    | BindOutcome::AlreadyBoundToProcess => {
                        self.fail_native(dispatch_id, BIND_REFUSED)
                    }
                };
            }
            NativeState::Requested { .. }
            | NativeState::Claimed
            | NativeState::Bound { .. }
            | NativeState::Stopped { .. }
            | NativeState::Failed { .. } => return BindNativeOutcome::NotNative,
        };
        // Both trees are greenlift's, and nothing is cleaned up here: the
        // dispatch is failed and the runner decides what comes next.
        if name != format!("agent-{agent_id}") {
            return self.fail_native(dispatch_id, TREE_MISMATCH);
        }
        match self.lease_binding(dispatch_id, agent_id, now) {
            BindOutcome::Bound => {
                let bound = NativeState::Bound {
                    agent_id: agent_id.to_string(),
                };
                self.set_native(dispatch_id, bound, None);
                BindNativeOutcome::Bound
            }
            BindOutcome::UnknownDispatch
            | BindOutcome::PidNotAlive
            | BindOutcome::AlreadyBoundToProcess => self.fail_native(dispatch_id, BIND_REFUSED),
        }
    }

    /// `SubagentStop`: the dispatch of that session currently bound to
    /// that agent stopped. It is not settled or released here.
    pub fn stop_native(
        &mut self,
        session_id: &str,
        agent_id: &str,
        last_assistant_message: Option<String>,
    ) -> StopNativeOutcome {
        // Bound to that agent, or not yet bound but given the tree named
        // after it: the stop raced ahead of the binding `PostToolUse`
        // (separate hook processes), and `name` is `agent-<agent_id>`.
        let tree_name = format!("agent-{agent_id}");
        let bound_to_agent = |record: &NativeRecord| {
            record.session_id == session_id
                && match &record.state {
                    NativeState::Bound { agent_id: bound } => bound == agent_id,
                    NativeState::TreeGiven { name } => *name == tree_name,
                    NativeState::Requested { .. }
                    | NativeState::Claimed
                    | NativeState::Stopped { .. }
                    | NativeState::Failed { .. } => false,
                }
        };
        let found = self
            .native
            .records
            .iter()
            .find(|(_, record)| bound_to_agent(record))
            .map(|(dispatch_id, _)| dispatch_id.clone());
        let Some(dispatch_id) = found else {
            self.orphans.note_stop(session_id, agent_id);
            return StopNativeOutcome::NotNative;
        };
        self.orphans.note_stop(session_id, agent_id);
        // The hook knows nothing of what the agent spent: the plugin's
        // `stopped` report carries that, and this path is not the new flow.
        let stopped = NativeState::Stopped {
            agent_id: agent_id.to_string(),
            status: AgentStatus::Completed,
            usage: None,
            answer: last_assistant_message,
        };
        self.set_native(&dispatch_id, stopped, None);
        StopNativeOutcome::Stopped { dispatch_id }
    }

    /// The session's plugin said hello.
    pub fn native_hello(&mut self, session_id: &str, now: Instant) {
        self.native.hellos.insert(session_id.to_string(), now);
    }

    /// How long ago the session's plugin last said hello; `None` if it
    /// never did.
    pub fn native_hello_age(&self, session_id: &str, now: Instant) -> Option<Duration> {
        self.native
            .hellos
            .get(session_id)
            .map(|hello| now.saturating_duration_since(*hello))
    }

    /// The plugin bound the dispatch to the agent it runs. Idempotent: the
    /// same agent again is acknowledged; another is refused. A record that
    /// already holds the agent's stop keeps it.
    pub fn bind_native_agent(
        &mut self,
        dispatch_id: &str,
        agent_id: &str,
        now: Instant,
    ) -> BoundOutcome {
        let Some(record) = self.native.records.get(dispatch_id) else {
            return BoundOutcome::NotNative;
        };
        let held_by = |held: &str| BoundOutcome::Refused {
            reason: format!("dispatch {dispatch_id} belongs to agent {held}"),
        };
        let stopped = match &record.state {
            NativeState::Bound { agent_id: held } if held == agent_id => {
                return BoundOutcome::Bound
            }
            NativeState::Bound { agent_id: held } => return held_by(held),
            NativeState::Stopped { agent_id: held, .. } if held != agent_id => {
                return held_by(held)
            }
            NativeState::Stopped { .. } => true,
            NativeState::Requested {
                ask: NativeAsk::Continue {
                    agent_id: asked, ..
                },
            } if asked != agent_id => return held_by(asked),
            NativeState::Requested { .. }
            | NativeState::Claimed
            | NativeState::TreeGiven { .. } => false,
            NativeState::Failed { .. } => return BoundOutcome::NotNative,
        };
        match self.lease_binding(dispatch_id, agent_id, now) {
            BindOutcome::Bound => {
                if !stopped {
                    let bound = NativeState::Bound {
                        agent_id: agent_id.to_string(),
                    };
                    self.set_native(dispatch_id, bound, None);
                }
                BoundOutcome::Bound
            }
            BindOutcome::UnknownDispatch
            | BindOutcome::PidNotAlive
            | BindOutcome::AlreadyBoundToProcess => {
                self.fail_native(dispatch_id, BIND_REFUSED);
                BoundOutcome::Refused {
                    reason: BIND_REFUSED.to_string(),
                }
            }
        }
    }

    /// The plugin reports how the dispatch's agent ended. Idempotent per
    /// dispatch: a second report changes nothing. A stop before the bind is
    /// kept; the bind that follows finds it. It is not settled or released
    /// here.
    pub fn stopped_native(&mut self, dispatch_id: &str, report: &StoppedReport) -> StoppedOutcome {
        let Some(record) = self.native.records.get(dispatch_id) else {
            return StoppedOutcome::NotNative;
        };
        match &record.state {
            NativeState::Stopped { .. } => return StoppedOutcome::AlreadyStopped,
            NativeState::Bound { agent_id } if *agent_id != report.agent_id => {
                return StoppedOutcome::WrongAgent
            }
            NativeState::Failed { .. } => return StoppedOutcome::NotNative,
            NativeState::Bound { .. }
            | NativeState::Requested { .. }
            | NativeState::Claimed
            | NativeState::TreeGiven { .. } => {}
        }
        let stopped = NativeState::Stopped {
            agent_id: report.agent_id.clone(),
            status: report.status,
            usage: report.usage.clone(),
            answer: report.answer.clone(),
        };
        let session_id = record.session_id.clone();
        self.set_native(dispatch_id, stopped, None);
        self.orphans.note_stop(&session_id, &report.agent_id);
        StoppedOutcome::Recorded
    }

    /// The agent a native dispatch ran as, and whether it ended, as the
    /// coordinator's own record has it.
    pub(super) fn native_agent_of(&self, dispatch_id: &str) -> (Option<String>, bool) {
        let from_dispatch = self
            .dispatches
            .get(dispatch_id)
            .and_then(|dispatch| dispatch.agent_id.clone());
        match self
            .native
            .records
            .get(dispatch_id)
            .map(|record| &record.state)
        {
            Some(NativeState::Stopped { agent_id, .. }) => (Some(agent_id.clone()), true),
            Some(NativeState::Bound { agent_id }) => (Some(agent_id.clone()), false),
            Some(
                NativeState::Requested { .. }
                | NativeState::Claimed
                | NativeState::TreeGiven { .. }
                | NativeState::Failed { .. },
            )
            | None => (from_dispatch, false),
        }
    }

    /// Is the agent bound, or was it, to a native dispatch still on
    /// record? Then the session may not talk to it behind greenlift's back.
    pub fn is_native_agent(&self, session_id: &str, agent_id: &str) -> bool {
        self.native.records.values().any(|record| {
            record.session_id == session_id
                && match &record.state {
                    NativeState::Bound { agent_id: held }
                    | NativeState::Stopped { agent_id: held, .. } => held == agent_id,
                    NativeState::Requested { .. }
                    | NativeState::Claimed
                    | NativeState::TreeGiven { .. }
                    | NativeState::Failed { .. } => false,
                }
        })
    }

    /// Whether a dispatch is native: its end is the plugin's to report.
    pub(super) fn is_native_dispatch(&self, dispatch_id: &str) -> bool {
        self.native.records.contains_key(dispatch_id)
    }

    /// What N2 polls.
    pub fn native_status(&self, dispatch_id: &str) -> NativeProgress {
        match self.native.records.get(dispatch_id) {
            Some(record) => NativeProgress::Known {
                state: record.state.clone(),
            },
            None if self.terminal.is_finished(dispatch_id) => NativeProgress::Finished,
            None => NativeProgress::Unknown,
        }
    }

    fn set_native(&mut self, dispatch_id: &str, state: NativeState, claim_seq: Option<u64>) {
        if let Some(record) = self.native.records.get_mut(dispatch_id) {
            record.state = state;
            if let Some(seq) = claim_seq {
                record.claim_seq = seq;
            }
        }
    }

    fn fail_native(&mut self, dispatch_id: &str, reason: &str) -> BindNativeOutcome {
        let failed = NativeState::Failed {
            reason: reason.to_string(),
        };
        self.set_native(dispatch_id, failed, None);
        BindNativeOutcome::Failed {
            reason: reason.to_string(),
        }
    }

    /// Bind the dispatch's agent lease. It never applies the end of an
    /// agent remembered by `settle_by_agent`: a native dispatch settles
    /// when the runner says so, with the real spend.
    fn lease_binding(&mut self, dispatch_id: &str, agent_id: &str, now: Instant) -> BindOutcome {
        self.bind_lease_only(dispatch_id, agent_id, Provenance::Known, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The wall clock in the format ledger's `SystemClock` stamps; `ledger`
    /// sits above this crate, so the tests carry their own.
    fn now_rfc3339() -> String {
        chrono::Utc::now().to_rfc3339()
    }
    use crate::admission::{
        AgentSettleOutcome, Decision, DispatchRequest, DispatchSource, ResourceClass,
        RunRegistration,
    };
    use crate::admission::{OrphanRegistration, OrphanReport};
    use greenlift_policy::policy::ConcurrencyLimits;
    use std::time::Duration;

    fn state() -> AdmissionState {
        let mut state = AdmissionState::new(ConcurrencyLimits {
            max_active_agents: None,
            max_active_agents_per_session: None,
            max_heavy_commands: None,
            max_training_jobs: None,
            max_agent_depth: None,
            max_agents_per_run: None,
            training_when_idle: true,
        });
        state.set_orphan_fence(std::sync::Arc::new(crate::workspace::inplace::MarkerFence));
        state
    }

    /// A git directory under `dir` and the path its in-place marker for the
    /// run `admitted` registers lives at.
    fn marker_path_in(dir: &std::path::Path) -> std::path::PathBuf {
        let git_dir = dir.join("git");
        std::fs::create_dir_all(git_dir.join("greenlift-inplace")).expect("markers dir");
        std::fs::write(git_dir.join("HEAD"), "ref: refs/heads/main\n").expect("HEAD");
        git_dir.join("greenlift-inplace").join("run.json")
    }

    fn admitted(state: &mut AdmissionState, dispatch: &str, session: &str, now: Instant) {
        state.register_run(
            &RunRegistration {
                run_id: "run".into(),
                session_id: session.into(),
                budget_micros: None,
                max_agents: None,
                max_depth: None,
            },
            now,
        );
        let decision = state.request(
            &DispatchRequest {
                disk: None,
                dispatch_id: dispatch.into(),
                run_id: "run".into(),
                session_id: session.into(),
                parent_dispatch: None,
                depth: 0,
                resource: ResourceClass::ModelWork,
                reserve_micros: 0,
                source: DispatchSource::ManagedRun,
                caller_agent_id: None,
                weight: 1,
            },
            now,
        );
        assert_eq!(decision, Decision::Granted);
    }

    fn spawn_ask(dispatch: &str) -> NativeAsk {
        NativeAsk::Spawn {
            subagent_type: "greenlift-worker".into(),
            model: "sonnet".into(),
            prompt: format!("do it for {dispatch}"),
            worktree: PathBuf::from("/trees/task"),
        }
    }

    fn continue_ask(dispatch: &str, agent: &str) -> NativeAsk {
        NativeAsk::Continue {
            agent_id: agent.into(),
            message: format!("fix it for {dispatch}"),
        }
    }

    #[test]
    fn registration_needs_an_admitted_unfinished_dispatch_of_the_session() {
        let now = Instant::now();
        let mut state = state();
        admitted(&mut state, "d1", "s1", now);
        let ask = spawn_ask("d1");
        assert_eq!(
            state.register_native("s1", "nope", &spawn_ask("nope")),
            RegisterOutcome::UnknownDispatch
        );
        assert_eq!(
            state.register_native("s2", "d1", &ask),
            RegisterOutcome::WrongSession
        );
        assert_eq!(
            state.register_native("s1", "d1", &ask),
            RegisterOutcome::Registered
        );
        assert_eq!(
            state.register_native("s1", "d1", &ask),
            RegisterOutcome::AlreadyRegistered
        );
        state.settle("d1", Some(0), now);
        state.release("d1", now);
        assert_eq!(
            state.register_native("s1", "d1", &ask),
            RegisterOutcome::Finished
        );
    }

    /// Between a cancellation and its acknowledgement the dispatch is
    /// still on record; nothing may be registered or run under it.
    #[test]
    fn a_cancelled_run_cannot_be_registered_or_claimed() {
        let now = Instant::now();
        let mut state = state();
        admitted(&mut state, "d1", "s1", now);
        admitted(&mut state, "d2", "s1", now);
        state.register_native("s1", "d1", &spawn_ask("d1"));
        state.cancel_run("run", now);
        assert_eq!(
            state.claim_native("s1", "d1", None, now),
            ClaimOutcome::Cancelled
        );
        assert_eq!(
            state.register_native("s1", "d2", &spawn_ask("d2")),
            RegisterOutcome::Cancelled
        );
    }

    #[test]
    fn a_cancelled_dispatch_cannot_be_claimed() {
        let now = Instant::now();
        let mut state = state();
        admitted(&mut state, "d1", "s1", now);
        state.register_native("s1", "d1", &spawn_ask("d1"));
        state.cancel_dispatch("d1", now);
        assert_eq!(
            state.claim_native("s1", "d1", None, now),
            ClaimOutcome::Cancelled
        );
    }

    /// `SubagentStop` and the binding `PostToolUse` are separate hook
    /// processes. A stop handled first still stops the record (by its
    /// tree's name), and the later bind keeps that stop.
    #[test]
    fn a_stop_that_races_ahead_of_the_bind_still_stops_the_record() {
        let now = Instant::now();
        let mut state = state();
        admitted(&mut state, "d1", "s1", now);
        state.register_native("s1", "d1", &spawn_ask("d1"));
        state.claim_native("s1", "d1", None, now);
        state.native_worktree("s1", "agent-a1");
        assert_eq!(
            state.stop_native("s1", "a1", Some("done".into())),
            StopNativeOutcome::Stopped {
                dispatch_id: "d1".into()
            }
        );
        assert_eq!(
            state.bind_native("s1", "d1", "a1", now),
            BindNativeOutcome::Bound
        );
        assert!(matches!(
            state.native_status("d1"),
            NativeProgress::Known {
                state: NativeState::Stopped { ref agent_id, .. }
            } if agent_id == "a1"
        ));
        // The stop never went through `settle_by_agent`, so nothing is
        // remembered to settle some later dispatch of this agent.
        assert!(state.terminal.stopped_is_empty());
    }

    #[test]
    fn a_spawn_is_claimed_once_given_its_tree_bound_and_stopped() {
        let now = Instant::now();
        let mut state = state();
        admitted(&mut state, "d1", "s1", now);
        state.register_native("s1", "d1", &spawn_ask("d1"));
        assert!(matches!(
            state.claim_native("s1", "d1", None, now),
            ClaimOutcome::Spawn { .. }
        ));
        assert_eq!(
            state.claim_native("s1", "d1", None, now),
            ClaimOutcome::AlreadyClaimed
        );
        assert_eq!(
            state.native_worktree("s1", "agent-a1"),
            WorktreeOutcome::Path {
                path: PathBuf::from("/trees/task")
            }
        );
        assert_eq!(
            state.native_worktree("s1", "agent-a2"),
            WorktreeOutcome::NotNative,
            "one tree per claimed spawn"
        );
        assert_eq!(
            state.bind_native("s1", "d1", "a1", now),
            BindNativeOutcome::Bound
        );
        assert!(state.is_native_agent("s1", "a1"));
        assert!(!state.is_native_agent("s2", "a1"));
        assert_eq!(
            state.stop_native("s1", "a1", Some("done".into())),
            StopNativeOutcome::Stopped {
                dispatch_id: "d1".into()
            }
        );
        assert!(
            state.is_native_agent("s1", "a1"),
            "was bound, still on record"
        );
        assert_eq!(
            state.native_status("d1"),
            NativeProgress::Known {
                state: NativeState::Stopped {
                    agent_id: "a1".into(),
                    status: AgentStatus::Completed,
                    usage: None,
                    answer: Some("done".into()),
                }
            }
        );
        assert!(
            state.dispatches.contains_key("d1"),
            "a stop does not settle: the runner does, with the real spend"
        );
        state.settle("d1", Some(5), now);
        state.release("d1", now);
        assert_eq!(state.native_status("d1"), NativeProgress::Finished);
        assert!(!state.is_native_agent("s1", "a1"));
    }

    /// FALSIFY: drop the native check in `settle_by_agent`. The live
    /// hook's `SubagentStop` then settles the dispatch the moment the
    /// worker ends, the record goes, and the runner's next poll reads
    /// `Finished`: "the coordinator lost native dispatch" (2026-10-08,
    /// two runs in a row, each worker done and its answer thrown away).
    #[test]
    fn a_subagent_stop_leaves_a_native_dispatch_to_the_plugin_and_the_runner() {
        let now = Instant::now();
        let mut state = state();
        admitted(&mut state, "d1", "s1", now);
        state.register_native("s1", "d1", &spawn_ask("d1"));
        assert!(matches!(
            state.claim_native("s1", "d1", None, now),
            ClaimOutcome::Spawn { .. }
        ));
        state.native_worktree("s1", "agent-a1");
        assert_eq!(
            state.bind_native("s1", "d1", "a1", now),
            BindNativeOutcome::Bound
        );
        assert_eq!(
            state.settle_by_agent("s1", "a1", None, now),
            AgentSettleOutcome::Native {
                dispatch_id: "d1".into()
            }
        );
        assert!(state.dispatches.contains_key("d1"), "still held");
        assert!(
            state.terminal.stopped_is_empty(),
            "nothing remembered either"
        );
        // The plugin's stop then lands, and the runner reads it.
        state.stop_native("s1", "a1", Some("done".into()));
        assert!(matches!(
            state.native_status("d1"),
            NativeProgress::Known {
                state: NativeState::Stopped { ref answer, .. }
            } if answer.as_deref() == Some("done")
        ));
    }

    #[test]
    fn the_oldest_claimed_spawn_gets_the_first_tree() {
        let now = Instant::now();
        let mut state = state();
        admitted(&mut state, "d1", "s1", now);
        admitted(&mut state, "d2", "s1", now);
        let second_tree = NativeAsk::Spawn {
            subagent_type: "w".into(),
            model: "m".into(),
            prompt: "do it for d2".into(),
            worktree: PathBuf::from("/trees/two"),
        };
        state.register_native("s1", "d1", &spawn_ask("d1"));
        state.register_native("s1", "d2", &second_tree);
        // d1 was registered first, d2 claimed first.
        state.claim_native("s1", "d2", None, now);
        state.claim_native("s1", "d1", None, now);
        assert_eq!(
            state.native_worktree("s1", "agent-x"),
            WorktreeOutcome::Path {
                path: PathBuf::from("/trees/two")
            }
        );
        assert_eq!(
            state.native_worktree("s1", "agent-y"),
            WorktreeOutcome::Path {
                path: PathBuf::from("/trees/task")
            }
        );
    }

    #[test]
    fn a_tree_named_for_another_agent_fails_the_dispatch() {
        let now = Instant::now();
        let mut state = state();
        admitted(&mut state, "d1", "s1", now);
        state.register_native("s1", "d1", &spawn_ask("d1"));
        state.claim_native("s1", "d1", None, now);
        state.native_worktree("s1", "agent-a1");
        assert_eq!(
            state.bind_native("s1", "d1", "a2", now),
            BindNativeOutcome::Failed {
                reason: "native_tree_mismatch".into()
            }
        );
        assert_eq!(
            state.native_status("d1"),
            NativeProgress::Known {
                state: NativeState::Failed {
                    reason: "native_tree_mismatch".into()
                }
            }
        );
    }

    #[test]
    fn a_continuation_binds_at_once_and_only_for_its_agent() {
        let now = Instant::now();
        let mut state = state();
        admitted(&mut state, "d2", "s1", now);
        state.register_native("s1", "d2", &continue_ask("d2", "a1"));
        assert_eq!(
            state.claim_native("s1", "d2", Some("a9"), now),
            ClaimOutcome::WrongRecipient
        );
        assert_eq!(
            state.claim_native("s1", "d2", None, now),
            ClaimOutcome::WrongRecipient
        );
        assert!(matches!(
            state.claim_native("s1", "d2", Some("a1"), now),
            ClaimOutcome::Continue { .. }
        ));
        assert_eq!(
            state.native_status("d2"),
            NativeProgress::Known {
                state: NativeState::Bound {
                    agent_id: "a1".into()
                }
            }
        );
    }

    #[test]
    fn a_dispatch_whose_heartbeats_stopped_cannot_be_claimed() {
        let t0 = Instant::now();
        let mut state = state();
        admitted(&mut state, "d1", "s1", t0);
        state.register_native("s1", "d1", &spawn_ask("d1"));
        let ttl = state.agent_lease_ttl();
        let late = t0 + ttl + Duration::from_secs(1);
        assert_eq!(
            state.claim_native("s1", "d1", None, late),
            ClaimOutcome::LeaseLapsed
        );
        state.heartbeat("d1", late);
        assert!(matches!(
            state.claim_native("s1", "d1", None, late + Duration::from_secs(1)),
            ClaimOutcome::Spawn { .. }
        ));
    }

    #[test]
    fn a_stopped_continue_is_not_confused_with_the_first_attempt() {
        let now = Instant::now();
        let mut state = state();
        admitted(&mut state, "d1", "s1", now);
        state.register_native("s1", "d1", &spawn_ask("d1"));
        state.claim_native("s1", "d1", None, now);
        state.native_worktree("s1", "agent-a1");
        state.bind_native("s1", "d1", "a1", now);
        state.stop_native("s1", "a1", Some("first".into()));
        admitted(&mut state, "d2", "s1", now);
        state.register_native("s1", "d2", &continue_ask("d2", "a1"));
        state.claim_native("s1", "d2", Some("a1"), now);
        assert_eq!(
            state.stop_native("s1", "a1", Some("second".into())),
            StopNativeOutcome::Stopped {
                dispatch_id: "d2".into()
            }
        );
        assert_eq!(
            state.stop_native("s1", "a1", None),
            StopNativeOutcome::NotNative,
            "both attempts are stopped now"
        );
    }

    fn orphan_marker(dir: &std::path::Path) -> std::path::PathBuf {
        use crate::workspace::inplace::{Marker, OrphanedWorker, Stage};
        let path = marker_path_in(dir);
        let marker = Marker {
            run: "run".into(),
            stage: Stage::Running,
            head_symbolic: None,
            head_sha: "0".repeat(40),
            start: "0".repeat(40),
            index_listing: String::new(),
            target: None,
            exported: None,
            orphan: OrphanedWorker::lost_at("d1", "s1", None, "2026-11-07T10:00:00+00:00"),
        };
        std::fs::write(&path, serde_json::to_string(&marker).expect("json")).expect("marker");
        path
    }

    fn read_orphan(path: &std::path::Path) -> crate::workspace::inplace::OrphanedWorker {
        let text = std::fs::read_to_string(path).expect("marker");
        let marker: crate::workspace::inplace::Marker = serde_json::from_str(&text).expect("json");
        marker.orphan.expect("orphan")
    }

    #[test]
    fn an_agent_the_coordinator_supplies_is_written_to_the_marker_and_its_stop_frees_it() {
        let now = Instant::now();
        let dir = greenlift_core::test_support::temp_dir("orphan-agent-fill");
        let marker = orphan_marker(&dir);
        let mut state = state();
        admitted(&mut state, "d1", "s1", now);
        state.register_native("s1", "d1", &spawn_ask("d1"));
        state.claim_native("s1", "d1", None, now);
        state.native_worktree("s1", "agent-a1");
        state.bind_native("s1", "d1", "a1", now);
        let report = OrphanReport {
            dispatch_id: "d1".into(),
            session_id: "s1".into(),
            agent_id: None,
            marker: marker.clone(),
        };
        assert_eq!(state.report_orphan(report), OrphanRegistration::Held);
        state
            .take_orphan_effects()
            .apply("2026-11-07T10:01:00+00:00");
        let orphan = read_orphan(&marker);
        assert_eq!(orphan.agent_id.as_deref(), Some("a1"));
        let text = orphan.fence_text("run-1", "2026-11-07T10:02:00+00:00");
        assert!(text.contains("agent a1 stopped"), "{text}");
        assert!(orphan.standing());
        state.settle_by_agent("s1", "a1", None, now);
        state
            .take_orphan_effects()
            .apply("2026-11-07T10:03:00+00:00");
        assert!(!read_orphan(&marker).standing());
    }

    #[test]
    fn a_report_naming_a_marker_outside_the_runs_marker_path_is_refused() {
        let now = Instant::now();
        let dir = greenlift_core::test_support::temp_dir("orphan-foreign-marker");
        let marker = orphan_marker(&dir);
        let foreign = dir.join("elsewhere.json");
        std::fs::copy(&marker, &foreign).expect("copy");
        let mut state = state();
        admitted(&mut state, "d1", "s1", now);
        for named in [
            foreign,
            dir.join("git").join("greenlift-inplace").join("other.json"),
        ] {
            let outcome = state.report_orphan(OrphanReport {
                dispatch_id: "d1".into(),
                session_id: "s1".into(),
                agent_id: Some("a1".into()),
                marker: named,
            });
            assert!(
                matches!(outcome, OrphanRegistration::Refused { .. }),
                "{outcome:?}"
            );
        }
        assert!(state.held_orphans().is_empty());
        assert!(state.take_orphan_effects().is_empty());
    }

    #[test]
    fn a_confirmed_marker_drops_the_held_orphan_from_the_table_and_journal() {
        use crate::admission::{Gate, LocalGate};
        let now = Instant::now();
        let dir = greenlift_core::test_support::temp_dir("orphan-release");
        let marker = orphan_marker(&dir);
        let journal = dir.join("inplace-orphans.json");
        let gate = LocalGate::new(ConcurrencyLimits::default(), now_rfc3339)
            .with_orphan_fence(std::sync::Arc::new(crate::workspace::inplace::MarkerFence));
        {
            let mut state = gate.admission_for_test();
            state.adopt_orphans(journal.clone(), Vec::new());
            admitted(&mut state, "d1", "s1", now);
            state.register_native("s1", "d1", &spawn_ask("d1"));
            state.claim_native("s1", "d1", None, now);
            state.native_worktree("s1", "agent-a1");
            state.bind_native("s1", "d1", "a1", now);
        }
        let report = OrphanReport {
            dispatch_id: "d1".into(),
            session_id: "s1".into(),
            agent_id: None,
            marker: marker.clone(),
        };
        assert_eq!(
            gate.report_orphan(&report).expect("report"),
            OrphanRegistration::Held
        );
        assert_eq!(crate::admission::read_orphan_journal(&journal).len(), 1);
        let confirmed = crate::workspace::inplace::confirm_stopped(
            &marker,
            "d1",
            crate::workspace::inplace::StoppedBy::Person,
            "2026-11-07T10:02:00+00:00",
        );
        assert!(confirmed.expect("confirm"));
        gate.settle_by_agent("s1", "unrelated", None)
            .expect("touch");
        assert!(gate.admission_for_test().held_orphans().is_empty());
        assert!(crate::admission::read_orphan_journal(&journal).is_empty());
    }

    fn report(agent: &str, answer: &str) -> StoppedReport {
        StoppedReport {
            agent_id: agent.into(),
            status: AgentStatus::Completed,
            usage: Some(AgentUsage {
                input_tokens: Some(10),
                model: Some("m".into()),
                ..AgentUsage::default()
            }),
            answer: Some(answer.into()),
        }
    }

    #[test]
    fn bound_moves_a_requested_record_acknowledges_the_same_agent_and_refuses_another() {
        let now = Instant::now();
        let mut state = state();
        admitted(&mut state, "d1", "s1", now);
        assert_eq!(
            state.bind_native_agent("d1", "a1", now),
            BoundOutcome::NotNative,
            "nothing is registered yet"
        );
        state.register_native("s1", "d1", &spawn_ask("d1"));
        assert_eq!(
            state.bind_native_agent("d1", "a1", now),
            BoundOutcome::Bound
        );
        assert_eq!(
            state.bind_native_agent("d1", "a1", now),
            BoundOutcome::Bound,
            "the same agent again is acknowledged"
        );
        assert!(matches!(
            state.bind_native_agent("d1", "a2", now),
            BoundOutcome::Refused { .. }
        ));
        assert_eq!(
            state.native_status("d1"),
            NativeProgress::Known {
                state: NativeState::Bound {
                    agent_id: "a1".into()
                }
            }
        );
    }

    #[test]
    fn a_claimed_record_binds_without_a_tree() {
        let now = Instant::now();
        let mut state = state();
        admitted(&mut state, "d1", "s1", now);
        state.register_native("s1", "d1", &spawn_ask("d1"));
        state.claim_native("s1", "d1", None, now);
        assert_eq!(
            state.bind_native_agent("d1", "a1", now),
            BoundOutcome::Bound
        );
    }

    #[test]
    fn a_continuation_binds_only_its_own_agent() {
        let now = Instant::now();
        let mut state = state();
        admitted(&mut state, "d2", "s1", now);
        state.register_native("s1", "d2", &continue_ask("d2", "a1"));
        assert!(matches!(
            state.bind_native_agent("d2", "a9", now),
            BoundOutcome::Refused { .. }
        ));
        assert_eq!(
            state.bind_native_agent("d2", "a1", now),
            BoundOutcome::Bound
        );
    }

    #[test]
    fn a_second_stopped_acknowledges_and_changes_nothing() {
        let now = Instant::now();
        let mut state = state();
        admitted(&mut state, "d1", "s1", now);
        state.register_native("s1", "d1", &spawn_ask("d1"));
        state.bind_native_agent("d1", "a1", now);
        assert_eq!(
            state.stopped_native("d1", &report("a1", "first")),
            StoppedOutcome::Recorded
        );
        assert_eq!(
            state.stopped_native("d1", &report("a1", "second")),
            StoppedOutcome::AlreadyStopped
        );
        let NativeProgress::Known {
            state: NativeState::Stopped { answer, usage, .. },
        } = state.native_status("d1")
        else {
            panic!("stopped");
        };
        assert_eq!(answer.as_deref(), Some("first"));
        assert_eq!(usage.and_then(|usage| usage.input_tokens), Some(10));
    }

    #[test]
    fn a_stop_before_the_bind_is_kept_and_the_bind_finds_it() {
        let now = Instant::now();
        let mut state = state();
        admitted(&mut state, "d1", "s1", now);
        state.register_native("s1", "d1", &spawn_ask("d1"));
        assert_eq!(
            state.stopped_native("d1", &report("a1", "done")),
            StoppedOutcome::Recorded
        );
        assert!(matches!(
            state.bind_native_agent("d1", "a2", now),
            BoundOutcome::Refused { .. }
        ));
        assert_eq!(
            state.bind_native_agent("d1", "a1", now),
            BoundOutcome::Bound
        );
        assert!(matches!(
            state.native_status("d1"),
            NativeProgress::Known {
                state: NativeState::Stopped { ref agent_id, .. }
            } if agent_id == "a1"
        ));
    }

    #[test]
    fn a_stop_from_another_agent_than_the_bound_one_is_refused() {
        let now = Instant::now();
        let mut state = state();
        admitted(&mut state, "d1", "s1", now);
        state.register_native("s1", "d1", &spawn_ask("d1"));
        state.bind_native_agent("d1", "a1", now);
        assert_eq!(
            state.stopped_native("d1", &report("a2", "done")),
            StoppedOutcome::WrongAgent
        );
        assert_eq!(
            state.stopped_native("nope", &report("a1", "done")),
            StoppedOutcome::NotNative
        );
    }

    #[test]
    fn a_hello_is_remembered_per_session() {
        let t0 = Instant::now();
        let mut state = state();
        assert_eq!(state.native_hello_age("s1", t0), None);
        state.native_hello("s1", t0);
        assert_eq!(
            state.native_hello_age("s1", t0 + Duration::from_secs(5)),
            Some(Duration::from_secs(5))
        );
        assert_eq!(state.native_hello_age("s2", t0), None);
    }

    /// The lost in-place workers the coordinator fences (ADR-0008).
    mod orphans {
        use super::*;
        use crate::admission::{read_orphan_journal, OrphanRegistration, OrphanReport};
        use crate::workspace::inplace::{Marker, OrphanedWorker, Stage, StoppedBy, WORKER_MAY_RUN};

        fn marker_with_orphan(dir: &std::path::Path, agent: Option<&str>) -> PathBuf {
            let orphan = OrphanedWorker::lost_at("d1", "s1", agent, "2026-11-07T10:00:00+00:00")
                .expect("an RFC 3339 time");
            let marker = Marker {
                run: "run".into(),
                stage: Stage::Running,
                head_symbolic: None,
                head_sha: "0".repeat(40),
                start: "0".repeat(40),
                index_listing: String::new(),
                target: None,
                exported: None,
                orphan: Some(orphan),
            };
            let path = marker_path_in(dir);
            std::fs::write(&path, serde_json::to_string_pretty(&marker).expect("json"))
                .expect("marker");
            path
        }

        fn standing(path: &std::path::Path) -> bool {
            let marker: Marker =
                serde_json::from_str(&std::fs::read_to_string(path).expect("read")).expect("json");
            marker.orphan.expect("orphan").standing()
        }

        fn report(marker: &std::path::Path, agent: Option<&str>) -> OrphanReport {
            OrphanReport {
                dispatch_id: "d1".into(),
                session_id: "s1".into(),
                agent_id: agent.map(str::to_string),
                marker: marker.to_path_buf(),
            }
        }

        fn flush(state: &mut AdmissionState) {
            state
                .take_orphan_effects()
                .apply("2026-11-07T10:05:00+00:00");
        }

        fn bound_native(state: &mut AdmissionState, now: Instant) {
            admitted(state, "d1", "s1", now);
            state.register_native("s1", "d1", &spawn_ask("d1"));
            state.claim_native("s1", "d1", None, now);
            state.native_worktree("s1", "agent-a1");
            assert_eq!(
                state.bind_native("s1", "d1", "a1", now),
                BindNativeOutcome::Bound
            );
        }

        /// A SubagentStop that reaches the coordinator while the dispatch is
        /// still bound answers `Native` and settles nothing; it still frees
        /// the tree.
        #[test]
        fn a_stop_before_the_settle_frees_the_tree() {
            let dir = greenlift_core::test_support::short_temp_dir("orphan-native");
            let marker = marker_with_orphan(&dir, Some("a1"));
            let now = Instant::now();
            let mut state = state();
            bound_native(&mut state, now);
            assert_eq!(
                state.report_orphan(report(&marker, Some("a1"))),
                OrphanRegistration::Held
            );
            flush(&mut state);
            assert!(standing(&marker));
            assert_eq!(
                state.settle_by_agent("s1", "a1", None, now),
                AgentSettleOutcome::Native {
                    dispatch_id: "d1".into()
                }
            );
            flush(&mut state);
            assert!(!standing(&marker));
        }

        /// The runner settles the lost dispatch right after reporting it, and
        /// the stop that follows finds nothing bound: it frees the tree all
        /// the same.
        #[test]
        fn a_stop_after_the_settle_frees_the_tree() {
            let dir = greenlift_core::test_support::short_temp_dir("orphan-settled");
            let marker = marker_with_orphan(&dir, Some("a1"));
            let now = Instant::now();
            let mut state = state();
            bound_native(&mut state, now);
            state.report_orphan(report(&marker, Some("a1")));
            state.settle("d1", None, now);
            state.release("d1", now);
            assert!(standing(&marker));
            assert_eq!(
                state.settle_by_agent("s1", "a1", None, now),
                AgentSettleOutcome::NothingBound
            );
            flush(&mut state);
            let marker_text = std::fs::read_to_string(&marker).expect("read");
            assert!(marker_text.contains("subagent"), "{marker_text}");
            assert!(!standing(&marker));
        }

        #[test]
        fn a_stop_for_another_agent_frees_nothing() {
            let dir = greenlift_core::test_support::short_temp_dir("orphan-other");
            let marker = marker_with_orphan(&dir, Some("a1"));
            let now = Instant::now();
            let mut state = state();
            bound_native(&mut state, now);
            state.report_orphan(report(&marker, Some("a1")));
            state.settle_by_agent("s1", "a2", None, now);
            state.settle_by_agent("s2", "a1", None, now);
            flush(&mut state);
            assert!(standing(&marker));
        }

        #[test]
        fn a_stop_remembered_at_registration_frees_the_tree_at_once() {
            let dir = greenlift_core::test_support::short_temp_dir("orphan-remembered");
            let marker = marker_with_orphan(&dir, Some("a1"));
            let now = Instant::now();
            let mut state = state();
            admitted(&mut state, "d1", "s1", now);
            state.settle_by_agent("s1", "a1", None, now);
            assert_eq!(
                state.report_orphan(report(&marker, Some("a1"))),
                OrphanRegistration::Confirmed
            );
            flush(&mut state);
            assert!(!standing(&marker));
        }

        #[test]
        fn a_dispatch_already_stopped_natively_frees_the_tree_at_registration() {
            let dir = greenlift_core::test_support::short_temp_dir("orphan-native-stopped");
            let marker = marker_with_orphan(&dir, None);
            let now = Instant::now();
            let mut state = state();
            bound_native(&mut state, now);
            state.stopped_native("d1", &report_of("a1", "done"));
            // The runner knew no agent; the coordinator's own record names it.
            assert_eq!(
                state.report_orphan(report(&marker, None)),
                OrphanRegistration::Confirmed
            );
            flush(&mut state);
            assert!(!standing(&marker));
        }

        fn report_of(agent: &str, answer: &str) -> StoppedReport {
            super::report(agent, answer)
        }

        #[test]
        fn a_journalled_orphan_survives_a_coordinator_restart() {
            let dir = greenlift_core::test_support::short_temp_dir("orphan-restart");
            let marker = marker_with_orphan(&dir, Some("a1"));
            let journal = dir.join("inplace-orphans.json");
            let now = Instant::now();
            let mut first = state();
            admitted(&mut first, "d1", "s1", now);
            first.adopt_orphans(journal.clone(), Vec::new());
            first.report_orphan(report(&marker, Some("a1")));
            flush(&mut first);
            drop(first);

            let mut second = state();
            second.adopt_orphans(journal.clone(), read_orphan_journal(&journal));
            assert_eq!(second.held_orphans(), vec![report(&marker, Some("a1"))]);
            second.settle_by_agent("s1", "a1", None, now);
            flush(&mut second);
            assert!(!standing(&marker));
            sweep(&mut second);
            flush(&mut second);
            assert_eq!(read_orphan_journal(&journal), Vec::new());
        }

        /// What the coordinator does before a request that can free a tree:
        /// drop the held orphans whose markers are confirmed.
        fn sweep(state: &mut AdmissionState) {
            let (held, fence) = state.orphan_sweep_input();
            let released = crate::admission::released_orphans(&held, fence.as_ref());
            state.release_orphans(&released);
        }

        /// A fence whose first confirmation write fails, as a full disk would.
        #[derive(Debug, Default)]
        struct FlakyFence {
            failed_once: std::sync::atomic::AtomicBool,
        }

        impl crate::admission::OrphanFence for FlakyFence {
            fn still_standing(&self, report: &OrphanReport) -> bool {
                crate::admission::OrphanFence::still_standing(
                    &crate::workspace::inplace::MarkerFence,
                    report,
                )
            }

            fn confirm_stopped(&self, report: &OrphanReport, at: &str) -> std::io::Result<bool> {
                if !self
                    .failed_once
                    .swap(true, std::sync::atomic::Ordering::SeqCst)
                {
                    return Err(std::io::Error::other("the disk is full"));
                }
                crate::admission::OrphanFence::confirm_stopped(
                    &crate::workspace::inplace::MarkerFence,
                    report,
                    at,
                )
            }

            fn name_agent(&self, report: &OrphanReport, agent: &str) -> std::io::Result<bool> {
                crate::admission::OrphanFence::name_agent(
                    &crate::workspace::inplace::MarkerFence,
                    report,
                    agent,
                )
            }

            fn owns_marker(&self, marker: &std::path::Path, run: &str) -> bool {
                crate::workspace::inplace::names_marker_of(marker, run)
            }
        }

        /// The stop was seen but the write to the marker failed: the orphan
        /// stays held and the next sweep owes the write again.
        #[test]
        fn a_confirmation_that_could_not_be_written_is_retried_by_the_next_sweep() {
            let dir = greenlift_core::test_support::short_temp_dir("orphan-retry");
            let marker = marker_with_orphan(&dir, Some("a1"));
            let now = Instant::now();
            let mut state = state();
            state.set_orphan_fence(std::sync::Arc::new(FlakyFence::default()));
            bound_native(&mut state, now);
            state.report_orphan(report(&marker, Some("a1")));
            flush(&mut state);
            state.settle_by_agent("s1", "a1", None, now);
            flush(&mut state);
            assert!(standing(&marker), "the first write failed");
            assert_eq!(state.held_orphans().len(), 1, "still held");
            sweep(&mut state);
            assert_eq!(state.held_orphans().len(), 1, "the marker still fences");
            flush(&mut state);
            assert!(!standing(&marker), "the retry wrote the confirmation");
            sweep(&mut state);
            assert!(state.held_orphans().is_empty());
        }

        /// The journal remembers that a stop was seen, so a restarted
        /// coordinator still owes the marker its confirmation.
        #[test]
        fn a_stop_seen_before_a_restart_is_still_owed_after_it() {
            let dir = greenlift_core::test_support::short_temp_dir("orphan-restart-owed");
            let marker = marker_with_orphan(&dir, Some("a1"));
            let journal = dir.join("inplace-orphans.json");
            let now = Instant::now();
            let mut first = state();
            bound_native(&mut first, now);
            first.adopt_orphans(journal.clone(), Vec::new());
            first.report_orphan(report(&marker, Some("a1")));
            first.settle_by_agent("s1", "a1", None, now);
            first
                .take_orphan_effects()
                .apply("2026-11-07T10:05:00+00:00");
            drop(first);
            // The confirmation never reached the marker.
            let mut reset = Marker::clone(&read_marker(&marker));
            reset.orphan =
                OrphanedWorker::lost_at("d1", "s1", Some("a1"), "2026-11-07T10:00:00+00:00");
            std::fs::write(&marker, serde_json::to_string(&reset).expect("json")).expect("marker");
            assert!(standing(&marker));

            let mut second = state();
            second.adopt_orphans(journal.clone(), read_orphan_journal(&journal));
            sweep(&mut second);
            flush(&mut second);
            assert!(!standing(&marker));
        }

        fn read_marker(path: &std::path::Path) -> Marker {
            serde_json::from_str(&std::fs::read_to_string(path).expect("read")).expect("json")
        }

        /// No agent id, so no SubagentStop can name the worker: only the
        /// person's word frees it.
        #[test]
        fn an_orphan_with_no_agent_is_freed_only_by_the_persons_word() {
            let dir = greenlift_core::test_support::short_temp_dir("orphan-no-agent");
            let marker = marker_with_orphan(&dir, None);
            let now = Instant::now();
            let mut state = state();
            admitted(&mut state, "d1", "s1", now);
            assert_eq!(
                state.report_orphan(report(&marker, None)),
                OrphanRegistration::Held
            );
            state.settle_by_agent("s1", "a1", None, now);
            state.stop_native("s1", "a1", None);
            flush(&mut state);
            assert!(standing(&marker));
            assert!(crate::workspace::inplace::confirm_stopped(
                &marker,
                "d1",
                StoppedBy::Person,
                "2026-11-07T11:00:00+00:00"
            )
            .expect("confirm"));
            assert!(!standing(&marker));
            // A second word changes nothing.
            assert!(!crate::workspace::inplace::confirm_stopped(
                &marker,
                "d1",
                StoppedBy::Subagent,
                "2026-11-07T11:00:01+00:00"
            )
            .expect("confirm again"));
        }

        /// Time never frees the tree: past the escalation point the fence
        /// stands and its text says what is still required.
        #[test]
        fn past_the_escalation_point_the_fence_stands_and_says_what_frees_it() {
            let dir = greenlift_core::test_support::short_temp_dir("orphan-escalate");
            let marker = marker_with_orphan(&dir, Some("a1"));
            let marker_value: Marker =
                serde_json::from_str(&std::fs::read_to_string(&marker).expect("read"))
                    .expect("json");
            let orphan = marker_value.orphan.expect("orphan");
            assert_eq!(orphan.escalate_at, "2026-11-07T12:00:00+00:00");
            let early = orphan.fence_text("run-1", "2026-11-07T10:30:00+00:00");
            assert!(early.starts_with(WORKER_MAY_RUN), "{early}");
            assert!(early.contains("dispatch d1"), "{early}");
            assert!(early.contains("0h30m"), "{early}");
            assert!(!early.contains("escalation"), "{early}");
            let late = orphan.fence_text("run-1", "2026-11-09T10:00:00+00:00");
            assert!(late.contains("escalation point has passed"), "{late}");
            assert!(late.contains("--worker-stopped"), "{late}");
            assert!(orphan.standing(), "no amount of time clears it");
        }
    }
}
