//! Admission control (SPEC §23): the pure state machine the coordinator
//! serves and the runner consults.
//!
//! Separate limits for active remote model work, local heavy commands,
//! indexing and training; global, per-session and per-run caps; fair
//! scheduling with queue aging so one tab cannot starve the others. Managed
//! dispatch reserves capacity and budget atomically before launch, and a
//! retry with the same dispatch ID cannot create duplicate agents. Parents
//! waiting on children relinquish active-execution capacity so all slots
//! cannot be held by waiters.
//!
//! The state machine touches no socket, no clock and no process table:
//! every method takes `now`, and liveness is a callback. That is what makes
//! the §23 concurrency scenarios testable without three real Claude Code
//! tabs. The gate implementations at the end of the file are the boundary
//! that supplies both.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use greenlift_policy::policy::ConcurrencyLimits;

mod native;
mod orphan;
pub use native::{
    AgentStatus, AgentUsage, BindNativeOutcome, BoundOutcome, ClaimOutcome, NativeAnswer,
    NativeAsk, NativeProgress, NativeState, RegisterOutcome, StopNativeOutcome, StoppedOutcome,
    StoppedReport, WorktreeOutcome,
};
pub use orphan::{
    read_journal as read_orphan_journal, released_dispatches as released_orphans, HeldOrphan,
    NoFence, OrphanEffects, OrphanFence, OrphanRegistration, OrphanReport,
};

/// Poll period while waiting on the coordinator: queued for admission, or
/// for a native dispatch to progress.
pub const ADMISSION_POLL: Duration = Duration::from_millis(250);

/// A queued entry older than this jumps the session round-robin (SPEC
/// §23: queue aging). It never jumps a cap.
pub const AGING_AFTER: Duration = Duration::from_secs(30);

/// A lease without a heartbeat for this long gets its process checked
/// before anything is freed. Expiry alone never proves a worker died
/// (SPEC §23).
pub const LEASE_GRACE: Duration = Duration::from_secs(300);

/// A dispatch `drain` admitted from the queue but that nothing has
/// claimed — the caller that queued it was killed mid-wait, or stopped
/// polling for some other reason — is reaped on this grace rather than
/// `LEASE_GRACE`: nothing is bound to it (there is no process, and no
/// hook-admitted lease either), so `LEASE_GRACE`'s reasoning does not
/// apply, and a seat nobody can free for five minutes is exactly what a
/// hook that waits for admission (SPEC §23) introduces if nothing reaps
/// it sooner.
///
/// Necessarily longer than `runner::ADMISSION_POLL` (250 ms), the cadence
/// every caller of this protocol polls at: an ordinary poller sees itself
/// drained and claims it well within this window, so only an abandoned
/// entry is ever still `Unclaimed` when this fires.
pub const UNCLAIMED_GRACE: Duration = Duration::from_secs(5);

/// A registered run that has admitted nothing for this long, and has no
/// dispatch or queued request left, is presumed abandoned — its root
/// runner died without cancelling — and stops holding the daemon open.
/// Deliberately far longer than any verification profile (repo policy's
/// `max_wall_seconds` defaults to 1200 s): a run between dispatches is
/// verifying, and reaping it early is exactly the bug that killed
/// in-flight runs. The proper end of a run is `finish_run`.
pub const RUN_ABANDON_GRACE: Duration = Duration::from_secs(3600);

/// A lease that is past grace and has never had a process bound is kept
/// and re-checked for this many grace periods. After that it is
/// provably unbindable — the launcher died between `Granted` and the
/// bind, or never reached `bind` at all — and its seat is freed.
///
/// The seat is real and the worker is not: nothing can ever arrive to
/// claim it, because a bind only happens in the same call that launched
/// the process. Three killed runs used to take half the seats for the
/// life of the daemon (C2).
pub const UNBINDABLE_AFTER: u32 = 3;

/// How long a cancelled worker has to honour `terminate` before the
/// coordinator escalates to a hard kill. One grace period, once; after
/// the kill nothing more is sent (C5: the old reconcile re-sent SIGTERM
/// to the same PID every 15 s, for ever, with no escalation).
pub const CANCEL_ESCALATE_AFTER: Duration = LEASE_GRACE;

/// How long the coordinator lets a check's process group answer SIGTERM,
/// after its runner died, before it sends SIGKILL (SPEC §23).
pub const GROUP_KILL_AFTER: Duration = Duration::from_secs(10);

/// How many settled dispatch IDs are remembered so a repeat is refused
/// rather than admitted a second time (C8). Bounded and FIFO: a
/// coordinator that runs for days cannot grow this without limit, and
/// forgetting the oldest is what a restart would do anyway.
pub const TERMINAL_MEMORY: usize = 4096;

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
    fn is_agent(self) -> bool {
        self == Self::ModelWork
    }

    /// The cap this class is scheduled against.
    fn cap_group(self) -> CapGroup {
        match self {
            Self::ModelWork => CapGroup::Remote,
            Self::HeavyLocal | Self::Indexing => CapGroup::Local,
            Self::Training => CapGroup::Training,
        }
    }
}

/// Classes that share one machine limit are scheduled as ONE group. A
/// cap is a cap on the group, never on each member separately: heavy
/// local commands and indexing both come out of `max_heavy_commands`,
/// and counting them apart admitted twice the configured number (A3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CapGroup {
    /// Remote model work: `max_active_agents`, and the only group with a
    /// per-session cap.
    Remote,
    /// Local machine load — compilers, test containers, index builds:
    /// `max_heavy_commands`.
    Local,
    /// Training jobs: `max_training_jobs`.
    Training,
}

impl CapGroup {
    /// Every group, for the totals a status snapshot reports.
    const ALL: [CapGroup; 3] = [CapGroup::Remote, CapGroup::Local, CapGroup::Training];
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RunStatus {
    pub session_id: String,
    pub budget_micros: Option<i64>,
    /// Outstanding, unsettled reservations.
    pub reserved_micros: i64,
    /// Settled actual spend, with unknown usage carried at its
    /// reservation as a lower bound.
    pub settled_micros: i64,
    /// Dispatches whose usage settled as unknown: the totals above are a
    /// lower bound, not a figure (SPEC §23).
    pub uncertain_settlements: u32,
    pub admitted_total: u32,
    pub active: u32,
    pub waiting: u32,
    pub queued: u32,
    pub cancelled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct StatusSnapshot {
    pub limits: ConcurrencyLimits,
    pub active_by_class: BTreeMap<String, u32>,
    pub waiting: u32,
    pub queued: u32,
    /// Dispatches whose lease is past grace without a checkable process.
    pub stale_leases: u32,
    pub sessions: Vec<String>,
    pub runs: BTreeMap<String, RunStatus>,
    /// Active seats beyond a cap, from parents that resumed after
    /// waiting: bounded by the number of waiters, by `max_over_admitted`,
    /// and visible.
    pub over_admitted: u32,
    /// Every dispatch with a process bound to it, and how old the
    /// liveness check behind that binding is (A13). Nothing portable
    /// proves a PID still names the process it named at bind time (see
    /// `procs::alive`), so the age of the evidence is what can honestly
    /// be shown — and a signal is only ever sent to a PID that is still
    /// alive now.
    #[serde(default)]
    pub bound_processes: BTreeMap<String, BoundProcess>,
    /// Every dispatch bound to a hook-admitted agent with no process id:
    /// the other kind of binding, held on a lease rather than a checked
    /// pid, and never conflated with `bound_processes` (SPEC §23).
    #[serde(default)]
    pub leased_agents: BTreeMap<String, LeasedAgentBinding>,
    /// Exclusive write leases by worktree path, each naming its holder
    /// (SPEC §23). Root verification waits for the relevant ones to be
    /// gone.
    #[serde(default)]
    pub write_leases: BTreeMap<String, String>,
    /// Live (not yet released) dispatches, by [`DispatchSource::as_str`] —
    /// the count `relais coordinator status`'s enforcement line names for
    /// hook-admitted spawns, since a released dispatch is no longer
    /// holding a seat to be capped at all.
    #[serde(default)]
    pub active_by_source: BTreeMap<String, u32>,
    /// Every dispatch this coordinator has admitted by
    /// [`DispatchSource::as_str`] since this process started, NOT
    /// counting what it re-adopted from the process it replaced: an
    /// adopted dispatch was let through by a coordinator that is gone,
    /// and counting it here would give the managed path a lifetime
    /// reaching back through elections while the hook path — which
    /// writes no ledger row and so is never adopted — restarted at
    /// zero, under one label. Kept
    /// alongside `active_by_source` rather than instead of it, because
    /// "how many were ever let through" and "how many are live right now"
    /// are different questions the enforcement line answers both of.
    #[serde(default)]
    pub admitted_by_source: BTreeMap<String, u32>,
    /// Hook-admitted leases held past `agent_lease_ttl` with no heartbeat
    /// renewing them — not yet reaped by reconcile, but already expired.
    /// Reported apart from `stale_leases`, which also counts a pid
    /// binding past `LEASE_GRACE`: the enforcement line's "seat held from
    /// bind until `SubagentStop` or its lease" claim is about this count
    /// specifically.
    #[serde(default)]
    pub expired_hook_leases: u32,
    /// Live dispatches adopted from a ledger row written before the
    /// migration that added `source`, `parent_dispatch` and `depth`
    /// (SPEC §23): the caps still bind on these, but on a session and a
    /// reservation only — their parent and depth were never recorded and
    /// are enforced as root/zero rather than known. Counted apart so a
    /// person can see how much of what is live rests on a complete
    /// record and how much does not.
    #[serde(default)]
    pub adopted_pre_migration: u32,
}

/// A process bound to a dispatch, and how stale the check that bound it
/// is (C6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundProcess {
    pub pid: u32,
    /// Seconds since this PID was checked alive and recorded. The window
    /// in which the OS could have recycled the number starts there.
    pub bound_for_secs: u64,
}

/// How a fact this crate did not observe directly was arrived at.
///
/// Nothing in a single hook payload joins the tool call that admitted an
/// agent to the agent that then ran (SPEC §23): the spawn carries no
/// `agent_id` and the start carries no `tool_use_id`. A binding built
/// from that join has to say whether the join was unambiguous or chosen
/// among candidates, so a later reader of a seat, a cost or a parentage
/// can tell evidence from a guess rather than trusting a comment to have
/// kept up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "provenance", rename_all = "snake_case")]
pub enum Provenance {
    /// Established without ambiguity: exactly one candidate to join to.
    Known,
    /// Chosen among more than one candidate, on the basis named.
    Inferred { basis: String },
    /// Not established at all.
    Unknown,
}

/// A hook-admitted agent bound to a dispatch with no process id behind
/// it: the hook path never reports one, so there is nothing to check
/// against the process table (C6 does not apply here — there is no
/// process). The binding stands on a lease instead, which lapses at
/// `agent_lease_ttl` rather than being checked, and `provenance` records how
/// sure the join that produced `agent_id` is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeasedAgentBinding {
    pub agent_id: String,
    pub provenance: Provenance,
    /// Seconds since this lease was taken or last renewed by a
    /// heartbeat. Past the coordinator's `agent_lease_ttl` — NOT
    /// `LEASE_GRACE`, which governs a pid binding — it is reported as
    /// expired.
    pub leased_for_secs: u64,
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

/// What a gate can actually enforce, for reports (SPEC §23: observed-only
/// paths are labelled, never claimed as guarantees). The three read as
/// what a person would ask: in-process caps bind inside one process,
/// coordinator caps bind across every tab of this OS user, observed means
/// relais is watching and refusing nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Enforcement {
    /// One process holds the state: caps bind within this process, and
    /// say nothing about a second tab.
    InProcess,
    /// The shared per-user coordinator: caps bind across every tab of
    /// this OS user.
    Coordinator,
    /// Nothing is capping this session at all — no hook wired, or the
    /// coordinator unreachable with `on_coordinator_unreachable =
    /// "carry_on"` in force. The honest answer, not a guess dressed up as
    /// one of the other two.
    #[default]
    Observed,
}

impl Enforcement {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InProcess => "managed (in-process)",
            Self::Coordinator => "managed (coordinator)",
            Self::Observed => "observed only (nothing is capped)",
        }
    }
}

impl std::fmt::Display for Enforcement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The sentence `relais coordinator status` and `relais report` both
/// print, derived from the coordinator's own counts rather than asserted
/// beside them (SPEC §23) — the reason `main.rs` no longer carries this as
/// a string literal nothing computes.
///
/// Names what IS capped for a hook-admitted spawn — agent count per
/// session and per run, the seat held from `PostToolUse` bind until
/// `SubagentStop` or its lease — and what is NOT, just as plainly: depth,
/// because nothing in a single hook payload joins a spawn to the dispatch
/// it descends from, and spend, because the run a hook registers carries
/// no budget and the coordinator only ever refuses on budget for a run
/// that has one.
pub fn enforcement_line(enforcement: Enforcement, snapshot: &StatusSnapshot) -> String {
    let source = DispatchSource::HookAdmitted.as_str();
    let live = snapshot.active_by_source.get(source).copied().unwrap_or(0);
    let admitted = snapshot
        .admitted_by_source
        .get(source)
        .copied()
        .unwrap_or(0);
    // Branching on the enforcement is the whole point: the counts below
    // describe a cap that is in force, and printing them under
    // `Observed` would say "nothing is capped" and then describe the
    // capping in the same breath. A sentence that contradicts itself is
    // worse than the literal this replaced, because it looks computed.
    match enforcement {
        // The variant's own label already says nothing is capped, so
        // this half says only WHY and what that leaves true.
        Enforcement::Observed => format!(
            "enforcement: {enforcement} — either no relais hook is wired into this session's \
             settings.json (`relais install --claude --hooks`), or the coordinator could not \
             be reached and `on_coordinator_unreachable` is `carry_on`. Spawns are seen and \
             recorded, and none of them can be refused ({live} hook-admitted seat(s) still \
             held from before)"
        ),
        Enforcement::InProcess | Enforcement::Coordinator => format!(
            "enforcement: {enforcement} — hook-admitted spawns are capped on agent count per \
             session and per run, the seat held from PostToolUse bind until SubagentStop or \
             its lease ({live} live, {admitted} admitted total, {} expired lease(s) not yet \
             reaped); depth IS enforced through the existing depth check when a spawn's own \
             PreToolUse names a caller (`agent_id`) this coordinator holds a binding for — a \
             top-level spawn names no caller and enforces no depth beyond its self-report, and \
             a caller with no binding (never bound, or its lease lapsed) resolves to no parent \
             and is admitted rather than refused for it; spend is still NOT enforced on this \
             path (the run it registers carries no budget)",
            snapshot.expired_hook_leases,
        ),
    }
}

/// Whether an admission is this coordinator letting something through
/// for the first time, or re-adopting what a previous process already
/// let through after an election.
///
/// Not a bool: the two readings of `false` — "do not count" and "count
/// it twice" — are exactly the confusion this distinguishes. An adopted
/// dispatch was admitted by a process that is gone; counting it again
/// would make `admitted_by_source` mean "since this process started"
/// for the hook path (which writes no ledger row and so is never
/// adopted) and "since some earlier process started" for the managed
/// one, under a single label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AdmissionCount {
    First,
    Readopted,
}

/// Whether an adopted dispatch's parentage, depth and source came off the
/// ledger row as fact, or the row predates the columns that would have
/// recorded them (SPEC §23: a restart's adoption reports what it does
/// not know rather than guessing it).
///
/// Not a bool: a `false` here would read as "this dispatch is untrusted",
/// which is not the claim — a `PreMigration` dispatch is adopted and
/// enforced exactly like any other, only counted apart so a person can
/// tell how much of what is live rests on a genuine record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attribution {
    Recorded,
    PreMigration,
}

/// Where a dispatch is between admission and oblivion.
///
/// The two ends — the seat coming back and the usage settling — arrive
/// in either order and independently, so they are one state with two
/// spellings rather than two booleans: a dispatch that has reached BOTH
/// is removed, which is why "released and settled" has no variant here.
/// Every combination the old eight booleans could spell but never meant
/// (`released && !claimed`, `settled && !released`, `waiting` with no
/// moment) is now unrepresentable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lifecycle {
    /// Admitted — drained from the queue — but no caller has received
    /// `Granted` for it yet. It holds a seat and can still be withdrawn.
    Unclaimed,
    /// A caller holds the grant and the seat.
    Claimed,
    /// Awaiting children, with the seat given back (SPEC §23). A waiting
    /// parent is a claim the coordinator cannot verify — see
    /// `mark_waiting` — so the moment it was made is kept and shown.
    Waiting { since: Instant },
    /// The seat is back; the reservation stands until usage settles.
    SeatFreed,
    /// Usage has settled; the seat is held until the caller frees it.
    UsageSettled,
}

impl Lifecycle {
    /// Does this dispatch occupy a seat in its cap group?
    fn holds_seat(self) -> bool {
        match self {
            Self::Unclaimed | Self::Claimed | Self::UsageSettled => true,
            Self::Waiting { .. } | Self::SeatFreed => false,
        }
    }

    /// Has a caller been told to launch?
    fn claimed(self) -> bool {
        match self {
            Self::Unclaimed => false,
            Self::Claimed | Self::Waiting { .. } | Self::SeatFreed | Self::UsageSettled => true,
        }
    }

    fn waiting(self) -> bool {
        matches!(self, Self::Waiting { .. })
    }

    fn released(self) -> bool {
        matches!(self, Self::SeatFreed)
    }

    fn settled(self) -> bool {
        matches!(self, Self::UsageSettled)
    }
}

/// How far a cancellation has got. The ladder is walked once and only
/// forwards, so `kill_sent && !terminate_sent` — and a cancellation
/// moment on a dispatch nobody cancelled — cannot be spelled (C5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cancellation {
    None,
    /// Cancelled at `since`; nothing has been handed to the caller yet.
    Requested {
        since: Instant,
    },
    /// A `Terminate` was handed over. The escalation grace runs from
    /// `since` — when the cancellation happened, not when the signal
    /// went — so a slow reconcile cannot extend it.
    Terminated {
        since: Instant,
    },
    /// The escalation was handed over. Nothing more will be.
    Killed {
        since: Instant,
    },
}

impl Cancellation {
    fn cancelled(self) -> bool {
        !matches!(self, Self::None)
    }
}

/// What the coordinator knows about a dispatch's process — or, for a
/// hook-admitted agent, the fact that there is no process to know about.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Binding {
    /// No process bound. `rounds` counts consecutive reconciles that
    /// found the lease past grace with nothing to check (C2).
    Unbound { rounds: u32 },
    /// A PID that was a live process when it was bound. The window in
    /// which the OS could have recycled the number starts at `at`, and
    /// nothing portable closes it (see `procs::alive`).
    Bound { pid: u32, at: Instant },
    /// A hook-admitted agent: the hook path reports an `agent_id` and
    /// never a pid, so there is no process table to check this against.
    /// The lease lapses at `agent_lease_ttl` instead of being checked, and
    /// `provenance` is how sure the join that produced `agent_id` is.
    Leased {
        agent_id: String,
        provenance: Provenance,
        since: Instant,
    },
}

impl Binding {
    fn pid(&self) -> Option<u32> {
        match self {
            Self::Unbound { .. } | Self::Leased { .. } => None,
            Self::Bound { pid, .. } => Some(*pid),
        }
    }
}

/// Where a dispatch sits in its run's agent tree.
///
/// `Option<Option<(String, bool)>>` said the same thing and no caller
/// could read it: three states spelled as two nested `Option`s and a
/// flag (`types.variants-as-unions`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parentage {
    /// It named no parent: the run's first agent.
    Root,
    /// It named a parent this coordinator holds, so the depth and the
    /// budget it inherits are evidence.
    Known { parent: String },
    /// It named a parent this coordinator has never seen — an adopted
    /// orphan, or a parent that settled before the child bound. The
    /// depth it claims cannot be checked against anything.
    Unrecognised { parent: String },
}

#[derive(Debug, Clone)]
struct Dispatch {
    session_id: String,
    run_id: String,
    parent: Option<String>,
    parent_known: bool,
    depth: u32,
    class: ResourceClass,
    reserved: i64,
    lifecycle: Lifecycle,
    binding: Binding,
    cancellation: Cancellation,
    agent_id: Option<String>,
    /// The raw `DispatchRequest::caller_agent_id` this dispatch was
    /// admitted with, kept even when it did not resolve to `parent`: a
    /// dispatch with `parent: None` and this `Some` named a caller the
    /// coordinator held no binding for, which is missing knowledge, not
    /// the same fact as a dispatch that named no caller at all.
    caller_agent_id: Option<String>,
    last_heartbeat: Instant,
    source: DispatchSource,
    attribution: Attribution,
    /// Tokens held in the cap group (SPEC §23).
    weight: u32,
    /// The check's process group, once its runner reported it (SPEC §23):
    /// the lease then lasts as long as a member of the group runs.
    group: Option<GroupHold>,
    /// The disk this lease set aside while it runs (SPEC §23).
    disk: Option<DiskHold>,
}

/// The estimate a running lease reserves, and the devices it reserves it on.
#[derive(Debug, Clone)]
struct DiskHold {
    estimate: u64,
    volumes: Vec<u64>,
}

/// A heavy lease tied to a process group. The runner that owns the group
/// is `runner`; when it dies the coordinator stops the group, and the
/// tokens come back only once no member is left.
///
/// Both processes are identified by pid AND start time, recorded when the
/// group was bound: a pid the OS has since given to another process is not
/// the runner and not the group's leader, so it is never waited for and
/// never signalled.
#[derive(Debug, Clone)]
struct GroupHold {
    runner: u32,
    runner_started: Option<String>,
    pgid: u32,
    leader_started: Option<String>,
    ladder: GroupLadder,
    /// The runner gave the lease back while the group still ran: the
    /// tokens stay until the sweep sees the group gone.
    finished: bool,
}

/// A group binding as the coordinator persists it, so a restart does not
/// lose the hold (SPEC §23).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupBinding {
    pub dispatch_id: String,
    pub run_id: String,
    pub session_id: String,
    pub runner: u32,
    pub runner_started: Option<String>,
    pub pgid: u32,
    pub leader_started: Option<String>,
    pub tokens: u32,
}

/// A change to the persisted group bindings, in the order it happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupChange {
    Bound(GroupBinding),
    Removed(String),
}

/// How far the coordinator has got in stopping an orphaned group.
#[derive(Debug, Clone, Copy)]
enum GroupLadder {
    /// The runner is alive, or the group has not been asked to stop.
    Holding,
    Terminated {
        since: Instant,
    },
    Killed,
}

/// A signal for a whole process group, handed to the caller to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupSignal {
    pub dispatch_id: String,
    pub pgid: u32,
    /// The leader's start time recorded at the bind, checked again at the
    /// moment of sending.
    pub leader_started: Option<String>,
    pub signal: Signal,
}

/// What a group sweep decided.
#[derive(Debug, Default)]
pub struct GroupReport {
    /// Groups to stop: SIGTERM first, SIGKILL once [`GROUP_KILL_AFTER`]
    /// has passed.
    pub to_signal: Vec<GroupSignal>,
    /// Leases whose group is gone: the tokens are back.
    pub released: Vec<String>,
    /// What the sweep wants said: a hold released because its recorded
    /// process is no longer the one that ran, for instance.
    pub warnings: Vec<String>,
}

/// One worktree's exclusive write lease (SPEC §23: "concurrent writers
/// need separate worktrees or explicitly non-overlapping write leases;
/// scope checks alone are not filesystem isolation").
#[derive(Debug, Clone, PartialEq, Eq)]
struct WriteLease {
    holder: String,
    since: Instant,
}

