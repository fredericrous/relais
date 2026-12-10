//! The admission vocabulary the runner, the coordinator and the wire
//! share: what a run registers, what a dispatch asks for, and every
//! decision and outcome the state machine answers with.

use std::time::Instant;

use serde::{Deserialize, Serialize};

use super::CapGroup;

/// Resource classes are scheduled separately: a lightweight remote
/// research agent does not consume the class a compiler or test
/// container does (SPEC §23).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceClass {
    ModelWork,
    HeavyLocal,
    Indexing,
    Training,
}

impl ResourceClass {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ModelWork => "model_work",
            Self::HeavyLocal => "heavy_local",
            Self::Indexing => "indexing",
            Self::Training => "training",
        }
    }

    /// Whether a dispatch of this class is an agent of the run's tree: only
    /// those count against `max_agents_per_run`. A check is not an agent.
    pub(super) fn is_agent(self) -> bool {
        self == Self::ModelWork
    }

    /// The cap this class is scheduled against; `None` for a class with no
    /// count cap. Heavy local work is capped by greengate's slot queue (or
    /// by nothing with `hostSlots 0`), never here.
    pub(super) fn cap_group(self) -> Option<CapGroup> {
        match self {
            Self::ModelWork => Some(CapGroup::Remote),
            Self::Indexing => Some(CapGroup::Local),
            Self::HeavyLocal => None,
            Self::Training => Some(CapGroup::Training),
        }
    }
}

/// What a root runner registers before its first dispatch. Limits and
/// budget come from the run's effective authority; a later registration
/// of the same run can only narrow them (SPEC §23: a child's self-reported
/// budget or permissions cannot enlarge its grant).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRegistration {
    pub run_id: String,
    pub session_id: String,
    /// Root money budget in micro-USD; `None` = no money ceiling.
    pub budget_micros: Option<i64>,
    /// Aggregate invocation cap for the whole run's agent tree.
    pub max_agents: Option<u32>,
    pub max_depth: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DispatchRequest {
    pub dispatch_id: String,
    pub run_id: String,
    pub session_id: String,
    /// The admitted dispatch this one descends from; `None` for a run's
    /// root worker. An unknown parent is recorded as unknown, not guessed.
    pub parent_dispatch: Option<String>,
    /// 0 for a root worker; each managed child is one deeper.
    pub depth: u32,
    pub resource: ResourceClass,
    /// Micro-USD to reserve from the run's root budget BEFORE launch, so
    /// concurrent children cannot spend the same allowance twice. Zero
    /// when the run has no money ceiling.
    pub reserve_micros: i64,
    /// Where this request came from: a field the caller that builds it
    /// already knows, not a bool and not inferred at the far end (SPEC
    /// §23). `#[serde(default)]` so a request written by an older relais
    /// — over the wire or to disk — deserializes as `ManagedRun` rather
    /// than becoming unrepresentable.
    #[serde(default)]
    pub source: DispatchSource,
    /// The CALLER's agent — the agent that made this spawn, not the one
    /// it admits — for a hook-admitted request whose `PreToolUse` carried
    /// one (`hook::event::AgentToolCall::caller_agent_id`, measured
    /// present on a nested spawn as of Claude Code 2.1.283; see
    /// `tests/fixtures/hooks/README.md`). `None` both for a request with
    /// no caller to report (a top-level spawn, or any managed dispatch,
    /// which reports its parent through `parent_dispatch` directly
    /// instead) and is never set alongside an explicit `parent_dispatch`
    /// — the coordinator resolves this into a `parent_dispatch` itself
    /// (`AdmissionState::resolve_caller`) rather than trusting a caller to
    /// resolve its own parentage, which is exactly the join that path
    /// used to have no way to make.
    ///
    /// Additive and defaulted, not a `PROTOCOL_VERSION` bump, for the same
    /// reason `source` above is: an older relais's request has no such
    /// key at all and deserializes with `None`, and a newer request's
    /// extra key is simply unread by a struct that predates this field —
    /// neither `DispatchRequest` nor the `Request` wire enum that carries
    /// it denies unknown fields on THIS struct (`Request` denies them on
    /// its own variants' fields, not inside the ones it embeds). Both
    /// directions of a mixed-version pair are exercised in
    /// `a_mixed_version_pair_of_dispatch_requests_stays_wire_compatible`.
    #[serde(default)]
    pub caller_agent_id: Option<String>,
    /// Tokens this dispatch takes from its cap group: a heavy command's
    /// `weight` (SPEC §23). One for everything else. Additive and
    /// defaulted like the fields above: an older request has no key and
    /// reads as one, and a weight of one is not written.
    #[serde(default = "one_token", skip_serializing_if = "takes_one_token")]
    pub weight: u32,
    /// What a heavy command expects to write and where (SPEC §23): the
    /// coordinator admits it only while those volumes stay above the disk
    /// floor with every running lease's estimate set aside. Additive and
    /// defaulted: an older request has none and is never held for disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk: Option<greenlift_core::disk::DiskAsk>,
}

