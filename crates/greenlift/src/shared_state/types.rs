//! The plain public types the [`super::SharedState`] trait speaks: who
//! holds a thing, which thing, the fence that proves the hold is current,
//! the shared half's answers, and the spend and publish records an
//! external primary keeps. None of them is a handle or borrows one.

use greenlift_core::ids::RunId;
use greenlift_core::money::MicroUsd;
use greenlift_policy::policy::{
    AutoPromote, AutoPromoteOff, RoutingEnvelope, RoutingOff, TrustGrant,
};
use greenlift_programme::programme::claim::Contest;
use serde::Serialize;

/// What kind of caller a [`Principal`] is (an-t12): the person's own
/// machine, a long-lived node with its own certificate, or one task's pod.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PrincipalKind {
    Operator,
    Node,
    Task,
}

/// Who holds a lease or a claim (an-t11's `holder`, an-t12's principal).
/// Distinct from [`greenlift_programme::programme::claim::Holder`], which is how a claim
/// file reads back.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct Principal {
    pub kind: PrincipalKind,
    pub id: String,
}

impl Principal {
    pub fn operator(id: impl Into<String>) -> Self {
        Self {
            kind: PrincipalKind::Operator,
            id: id.into(),
        }
    }

    pub fn node(id: impl Into<String>) -> Self {
        Self {
            kind: PrincipalKind::Node,
            id: id.into(),
        }
    }

    pub fn task(id: impl Into<String>) -> Self {
        Self {
            kind: PrincipalKind::Task,
            id: id.into(),
        }
    }

    /// How a line names this holder to a person: a task whole, as
    /// `task:<scope>`; any other by the first 8 characters of its id.
    pub fn label(&self) -> String {
        match self.kind {
            PrincipalKind::Task => format!("{}{}", super::node::TASK_HOLDER_PREFIX, self.id),
            PrincipalKind::Operator | PrincipalKind::Node => self.id.chars().take(8).collect(),
        }
    }
}

/// One held thing, named the way the primary keys its row.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceId {
    /// A coordinator seat for one dispatch on one node.
    Seat { node: String, dispatch: String },
    /// A programme ticket: repository key, programme slug, ticket id.
    Ticket {
        repo_key: String,
        slug: String,
        id: String,
    },
    /// A successor intent claimed by the run minted for it.
    Intent(String),
    /// A programme event: repository key, programme slug, event key.
    Event {
        repo_key: String,
        slug: String,
        key: String,
    },
    /// A live decision grant, keyed by the run whose decision is being
    /// answered. An implementation that records no principal for the answer
    /// names that run, as a task, as the holder: the run being answered,
    /// not the answerer. Never claimed, renewed or released as a lease.
    Decision(RunId),
}

impl std::fmt::Display for ResourceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ResourceId::Seat { node, dispatch } => write!(f, "seat:{node}/{dispatch}"),
            ResourceId::Ticket { repo_key, slug, id } => {
                write!(f, "ticket:{repo_key}/{slug}/{id}")
            }
            ResourceId::Intent(id) => write!(f, "intent:{id}"),
            ResourceId::Decision(run) => write!(f, "decision:{run}"),
            ResourceId::Event {
                repo_key,
                slug,
                key,
            } => write!(f, "event:{repo_key}/{slug}/{key}"),
        }
    }
}

/// The fence of one hold (an-t11): every acquire bumps `epoch`, and a
/// holder write carries the token so a stale one is refused with
/// [`super::SharedStateError::LeaseLost`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaseToken {
    pub resource: ResourceId,
    pub holder: Principal,
    pub epoch: u64,
    /// Unix seconds by the primary's clock; `None` where nothing expires
    /// (a single node's own seats).
    pub expires_at: Option<i64>,
}

/// Money set aside for one dispatch under its seat (an-t10, an-t11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reservation {
    pub id: String,
    pub seat: LeaseToken,
    pub amount: MicroUsd,
}

