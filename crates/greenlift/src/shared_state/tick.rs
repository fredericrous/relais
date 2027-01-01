//! The rules two ticks that share a primary follow so that each ready ticket
//! starts once (ADR-0122): what may start, whose ticket it is, the hand-over
//! of a lease to the launched session, its renewal and its release.
//!
//! Every function reads the row first. Under [`super::LocalState`] the answer
//! is [`Shared::NodeDecides`] and nothing is changed. No lease crosses
//! processes: each token is built from the row, and only when the row's
//! holder is the session asked about.
//!
//! The functions take `&dyn SharedState` and owned or borrowed plain values,
//! so a caller bounds any of them with [`super::node::within`].

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use greenlift_programme::programme::claim::Contest;
use greenlift_programme::programme::place;

use super::node::{give_back, name_forbidden_holder, release_hold, session_holder};
use super::{
    FleetNodes, FleetRecord, FleetRow, Launched, LeaseToken, NodeBeat, Principal, ResourceId,
    RowHold, RowState, Shared, SharedState, SharedStateError, TicketAnswer, TicketRequest, UtcDay,
};

/// How old a peer's beat may be, by the primary's clock, for a ticket to be
/// left to it.
pub const BEAT_FRESH_SECS: i64 = 180;

/// How long a ticket lease lasts without a renewal, on the primary.
pub const LEASE_TTL_SECS: i64 = 30 * 60;

/// How long a hand-launched session keeps its ticket after its last renewal
/// before a peer may take it over.
pub const HAND_CLAIM_SECS: i64 = 8 * 60 * 60;

/// One ticket as the shared primary keys it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TicketRef {
    /// [`greenlift_programme::programme::claim::shared_repo_key`].
    pub repo_key: String,
    pub slug: String,
    pub id: String,
}

impl TicketRef {
    pub fn resource(&self) -> ResourceId {
        ResourceId::Ticket {
            repo_key: self.repo_key.clone(),
            slug: self.slug.clone(),
            id: self.id.clone(),
        }
    }

    fn request(&self, holder: Principal) -> TicketRequest {
        TicketRequest {
            repo_key: self.repo_key.clone(),
            slug: self.slug.clone(),
            id: self.id.clone(),
            holder,
            contest: Contest::Refuse,
        }
    }
}

/// Claim `ticket` for `session`, under the holder the primary knows it by.
fn claim_for(
    state: &dyn SharedState,
    ticket: &TicketRef,
    session: &str,
) -> Result<TicketAnswer, SharedStateError> {
    let request = ticket.request(session_holder(state.task_scope().as_deref(), session));
    name_forbidden_holder(state, &request.holder, state.claim_ticket(&request))
}

/// A session and the node that launched it, as a row names them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeSession {
    pub node: String,
    pub session: String,
}

/// The ticket's row; `None` when it has neither a lease nor a record.
pub fn read_row(
    state: &dyn SharedState,
    ticket: &TicketRef,
) -> Result<Shared<Option<FleetRow>>, SharedStateError> {
    Ok(match read_row_at(state, ticket)? {
        Shared::NodeDecides => Shared::NodeDecides,
        Shared::Shared((row, _)) => Shared::Shared(row),
    })
}

/// [`read_row`] with the primary's clock at the read, in unix seconds.
pub fn read_row_at(
    state: &dyn SharedState,
    ticket: &TicketRef,
) -> Result<Shared<(Option<FleetRow>, i64)>, SharedStateError> {
    Ok(match state.fleet_rows(&ticket.repo_key, &ticket.slug)? {
        Shared::NodeDecides => Shared::NodeDecides,
        Shared::Shared(rows) => {
            let resource = ticket.resource();
            let now = rows.now;
            Shared::Shared((
                rows.rows.into_iter().find(|row| row.resource == resource),
                now,
            ))
        }
    })
}

