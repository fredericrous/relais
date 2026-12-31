//! The node half of each shared operation: the local write on the handles
//! the caller holds (the ledger, the claim store, the registry), composed
//! with the shared half the [`SharedState`] implementation answers in plain
//! values.
//!
//! Every function runs in one order: the shared half first, then the local
//! write, then one release when the local step refuses after a shared
//! grant. Under [`super::LocalState`] the shared half grants or says the
//! node decides, so each function runs exactly the code the trait method
//! ran before it lost its handles.
//!
//! A failed release never replaces the local answer: a refusal is returned
//! as it is (the release failure is one line on stderr), and a local error
//! comes back as
//! [`NodeError::Compensation`] with the release failure beside it.
//! An unreleased shared hold ends by its TTL (tickets) or a `replacing`
//! claim (intents).
//!
//! This module is public because the CLI is a separate binary target. It
//! is greenlift's own: a closed client implements [`SharedState`], never these.

use std::io::Write as _;
use std::path::PathBuf;

use super::tick::{self, NodeSession, TicketRef};
use super::types::{
    DecisionGrant, Hold, IntentAnswer, LeaseToken, Pointer, Principal, PrincipalKind, ResourceId,
    Swap, TicketAnswer, TicketRequest,
};
use super::{Selection, SharedState, SharedStateError, TASK_SCOPE_VAR};
use greenlift_core::ids::RunId;
use greenlift_core::money::MicroUsd;
use greenlift_core::procs::LockFile;
use greenlift_ledger::{
    Claim, DecisionAnswer, IntentState, Ledger, NewIntent, SuccessorIntent, SuccessorProcess,
};
use greenlift_programme::programme::claim::{
    held, ClaimError, ClaimKey, ClaimRecord, Contest, Holder, Kind, Pass, Store, Taken, LOCK_WAIT,
};
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::load::has_origin;
use greenlift_programme::programme::merge_driver::shell_quote;
use greenlift_routing::learn::cycle::{PointerRefusal, PointerWrites};
use greenlift_routing::learn::registry::{ArtifactError, EvaluatedArtifact, Registry};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// Why a node function did not do what it was asked: the shared
/// half's own refusal, or a failure of the node's own files and ledger.
///
/// This is greenlift's type, not the closed client's: a client implements
/// [`SharedState`] and returns [`SharedStateError`] only. The ledger,
/// claim and registry errors below are what the node half adds around it.
#[derive(Debug)]
pub enum NodeError {
    /// The shared half answered with an error. Transparent: it displays and
    /// chains as the wrapped error does.
    Shared(SharedStateError),
    /// A local lock could not be taken (not held by another: it failed).
    Lock {
        path: PathBuf,
        cause: std::io::Error,
    },
    /// The node's own ledger.
    Ledger(greenlift_ledger::LedgerError),
    /// The programme claim store.
    Claim(greenlift_programme::programme::claim::ClaimError),
    /// The learned-artifact registry.
    Registry(greenlift_routing::learn::registry::ArtifactError),
    /// The local step failed after a shared grant, and giving the shared
    /// hold back failed too. `local` is what the caller would have seen
    /// alone; `release` is why the shared hold is still there.
    Compensation {
        local: Box<NodeError>,
        release: Box<NodeError>,
    },
}

impl std::fmt::Display for NodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NodeError::Shared(e) => write!(f, "{e}"),
            NodeError::Lock { path, cause } => {
                write!(f, "cannot lock {}: {cause}", path.display())
            }
            NodeError::Ledger(e) => write!(f, "{e}"),
            NodeError::Claim(e) => write!(f, "{e}"),
            NodeError::Registry(e) => write!(f, "{e}"),
            NodeError::Compensation { local, release } => write!(
                f,
                "{local} (and the shared hold could not be given back: {release})"
            ),
        }
    }
}

impl std::error::Error for NodeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            NodeError::Shared(e) => e.source(),
            NodeError::Lock { cause, .. } => Some(cause),
            NodeError::Ledger(e) => Some(e),
            NodeError::Claim(e) => Some(e),
            NodeError::Registry(e) => Some(e),
            NodeError::Compensation { local, .. } => Some(local.as_ref()),
        }
    }
}

impl From<SharedStateError> for NodeError {
    fn from(e: SharedStateError) -> Self {
        NodeError::Shared(e)
    }
}

impl From<greenlift_ledger::LedgerError> for NodeError {
    fn from(e: greenlift_ledger::LedgerError) -> Self {
        NodeError::Ledger(e)
    }
}

impl From<greenlift_programme::programme::claim::ClaimError> for NodeError {
    fn from(e: greenlift_programme::programme::claim::ClaimError) -> Self {
        NodeError::Claim(e)
    }
}

impl From<greenlift_routing::learn::registry::ArtifactError> for NodeError {
    fn from(e: greenlift_routing::learn::registry::ArtifactError) -> Self {
        NodeError::Registry(e)
    }
}

/// One request to take a programme ticket as `work`: the input of
/// [`claim_ticket`], which turns it into a [`TicketRequest`] for the
/// shared half and keeps the claim file's own fields (`closed`,
/// `repo_display`, `now`) on the node.
#[derive(Debug, Clone)]
pub struct TicketClaim<'a> {
    pub key: &'a ClaimKey,
    /// The repository's key on a shared primary
    /// ([`greenlift_programme::programme::claim::shared_repo_key`]), which a
    /// shared state is asked under instead of `key.repo_key`.
    pub shared_key: Option<&'a str>,
    /// This node's name, as the rows name it.
    pub node: &'a str,
    /// The programme's closed tickets: their stale claims are swept first.
    pub closed: &'a BTreeSet<String>,
    pub id: &'a str,
    /// The session taking it; its id is the claim file's `session`.
    pub holder: &'a Principal,
    /// How the repository is shown in the claim file.
    pub repo_display: &'a str,
    pub contest: Contest,
    /// Unix seconds.
    pub now: i64,
}

/// A ticket claim's answer ([`claim_ticket`]), and the fence of the
/// hold when it was taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TicketGrant {
    pub taken: Taken,
    /// `Some` when [`Taken::Claimed`]; `None` when refused.
    pub lease: Option<LeaseToken>,
    /// The refusal is that another node launched the session on the row: the
    /// lease was given back, and no `--steal` moves it.
    pub launched_by: Option<NodeSession>,
    /// The claim took over a lapsed lease ([`tick::open_to_takeover`]): the
    /// session another node launched, which the row no longer names.
    pub took_over: Option<NodeSession>,
}

/// How long a registry swap waits for another swap's lock.
const REGISTRY_LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// `local` as the caller sees it, with a failed release joined to it.
fn compensated<E: Into<NodeError>>(local: NodeError, release: Result<(), E>) -> NodeError {
    match release {
        Ok(()) => local,
        Err(release) => NodeError::Compensation {
            local: Box::new(local),
            release: Box::new(release.into()),
        },
    }
}