/// How a settle was booked. A settle is never refused: a stale seat makes
/// it a true-up of the expired booking (an-t11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settlement {
    Booked,
    TrueUp,
}

/// The part of the global daily cap this node may spend without asking
/// (an-t10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Slice {
    /// No shared cap: a single node's own `[spending]` ceiling, checked
    /// where it always was, is the only bound.
    Unbounded,
    /// A grant for the current UTC day.
    Granted {
        remaining: MicroUsd,
        /// Unix seconds, 00:00 UTC of the next day.
        valid_until: i64,
    },
}

/// Whether the node is talking to its primary (an-t10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    Online,
    /// The primary is unreachable and the node runs on its slice and cache:
    /// one run at a time, claims fail closed, publish rows queue.
    Degraded {
        reason: String,
    },
}

/// One append-only row a node publishes, keyed for idempotent replay by
/// node and per-node sequence (an-t01, an-t10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishRow {
    pub node: String,
    pub seq: u64,
    pub table: String,
    pub payload: String,
}

/// One request for a programme ticket, as the primary keys it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TicketRequest {
    pub repo_key: String,
    pub slug: String,
    pub id: String,
    pub holder: Principal,
    pub contest: Contest,
}

impl TicketRequest {
    /// The resource the request names.
    pub fn resource(&self) -> ResourceId {
        ResourceId::Ticket {
            repo_key: self.repo_key.clone(),
            slug: self.slug.clone(),
            id: self.id.clone(),
        }
    }
}

/// The shared half's answer to a ticket request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TicketAnswer {
    /// No shared half: the node's claim file decides, and
    /// [`super::SharedState::grant_ticket`] fences a claim it wrote.
    NodeDecides,
    /// The primary granted the hold; the node writes its claim file next.
    Granted(LeaseToken),
    /// Another holder has it.
    Held { holder: Principal, age_secs: u64 },
}

/// The shared half's answer to an intent claim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IntentAnswer {
    /// This run may claim it; the node's ledger writes the claim next.
    Granted,
    /// Another run holds it.
    HeldBy { run: RunId },
}

/// The shared half's answer to answering a decision (keyed by its run).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecisionGrant {
    Granted,
    /// Another answerer holds the decision: said as such, never as "no
    /// open decision".
    HeldElsewhere,
}

/// How long an implementation that holds a decision grant keeps it when
/// the answer never lands (the holder died before releasing). After this
/// many seconds the next [`DecisionGrant`] request is `Granted` again.
/// `LocalState` holds no grant, so it never lapses one.
pub const DECISION_GRANT_TTL_SECS: i64 = 10 * 60;

/// The learned registry's active pointer, as the shared half knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pointer {
    /// No shared pointer: the node's pointer files are the truth.
    NodeDecides,
    Shared(Option<String>),
}

/// What a shared pointer swap came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Swap {
    /// No shared pointer: the node compares and swaps its own files.
    NodeDecides,
    /// The shared pointer moved; the node promotes locally next.
    Swapped,
}

/// What a publish came to: rows taken now, rows already known (a replay),
/// rows queued for later, and the highest sequence the sink holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PublishReceipt {
    pub accepted: u64,
    pub duplicates: u64,
    pub queued: u64,
    pub through_seq: Option<u64>,
}