/// Whether a peer may take the row over at `now` (the primary's clock): its
/// record names a running session, its hold was not given back, and the hold
/// lapsed (a tick launch) or was last renewed [`HAND_CLAIM_SECS`] ago (a hand
/// launch). A released hold is never open: that session ended, and its report
/// is on its node.
pub fn open_to_takeover(row: &FleetRow, now: i64) -> bool {
    let (Some(written), Some(hold)) = (&row.written, &row.hold) else {
        return false;
    };
    let record = &written.record;
    if record.session.is_none() || record.state != RowState::Running {
        return false;
    }
    let open_at = match record.launched {
        Launched::Tick => hold.expires_at,
        Launched::Hand => hold.expires_at - LEASE_TTL_SECS + HAND_CLAIM_SECS,
    };
    now >= open_at
}

/// Whether the start the row records never ran, at `now` (the primary's
/// clock): the record says running, names no session, and no hold is live. A
/// takeover clears the session before it launches, and a launch that cannot
/// spawn clears it too; an ended session stays named. A hand-over given back to
/// a previous session also leaves no session named, and is read the same way
/// once its hold ends.
pub fn start_never_ran(row: &FleetRow, now: i64) -> bool {
    let unnamed_running = row.written.as_ref().is_some_and(|written| {
        written.record.session.is_none() && written.record.state == RowState::Running
    });
    unnamed_running && live_hold(row, now).is_none()
}

/// The hold on `row` that is live at `now` (the primary's clock).
fn live_hold(row: &FleetRow, now: i64) -> Option<&RowHold> {
    row.hold.as_ref().filter(|hold| hold.expires_at > now)
}

/// The session another node launched on `row` that still keeps the ticket at
/// `now`: [`launched_elsewhere`], unless the row is [`open_to_takeover`].
pub fn kept_elsewhere(row: &FleetRow, node: &str, now: i64) -> Option<NodeSession> {
    if open_to_takeover(row, now) {
        return None;
    }
    launched_elsewhere(row, node)
}

/// The session on `row` that a node other than `node` launched.
pub fn launched_elsewhere(row: &FleetRow, node: &str) -> Option<NodeSession> {
    let record = &row.written.as_ref()?.record;
    if record.node == node {
        return None;
    }
    Some(NodeSession {
        node: record.node.clone(),
        session: record.session.clone()?,
    })
}

/// Why a ready ticket may not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bar {
    /// Another node launched the session on the row, held or not: that
    /// session's report is on that node alone.
    OnNode(NodeSession),
    /// The row has a live hold.
    Held(Principal),
}

/// The start filter: what on the row keeps `node` from starting the ticket
/// at `now` (the primary's clock). A row [`open_to_takeover`] bars nothing.
pub fn start_bar(row: Option<&FleetRow>, node: &str, now: i64) -> Option<Bar> {
    let row = row?;
    if let Some(launch) = kept_elsewhere(row, node, now) {
        return Some(Bar::OnNode(launch));
    }
    live_hold(row, now).map(|hold| Bar::Held(hold.holder.clone()))
}

/// Under `lease`, just granted on a row read [`open_to_takeover`] before the
/// claim: the row stops naming `theirs`, keeping node, attempts and failed day.
/// False when the row no longer names that session, and nothing was written.
pub fn clear_session_of(
    state: &dyn SharedState,
    ticket: &TicketRef,
    lease: &LeaseToken,
    theirs: &NodeSession,
) -> Result<bool, SharedStateError> {
    let Shared::Shared(Some(row)) = read_row(state, ticket)? else {
        return Ok(false);
    };
    let Some(mut record) = row.written.map(|written| written.record) else {
        return Ok(false);
    };
    if record.node != theirs.node || record.session.as_deref() != Some(theirs.session.as_str()) {
        return Ok(false);
    }
    record.session = None;
    state.write_fleet_row(lease, &record)?;
    Ok(true)
}

/// Finish a takeover whose claim was granted to `session` on `row`, read back
/// after it, and lost before [`clear_session_of`]: the hold is resumed, at the
/// row's epoch so that no later grant is moved, and the row stops naming
/// `theirs`. True too when, under that hold, the row already names no session
/// on `theirs`'s node: the killed claim's own clear landed late. False when the
/// hold is not `session`'s or was taken since (`LeaseLost`), or the row names
/// another session.
pub fn finish_takeover(
    state: &dyn SharedState,
    ticket: &TicketRef,
    row: &FleetRow,
    session: &str,
    theirs: &NodeSession,
) -> Result<bool, SharedStateError> {
    let Some(lease) = lease_of(state, row, session)? else {
        return Ok(false);
    };
    if lease.epoch != row.epoch {
        return Ok(false);
    }
    match clear_session_of(state, ticket, &lease, theirs) {
        Ok(false) => cleared_under(state, ticket, &lease, theirs),
        Err(SharedStateError::LeaseLost { .. }) => Ok(false),
        cleared => cleared,
    }
}