/// A release after a local refusal: the refusal stays the answer, so a
/// failed release is said on stderr, never dropped.
pub(super) fn give_back<E: std::fmt::Display>(what: &str, release: Result<(), E>) {
    if let Err(e) = release {
        let _ = writeln!(
            std::io::stderr(),
            "greenlift: the shared hold on {what} could not be given back: {e}"
        ); // stderr closed: a panic would skip the caller's own clean-up
    }
}

/// What has been spent since `day_start`: the global counter when the
/// implementation keeps one, this node's ledger when it does not. Every
/// settle feeds the counter (an-t17, an-t24): the coordinator's, the
/// runner's own with no daemon, and the ones that waited for the primary.
/// What still misses it is named in `docs/shared-state.md` (a settle the
/// primary refused or that waited past a day, a hook that carried on with no
/// daemon). The ledger floor this function used to keep (`max(global,
/// local)`) is one line to restore if a UTC day's counter falls more than 5%
/// below the ledger sum.
pub fn daily_spent(
    state: &dyn SharedState,
    ledger: &Ledger,
    day_start: &str,
) -> Result<MicroUsd, NodeError> {
    Ok(match state.daily_spent(day_start)? {
        Some(global) => global,
        None => ledger.spend_since(day_start)?,
    })
}

/// Who holds this node's shared seats: the host's name, so two nodes never
/// share a holder. A single node shares its seats with nobody, so `local`
/// stands in when the OS gives no usable name; an external layer without
/// one is refused (`None`).
pub fn seat_holder(selection: super::Selection, host: Option<String>) -> Option<Principal> {
    match host.filter(|name| name != "localhost") {
        Some(name) => Some(Principal::node(name)),
        None => match selection {
            super::Selection::Local => Some(Principal::node("local")),
            super::Selection::External => None,
        },
    }
}

/// Who the primary knows as holding `session`'s tickets: the task, under a
/// task scope, whichever session asks; else the session.
pub fn session_holder(task_scope: Option<&str>, session: &str) -> Principal {
    match task_scope {
        Some(scope) => Principal::task(scope),
        None => Principal::operator(session),
    }
}

/// Who holds this process's shared seats: the task, under a task scope, else
/// the node ([`seat_holder`], which also refuses a host with no name).
pub fn seat_principal(state: &dyn SharedState, host: Option<String>) -> Option<Principal> {
    seat_holder(state.selection(), host)
        .map(|node| state.task_scope().map_or(node, Principal::task))
}

/// The prefix that marks a holder as a task wherever one is named to a person.
pub const TASK_HOLDER_PREFIX: &str = "task:";

/// The reason a shared client gives for a holder the primary does not admit:
/// the refusal's variant name, compared without case.
const FORBIDDEN_REASON: &str = "forbidden";

/// `answer`, with a primary's `Forbidden` saying what was sent: under a task
/// grant the primary admits the grant's scope alone.
pub(crate) fn name_forbidden_holder<T>(
    state: &dyn SharedState,
    holder: &Principal,
    answer: Result<T, SharedStateError>,
) -> Result<T, SharedStateError> {
    answer.map_err(|error| match error {
        SharedStateError::Refused { reason } if reason.eq_ignore_ascii_case(FORBIDDEN_REASON) => {
            let kind = match holder.kind {
                PrincipalKind::Operator => "operator",
                PrincipalKind::Node => "node",
                PrincipalKind::Task => "task",
            };
            let scope = state.task_scope().unwrap_or_else(|| "unset".to_string());
            SharedStateError::Refused {
                reason: format!(
                    "{reason}: sent as {kind}:{}, with {TASK_SCOPE_VAR}={scope}; under a task \
                     grant it must be the grant's scope",
                    holder.id
                ),
            }
        }
        other => other,
    })
}

/// Give a ticket hold back, except under a task scope: the hold is the task's,
/// and its launcher or the TTL ends it.
pub(super) fn release_hold(
    state: &dyn SharedState,
    lease: &LeaseToken,
) -> Result<(), SharedStateError> {
    if state.task_scope().is_some() {
        return Ok(());
    }
    state.release_ticket(lease)
}

/// Book what a run spent with no coordinator to settle it: a seat of its
/// own (`settle:<dispatch>`), a reservation for zero and a settle at `cost`
/// (a true-up, never refused for the seat), then the seat goes back. The
/// seat is released even when the settle fails; its error is the answer.
pub fn book_unmanaged_spend(
    state: &dyn SharedState,
    holder: &Principal,
    dispatch: &str,
    cost: MicroUsd,
) -> Result<(), SharedStateError> {
    let seat = name_forbidden_holder(
        state,
        holder,
        state.acquire_seat(holder, &format!("settle:{dispatch}")),
    )?;
    let booked = name_forbidden_holder(
        state,
        holder,
        state
            .reserve_spend(&seat, MicroUsd::from_micros(0))
            .and_then(|reservation| state.settle_spend(&reservation, cost)),
    );
    give_back(&seat.resource.to_string(), state.release_seat(&seat));
    booked.map(|_| ())
}

/// The claim file's rules: sweep the programme's closed tickets, then
/// claim `claim.id` as `work`.
fn claim_in_store(store: &Store, claim: &TicketClaim<'_>) -> Result<Taken, NodeError> {
    let lock = store.lock(claim.key, LOCK_WAIT, claim.now)?;
    lock.sweep(claim.closed, claim.now)?;
    Ok(lock.claim_work(
        claim.id,
        &claim.holder.id,
        claim.repo_display,
        claim.contest,
        claim.now,
    )?)
}

/// The repository key `claim` is asked under: the node's own for a local
/// state, else the shared one. A shared state with no shared key is refused,
/// naming the command that gives the repository one.
fn request_key(state: &dyn SharedState, claim: &TicketClaim<'_>) -> Result<String, NodeError> {
    match (state.selection(), claim.shared_key) {
        (Selection::Local, _) => Ok(claim.key.repo_key.clone()),
        (Selection::External, Some(shared)) => Ok(shared.to_string()),
        (Selection::External, None) => Err(no_shared_key(claim.repo_display).into()),
    }
}

/// The refusal of a shared primary that cannot key `repo`'s tickets.
pub fn no_shared_key(repo: &str) -> SharedStateError {
    let verb = if has_origin(&Gate::new(1), Path::new(repo)) {
        "set-url"
    } else {
        "add"
    };
    SharedStateError::Refused {
        reason: format!(
            "{repo}: no `origin` that names an owner and a repository, so the shared primary \
             cannot key its tickets\nnext: git -C {} remote {verb} origin <url>",
            shell_quote(repo)
        ),
    }
}

/// Rule 7: the row, read under the fresh grant, names a session another node
/// launched. The claiming session's own row is no refusal.
fn ran_elsewhere(
    state: &dyn SharedState,
    ticket: &TicketRef,
    claim: &TicketClaim<'_>,
) -> Result<Option<NodeSession>, SharedStateError> {
    Ok(match tick::read_row(state, ticket)? {
        super::Shared::NodeDecides => None,
        super::Shared::Shared(row) => row
            .as_ref()
            .and_then(|row| tick::launched_elsewhere(row, claim.node))
            .filter(|launch| launch.session != claim.holder.id),
    })
}