/// One write of the machine settings, as plain values (an-t20). Each is one
/// of the writes the settings file took before the trait had a settings
/// write; a client applies it to the shared settings, `LocalState` to the
/// node's file under the lock `greenlift trust grant` always took.
#[derive(Debug, Clone, PartialEq)]
pub enum SettingsEdit {
    /// `[trust."<key>"]`: one exact policy (`greenlift trust grant --key`).
    GrantTrust { key: String, record: TrustGrant },
    /// `[trust_repos."<repo_key>"]`: the repository, once (`greenlift trust
    /// grant`).
    GrantRepository {
        repo_key: String,
        record: TrustGrant,
    },
    /// `[learning] auto_promote`; `when: IfAbsent` leaves a grant or an `off`
    /// tombstone already there alone (the installer).
    SetAutoPromote {
        grant: AutoPromote,
        when: SettingsWhen,
    },
    /// `[learning]`: the grant removed, the `off` tombstone recorded.
    AutoPromoteOff(AutoPromoteOff),
    /// `[session_routing] envelope`; `when` as above.
    SetRoutingEnvelope {
        envelope: RoutingEnvelope,
        when: SettingsWhen,
    },
    /// `[session_routing]`: the envelope removed, the `off` tombstone
    /// recorded.
    RoutingOff(RoutingOff),
}

/// Whether a [`SettingsEdit`] that records a grant replaces what is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsWhen {
    /// Record it, replacing a grant or an `off` tombstone (the person's own command).
    Always,
    /// Record it only when there is neither (the installer).
    IfAbsent,
}

/// What a [`SettingsEdit`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SettingsWrite {
    /// The settings changed. `false` when the key was already granted, or
    /// an `IfAbsent` write found a grant or a tombstone.
    pub written: bool,
    /// An `off` edit removed a grant or an envelope that was there.
    pub removed: bool,
}

/// What kind of thing a [`Hold`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HoldKind {
    Seat,
    Ticket,
    Intent,
    Event,
    Decision,
}

/// One live hold, as a read-only view lists it. A field is `None` where
/// the implementation cannot say (a claim file has no epoch). Times are
/// unix seconds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Hold {
    pub kind: HoldKind,
    pub resource: ResourceId,
    pub holder: Principal,
    pub node: Option<String>,
    pub epoch: Option<u64>,
    pub acquired_at: Option<i64>,
    pub renewed_at: Option<i64>,
    pub expires_at: Option<i64>,
}

impl ResourceId {
    /// The kind of hold this resource is: the variant decides it.
    pub fn kind(&self) -> HoldKind {
        match self {
            ResourceId::Seat { .. } => HoldKind::Seat,
            ResourceId::Ticket { .. } => HoldKind::Ticket,
            ResourceId::Intent(_) => HoldKind::Intent,
            ResourceId::Event { .. } => HoldKind::Event,
            ResourceId::Decision(_) => HoldKind::Decision,
        }
    }
}

impl Hold {
    /// A hold on `resource`; its `kind` is derived from the resource, so the
    /// two never disagree.
    pub fn new(resource: ResourceId, holder: Principal) -> Self {
        Self {
            kind: resource.kind(),
            resource,
            holder,
            node: None,
            epoch: None,
            acquired_at: None,
            renewed_at: None,
            expires_at: None,
        }
    }

    pub fn with_node(mut self, node: impl Into<String>) -> Self {
        self.node = Some(node.into());
        self
    }

    pub fn with_epoch(mut self, epoch: u64) -> Self {
        self.epoch = Some(epoch);
        self
    }

    pub fn with_acquired_at(mut self, at: i64) -> Self {
        self.acquired_at = Some(at);
        self
    }

    pub fn with_renewed_at(mut self, at: i64) -> Self {
        self.renewed_at = Some(at);
        self
    }

    pub fn with_expires_at(mut self, at: i64) -> Self {
        self.expires_at = Some(at);
        self
    }
}

/// The live holds an implementation lists. `complete` is whether it
/// answers for every node (`false` for a node's own view).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Holds {
    pub holds: Vec<Hold>,
    pub complete: bool,
}

impl Holds {
    pub fn new(holds: Vec<Hold>, complete: bool) -> Self {
        Self { holds, complete }
    }

    pub fn with_holds(mut self, holds: Vec<Hold>) -> Self {
        self.holds = holds;
        self
    }

    pub fn with_complete(mut self, complete: bool) -> Self {
        self.complete = complete;
        self
    }
}