/// Whether the row, still held under `lease`, names no session on `theirs`'s
/// node.
fn cleared_under(
    state: &dyn SharedState,
    ticket: &TicketRef,
    lease: &LeaseToken,
    theirs: &NodeSession,
) -> Result<bool, SharedStateError> {
    let Shared::Shared(Some(row)) = read_row(state, ticket)? else {
        return Ok(false);
    };
    let held = row.epoch == lease.epoch
        && row
            .hold
            .as_ref()
            .is_some_and(|hold| hold.holder == lease.holder);
    Ok(held
        && row.written.is_some_and(|written| {
            written.record.node == theirs.node && written.record.session.is_none()
        }))
}

/// Which of the two hosts that tick this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostKind {
    Mac,
    Cluster,
}

impl HostKind {
    /// macOS is the Mac host; any other is the cluster host.
    pub fn here() -> Self {
        if cfg!(target_os = "macos") {
            HostKind::Mac
        } else {
            HostKind::Cluster
        }
    }
}

/// The free seats of the peers whose beat is fresh, consumed one by one as a
/// walk leaves tickets to them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerSeats {
    peers: Shared<Vec<NodeBeat>>,
}

impl PeerSeats {
    /// The peers of `node` whose beat is at most [`BEAT_FRESH_SECS`] old.
    pub fn fresh(nodes: &Shared<FleetNodes>, node: &str) -> Self {
        let peers = match nodes {
            Shared::NodeDecides => Shared::NodeDecides,
            Shared::Shared(fleet) => Shared::Shared(
                fleet
                    .nodes
                    .iter()
                    .filter(|seen| {
                        seen.beat.node != node
                            && fleet.now.saturating_sub(seen.at) <= BEAT_FRESH_SECS
                    })
                    .map(|seen| seen.beat.clone())
                    .collect(),
            ),
        };
        Self { peers }
    }
}

/// What the place of one ready ticket is judged from.
#[derive(Debug, Clone, Copy)]
pub struct StartQuestion<'a, L> {
    /// The ticket, with this host's own launcher table.
    pub ticket: place::Candidate<'a, L>,
    pub row: Option<&'a FleetRow>,
    /// This node's name, as the rows name it.
    pub node: &'a str,
    /// Unix seconds by the primary's clock.
    pub now: i64,
    pub today: UtcDay,
    /// This node knows of a cluster start of the ticket that failed today
    /// and that the row may not carry.
    pub failed_here: bool,
    /// The cluster seats still free to this walk, on this host.
    pub free_seats: u32,
}

/// Where one ready ticket goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Placement {
    Here,
    /// A peer has a seat for it.
    LeftTo(String),
    /// Another node's session is on the row.
    OnNode(String),
    /// Not on this host, and why.
    NotHere(Unstartable),
}

/// Why this host does not start a ticket no other node is named for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unstartable {
    /// The row has a live hold.
    Held,
    /// The cluster host cannot run it.
    MacOnly,
    /// Its cluster start failed today.
    FailedToday,
    /// The cluster host has no seat free.
    NoSeat,
}