fn one_token() -> u32 {
    1
}

fn takes_one_token(weight: &u32) -> bool {
    *weight == 1
}

/// Where a dispatch's admission was asked from. The hook labels its own
/// admissions [`Self::HookAdmitted`] and the runner labels its own
/// [`Self::ManagedRun`] — at the one place each builds the request, never
/// guessed afterward from what the dispatch looks like. [`Self::Observed`]
/// is for a dispatch this coordinator only ever watched, never gated
/// (SPEC §23: `relais coordinator status` must say which of these a count
/// is, since a hook-admitted spawn is capped differently than a managed
/// one).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DispatchSource {
    /// A headless dispatch relais launched itself. Nothing produces it any
    /// more, but old ledger rows and the default of an absent source hold it.
    #[default]
    ManagedRun,
    HookAdmitted,
    Observed,
    /// A dispatch of a `relais run`: a managed dispatch whose agent is a
    /// subagent the parent session spawns (SPEC §23).
    NativeRun,
}

impl DispatchSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ManagedRun => "managed_run",
            Self::HookAdmitted => "hook_admitted",
            Self::Observed => "observed",
            Self::NativeRun => "native_run",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum Decision {
    /// Capacity and budget are reserved; launch now. Exactly one caller
    /// ever sees this for a given dispatch ID.
    Granted,
    /// At a cap; queued fairly. Poll again with the same dispatch ID.
    Queued { position: usize },
    /// This dispatch ID was already granted to a caller: launching again
    /// would duplicate an agent.
    AlreadyAdmitted,
    /// Never admissible under current policy; not queued.
    Refused { code: Refusal, detail: String },
    /// Tokens are free but a volume the command writes would drop below the
    /// disk floor: the constraint that holds the lease is the disk, not the
    /// queue. Poll again with the same dispatch ID.
    WaitingForDisk {
        volume: String,
        available: u64,
        floor: u64,
        reserved: u64,
    },
}

/// Why a request is refused outright rather than queued.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// The root runner has not registered this run.
    UnknownRun,
    RunCancelled,
    DepthExceeded,
    /// The run's aggregate agent cap is used up; no package resets it.
    RunAgentCap,
    /// The reservation does not fit the run's remaining root budget.
    BudgetExceeded,
    /// This dispatch ID already ran and settled. Admitting it again
    /// would launch a second agent for work that is over (C8).
    AlreadyFinished,
    /// A heavy command asked for more tokens than the machine has, or for
    /// none: it could never be admitted.
    WeightOutOfRange,
}

impl Refusal {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnknownRun => "unknown_run",
            Self::RunCancelled => "run_cancelled",
            Self::DepthExceeded => "depth_exceeded",
            Self::RunAgentCap => "run_agent_cap",
            Self::BudgetExceeded => "budget_exceeded",
            Self::AlreadyFinished => "already_finished",
            Self::WeightOutOfRange => "weight_out_of_range",
        }
    }
}