/// What the row read before the claim says of another node's session on it.
enum Before {
    /// No other node's session, or no shared half.
    Free,
    /// Another node's session keeps the ticket: refused without a claim, so
    /// no give-back ends a lapsed hold this claim did not take.
    Kept(NodeSession),
    /// Another node's session whose lease lapsed ([`tick::open_to_takeover`]).
    Open(NodeSession),
}

/// Openness is judged on the row before the claim: after it, the hold is the
/// claimant's own and never reads lapsed.
fn before_claim(
    state: &dyn SharedState,
    ticket: &TicketRef,
    claim: &TicketClaim<'_>,
) -> Result<Before, SharedStateError> {
    let super::Shared::Shared((Some(row), now)) = tick::read_row_at(state, ticket)? else {
        return Ok(Before::Free);
    };
    let Some(theirs) = tick::launched_elsewhere(&row, claim.node)
        .filter(|launch| launch.session != claim.holder.id)
    else {
        return Ok(Before::Free);
    };
    Ok(if tick::open_to_takeover(&row, now) {
        Before::Open(theirs)
    } else {
        Before::Kept(theirs)
    })
}

fn refused_by(launch: NodeSession) -> TicketGrant {
    TicketGrant {
        taken: Taken::Refused {
            holder: Holder::Session {
                id: launch.session.clone(),
                kind: Kind::Work,
            },
            age_secs: 0,
        },
        lease: None,
        launched_by: Some(launch),
        took_over: None,
    }
}

/// Take a programme ticket as `work` (the rules of
/// [`greenlift_programme::programme::claim::SlugLock::claim_work`]). A
/// shared grant is given back when the row names a session another node
/// launched ([`TicketGrant::launched_by`]).
pub fn claim_ticket(
    state: &dyn SharedState,
    store: &Store,
    claim: &TicketClaim<'_>,
) -> Result<TicketGrant, NodeError> {
    let request = TicketRequest {
        repo_key: request_key(state, claim)?,
        slug: claim.key.slug.clone(),
        id: claim.id.to_string(),
        holder: state
            .task_scope()
            .map_or_else(|| claim.holder.clone(), Principal::task),
        contest: claim.contest,
    };
    let ticket = TicketRef {
        repo_key: request.repo_key.clone(),
        slug: request.slug.clone(),
        id: request.id.clone(),
    };
    let open = match state.selection() {
        Selection::Local => None,
        Selection::External => match before_claim(state, &ticket, claim)? {
            Before::Free => None,
            Before::Kept(launch) => return Ok(refused_by(launch)),
            Before::Open(launch) => Some(launch),
        },
    };
    let named = |answer| name_forbidden_holder(state, &request.holder, answer);
    match named(state.claim_ticket(&request))? {
        TicketAnswer::NodeDecides => {
            // The claim file decides first; only a claim it wrote is fenced,
            // so a refused attempt never moves the holder's epoch.
            let taken = claim_in_store(store, claim)?;
            let lease = match &taken {
                Taken::Claimed { .. } => Some(name_forbidden_holder(
                    state,
                    &request.holder,
                    state.grant_ticket(&request),
                )?),
                Taken::Refused { .. } => None,
            };
            Ok(TicketGrant {
                taken,
                lease,
                launched_by: None,
                took_over: None,
            })
        }
        TicketAnswer::Held { holder, age_secs } => Ok(TicketGrant {
            taken: Taken::Refused {
                holder: Holder::Session {
                    // A task is named whole, so that it reads as one.
                    id: match holder.kind {
                        PrincipalKind::Task => format!("{TASK_HOLDER_PREFIX}{}", holder.id),
                        PrincipalKind::Operator | PrincipalKind::Node => holder.id,
                    },
                    kind: Kind::Work,
                },
                age_secs,
            },
            lease: None,
            launched_by: None,
            took_over: None,
        }),
        TicketAnswer::Granted(lease) => {
            // Under this first claim, before any check or release: the row
            // stops naming the lapsed session, so a takeover that gives its
            // claim back leaves the ticket startable.
            let took_over = match &open {
                None => None,
                Some(theirs) => match tick::clear_session_of(state, &ticket, &lease, theirs) {
                    Ok(cleared) => cleared.then(|| theirs.clone()),
                    // The hold is kept: given back with the lapsed session
                    // still named, the row would bar the ticket on every node.
                    // Kept, it lapses and the row is open to a takeover again.
                    Err(unwritten) => {
                        if let Some(line) =
                            unclear_takeover_line(&lease.resource, theirs, &unwritten)
                        {
                            let _ = writeln!(std::io::stderr(), "{line}"); // stderr closed: the error is still the answer
                        }
                        return Err(unwritten.into());
                    }
                },
            };
            match ran_elsewhere(state, &ticket, claim) {
                Ok(None) => {}
                Ok(Some(launch)) => {
                    give_back(&lease.resource.to_string(), release_hold(state, &lease));
                    return Ok(refused_by(launch));
                }
                Err(unread) => return Err(compensated(unread.into(), release_hold(state, &lease))),
            }
            match claim_in_store(store, claim) {
                Ok(taken @ Taken::Claimed { .. }) => Ok(TicketGrant {
                    taken,
                    lease: Some(lease),
                    launched_by: None,
                    took_over,
                }),
                Ok(refused) => {
                    // The refusal is the answer; a hold that cannot be given
                    // back ends by its TTL.
                    give_back(&lease.resource.to_string(), release_hold(state, &lease));
                    Ok(TicketGrant {
                        taken: refused,
                        lease: None,
                        launched_by: None,
                        took_over: None,
                    })
                }
                Err(local) => Err(compensated(local, release_hold(state, &lease))),
            }
        }
    }
}

/// What a takeover claim whose own clear of `theirs` failed with `error`
/// says first, cause included, since a drive keeps a failed claim's first
/// stderr line: the hold is kept, so it lapses and opens the row again.
/// `None` when the hold is no longer this claim's.
fn unclear_takeover_line(
    resource: &ResourceId,
    theirs: &NodeSession,
    error: &SharedStateError,
) -> Option<String> {
    let (node, session) = (&theirs.node, &theirs.session);
    let said = match error {
        SharedStateError::LeaseLost { .. } => return None,
        // The write may still land.
        SharedStateError::Unreachable { .. } => {
            format!("may have been taken over from {node} ({session}): the clear did not answer")
        }
        SharedStateError::ClaimLost { .. }
        | SharedStateError::CasConflict { .. }
        | SharedStateError::SliceExhausted { .. }
        | SharedStateError::Refused { .. }
        | SharedStateError::ExternalAbsent { .. }
        | SharedStateError::Home(_)
        | SharedStateError::Read { .. }
        | SharedStateError::SettingsWrite { .. }
        | SharedStateError::Invalid { .. } => {
            format!("was not taken over from {node} ({session})")
        }
    };
    Some(format!(
        "greenlift: {resource} {said}: {error}; the hold is kept until it lapses"
    ))
}

/// What a pass over a session's claims did: the shared half's answer and
/// the claim files' pass. Both always run, so neither hides the other.
#[derive(Debug)]
pub struct SessionPass {
    pub shared: Result<(), SharedStateError>,
    pub local: Result<Pass, ClaimError>,
}