/// Whose ticket this is. Under [`Shared::NodeDecides`] every ticket is this
/// node's.
pub fn placement<L>(
    host: HostKind,
    question: &StartQuestion<'_, L>,
    peers: &mut PeerSeats,
) -> Placement {
    let Shared::Shared(peers) = &mut peers.peers else {
        return Placement::Here;
    };
    let record = question
        .row
        .and_then(|row| row.written.as_ref())
        .map(|written| &written.record);
    match start_bar(question.row, question.node, question.now) {
        Some(Bar::OnNode(launch)) => return Placement::OnNode(launch.node),
        Some(Bar::Held(_)) => return Placement::NotHere(Unstartable::Held),
        None => {}
    }
    let failed = question.failed_here
        || record.is_some_and(|record| record.cluster_failed_on == Some(question.today));
    match host {
        HostKind::Cluster => {
            if !question.ticket.eligible() {
                Placement::NotHere(Unstartable::MacOnly)
            } else if failed {
                Placement::NotHere(Unstartable::FailedToday)
            } else if question.free_seats == 0 {
                Placement::NotHere(Unstartable::NoSeat)
            } else {
                Placement::Here
            }
        }
        HostKind::Mac => {
            let ran_here = record
                .is_some_and(|record| record.session.is_some() && record.node == question.node);
            if ran_here || failed {
                return Placement::Here;
            }
            let ticket = &question.ticket;
            let taker = peers.iter_mut().find(|peer| {
                let serves: BTreeMap<String, ()> =
                    peer.repos.iter().map(|repo| (repo.clone(), ())).collect();
                peer.free_seats > 0
                    && place::Candidate {
                        place: ticket.place,
                        map_repo: ticket.map_repo,
                        repos: ticket.repos,
                        launchers: &serves,
                    }
                    .eligible()
            });
            match taker {
                Some(peer) => {
                    peer.free_seats -= 1;
                    Placement::LeftTo(peer.node.clone())
                }
                None => Placement::Here,
            }
        }
    }
}

/// The lease of `session` as `row` names it, lapsed or not; `None` when
/// another holder, or nobody, has the row.
fn token_of(state: &dyn SharedState, row: &FleetRow, session: &str) -> Option<LeaseToken> {
    let holder = session_holder(state.task_scope().as_deref(), session);
    let hold = row.hold.as_ref().filter(|hold| hold.holder == holder)?;
    Some(LeaseToken {
        resource: row.resource.clone(),
        holder,
        epoch: row.epoch,
        expires_at: Some(hold.expires_at),
    })
}

/// The live lease of `session` on `row`, built from the row and resumed, so
/// a hold that merely lapsed is live again. `None` when another holder, or
/// nobody, has the row.
fn lease_of(
    state: &dyn SharedState,
    row: &FleetRow,
    session: &str,
) -> Result<Option<LeaseToken>, SharedStateError> {
    let Some(token) = token_of(state, row, session) else {
        return Ok(None);
    };
    match name_forbidden_holder(state, &token.holder, state.resume(&token)) {
        Ok(Shared::Shared(live)) => Ok(Some(live)),
        Ok(Shared::NodeDecides) | Err(SharedStateError::LeaseLost { .. }) => Ok(None),
        Err(error) => Err(error),
    }
}

/// The record of a session `node` runs on a ticket whose row read `row`:
/// its attempts and failed day are kept.
fn running_record(
    row: Option<&FleetRow>,
    node: &str,
    session: &str,
    launched: Launched,
) -> FleetRecord {
    let kept = row
        .and_then(|row| row.written.as_ref())
        .map(|written| &written.record);
    FleetRecord {
        node: node.to_string(),
        session: Some(session.to_string()),
        launched,
        state: RowState::Running,
        report: None,
        attempts: kept.map_or(0, |record| record.attempts),
        cluster_failed_on: kept.and_then(|record| record.cluster_failed_on),
    }
}

fn give_back_lease(state: &dyn SharedState, lease: &LeaseToken) {
    give_back(&lease.resource.to_string(), release_hold(state, lease));
}

/// Raised by a caller that stopped waiting for its [`hand_over`], which then
/// changes nothing it has not sent yet. Clones share one flag.
#[derive(Debug, Clone, Default)]
pub struct Abandon(Arc<AtomicBool>);

impl Abandon {
    pub fn raise(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    fn check(&self) -> Result<(), SharedStateError> {
        if self.0.load(Ordering::SeqCst) {
            return Err(abandoned());
        }
        Ok(())
    }
}

/// What an abandoned hand-over ends with. Not a [`Handed`]: its caller stopped
/// listening, so no caller could match on it.
fn abandoned() -> SharedStateError {
    SharedStateError::Unreachable {
        detail: "the hand-over was abandoned".to_string(),
    }
}

/// The hand-over of a ticket from the driver that claimed it to the session
/// about to be launched.
#[derive(Debug, Clone, Copy)]
pub struct HandOver<'a> {
    pub ticket: &'a TicketRef,
    pub node: &'a str,
    /// The session that holds the claim now.
    pub driver: &'a str,
    /// The session about to be launched.
    pub session: &'a str,
    pub launched: Launched,
    pub abandon: &'a Abandon,
}