#[derive(Debug, Clone)]
struct Run {
    session_id: String,
    budget: Option<i64>,
    settled: i64,
    uncertain: u32,
    admitted_total: u32,
    max_agents: Option<u32>,
    max_depth: Option<u32>,
    cancelled: bool,
    /// The run reached an end state — cancelled, or reported finished by
    /// its root runner. Only a terminal run lets the daemon idle-exit; a
    /// registered, non-terminal run with no dispatch in flight is a run
    /// between dispatches (verifying), not an idle coordinator.
    terminal: bool,
    /// Last registration, admission or settlement for this run. The
    /// backstop for a root runner that died without cancelling.
    last_activity: Instant,
}

#[derive(Debug, Clone)]
struct Session {
    last_served: Option<Instant>,
}

#[derive(Debug, Clone)]
struct Queued {
    request: DispatchRequest,
    enqueued_at: Instant,
}

/// The whole admission state for one coordinator. Single-threaded by
/// construction; the coordinator wraps it in a mutex.
#[derive(Debug)]
pub struct AdmissionState {
    limits: ConcurrencyLimits,
    sessions: BTreeMap<String, Session>,
    runs: BTreeMap<String, Run>,
    dispatches: BTreeMap<String, Dispatch>,
    queue: Vec<Queued>,
    /// Dispatch IDs that reached a terminal state, newest last, capped
    /// at `TERMINAL_MEMORY`. Kept as a queue for the eviction order and
    /// a set for the lookup; the two always hold the same IDs.
    finished_order: VecDeque<String>,
    finished: BTreeSet<String>,
    /// Exclusive write leases by worktree path (SPEC §23).
    write_leases: BTreeMap<String, WriteLease>,
    /// Ceiling on seats held beyond a class cap by resumed parents.
    max_over_admitted: Option<u32>,
    /// How long a hook-admitted agent's lease is held before it lapses.
    agent_lease_ttl: Duration,
    /// Agents whose end (`settle_by_agent`) arrived before anything was
    /// bound to them, keyed by `(session_id, agent_id)`, newest last and
    /// capped at `TERMINAL_MEMORY` like `finished`. A synchronous spawn's
    /// `SubagentStop` precedes the `PostToolUse` that binds it, so the
    /// bind has to be able to find out that its agent is already over.
    stopped_order: VecDeque<(String, String)>,
    stopped: BTreeSet<(String, String)>,
    /// Every dispatch ever admitted, by source, for as long as this
    /// process runs — kept apart from `dispatches` because a released and
    /// settled dispatch is removed from that map, and the enforcement
    /// line's "admitted total" would otherwise forget it existed.
    admitted_by_source: BTreeMap<DispatchSource, u32>,
    /// The native dispatches relais asked the parent session to run
    /// (`native.rs`), each keyed by a dispatch above.
    native: native::NativeRegistry,
    /// When each Training lease holder took it (RFC 3339 from the holder),
    /// keyed by dispatch. Read only to name a holder; entries whose
    /// dispatch is gone are dropped on the next lookup.
    training_started: BTreeMap<String, String>,
    /// Changes to the persisted group bindings not yet written; the
    /// coordinator takes them after each request and each sweep.
    group_journal: Vec<GroupChange>,
    /// How many changes were ever journalled: the position just past the
    /// last one, which a request compares before and after to know
    /// whether it has a write to wait for.
    group_journal_end: u64,
    /// Whether a group recorded with this leader start time still has a
    /// member. Injectable so a test decides what the process table says.
    group_probe: fn(u32, Option<&str>) -> bool,
    /// The disk floor in bytes (zero: none) and how space is measured.
    disk_floor: u64,
    disk_probe: std::sync::Arc<dyn greenlift_core::disk::DiskProbe>,
    /// The last measurement of each path (`None`: it could not be
    /// measured) and when it was taken, so the queue is not re-measured
    /// on every poll. See `volumes_for`.
    disk_measured: BTreeMap<String, (Option<greenlift_core::disk::Volume>, Instant)>,
    /// In-place workers a run lost: held until their stop is seen.
    orphans: orphan::OrphanTable,
    /// How the markers those orphans fence are read and written.
    orphan_fence: std::sync::Arc<dyn OrphanFence>,
    /// Where held orphans are journalled so a restart keeps them; `None`
    /// keeps them in memory only.
    orphan_journal: Option<std::path::PathBuf>,
    /// What each settled agent dispatch booked, not yet handed to the
    /// shared state; `None` (the default) journals nothing, so a state no
    /// coordinator mirrors never grows it.
    spend_journal: Option<Vec<SpendBooked>>,
}

/// One agent dispatch that holds a seat the coordinator mirrors into the
/// shared state (an-t17): a `model_work` dispatch whose lifecycle holds a
/// seat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SharedSeat {
    pub dispatch_id: String,
    /// What the dispatch reserves, in micro-USD, never below zero.
    pub reserve_micros: i64,
    /// A process or an agent lease is bound to it: its work may be running,
    /// so a refused shared seat cannot be taken back from it.
    pub launched: bool,
}

/// What a settle booked for one agent dispatch: the spend reported, or the
/// reservation when usage was unknown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SpendBooked {
    pub dispatch_id: String,
    pub booked_micros: i64,
}

/// How long a measurement of a path's volume is reused before the disk is
/// asked again.
pub const DISK_PROBE_TTL: Duration = Duration::from_secs(1);

/// Default duration a hook-admitted agent's lease is held before it
/// lapses, absent an operator override — this module does not import
/// `policy::HookAdmissionSettings`, so admission takes a plain
/// `Duration` rather than the settings type itself.
///
/// This is a FALLBACK, not the number in force: `coordinator::Coordinator::start`
/// reads `policy::HookAdmissionSettings::binding_lease_secs` from
/// machine.toml and calls `set_agent_lease_ttl` with it before serving,
/// so the setting governs the lease actually in force. This constant
/// only matters for an `AdmissionState` built with `new` and never
/// reconfigured — every test that does not care what the value is, and
/// nothing on the path a real coordinator serves.
pub const DEFAULT_AGENT_LEASE_TTL: Duration = Duration::from_secs(120);

impl AdmissionState {
    pub fn new(limits: ConcurrencyLimits) -> Self {
        Self {
            // A resumed parent may overshoot its class cap; by default no
            // more than one cap's worth of seats over, which keeps the
            // published limit a limit rather than a suggestion.
            max_over_admitted: limits.max_active_agents,
            limits,
            sessions: BTreeMap::new(),
            runs: BTreeMap::new(),
            dispatches: BTreeMap::new(),
            queue: Vec::new(),
            finished_order: VecDeque::new(),
            finished: BTreeSet::new(),
            write_leases: BTreeMap::new(),
            agent_lease_ttl: DEFAULT_AGENT_LEASE_TTL,
            stopped_order: VecDeque::new(),
            stopped: BTreeSet::new(),
            admitted_by_source: BTreeMap::new(),
            native: native::NativeRegistry::default(),
            training_started: BTreeMap::new(),
            group_journal: Vec::new(),
            group_journal_end: 0,
            group_probe: greenlift_core::procs::group_alive,
            disk_floor: 0,
            disk_probe: std::sync::Arc::new(greenlift_core::disk::StatvfsProbe),
            disk_measured: BTreeMap::new(),
            orphans: orphan::OrphanTable::default(),
            orphan_fence: std::sync::Arc::new(NoFence),
            orphan_journal: None,
            spend_journal: None,
        }
    }

    /// Start journalling what agent dispatches settle, for the coordinator
    /// to hand to the shared state ([`Self::take_spend_journal`]).
    pub(crate) fn track_shared_spend(&mut self) {
        self.spend_journal.get_or_insert_with(Vec::new);
    }