/// A session-wide shared call, bounded by `deadline` when one is given:
/// the call runs on a thread of its own that owns an [`Arc`] of the state
/// and prints nothing, and a caller past its deadline leaves it behind
/// (the hold it was renewing or giving back ends by its TTL).
fn session_call(
    state: &Arc<dyn SharedState>,
    holder: &Principal,
    deadline: Option<Duration>,
    call: fn(&dyn SharedState, &Principal) -> Result<(), SharedStateError>,
) -> Result<(), SharedStateError> {
    let Some(deadline) = deadline else {
        return call(&**state, holder);
    };
    let holder = holder.clone();
    within(state, deadline, move |state| call(state, &holder)).unwrap_or_else(|unanswered| {
        Err(SharedStateError::Unreachable {
            detail: unanswered.to_string(),
        })
    })
}

/// Why [`within`] has no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unanswered {
    /// The call was still running at the deadline; it is left behind.
    Deadline(Duration),
    /// The call's thread ended without an answer (it panicked).
    Died,
    /// No thread could be started for it.
    NoThread,
}

impl std::fmt::Display for Unanswered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unanswered::Deadline(deadline) => write!(
                f,
                "the shared state did not answer within {} ms",
                deadline.as_millis()
            ),
            Unanswered::Died => write!(f, "the call to the shared state died"),
            Unanswered::NoThread => write!(f, "no thread could be started for the shared state"),
        }
    }
}

/// Run `call` on the state on a thread of its own, which owns an [`Arc`]
/// of it and prints nothing, and wait for its answer at most `deadline`.
/// A caller past its deadline leaves the call behind: it ends with the
/// process, and a hold it was renewing or giving back ends by its TTL.
pub fn within<T: Send + 'static>(
    state: &Arc<dyn SharedState>,
    deadline: Duration,
    call: impl FnOnce(&dyn SharedState) -> T + Send + 'static,
) -> Result<T, Unanswered> {
    let (sender, receiver) = std::sync::mpsc::channel();
    let owned = Arc::clone(state);
    std::thread::Builder::new()
        .name("greenlift-shared-state".into())
        .spawn(move || {
            let _ = sender.send(call(&*owned)); // after its deadline nobody waits for it
        })
        .map_err(|_| Unanswered::NoThread)?;
    receiver.recv_timeout(deadline).map_err(|e| match e {
        std::sync::mpsc::RecvTimeoutError::Timeout => Unanswered::Deadline(deadline),
        std::sync::mpsc::RecvTimeoutError::Disconnected => Unanswered::Died,
    })
}

/// A session is still working: renew its shared `work` holds, then move
/// its claim files' refresh time to `now` ([`Store::refresh_session_once`]).
pub fn refresh_session(
    state: &Arc<dyn SharedState>,
    store: &Store,
    session: &str,
    now: i64,
    deadline: Option<Duration>,
) -> SessionPass {
    let holder = session_holder(state.task_scope().as_deref(), session);
    SessionPass {
        shared: session_call(state, &holder, deadline, |s, h| {
            name_forbidden_holder(s, h, s.renew_tickets(h))
        }),
        local: store.refresh_session_once(session, now),
    }
}

/// A session ended: give back its shared `work` holds (none under a task
/// scope), then delete its `work` claim files and keep its `handoff` ones
/// ([`Store::end_session_once`]).
pub fn end_session(
    state: &Arc<dyn SharedState>,
    store: &Store,
    session: &str,
    now: i64,
    deadline: Option<Duration>,
) -> SessionPass {
    let shared = match state.task_scope() {
        Some(_) => Ok(()),
        None => session_call(state, &session_holder(None, session), deadline, |s, h| {
            s.release_tickets(h)
        }),
    };
    SessionPass {
        shared,
        local: store.end_session_once(session, now),
    }
}

/// Claim a successor intent for the run minted for it.
pub fn claim_intent(
    state: &dyn SharedState,
    ledger: &Ledger,
    intent_id: &str,
    run: &RunId,
    alive: &dyn Fn(u32) -> SuccessorProcess,
) -> Result<Claim, NodeError> {
    match state.claim_intent(intent_id, run, None)? {
        IntentAnswer::Granted => match ledger.claim_intent(intent_id, run, alive) {
            Ok(claimed @ Claim::Claimed(_)) => Ok(claimed),
            Ok(refused) => {
                give_back(
                    &format!("intent:{intent_id}"),
                    state.release_intent(intent_id, run),
                );
                Ok(refused)
            }
            Err(local) => Err(compensated(
                local.into(),
                state.release_intent(intent_id, run),
            )),
        },
        IntentAnswer::HeldBy { run: old } => {
            take_over_intent(state, ledger, intent_id, run, &old, alive)
        }
    }
}

/// The shared half names `old`. Only a claim this ledger holds for `old` is
/// judged here (the pid probe and grace, as a single node judges it): a run
/// on another node is never judged by this node's probe.
fn take_over_intent(
    state: &dyn SharedState,
    ledger: &Ledger,
    intent_id: &str,
    run: &RunId,
    old: &RunId,
    alive: &dyn Fn(u32) -> SuccessorProcess,
) -> Result<Claim, NodeError> {
    let held_here = ledger.successor_intent(intent_id)?.is_some_and(|intent| {
        intent.state == IntentState::Claimed && intent.run_id.as_ref() == Some(old)
    });
    if !held_here {
        return Ok(Claim::AlreadyClaimed { run: old.clone() });
    }
    let claimed = match ledger.claim_intent(intent_id, run, alive)? {
        Claim::Claimed(intent) => intent,
        other => return Ok(other),
    };
    let release_local = |why: &str| {
        ledger
            .release_claim(intent_id, run, why)
            .map(|_| ())
            .map_err(NodeError::from)
    };
    match state.claim_intent(intent_id, run, Some(old)) {
        Ok(IntentAnswer::Granted) => Ok(Claim::Claimed(claimed)),
        Ok(IntentAnswer::HeldBy { run: holder }) => {
            // The row is left pending; the next claim is refused by the
            // shared half again while `holder` holds it. The refusal stays
            // the answer even when the local claim cannot be given back.
            give_back(
                &format!("intent:{intent_id} (local claim of run {run})"),
                release_local(&format!("the shared claim is held by run {holder}")),
            );
            Ok(Claim::AlreadyClaimed { run: holder })
        }
        Err(shared) => {
            let released = release_local(&format!("the shared claim failed: {shared}"));
            Err(compensated(shared.into(), released))
        }
    }
}

/// Give an intent claim back when its run never started. The local release
/// runs even when the shared one failed; that failure is then the error.
pub fn release_claim(
    state: &dyn SharedState,
    ledger: &Ledger,
    intent_id: &str,
    run: &RunId,
    refusal: &str,
) -> Result<bool, NodeError> {
    let shared = state.release_intent(intent_id, run);
    let released = match ledger.release_claim(intent_id, run, refusal) {
        Ok(released) => released,
        Err(local) => return Err(compensated(local.into(), shared)),
    };
    shared?;
    Ok(released)
}