/// What a hand-over came to. Only [`Handed::Written`] and
/// [`Handed::NodeDecides`] allow a launch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Handed {
    NodeDecides,
    /// The session holds the lease and the row names it.
    Written(LeaseToken),
    /// Another holder claimed it in between.
    Held {
        holder: Principal,
        age_secs: u64,
    },
    /// Another node ran it in between.
    RanElsewhere(NodeSession),
}

/// Release the driver's lease, claim for the session, check the row and
/// write it: the primary never moves a live hold. A failed check or write
/// gives the session's lease back, so that nothing is spawned. Abandoned, it
/// stops before its next change and prints nothing.
pub fn hand_over(state: &dyn SharedState, over: &HandOver<'_>) -> Result<Handed, SharedStateError> {
    let Shared::Shared(row) = read_row(state, over.ticket)? else {
        return Ok(Handed::NodeDecides);
    };
    if let Some(row) = &row {
        if let Some(lease) = lease_of(state, row, over.driver)? {
            over.abandon.check()?;
            release_hold(state, &lease)?;
        }
    }
    over.abandon.check()?;
    let lease = match claim_for(state, over.ticket, over.session)? {
        TicketAnswer::NodeDecides => return Ok(Handed::NodeDecides),
        TicketAnswer::Held { holder, age_secs } => return Ok(Handed::Held { holder, age_secs }),
        TicketAnswer::Granted(lease) => lease,
    };
    let written = check_and_write(state, over, &lease);
    if let Err(abandoned) = over.abandon.check() {
        let _ = release_hold(state, &lease); // `withdraw` claimed since, or the hold ends by itself
        return Err(abandoned);
    }
    if !matches!(written, Ok(None)) {
        give_back_lease(state, &lease);
    }
    Ok(match written? {
        Some(launch) => Handed::RanElsewhere(launch),
        None => Handed::Written(lease),
    })
}

/// `Some` when the row names another node's session; else the row is
/// written for the hand-over's session.
fn check_and_write(
    state: &dyn SharedState,
    over: &HandOver<'_>,
    lease: &LeaseToken,
) -> Result<Option<NodeSession>, SharedStateError> {
    let row = match read_row(state, over.ticket)? {
        Shared::NodeDecides => None,
        Shared::Shared(row) => row,
    };
    let elsewhere = row
        .as_ref()
        .and_then(|row| launched_elsewhere(row, over.node))
        .filter(|launch| launch.session != over.session);
    if elsewhere.is_some() {
        return Ok(elsewhere);
    }
    let record = running_record(row.as_ref(), over.node, over.session, over.launched);
    over.abandon.check()?;
    state.write_fleet_row(lease, &record)?;
    Ok(None)
}

/// What a [`withdraw`] left. Either way no row names the session.
#[derive(Debug)]
pub enum Withdrawn {
    Nothing,
    /// The session's hold could not be given back; it ends by itself.
    Hold(SharedStateError),
}

/// Undo what an abandoned [`hand_over`] for `session` may have sent. The claim
/// comes first: it raises the epoch, so a write under the earlier lease is
/// refused whenever it arrives. Another holder's ticket is left alone. An error
/// means the row may still name `session`. Prints nothing.
pub fn withdraw(
    state: &dyn SharedState,
    ticket: &TicketRef,
    session: &str,
) -> Result<Withdrawn, SharedStateError> {
    let lease = match claim_for(state, ticket, session)? {
        TicketAnswer::NodeDecides | TicketAnswer::Held { .. } => return Ok(Withdrawn::Nothing),
        TicketAnswer::Granted(lease) => lease,
    };
    let cleared = clear_session(state, ticket, &lease, session);
    let released = release_hold(state, &lease);
    cleared?;
    Ok(match released {
        // `LeaseLost`: the abandoned call's own late claim took the epoch, and
        // that call gives the lease back.
        Ok(()) | Err(SharedStateError::LeaseLost { .. }) => Withdrawn::Nothing,
        Err(error) => Withdrawn::Hold(error),
    })
}