/// The process that holds the Training lease, as far as the coordinator
/// knows it: who to name when a second cycle is refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainingHolder {
    pub pid: Option<u32>,
    /// When the holder took the lease (RFC 3339, the holder's own clock).
    pub started_at: String,
}

/// What asking for the Training lease came to (SPEC §17, §23). It is a
/// NON-QUEUING request: where [`AdmissionState::request`] queues a request
/// at a cap, this refuses it at once, because a learning cycle that waits
/// behind another is a second cycle on the same data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum TrainingDecision {
    /// The caller holds the lease; release it with `end_training`.
    Granted,
    /// The Training group is full. The holder, when known, is named.
    Busy { holder: Option<TrainingHolder> },
    /// `training_when_idle` is set and `agents` other sessions' agents are
    /// active. Nothing is held.
    NotIdle { agents: u32 },
    /// A hard limit refused the request outright.
    Refused { code: Refusal, detail: String },
}

/// What a heartbeat answers: whether the coordinator still knows the
/// dispatch, and whether its run or subtree was cancelled meanwhile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeartbeatStatus {
    pub known: bool,
    pub cancelled: bool,
}

/// What the caller should send a cancelled worker. The state machine
/// never signals anything itself — it decides, the coordinator sends
/// (`procs::terminate` / `procs::kill`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Signal {
    /// Ask the worker to stop. Sent once per cancelled dispatch.
    Terminate,
    /// It ignored the request for a whole grace period. Sent once,
    /// and nothing is sent after it.
    Kill,
}

impl Signal {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Terminate => "terminate",
            Self::Kill => "kill",
        }
    }
}

/// A signal the state machine decided on, for the caller to deliver
/// once it has let go of the admission lock. Signalling under the lock
/// blocks every other connection for the length of a syscall on a
/// process that may be stopped (A6).
///
/// `bound_at` is when that PID was last checked alive: the age of the
/// evidence the signal rests on. The deliverer re-checks liveness before
/// sending, which is the only portable narrowing of the C6 window there
/// is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingSignal {
    pub dispatch_id: String,
    pub pid: u32,
    pub signal: Signal,
    pub bound_at: Instant,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReconcileReport {
    /// Leases freed because their process is provably gone.
    pub dropped: Vec<String>,
    /// Past grace with no process to check; kept, flagged.
    pub stale: Vec<String>,
    /// Leases freed because they were past grace with no process bound
    /// for `UNBINDABLE_AFTER` grace periods: nothing can bind them now
    /// (C2). Reported separately from `dropped`, which had a corpse.
    pub unbindable: Vec<String>,
    /// Leases freed because a hook-admitted agent's lease lapsed past
    /// grace: there is no pid behind it to find dead or alive, so this
    /// is reported apart from `dropped` (a process found dead) and
    /// `unbindable` (a pid-bind that never arrived) — a lapsed lease
    /// says a hook stopped reporting, neither of the others' story.
    pub expired: Vec<String>,
    /// Bound processes of cancelled dispatches that the caller should
    /// signal, and with what; each dispatch appears at most twice in its
    /// life — once to terminate, once to kill.
    pub to_signal: Vec<PendingSignal>,
    /// Dispatches freed by [`UNCLAIMED_GRACE`]: admitted from the queue,
    /// never claimed, abandoned. Reported apart from `dropped` (a bound
    /// process found dead), `unbindable` (a pid-bind that never arrived)
    /// and `expired` (a hook-admitted lease that lapsed) — none of those
    /// stories fit an entry nothing was ever bound to at all.
    pub unclaimed_reaped: Vec<String>,
}