/// Answer a decision and write its successor intent, as one operation:
/// the answer and the intent never exist one without the other.
pub fn resolve_decision_with_intent(
    state: &dyn SharedState,
    ledger: &Ledger,
    run: &RunId,
    answer: &DecisionAnswer<'_>,
    intent: &NewIntent,
) -> Result<Option<SuccessorIntent>, NodeError> {
    match state.answer_decision(run)? {
        // Another answerer holds the decision: said as such, never as "no
        // open decision", which this node's ledger may contradict.
        DecisionGrant::HeldElsewhere => Err(decision_held_elsewhere(run)),
        DecisionGrant::Granted => match ledger.resolve_decision_with_intent(run, answer, intent) {
            Ok(Some(written)) => Ok(Some(written)),
            Ok(None) => {
                give_back(&format!("decision:{run}"), state.release_decision(run));
                Ok(None)
            }
            Err(local) => Err(compensated(local.into(), state.release_decision(run))),
        },
    }
}

/// The refusal every answer to a decision gets when another answerer holds
/// its grant.
fn decision_held_elsewhere(run: &RunId) -> NodeError {
    SharedStateError::Refused {
        reason: held_elsewhere_reason(run),
    }
    .into()
}

fn held_elsewhere_reason(run: &RunId) -> String {
    format!("the decision of run {run} is being answered elsewhere")
}

/// Whether `e` is the refusal an answer to `run`'s decision gets when
/// another answerer holds its grant, as against any other refusal the
/// shared half gives. The text is built and compared here, so the two
/// cannot drift apart.
pub fn is_decision_held_elsewhere(e: &NodeError, run: &RunId) -> bool {
    matches!(
        e,
        NodeError::Shared(SharedStateError::Refused { reason })
            if *reason == held_elsewhere_reason(run)
    )
}

/// Answer a decision with no successor (approve, reject and the other plain
/// answers): the grant first, then the ledger's write. `Ok(false)` is a
/// decision this node's ledger has no open row for; the grant is then given
/// back, as [`resolve_decision_with_intent`] does.
pub fn resolve_decision(
    state: &dyn SharedState,
    ledger: &Ledger,
    run: &RunId,
    answer: &DecisionAnswer<'_>,
) -> Result<bool, NodeError> {
    match state.answer_decision(run)? {
        DecisionGrant::HeldElsewhere => Err(decision_held_elsewhere(run)),
        DecisionGrant::Granted => match ledger.resolve_decision(run, answer) {
            Ok(true) => Ok(true),
            Ok(false) => {
                give_back(&format!("decision:{run}"), state.release_decision(run));
                Ok(false)
            }
            Err(local) => Err(compensated(local.into(), state.release_decision(run))),
        },
    }
}

/// Run `write`, a decision's answer whose error is not a [`NodeError`] (the
/// stopped review's approval), under the decision grant. `closed` judges the
/// result: when it says the decision is closed the grant is kept, as for
/// any written answer; else it is given back, a failed release said on
/// stderr since the caller's error type has no `Compensation` arm.
///
/// The grant is asked before `write` runs, so a refusal writes nothing.
pub fn answer_under_grant<T, E>(
    state: &dyn SharedState,
    run: &RunId,
    write: impl FnOnce() -> Result<T, E>,
    closed: impl FnOnce(&Result<T, E>) -> bool,
) -> Result<Result<T, E>, NodeError> {
    match state.answer_decision(run)? {
        DecisionGrant::HeldElsewhere => Err(decision_held_elsewhere(run)),
        DecisionGrant::Granted => {
            let written = write();
            if !closed(&written) {
                give_back(&format!("decision:{run}"), state.release_decision(run));
            }
            Ok(written)
        }
    }
}

/// The id the active pointer names.
pub fn registry_pointer(
    state: &dyn SharedState,
    registry: &Registry,
) -> Result<Option<String>, NodeError> {
    match state.registry_pointer()? {
        Pointer::Shared(pointer) => Ok(pointer),
        Pointer::NodeDecides => Ok(registry.active_id()?),
    }
}

/// Point the registry at `evaluated` when the active pointer still names
/// `expected`; else [`SharedStateError::CasConflict`].
///
/// Under the node's pointer lock, taken before any pointer is read and
/// held across the shared compare-and-set and the local write: two
/// writers on one node never interleave, and a shared swap's local half
/// always lands on the pointers it was judged against.
pub fn swap_registry_pointer(
    state: &dyn SharedState,
    registry: &Registry,
    expected: Option<&str>,
    evaluated: &EvaluatedArtifact,
) -> Result<(), NodeError> {
    swap_within(state, registry, expected, evaluated, REGISTRY_LOCK_WAIT)
}

/// [`swap_registry_pointer`] with the lock wait given.
pub(crate) fn swap_within(
    state: &dyn SharedState,
    registry: &Registry,
    expected: Option<&str>,
    evaluated: &EvaluatedArtifact,
    wait: Duration,
) -> Result<(), NodeError> {
    let _lock = pointer_lock(registry, wait)?;
    heal(state, registry)?;
    let to = evaluated.artifact_id();
    match state.swap_registry_pointer(expected, Some(to))? {
        Swap::NodeDecides => {
            compare_locally(registry, expected)?;
            Ok(registry.promote(evaluated)?)
        }
        // The shared compare-and-set decided; the local promote follows.
        Swap::Swapped => match registry.promote(evaluated) {
            Ok(()) => Ok(()),
            Err(local) => {
                let back = state.swap_registry_pointer(Some(to), expected).map(|_| ());
                Err(compensated(local.into(), back))
            }
        },
    }
}

/// Make the registry's previous artifact active again when the active
/// pointer still names `expected` (the artifact the caller judged): the
/// id restored, `None` when there is no previous artifact to return to
/// (none, or it is `expected` itself), else
/// [`SharedStateError::CasConflict`]. Under the same lock as
/// [`swap_registry_pointer`], so a rollback and a promote judged against
/// the same artifact cannot both land.
pub fn roll_back_registry(
    state: &dyn SharedState,
    registry: &Registry,
    expected: &str,
) -> Result<Option<String>, NodeError> {
    roll_back_within(state, registry, expected, REGISTRY_LOCK_WAIT)
}

/// [`roll_back_registry`] with the lock wait given.
pub(crate) fn roll_back_within(
    state: &dyn SharedState,
    registry: &Registry,
    expected: &str,
    wait: Duration,
) -> Result<Option<String>, NodeError> {
    let _lock = pointer_lock(registry, wait)?;
    heal(state, registry)?;
    compare_locally(registry, Some(expected))?;
    let Some(previous) = registry.previous_id()?.filter(|id| id != expected) else {
        return Ok(None);
    };
    match state.swap_registry_pointer(Some(expected), Some(&previous))? {
        Swap::NodeDecides => Ok(registry.rollback()?),
        Swap::Swapped => match registry.rollback() {
            Ok(restored) => Ok(restored),
            Err(local) => {
                let back = state
                    .swap_registry_pointer(Some(&previous), Some(expected))
                    .map(|_| ());
                Err(compensated(local.into(), back))
            }
        },
    }
}