/// Write the row with no session, when it names `session`.
fn clear_session(
    state: &dyn SharedState,
    ticket: &TicketRef,
    lease: &LeaseToken,
    session: &str,
) -> Result<(), SharedStateError> {
    let Shared::Shared(Some(row)) = read_row(state, ticket)? else {
        return Ok(());
    };
    let Some(mut record) = row.written.map(|written| written.record) else {
        return Ok(());
    };
    if record.session.as_deref() == Some(session) {
        record.session = None;
        state.write_fleet_row(lease, &record)?;
    }
    Ok(())
}

/// What a release writes on the row before the lease goes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowChange {
    Keep,
    /// The session never ran: the row stops naming it.
    ClearSession,
    /// The session's cluster start failed on this day: the row stops naming
    /// it and carries the day.
    ClusterFailed(UtcDay),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Release {
    NodeDecides,
    /// The row's holder is not the session, or its hold lapsed, was taken
    /// and nothing was to be written: nothing was changed.
    NotHeld,
    /// The change is written and the hold given back; under a task scope the
    /// hold stays with the task.
    Released,
}

/// Give back the lease `session` holds on the ticket, after `change`. A
/// change that cannot be written keeps the hold, which ends by itself, so
/// that a later pass still finds the session on the row and writes it. With
/// [`RowChange::Keep`] a live hold is not resumed first, so a release that
/// fails never extends it; a lapsed hold nobody took is resumed and then
/// given back, so a peer does not take the ended session's ticket over, and
/// a give-back that fails after that resume leaves it held for one more TTL.
pub fn release(
    state: &dyn SharedState,
    ticket: &TicketRef,
    node: &str,
    session: &str,
    change: RowChange,
) -> Result<Release, SharedStateError> {
    let Shared::Shared(row) = read_row(state, ticket)? else {
        return Ok(Release::NodeDecides);
    };
    let Some(row) = row else {
        return Ok(Release::NotHeld);
    };
    if change == RowChange::Keep {
        return give_back_as_held(state, ticket, &row, session);
    }
    let (row, lease) = match lease_of(state, &row, session)? {
        Some(lease) => (row, lease),
        None => match lease_to_change(state, ticket, &row, node, session)? {
            Some(claimed) => claimed,
            None => return Ok(Release::NotHeld),
        },
    };
    if let Some(record) = changed_record(&row, node, session, change) {
        state.write_fleet_row(&lease, &record)?;
    }
    release_hold(state, &lease)?;
    Ok(Release::Released)
}

/// Give back the hold of `session` at the epoch `row` names. A refusal as
/// lost is an error when the row holds it under a newer epoch: the session
/// claimed it again, and that hold is left alone. The row is read before any
/// resume, which would extend the newer hold, and only a hold resumed at the
/// same epoch is given back. A claim landing between that read and the resume
/// is refused too, but may have its expiry extended. A hold that lapsed with no
/// taker is resumed and given back; once taken or released, there is nothing to
/// give back. A row read or a resume that fails is the error, and leaves a
/// lapsed hold as it is.
fn give_back_as_held(
    state: &dyn SharedState,
    ticket: &TicketRef,
    row: &FleetRow,
    session: &str,
) -> Result<Release, SharedStateError> {
    let Some(token) = token_of(state, row, session) else {
        return Ok(Release::NotHeld);
    };
    match name_forbidden_holder(state, &token.holder, release_hold(state, &token)) {
        Ok(()) => Ok(Release::Released),
        Err(lost @ SharedStateError::LeaseLost { .. }) => {
            if claimed_again(state, ticket, session, token.epoch)? {
                return Err(lost);
            }
            // A hold that lapsed with nobody taking it is resumed and then
            // given back: left lapsed, a peer would take the ended session's
            // ticket over and do its work again.
            match name_forbidden_holder(state, &token.holder, state.resume(&token)) {
                Ok(Shared::Shared(live)) if live.epoch == token.epoch => {
                    release_hold(state, &live)?;
                    return Ok(Release::Released);
                }
                Ok(_) | Err(SharedStateError::LeaseLost { .. }) => {}
                // The hold was not given back: the caller says so.
                Err(error) => return Err(error),
            }
            if claimed_again(state, ticket, session, token.epoch)? {
                Err(lost)
            } else {
                Ok(Release::NotHeld)
            }
        }
        Err(error) => Err(error),
    }
}