    /// The settles journalled since the last call.
    pub(crate) fn take_spend_journal(&mut self) -> Vec<SpendBooked> {
        self.spend_journal
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// The agent dispatches that hold a seat, for the shared state to
    /// mirror. Local classes (heavy, indexing, training) bound this
    /// machine only and are not listed.
    pub(crate) fn shared_seats(&self) -> Vec<SharedSeat> {
        self.dispatches
            .iter()
            .filter(|(_, d)| d.class.is_agent() && d.lifecycle.holds_seat())
            .map(|(id, d)| SharedSeat {
                dispatch_id: id.clone(),
                reserve_micros: d.reserved.max(0),
                launched: !matches!(d.binding, Binding::Unbound { .. }),
            })
            .collect()
    }

    /// Whether `dispatch_id` is still an entry (any lifecycle).
    pub(crate) fn has_dispatch(&self, dispatch_id: &str) -> bool {
        self.dispatches.contains_key(dispatch_id)
    }

    /// The caller was told `Granted` for `dispatch_id`, and the shared
    /// state then refused its seat: turn it back into an unclaimed
    /// admission, which keeps its local seat, stays withdrawable and asks
    /// again at the caller's next poll. Acts only on a claimed dispatch
    /// that nothing is bound to yet; answers whether it did.
    pub(crate) fn unclaim(&mut self, dispatch_id: &str, now: Instant) -> bool {
        let Some(dispatch) = self.dispatches.get_mut(dispatch_id) else {
            return false;
        };
        if dispatch.lifecycle != Lifecycle::Claimed
            || !matches!(dispatch.binding, Binding::Unbound { .. })
        {
            return false;
        }
        dispatch.lifecycle = Lifecycle::Unclaimed;
        // The grace an unclaimed seat is reaped on runs from now.
        dispatch.last_heartbeat = now;
        true
    }

    /// The caller was told `Granted` for `dispatch_id`, and the shared
    /// spend slice cannot cover it: give back everything it took, as a
    /// withdrawal does, without remembering the id as finished. Acts only
    /// on a claimed dispatch nothing is bound to yet; answers whether it
    /// did.
    pub(crate) fn revoke_grant(&mut self, dispatch_id: &str, now: Instant) -> bool {
        let unlaunched = self.dispatches.get(dispatch_id).is_some_and(|dispatch| {
            dispatch.lifecycle == Lifecycle::Claimed
                && matches!(dispatch.binding, Binding::Unbound { .. })
        });
        if unlaunched {
            self.discard_unclaimed(dispatch_id, now);
        }
        unlaunched
    }

    /// Journal held orphans to `path`, and take back those a previous
    /// coordinator left there.
    pub fn adopt_orphans(&mut self, path: std::path::PathBuf, held: Vec<HeldOrphan>) {
        self.orphans.adopt(held);
        self.orphan_journal = Some(path);
    }

    /// Read and write in-place markers through `fence`. A state built
    /// without one knows no marker and refuses every orphan report.
    pub fn set_orphan_fence(&mut self, fence: std::sync::Arc<dyn OrphanFence>) {
        self.orphan_fence = fence;
    }

    /// The in-place workers the coordinator holds a fence for.
    pub fn held_orphans(&self) -> Vec<OrphanReport> {
        self.orphans.held().cloned().collect()
    }

    /// The held orphans and the fence to read their markers with, for a
    /// sweep that reads files with no lock held.
    pub fn orphan_sweep_input(&self) -> (Vec<OrphanReport>, std::sync::Arc<dyn OrphanFence>) {
        (
            self.held_orphans(),
            std::sync::Arc::clone(&self.orphan_fence),
        )
    }

    /// Drop the held orphans whose markers are confirmed. `dispatches` comes
    /// from [`released_orphans`], read with no lock held.
    pub fn release_orphans(&mut self, dispatches: &[String]) {
        self.orphans.release(dispatches);
    }

    /// A run lost the worker of an in-place dispatch: hold it until its
    /// agent's stop is seen. The stop may already have been (remembered for
    /// the agent, or recorded on the dispatch's native state), and then the
    /// confirmation is queued at once. Call before the dispatch settles,
    /// while its native record still exists.
    pub fn report_orphan(&mut self, mut report: OrphanReport) -> OrphanRegistration {
        // Two different refusals: a dispatch this coordinator never knew (a
        // restart mid-run) is not a wrong marker, and saying so would send
        // the operator to the wrong place.
        let Some(dispatch) = self.dispatches.get(&report.dispatch_id) else {
            return OrphanRegistration::Refused {
                reason: format!(
                    "dispatch {} is unknown to this coordinator; the marker {} still fences \
                     the tree",
                    report.dispatch_id,
                    report.marker.display()
                ),
            };
        };
        if !self
            .orphan_fence
            .owns_marker(&report.marker, &dispatch.run_id)
        {
            return OrphanRegistration::Refused {
                reason: format!(
                    "{} is not the in-place marker of the run of dispatch {}",
                    report.marker.display(),
                    report.dispatch_id
                ),
            };
        }
        let (agent, stopped) = self.native_agent_of(&report.dispatch_id);
        if report.agent_id.is_none() && agent.is_some() {
            report.agent_id = agent;
            self.orphans.note_named(report.clone());
        }
        let remembered = report.agent_id.as_deref().is_some_and(|agent| {
            self.stopped
                .contains(&(report.session_id.clone(), agent.to_string()))
        });
        let prior_stop = if stopped || remembered {
            orphan::PriorStop::Seen
        } else {
            orphan::PriorStop::Unseen
        };
        self.orphans.register(report, prior_stop)
    }

    /// The files the orphan table asks to be written. Applied by the caller
    /// once the admission lock is released.
    pub fn take_orphan_effects(&mut self) -> OrphanEffects {
        self.orphans
            .take_effects(self.orphan_journal.as_deref(), &self.orphan_fence)
    }

    /// Hold heavy leases that ask about the disk to `floor` bytes available
    /// on every volume they write. Machine settings own the floor; `new`
    /// has none, so a state built without it never holds a lease for disk.
    pub fn set_disk(
        &mut self,
        floor: u64,
        probe: std::sync::Arc<dyn greenlift_core::disk::DiskProbe>,
    ) {
        self.disk_floor = floor;
        self.disk_probe = probe;
        self.disk_measured.clear();
    }

    /// The volumes of `paths`, one per device in the order first met, as
    /// `greenlift_core::disk::volumes` returns them, but a path measured less than
    /// `DISK_PROBE_TTL` before `now` is not measured again. Probing a path
    /// first drops every entry older than the TTL, which bounds the cache
    /// to the paths asked about within it.
    fn volumes_for(&mut self, paths: &[String], now: Instant) -> Vec<greenlift_core::disk::Volume> {
        let fresh =
            |measured_at: Instant| now.saturating_duration_since(measured_at) < DISK_PROBE_TTL;
        let mut found: Vec<greenlift_core::disk::Volume> = Vec::new();
        for path in paths {
            let cached = self
                .disk_measured
                .get(path)
                .filter(|(_, measured_at)| fresh(*measured_at))
                .map(|(volume, _)| volume.clone());
            let volume = match cached {
                Some(volume) => volume,
                None => {
                    self.disk_measured
                        .retain(|_, (_, measured_at)| fresh(*measured_at));
                    let volume = self.disk_probe.volume_of(std::path::Path::new(path));
                    self.disk_measured
                        .insert(path.clone(), (volume.clone(), now));
                    volume
                }
            };
            if let Some(volume) = volume {
                if !found.iter().any(|seen| seen.id == volume.id) {
                    found.push(volume);
                }
            }
        }
        found
    }

    /// Why the disk holds this request, if it does: a volume it writes
    /// where what is available, less the estimates of the leases running
    /// there, would not stay above the floor plus its own estimate. Each
    /// path's volume is measured at most once a second.
    fn disk_hold(
        &mut self,
        request: &DispatchRequest,
        now: Instant,
    ) -> Option<greenlift_core::disk::Shortfall> {
        let ask = request.disk.as_ref()?;
        if self.disk_floor == 0 {
            return None;
        }
        let volumes = self.volumes_for(&ask.paths, now);
        greenlift_core::disk::shortfall(
            &volumes,
            |id| self.reserved_on(id),
            self.disk_floor,
            ask.estimate_bytes,
        )
    }

    /// The sum of the estimates of the leases that hold a seat and write
    /// to volume `id`.
    fn reserved_on(&self, id: u64) -> u64 {
        self.dispatches
            .values()
            .filter(|dispatch| dispatch.lifecycle.holds_seat())
            .filter_map(|dispatch| dispatch.disk.as_ref())
            .filter(|hold| hold.volumes.contains(&id))
            .fold(0u64, |sum, hold| sum.saturating_add(hold.estimate))
    }

    /// What a queued or held request is told: the disk when tokens are
    /// free and the disk is what holds it, else its place in the queue.
    fn waiting(&mut self, request: &DispatchRequest, position: usize, now: Instant) -> Decision {
        let tokens_free = self
            .group_cap(request.resource.cap_group())
            .is_none_or(|cap| {
                self.active_count(request.resource.cap_group(), None)
                    .saturating_add(request.weight.max(1))
                    <= cap
            });
        match self.disk_hold(request, now) {
            Some(short) if tokens_free => Decision::WaitingForDisk {
                volume: short.volume,
                available: short.available,
                floor: short.floor,
                reserved: short.reserved,
            },
            _ => Decision::Queued { position },
        }
    }

    /// Replace the question "does this group still have a member".
    pub fn set_group_probe(&mut self, probe: fn(u32, Option<&str>) -> bool) {
        self.group_probe = probe;
    }

    /// The changes to the persisted group bindings since the last call,
    /// and the journal position just past the last of them.
    pub fn take_group_journal(&mut self) -> (Vec<GroupChange>, u64) {
        (
            std::mem::take(&mut self.group_journal),
            self.group_journal_end,
        )
    }

    /// The journal position just past the last change ever journalled.
    pub fn group_journal_end(&self) -> u64 {
        self.group_journal_end
    }

    fn journal_group(&mut self, change: GroupChange) {
        self.group_journal.push(change);
        self.group_journal_end += 1;
    }

    pub fn limits(&self) -> &ConcurrencyLimits {
        &self.limits
    }

    /// Configure the over-admission ceiling. `None` = no ceiling (the
    /// pre-C8 behaviour: every resume is granted). Machine settings own
    /// this; `new` defaults it to `max_active_agents`.
    pub fn set_max_over_admitted(&mut self, max: Option<u32>) {
        self.max_over_admitted = max;
    }

    pub fn max_over_admitted(&self) -> Option<u32> {
        self.max_over_admitted
    }

    /// Configure how long a hook-admitted agent's lease is held before
    /// it lapses. Machine settings own this
    /// (`policy::HookAdmissionSettings::binding_lease_secs`); `new`
    /// defaults it to `DEFAULT_AGENT_LEASE_TTL`.
    pub fn set_agent_lease_ttl(&mut self, ttl: Duration) {
        self.agent_lease_ttl = ttl;
    }

    pub fn agent_lease_ttl(&self) -> Duration {
        self.agent_lease_ttl
    }

    /// Idempotent (SPEC §23: joins/resumes register idempotently).
    pub fn register_session(&mut self, session_id: &str) {
        self.sessions
            .entry(session_id.to_string())
            .or_insert(Session { last_served: None });
    }

    /// Idempotent; a repeat can only narrow limits and budget. Takes the
    /// clock like every other mutator: the abandonment backstop is timed
    /// from `last_activity`, and a state machine that reads the clock
    /// itself cannot have that backstop tested (A10).
    pub fn register_run(&mut self, registration: &RunRegistration, now: Instant) {
        self.register_session(&registration.session_id);
        match self.runs.get_mut(&registration.run_id) {
            Some(run) => {
                run.budget = min_opt_i64(run.budget, registration.budget_micros);
                run.max_agents = min_opt(run.max_agents, registration.max_agents);
                run.max_depth = min_opt(run.max_depth, registration.max_depth);
                // A resumed run is live again, whatever it was before.
                run.terminal = false;
                run.last_activity = now;
            }
            None => {
                self.runs.insert(
                    registration.run_id.clone(),
                    Run {
                        session_id: registration.session_id.clone(),
                        budget: registration.budget_micros,
                        settled: 0,
                        uncertain: 0,
                        admitted_total: 0,
                        max_agents: registration.max_agents,
                        max_depth: registration.max_depth,
                        cancelled: false,
                        terminal: false,
                        last_activity: now,
                    },
                );
            }
        }
    }

    /// Reserve capacity and budget atomically, or queue, or refuse. The
    /// first call that finds the dispatch admitted returns `Granted`
    /// exactly once, whether it was admitted directly or drained from
    /// the queue; every later call returns `AlreadyAdmitted`.
    ///
    /// Resolves `request.caller_agent_id` into `parent_dispatch` before
    /// anything else runs, so every hard limit below it — in particular
    /// the depth check in [`Self::check_hard_limits`], which reads
    /// `parent_dispatch` through [`Self::effective_depth`] — sees the
    /// resolved parent rather than the self-report. No second depth
    /// calculation exists anywhere else: resolving here and once is what
    /// keeps `effective_depth` the only place depth is derived from a
    /// parent.
    pub fn request(&mut self, request: &DispatchRequest, now: Instant) -> Decision {
        let resolved = self.resolve_caller(request);
        let request = &resolved;
        // Idempotency does not end at settlement (C8): a dispatch ID that
        // already ran is refused, not re-admitted. `AlreadyAdmitted` is
        // the answer while the entry lives; once it is gone, the entry
        // cannot say so, and the terminal set does.
        if self.finished.contains(&request.dispatch_id) {
            return Decision::Refused {
                code: Refusal::AlreadyFinished,
                detail: format!(
                    "dispatch {} already ran and settled; re-admitting it would launch a second \
                     agent for finished work (the last {} settled IDs are remembered)",
                    request.dispatch_id, TERMINAL_MEMORY
                ),
            };
        }
        if let Some(existing) = self.dispatches.get(&request.dispatch_id) {
            if existing.lifecycle.claimed() {
                return Decision::AlreadyAdmitted;
            }
            // Drained from the queue while the caller was polling. The
            // hard limits were checked when it queued and are NOT
            // re-checked here, so cancellation has to be (A4): between
            // the drain and this poll the run can have been cancelled,
            // and handing out `Granted` would launch a worker for a run
            // that is over.
            let run_cancelled = self
                .runs
                .get(&existing.run_id)
                .is_some_and(|run| run.cancelled);
            if run_cancelled || existing.cancellation.cancelled() {
                // It was never claimed, so nothing can be in flight: give
                // the seat and the reservation back now rather than
                // waiting out lease grace on a worker that never existed.
                self.discard_unclaimed(&request.dispatch_id, now);
                return Decision::Refused {
                    code: Refusal::RunCancelled,
                    detail: format!(
                        "dispatch {} was cancelled while it waited for a seat; nothing is launched",
                        request.dispatch_id
                    ),
                };
            }
            if let Some(existing) = self.dispatches.get_mut(&request.dispatch_id) {
                existing.lifecycle = Lifecycle::Claimed;
            }
            return Decision::Granted;
        }
        if let Some(position) = self
            .queue
            .iter()
            .position(|queued| queued.request.dispatch_id == request.dispatch_id)
        {
            // Still queued: try to drain (a slot may have opened), then
            // answer with the current position.
            self.drain(now);
            if self.dispatches.contains_key(&request.dispatch_id) {
                return self.request(request, now);
            }
            let position = self
                .queue
                .iter()
                .position(|queued| queued.request.dispatch_id == request.dispatch_id)
                .unwrap_or(position)
                + 1;
            return self.waiting(request, position, now);
        }
        if let Some(refusal) = self.check_hard_limits(request) {
            return refusal;
        }
        self.register_session(&request.session_id);
        if self.admissible(request, now) {
            self.admit(
                request.clone(),
                now,
                Lifecycle::Claimed,
                AdmissionCount::First,
                Attribution::Recorded,
            );
            return Decision::Granted;
        }
        self.queue.push(Queued {
            request: request.clone(),
            enqueued_at: now,
        });
        self.waiting(request, self.queue.len(), now)
    }

    /// Ask for the Training lease WITHOUT queueing (SPEC §17): granted, or
    /// refused at once with the reason.
    ///
    /// Three things decide, in this order:
    /// 1. A holder whose process is provably gone is released first, so a
    ///    crashed cycle's lease expires by pid liveness here, not only at
    ///    the next reconcile.
    /// 2. A full Training group is `Busy`, naming the holder.
    /// 3. With `training_when_idle`, any live agent of ANOTHER session is
    ///    `NotIdle`: the calling session's own agents do not count. An
    ///    agent whose bound process is dead, or whose lease has lapsed, is
    ///    not live.
    ///
    /// On a grant the caller's `pid` is bound to the seat, so reconcile
    /// frees it if the caller dies.
    pub fn request_training(
        &mut self,
        request: &DispatchRequest,
        pid: u32,
        started_at: &str,
        now: Instant,
        alive: &dyn Fn(u32) -> bool,
    ) -> TrainingDecision {
        let request = self.resolve_caller(request);
        if self.finished.contains(&request.dispatch_id) {
            return TrainingDecision::Refused {
                code: Refusal::AlreadyFinished,
                detail: format!("dispatch {} already ran and settled", request.dispatch_id),
            };
        }
        if request.resource != ResourceClass::Training {
            return TrainingDecision::Refused {
                code: Refusal::UnknownRun,
                detail: format!(
                    "a training lease is asked for with the training class, not {}",
                    request.resource.as_str()
                ),
            };
        }
        if self.dispatches.contains_key(&request.dispatch_id) {
            // The caller asking again for the seat it already holds.
            return TrainingDecision::Granted;
        }
        if let Some(Decision::Refused { code, detail }) = self.check_hard_limits(&request) {
            return TrainingDecision::Refused { code, detail };
        }
        self.release_dead_training_holders(now, alive);
        self.register_session(&request.session_id);
        if !self.admissible(&request, now) {
            return TrainingDecision::Busy {
                holder: self.training_holder(),
            };
        }
        if self.limits.training_when_idle {
            let agents = self.live_agents_outside(&request.session_id, now, alive);
            if agents > 0 {
                return TrainingDecision::NotIdle { agents };
            }
        }
        let dispatch_id = request.dispatch_id.clone();
        self.admit(
            request,
            now,
            Lifecycle::Claimed,
            AdmissionCount::First,
            Attribution::Recorded,
        );
        self.bind_checked(&dispatch_id, None, Some(pid), now);
        self.training_started
            .insert(dispatch_id, started_at.to_string());
        TrainingDecision::Granted
    }

    /// The caller is done training: its seat and run go, settled at zero
    /// (a lease reserves no money).
    pub fn end_training(&mut self, dispatch_id: &str, run_id: &str, now: Instant) {
        self.settle(dispatch_id, Some(0), now);
        self.release(dispatch_id, now);
        self.finish_run(run_id);
        self.training_started.remove(dispatch_id);
    }

    /// Free every Training seat whose bound process is not alive.
    fn release_dead_training_holders(&mut self, now: Instant, alive: &dyn Fn(u32) -> bool) {
        let dead: Vec<String> = self
            .dispatches
            .iter()
            .filter(|(_, dispatch)| {
                dispatch.class == ResourceClass::Training
                    && dispatch.lifecycle.holds_seat()
                    && matches!(dispatch.binding, Binding::Bound { pid, .. } if !alive(pid))
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in dead {
            self.settle(&id, None, now);
            self.release(&id, now);
            self.training_started.remove(&id);
        }
    }

    /// The Training seat holder, if one holds it.
    fn training_holder(&mut self) -> Option<TrainingHolder> {
        self.training_started
            .retain(|id, _| self.dispatches.contains_key(id));
        self.dispatches
            .iter()
            .find(|(_, dispatch)| {
                dispatch.class == ResourceClass::Training && dispatch.lifecycle.holds_seat()
            })
            .map(|(id, dispatch)| TrainingHolder {
                pid: dispatch.binding.pid(),
                started_at: self.training_started.get(id).cloned().unwrap_or_default(),
            })
    }

    /// Agents (remote model work) holding a live seat for any session but
    /// `session`. Live: a bound process that answers, or a lease or
    /// unbound seat still inside its grace.
    fn live_agents_outside(&self, session: &str, now: Instant, alive: &dyn Fn(u32) -> bool) -> u32 {
        self.dispatches
            .values()
            .filter(|dispatch| {
                dispatch.class.cap_group() == CapGroup::Remote
                    && dispatch.lifecycle.holds_seat()
                    && dispatch.session_id != session
                    && match &dispatch.binding {
                        Binding::Bound { pid, .. } => alive(*pid),
                        other => !Self::lease_is_stale(
                            other,
                            now.saturating_duration_since(dispatch.last_heartbeat),
                            self.agent_lease_ttl,
                        ),
                    }
            })
            .count() as u32
    }

    /// Limits that never queue: an unknown run, depth, the run's
    /// aggregate agent cap, and the money budget.
    fn check_hard_limits(&self, request: &DispatchRequest) -> Option<Decision> {
        let Some(run) = self.runs.get(&request.run_id) else {
            return Some(Decision::Refused {
                code: Refusal::UnknownRun,
                detail: format!(
                    "run {} is not registered; the root runner registers before dispatch",
                    request.run_id
                ),
            });
        };
        if run.cancelled {
            return Some(Decision::Refused {
                code: Refusal::RunCancelled,
                detail: format!("run {} was cancelled", request.run_id),
            });
        }
        if request.resource == ResourceClass::HeavyLocal {
            let cap = self.limits.max_heavy_commands;
            if request.weight == 0 || cap.is_some_and(|cap| request.weight > cap) {
                return Some(Decision::Refused {
                    code: Refusal::WeightOutOfRange,
                    detail: format!(
                        "a weight of {} is outside 1..={} (`max_heavy_commands`); it could never be admitted",
                        request.weight,
                        cap.unwrap_or(u32::MAX)
                    ),
                });
            }
        }
        let max_depth = min_opt(run.max_depth, self.limits.max_agent_depth);
        let depth = self.effective_depth(request);
        if max_depth.is_some_and(|max| depth > max) {
            return Some(Decision::Refused {
                code: Refusal::DepthExceeded,
                detail: format!(
                    "depth {} exceeds the effective maximum {}",
                    depth,
                    max_depth.unwrap_or(0)
                ),
            });
        }
        let queued_for_run = self
            .queue
            .iter()
            .filter(|queued| {
                queued.request.run_id == request.run_id && queued.request.resource.is_agent()
            })
            .count() as u32;
        let max_agents = min_opt(run.max_agents, self.limits.max_agents_per_run);
        if request.resource.is_agent()
            && max_agents.is_some_and(|max| run.admitted_total + queued_for_run >= max)
        {
            return Some(Decision::Refused {
                code: Refusal::RunAgentCap,
                detail: format!(
                    "run {} has used its aggregate agent cap ({}); no work package resets it",
                    request.run_id,
                    max_agents.unwrap_or(0)
                ),
            });
        }
        // `reserve_micros` arrives from the socket: a client can send any
        // i64. A negative reservation would credit the run instead of
        // debiting it, so it is refused rather than clamped silently.
        if request.reserve_micros < 0 {
            return Some(Decision::Refused {
                code: Refusal::BudgetExceeded,
                detail: format!(
                    "reserve_micros {} is negative; a reservation debits the run budget and is never below zero",
                    request.reserve_micros
                ),
            });
        }
        if let Some(budget) = run.budget {
            let committed = run
                .settled
                .saturating_add(self.outstanding_reservations(&request.run_id));
            let reserve = request.reserve_micros;
            // Saturating throughout: `i64::MAX` off the wire wraps in
            // release and panics in debug, which poisons the mutex and
            // takes the coordinator down for every later connection.
            if committed.saturating_add(reserve) > budget {
                return Some(Decision::Refused {
                    code: Refusal::BudgetExceeded,
                    detail: format!(
                        "reserving {reserve} on top of {committed} committed exceeds the run budget {budget}"
                    ),
                });
            }
        }
        None
    }

    /// Turn `request.caller_agent_id` into `parent_dispatch`, so
    /// [`Self::effective_depth`] and [`Self::admit`] — which both read
    /// `parent_dispatch` and nothing else — need no separate awareness of
    /// hook-admitted parentage at all.
    ///
    /// An explicit `parent_dispatch` is never overridden: only a request
    /// that named no parent of its own (every hook-admitted request today)
    /// is resolved this way, so a managed dispatch's self-reported
    /// parentage is untouched. A `caller_agent_id` this coordinator holds
    /// no binding for — an agent it never saw bound, or one whose lease
    /// has lapsed and been reaped — resolves to no parent, exactly like a
    /// request with no caller at all: [`Self::effective_depth`] then falls
    /// back to `request.depth` (0, on the hook path) rather than a second
    /// calculation inventing one, and nothing here refuses the request for
    /// it. The clone still carries the original `caller_agent_id`, so
    /// [`Self::admit`] can record on the `Dispatch` that a caller was
    /// named even where it did not resolve — missing knowledge, not a
    /// violation, and not the same fact as a spawn that named no caller.
    fn resolve_caller(&self, request: &DispatchRequest) -> DispatchRequest {
        let mut resolved = request.clone();
        if resolved.parent_dispatch.is_some() {
            return resolved;
        }
        let Some(agent) = request.caller_agent_id.as_deref() else {
            return resolved;
        };
        resolved.parent_dispatch = self.dispatch_bound_to_agent(&request.session_id, agent);
        resolved
    }

    /// The live dispatch this session's agent is bound to, if any — the
    /// same `agent_id` [`Self::bind_agent_lease`] and [`Self::bind_checked`]
    /// record on a `Dispatch` once its `PostToolUse`/adoption names it.
    /// Scoped to the session because an `agent_id` is only ever compared
    /// within the session that reported it.
    fn dispatch_bound_to_agent(&self, session_id: &str, agent_id: &str) -> Option<String> {
        self.dispatches.iter().find_map(|(id, dispatch)| {
            (dispatch.session_id == session_id && dispatch.agent_id.as_deref() == Some(agent_id))
                .then(|| id.clone())
        })
    }

    /// The depth to enforce. `request.depth` is a self-report; when the
    /// named parent is a dispatch this coordinator admitted, its recorded
    /// depth plus one is the fact, and a child claiming 0 under a deep
    /// parent does not reset the cap. With no parent, or a parent this
    /// coordinator never saw, the self-report is all there is.
    fn effective_depth(&self, request: &DispatchRequest) -> u32 {
        request
            .parent_dispatch
            .as_deref()
            .and_then(|parent| self.depth_of(parent))
            .map_or(request.depth, |parent_depth| parent_depth.saturating_add(1))
    }

    fn outstanding_reservations(&self, run_id: &str) -> i64 {
        self.dispatches
            .values()
            .filter(|dispatch| dispatch.run_id == run_id)
            .fold(0i64, |total, dispatch| {
                total.saturating_add(dispatch.reserved)
            })
    }

    /// Seats held in a cap GROUP: every class the cap covers, counted
    /// together. Counting one class at a time let `heavy_local` and
    /// `indexing` each fill `max_heavy_commands` on their own, and the
    /// machine ran twice the configured load (A3).
    fn active_count(&self, group: CapGroup, session: Option<&str>) -> u32 {
        self.dispatches
            .values()
            .filter(|dispatch| {
                dispatch.class.cap_group() == group
                    && dispatch.lifecycle.holds_seat()
                    && session.is_none_or(|session| dispatch.session_id == session)
            })
            .fold(0u32, |tokens, dispatch| {
                tokens.saturating_add(dispatch.weight)
            })
    }

    fn group_cap(&self, group: CapGroup) -> Option<u32> {
        match group {
            CapGroup::Remote => self.limits.max_active_agents,
            CapGroup::Local => self.limits.max_heavy_commands,
            CapGroup::Training => self.limits.max_training_jobs,
        }
    }

    /// Capacity caps only; hard limits were checked before queueing.
    fn admissible(&mut self, request: &DispatchRequest, now: Instant) -> bool {
        let group = request.resource.cap_group();
        if self.group_cap(group).is_some_and(|cap| {
            self.active_count(group, None)
                .saturating_add(request.weight.max(1))
                > cap
        }) {
            return false;
        }
        if self.disk_hold(request, now).is_some() {
            return false;
        }
        if group == CapGroup::Remote {
            if let Some(per_session) = self.limits.max_active_agents_per_session {
                if self.active_count(group, Some(&request.session_id)) >= per_session {
                    return false;
                }
            }
        }
        true
    }

    fn admit(
        &mut self,
        request: DispatchRequest,
        now: Instant,
        lifecycle: Lifecycle,
        count: AdmissionCount,
        attribution: Attribution,
    ) {
        let parent_known = request
            .parent_dispatch
            .as_ref()
            .is_none_or(|parent| self.dispatches.contains_key(parent));
        // Record the derived depth, not the self-report: a grandchild
        // derives from what is recorded here.
        let depth = self.effective_depth(&request);
        let disk = request.disk.as_ref().map(|ask| DiskHold {
            estimate: ask.estimate_bytes,
            volumes: self
                .volumes_for(&ask.paths, now)
                .iter()
                .map(|volume| volume.id)
                .collect(),
        });
        if let Some(run) = self.runs.get_mut(&request.run_id) {
            if request.resource.is_agent() {
                run.admitted_total += 1;
            }
            run.terminal = false;
            run.last_activity = now;
        }
        if let Some(session) = self.sessions.get_mut(&request.session_id) {
            session.last_served = Some(now);
        }
        if count == AdmissionCount::First {
            *self.admitted_by_source.entry(request.source).or_default() += 1;
        }
        self.dispatches.insert(
            request.dispatch_id.clone(),
            Dispatch {
                session_id: request.session_id,
                run_id: request.run_id,
                parent: request.parent_dispatch,
                parent_known,
                depth,
                class: request.resource,
                reserved: request.reserve_micros.max(0),
                lifecycle,
                binding: Binding::Unbound { rounds: 0 },
                cancellation: Cancellation::None,
                agent_id: None,
                caller_agent_id: request.caller_agent_id,
                last_heartbeat: now,
                source: request.source,
                attribution,
                weight: request.weight.max(1),
                group: None,
                disk,
            },
        );
    }

    /// Drop a dispatch that was admitted but never claimed, giving back
    /// everything it took: the seat, the reservation and the agent-tree
    /// slot. Nothing settles and nothing is remembered as finished,
    /// because nothing ran — a withdrawn request that consumed a run's
    /// agent cap for ever was A14.
    fn discard_unclaimed(&mut self, dispatch_id: &str, now: Instant) {
        let Some(dispatch) = self.dispatches.remove(dispatch_id) else {
            return;
        };
        self.native.forget(dispatch_id);
        if let Some(run) = self.runs.get_mut(&dispatch.run_id) {
            if dispatch.class.is_agent() {
                run.admitted_total = run.admitted_total.saturating_sub(1);
            }
            run.last_activity = now;
        }
        self.write_leases
            .retain(|_, lease| lease.holder != dispatch_id);
        self.drain(now);
    }

    /// Fair drain: among admissible queued entries, an aged entry goes
    /// first; otherwise the session served least recently, then queue
    /// order. Caps are never jumped — aging reorders, it does not
    /// over-admit.
    fn drain(&mut self, now: Instant) {
        loop {
            // The queue is set aside while it is judged: judging a request
            // may measure the disk, which needs `&mut self`.
            let queue = std::mem::take(&mut self.queue);
            let mut candidates: Vec<(bool, Option<Instant>, Instant, usize)> = queue
                .iter()
                .enumerate()
                .filter_map(|(index, queued)| {
                    if !self.admissible(&queued.request, now) {
                        return None;
                    }
                    let aged = now.saturating_duration_since(queued.enqueued_at) >= AGING_AFTER;
                    let last_served = self
                        .sessions
                        .get(&queued.request.session_id)
                        .and_then(|session| session.last_served);
                    Some((!aged, last_served, queued.enqueued_at, index))
                })
                .collect();
            self.queue = queue;
            if candidates.is_empty() {
                return;
            }
            candidates.sort();
            let index = candidates[0].3;
            let queued = self.queue.remove(index);
            // Re-check the hard limits at admission time: the budget may
            // have moved while the entry waited.
            if let Some(Decision::Refused { .. }) = self.check_hard_limits(&queued.request) {
                continue;
            }
            self.admit(
                queued.request,
                now,
                Lifecycle::Unclaimed,
                AdmissionCount::First,
                Attribution::Recorded,
            );
        }
    }

    /// Bind the harness agent/session identity and process to the
    /// reservation once the launch happened (SPEC §23).
    ///
    /// The PID arrives over a socket, from a client that is trusted to
    /// name its own child and nothing else. It is checked against the
    /// process table here (C6): binding a PID that is not running would
    /// give the lease a reconciliation target that is either nothing at
    /// all or, once the OS reuses the number, an unrelated process the
    /// coordinator would later terminate as a cancelled worker.
    ///
    /// What this does NOT prove: that the live PID is the client's own
    /// child, or that it is still the same process later in the lease.
    /// Both need a process start time, which has no portable API (see
    /// `procs::alive`). So the moment the check was true is recorded,
    /// reported in `StatusSnapshot::bound_processes` and carried on every
    /// `PendingSignal`: the window cannot be closed, but its age is on
    /// the record rather than implied (A13).
    pub fn bind(
        &mut self,
        dispatch_id: &str,
        agent_id: Option<&str>,
        pid: Option<u32>,
        now: Instant,
        alive: &dyn Fn(u32) -> bool,
    ) -> BindOutcome {
        if !self.dispatches.contains_key(dispatch_id) {
            return BindOutcome::UnknownDispatch;
        }
        if let Some(pid) = pid {
            if !alive(pid) {
                return BindOutcome::PidNotAlive;
            }
        }
        self.bind_checked(dispatch_id, agent_id, pid, now);
        BindOutcome::Bound
    }

    /// The bind itself, for a PID this coordinator already established
    /// is live: adoption from the ledger, which checks liveness before
    /// adopting at all.
    fn bind_checked(
        &mut self,
        dispatch_id: &str,
        agent_id: Option<&str>,
        pid: Option<u32>,
        now: Instant,
    ) -> bool {
        let Some(dispatch) = self.dispatches.get_mut(dispatch_id) else {
            return false;
        };
        if let Some(agent_id) = agent_id {
            dispatch.agent_id = Some(agent_id.to_string());
            // A leased binding carries the agent id too, and the two
            // must not drift: updating only the dispatch's copy left
            // `status().leased_agents[..].agent_id` reporting the old
            // one while everything reading the dispatch saw the new one.
            if let Binding::Leased {
                agent_id: leased, ..
            } = &mut dispatch.binding
            {
                *leased = agent_id.to_string();
            }
        }
        if let Some(pid) = pid {
            dispatch.binding = Binding::Bound { pid, at: now };
        }
        true
    }

    /// Bind a hook-admitted agent to a dispatch with no process id at
    /// all: the hook path reports an `agent_id` and never a pid, so the
    /// pid-checked `bind` above cannot serve it (it refuses a pid that
    /// is not alive, and here there is none to check). The binding
    /// stands on a lease that lapses at `agent_lease_ttl` instead of being
    /// checked against a process table, alongside — not instead of —
    /// the pid-checked kind, and `provenance` travels with it so a later
    /// reader can tell whether the agent this dispatch's seat, cost or
    /// parentage rests on was observed or guessed.
    /// Whether a binding has gone stale, by the one rule both
    /// `reconcile` and `status` ask. A leased agent lapses on its own,
    /// shorter clock (`agent_lease_ttl`, SPEC §23); a pid binding and an
    /// unbound dispatch lapse on `LEASE_GRACE`. The two are different
    /// guarantees — a lease held open versus a pid worth re-checking —
    /// that happen to share a mechanism, which is exactly why restating
    /// the rule in a second place let the two disagree.
    fn lease_is_stale(binding: &Binding, heartbeat_age: Duration, lease_ttl: Duration) -> bool {
        match binding {
            Binding::Leased { .. } => heartbeat_age >= lease_ttl,
            Binding::Bound { .. } | Binding::Unbound { .. } => heartbeat_age >= LEASE_GRACE,
        }
    }

    pub fn bind_agent_lease(
        &mut self,
        dispatch_id: &str,
        agent_id: &str,
        provenance: Provenance,
        now: Instant,
    ) -> BindOutcome {
        let outcome = self.bind_lease_only(dispatch_id, agent_id, provenance, now);
        if outcome != BindOutcome::Bound {
            return outcome;
        }
        // The agent may already be over: a synchronous spawn's
        // `SubagentStop` arrives before the `PostToolUse` that binds it,
        // and found nothing to settle then. Its end was remembered, so
        // it is applied now rather than left to hold the seat until the
        // lease lapses.
        let key = self
            .dispatches
            .get(dispatch_id)
            .map(|dispatch| (dispatch.session_id.clone(), agent_id.to_string()));
        if let Some(key) = key {
            if self.stopped.remove(&key) {
                self.stopped_order.retain(|stopped| stopped != &key);
                self.settle(dispatch_id, None, now);
                self.release(dispatch_id, now);
            }
        }
        BindOutcome::Bound
    }

    /// The binding half of [`Self::bind_agent_lease`]: the lease and the
    /// agent id, with no look at the ends `settle_by_agent` remembered.
    fn bind_lease_only(
        &mut self,
        dispatch_id: &str,
        agent_id: &str,
        provenance: Provenance,
        now: Instant,
    ) -> BindOutcome {
        let Some(dispatch) = self.dispatches.get_mut(dispatch_id) else {
            return BindOutcome::UnknownDispatch;
        };
        // Refused, not overwritten. `bind` already refuses a bad bind by
        // name rather than applying it, and this is the same kind of
        // refusal: a live pid is what `reconcile` checks and what
        // cancellation signals, and a lease carries neither.
        if let Binding::Bound { .. } = dispatch.binding {
            return BindOutcome::AlreadyBoundToProcess;
        }
        dispatch.agent_id = Some(agent_id.to_string());
        dispatch.binding = Binding::Leased {
            agent_id: agent_id.to_string(),
            provenance,
            since: now,
        };
        BindOutcome::Bound
    }

    /// End the dispatch bound to an agent: settle it and give its seat
    /// back, found by the `(session_id, agent_id)` pair a `SubagentStop`
    /// carries rather than by a dispatch id, which that payload has no
    /// way to derive — it names no tool call.
    ///
    /// Nothing bound is not an error (see
    /// [`AgentSettleOutcome::NothingBound`]); the stop is remembered so
    /// that a bind arriving after it ends the dispatch at once.
    pub fn settle_by_agent(
        &mut self,
        session_id: &str,
        agent_id: &str,
        spent_micros: Option<i64>,
        now: Instant,
    ) -> AgentSettleOutcome {
        self.orphans.note_stop(session_id, agent_id);
        let bound = self
            .dispatches
            .iter()
            .find(|(_, dispatch)| {
                dispatch.session_id == session_id && dispatch.agent_id.as_deref() == Some(agent_id)
            })
            .map(|(id, _)| id.clone());
        let Some(dispatch_id) = bound else {
            self.remember_stopped(session_id, agent_id);
            return AgentSettleOutcome::NothingBound;
        };
        if self.is_native_dispatch(&dispatch_id) {
            return AgentSettleOutcome::Native { dispatch_id };
        }
        self.settle(&dispatch_id, spent_micros, now);
        self.release(&dispatch_id, now);
        AgentSettleOutcome::Settled { dispatch_id }
    }

    /// Remember an agent that ended with nothing bound to it, evicting
    /// the oldest past the cap.
    fn remember_stopped(&mut self, session_id: &str, agent_id: &str) {
        let key = (session_id.to_string(), agent_id.to_string());
        if !self.stopped.insert(key.clone()) {
            return;
        }
        self.stopped_order.push_back(key);
        while self.stopped_order.len() > TERMINAL_MEMORY {
            if let Some(oldest) = self.stopped_order.pop_front() {
                self.stopped.remove(&oldest);
            }
        }
    }

    pub fn heartbeat(&mut self, dispatch_id: &str, now: Instant) -> HeartbeatStatus {
        match self.dispatches.get_mut(dispatch_id) {
            Some(dispatch) => {
                dispatch.last_heartbeat = now;
                // Somebody is alive on the other end of this lease, so
                // the unbindable count starts over (C2).
                if let Binding::Unbound { rounds } = &mut dispatch.binding {
                    *rounds = 0;
                }
                let run_cancelled = self
                    .runs
                    .get(&dispatch.run_id)
                    .is_some_and(|run| run.cancelled);
                HeartbeatStatus {
                    known: true,
                    cancelled: dispatch.cancellation.cancelled() || run_cancelled,
                }
            }
            None => HeartbeatStatus {
                known: false,
                cancelled: false,
            },
        }
    }

    /// A parent blocked awaiting its children gives its seat back so the
    /// children can run (SPEC §23: no all-waiters deadlock).
    ///
    /// SPEC §23 relinquishes the seat "where waiting can be reliably
    /// observed". It cannot be, here: no harness reports "this agent is
    /// blocked on a child", and a self-report over a socket is a claim,
    /// not an observation — a client that says "waiting" while it keeps
    /// burning a core gets its seat back for free. What IS checkable is
    /// that the claimant is a real, live, bound process, so that is what
    /// is required (C8): a dispatch with no bound PID, or one whose PID
    /// is gone, cannot mark itself waiting. The moment of the claim is
    /// recorded in `waiting_since` and shown in status, so a "waiting"
    /// parent that never resumes is visible rather than free.
    pub fn mark_waiting(
        &mut self,
        dispatch_id: &str,
        now: Instant,
        alive: &dyn Fn(u32) -> bool,
    ) -> WaitOutcome {
        let Some(dispatch) = self.dispatches.get(dispatch_id) else {
            return WaitOutcome::UnknownDispatch;
        };
        let Some(pid) = dispatch.binding.pid() else {
            return WaitOutcome::NoLiveProcess;
        };
        if !alive(pid) {
            return WaitOutcome::NoLiveProcess;
        }
        // A dispatch that already gave its seat back, or whose seat is
        // gone for good, has nothing to relinquish.
        match dispatch.lifecycle {
            Lifecycle::Unclaimed | Lifecycle::Claimed => {}
            Lifecycle::Waiting { .. } => return WaitOutcome::Waiting,
            Lifecycle::SeatFreed | Lifecycle::UsageSettled => return WaitOutcome::Ended,
        }
        let Some(dispatch) = self.dispatches.get_mut(dispatch_id) else {
            return WaitOutcome::UnknownDispatch;
        };
        dispatch.lifecycle = Lifecycle::Waiting { since: now };
        dispatch.last_heartbeat = now;
        self.drain(now);
        WaitOutcome::Waiting
    }

    /// The waiting parent's children finished: it takes its seat back
    /// immediately, rather than re-queueing behind the work it is
    /// waiting on — which is what would deadlock.
    ///
    /// That overshoots the class cap by design, and the overshoot is
    /// bounded twice over: by the number of waiters, and by
    /// `max_over_admitted` (default: one cap's worth), beyond which the
    /// resume is REFUSED and the parent stays waiting (C8). Status shows
    /// `over_admitted` either way.
    pub fn resume(&mut self, dispatch_id: &str, now: Instant) -> ResumeOutcome {
        let Some(dispatch) = self.dispatches.get(dispatch_id) else {
            return ResumeOutcome::UnknownDispatch;
        };
        if dispatch.lifecycle.waiting() {
            let group = dispatch.class.cap_group();
            let over = self.group_cap(group).map_or(0, |cap| {
                self.active_count(group, None)
                    .saturating_add(1)
                    .saturating_sub(cap)
            });
            if let Some(max) = self.max_over_admitted {
                if over > max {
                    return ResumeOutcome::OverAdmitted { over, max };
                }
            }
        }
        let Some(dispatch) = self.dispatches.get_mut(dispatch_id) else {
            return ResumeOutcome::UnknownDispatch;
        };
        // A dispatch that is not waiting has nothing to take back, and a
        // duplicate resume is harmless (SPEC §23). One that has already
        // ended keeps its end.
        if dispatch.lifecycle.waiting() {
            dispatch.lifecycle = Lifecycle::Claimed;
        }
        dispatch.last_heartbeat = now;
        ResumeOutcome::Resumed
    }

    /// Free the seat. The reservation stays until settled, so a release
    /// before settlement cannot let a sibling spend the same money; the
    /// entry itself goes when both ends have arrived.
    pub fn release(&mut self, dispatch_id: &str, now: Instant) -> LifecycleOutcome {
        let group_alive = self.group_probe;
        let Some(dispatch) = self.dispatches.get_mut(dispatch_id) else {
            return LifecycleOutcome::Unknown;
        };
        // Capacity never returns while descendants run: a lease tied to a
        // group that still has a member keeps its tokens, and the sweep
        // returns them once the group is gone (SPEC §23).
        if let Some(hold) = dispatch.group.as_mut() {
            if group_alive(hold.pgid, hold.leader_started.as_deref()) {
                hold.finished = true;
                return LifecycleOutcome::Applied;
            }
        }
        // Usage already settled: this is the second end, so the entry is
        // over once the seat is back.
        let both_ends = dispatch.lifecycle.settled();
        dispatch.lifecycle = Lifecycle::SeatFreed;
        if both_ends {
            self.forget_settled(dispatch_id);
        }
        self.drain(now);
        LifecycleOutcome::Applied
    }

    /// Settle a reservation with actual spend. `None` = unknown usage:
    /// the reservation stands in as a lower bound and the run is marked
    /// uncertain; never zero (SPEC §23).
    pub fn settle(
        &mut self,
        dispatch_id: &str,
        spent_micros: Option<i64>,
        now: Instant,
    ) -> LifecycleOutcome {
        let Some(dispatch) = self.dispatches.get_mut(dispatch_id) else {
            return LifecycleOutcome::Unknown;
        };
        if dispatch.lifecycle.settled() {
            // Duplicate lifecycle events are harmless (SPEC §23).
            return LifecycleOutcome::Applied;
        }
        // The seat is already back: settling is the second end, so the
        // entry goes once the money is booked.
        let both_ends = dispatch.lifecycle.released();
        dispatch.lifecycle = Lifecycle::UsageSettled;
        let reserved = std::mem::take(&mut dispatch.reserved);
        let run_id = dispatch.run_id.clone();
        if dispatch.class.is_agent() {
            if let Some(journal) = self.spend_journal.as_mut() {
                journal.push(SpendBooked {
                    dispatch_id: dispatch_id.to_string(),
                    booked_micros: spent_micros.unwrap_or(reserved).max(0),
                });
            }
        }
        if let Some(run) = self.runs.get_mut(&run_id) {
            // Saturating: `spent_micros` is reported by the caller and
            // `reserved` came off the wire; a total that wraps would read
            // as a run that has spent nothing.
            match spent_micros {
                Some(spent) => run.settled = run.settled.saturating_add(spent.max(0)),
                None => {
                    run.settled = run.settled.saturating_add(reserved.max(0));
                    run.uncertain += 1;
                }
            }
            run.last_activity = now;
        }
        if both_ends {
            self.forget_settled(dispatch_id);
        }
        self.drain(now);
        LifecycleOutcome::Applied
    }

    /// The caller gave up on a request it never launched: drop it from
    /// the queue, or, if it was drained meanwhile but never claimed,
    /// give back everything it took. A claimed dispatch is not
    /// withdrawable — its launch may be in flight.
    ///
    /// A withdrawn request never ran, so it is not a settlement and not
    /// a finished dispatch ID: it does not consume one of the run's
    /// agent-tree slots, and the same ID may be requested again (A14).
    pub fn withdraw(&mut self, dispatch_id: &str, now: Instant) -> WithdrawOutcome {
        let before = self.queue.len();
        self.queue
            .retain(|queued| queued.request.dispatch_id != dispatch_id);
        if self.queue.len() != before {
            return WithdrawOutcome::Withdrawn;
        }
        match self.dispatches.get(dispatch_id) {
            None => WithdrawOutcome::UnknownDispatch,
            Some(dispatch) if dispatch.lifecycle.claimed() => WithdrawOutcome::Claimed,
            Some(_) => {
                self.discard_unclaimed(dispatch_id, now);
                WithdrawOutcome::Withdrawn
            }
        }
    }

    /// Both ends have arrived: the entry goes, its worktree leases with
    /// it, and its ID is remembered as finished.
    fn forget_settled(&mut self, dispatch_id: &str) {
        if self
            .dispatches
            .remove(dispatch_id)
            .is_some_and(|dispatch| dispatch.group.is_some())
        {
            self.journal_group(GroupChange::Removed(dispatch_id.to_string()));
        }
        self.native.forget(dispatch_id);
        // A worker that is over does not still hold a worktree
        // (SPEC §23: verification waits for write leases to be
        // released, and a lease nobody can release never is).
        self.write_leases
            .retain(|_, lease| lease.holder != dispatch_id);
        self.remember_terminal(dispatch_id);
    }

    /// Remember a settled dispatch ID, evicting the oldest past the cap.
    fn remember_terminal(&mut self, dispatch_id: &str) {
        if !self.finished.insert(dispatch_id.to_string()) {
            return;
        }
        self.finished_order.push_back(dispatch_id.to_string());
        while self.finished_order.len() > TERMINAL_MEMORY {
            if let Some(oldest) = self.finished_order.pop_front() {
                self.finished.remove(&oldest);
            }
        }
    }

    /// Take the exclusive write lease on a worktree for a dispatch
    /// (SPEC §23: "concurrent writers need separate worktrees or
    /// explicitly non-overlapping write leases"). Idempotent for the
    /// holder; false when somebody else holds it.
    ///
    /// The runner takes it for every candidate-writing dispatch after
    /// admission and before the process exists, releases it when the
    /// process has ended, and verification waits for the worktree's
    /// holder to be gone before snapshotting (`RunEngine::wait_for_writers`).
    /// Each writing attempt still gets its own worktree — the lease is
    /// the coordinator-side record that lets a second writer be refused
    /// and a straggler be waited for, across tabs.
    pub fn acquire_write(
        &mut self,
        worktree: &str,
        dispatch_id: &str,
        now: Instant,
    ) -> WriteLeaseOutcome {
        match self.write_leases.get(worktree) {
            Some(lease) if lease.holder == dispatch_id => WriteLeaseOutcome::Taken,
            Some(lease) => WriteLeaseOutcome::HeldBy {
                holder: lease.holder.clone(),
            },
            None => {
                self.write_leases.insert(
                    worktree.to_string(),
                    WriteLease {
                        holder: dispatch_id.to_string(),
                        since: now,
                    },
                );
                WriteLeaseOutcome::Taken
            }
        }
    }

    /// Release a write lease. Only its holder can: another dispatch
    /// asking is a bug or a race, and silently freeing somebody else's
    /// lease is how two writers end up in one worktree.
    pub fn release_write(&mut self, worktree: &str, dispatch_id: &str) -> ReleaseWriteOutcome {
        match self.write_leases.get(worktree) {
            Some(lease) if lease.holder == dispatch_id => {
                self.write_leases.remove(worktree);
                ReleaseWriteOutcome::Released
            }
            Some(_) | None => ReleaseWriteOutcome::NotTheHolder,
        }
    }

    /// How many dispatches are writing this worktree: what root
    /// verification waits to reach zero (SPEC §23).
    pub fn writers_active(&self, worktree: &str) -> u32 {
        u32::from(self.write_leases.contains_key(worktree))
    }

    /// Who holds a worktree's write lease, and since when.
    pub fn write_lease_holder(&self, worktree: &str) -> Option<(&str, Instant)> {
        self.write_leases
            .get(worktree)
            .map(|lease| (lease.holder.as_str(), lease.since))
    }

    fn descendants(&self, root: &str) -> Vec<String> {
        let mut out = vec![root.to_string()];
        let mut index = 0;
        while index < out.len() {
            let current = out[index].clone();
            for (id, dispatch) in &self.dispatches {
                if dispatch.parent.as_deref() == Some(current.as_str()) && !out.contains(id) {
                    out.push(id.clone());
                }
            }
            index += 1;
        }
        out
    }

    /// Cancel one agent subtree: the dispatch, its managed descendants
    /// and their queued requests. Siblings, other runs and other tabs are
    /// untouched. Returns the bound processes to signal.
    pub fn cancel_dispatch(&mut self, dispatch_id: &str, now: Instant) -> Vec<PendingSignal> {
        let subtree = self.descendants(dispatch_id);
        let mut to_signal = Vec::new();
        for id in &subtree {
            if let Some(dispatch) = self.dispatches.get_mut(id) {
                mark_cancelled(dispatch, now);
                if let Some(pending) = hand_over_terminate(id, dispatch) {
                    to_signal.push(pending);
                }
            }
        }
        self.queue.retain(|queued| {
            !subtree.contains(&queued.request.dispatch_id)
                && queued
                    .request
                    .parent_dispatch
                    .as_ref()
                    .is_none_or(|parent| !subtree.contains(parent))
        });
        self.drain(now);
        to_signal
    }

    /// Cancel one run: every dispatch of that run, queued or active. Other
    /// runs in the same session stay operational (SPEC §23).
    pub fn cancel_run(&mut self, run_id: &str, now: Instant) -> Vec<PendingSignal> {
        let mut to_signal = Vec::new();
        if let Some(run) = self.runs.get_mut(run_id) {
            run.cancelled = true;
            run.terminal = true;
        }
        for (id, dispatch) in self.dispatches.iter_mut() {
            if dispatch.run_id == run_id {
                mark_cancelled(dispatch, now);
                if let Some(pending) = hand_over_terminate(id, dispatch) {
                    to_signal.push(pending);
                }
            }
        }
        self.queue.retain(|queued| queued.request.run_id != run_id);
        self.drain(now);
        to_signal
    }

    /// Cancel one session's runs, never another tab's.
    pub fn cancel_session(&mut self, session_id: &str, now: Instant) -> Vec<PendingSignal> {
        let runs: Vec<String> = self
            .runs
            .iter()
            .filter(|(_, run)| run.session_id == session_id)
            .map(|(id, _)| id.clone())
            .collect();
        let mut to_signal = Vec::new();
        for run_id in runs {
            to_signal.extend(self.cancel_run(&run_id, now));
        }
        to_signal
    }

    /// The root runner reports its run over — accepted, failed, blocked,
    /// whatever: no further dispatch is coming. Nothing is signalled and
    /// nothing is cancelled; the run simply stops holding the daemon
    /// open. Returns false for a run this coordinator does not know.
    pub fn finish_run(&mut self, run_id: &str) -> LifecycleOutcome {
        match self.runs.get_mut(run_id) {
            Some(run) => {
                run.terminal = true;
                LifecycleOutcome::Applied
            }
            None => LifecycleOutcome::Unknown,
        }
    }

    /// A cancelled dispatch whose caller acknowledged the cancellation:
    /// freed with unknown usage unless settled.
    pub fn acknowledge_cancel(&mut self, dispatch_id: &str, now: Instant) -> LifecycleOutcome {
        if !self.dispatches.contains_key(dispatch_id) {
            return LifecycleOutcome::Unknown;
        }
        self.settle(dispatch_id, None, now);
        self.release(dispatch_id, now)
    }

    /// Free a dispatch `drain` admitted but that nothing has claimed for
    /// [`UNCLAIMED_GRACE`]: the caller that queued it is gone, so this is
    /// the same as an explicit [`Self::withdraw`] — nothing ran, nothing
    /// settles, and the ID is not remembered as finished (SPEC §23's
    /// A14) — except that nobody asked for it.
    fn reap_unclaimed(&mut self, now: Instant, report: &mut ReconcileReport) {
        let abandoned: Vec<String> = self
            .dispatches
            .iter()
            .filter(|(_, dispatch)| {
                dispatch.lifecycle == Lifecycle::Unclaimed
                    && now.saturating_duration_since(dispatch.last_heartbeat) >= UNCLAIMED_GRACE
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in abandoned {
            self.discard_unclaimed(&id, now);
            report.unclaimed_reaped.push(id);
        }
    }

    /// Lease reconciliation. `alive(pid)` is the process table.
    ///
    /// - A stale lease with a dead bound process is dropped; its
    ///   reservation settles as unknown.
    /// - A stale lease with no process bound is kept and flagged — for
    ///   `UNBINDABLE_AFTER` grace periods. Nothing can bind it after the
    ///   launcher died, so it is then freed and reported `unbindable`
    ///   (C2), instead of holding a seat for the daemon's lifetime.
    /// - A cancelled dispatch with a live process is handed back to be
    ///   signalled: `Terminate` once, `Kill` once a grace period later,
    ///   then nothing (C5). The state machine sends neither.
    pub fn reconcile(&mut self, now: Instant, alive: &dyn Fn(u32) -> bool) -> ReconcileReport {
        let mut report = ReconcileReport::default();
        self.reap_unclaimed(now, &mut report);
        let ids: Vec<String> = self.dispatches.keys().cloned().collect();
        for id in ids {
            // A lease tied to a process group is judged by
            // `reconcile_groups`, not by heartbeats.
            if self.dispatches[&id].group.is_some() {
                continue;
            }
            let (heartbeat_age, binding, cancelled) = {
                let dispatch = &self.dispatches[&id];
                (
                    now.saturating_duration_since(dispatch.last_heartbeat),
                    dispatch.binding.clone(),
                    dispatch.cancellation.cancelled(),
                )
            };
            // A leased agent lapses on its own, shorter clock
            // (`agent_lease_ttl`, SPEC §23) rather than `LEASE_GRACE`:
            // the two are different guarantees (a lease held open versus
            // a pid worth re-checking) that happen to share a mechanism.
            let stale = Self::lease_is_stale(&binding, heartbeat_age, self.agent_lease_ttl);
            if cancelled {
                if let Binding::Bound { pid, at } = binding {
                    if alive(pid) {
                        if let Some(signal) = self.escalate(&id, now) {
                            report.to_signal.push(PendingSignal {
                                dispatch_id: id.clone(),
                                pid,
                                signal,
                                bound_at: at,
                            });
                        }
                    }
                }
            }
            if !stale {
                if let Some(dispatch) = self.dispatches.get_mut(&id) {
                    if let Binding::Unbound { rounds } = &mut dispatch.binding {
                        *rounds = 0;
                    }
                }
                continue;
            }
            match binding {
                Binding::Bound { pid, .. } => {
                    if !alive(pid) {
                        self.settle(&id, None, now);
                        self.release(&id, now);
                        report.dropped.push(id);
                    }
                }
                // The hook path that produced this binding never reports
                // a pid, so there is nothing to check it against — the
                // lease itself, past `agent_lease_ttl`, is the whole story
                // (unlike `Unbound`, there is no launcher that might yet
                // arrive to bind one).
                Binding::Leased { .. } => {
                    self.settle(&id, None, now);
                    self.release(&id, now);
                    report.expired.push(id);
                }
                Binding::Unbound { .. } => {
                    let rounds = match self.dispatches.get_mut(&id) {
                        Some(dispatch) => {
                            let Binding::Unbound { rounds } = &mut dispatch.binding else {
                                continue;
                            };
                            *rounds = rounds.saturating_add(1);
                            *rounds
                        }
                        None => continue,
                    };
                    if rounds >= UNBINDABLE_AFTER {
                        // Past grace, never bound, and a bind only ever
                        // happens in the call that launched the process:
                        // there is no worker to find and none can arrive.
                        self.settle(&id, None, now);
                        self.release(&id, now);
                        report.unbindable.push(id);
                    } else {
                        report.stale.push(id);
                    }
                }
            }
        }
        self.reap_runs(now);
        report
    }

    /// Tie a heavy lease to the process group its runner just spawned
    /// (SPEC §23). From here the lease is no longer judged by heartbeats:
    /// it lasts while the runner lives, and after the runner dies, for as
    /// long as a member of the group runs ([`Self::reconcile_groups`]).
    ///
    /// The group is identified by its leader's pid and start time, and
    /// the runner by its own pair, both read here through `started` and
    /// recorded; every later signal and liveness question compares them.
    pub fn bind_group(
        &mut self,
        dispatch_id: &str,
        runner: u32,
        pgid: u32,
        now: Instant,
        alive: &dyn Fn(u32) -> bool,
        started: &dyn Fn(u32) -> Option<String>,
    ) -> BindOutcome {
        let Some(dispatch) = self.dispatches.get_mut(dispatch_id) else {
            return BindOutcome::UnknownDispatch;
        };
        if pgid <= 1 || !alive(runner) {
            return BindOutcome::PidNotAlive;
        }
        let hold = GroupHold {
            runner,
            runner_started: started(runner),
            pgid,
            leader_started: started(pgid),
            ladder: GroupLadder::Holding,
            finished: false,
        };
        dispatch.last_heartbeat = now;
        let binding = GroupBinding {
            dispatch_id: dispatch_id.to_string(),
            run_id: dispatch.run_id.clone(),
            session_id: dispatch.session_id.clone(),
            runner: hold.runner,
            runner_started: hold.runner_started.clone(),
            pgid: hold.pgid,
            leader_started: hold.leader_started.clone(),
            tokens: dispatch.weight,
        };
        dispatch.group = Some(hold);
        self.journal_group(GroupChange::Bound(binding));
        BindOutcome::Bound
    }

    /// Take back a group binding the previous coordinator persisted: the
    /// hold is as it was, whatever has happened to the processes since;
    /// the next sweep reconciles it.
    pub fn adopt_group(&mut self, binding: &GroupBinding, now: Instant) {
        if self.dispatches.contains_key(&binding.dispatch_id) {
            return;
        }
        self.adopt(
            &DispatchRequest {
                disk: None,
                dispatch_id: binding.dispatch_id.clone(),
                run_id: binding.run_id.clone(),
                session_id: binding.session_id.clone(),
                parent_dispatch: None,
                depth: 0,
                resource: ResourceClass::HeavyLocal,
                reserve_micros: 0,
                source: DispatchSource::NativeRun,
                caller_agent_id: None,
                weight: binding.tokens,
            },
            None,
            None,
            Attribution::Recorded,
            now,
        );
        if let Some(dispatch) = self.dispatches.get_mut(&binding.dispatch_id) {
            dispatch.group = Some(GroupHold {
                runner: binding.runner,
                runner_started: binding.runner_started.clone(),
                pgid: binding.pgid,
                leader_started: binding.leader_started.clone(),
                ladder: GroupLadder::Holding,
                finished: false,
            });
        }
    }

    /// The sweep for leases tied to a process group. A lease whose runner
    /// lives is left alone; the runner gives it back when its check ends.
    /// One whose runner died has its group stopped: SIGTERM, then SIGKILL
    /// after `kill_after`, repeated while the group stays. The tokens are
    /// returned only when the group probe says no member is left, never
    /// while a descendant runs. Both questions are asked of the recorded
    /// identity (pid and start time): a process that is no longer the one
    /// recorded is gone, the tokens return with a warning, and nothing is
    /// signalled.
    pub fn reconcile_groups(
        &mut self,
        now: Instant,
        kill_after: Duration,
        runner_alive: &dyn Fn(u32, Option<&str>) -> bool,
    ) -> GroupReport {
        let group_alive = self.group_probe;
        let mut report = GroupReport::default();
        let held: Vec<(String, GroupHold)> = self
            .dispatches
            .iter()
            .filter_map(|(id, dispatch)| dispatch.group.clone().map(|group| (id.clone(), group)))
            .collect();
        for (id, group) in held {
            let runner_lives = runner_alive(group.runner, group.runner_started.as_deref());
            if runner_lives
                && !group.finished
                && group_alive(group.pgid, group.leader_started.as_deref())
            {
                continue;
            }
            if !group_alive(group.pgid, group.leader_started.as_deref()) {
                // Nothing of the check is left to wait for: the tokens go
                // back whether or not the runner is alive or released. A
                // live runner whose own release failed, or was journalled
                // to a coordinator that restarted, would otherwise hold
                // them for its whole life; its later release is `Unknown`.
                if !runner_lives {
                    report.warnings.push(format!(
                        "lease {id}: runner {} is gone and process group {} is not the one \
                         recorded or has no member left; its tokens are returned and nothing \
                         is signalled",
                        group.runner, group.pgid
                    ));
                }
                self.settle(&id, None, now);
                self.release(&id, now);
                report.released.push(id);
                continue;
            }
            if runner_lives {
                // The check ended and gave the lease back, its runner is
                // still there to kill what it left; the tokens wait.
                continue;
            }
            let (signal, ladder) = match group.ladder {
                GroupLadder::Holding => (Signal::Terminate, GroupLadder::Terminated { since: now }),
                GroupLadder::Terminated { since } => {
                    if now.saturating_duration_since(since) < kill_after {
                        continue;
                    }
                    (Signal::Kill, GroupLadder::Killed)
                }
                GroupLadder::Killed => (Signal::Kill, GroupLadder::Killed),
            };
            if let Some(hold) = self
                .dispatches
                .get_mut(&id)
                .and_then(|dispatch| dispatch.group.as_mut())
            {
                hold.ladder = ladder;
            }
            report.to_signal.push(GroupSignal {
                dispatch_id: id,
                pgid: group.pgid,
                leader_started: group.leader_started,
                signal,
            });
        }
        report
    }

    /// The next signal a cancelled dispatch has coming, and `None` once
    /// the ladder is used up. Walking the ladder is what records it: the
    /// step is marked handed over here and given back by
    /// `signal_undelivered` if the OS would not take it.
    fn escalate(&mut self, dispatch_id: &str, now: Instant) -> Option<Signal> {
        let dispatch = self.dispatches.get_mut(dispatch_id)?;
        match dispatch.cancellation {
            Cancellation::None => None,
            Cancellation::Requested { since } => {
                dispatch.cancellation = Cancellation::Terminated { since };
                Some(Signal::Terminate)
            }
            Cancellation::Terminated { since } => {
                if now.saturating_duration_since(since) < CANCEL_ESCALATE_AFTER {
                    return None;
                }
                dispatch.cancellation = Cancellation::Killed { since };
                Some(Signal::Kill)
            }
            Cancellation::Killed { .. } => None,
        }
    }

    /// The caller could not deliver a signal the ladder handed it, and
    /// the failure was one that could succeed later: the step is given
    /// back so the next reconcile offers it again.
    ///
    /// A process that is GONE, or one that answers `EPERM` because the
    /// PID now belongs to somebody else, is NOT given back: there is
    /// nothing left to deliver to in either case, and retrying would
    /// mean signalling a stranger every fifteen seconds for ever.
    pub fn signal_undelivered(&mut self, dispatch_id: &str, signal: Signal) {
        let Some(dispatch) = self.dispatches.get_mut(dispatch_id) else {
            return;
        };
        dispatch.cancellation = match (dispatch.cancellation, signal) {
            (Cancellation::Terminated { since }, Signal::Terminate) => {
                Cancellation::Requested { since }
            }
            (Cancellation::Killed { since }, Signal::Kill) => Cancellation::Terminated { since },
            (other, _) => other,
        };
    }

    /// Drop run rows that hold nothing: a terminal run with no dispatch
    /// and no queued request, or a run whose root runner has been silent
    /// past `RUN_ABANDON_GRACE`. Everything else — including a run that
    /// is merely between dispatches — is kept, because a registered run
    /// is what stops the daemon from idling out under a live run.
    fn reap_runs(&mut self, now: Instant) {
        let busy: std::collections::BTreeSet<String> = self
            .dispatches
            .values()
            .map(|dispatch| dispatch.run_id.clone())
            .chain(
                self.queue
                    .iter()
                    .map(|queued| queued.request.run_id.clone()),
            )
            .collect();
        self.runs.retain(|run_id, run| {
            if busy.contains(run_id) {
                return true;
            }
            let abandoned = now.saturating_duration_since(run.last_activity) >= RUN_ABANDON_GRACE;
            !(run.terminal || abandoned)
        });
    }

    /// Adopt a dispatch recorded as live in the ledger after a coordinator
    /// restart, without a fresh admission decision: it is already running
    /// (SPEC §23: coordinator restart reconciles without duplicate live
    /// workers). Unknown parents are recorded as unknown.
    ///
    /// `attribution` is the caller's own verdict on `request`: whether the
    /// ledger row it was built from carried its session, parent, depth and
    /// source as fact ([`Attribution::Recorded`]) or the row predates the
    /// columns that would have recorded them
    /// ([`Attribution::PreMigration`]) — this function does not re-derive
    /// it, only counts it (`status().adopted_pre_migration`) so the caps
    /// this dispatch is held to are shown for what they rest on.
    pub fn adopt(
        &mut self,
        request: &DispatchRequest,
        pid: Option<u32>,
        agent_id: Option<&str>,
        attribution: Attribution,
        now: Instant,
    ) {
        if self.dispatches.contains_key(&request.dispatch_id) {
            return;
        }
        if !self.runs.contains_key(&request.run_id) {
            self.register_run(
                &RunRegistration {
                    run_id: request.run_id.clone(),
                    session_id: request.session_id.clone(),
                    budget_micros: None,
                    max_agents: None,
                    max_depth: None,
                },
                now,
            );
        }
        // Re-adopted, never re-counted: this dispatch was admitted by
        // the process this one replaced.
        self.admit(
            request.clone(),
            now,
            Lifecycle::Claimed,
            AdmissionCount::Readopted,
            attribution,
        );
        // The adopter checked this PID against the process table before
        // adopting at all (`Coordinator::start`): re-checking here would
        // only widen the window, not narrow it.
        self.bind_checked(&request.dispatch_id, agent_id, pid, now);
    }

    pub fn status(&self, now: Instant) -> StatusSnapshot {
        let mut active_by_class: BTreeMap<String, u32> = BTreeMap::new();
        let mut bound_processes: BTreeMap<String, BoundProcess> = BTreeMap::new();
        let mut leased_agents: BTreeMap<String, LeasedAgentBinding> = BTreeMap::new();
        let mut waiting = 0;
        let mut stale_leases = 0;
        let mut active_by_source: BTreeMap<String, u32> = BTreeMap::new();
        let mut expired_hook_leases = 0;
        let mut adopted_pre_migration = 0;
        for (id, dispatch) in &self.dispatches {
            // A lease is the hook's way of holding a seat without a pid,
            // but `bind_agent_lease` is callable for any dispatch, so a
            // MANAGED one that took a lease would otherwise be counted
            // here and reported under a sentence that is entirely about
            // the hook path. The source is what the count claims to be
            // about, so the source is what it filters on.
            if dispatch.source == DispatchSource::HookAdmitted
                && matches!(dispatch.binding, Binding::Leased { .. })
                && Self::lease_is_stale(
                    &dispatch.binding,
                    now.saturating_duration_since(dispatch.last_heartbeat),
                    self.agent_lease_ttl,
                )
            {
                expired_hook_leases += 1;
            }
            match &dispatch.binding {
                Binding::Bound { pid, at } => {
                    bound_processes.insert(
                        id.clone(),
                        BoundProcess {
                            pid: *pid,
                            bound_for_secs: now.saturating_duration_since(*at).as_secs(),
                        },
                    );
                }
                Binding::Leased {
                    agent_id,
                    provenance,
                    since,
                } => {
                    leased_agents.insert(
                        id.clone(),
                        LeasedAgentBinding {
                            agent_id: agent_id.clone(),
                            provenance: provenance.clone(),
                            leased_for_secs: now.saturating_duration_since(*since).as_secs(),
                        },
                    );
                }
                Binding::Unbound { .. } => {}
            }
            if dispatch.lifecycle.released() {
                continue;
            }
            if dispatch.lifecycle.waiting() {
                waiting += 1;
                continue;
            }
            *active_by_class
                .entry(dispatch.class.as_str().to_string())
                .or_default() += 1;
            *active_by_source
                .entry(dispatch.source.as_str().to_string())
                .or_default() += 1;
            if dispatch.attribution == Attribution::PreMigration {
                adopted_pre_migration += 1;
            }
            // The SAME rule `reconcile` applies, called rather than
            // restated: a leased binding lapses on `agent_lease_ttl` and
            // everything else on `LEASE_GRACE`. Reading `LEASE_GRACE`
            // for both here reported a lease aged between the two as
            // healthy while reconcile was already expiring it — one
            // fact, two derivations, disagreeing on every lease in that
            // window.
            if Self::lease_is_stale(
                &dispatch.binding,
                now.saturating_duration_since(dispatch.last_heartbeat),
                self.agent_lease_ttl,
            ) && dispatch.binding.pid().is_none()
            {
                stale_leases += 1;
            }
        }
        // Per cap GROUP, not per class: two classes sharing one cap
        // overshoot it together, and counting them apart hid half of it
        // (A3).
        let over_admitted = CapGroup::ALL
            .into_iter()
            .map(|group| {
                let active = self.active_count(group, None);
                self.group_cap(group)
                    .map_or(0, |cap| active.saturating_sub(cap))
            })
            .sum();
        let runs = self
            .runs
            .iter()
            .map(|(run_id, run)| {
                let dispatches: Vec<&Dispatch> = self
                    .dispatches
                    .values()
                    .filter(|dispatch| &dispatch.run_id == run_id)
                    .collect();
                (
                    run_id.clone(),
                    RunStatus {
                        session_id: run.session_id.clone(),
                        budget_micros: run.budget,
                        reserved_micros: dispatches.iter().map(|d| d.reserved).sum(),
                        settled_micros: run.settled,
                        uncertain_settlements: run.uncertain,
                        admitted_total: run.admitted_total,
                        active: dispatches
                            .iter()
                            .filter(|d| d.lifecycle.holds_seat())
                            .count() as u32,
                        waiting: dispatches.iter().filter(|d| d.lifecycle.waiting()).count() as u32,
                        queued: self
                            .queue
                            .iter()
                            .filter(|queued| &queued.request.run_id == run_id)
                            .count() as u32,
                        cancelled: run.cancelled,
                    },
                )
            })
            .collect();
        StatusSnapshot {
            limits: self.limits.clone(),
            active_by_class,
            waiting,
            queued: self.queue.len() as u32,
            stale_leases,
            sessions: self.sessions.keys().cloned().collect(),
            runs,
            over_admitted,
            bound_processes,
            leased_agents,
            write_leases: self
                .write_leases
                .iter()
                .map(|(worktree, lease)| (worktree.clone(), lease.holder.clone()))
                .collect(),
            active_by_source,
            admitted_by_source: self
                .admitted_by_source
                .iter()
                .map(|(source, count)| (source.as_str().to_string(), *count))
                .collect(),
            expired_hook_leases,
            adopted_pre_migration,
        }
    }

    /// Parent evidence for a dispatch. `None` is a dispatch this
    /// coordinator does not hold; the three states of a dispatch it does
    /// are [`Parentage`]'s variants.
    pub fn parentage(&self, dispatch_id: &str) -> Option<Parentage> {
        self.dispatches.get(dispatch_id).map(|dispatch| {
            match (dispatch.parent.clone(), dispatch.parent_known) {
                (None, _) => Parentage::Root,
                (Some(parent), true) => Parentage::Known { parent },
                (Some(parent), false) => Parentage::Unrecognised { parent },
            }
        })
    }

    pub fn depth_of(&self, dispatch_id: &str) -> Option<u32> {
        self.dispatches
            .get(dispatch_id)
            .map(|dispatch| dispatch.depth)
    }

    /// The raw `caller_agent_id` a dispatch was admitted with, whether or
    /// not it resolved to `parent` — `Some(None)` for a dispatch this
    /// coordinator holds that named no caller at all, `Some(Some(agent))`
    /// for one that did (resolved or not), `None` for a dispatch this
    /// coordinator does not hold. Distinguishing an unresolved caller from
    /// no caller at all is the whole reason this is kept apart from
    /// [`Self::parentage`], which reports `Root` for both.
    pub fn caller_agent_id_of(&self, dispatch_id: &str) -> Option<Option<&str>> {
        self.dispatches
            .get(dispatch_id)
            .map(|dispatch| dispatch.caller_agent_id.as_deref())
    }

    /// True when nothing is registered as active, waiting or queued AND
    /// every registered run has reached an end state — the coordinator's
    /// idle-exit condition.
    ///
    /// The run clause is load-bearing. A run spends minutes between
    /// dispatches — snapshotting, verifying the candidate — with no
    /// dispatch and nothing queued. Judging idleness on dispatches alone
    /// made the daemon unlink its socket and lock mid-run, and the run's
    /// next `admit` came back `blocked:admission_unavailable` or
    /// `UnknownRun` because `RemoteGate` never re-elects: idle-exit
    /// killed the very run it was counting as absent.
    pub fn is_idle(&self) -> bool {
        self.dispatches.is_empty()
            && self.queue.is_empty()
            && self.runs.values().all(|run| run.terminal)
    }
}

/// Mark a dispatch cancelled, keeping the first cancellation's moment:
/// the escalation clock starts when the cancellation did, not when a
/// later cancel of the same subtree passed through.
fn mark_cancelled(dispatch: &mut Dispatch, now: Instant) {
    if !dispatch.cancellation.cancelled() {
        dispatch.cancellation = Cancellation::Requested { since: now };
    }
}

/// Hand the first `Terminate` of a cancellation to the caller that
/// requested it, if there is a process to send it to. Reconcile must not
/// send it a second time, only escalate past it (C5), so the ladder step
/// is recorded here.
fn hand_over_terminate(dispatch_id: &str, dispatch: &mut Dispatch) -> Option<PendingSignal> {
    let Binding::Bound { pid, at } = &dispatch.binding else {
        return None;
    };
    let (pid, at) = (*pid, *at);
    match dispatch.cancellation {
        Cancellation::Requested { since } => {
            dispatch.cancellation = Cancellation::Terminated { since };
            Some(PendingSignal {
                dispatch_id: dispatch_id.to_string(),
                pid,
                signal: Signal::Terminate,
                bound_at: at,
            })
        }
        // Already asked, already killed, or not cancelled at all.
        Cancellation::None | Cancellation::Terminated { .. } | Cancellation::Killed { .. } => None,
    }
}

fn min_opt(a: Option<u32>, b: Option<u32>) -> Option<u32> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, None) => a,
        (None, b) => b,
    }
}

fn min_opt_i64(a: Option<i64>, b: Option<i64>) -> Option<i64> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, None) => a,
        (None, b) => b,
    }
}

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
    /// Record what relais asked the parent session to run for an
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
    /// The session's relais plugin said hello (see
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
    /// The reply was not one this version of relais can act on — a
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

    fn limits() -> ConcurrencyLimits {
        ConcurrencyLimits {
            max_active_agents: Some(4),
            max_active_agents_per_session: Some(2),
            max_heavy_commands: Some(1),
            max_training_jobs: Some(1),
            max_agent_depth: Some(2),
            max_agents_per_run: Some(6),
            training_when_idle: false,
        }
    }

    fn state() -> AdmissionState {
        let mut state = AdmissionState::new(limits());
        for (run, session) in [("run-a", "tab-a"), ("run-b", "tab-b"), ("run-c", "tab-c")] {
            state.register_run(
                &RunRegistration {
                    run_id: run.into(),
                    session_id: session.into(),
                    budget_micros: None,
                    max_agents: None,
                    max_depth: None,
                },
                Instant::now(),
            );
        }
        state
    }

    fn req(dispatch: &str, run: &str, session: &str) -> DispatchRequest {
        DispatchRequest {
            disk: None,
            dispatch_id: dispatch.into(),
            run_id: run.into(),
            session_id: session.into(),
            parent_dispatch: None,
            depth: 0,
            resource: ResourceClass::ModelWork,
            reserve_micros: 0,
            source: DispatchSource::ManagedRun,
            caller_agent_id: None,
            weight: 1,
        }
    }

    fn child(
        dispatch: &str,
        run: &str,
        session: &str,
        parent: &str,
        depth: u32,
    ) -> DispatchRequest {
        DispatchRequest {
            disk: None,
            parent_dispatch: Some(parent.into()),
            depth,
            ..req(dispatch, run, session)
        }
    }

    /// A disk that reports one volume per path and counts how often it is asked.
    #[derive(Debug)]
    struct CountingDisk {
        available: std::sync::atomic::AtomicU64,
        probes: std::sync::atomic::AtomicUsize,
    }

    impl greenlift_core::disk::DiskProbe for CountingDisk {
        fn volume_of(&self, path: &std::path::Path) -> Option<greenlift_core::disk::Volume> {
            use std::sync::atomic::Ordering;
            self.probes.fetch_add(1, Ordering::SeqCst);
            Some(greenlift_core::disk::Volume {
                id: path.as_os_str().len() as u64,
                mount: path.display().to_string(),
                available: self.available.load(Ordering::SeqCst),
            })
        }
    }

    fn heavy_on_disk(dispatch: &str, run: &str, session: &str) -> DispatchRequest {
        DispatchRequest {
            disk: Some(greenlift_core::disk::DiskAsk {
                estimate_bytes: 10,
                paths: vec!["/a".into(), "/bb".into()],
            }),
            resource: ResourceClass::HeavyLocal,
            ..req(dispatch, run, session)
        }
    }

    fn disk_state(disk: &std::sync::Arc<CountingDisk>) -> AdmissionState {
        let mut state = state();
        state.limits.max_heavy_commands = Some(8);
        state.set_disk(
            100,
            std::sync::Arc::clone(disk) as std::sync::Arc<dyn greenlift_core::disk::DiskProbe>,
        );
        state
    }

    #[test]
    fn queued_polls_within_the_ttl_probe_each_path_once() {
        use std::sync::atomic::Ordering;
        let disk = std::sync::Arc::new(CountingDisk {
            available: 50.into(),
            probes: 0.into(),
        });
        let mut state = disk_state(&disk);
        let t0 = Instant::now();
        let queued: Vec<_> = (0..5)
            .map(|n| heavy_on_disk(&format!("h{n}"), "run-a", "tab-a"))
            .collect();
        for request in &queued {
            assert!(matches!(
                state.request(request, t0),
                Decision::WaitingForDisk { .. }
            ));
        }
        for request in &queued {
            let polled = t0 + Duration::from_millis(500);
            assert!(matches!(
                state.request(request, polled),
                Decision::WaitingForDisk { .. }
            ));
        }
        // Two distinct paths, measured once for t0; the polls at +500 ms
        // reuse them.
        assert_eq!(disk.probes.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_poll_after_the_ttl_probes_again_and_sees_the_raised_space() {
        use std::sync::atomic::Ordering;
        let disk = std::sync::Arc::new(CountingDisk {
            available: 50.into(),
            probes: 0.into(),
        });
        let mut state = disk_state(&disk);
        let t0 = Instant::now();
        let request = heavy_on_disk("h0", "run-a", "tab-a");
        assert!(matches!(
            state.request(&request, t0),
            Decision::WaitingForDisk { .. }
        ));
        // A path asked about once, at t0, and never again: the next miss
        // past the TTL evicts it.
        state.volumes_for(&["/ccc".to_string()], t0);
        disk.available.store(1_000, Ordering::SeqCst);
        let early = t0 + DISK_PROBE_TTL / 2;
        assert!(matches!(
            state.request(&request, early),
            Decision::WaitingForDisk { .. }
        ));
        let later = t0 + DISK_PROBE_TTL;
        assert!(granted(state.request(&request, later)));
        assert_eq!(disk.probes.load(Ordering::SeqCst), 5);
        assert!(!state.disk_measured.contains_key("/ccc"), "evicted");
        assert_eq!(state.disk_measured.len(), 2);
    }

    /// A lease admitted on a cached reading is reserved before the next
    /// decision: a second request in the same second sees its estimate, so
    /// two cannot pass on one reading unless both fit.
    #[test]
    fn a_lease_admitted_on_a_cached_reading_is_reserved_for_the_next() {
        use std::sync::atomic::Ordering;
        let disk = std::sync::Arc::new(CountingDisk {
            available: 115.into(),
            probes: 0.into(),
        });
        let mut state = disk_state(&disk);
        let t0 = Instant::now();
        assert!(granted(
            state.request(&heavy_on_disk("h0", "run-a", "tab-a"), t0)
        ));
        assert!(matches!(
            state.request(&heavy_on_disk("h1", "run-a", "tab-a"), t0),
            Decision::WaitingForDisk { reserved: 10, .. }
        ));
        assert_eq!(disk.probes.load(Ordering::SeqCst), 2);
    }

    fn granted(decision: Decision) -> bool {
        decision == Decision::Granted
    }

    /// A process table that says yes. Liveness is a callback precisely so
    /// the §23 scenarios need no real processes.
    fn alive(_pid: u32) -> bool {
        true
    }

    /// What a reconcile handed over to signal, as a comparable triple.
    fn signalled(report: &ReconcileReport) -> Vec<(String, u32, Signal)> {
        report
            .to_signal
            .iter()
            .map(|pending| (pending.dispatch_id.clone(), pending.pid, pending.signal))
            .collect()
    }

    /// Bind a live process to a dispatch. `mark_waiting` needs one (C8),
    /// and so does anything that reconciles against the process table.
    fn bind_live(state: &mut AdmissionState, dispatch_id: &str, pid: u32, now: Instant) {
        assert_eq!(
            state.bind(dispatch_id, None, Some(pid), now, &alive),
            BindOutcome::Bound,
            "{dispatch_id} binds"
        );
    }

    /// Claim the waiting seat-back, with the bind it now requires.
    fn wait_bound(state: &mut AdmissionState, dispatch_id: &str, pid: u32, now: Instant) {
        bind_live(state, dispatch_id, pid, now);
        assert_eq!(
            state.mark_waiting(dispatch_id, now, &alive),
            WaitOutcome::Waiting,
            "{dispatch_id} waits"
        );
    }

    /// A dispatch `drain` admitted from the queue, but that nobody ever
    /// polled `request` again to claim — exactly what a hook killed
    /// mid-wait leaves behind — is freed on `UNCLAIMED_GRACE`, not
    /// `LEASE_GRACE`: the seat is back, and available to a later request,
    /// well inside a lease's own grace period.
    #[test]
    fn an_unclaimed_dispatch_is_reaped_on_unclaimed_grace_well_inside_lease_grace() {
        let mut state = AdmissionState::new(ConcurrencyLimits {
            max_active_agents_per_session: Some(1),
            ..ConcurrencyLimits::default()
        });
        let t0 = Instant::now();
        state.register_run(
            &RunRegistration {
                run_id: "run-a".into(),
                session_id: "tab-a".into(),
                budget_micros: None,
                max_agents: None,
                max_depth: None,
            },
            t0,
        );

        // d1 takes the only seat; d2 queues behind it.
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        assert_eq!(
            state.request(&req("d2", "run-a", "tab-a"), t0),
            Decision::Queued { position: 1 }
        );

        // d1 settles and frees its seat: `drain` (inside `release`)
        // admits d2 straight into the dispatch table as `Unclaimed` — but
        // unlike every other test here, nothing ever calls `request`
        // again for d2 to claim it. That is the failure mode: a hook
        // that queued it was killed before it could poll again.
        state.settle("d1", None, t0);
        state.release("d1", t0);
        assert!(
            state.dispatches.contains_key("d2"),
            "d2 was drained but never claimed"
        );

        // Sanity: this reap has to land well before a lease's own grace,
        // or it is not the shorter mechanism the type exists to be.
        assert!(UNCLAIMED_GRACE < LEASE_GRACE);

        let t1 = t0 + UNCLAIMED_GRACE + Duration::from_millis(1);
        let report = state.reconcile(t1, &alive);
        assert_eq!(
            report.unclaimed_reaped,
            vec!["d2".to_string()],
            "d2 must be the one reaped, and reported as such"
        );
        assert!(
            !state.dispatches.contains_key("d2"),
            "the abandoned entry is gone"
        );

        // The seat it held is genuinely free: a fresh request is admitted
        // directly rather than queuing behind a ghost.
        assert!(granted(state.request(&req("d3", "run-a", "tab-a"), t1)));
    }

    /// The reap must never touch a dispatch an ordinary caller is still
    /// polling for: it is far enough inside `UNCLAIMED_GRACE` that a
    /// caller polling at `runner::ADMISSION_POLL` (250 ms) claims it long
    /// before this would ever fire.
    #[test]
    fn a_dispatch_claimed_promptly_is_never_reaped() {
        let mut state = AdmissionState::new(ConcurrencyLimits {
            max_active_agents_per_session: Some(1),
            ..ConcurrencyLimits::default()
        });
        let t0 = Instant::now();
        state.register_run(
            &RunRegistration {
                run_id: "run-a".into(),
                session_id: "tab-a".into(),
                budget_micros: None,
                max_agents: None,
                max_depth: None,
            },
            t0,
        );
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        assert_eq!(
            state.request(&req("d2", "run-a", "tab-a"), t0),
            Decision::Queued { position: 1 }
        );
        state.settle("d1", None, t0);
        state.release("d1", t0);

        // The caller polls again promptly, well within `UNCLAIMED_GRACE`,
        // and claims it.
        let t1 = t0 + Duration::from_millis(250);
        assert!(granted(state.request(&req("d2", "run-a", "tab-a"), t1)));

        // Reconciling long after does nothing to it: it is `Claimed`, not
        // `Unclaimed`, and the reap only ever touches the latter.
        let t2 = t1 + UNCLAIMED_GRACE + Duration::from_secs(1);
        let report = state.reconcile(t2, &alive);
        assert!(report.unclaimed_reaped.is_empty());
    }

    // SPEC §23 acceptance: three simultaneous sessions, multiple agents
    // each, global/per-session limits, fair progress.
    #[test]
    fn three_sessions_observe_limits_and_progress_fairly() {
        let mut state = state();
        let t0 = Instant::now();
        // Each tab asks for three agents; the per-session cap is 2 and
        // the global cap is 4.
        let mut outcomes = Vec::new();
        for tab in ["a", "b", "c"] {
            for n in 0..3 {
                let decision = state.request(
                    &req(
                        &format!("d-{tab}-{n}"),
                        &format!("run-{tab}"),
                        &format!("tab-{tab}"),
                    ),
                    t0,
                );
                outcomes.push((tab, n, decision));
            }
        }
        let status = state.status(t0);
        assert_eq!(status.active_by_class["model_work"], 4, "global cap binds");
        // tab-a got 2, tab-b got 2 (global cap reached), tab-c got 0.
        assert!(granted(outcomes[0].2.clone()) && granted(outcomes[1].2.clone()));
        assert!(
            matches!(outcomes[2].2, Decision::Queued { .. }),
            "per-session cap"
        );
        assert!(granted(outcomes[3].2.clone()) && granted(outcomes[4].2.clone()));
        assert!(
            matches!(outcomes[6].2, Decision::Queued { .. }),
            "global cap"
        );
        assert_eq!(status.queued, 5);

        // tab-a finishes one agent: fairness serves the tab that has
        // been served least recently (tab-c, never served), not tab-a's
        // own queued child.
        state.release("d-a-0", t0 + Duration::from_secs(1));
        state.settle("d-a-0", Some(0), t0 + Duration::from_secs(1));
        let poll_c = state.request(&req("d-c-0", "run-c", "tab-c"), t0 + Duration::from_secs(1));
        assert_eq!(poll_c, Decision::Granted, "the starved tab is served first");
        let poll_a = state.request(&req("d-a-2", "run-a", "tab-a"), t0 + Duration::from_secs(1));
        assert!(matches!(poll_a, Decision::Queued { .. }));
    }

    #[test]
    fn a_drained_entry_is_granted_exactly_once_then_already_admitted() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        assert!(granted(state.request(&req("d2", "run-a", "tab-a"), t0)));
        assert!(matches!(
            state.request(&req("d3", "run-a", "tab-a"), t0),
            Decision::Queued { position: 1 }
        ));
        state.release("d1", t0);
        state.settle("d1", Some(0), t0);
        // The queued entry was drained in; the caller's next poll is the
        // one and only Granted.
        assert_eq!(
            state.request(&req("d3", "run-a", "tab-a"), t0),
            Decision::Granted
        );
        assert_eq!(
            state.request(&req("d3", "run-a", "tab-a"), t0),
            Decision::AlreadyAdmitted,
            "a retry cannot create a duplicate agent"
        );
        assert_eq!(
            state.request(&req("d2", "run-a", "tab-a"), t0),
            Decision::AlreadyAdmitted
        );
    }

    #[test]
    fn aging_reorders_but_never_jumps_a_cap() {
        let mut state = state();
        let t0 = Instant::now();
        // Fill the global cap from tabs a and b.
        for d in ["a-0", "a-1", "b-0", "b-1"] {
            let tab = &d[..1];
            assert!(granted(state.request(
                &req(
                    &format!("d-{d}"),
                    &format!("run-{tab}"),
                    &format!("tab-{tab}")
                ),
                t0
            )));
        }
        // tab-c queues first, tab-a's third queues later.
        assert!(matches!(
            state.request(&req("d-c-0", "run-c", "tab-c"), t0),
            Decision::Queued { .. }
        ));
        let later = t0 + Duration::from_secs(5);
        assert!(matches!(
            state.request(&req("d-a-2", "run-a", "tab-a"), later),
            Decision::Queued { .. }
        ));
        // Long after: both are aged; nothing was released, so nothing
        // drains — aging does not over-admit.
        let much_later = t0 + Duration::from_secs(120);
        state.heartbeat("d-a-0", much_later);
        assert!(matches!(
            state.request(&req("d-c-0", "run-c", "tab-c"), much_later),
            Decision::Queued { .. }
        ));
        assert_eq!(state.status(much_later).active_by_class["model_work"], 4);
        assert_eq!(state.status(much_later).over_admitted, 0);
    }

    // SPEC §23 acceptance: nested and resumed agents keep parentage and
    // root-budget attribution without duplicate usage or dispatch.
    #[test]
    fn nested_agents_keep_parentage_and_share_the_root_budget() {
        let mut state = AdmissionState::new(limits());
        let t0 = Instant::now();
        state.register_run(
            &RunRegistration {
                run_id: "run-a".into(),
                session_id: "tab-a".into(),
                budget_micros: Some(1_000),
                max_agents: Some(10),
                max_depth: Some(3),
            },
            t0,
        );
        let mut root = req("root", "run-a", "tab-a");
        root.reserve_micros = 600;
        assert!(granted(state.request(&root, t0)));
        wait_bound(&mut state, "root", 101, t0);
        let mut kid = child("kid", "run-a", "tab-a", "root", 1);
        kid.reserve_micros = 300;
        assert!(granted(state.request(&kid, t0)));
        assert_eq!(
            state.parentage("kid"),
            Some(Parentage::Known {
                parent: "root".into()
            })
        );
        // A grandchild that would overspend the ROOT budget is refused:
        // children cannot independently spend the same allowance.
        let mut grandkid = child("grandkid", "run-a", "tab-a", "kid", 2);
        grandkid.reserve_micros = 200;
        assert!(matches!(
            state.request(&grandkid, t0),
            Decision::Refused {
                code: Refusal::BudgetExceeded,
                ..
            }
        ));
        // Settling the child below its reservation frees the difference.
        state.release("kid", t0);
        state.settle("kid", Some(50), t0);
        assert!(granted(state.request(&grandkid, t0)));
        let status = state.status(t0);
        let run = &status.runs["run-a"];
        assert_eq!(run.settled_micros, 50);
        assert_eq!(run.reserved_micros, 800);
        assert_eq!(run.admitted_total, 3);
        // A re-registration cannot enlarge the budget.
        state.register_run(
            &RunRegistration {
                run_id: "run-a".into(),
                session_id: "tab-a".into(),
                budget_micros: Some(1_000_000),
                max_agents: Some(1_000),
                max_depth: Some(99),
            },
            t0,
        );
        assert_eq!(state.status(t0).runs["run-a"].budget_micros, Some(1_000));
    }

    #[test]
    fn depth_and_aggregate_agent_caps_are_hard_limits() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(matches!(
            state.request(&child("deep", "run-a", "tab-a", "nobody", 3), t0),
            Decision::Refused {
                code: Refusal::DepthExceeded,
                ..
            }
        ));
        // max_agents_per_run = 6 counts every admission of the run's life,
        // released or not: no work package resets the root budget.
        for n in 0..6 {
            let id = format!("d{n}");
            let decision = state.request(&req(&id, "run-a", "tab-a"), t0);
            assert!(
                !matches!(decision, Decision::Refused { .. }),
                "{n}: {decision:?}"
            );
            state.release(&id, t0);
            state.settle(&id, Some(0), t0);
        }
        assert!(matches!(
            state.request(&req("d6", "run-a", "tab-a"), t0),
            Decision::Refused {
                code: Refusal::RunAgentCap,
                ..
            }
        ));
        assert!(matches!(
            state.request(&req("x", "run-unknown", "tab-a"), t0),
            Decision::Refused {
                code: Refusal::UnknownRun,
                ..
            }
        ));
    }

    /// The hook path's own version of parentage: a request naming a
    /// `caller_agent_id` this coordinator has bound resolves to that
    /// dispatch as `parent_dispatch`, and depth is derived from it exactly
    /// as `effective_depth` derives any other resolved parent's — one
    /// deeper than the caller, never the caller's own self-report of 0.
    #[test]
    fn a_nested_spawn_naming_a_bound_caller_gets_that_dispatch_as_parent_and_one_deeper() {
        let mut state = state();
        let t0 = Instant::now();
        let caller = DispatchRequest {
            disk: None,
            source: DispatchSource::HookAdmitted,
            ..req("caller-dispatch", "run-a", "tab-a")
        };
        assert!(granted(state.request(&caller, t0)));
        assert_eq!(
            state.bind_agent_lease("caller-dispatch", "caller-agent", Provenance::Known, t0),
            BindOutcome::Bound
        );

        let nested = DispatchRequest {
            disk: None,
            source: DispatchSource::HookAdmitted,
            caller_agent_id: Some("caller-agent".into()),
            ..req("nested-dispatch", "run-a", "tab-a")
        };
        assert!(granted(state.request(&nested, t0)));

        assert_eq!(
            state.parentage("nested-dispatch"),
            Some(Parentage::Known {
                parent: "caller-dispatch".into()
            })
        );
        assert_eq!(state.depth_of("nested-dispatch"), Some(1));
    }

    /// A spawn whose payload carries no `agent_id` at all — every
    /// top-level spawn — names no caller and is never given a fabricated
    /// one: it stays at depth 0 with no parent, indistinguishable from any
    /// other root dispatch.
    #[test]
    fn a_top_level_spawn_with_no_caller_stays_at_depth_zero_with_no_parent() {
        let mut state = state();
        let t0 = Instant::now();
        let top_level = DispatchRequest {
            disk: None,
            source: DispatchSource::HookAdmitted,
            ..req("top-level", "run-a", "tab-a")
        };
        assert!(granted(state.request(&top_level, t0)));
        assert_eq!(state.parentage("top-level"), Some(Parentage::Root));
        assert_eq!(state.depth_of("top-level"), Some(0));
        assert_eq!(state.caller_agent_id_of("top-level"), Some(None));
    }

    /// A `caller_agent_id` this coordinator holds no binding for — an
    /// agent it never saw bound, or one whose lease already lapsed — is
    /// missing knowledge, not a violation: it resolves to no parent
    /// exactly like the top-level case, and the spawn is admitted rather
    /// than refused for naming a caller nobody can vouch for.
    #[test]
    fn a_caller_with_no_binding_resolves_to_no_parent_and_is_not_refused() {
        let mut state = state();
        let t0 = Instant::now();
        let orphaned = DispatchRequest {
            disk: None,
            source: DispatchSource::HookAdmitted,
            caller_agent_id: Some("agent-nobody-bound".into()),
            ..req("orphaned-caller", "run-a", "tab-a")
        };
        assert!(granted(state.request(&orphaned, t0)));
        assert_eq!(state.parentage("orphaned-caller"), Some(Parentage::Root));
        assert_eq!(state.depth_of("orphaned-caller"), Some(0));
        // The raw claim is kept even though it did not resolve: an
        // unresolvable caller and a spawn that named none at all are
        // different facts, recorded as such rather than collapsed.
        assert_eq!(
            state.caller_agent_id_of("orphaned-caller"),
            Some(Some("agent-nobody-bound"))
        );
    }

    /// The other side of the same mechanism: a chain of resolved callers
    /// deep enough to exceed `max_agent_depth` is refused with the
    /// existing `DepthExceeded` refusal — the same check a managed
    /// dispatch's explicit `parent_dispatch` already goes through, not a
    /// second one invented for the hook path.
    #[test]
    fn a_spawn_exceeding_max_agent_depth_through_a_resolved_chain_is_refused() {
        let mut state = state();
        let t0 = Instant::now();
        // `limits()` caps `max_agent_depth` at 2 and
        // `max_active_agents_per_session` at 2, so each hop is released
        // (seat back, record kept — `bind_agent_lease` and `depth_of` still
        // read it) before the next is requested: the chain is about depth,
        // not about the concurrency cap this test is not exercising.
        let mut chain = vec!["chain-0".to_string()];
        let mut caller_agent: Option<String> = None;
        for depth in 0..3 {
            let dispatch_id = chain.last().unwrap().clone();
            let request = DispatchRequest {
                disk: None,
                source: DispatchSource::HookAdmitted,
                caller_agent_id: caller_agent.clone(),
                ..req(&dispatch_id, "run-a", "tab-a")
            };
            assert!(granted(state.request(&request, t0)), "hop {depth}");
            assert_eq!(state.depth_of(&dispatch_id), Some(depth), "hop {depth}");
            let agent_id = format!("agent-{depth}");
            state.bind_agent_lease(&dispatch_id, &agent_id, Provenance::Known, t0);
            state.release(&dispatch_id, t0);
            caller_agent = Some(agent_id);
            chain.push(format!("chain-{}", depth + 1));
        }

        let one_hop_too_deep = DispatchRequest {
            disk: None,
            source: DispatchSource::HookAdmitted,
            caller_agent_id: caller_agent,
            ..req(chain.last().unwrap(), "run-a", "tab-a")
        };
        assert!(matches!(
            state.request(&one_hop_too_deep, t0),
            Decision::Refused {
                code: Refusal::DepthExceeded,
                ..
            }
        ));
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

    // SPEC §23 acceptance: parents waiting for children cannot exhaust
    // all execution slots and deadlock the scheduler.
    #[test]
    fn waiting_parents_cannot_deadlock_the_scheduler() {
        let mut state = state();
        let t0 = Instant::now();
        // Four parents fill the global cap, then each waits on a child.
        for tab in ["a", "b"] {
            for n in 0..2 {
                assert!(granted(state.request(
                    &req(
                        &format!("p-{tab}-{n}"),
                        &format!("run-{tab}"),
                        &format!("tab-{tab}")
                    ),
                    t0
                )));
            }
        }
        let children: Vec<DispatchRequest> = ["a", "b"]
            .iter()
            .flat_map(|tab| {
                (0..2).map(move |n| {
                    child(
                        &format!("c-{tab}-{n}"),
                        &format!("run-{tab}"),
                        &format!("tab-{tab}"),
                        &format!("p-{tab}-{n}"),
                        1,
                    )
                })
            })
            .collect();
        for kid in &children {
            assert!(matches!(state.request(kid, t0), Decision::Queued { .. }));
        }
        for (index, tab) in ["a", "b"].into_iter().enumerate() {
            for n in 0..2 {
                let pid = 700 + (index as u32) * 10 + n;
                wait_bound(&mut state, &format!("p-{tab}-{n}"), pid, t0);
            }
        }
        // Every child now runs: the waiters gave their seats back.
        for kid in &children {
            assert_eq!(
                state.request(kid, t0),
                Decision::Granted,
                "{}",
                kid.dispatch_id
            );
        }
        let status = state.status(t0);
        assert_eq!(status.waiting, 4);
        assert_eq!(status.active_by_class["model_work"], 4);
        // A parent resumes after its child finished: it takes its seat
        // back at once, and any overshoot is visible.
        state.release("c-a-0", t0);
        state.settle("c-a-0", Some(0), t0);
        assert_eq!(state.resume("p-a-0", t0), ResumeOutcome::Resumed);
        assert_eq!(state.status(t0).over_admitted, 0);
        assert_eq!(state.resume("p-a-1", t0), ResumeOutcome::Resumed);
        assert_eq!(
            state.status(t0).over_admitted,
            1,
            "overshoot is shown, not hidden"
        );
    }

    // C8: the overshoot a resumed parent takes is bounded. Past the
    // ceiling the resume is refused and the parent stays waiting, which
    // is what keeps a published cap a cap under deep nesting.
    #[test]
    fn resuming_past_the_over_admission_ceiling_is_refused() {
        let mut state = state();
        let t0 = Instant::now();
        state.set_max_over_admitted(Some(1));
        // Four parents fill the global cap (4) and all wait.
        for (index, tab) in ["a", "b"].into_iter().enumerate() {
            for n in 0..2 {
                let id = format!("p-{tab}-{n}");
                assert!(granted(state.request(
                    &req(&id, &format!("run-{tab}"), &format!("tab-{tab}")),
                    t0
                )));
                wait_bound(&mut state, &id, 800 + (index as u32) * 10 + n, t0);
            }
        }
        // Four children take the seats the parents gave back.
        for (index, tab) in ["a", "b"].into_iter().enumerate() {
            for n in 0..2 {
                let kid = child(
                    &format!("c-{tab}-{n}"),
                    &format!("run-{tab}"),
                    &format!("tab-{tab}"),
                    &format!("p-{tab}-{n}"),
                    1,
                );
                assert!(granted(state.request(&kid, t0)), "{index}");
            }
        }
        assert_eq!(state.status(t0).active_by_class["model_work"], 4);
        // The first parent back overshoots by one: allowed, and shown.
        assert_eq!(state.resume("p-a-0", t0), ResumeOutcome::Resumed);
        assert_eq!(state.status(t0).over_admitted, 1);
        // The second would make it two, past the ceiling of one.
        assert_eq!(
            state.resume("p-a-1", t0),
            ResumeOutcome::OverAdmitted { over: 2, max: 1 }
        );
        assert_eq!(state.status(t0).over_admitted, 1, "the cap held");
        assert_eq!(state.status(t0).waiting, 3, "it is still waiting");
        // A seat frees: the same poll now succeeds. Refusal is a delay,
        // never a lost parent.
        state.release("c-b-0", t0);
        state.settle("c-b-0", Some(0), t0);
        assert_eq!(state.resume("p-a-1", t0), ResumeOutcome::Resumed);
        assert_eq!(state.resume("nobody", t0), ResumeOutcome::UnknownDispatch);
    }

    // C8: a seat is given back on a claim the coordinator can at least
    // partly check — a live, bound process — and never on a bare word.
    #[test]
    fn waiting_needs_a_live_bound_process() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        assert_eq!(
            state.mark_waiting("d1", t0, &alive),
            WaitOutcome::NoLiveProcess,
            "nothing is bound: the claim is unverifiable"
        );
        assert_eq!(state.status(t0).waiting, 0);
        bind_live(&mut state, "d1", 4242, t0);
        assert_eq!(
            state.mark_waiting("d1", t0, &|_pid| false),
            WaitOutcome::NoLiveProcess,
            "the bound process is gone: it is not waiting, it is over"
        );
        assert!(state.mark_waiting("d1", t0, &alive).waiting());
        assert_eq!(state.status(t0).waiting, 1);
        assert_eq!(
            state.mark_waiting("nobody", t0, &alive),
            WaitOutcome::UnknownDispatch
        );
    }

    // C6: a PID off the wire is checked against the process table at
    // bind, which is the one moment the check means anything.
    #[test]
    fn a_bind_takes_only_a_live_pid() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        assert_eq!(
            state.bind("d1", Some("agent"), Some(4242), t0, &|_pid| false),
            BindOutcome::PidNotAlive,
            "a PID nothing is running is refused"
        );
        assert_eq!(
            state.bind("nobody", None, Some(4242), t0, &alive),
            BindOutcome::UnknownDispatch
        );
        // Refused: the lease still has no process, so reconcile treats it
        // as unbound rather than chasing a number.
        let stale = t0 + LEASE_GRACE + Duration::from_secs(1);
        assert_eq!(state.reconcile(stale, &alive).stale, vec!["d1".to_string()]);
        // An agent ID with no PID binds: identity and process are
        // separate facts and only the second is checkable.
        assert!(state
            .bind("d1", Some("agent"), None, t0, &|_pid| false)
            .bound());
        assert!(state.bind("d1", None, Some(4242), t0, &alive).bound());
    }

    // SPEC §23 acceptance: simultaneous dispatches cannot reserve the
    // same remaining budget twice; missing terminal usage stays uncertain.
    #[test]
    fn reservations_are_exclusive_and_unknown_usage_stays_uncertain() {
        let mut state = AdmissionState::new(limits());
        let t0 = Instant::now();
        state.register_run(
            &RunRegistration {
                run_id: "run-a".into(),
                session_id: "tab-a".into(),
                budget_micros: Some(100),
                max_agents: None,
                max_depth: None,
            },
            t0,
        );
        let mut first = req("d1", "run-a", "tab-a");
        first.reserve_micros = 60;
        let mut second = req("d2", "run-a", "tab-b");
        second.reserve_micros = 60;
        assert!(granted(state.request(&first, t0)));
        assert!(matches!(
            state.request(&second, t0),
            Decision::Refused {
                code: Refusal::BudgetExceeded,
                ..
            }
        ));
        // Releasing the seat without settling keeps the money reserved.
        state.release("d1", t0);
        assert!(matches!(
            state.request(&second, t0),
            Decision::Refused { .. }
        ));
        // Unknown usage: the reservation stands in, and the run is marked
        // uncertain — never zero.
        state.settle("d1", None, t0);
        let run = &state.status(t0).runs["run-a"];
        assert_eq!(run.settled_micros, 60);
        assert_eq!(run.uncertain_settlements, 1);
        assert_eq!(run.reserved_micros, 0);
        // 60 committed + 60 requested > 100: still refused; 40 fits.
        assert!(matches!(
            state.request(&second, t0),
            Decision::Refused { .. }
        ));
        second.reserve_micros = 40;
        assert!(granted(state.request(&second, t0)));
    }

    // SPEC §23 acceptance: cancelling one subtree leaves other runs and
    // tabs operational.
    #[test]
    fn cancelling_a_subtree_spares_siblings_other_runs_and_tabs() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("root-a", "run-a", "tab-a"), t0)));
        wait_bound(&mut state, "root-a", 4141, t0);
        assert!(granted(
            state.request(&child("kid-1", "run-a", "tab-a", "root-a", 1), t0)
        ));
        assert!(granted(
            state.request(&child("kid-2", "run-a", "tab-a", "root-a", 1), t0)
        ));
        bind_live(&mut state, "kid-1", 4242, t0);
        assert!(matches!(
            state.request(&child("grandkid", "run-a", "tab-a", "kid-1", 2), t0),
            Decision::Queued { .. }
        ));
        assert!(granted(state.request(&req("root-b", "run-b", "tab-b"), t0)));

        let to_signal = state.cancel_dispatch("kid-1", t0);
        assert_eq!(
            to_signal
                .iter()
                .map(|pending| (pending.dispatch_id.as_str(), pending.pid, pending.signal))
                .collect::<Vec<_>>(),
            vec![("kid-1", 4242, Signal::Terminate)]
        );
        assert!(state.heartbeat("kid-1", t0).cancelled);
        assert!(!state.heartbeat("kid-2", t0).cancelled, "the sibling lives");
        assert!(
            !state.heartbeat("root-b", t0).cancelled,
            "the other tab lives"
        );
        assert!(!state.heartbeat("root-a", t0).cancelled, "the parent lives");
        assert_eq!(
            state.status(t0).queued,
            0,
            "the cancelled subtree's queue entry is gone"
        );

        state.cancel_run("run-a", t0);
        assert!(state.heartbeat("root-a", t0).cancelled);
        assert!(!state.heartbeat("root-b", t0).cancelled);
        assert!(matches!(
            state.request(&req("late", "run-a", "tab-a"), t0),
            Decision::Refused {
                code: Refusal::RunCancelled,
                ..
            }
        ));
    }

    // SPEC §23 acceptance: coordinator restart, lost hooks and duplicate
    // lifecycle events reconcile without duplicate live workers.
    #[test]
    fn restart_adopts_live_dispatches_and_reconciles_leases_by_liveness() {
        let mut state = state();
        let t0 = Instant::now();
        // Adopt from the ledger's live set: no fresh admission, no
        // duplicate, unknown parent recorded as unknown.
        let orphan = child("orphan", "run-a", "tab-a", "gone-parent", 1);
        state.adopt(
            &orphan,
            Some(7777),
            Some("agent-7"),
            Attribution::Recorded,
            t0,
        );
        state.adopt(
            &orphan,
            Some(7777),
            Some("agent-7"),
            Attribution::Recorded,
            t0,
        );
        assert_eq!(state.status(t0).active_by_class["model_work"], 1);
        assert_eq!(
            state.status(t0).adopted_pre_migration,
            0,
            "this row carried its parent and depth as fact"
        );
        assert_eq!(
            state.parentage("orphan"),
            Some(Parentage::Unrecognised {
                parent: "gone-parent".into()
            })
        );
        assert_eq!(state.request(&orphan, t0), Decision::AlreadyAdmitted);

        // Duplicate lifecycle events are harmless.
        assert!(state
            .bind("orphan", Some("agent-7"), Some(7777), t0, &alive)
            .bound());
        assert!(state.heartbeat("orphan", t0).known);
        assert!(state.heartbeat("orphan", t0).known);

        // A stale lease with a LIVE process is kept; expiry alone never
        // proves death.
        let stale = t0 + LEASE_GRACE + Duration::from_secs(1);
        let report = state.reconcile(stale, &|_pid| true);
        assert!(report.dropped.is_empty());
        assert_eq!(state.status(stale).active_by_class["model_work"], 1);
        // A stale lease with NO process to check is kept and flagged.
        assert!(granted(
            state.request(&req("unbound", "run-b", "tab-b"), t0)
        ));
        let report = state.reconcile(stale, &|_pid| true);
        assert_eq!(report.stale, vec!["unbound".to_string()]);
        assert_eq!(state.status(stale).stale_leases, 1);
        // A stale lease with a DEAD process is dropped, usage uncertain.
        let report = state.reconcile(stale, &|pid| pid != 7777);
        assert_eq!(report.dropped, vec!["orphan".to_string()]);
        assert!(!state.heartbeat("orphan", stale).known);
        assert_eq!(state.status(stale).runs["run-a"].uncertain_settlements, 1);
        let _ = state.depth_of("unbound");
    }

    // C2: a lease that never got a process is not a worker. It used to
    // hold its seat for the life of the daemon — three killed runs took
    // half the seats, permanently.
    #[test]
    fn a_lease_that_can_never_be_bound_is_freed_and_reported() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(
            state.request(&req("unbound", "run-a", "tab-a"), t0)
        ));
        assert!(granted(state.request(&req("bound", "run-a", "tab-a"), t0)));
        bind_live(&mut state, "bound", 4242, t0);

        // Past grace once: kept and flagged. Expiry never proves death.
        let mut now = t0 + LEASE_GRACE + Duration::from_secs(1);
        let report = state.reconcile(now, &alive);
        assert_eq!(report.stale, vec!["unbound".to_string()]);
        assert!(report.unbindable.is_empty());
        assert_eq!(state.status(now).active_by_class["model_work"], 2);
        // A heartbeat restarts the count: a live worker that simply has
        // no PID to report is not unbindable.
        state.heartbeat("unbound", now);
        now += LEASE_GRACE + Duration::from_secs(1);

        // `UNBINDABLE_AFTER` (3) consecutive stale reconciles with
        // nothing bound: nothing can arrive to claim the seat, because a
        // bind only happens in the call that launched the process.
        assert_eq!(state.reconcile(now, &alive).stale, vec!["unbound"]);
        now += LEASE_GRACE;
        assert_eq!(state.reconcile(now, &alive).stale, vec!["unbound"]);
        assert_eq!(UNBINDABLE_AFTER, 3, "the count this test walks");
        now += LEASE_GRACE;
        let report = state.reconcile(now, &alive);
        assert_eq!(report.unbindable, vec!["unbound".to_string()]);
        assert!(report.stale.is_empty());
        assert_eq!(
            state.status(now).active_by_class["model_work"],
            1,
            "the seat came back"
        );
        assert_eq!(
            state.status(now).runs["run-a"].uncertain_settlements,
            1,
            "its usage is unknown, not zero"
        );
        // The bound one is untouched: it has a live process.
        assert!(state.heartbeat("bound", now).known);
    }

    // A hook-admitted agent never reports a pid, so it cannot use the
    // pid-checked `bind` (it would just leave the dispatch unbound). It
    // binds on a lease instead, alongside — not instead of — the
    // pid-checked kind, and status can tell the two apart.
    #[test]
    fn a_hook_admitted_agent_binds_on_a_lease_with_no_pid() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(
            state.request(&req("hook-agent", "run-a", "tab-a"), t0)
        ));
        assert!(granted(state.request(&req("bound", "run-a", "tab-a"), t0)));
        bind_live(&mut state, "bound", 4242, t0);

        assert_eq!(
            state.bind_agent_lease("hook-agent", "agent-01", Provenance::Known, t0),
            BindOutcome::Bound
        );

        let snapshot = state.status(t0);
        assert!(
            snapshot.bound_processes.contains_key("bound"),
            "the pid-checked binding is unaffected"
        );
        assert!(
            !snapshot.bound_processes.contains_key("hook-agent"),
            "a leased agent has no pid to report as bound"
        );
        let leased = &snapshot.leased_agents["hook-agent"];
        assert_eq!(leased.agent_id, "agent-01");
        assert_eq!(leased.provenance, Provenance::Known);
        assert!(
            !snapshot.leased_agents.contains_key("bound"),
            "a pid-bound dispatch is not also reported as leased"
        );
    }

    /// SPEC §23: `relais coordinator status`'s enforcement line has to
    /// name both halves — what a hook-admitted spawn IS capped on (agent
    /// count, and now depth through a resolved caller) and what it is
    /// still NOT (spend, and depth beyond a resolved caller) — derived
    /// from the coordinator's own counts rather than a string nothing
    /// computes.
    #[test]
    fn the_enforcement_line_names_what_hook_admitted_spawns_are_and_are_not_capped_on() {
        let mut state = state();
        let t0 = Instant::now();
        let request = DispatchRequest {
            disk: None,
            source: DispatchSource::HookAdmitted,
            ..req("hook-agent", "run-a", "tab-a")
        };
        assert!(granted(state.request(&request, t0)));
        assert_eq!(
            state.bind_agent_lease("hook-agent", "agent-01", Provenance::Known, t0),
            BindOutcome::Bound
        );
        let snapshot = state.status(t0);
        let line = enforcement_line(Enforcement::Coordinator, &snapshot);
        assert!(line.contains("1 live"), "{line}");
        assert!(line.contains("1 admitted total"), "{line}");
        assert!(
            line.contains("agent count per session and per run"),
            "names what hook-admitted spawns ARE capped on: {line}"
        );
        let lower = line.to_lowercase();
        assert!(
            lower.contains("depth") && lower.contains("is enforced"),
            "must no longer claim depth is universally unenforced on the hook path: {line}"
        );
        assert!(
            lower.contains("spend") && lower.contains("not enforced"),
            "spend is still not enforced on this path: {line}"
        );
    }

    /// The line still has to stay honest about what a resolved caller does
    /// NOT cover: a top-level spawn (this one) names no caller at all, so
    /// it enforces no depth beyond its own self-report — the sentence
    /// names that gap by name rather than letting "depth is enforced"
    /// alone imply every hook-admitted spawn now carries one.
    #[test]
    fn the_enforcement_line_still_names_the_cases_a_resolved_caller_does_not_cover() {
        let mut state = state();
        let t0 = Instant::now();
        let request = DispatchRequest {
            disk: None,
            source: DispatchSource::HookAdmitted,
            ..req("hook-top-level", "run-a", "tab-a")
        };
        assert!(granted(state.request(&request, t0)));
        let snapshot = state.status(t0);
        let line = enforcement_line(Enforcement::Coordinator, &snapshot);
        let lower = line.to_lowercase();
        assert!(
            lower.contains("no caller") || lower.contains("top-level"),
            "names the top-level case a resolved caller does not cover: {line}"
        );
        assert!(
            lower.contains("no binding") || lower.contains("lapsed"),
            "names the unresolvable-caller case too: {line}"
        );
        // Resolving a caller buys DEPTH and nothing else. The run a hook
        // registers still carries no budget, so a line that stopped
        // saying so would be claiming an enforcement this change did not
        // add — the failure mode this whole sentence exists against.
        assert!(
            lower.contains("spend is still not enforced"),
            "must keep saying spend is unenforced on the hook path: {line}"
        );
    }

    /// The other half of that sentence, and the one that shipped
    /// self-contradictory: under `Observed` nothing is capping anything,
    /// so the line must not go on to describe the capping. A report with
    /// no coordinator reachable renders exactly this, which is the
    /// default path, not an edge.
    #[test]
    fn the_enforcement_line_under_observed_does_not_describe_caps_it_just_denied() {
        let line = enforcement_line(Enforcement::Observed, &StatusSnapshot::default());
        let lower = line.to_lowercase();
        assert!(
            lower.contains("nothing is capped"),
            "the label says so plainly: {line}"
        );
        assert!(
            !lower.contains("are capped on agent count"),
            "and must not then describe the caps in the same breath: {line}"
        );
        assert!(
            lower.contains("hooks") || lower.contains("hook"),
            "it points at the two reasons nothing is capping: {line}"
        );
    }

    /// An expired LEASE is reported as a hook-path number, so a managed
    /// dispatch that took one must not be counted under a sentence that
    /// is entirely about hook-admitted spawns.
    #[test]
    fn an_expired_lease_on_a_managed_dispatch_is_not_counted_as_a_hook_lease() {
        let mut state = state();
        let t0 = Instant::now();
        let managed = req("managed-one", "run-a", "tab-a");
        assert!(granted(state.request(&managed, t0)));
        assert_eq!(
            state.bind_agent_lease("managed-one", "agent-01", Provenance::Known, t0),
            BindOutcome::Bound
        );
        let expired = t0 + state.agent_lease_ttl + Duration::from_secs(1);
        assert_eq!(
            state.status(expired).expired_hook_leases,
            0,
            "the lease expired, but the dispatch is managed, not hook-admitted"
        );

        let hooked = DispatchRequest {
            disk: None,
            source: DispatchSource::HookAdmitted,
            ..req("hook-one", "run-a", "tab-a")
        };
        assert!(granted(state.request(&hooked, t0)));
        assert_eq!(
            state.bind_agent_lease("hook-one", "agent-02", Provenance::Known, t0),
            BindOutcome::Bound
        );
        assert_eq!(
            state.status(expired).expired_hook_leases,
            1,
            "and the hook-admitted one is"
        );
    }

    /// `admitted_by_source` means "this process let it through". A
    /// coordinator that adopts a previous process's dispatches after an
    /// election must not count them again: the managed path is adopted
    /// from the ledger and the hook path is not, so counting adoptions
    /// would put two different lifetimes under one label.
    #[test]
    fn adopting_a_previous_coordinators_dispatch_does_not_count_it_again() {
        let mut state = state();
        let t0 = Instant::now();
        let request = req("adopted-one", "run-a", "tab-a");
        state.adopt(&request, None, Some("agent-01"), Attribution::Recorded, t0);
        let snapshot = state.status(t0);
        assert_eq!(
            snapshot
                .admitted_by_source
                .get(DispatchSource::ManagedRun.as_str())
                .copied()
                .unwrap_or(0),
            0,
            "an adopted dispatch was admitted by the process this one replaced"
        );
        assert_eq!(
            snapshot
                .active_by_source
                .get(DispatchSource::ManagedRun.as_str())
                .copied()
                .unwrap_or(0),
            1,
            "it is still live, and still counted as live"
        );
    }

    // A `SubagentStop` names an agent, not a dispatch: the end is found
    // through the binding the agent's `PostToolUse` made, and it frees
    // the seat that binding alone did not.
    #[test]
    fn an_agent_end_settles_the_dispatch_bound_to_it() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        assert!(granted(state.request(&req("d2", "run-a", "tab-a"), t0)));
        assert_eq!(
            state.bind_agent_lease("d1", "agent-01", Provenance::Known, t0),
            BindOutcome::Bound
        );
        assert!(
            matches!(
                state.request(&req("d3", "run-a", "tab-a"), t0),
                Decision::Queued { .. }
            ),
            "binding an agent frees nothing: it is still running"
        );
        assert_eq!(
            state.settle_by_agent("tab-b", "agent-01", None, t0),
            AgentSettleOutcome::NothingBound,
            "the same agent id in another session is another agent"
        );
        assert_eq!(
            state.settle_by_agent("tab-a", "agent-01", None, t0),
            AgentSettleOutcome::Settled {
                dispatch_id: "d1".into()
            }
        );
        assert_eq!(
            state.status(t0).runs["run-a"].uncertain_settlements,
            1,
            "a hook knows no usage, so the settlement is uncertain, never zero"
        );
        assert_eq!(
            state.request(&req("d3", "run-a", "tab-a"), t0),
            Decision::Granted,
            "the seat the agent held went to the queued request"
        );
    }

    // A synchronous spawn's `SubagentStop` arrives BEFORE the
    // `PostToolUse` that binds its agent (`tests/fixtures/hooks-concurrent`).
    // The stop finds nothing, and is remembered, so the bind that follows
    // ends the dispatch at once instead of holding the seat until the
    // lease lapses.
    #[test]
    fn an_agent_that_ended_before_its_bind_is_finished_by_the_bind() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        assert!(granted(state.request(&req("d2", "run-a", "tab-a"), t0)));
        assert_eq!(
            state.settle_by_agent("tab-a", "agent-01", None, t0),
            AgentSettleOutcome::NothingBound
        );
        assert_eq!(
            state.bind_agent_lease("d1", "agent-01", Provenance::Known, t0),
            BindOutcome::Bound
        );
        assert!(
            state.parentage("d1").is_none(),
            "both ends have arrived, so the dispatch is gone"
        );
        assert_eq!(
            state.request(&req("d3", "run-a", "tab-a"), t0),
            Decision::Granted
        );
    }

    // A lapsed lease is not a dead process (nothing was ever there to
    // check) and not held open forever: reconciliation reports it as its
    // own outcome, distinct from `dropped` (a corpse found) and
    // `unbindable` (a pid-bind that never arrived).
    #[test]
    fn an_expired_agent_lease_is_reported_distinctly_from_a_dead_process() {
        let mut state = state();
        state.set_agent_lease_ttl(Duration::from_secs(30));
        let t0 = Instant::now();
        assert!(granted(
            state.request(&req("hook-agent", "run-a", "tab-a"), t0)
        ));
        assert_eq!(
            state.bind_agent_lease("hook-agent", "agent-01", Provenance::Known, t0),
            BindOutcome::Bound
        );

        // Short of its own TTL, and short of `LEASE_GRACE` too: not
        // touched. Read through `status`, not `heartbeat`, which would
        // itself renew the lease and defeat the next check.
        let before_ttl = t0 + Duration::from_secs(29);
        let report = state.reconcile(before_ttl, &alive);
        assert!(report.expired.is_empty());
        assert!(state
            .status(before_ttl)
            .leased_agents
            .contains_key("hook-agent"));

        // Past its own TTL, but nowhere near `LEASE_GRACE` (300s): a
        // leased agent lapses on its own, shorter clock, not the
        // pid-checked one.
        let past_ttl = t0 + Duration::from_secs(31);
        let report = state.reconcile(past_ttl, &alive);
        assert_eq!(report.expired, vec!["hook-agent".to_string()]);
        assert!(report.dropped.is_empty());
        assert!(report.unbindable.is_empty());
        assert!(report.stale.is_empty());
        assert!(
            !state.heartbeat("hook-agent", past_ttl).known,
            "an expired lease's seat is freed, not held open"
        );
    }

    // C5: a cancelled worker is asked once, told once, and then left
    // alone. The old reconcile re-sent the same signal every 15 s for as
    // long as the process lived, and never escalated.
    #[test]
    fn a_cancelled_dispatch_is_terminated_once_then_killed_once() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        // Cancelled before anything is bound: the caller has no PID to
        // signal, so reconcile owns the first signal too.
        state.cancel_dispatch("d1", t0);
        assert!(state.reconcile(t0, &alive).to_signal.is_empty());
        bind_live(&mut state, "d1", 4242, t0);

        let first = state.reconcile(t0 + Duration::from_secs(15), &alive);
        assert_eq!(
            signalled(&first),
            vec![("d1".to_string(), 4242, Signal::Terminate)]
        );
        // It is still running, but it has been asked: nothing is re-sent
        // while the grace period runs.
        for tick in 1..5 {
            let report = state.reconcile(t0 + Duration::from_secs(15 * tick), &alive);
            assert!(report.to_signal.is_empty(), "no re-sending at tick {tick}");
        }
        // A whole grace period ignored: once, harder.
        let escalation = t0 + CANCEL_ESCALATE_AFTER + Duration::from_secs(1);
        assert_eq!(
            signalled(&state.reconcile(escalation, &alive)),
            vec![("d1".to_string(), 4242, Signal::Kill)]
        );
        // And then never again, whatever the process does.
        for tick in 1..5 {
            let later = escalation + Duration::from_secs(15 * tick);
            assert!(
                state.reconcile(later, &alive).to_signal.is_empty(),
                "the ladder ends"
            );
        }
        // When the process does go, the lease is freed like any other.
        let dead = escalation + LEASE_GRACE + Duration::from_secs(1);
        assert_eq!(
            state.reconcile(dead, &|pid| pid != 4242).dropped,
            vec!["d1".to_string()]
        );
    }

    // C5: the worker that saw the cancellation and is stopping gives the
    // seat back now, instead of holding it until lease grace.
    #[test]
    fn acknowledging_a_cancellation_frees_the_seat_at_once() {
        let mut state = state();
        let t0 = Instant::now();
        let mut first = req("d1", "run-a", "tab-a");
        first.reserve_micros = 5;
        assert!(granted(state.request(&first, t0)));
        bind_live(&mut state, "d1", 4242, t0);
        state.cancel_dispatch("d1", t0);
        assert!(state.heartbeat("d1", t0).cancelled);

        assert!(state.acknowledge_cancel("d1", t0).applied());
        assert!(
            !state.heartbeat("d1", t0).known,
            "the lease is gone, not waiting out five minutes of grace"
        );
        let status = state.status(t0);
        assert_eq!(status.active_by_class.get("model_work"), None);
        assert_eq!(status.runs["run-a"].reserved_micros, 0);
        assert_eq!(
            status.runs["run-a"].uncertain_settlements, 1,
            "a cancelled worker's usage is unknown, never zero"
        );
        // Nothing is left to signal, and the ID cannot come back.
        assert!(state.reconcile(t0, &alive).to_signal.is_empty());
        assert_eq!(
            state.acknowledge_cancel("d1", t0),
            LifecycleOutcome::Unknown
        );
        assert!(matches!(
            state.request(&first, t0),
            Decision::Refused {
                code: Refusal::AlreadyFinished,
                ..
            }
        ));
    }

    // C8: idempotency used to lapse the moment a dispatch settled — the
    // entry was dropped, and the very same ID could be admitted again.
    #[test]
    fn a_settled_dispatch_id_is_refused_not_re_admitted() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        state.release("d1", t0);
        state.settle("d1", Some(7), t0);
        assert!(matches!(
            state.request(&req("d1", "run-a", "tab-a"), t0),
            Decision::Refused {
                code: Refusal::AlreadyFinished,
                ..
            }
        ));
        assert_eq!(
            state.status(t0).runs["run-a"].admitted_total,
            1,
            "the refusal admitted nothing"
        );
        // The memory is bounded and FIFO: past the cap the oldest IDs are
        // forgotten, which is what a coordinator restart does anyway.
        for n in 0..TERMINAL_MEMORY {
            state.remember_terminal(&format!("filler-{n}"));
        }
        assert_eq!(state.finished.len(), TERMINAL_MEMORY);
        assert!(
            !state.finished.contains("d1"),
            "the oldest fell out of the window"
        );
        assert!(state
            .finished
            .contains(&format!("filler-{}", TERMINAL_MEMORY - 1)));
    }

    // C9: parentage has no production caller yet, so the properties it
    // has to have are asserted at the level that does: admission.
    #[test]
    fn a_child_inherits_depth_and_budget_and_a_waiting_less_parent_cannot_deadlock() {
        let mut state = AdmissionState::new(limits());
        let t0 = Instant::now();
        state.register_run(
            &RunRegistration {
                run_id: "run-a".into(),
                session_id: "tab-a".into(),
                budget_micros: Some(1_000),
                max_agents: Some(10),
                max_depth: Some(3),
            },
            t0,
        );
        let mut root = req("root", "run-a", "tab-a");
        root.reserve_micros = 400;
        assert!(granted(state.request(&root, t0)));
        assert_eq!(state.depth_of("root"), Some(0));

        // The child names its parent and lies about its depth; what is
        // recorded is derived from the parent, and its reservation comes
        // out of the same root budget.
        let mut kid = child("kid", "run-a", "tab-a", "root", 0);
        kid.reserve_micros = 400;
        assert!(granted(state.request(&kid, t0)));
        assert_eq!(state.depth_of("kid"), Some(1), "derived from the parent");
        assert_eq!(
            state.parentage("kid"),
            Some(Parentage::Known {
                parent: "root".into()
            })
        );
        assert_eq!(
            state.status(t0).runs["run-a"].reserved_micros,
            800,
            "one budget, not one per generation"
        );
        let mut greedy = child("greedy", "run-a", "tab-a", "kid", 2);
        greedy.reserve_micros = 400;
        assert!(
            matches!(
                state.request(&greedy, t0),
                Decision::Refused {
                    code: Refusal::BudgetExceeded,
                    ..
                }
            ),
            "the third generation cannot spend what the first two hold"
        );

        // The parent never says it is waiting — it may not be able to.
        // Its children queue behind the per-session cap (2), the parent
        // keeps its seat, and the scheduler neither spins nor panics.
        let grandkids: Vec<DispatchRequest> = (0..4)
            .map(|n| child(&format!("g{n}"), "run-a", "tab-a", "kid", 2))
            .collect();
        for grandkid in &grandkids {
            let decision = state.request(grandkid, t0);
            assert!(matches!(decision, Decision::Queued { .. }), "{decision:?}");
        }
        let status = state.status(t0);
        assert_eq!(status.active_by_class["model_work"], 2, "the cap holds");
        assert_eq!(status.queued, 4);
        assert_eq!(status.waiting, 0, "nobody claimed to be waiting");
        // Polling the queue over and over changes nothing and costs
        // nothing: no progress is not a deadlock to panic over, it is
        // work waiting for a seat.
        for _ in 0..3 {
            for grandkid in &grandkids {
                assert!(matches!(
                    state.request(grandkid, t0),
                    Decision::Queued { .. }
                ));
            }
        }
        assert_eq!(state.status(t0).queued, 4);
        // The parent finishes, and the queue moves.
        state.release("kid", t0);
        state.settle("kid", Some(0), t0);
        assert_eq!(state.status(t0).queued, 3);
    }

    // C9 / SPEC §23: "concurrent writers need separate worktrees or
    // explicitly non-overlapping write leases", and root verification
    // waits for the relevant leases to be released. The runner does not
    // take these yet — it gives every writing attempt its own worktree —
    // so this is the coordinator-side half, tested on its own.
    #[test]
    fn a_worktree_has_one_writer_and_verification_can_see_it() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("w1", "run-a", "tab-a"), t0)));
        assert!(granted(state.request(&req("w2", "run-b", "tab-b"), t0)));

        assert_eq!(state.writers_active("/wt/alpha"), 0);
        assert!(state.acquire_write("/wt/alpha", "w1", t0).taken());
        assert!(
            state.acquire_write("/wt/alpha", "w1", t0).taken(),
            "the holder asking again is not a second writer"
        );
        assert_eq!(
            state.acquire_write("/wt/alpha", "w2", t0),
            WriteLeaseOutcome::HeldBy {
                holder: "w1".into()
            },
            "two writers in one worktree is the thing this prevents"
        );
        assert_eq!(state.writers_active("/wt/alpha"), 1);
        assert_eq!(
            state.write_lease_holder("/wt/alpha").map(|held| held.0),
            Some("w1")
        );
        assert_eq!(
            state.write_lease_holder("/wt/alpha").map(|held| held.1),
            Some(t0),
            "and since when"
        );
        // A different worktree is a different lease: writers in their own
        // worktrees do not contend at all.
        assert!(state.acquire_write("/wt/beta", "w2", t0).taken());
        assert_eq!(state.status(t0).write_leases.len(), 2);

        assert_eq!(
            state.release_write("/wt/alpha", "w2"),
            ReleaseWriteOutcome::NotTheHolder,
            "releasing somebody else's lease is how two writers happen"
        );
        assert_eq!(
            state.release_write("/wt/alpha", "w1"),
            ReleaseWriteOutcome::Released
        );
        assert_eq!(state.writers_active("/wt/alpha"), 0);
        assert_eq!(
            state.release_write("/wt/alpha", "w1"),
            ReleaseWriteOutcome::NotTheHolder
        );

        // A writer that ends without releasing does not hold a worktree
        // for ever: settlement drops its leases.
        assert!(state.acquire_write("/wt/gamma", "w2", t0).taken());
        state.release("w2", t0);
        state.settle("w2", Some(0), t0);
        assert_eq!(state.writers_active("/wt/gamma"), 0);
        assert_eq!(state.writers_active("/wt/beta"), 0);
        assert!(state.status(t0).write_leases.is_empty());
    }

    #[test]
    fn a_withdrawn_request_never_takes_a_seat_later() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("a1", "run-a", "tab-a"), t0)));
        assert!(granted(state.request(&req("a2", "run-a", "tab-a"), t0)));
        assert!(matches!(
            state.request(&req("a3", "run-a", "tab-a"), t0),
            Decision::Queued { .. }
        ));
        assert_eq!(state.withdraw("a3", t0), WithdrawOutcome::Withdrawn);
        assert_eq!(state.status(t0).queued, 0);
        // Drained-but-unclaimed is withdrawable too, and frees the seat.
        assert!(matches!(
            state.request(&req("a4", "run-a", "tab-a"), t0),
            Decision::Queued { .. }
        ));
        state.release("a1", t0);
        state.settle("a1", Some(0), t0);
        assert_eq!(
            state.status(t0).active_by_class["model_work"],
            2,
            "a4 drained in"
        );
        assert_eq!(state.withdraw("a4", t0), WithdrawOutcome::Withdrawn);
        assert_eq!(state.status(t0).active_by_class["model_work"], 1);
        // A claimed dispatch cannot be withdrawn: its launch may be live.
        assert_eq!(
            state.withdraw("a2", t0),
            WithdrawOutcome::Claimed,
            "a claimed dispatch cannot be withdrawn: its launch may be live"
        );
        assert_eq!(state.status(t0).runs["run-a"].settled_micros, 0);
    }

    // C3: depth, session and reservation are self-reported over a socket.
    #[test]
    fn a_child_cannot_reset_the_depth_cap_by_claiming_zero() {
        let mut state = state();
        let t0 = Instant::now();
        // limits(): max_agent_depth = 2. Parents wait so the session cap
        // does not queue their children.
        assert!(granted(state.request(&req("root", "run-a", "tab-a"), t0)));
        wait_bound(&mut state, "root", 501, t0);
        assert!(granted(
            state.request(&child("kid", "run-a", "tab-a", "root", 1), t0)
        ));
        wait_bound(&mut state, "kid", 502, t0);
        assert_eq!(state.depth_of("kid"), Some(1));
        assert!(granted(
            state.request(&child("deep", "run-a", "tab-a", "kid", 2), t0)
        ));
        assert_eq!(state.depth_of("deep"), Some(2));
        // A grandchild that lies about its depth is measured against its
        // parent's recorded depth, not its own claim.
        let liar = child("liar", "run-a", "tab-a", "deep", 0);
        assert!(matches!(
            state.request(&liar, t0),
            Decision::Refused {
                code: Refusal::DepthExceeded,
                ..
            }
        ));
        // Honest depth from a known parent is recorded as derived.
        let honest = child("honest", "run-a", "tab-a", "root", 9);
        assert!(granted(state.request(&honest, t0)));
        assert_eq!(state.depth_of("honest"), Some(1), "derived, not claimed");
    }

    #[test]
    fn a_hostile_reservation_cannot_wrap_or_credit_the_budget() {
        let mut state = AdmissionState::new(limits());
        let t0 = Instant::now();
        state.register_run(
            &RunRegistration {
                run_id: "run-a".into(),
                session_id: "tab-a".into(),
                budget_micros: Some(1_000),
                max_agents: Some(10),
                max_depth: Some(3),
            },
            t0,
        );
        let mut negative = req("negative", "run-a", "tab-a");
        negative.reserve_micros = -1_000_000;
        assert!(
            matches!(
                state.request(&negative, t0),
                Decision::Refused {
                    code: Refusal::BudgetExceeded,
                    ..
                }
            ),
            "a negative reservation would credit the run"
        );
        let mut huge = req("huge", "run-a", "tab-a");
        huge.reserve_micros = i64::MAX;
        assert!(matches!(
            state.request(&huge, t0),
            Decision::Refused {
                code: Refusal::BudgetExceeded,
                ..
            }
        ));
        // Neither attempt took a seat or moved the ledger.
        let status = state.status(t0);
        assert_eq!(status.runs["run-a"].admitted_total, 0);
        assert_eq!(status.runs["run-a"].reserved_micros, 0);
        // A saturated settlement never wraps into a run that spent nothing.
        let mut ok = req("ok", "run-a", "tab-a");
        ok.reserve_micros = 10;
        assert!(granted(state.request(&ok, t0)));
        state.release("ok", t0);
        state.settle("ok", Some(i64::MAX), t0);
        assert!(state.status(t0).runs["run-a"].settled_micros > 0);
    }

    // C1: the daemon used to unlink its socket under a run that was
    // merely between dispatches.
    #[test]
    fn a_run_between_dispatches_is_not_idle() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        state.release("d1", t0);
        state.settle("d1", Some(1), t0);
        assert!(
            state.dispatches.is_empty(),
            "the dispatch is settled and gone"
        );
        assert!(
            !state.is_idle(),
            "run-a is registered and unfinished: it is verifying, not absent"
        );
        // The root runner reports the run over; now the daemon may exit.
        assert!(state.finish_run("run-a").applied());
        assert!(state.finish_run("run-b").applied());
        assert!(state.finish_run("run-c").applied());
        assert_eq!(state.finish_run("run-unknown"), LifecycleOutcome::Unknown);
        assert!(state.is_idle());
        // Reconcile reaps the terminal rows; a cancelled run is terminal.
        state.reconcile(t0, &|_pid| true);
        assert!(state.status(t0).runs.is_empty());
        // A run that never reports finished still stops holding the
        // daemon open once its root runner has been silent long enough.
        state.register_run(
            &RunRegistration {
                run_id: "run-z".into(),
                session_id: "tab-z".into(),
                budget_micros: None,
                max_agents: None,
                max_depth: None,
            },
            t0,
        );
        assert!(!state.is_idle());
        state.reconcile(t0 + RUN_ABANDON_GRACE + Duration::from_secs(60), &|_pid| {
            true
        });
        assert!(state.is_idle(), "an abandoned run cannot pin the daemon");
    }

    #[test]
    fn resource_classes_are_scheduled_separately() {
        let mut state = state();
        let t0 = Instant::now();
        let mut heavy = req("h1", "run-a", "tab-a");
        heavy.resource = ResourceClass::HeavyLocal;
        assert!(granted(state.request(&heavy, t0)));
        let mut heavy2 = req("h2", "run-b", "tab-b");
        heavy2.resource = ResourceClass::HeavyLocal;
        assert!(matches!(
            state.request(&heavy2, t0),
            Decision::Queued { .. }
        ));
        // A model worker is not blocked by the heavy-command cap.
        assert!(granted(state.request(&req("m1", "run-b", "tab-b"), t0)));
        let mut training = req("t1", "run-c", "tab-c");
        training.resource = ResourceClass::Training;
        assert!(granted(state.request(&training, t0)));
        assert!(!state.is_idle());
    }

    // A3: `heavy_local` and `indexing` come out of ONE cap. Counting
    // them apart let each fill `max_heavy_commands` on its own, so the
    // machine ran twice the configured local load and `over_admitted`
    // never mentioned indexing at all.
    #[test]
    fn classes_that_share_a_cap_are_counted_against_it_together() {
        let mut state = AdmissionState::new(ConcurrencyLimits {
            max_heavy_commands: Some(2),
            ..limits()
        });
        let t0 = Instant::now();
        for (run, session) in [("run-a", "tab-a"), ("run-b", "tab-b")] {
            state.register_run(
                &RunRegistration {
                    run_id: run.into(),
                    session_id: session.into(),
                    budget_micros: None,
                    max_agents: None,
                    max_depth: None,
                },
                t0,
            );
        }
        let local = |id: &str, class: ResourceClass| DispatchRequest {
            resource: class,
            ..req(id, "run-a", "tab-a")
        };
        // Two heavy commands fill the cap of two.
        assert!(granted(
            state.request(&local("h1", ResourceClass::HeavyLocal), t0)
        ));
        assert!(granted(
            state.request(&local("h2", ResourceClass::HeavyLocal), t0)
        ));
        // Indexing shares that cap, so the next two queue — they do not
        // get a second cap's worth of the same machine.
        assert!(matches!(
            state.request(&local("i1", ResourceClass::Indexing), t0),
            Decision::Queued { .. }
        ));
        assert!(matches!(
            state.request(&local("i2", ResourceClass::Indexing), t0),
            Decision::Queued { .. }
        ));
        let status = state.status(t0);
        assert_eq!(status.active_by_class["heavy_local"], 2);
        assert_eq!(status.active_by_class.get("indexing"), None);
        assert_eq!(status.queued, 2);
        assert_eq!(status.over_admitted, 0);
        // One heavy command ends and an indexing job takes its place —
        // one in, one out, the group total unchanged.
        state.release("h1", t0);
        state.settle("h1", Some(0), t0);
        assert_eq!(
            state.request(&local("i1", ResourceClass::Indexing), t0),
            Decision::Granted
        );
        let status = state.status(t0);
        assert_eq!(status.active_by_class["heavy_local"], 1);
        assert_eq!(status.active_by_class["indexing"], 1);
        assert_eq!(status.over_admitted, 0);
        // And a cap that IS exceeded counts both classes towards the
        // overshoot, instead of showing half of it.
        state.set_max_over_admitted(None);
        bind_live(&mut state, "i1", 6001, t0);
        assert_eq!(
            state.mark_waiting("i1", t0, &alive),
            WaitOutcome::Waiting,
            "the seat comes back and the queued job takes it"
        );
        let status = state.status(t0);
        assert_eq!(status.active_by_class["heavy_local"], 1);
        assert_eq!(
            status.active_by_class["indexing"], 1,
            "the queued indexing job took the waiting one's seat"
        );
        assert_eq!(status.queued, 0);
        assert_eq!(state.resume("i1", t0), ResumeOutcome::Resumed);
        assert_eq!(
            state.status(t0).over_admitted,
            1,
            "the resumed indexing job overshoots the group's cap, and it shows"
        );
    }

    // A4: a dispatch drained from the queue holds a seat before anybody
    // claims it. The hard limits are not re-checked when the caller
    // finally polls, so cancellation has to be: a cancelled run used to
    // get `Granted` and launch a worker.
    #[test]
    fn a_dispatch_cancelled_while_it_waited_for_a_seat_is_not_granted() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("a1", "run-a", "tab-a"), t0)));
        assert!(granted(state.request(&req("a2", "run-a", "tab-a"), t0)));
        assert!(matches!(
            state.request(&req("a3", "run-a", "tab-a"), t0),
            Decision::Queued { .. }
        ));
        // A seat frees, so a3 is drained in — admitted, unclaimed.
        state.release("a1", t0);
        state.settle("a1", Some(0), t0);
        assert_eq!(state.status(t0).active_by_class["model_work"], 2);
        // The run is cancelled before its caller polls again.
        state.cancel_run("run-a", t0);
        assert!(matches!(
            state.request(&req("a3", "run-a", "tab-a"), t0),
            Decision::Refused {
                code: Refusal::RunCancelled,
                ..
            }
        ));
        // And the seat it was holding came back with it.
        assert_eq!(
            state.status(t0).active_by_class.get("model_work"),
            Some(&1),
            "the unclaimed seat is freed, not left for lease grace"
        );
    }

    // A14: a request that was never launched is not a dispatch that ran.
    // Withdrawing a drained-but-unclaimed one used to settle it, which
    // spent one of the run's aggregate agent slots for ever and
    // remembered the ID as finished so it could never be asked for again.
    #[test]
    fn withdrawing_an_unclaimed_dispatch_gives_back_its_agent_slot() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("a1", "run-a", "tab-a"), t0)));
        assert!(granted(state.request(&req("a2", "run-a", "tab-a"), t0)));
        assert!(matches!(
            state.request(&req("a3", "run-a", "tab-a"), t0),
            Decision::Queued { .. }
        ));
        state.release("a1", t0);
        state.settle("a1", Some(0), t0);
        let admitted = state.status(t0).runs["run-a"].admitted_total;
        assert_eq!(admitted, 3, "a3 drained in and counted");
        assert_eq!(state.withdraw("a3", t0), WithdrawOutcome::Withdrawn);
        let run = &state.status(t0).runs["run-a"];
        assert_eq!(
            run.admitted_total, 2,
            "a request nobody launched does not spend an agent slot"
        );
        assert_eq!(run.settled_micros, 0, "and settles nothing");
        // The ID is free again: it was never a dispatch that ran.
        assert_eq!(
            state.request(&req("a3", "run-a", "tab-a"), t0),
            Decision::Granted
        );
    }

    // A13: the moment a PID was checked alive is evidence with an age,
    // and both the snapshot and every signal handed over carry it.
    #[test]
    fn a_bound_process_is_visible_with_the_age_of_its_liveness_check() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        assert!(state.status(t0).bound_processes.is_empty());
        bind_live(&mut state, "d1", 4242, t0);
        let later = t0 + Duration::from_secs(30);
        assert_eq!(
            state.status(later).bound_processes["d1"],
            BoundProcess {
                pid: 4242,
                bound_for_secs: 30
            }
        );
        let signals = state.cancel_dispatch("d1", later);
        assert_eq!(signals[0].bound_at, t0, "the signal names its evidence");
    }

    // A7: the ladder only advances on a delivery the OS took. A step the
    // caller could not deliver comes back, so the dispatch is asked
    // again instead of being recorded as asked and never told.
    #[test]
    fn an_undelivered_signal_is_offered_again_next_reconcile() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        bind_live(&mut state, "d1", 4242, t0);
        state.cancel_dispatch("d1", t0);
        // Nothing is re-sent while the grace period runs...
        assert!(state.reconcile(t0, &alive).to_signal.is_empty());
        // ...unless the terminate never actually went.
        state.signal_undelivered("d1", Signal::Terminate);
        assert_eq!(
            signalled(&state.reconcile(t0, &alive)),
            vec![("d1".to_string(), 4242, Signal::Terminate)]
        );
        // Giving back a step nobody is on changes nothing.
        state.signal_undelivered("d1", Signal::Kill);
        assert!(state.reconcile(t0, &alive).to_signal.is_empty());
    }

    #[test]
    fn local_gate_round_trips_through_the_trait() {
        let gate = LocalGate::new(limits(), crate::ledger::now_rfc3339);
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

    // ---- the Training lease (SPEC §17, §23) ----

    fn idle_state(training_when_idle: bool) -> AdmissionState {
        let mut limits = limits();
        limits.training_when_idle = training_when_idle;
        let mut state = AdmissionState::new(limits);
        let t = Instant::now();
        for (run, session) in [("run-a", "tab-a"), ("run-b", "tab-b"), ("learn-1", "me")] {
            state.register_run(
                &RunRegistration {
                    run_id: run.into(),
                    session_id: session.into(),
                    budget_micros: None,
                    max_agents: None,
                    max_depth: None,
                },
                t,
            );
        }
        state
    }

    fn training(dispatch: &str, run: &str, session: &str) -> DispatchRequest {
        let mut request = req(dispatch, run, session);
        request.resource = ResourceClass::Training;
        request
    }

    fn alive_all(_: u32) -> bool {
        true
    }

    #[test]
    fn a_second_training_request_is_refused_at_once_naming_the_holder() {
        let mut state = idle_state(false);
        let t = Instant::now();
        let first = state.request_training(
            &training("learn-1", "learn-1", "me"),
            4242,
            "2026-10-10T10:00:00Z",
            t,
            &alive_all,
        );
        assert_eq!(first, TrainingDecision::Granted);
        let second = state.request_training(
            &training("learn-2", "run-a", "tab-a"),
            4343,
            "2026-10-10T10:05:00Z",
            t,
            &alive_all,
        );
        assert_eq!(
            second,
            TrainingDecision::Busy {
                holder: Some(TrainingHolder {
                    pid: Some(4242),
                    started_at: "2026-10-10T10:00:00Z".into(),
                })
            },
            "refused, not queued, with the holder's pid and start time"
        );
        assert_eq!(state.status(t).queued, 0, "nothing waits behind the holder");
        // The ordinary request path still queues at the same cap.
        assert!(matches!(
            state.request(&training("queued", "run-b", "tab-b"), t),
            Decision::Queued { .. }
        ));
    }

    #[test]
    fn ending_training_gives_the_lease_back() {
        let mut state = idle_state(false);
        let t = Instant::now();
        state.request_training(
            &training("learn-1", "learn-1", "me"),
            1,
            "then",
            t,
            &alive_all,
        );
        state.end_training("learn-1", "learn-1", t);
        assert_eq!(
            state.request_training(
                &training("learn-2", "run-a", "tab-a"),
                2,
                "now",
                t,
                &alive_all
            ),
            TrainingDecision::Granted
        );
    }

    #[test]
    fn a_crashed_holder_s_lease_expires_by_pid_liveness() {
        let mut state = idle_state(false);
        let t = Instant::now();
        state.request_training(
            &training("learn-1", "learn-1", "me"),
            999_001,
            "then",
            t,
            &alive_all,
        );
        // The holder's pid is gone: a dead-pid fixture lease.
        let dead = |pid: u32| pid != 999_001;
        assert_eq!(
            state.request_training(&training("learn-2", "run-a", "tab-a"), 2, "now", t, &dead),
            TrainingDecision::Granted,
            "the dead holder's seat is freed by the next request"
        );
    }

    fn agent(state: &mut AdmissionState, dispatch: &str, run: &str, session: &str, pid: u32) {
        let t = Instant::now();
        assert_eq!(
            state.request(&req(dispatch, run, session), t),
            Decision::Granted
        );
        assert_eq!(
            state.bind(dispatch, Some("agent"), Some(pid), t, &alive_all),
            BindOutcome::Bound
        );
    }

    #[test]
    fn training_when_idle_defers_to_another_sessions_agents() {
        let mut state = idle_state(true);
        agent(&mut state, "d1", "run-a", "tab-a", 77);
        let t = Instant::now();
        assert_eq!(
            state.request_training(
                &training("learn-1", "learn-1", "me"),
                1,
                "now",
                t,
                &alive_all
            ),
            TrainingDecision::NotIdle { agents: 1 }
        );
        assert_eq!(
            state
                .status(t)
                .active_by_class
                .get("training")
                .copied()
                .unwrap_or(0),
            0,
            "a deferral holds nothing"
        );
    }

    #[test]
    fn the_calling_sessions_own_agents_do_not_count_as_busy() {
        let mut state = idle_state(true);
        agent(&mut state, "mine", "learn-1", "me", 78);
        let t = Instant::now();
        assert_eq!(
            state.request_training(
                &training("learn-1", "learn-1", "me"),
                1,
                "now",
                t,
                &alive_all
            ),
            TrainingDecision::Granted
        );
    }

    #[test]
    fn a_dead_pid_agent_lease_does_not_defer_the_cycle() {
        let mut state = idle_state(true);
        agent(&mut state, "d1", "run-a", "tab-a", 999_002);
        let t = Instant::now();
        let dead = |pid: u32| pid != 999_002;
        assert_eq!(
            state.request_training(&training("learn-1", "learn-1", "me"), 1, "now", t, &dead),
            TrainingDecision::Granted
        );
    }

    #[test]
    fn with_the_setting_off_other_sessions_agents_do_not_defer() {
        let mut state = idle_state(false);
        agent(&mut state, "d1", "run-a", "tab-a", 79);
        let t = Instant::now();
        assert_eq!(
            state.request_training(
                &training("learn-1", "learn-1", "me"),
                1,
                "now",
                t,
                &alive_all
            ),
            TrainingDecision::Granted
        );
    }
}
