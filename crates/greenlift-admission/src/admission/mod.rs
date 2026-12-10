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
//! tabs. The gate implementations (`gate`, `local_gate`) are the boundary
//! that supplies both. Each child module holds one job of the state machine
//! as an `impl AdmissionState` block; the state's internals stay here.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::{Duration, Instant};

use greenlift_policy::policy::ConcurrencyLimits;

mod decision;
mod gate;
mod groups;
mod lifecycle;
mod local_gate;
mod native;
mod orphan;
mod reconcile;
mod status;
mod training;
mod wire;
mod write_lease;
pub use gate::{Gate, GateError};
pub use groups::{GroupBinding, GroupChange, GroupReport, GroupSignal};
pub use local_gate::{lock_releasing_orphans, LocalGate};
pub use native::{
    AgentStatus, AgentUsage, BindNativeOutcome, BoundOutcome, ClaimOutcome, NativeAnswer,
    NativeAsk, NativeProgress, NativeState, RegisterOutcome, StopNativeOutcome, StoppedOutcome,
    StoppedReport, WorktreeOutcome,
};
pub use orphan::{
    read_journal as read_orphan_journal, released_dispatches as released_orphans, HeldOrphan,
    NoFence, OrphanEffects, OrphanFence, OrphanRegistration, OrphanReport,
};
pub use status::{
    enforcement_line, BoundProcess, Enforcement, LeasedAgentBinding, Provenance, RunStatus,
    StatusSnapshot,
};
pub use wire::{
    AgentSettleOutcome, BindOutcome, Decision, DispatchRequest, DispatchSource, HeartbeatStatus,
    LifecycleOutcome, PendingSignal, ReconcileReport, Refusal, ReleaseWriteOutcome, ResourceClass,
    ResumeOutcome, RunRegistration, Signal, TrainingDecision, TrainingHolder, WaitOutcome,
    WithdrawOutcome, WriteLeaseOutcome,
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

    /// The cap a class is scheduled against; `None` for a class with no
    /// count cap. Heavy local work is capped by greengate's slot queue (or
    /// by nothing with `hostSlots 0`), never here.
    fn of(class: ResourceClass) -> Option<Self> {
        match class {
            ResourceClass::ModelWork => Some(CapGroup::Remote),
            ResourceClass::Indexing => Some(CapGroup::Local),
            ResourceClass::HeavyLocal => None,
            ResourceClass::Training => Some(CapGroup::Training),
        }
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
pub struct SharedSeat {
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
pub struct SpendBooked {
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
    pub fn track_shared_spend(&mut self) {
        self.spend_journal.get_or_insert_with(Vec::new);
    }

    /// The settles journalled since the last call.
    pub fn take_spend_journal(&mut self) -> Vec<SpendBooked> {
        self.spend_journal
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// The agent dispatches that hold a seat, for the shared state to
    /// mirror. Local classes (heavy, indexing, training) bound this
    /// machine only and are not listed.
    pub fn shared_seats(&self) -> Vec<SharedSeat> {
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
    pub fn has_dispatch(&self, dispatch_id: &str) -> bool {
        self.dispatches.contains_key(dispatch_id)
    }

    /// The caller was told `Granted` for `dispatch_id`, and the shared
    /// state then refused its seat: turn it back into an unclaimed
    /// admission, which keeps its local seat, stays withdrawable and asks
    /// again at the caller's next poll. Acts only on a claimed dispatch
    /// that nothing is bound to yet; answers whether it did.
    pub fn unclaim(&mut self, dispatch_id: &str, now: Instant) -> bool {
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
    pub fn revoke_grant(&mut self, dispatch_id: &str, now: Instant) -> bool {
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
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn limits() -> ConcurrencyLimits {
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

    pub(super) fn state() -> AdmissionState {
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

    pub(super) fn req(dispatch: &str, run: &str, session: &str) -> DispatchRequest {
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

    pub(super) fn child(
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

    pub(super) fn granted(decision: Decision) -> bool {
        decision == Decision::Granted
    }

    /// A process table that says yes. Liveness is a callback precisely so
    /// the §23 scenarios need no real processes.
    pub(super) fn alive(_pid: u32) -> bool {
        true
    }

    /// What a reconcile handed over to signal, as a comparable triple.
    pub(super) fn signalled(report: &ReconcileReport) -> Vec<(String, u32, Signal)> {
        report
            .to_signal
            .iter()
            .map(|pending| (pending.dispatch_id.clone(), pending.pid, pending.signal))
            .collect()
    }

    /// Bind a live process to a dispatch. `mark_waiting` needs one (C8),
    /// and so does anything that reconciles against the process table.
    pub(super) fn bind_live(state: &mut AdmissionState, dispatch_id: &str, pid: u32, now: Instant) {
        assert_eq!(
            state.bind(dispatch_id, None, Some(pid), now, &alive),
            BindOutcome::Bound,
            "{dispatch_id} binds"
        );
    }

    /// Claim the waiting seat-back, with the bind it now requires.
    pub(super) fn wait_bound(
        state: &mut AdmissionState,
        dispatch_id: &str,
        pid: u32,
        now: Instant,
    ) {
        bind_live(state, dispatch_id, pid, now);
        assert_eq!(
            state.mark_waiting(dispatch_id, now, &alive),
            WaitOutcome::Waiting,
            "{dispatch_id} waits"
        );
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

    pub(super) fn training(dispatch: &str, run: &str, session: &str) -> DispatchRequest {
        let mut request = req(dispatch, run, session);
        request.resource = ResourceClass::Training;
        request
    }
}