/// Whether the row holds the ticket for `session` under another epoch than
/// `epoch`.
fn claimed_again(
    state: &dyn SharedState,
    ticket: &TicketRef,
    session: &str,
    epoch: u64,
) -> Result<bool, SharedStateError> {
    Ok(match read_row(state, ticket)? {
        Shared::Shared(Some(row)) => {
            token_of(state, &row, session).is_some_and(|newer| newer.epoch != epoch)
        }
        Shared::Shared(None) | Shared::NodeDecides => false,
    })
}

/// A row nobody holds that still names `node`'s `session` is claimed for it,
/// so that a change to what it says can be written: a claim whose claim file
/// could not be written gives its lease back and leaves the row behind.
fn lease_to_change(
    state: &dyn SharedState,
    ticket: &TicketRef,
    row: &FleetRow,
    node: &str,
    session: &str,
) -> Result<Option<(FleetRow, LeaseToken)>, SharedStateError> {
    let names = |row: &FleetRow| {
        row.hold.is_none()
            && row.written.as_ref().is_some_and(|written| {
                written.record.node == node && written.record.session.as_deref() == Some(session)
            })
    };
    if !names(row) {
        return Ok(None);
    }
    let TicketAnswer::Granted(lease) = claim_for(state, ticket, session)? else {
        return Ok(None);
    };
    Ok(match read_row(state, ticket)? {
        Shared::Shared(Some(row)) => Some((row, lease)),
        Shared::Shared(None) | Shared::NodeDecides => {
            give_back_lease(state, &lease);
            None
        }
    })
}

/// Say on the row that `node`'s `session` ended held, so that a peer reports
/// it with `node` gone. Written only when the row names both, says running and
/// has no hold or the session's own; false when nothing was written. The lease
/// is given back on every path after its grant.
// holds-until: a process killed between grant and write, on a node that never
// runs again, leaves a hold that lapses and opens the row to takeover; closing
// it needs a new primary operation.
pub fn mark_held(
    state: &dyn SharedState,
    ticket: &TicketRef,
    node: &str,
    session: &str,
) -> Result<bool, SharedStateError> {
    let Shared::Shared(Some(row)) = read_row(state, ticket)? else {
        return Ok(false);
    };
    if running_as(&row, node, session).is_none() {
        return Ok(false);
    }
    let lease = match lease_of(state, &row, session)? {
        Some(lease) => lease,
        // Another holder's, lapsed or not: a claim would take a lapsed one.
        None if row.hold.is_some() => return Ok(false),
        // `write_held` reads the row again under the grant.
        None => match claim_for(state, ticket, session)? {
            TicketAnswer::Granted(lease) => lease,
            TicketAnswer::NodeDecides | TicketAnswer::Held { .. } => return Ok(false),
        },
    };
    let written = write_held(state, ticket, &lease, node, session);
    give_back_lease(state, &lease);
    written
}

/// The row's record, when it says `node` runs `session`.
fn running_as<'a>(row: &'a FleetRow, node: &str, session: &str) -> Option<&'a FleetRecord> {
    let record = &row.written.as_ref()?.record;
    (record.node == node
        && record.session.as_deref() == Some(session)
        && record.state == RowState::Running)
        .then_some(record)
}

/// Under `lease`: the row read after the grant, written as held when it still
/// says `node` runs `session`.
fn write_held(
    state: &dyn SharedState,
    ticket: &TicketRef,
    lease: &LeaseToken,
    node: &str,
    session: &str,
) -> Result<bool, SharedStateError> {
    let Shared::Shared(Some(row)) = read_row(state, ticket)? else {
        return Ok(false);
    };
    let Some(record) = running_as(&row, node, session) else {
        return Ok(false);
    };
    let held = FleetRecord {
        state: RowState::Held,
        ..record.clone()
    };
    state.write_fleet_row(lease, &held)?;
    Ok(true)
}