/// What `bind` did. A bind is the one moment the coordinator can check
/// that the PID a client claims is a process that exists (C6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BindOutcome {
    Bound,
    /// No such dispatch: nothing was bound.
    UnknownDispatch,
    /// The PID is not a live process. Binding it would make the lease
    /// reconcilable against a process that never existed, or worse,
    /// against whatever the OS gives that number next.
    PidNotAlive,
    /// A lease was offered for a dispatch already bound to a live
    /// process. Refused rather than applied: the pid is what
    /// cancellation signals and what reconciliation checks, and a lease
    /// carries neither, so overwriting one with the other would leave a
    /// real process that nothing can signal and nothing will notice
    /// dying. One dispatch is bound by pid or by lease, and which it is
    /// does not change under it.
    AlreadyBoundToProcess,
}

impl BindOutcome {
    pub fn bound(self) -> bool {
        self == Self::Bound
    }
}

/// What `resume` did for a parent whose children finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResumeOutcome {
    Resumed,
    UnknownDispatch,
    /// Resuming would take the class more than `max_over_admitted` seats
    /// beyond its cap. The parent stays waiting and polls again; the
    /// alternative — granting every resume — is how a cap becomes
    /// advisory under enough nesting (C8).
    OverAdmitted {
        over: u32,
        max: u32,
    },
}

impl ResumeOutcome {
    pub fn resumed(self) -> bool {
        self == Self::Resumed
    }
}

/// What `mark_waiting` did. A seat is given back on a claim the
/// coordinator can at least partly check, and never on a bare word (C8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitOutcome {
    Waiting,
    UnknownDispatch,
    /// Nothing is bound, or the bound process is gone: it is not
    /// waiting, it is over.
    NoLiveProcess,
    /// The dispatch has already reached an end — its seat is back, or
    /// its usage has settled — so there is nothing to relinquish.
    Ended,
}

impl WaitOutcome {
    pub fn waiting(self) -> bool {
        self == Self::Waiting
    }
}

/// What a lifecycle call — `release`, `settle`, `acknowledge_cancel`,
/// `finish_run` — did. Either it applied to the subject it named, or the
/// coordinator has no such subject; there is no partial application, and
/// duplicate lifecycle events are harmless (SPEC §23).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleOutcome {
    Applied,
    /// No such dispatch or run. Worth knowing: after a coordinator
    /// re-election this is what a worker's own lease looks like.
    Unknown,
}

impl LifecycleOutcome {
    pub fn applied(self) -> bool {
        self == Self::Applied
    }
}

/// What `withdraw` did with a request its caller gave up on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WithdrawOutcome {
    /// Dropped from the queue, or — for an entry drained in while the
    /// caller was polling — freed with nothing admitted and nothing
    /// spent (A14).
    Withdrawn,
    /// The caller already received `Granted` for this ID: its launch may
    /// be in flight, so abandoning the reservation would leave a worker
    /// running against nothing.
    Claimed,
    UnknownDispatch,
}

/// What `settle_by_agent` did with the end of an agent's life.
///
/// A `SubagentStop` names an agent, never a tool call, so the dispatch
/// it ends can only be found through a binding made earlier — the
/// `PostToolUse` that reported which agent the spawn launched (SPEC §23).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum AgentSettleOutcome {
    /// The dispatch bound to this agent was settled and its seat given
    /// back.
    Settled { dispatch_id: String },
    /// Nothing was bound to this agent. Not an error, and ordinary: an
    /// agent spawned before the hook was wired, or while the coordinator
    /// was down, ends like any other. So does an agent whose own
    /// `PostToolUse` has not arrived yet — a synchronous spawn's
    /// `SubagentStop` precedes it — which is why the stop is remembered,
    /// and a later bind of the same agent finishes the dispatch at once.
    NothingBound,
    /// The agent is a native dispatch's (the relais plugin spawned it).
    /// Its end is the plugin's `stop_native`, which carries the answer and
    /// the usage, and the runner settles it with the real spend: a
    /// `SubagentStop` leaves it alone. Settling here would drop the record
    /// before the runner reads the stop, which it reports as a lost
    /// dispatch.
    Native { dispatch_id: String },
}