/// The learning cycle's and `greenlift rollback`'s pointer writes, through
/// [`swap_registry_pointer`] and [`roll_back_registry`]: the CLI builds one
/// around the state it selected and hands it to `learn::cycle`.
pub struct NodePointers(pub Arc<dyn SharedState>);

impl NodePointers {
    fn refusal(e: NodeError) -> PointerRefusal {
        match e {
            NodeError::Shared(SharedStateError::CasConflict { found, .. }) => {
                PointerRefusal::Superseded { found }
            }
            NodeError::Shared(SharedStateError::Refused { reason }) => {
                PointerRefusal::Refused(reason)
            }
            NodeError::Compensation { local, release } => PointerRefusal::Compensated {
                local: local.to_string(),
                release: release.to_string(),
            },
            e @ (NodeError::Shared(_)
            | NodeError::Lock { .. }
            | NodeError::Ledger(_)
            | NodeError::Claim(_)
            | NodeError::Registry(_)) => PointerRefusal::Failed(Box::new(e)),
        }
    }
}

impl PointerWrites for NodePointers {
    fn promote(
        &self,
        registry: &Registry,
        expected: Option<&str>,
        evaluated: &EvaluatedArtifact,
    ) -> Result<(), PointerRefusal> {
        swap_registry_pointer(&*self.0, registry, expected, evaluated).map_err(Self::refusal)
    }

    fn roll_back(
        &self,
        registry: &Registry,
        expected: &str,
    ) -> Result<Option<String>, PointerRefusal> {
        roll_back_registry(&*self.0, registry, expected).map_err(Self::refusal)
    }
}

/// The node's own active pointer must name `expected`.
fn compare_locally(registry: &Registry, expected: Option<&str>) -> Result<(), NodeError> {
    let found = registry.active_id()?;
    if found.as_deref() != expected {
        return Err(SharedStateError::CasConflict {
            expected: expected.map(str::to_string),
            found,
        }
        .into());
    }
    Ok(())
}

/// Complete a promote that died between its shared swap and its local
/// one: when the shared pointer names an artifact the node's own active
/// pointer does not, and this node holds that artifact with its evidence,
/// it becomes active here too (one stderr note says so). An artifact this
/// node does not hold, or whose evidence does not check, is a
/// [`SharedStateError::CasConflict`] naming it: the node never guesses.
/// "The node decides" never heals, so one node behaves as it always did.
/// The caller holds the pointer lock.
fn heal(state: &dyn SharedState, registry: &Registry) -> Result<(), NodeError> {
    let Pointer::Shared(Some(shared)) = state.registry_pointer()? else {
        return Ok(());
    };
    let local = registry.active_id()?;
    if local.as_deref() == Some(shared.as_str()) {
        return Ok(());
    }
    let evaluated = match registry.evaluated(&shared) {
        Ok(evaluated) => evaluated,
        // The node cannot read its own files: that is the error, not the
        // shared pointer.
        Err(e @ ArtifactError::Io(_)) => return Err(e.into()),
        Err(
            why @ (ArtifactError::Malformed(_)
            | ArtifactError::IncompatibleSchema { .. }
            | ArtifactError::DimensionMismatch { .. }
            | ArtifactError::NonFinite
            | ArtifactError::Unknown { .. }
            | ArtifactError::NoEvidence { .. }
            | ArtifactError::EvidenceMismatch { .. }
            | ArtifactError::GatesFailed { .. }
            | ArtifactError::VerdictNotReproducible { .. }),
        ) => {
            return Err(SharedStateError::Refused {
                reason: format!(
                    "the shared registry pointer names {shared}, which this node cannot make \
                     active ({why}); nothing changed, and nothing run here moves past it until \
                     {shared} is stored here with its evidence or another node moves the shared \
                     pointer"
                ),
            }
            .into())
        }
    };
    registry.promote(&evaluated)?;
    eprintln!(
        "greenlift: the shared registry pointer names {shared} and this node's named {}; \
         {shared} is now active here too (a promote stopped between its two halves)",
        local.as_deref().unwrap_or("nothing")
    );
    Ok(())
}

/// The node's pointer lock: an flock beside the pointer files, outside
/// `artifacts/` (which `list` reads), released by the kernel when the
/// process dies and never deleted, so a killed writer leaves nothing
/// stale. The wait is bounded ([`REGISTRY_LOCK_WAIT`]); a lock still held
/// after it is [`SharedStateError::Refused`].
fn pointer_lock(registry: &Registry, wait: Duration) -> Result<LockFile, NodeError> {
    let artifacts = registry.artifacts_dir();
    let path = artifacts
        .parent()
        .unwrap_or(artifacts)
        .join(".pointer.lock");
    let started = std::time::Instant::now();
    loop {
        match LockFile::try_acquire(&path) {
            Ok(Some(lock)) => return Ok(lock),
            Ok(None) if started.elapsed() < wait => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Ok(None) => {
                return Err(SharedStateError::Refused {
                    reason: format!(
                        "another greenlift process holds the registry lock {} \
                         (waited {}s); nothing changed, run it again",
                        path.display(),
                        wait.as_secs()
                    ),
                }
                .into())
            }
            Err(cause) => return Err(NodeError::Lock { path, cause }),
        }
    }
}

/// The shared state's [`SharedState::holds`], bounded by `wait`: an answer
/// that does not come in time is [`SharedStateError::Unreachable`] (an-t10),
/// so a stuck primary never hangs a read-only view.
pub fn holds_within(
    state: &Arc<dyn SharedState>,
    wait: Duration,
) -> Result<super::types::Holds, SharedStateError> {
    within(state, wait, |s| s.holds()).unwrap_or_else(|unanswered| {
        Err(SharedStateError::Unreachable {
            detail: unanswered.to_string(),
        })
    })
}

/// What this node's claim files say is held: the live holds, and the
/// files that could not be read as a claim (half-written), by path-like
/// name, so a caller can warn instead of dropping them silently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalHolds {
    pub holds: Vec<Hold>,
    pub unreadable: Vec<String>,
    /// The map repository each held ticket's `repo_key` was claimed from, as
    /// its claim file records it, so a view can find its shared key.
    pub repos: BTreeMap<String, String>,
}