/// The record `change` leaves, `None` when it writes nothing.
fn changed_record(
    row: &FleetRow,
    node: &str,
    session: &str,
    change: RowChange,
) -> Option<FleetRecord> {
    let written = row.written.as_ref().map(|written| written.record.clone());
    let failed_on = match change {
        RowChange::Keep => return None,
        RowChange::ClearSession => {
            written.as_ref()?;
            None
        }
        RowChange::ClusterFailed(day) => Some(day),
    };
    let mut record = written.unwrap_or_else(|| FleetRecord {
        node: node.to_string(),
        session: None,
        launched: Launched::Tick,
        state: RowState::Running,
        report: None,
        attempts: 0,
        cluster_failed_on: None,
    });
    if record.session.as_deref() == Some(session) {
        record.session = None;
    }
    record.cluster_failed_on = failed_on.or(record.cluster_failed_on);
    Some(record)
}

/// What the renewal of one running session came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Renewal {
    NodeDecides,
    Renewed,
    /// Nobody held the row; the session holds it now.
    Claimed,
    /// Two sessions may be on the ticket.
    Lost {
        holder: Principal,
    },
}

/// Keep the lease of a session found running: resume it, or claim a row
/// nobody holds, and write the record when the row lacks it. A write that
/// fails keeps the hold, and the next renewal writes it. When the row names
/// another node's session, the lease goes back before [`Renewal::Lost`]; a
/// session holding no lease there is answered `Lost` without a claim, so its
/// node's later passes never hold the row while that session renews.
pub fn renew(
    state: &dyn SharedState,
    ticket: &TicketRef,
    node: &str,
    session: &str,
    launched: Launched,
) -> Result<Renewal, SharedStateError> {
    let Shared::Shared(row) = read_row(state, ticket)? else {
        return Ok(Renewal::NodeDecides);
    };
    if let Some(row) = &row {
        if let Some(lease) = lease_of(state, row, session)? {
            if let Some(theirs) = other_session(row, node, session) {
                give_back_lease(state, &lease);
                return Ok(lost_to(theirs));
            }
            write_missing(state, &lease, Some(row), node, session, launched)?;
            return Ok(Renewal::Renewed);
        }
        if let Some(theirs) = other_session(row, node, session) {
            return Ok(lost_to(theirs));
        }
    }
    let lease = match claim_for(state, ticket, session)? {
        TicketAnswer::NodeDecides => return Ok(Renewal::NodeDecides),
        TicketAnswer::Held { holder, .. } => return Ok(Renewal::Lost { holder }),
        TicketAnswer::Granted(lease) => lease,
    };
    let row = match read_row(state, ticket)? {
        Shared::NodeDecides => None,
        Shared::Shared(row) => row,
    };
    // The row may have changed since the first read.
    if let Some(theirs) = row
        .as_ref()
        .and_then(|row| other_session(row, node, session))
    {
        give_back_lease(state, &lease);
        return Ok(lost_to(theirs));
    }
    write_missing(state, &lease, row.as_ref(), node, session, launched)?;
    Ok(Renewal::Claimed)
}

/// The session another node launched on `row`, unless it is `session` itself.
fn other_session(row: &FleetRow, node: &str, session: &str) -> Option<NodeSession> {
    launched_elsewhere(row, node).filter(|launch| launch.session != session)
}

fn lost_to(theirs: NodeSession) -> Renewal {
    Renewal::Lost {
        holder: Principal::operator(theirs.session),
    }
}

fn write_missing(
    state: &dyn SharedState,
    lease: &LeaseToken,
    row: Option<&FleetRow>,
    node: &str,
    session: &str,
    launched: Launched,
) -> Result<(), SharedStateError> {
    let named = row
        .and_then(|row| row.written.as_ref())
        .map(|written| &written.record)
        .filter(|record| record.node == node && record.session.as_deref() == Some(session));
    let missing = match named {
        None => Some(running_record(row, node, session, launched)),
        Some(record) => match record.state {
            // Found running again after its hold was written.
            RowState::Held => Some(FleetRecord {
                state: RowState::Running,
                ..record.clone()
            }),
            RowState::Running | RowState::Reported | RowState::Folding | RowState::Folded => None,
        },
    };
    if let Some(record) = missing {
        state.write_fleet_row(lease, &record)?;
    }
    Ok(())
}