/// What `acquire_write` did (SPEC §23: one writer per worktree).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum WriteLeaseOutcome {
    Taken,
    /// Somebody else is writing that tree, and is named: the caller must
    /// not launch a second writer into it.
    HeldBy {
        holder: String,
    },
}

impl WriteLeaseOutcome {
    pub fn taken(&self) -> bool {
        matches!(self, Self::Taken)
    }
}

/// What `release_write` did. Only a lease's holder can release it:
/// silently freeing somebody else's is how two writers end up in one
/// worktree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseWriteOutcome {
    Released,
    /// Nobody holds that worktree, or somebody else does.
    NotTheHolder,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR-0010 added `[resources]` to the machine settings and
    /// `limits.total_seconds` to the contract. Both are optional, so a file
    /// written before them parses to the same values and is written back
    /// without them.
    #[test]
    fn the_heavy_lease_fields_are_additive_and_unwritten_when_unset() {
        // A check that names neither field serializes exactly as before,
        // so no authority hash moves.
        let plain: greenlift_policy::policy::CommandSpec =
            serde_json::from_str(r#"{"argv":["make","test"]}"#).expect("parses");
        assert_eq!(plain.heavy_weight(), 1);
        let written = serde_json::to_string(&plain).expect("serializes");
        assert!(
            !written.contains("weight") && !written.contains("env"),
            "{written}"
        );
        let heavy: greenlift_policy::policy::CommandSpec = serde_json::from_str(
            r#"{"argv":["make","test"],"weight":2,"env":{"CARGO_BUILD_JOBS":"1"}}"#,
        )
        .expect("parses");
        assert_eq!(heavy.heavy_weight(), 2);
        assert_eq!(
            heavy.env.get("CARGO_BUILD_JOBS").map(String::as_str),
            Some("1")
        );
        // The machine's shared slot directory is absent from a file that
        // never named it, and written back when it did.
        let machine =
            greenlift_policy::policy::MachineSettings::from_toml_str("schema_version = 1\n")
                .expect("parses");
        assert_eq!(machine.resources.shared_host_slots, None);
        assert!(!toml::to_string(&machine)
            .expect("serializes")
            .contains("shared_host_slots"));
        let shared = greenlift_policy::policy::MachineSettings::from_toml_str(
            "schema_version = 1\n[resources]\nshared_host_slots = \"/run/slots\"\n",
        )
        .expect("parses");
        assert!(toml::to_string(&shared)
            .expect("serializes")
            .contains("shared_host_slots = \"/run/slots\""));
        // A request of weight one carries no key on the wire; an older
        // request without the key reads as one.
        let request = serde_json::json!({
            "dispatch_id": "d", "run_id": "r", "session_id": "s", "parent_dispatch": null,
            "depth": 0, "resource": "heavy_local", "reserve_micros": 0,
        });
        let parsed: crate::admission::DispatchRequest =
            serde_json::from_value(request).expect("an older request parses");
        assert_eq!(parsed.weight, 1);
        assert!(!serde_json::to_string(&parsed)
            .expect("serializes")
            .contains("weight"));
    }

    #[test]
    fn a_request_without_a_disk_ask_is_written_without_one_and_an_old_one_parses() {
        let old = serde_json::json!({
            "dispatch_id": "d", "run_id": "r", "session_id": "s",
            "parent_dispatch": null, "depth": 0, "resource": "heavy_local",
            "reserve_micros": 0
        });
        let parsed: crate::admission::DispatchRequest =
            serde_json::from_value(old).expect("an older request parses");
        assert_eq!(parsed.disk, None);
        assert!(!serde_json::to_string(&parsed)
            .expect("serializes")
            .contains("disk"));
        let asked = crate::admission::DispatchRequest {
            disk: Some(greenlift_core::disk::DiskAsk {
                estimate_bytes: 7,
                paths: vec!["/p".into()],
            }),
            ..parsed
        };
        let wire = serde_json::to_string(&asked).expect("serializes");
        let back: crate::admission::DispatchRequest =
            serde_json::from_str(&wire).expect("round trip");
        assert_eq!(back, asked);
    }

    /// `caller_agent_id` is additive and `#[serde(default)]`, deliberately
    /// not a `PROTOCOL_VERSION` bump: an older relais's `DispatchRequest`
    /// has no such key, and `Request`/`DispatchRequest` deny unknown
    /// fields only on the wire enum's OWN variant fields, never inside a
    /// struct they merely embed (`Request`'s `deny_unknown_fields` covers
    /// `RequestAdmission { request: DispatchRequest }`'s one field named
    /// `request`, not `DispatchRequest`'s own fields). So both directions
    /// of a mixed-version pair have to stay wire-compatible with no
    /// version negotiation at all, and this is what proves it rather than
    /// asserting the attribute is present.
    #[test]
    fn a_mixed_version_pair_of_dispatch_requests_stays_wire_compatible() {
        // An older relais's request, serialized before this field existed:
        // no `caller_agent_id` key on the wire at all. A newer daemon still
        // parses it, with the field absent rather than a parse error.
        let older_clients_json = serde_json::json!({
            "dispatch_id": "d1",
            "run_id": "r1",
            "session_id": "s1",
            "parent_dispatch": null,
            "depth": 0,
            "resource": "model_work",
            "reserve_micros": 0,
            "source": "hook_admitted",
        });
        let parsed_by_newer_daemon: DispatchRequest =
            serde_json::from_value(older_clients_json).expect("an older request still parses");
        assert_eq!(parsed_by_newer_daemon.caller_agent_id, None);

        // A newer relais's request, carrying the field. An older daemon's
        // `DispatchRequest` — modelled here as the pre-change shape, since
        // two versions of the real type cannot both be compiled in at
        // once — has no field to put it in, and parses anyway rather than
        // refusing the whole request over one key it does not know.
        let newer_clients_json = serde_json::json!({
            "dispatch_id": "d2",
            "run_id": "r1",
            "session_id": "s1",
            "parent_dispatch": null,
            "depth": 0,
            "resource": "model_work",
            "reserve_micros": 0,
            "source": "hook_admitted",
            "caller_agent_id": "agent-01",
        });
        #[derive(Debug, Deserialize)]
        struct OlderDaemonsDispatchRequest {
            dispatch_id: String,
            run_id: String,
            session_id: String,
            #[serde(default)]
            parent_dispatch: Option<String>,
            depth: u32,
            resource: ResourceClass,
            reserve_micros: i64,
            #[serde(default)]
            source: DispatchSource,
            // No `caller_agent_id` field here at all — the pre-change
            // shape — and no `deny_unknown_fields` either, matching
            // `DispatchRequest`'s own attributes today.
        }
        let parsed_by_older_daemon: OlderDaemonsDispatchRequest =
            serde_json::from_value(newer_clients_json)
                .expect("a newer request's extra field is ignored, not refused");
        // Every field is asserted, not just one: the claim is that the
        // WHOLE pre-change shape still arrives intact beside the key the
        // older daemon does not know, and a field left unread would be a
        // field this test never actually checked.
        assert_eq!(parsed_by_older_daemon.dispatch_id, "d2");
        assert_eq!(parsed_by_older_daemon.run_id, "r1");
        assert_eq!(parsed_by_older_daemon.session_id, "s1");
        assert_eq!(parsed_by_older_daemon.parent_dispatch, None);
        assert_eq!(parsed_by_older_daemon.depth, 0);
        assert_eq!(parsed_by_older_daemon.resource, ResourceClass::ModelWork);
        assert_eq!(parsed_by_older_daemon.reserve_micros, 0);
        assert_eq!(parsed_by_older_daemon.source, DispatchSource::HookAdmitted);
    }
}