/// The tickets this node's programme claim files hold at `now` (unix
/// seconds), as [`Hold`]s of kind ticket. `node` is this node's host name
/// (`local` when the OS gives none, as [`seat_holder`] does). A claim file
/// has no epoch and no expiry, so those stay `None`; the holder is the
/// claiming session. A claim of a session with an `ended/` tombstone is not
/// live (the next locked write deletes it, as [`Store::claims_of`] reads
/// it), and a programme directory that cannot be read is listed as
/// unreadable, not fatal. Read without any lock, and nothing is written.
pub fn local_holds(store: &Store, now: i64) -> Result<LocalHolds, ClaimError> {
    let node = seat_holder(super::Selection::Local, greenlift_core::procs::host_name())
        .map_or_else(|| "local".to_string(), |principal| principal.id);
    let mut holds = Vec::new();
    let mut unreadable = Vec::new();
    let mut repos = BTreeMap::new();
    let ended: BTreeSet<String> = store.ended_sessions()?.into_iter().collect();
    for key in store.programmes()? {
        let records = match store.records(&key) {
            Ok(records) => records,
            Err(ClaimError::Io { cause, .. }) if cause.kind() == std::io::ErrorKind::NotFound => {
                continue;
            }
            Err(e) => {
                unreadable.push(format!("{}/{} ({e})", key.repo_key, key.slug));
                continue;
            }
        };
        for (id, record) in records {
            let live = held(&record, now);
            match record {
                ClaimRecord::Parsed(claim) if live && ended.contains(&claim.session) => {}
                ClaimRecord::Parsed(claim) if live => {
                    if !claim.repo.is_empty() {
                        repos.insert(key.repo_key.clone(), claim.repo);
                    }
                    holds.push(
                        Hold::new(
                            ResourceId::Ticket {
                                repo_key: key.repo_key.clone(),
                                slug: key.slug.clone(),
                                id,
                            },
                            Principal::operator(claim.session),
                        )
                        .with_node(node.clone())
                        .with_acquired_at(claim.claimed_at)
                        .with_renewed_at(claim.refreshed_at),
                    );
                }
                ClaimRecord::Parsed(_) => {}
                ClaimRecord::Unparsed { .. } => {
                    unreadable.push(format!("{}/{}/{}", key.repo_key, key.slug, id));
                }
            }
        }
    }
    Ok(LocalHolds {
        holds,
        unreadable,
        repos,
    })
}

#[cfg(test)]
mod daily_spent_tests {
    use super::*;
    use crate::shared_state::fake::FakeState;

    #[test]
    fn the_global_counter_alone_is_the_day_when_there_is_one() {
        let dir = greenlift_core::test_support::temp_dir("daily-spent-max");
        let ledger = Ledger::open(&dir.join("ledger.db")).expect("ledger");
        let state = FakeState::new();
        let day = "2026-01-01T00:00:00+00:00";
        assert_eq!(
            daily_spent(&state, &ledger, day).expect("read"),
            MicroUsd::from_micros(0)
        );
        state.set_spent(MicroUsd::from_micros(7));
        assert_eq!(
            daily_spent(&state, &ledger, day).expect("read"),
            MicroUsd::from_micros(7),
            "global above an empty ledger"
        );
        // The ledger above the counter does not count: no floor.
        ledger
            .insert_run(
                &RunId::from_stored("earlier-today"),
                "/elsewhere",
                None,
                &greenlift_core::ids::TaskId::from_stored("task-earlier-today"),
                "rk",
            )
            .expect("run");
        ledger
            .record_usage(&greenlift_ledger::UsageEvent {
                event_id: "today".into(),
                run_id: RunId::from_stored("earlier-today"),
                attempt_id: None,
                parent_event_id: None,
                model: Some("sonnet".into()),
                input_tokens: None,
                output_tokens: None,
                cache_read_tokens: None,
                cache_write_tokens: None,
                cost: Some(MicroUsd::from_micros(50)),
                cost_kind: greenlift_core::money::CostKind::ApiSpend,
                completeness: greenlift_core::money::CostCompleteness::Actual,
                inclusive: false,
                at: "2026-01-01T08:00:00+00:00".into(),
                phase: None,
                duration_ms: None,
                requested_model: None,
                requested_effort: None,
                harness: None,
            })
            .expect("usage");
        assert_eq!(
            daily_spent(&state, &ledger, day).expect("read"),
            MicroUsd::from_micros(7),
            "the counter alone, the ledger's 50 is not a floor"
        );
        assert_eq!(
            daily_spent(&crate::shared_state::LocalState::new(), &ledger, day).expect("read"),
            MicroUsd::from_micros(50),
            "with no counter the ledger is the day"
        );
        std::fs::remove_dir_all(&dir).ok(); // best-effort temp cleanup
    }

    use crate::shared_state::Slice;

    fn remaining(state: &FakeState) -> i64 {
        match state.slice().expect("slice") {
            Slice::Granted { remaining, .. } => remaining.to_micros(),
            Slice::Unbounded => panic!("the fake bounds its slice"),
        }
    }

    #[test]
    fn a_run_with_no_daemon_books_its_cost_to_the_counter_and_the_slice() {
        let state = FakeState::new();
        let before = remaining(&state);
        book_unmanaged_spend(
            &state,
            &Principal::node("node-a"),
            "d1",
            MicroUsd::from_micros(120),
        )
        .expect("booked");
        assert_eq!(state.spent(), MicroUsd::from_micros(120));
        assert_eq!(remaining(&state), before - 120);
        // The seat went back: another holder takes the same resource.
        state
            .acquire_seat(&Principal::node("node-b"), "settle:d1")
            .expect("released");
    }

    #[test]
    fn two_nodes_with_their_own_ledgers_share_one_day_for_the_cap() {
        let dir = greenlift_core::test_support::temp_dir("daily-spent-two-nodes");
        let laptop = Ledger::open(&dir.join("laptop.db")).expect("ledger");
        let actor = Ledger::open(&dir.join("actor.db")).expect("ledger");
        let state = FakeState::new();
        let day = "2026-01-01T00:00:00+00:00";
        // Each node books its own settle to the one primary; neither ledger
        // holds the other's rows, and the actor's is deleted at the end.
        book_unmanaged_spend(
            &state,
            &Principal::node("laptop"),
            "d-laptop",
            MicroUsd::from_micros(300),
        )
        .expect("laptop booked");
        book_unmanaged_spend(
            &state,
            &Principal::node("actor-1"),
            "d-actor",
            MicroUsd::from_micros(450),
        )
        .expect("actor booked");
        for (ledger, run, id, cost) in [
            (&laptop, "r-laptop", "e-laptop", 300),
            (&actor, "r-actor", "e-actor", 450),
        ] {
            ledger
                .insert_run(
                    &RunId::from_stored(run),
                    "/elsewhere",
                    None,
                    &greenlift_core::ids::TaskId::from_stored(run),
                    "rk",
                )
                .expect("run");
            ledger
                .record_usage(&greenlift_ledger::UsageEvent {
                    event_id: id.into(),
                    run_id: RunId::from_stored(run),
                    attempt_id: None,
                    parent_event_id: None,
                    model: Some("sonnet".into()),
                    input_tokens: None,
                    output_tokens: None,
                    cache_read_tokens: None,
                    cache_write_tokens: None,
                    cost: Some(MicroUsd::from_micros(cost)),
                    cost_kind: greenlift_core::money::CostKind::ApiSpend,
                    completeness: greenlift_core::money::CostCompleteness::Actual,
                    inclusive: false,
                    at: "2026-01-01T08:00:00+00:00".into(),
                    phase: None,
                    duration_ms: None,
                    requested_model: None,
                    requested_effort: None,
                    harness: None,
                })
                .expect("usage");
        }
        assert_eq!(
            actor.spend_since(day).expect("actor sum"),
            MicroUsd::from_micros(450)
        );
        drop(actor);
        std::fs::remove_file(dir.join("actor.db")).expect("the actor goes");
        assert_eq!(
            daily_spent(&state, &laptop, day).expect("read"),
            MicroUsd::from_micros(750),
            "the laptop's cap sees the actor's spend with the actor gone"
        );
        assert_eq!(
            daily_spent(&crate::shared_state::LocalState::new(), &laptop, day).expect("read"),
            MicroUsd::from_micros(300),
            "a ledger alone sees only its own node's spend"
        );
        std::fs::remove_dir_all(&dir).ok(); // best-effort temp cleanup
    }

    #[test]
    fn a_failing_primary_and_a_held_seat_are_errors_the_caller_reports() {
        let state = FakeState::new();
        state.set_degraded(Some("network down"));
        assert!(book_unmanaged_spend(
            &state,
            &Principal::node("node-a"),
            "d1",
            MicroUsd::from_micros(5)
        )
        .is_err());
        state.set_degraded(None);
        state
            .acquire_seat(&Principal::node("node-b"), "settle:d2")
            .expect("another holder");
        assert!(book_unmanaged_spend(
            &state,
            &Principal::node("node-a"),
            "d2",
            MicroUsd::from_micros(5)
        )
        .is_err());
        assert_eq!(state.spent(), MicroUsd::from_micros(0));
    }

    #[test]
    fn the_holder_is_the_host_and_an_external_layer_has_no_constant() {
        use crate::shared_state::Selection;
        assert_eq!(
            seat_holder(Selection::External, Some("mac-1".into())),
            Some(Principal::node("mac-1"))
        );
        assert_eq!(seat_holder(Selection::External, None), None);
        assert_eq!(
            seat_holder(Selection::Local, Some("localhost".into())),
            Some(Principal::node("local"))
        );
    }

    mod local_holds {
        use super::*;
        use crate::shared_state::types::HoldKind;
        use greenlift_core::test_support::temp_dir;
        use greenlift_programme::programme::claim::WORK_HOLD_SECS;

        fn key() -> ClaimKey {
            ClaimKey {
                repo_key: "repo".into(),
                slug: "prog".into(),
            }
        }

        #[test]
        fn live_claims_are_listed_and_expired_ones_are_not() {
            let dir = temp_dir("local-holds");
            let store = Store::in_state_dir(&dir);
            let lock = store.lock(&key(), LOCK_WAIT, 1_000).expect("lock");
            lock.claim_work("t1", "sess-a", "/r", Contest::Refuse, 1_000)
                .expect("claim");
            lock.claim_work("t2", "sess-b", "/r", Contest::Refuse, 1_100)
                .expect("claim");
            drop(lock);

            let listed = local_holds(&store, 1_200).expect("read");
            assert_eq!(listed.holds.len(), 2);
            let first = &listed.holds[0];
            assert_eq!(first.kind, HoldKind::Ticket);
            assert_eq!(first.holder, Principal::operator("sess-a"));
            assert_eq!(first.acquired_at, Some(1_000));
            assert_eq!(first.renewed_at, Some(1_000));
            assert_eq!(first.epoch, None);
            assert_eq!(first.expires_at, None);
            assert!(first.node.is_some());

            let later = local_holds(&store, 1_000 + WORK_HOLD_SECS + 50).expect("read");
            assert_eq!(later.holds.len(), 1, "only the claim refreshed later holds");
            assert_eq!(later.holds[0].holder, Principal::operator("sess-b"));
            std::fs::remove_dir_all(&dir).ok(); // best-effort temp cleanup
        }

        #[test]
        fn a_shared_state_that_does_not_answer_in_time_is_unreachable() {
            let fake = crate::shared_state::fake::FakeState::new();
            fake.set_slow(Some(Duration::from_secs(2)));
            let state: Arc<dyn SharedState> = Arc::new(fake);
            let started = std::time::Instant::now();
            let answer = holds_within(&state, Duration::from_millis(50));
            assert!(
                started.elapsed() < Duration::from_secs(1),
                "the wait is bounded"
            );
            assert!(
                matches!(answer, Err(SharedStateError::Unreachable { .. })),
                "got {answer:?}"
            );
            let prompt: Arc<dyn SharedState> =
                Arc::new(crate::shared_state::fake::FakeState::new());
            assert!(holds_within(&prompt, Duration::from_secs(5)).is_ok());
        }

        #[test]
        fn an_ended_sessions_claim_is_not_listed() {
            let dir = temp_dir("local-holds-ended");
            let store = Store::in_state_dir(&dir);
            let lock = store.lock(&key(), LOCK_WAIT, 1_000).expect("lock");
            lock.claim_work("t1", "sess-a", "/r", Contest::Refuse, 1_000)
                .expect("claim");
            lock.claim_work("t2", "sess-b", "/r", Contest::Refuse, 1_000)
                .expect("claim");
            drop(lock);
            store.mark_ended("sess-a", 1_100).expect("tombstone");

            let listed = local_holds(&store, 1_200).expect("read");
            assert_eq!(listed.holds.len(), 1, "got {listed:?}");
            assert_eq!(listed.holds[0].holder, Principal::operator("sess-b"));
            std::fs::remove_dir_all(&dir).ok(); // best-effort temp cleanup
        }

        #[test]
        fn a_store_with_no_claims_lists_nothing() {
            let dir = temp_dir("local-holds-empty");
            let listed = local_holds(&Store::in_state_dir(&dir), 5).expect("read");
            assert!(listed.holds.is_empty() && listed.unreadable.is_empty());
            std::fs::remove_dir_all(&dir).ok(); // best-effort temp cleanup
        }
    }

    mod unclear_takeover {
        use super::super::*;

        fn said(error: &SharedStateError) -> Option<String> {
            let ticket = ResourceId::Ticket {
                repo_key: "k".into(),
                slug: "p".into(),
                id: "t1".into(),
            };
            let theirs = NodeSession {
                node: "homelab".into(),
                session: "peer".into(),
            };
            unclear_takeover_line(&ticket, &theirs, error).map(|line| {
                let tail = line.split_once(" from ").expect("names the node").1;
                format!("{}|{tail}", line.contains("may have been"))
            })
        }

        #[test]
        fn a_refused_clear_says_its_cause_and_the_kept_hold() {
            let refused = SharedStateError::Refused {
                reason: "no write".into(),
            };
            let line = said(&refused).expect("a line");
            assert!(line.starts_with("false|homelab (peer): "), "{line}");
            assert!(line.contains(&refused.to_string()), "{line}");
            assert!(
                line.ends_with("; the hold is kept until it lapses"),
                "{line}"
            );
        }

        #[test]
        fn an_unanswered_clear_may_have_landed() {
            let down = SharedStateError::Unreachable {
                detail: "no route".into(),
            };
            let line = said(&down).expect("a line");
            assert!(
                line.starts_with("true|homelab (peer): the clear did not answer: "),
                "{line}"
            );
        }

        #[test]
        fn a_lost_lease_says_nothing_of_a_hold() {
            let lost = SharedStateError::LeaseLost {
                resource: ResourceId::Ticket {
                    repo_key: "k".into(),
                    slug: "p".into(),
                    id: "t1".into(),
                },
                epoch: 2,
            };
            assert_eq!(said(&lost), None);
        }
    }
}
