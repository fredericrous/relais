//! The claim, hand-over and release cores (ADR-0122): the claim file and
//! the shared primary's hold moved together. Each takes the state, the store,
//! the programme and the node name, so a test runs it on a `FakeState`.

use std::sync::Arc;
use std::time::Duration;

use greenlift::shared_state::node::{within, NodeError};
use greenlift::shared_state::tick::{self, Handed, NodeSession, RowChange, TicketRef};
use greenlift::shared_state::{
    Launched, LocalState, Selection, SharedState, SharedStateError, TicketGrant,
};
use greenlift_programme::programme::claim;

use super::claim_cli::claim_io;
use super::CliError;

/// What the claim, hand-over and release cores act on.
#[derive(Clone, Copy)]
pub(super) struct ClaimSite<'a> {
    pub(super) shared: &'a Arc<dyn SharedState>,
    pub(super) store: &'a claim::Store,
    pub(super) state: &'a claim::ProgrammeState,
    /// This node's name, as the rows name it.
    pub(super) node: &'a str,
}

/// This node's name on the shared state.
pub(super) fn node_name(shared: &dyn SharedState) -> Result<String, CliError> {
    greenlift::shared_state::node::seat_holder(
        shared.selection(),
        greenlift_core::procs::host_name(),
    )
    .map(|node| node.id)
    .ok_or_else(|| {
        crate::cli::ctx::node_error(
            "claiming the ticket",
            NodeError::Shared(SharedStateError::Refused {
                reason: "this host has no usable name to claim under on a shared primary"
                    .to_string(),
            }),
        )
    })
}

/// The shared state and node name a release acts through. A release never
/// fails on the shared half: with no state to give the hold back to, one
/// warning says it ends by itself and the claim file alone is deleted.
pub(super) fn release_state(
    built: Result<Arc<dyn SharedState>, CliError>,
) -> (Arc<dyn SharedState>, String) {
    let named = built.and_then(|shared| {
        let node = node_name(&*shared)?;
        Ok((shared, node))
    });
    named.unwrap_or_else(|error| {
        eprintln!(
            "greenlift: warning: could not give back the shared hold: {error}; it ends by itself"
        );
        (Arc::new(LocalState::new()), "local".to_string())
    })
}

/// Ticket `id` as a shared primary keys it: `None` under a local state, and
/// with no shared key, under which nothing can have been claimed.
pub(super) fn shared_ticket(site: &ClaimSite<'_>, id: &str) -> Option<TicketRef> {
    match site.shared.selection() {
        Selection::Local => None,
        Selection::External => site
            .state
            .shared_repo_key
            .as_ref()
            .map(|repo_key| TicketRef {
                repo_key: repo_key.clone(),
                slug: site.state.slug.clone(),
                id: id.to_string(),
            }),
    }
}

/// Claims `id` for `session` as `work`, through the shared state and then
/// the claim file: the core `claim` runs. It prints nothing but the one line
/// a shared hold that could not be given back earns. The inner error is a
/// claim-store failure (a lock that stayed held, or I/O), which each caller
/// reports its own way.
pub(super) fn take_ticket(
    site: &ClaimSite<'_>,
    id: &str,
    session: &str,
    contest: claim::Contest,
    now: i64,
) -> Result<Result<TicketGrant, claim::ClaimError>, CliError> {
    let ClaimSite {
        shared,
        store,
        state,
        node,
    } = *site;
    store.forget_ended(session).map_err(claim_io)?;
    let holder = greenlift::shared_state::Principal::operator(session.to_string());
    let taken = greenlift::shared_state::node::claim_ticket(
        &**shared,
        store,
        &greenlift::shared_state::TicketClaim {
            key: &state.key,
            shared_key: state.shared_repo_key.as_deref(),
            node,
            closed: &state.closed,
            id,
            holder: &holder,
            repo_display: &state.repo_path,
            contest,
            now,
        },
    );
    match taken {
        Ok(grant) => Ok(Ok(grant)),
        Err(NodeError::Claim(error)) => Ok(Err(error)),
        // The claim file failed after a shared grant and the grant could
        // not be given back: the claim's own outcome still prints, with its
        // retry command, and the release failure is one more line.
        Err(NodeError::Compensation { local, release }) => match *local {
            NodeError::Claim(error) => {
                eprintln!("greenlift: the shared hold could not be given back: {release}");
                Ok(Err(error))
            }
            local => {
                let joined = NodeError::Compensation {
                    local: Box::new(local),
                    release,
                };
                Err(crate::cli::ctx::node_error("claiming the ticket", joined))
            }
        },
        Err(
            other @ (NodeError::Shared(_)
            | NodeError::Lock { .. }
            | NodeError::Ledger(_)
            | NodeError::Registry(_)),
        ) => Err(crate::cli::ctx::node_error("claiming the ticket", other)),
    }
}

/// How a claim file's holder is named to a person.
pub(super) fn holder_label(holder: &claim::Holder) -> String {
    match holder {
        claim::Holder::Session { kind, .. } => format!("{} ({})", holder.short(), kind.as_str()),
        claim::Holder::Unreadable => holder.short(),
    }
}

pub(super) fn short(session: &str) -> String {
    session.chars().take(8).collect()
}

/// What the hand-over core came to.
#[derive(Debug)]
pub(super) enum Moved {
    /// The fresh session holds the claim, and the shared row names it.
    Session,
    NotMoved(NotMoved),
}

/// Why the claim did not move to the fresh session.
#[derive(Debug)]
pub(super) enum NotMoved {
    ClaimStore(claim::ClaimError),
    /// The label of the session that holds the ticket.
    HeldBy(String),
    RanElsewhere(NodeSession),
    /// The driver's claim was gone.
    Vanished,
}

/// The hand-over core. A shared primary moves first ([`tick::hand_over`]),
/// then the claim file; a claim that does not move leaves nothing of
/// `session` on the primary.
pub(super) fn hand_over_core(
    site: &ClaimSite<'_>,
    id: &str,
    driver: &str,
    session: &str,
    launched: Launched,
    now: i64,
) -> Result<Moved, CliError> {
    if let Some(ticket) = shared_ticket(site, id) {
        match hand_over_shared(site, ticket, driver, session, launched)? {
            Handed::NodeDecides | Handed::Written(_) => {}
            Handed::Held { holder, .. } => {
                return Ok(Moved::NotMoved(NotMoved::HeldBy(short(&holder.id))))
            }
            Handed::RanElsewhere(launch) => {
                return Ok(Moved::NotMoved(NotMoved::RanElsewhere(launch)))
            }
        }
    }
    let moved = move_claim(site, id, driver, session, now);
    if !matches!(moved, Ok(Moved::Session)) {
        drop_shared_hold(site, id, session, RowChange::ClearSession);
    }
    moved
}

/// How long the hand-over waits for the shared state: it reads, resumes,
/// releases, claims and writes, as a drive's call does.
const SHARED_HAND_OVER_DEADLINE: Duration = Duration::from_secs(5);

/// [`tick::hand_over`] under its deadline. With no answer the call may still
/// take the hold, so it is given back and the row cleared.
fn hand_over_shared(
    site: &ClaimSite<'_>,
    ticket: TicketRef,
    driver: &str,
    session: &str,
    launched: Launched,
) -> Result<Handed, CliError> {
    let id = ticket.id.clone();
    let (node, driver, fresh) = (
        site.node.to_string(),
        driver.to_string(),
        session.to_string(),
    );
    let answer = within(site.shared, SHARED_HAND_OVER_DEADLINE, move |state| {
        let over = tick::HandOver {
            ticket: &ticket,
            node: &node,
            driver: &driver,
            session: &fresh,
            launched,
        };
        tick::hand_over(state, &over)
    });
    answer
        .unwrap_or_else(|unanswered| {
            drop_shared_hold(site, &id, session, RowChange::ClearSession);
            Err(SharedStateError::Unreachable {
                detail: unanswered.to_string(),
            })
        })
        .map_err(|error| super::super::ctx::shared_state_error("handing the ticket over", error))
}

/// Moves the driver's claim file to `session`.
fn move_claim(
    site: &ClaimSite<'_>,
    id: &str,
    driver: &str,
    session: &str,
    now: i64,
) -> Result<Moved, CliError> {
    let take = |session: &str| take_ticket(site, id, session, claim::Contest::Steal, now);
    let grant = match take(session)? {
        Ok(grant) => grant,
        Err(error) => return Ok(Moved::NotMoved(NotMoved::ClaimStore(error))),
    };
    let from = match grant.taken {
        claim::Taken::Claimed { from, .. } => from,
        claim::Taken::Refused { holder, .. } => {
            return Ok(Moved::NotMoved(match grant.launched_by {
                Some(launch) => NotMoved::RanElsewhere(launch),
                None => NotMoved::HeldBy(holder_label(&holder)),
            }))
        }
    };
    Ok(match previous_holder(from.as_ref(), driver) {
        Previous::FromDriver => Moved::Session,
        Previous::TakeBack(previous) => {
            // Another session claimed between the check and the handover:
            // the ticket goes back to it, and nothing is launched. A shared
            // primary grants it only once the fresh session has let go.
            drop_shared_hold(site, id, session, RowChange::ClearSession);
            let given_back = match take(&previous) {
                Ok(Ok(grant)) => match grant.taken {
                    claim::Taken::Claimed { .. } => Ok(()),
                    claim::Taken::Refused { holder, .. } => {
                        Err(format!("{} holds it", holder_label(&holder)))
                    }
                },
                Ok(Err(error)) => Err(error.to_string()),
                Err(error) => Err(error.to_string()),
            };
            if let Err(why) = given_back {
                // Never leave the ticket with a session id nothing runs as.
                let released = release_claim(site, id, session, RowChange::ClearSession, now);
                eprintln!(
                    "greenlift: could not give {} {} {id} back to {}: {why}; {}",
                    site.state.repo,
                    site.state.slug,
                    short(&previous),
                    if released {
                        "the claim was released"
                    } else {
                        "the claim ends at its hold"
                    }
                );
            }
            Moved::NotMoved(NotMoved::HeldBy(short(&previous)))
        }
        Previous::Vanished => {
            release_claim(site, id, session, RowChange::ClearSession, now);
            Moved::NotMoved(NotMoved::Vanished)
        }
    })
}

/// What the handover's previous holder says.
#[derive(Debug, PartialEq, Eq)]
enum Previous {
    /// The driver's claim moved: launch.
    FromDriver,
    /// Another session's claim was taken: give it back to that session.
    TakeBack(String),
    /// No claim was there any more.
    Vanished,
}

fn previous_holder(from: Option<&claim::Holder>, driver: &str) -> Previous {
    match from {
        Some(claim::Holder::Session { id, .. }) if id == driver => Previous::FromDriver,
        Some(claim::Holder::Session { id, .. }) => Previous::TakeBack(id.clone()),
        Some(claim::Holder::Unreadable) | None => Previous::Vanished,
    }
}

/// How long a release waits for the shared state. It is a read, a resume, a
/// write and a release, so longer than one hook call
/// (`SHARED_CLAIM_DEADLINE`).
const SHARED_RELEASE_DEADLINE: Duration = Duration::from_secs(3);

/// Whether a release first sweeps the claims of closed tickets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Sweep {
    ClosedTickets,
    Nothing,
}

/// Gives back the lease `session` holds on ticket `id` on a shared primary,
/// after `change`: the warning to say when it could not be done in
/// `deadline`. Nothing is called under a local state.
fn give_back_shared(
    site: &ClaimSite<'_>,
    id: &str,
    session: &str,
    change: RowChange,
    deadline: Duration,
) -> Option<String> {
    let ticket = shared_ticket(site, id)?;
    let (node, holder) = (site.node.to_string(), session.to_string());
    let answer = within(site.shared, deadline, move |state| {
        tick::release(state, &ticket, &node, &holder, change)
    });
    let why = match answer {
        Ok(Ok(_)) => return None,
        Ok(Err(error)) => error.to_string(),
        Err(unanswered) => unanswered.to_string(),
    };
    // A row that still names the session keeps every other node off it.
    let stays = match change {
        RowChange::ClearSession => {
            ", and the ticket stays with this node until this node starts it again"
        }
        RowChange::Keep | RowChange::ClusterFailed(_) => "",
    };
    Some(format!(
        "greenlift: warning: could not give back the shared hold of {session} on {} {} {id}: {why}; it ends by itself{stays}",
        site.state.repo, site.state.slug
    ))
}

/// [`give_back_shared`] within the release deadline, its warning said.
fn drop_shared_hold(site: &ClaimSite<'_>, id: &str, session: &str, change: RowChange) {
    if let Some(warning) = give_back_shared(site, id, session, change, SHARED_RELEASE_DEADLINE) {
        eprintln!("{warning}");
    }
}

/// The release core: deletes `session`'s claim file on ticket `id`, then,
/// with the claim store's lock let go, gives the shared lease back, whether
/// or not a file was there.
pub(super) fn release_core(
    site: &ClaimSite<'_>,
    id: &str,
    session: &str,
    change: RowChange,
    sweep: Sweep,
    now: i64,
) -> Result<claim::Released, claim::ClaimError> {
    let released = site
        .store
        .lock(&site.state.key, claim::LOCK_WAIT, now)
        .and_then(|lock| {
            if sweep == Sweep::ClosedTickets {
                lock.sweep(&site.state.closed, now)?;
            }
            lock.release(id, session, now)
        });
    drop_shared_hold(site, id, session, change);
    released
}

/// Deletes `session`'s claim on ticket `id`, best effort: whether one was
/// released. A failure is one stderr line; the claim then ends at its hold.
/// A claim already gone (SessionEnd deleted it) is not a failure.
pub(super) fn release_claim(
    site: &ClaimSite<'_>,
    id: &str,
    session: &str,
    change: RowChange,
    now: i64,
) -> bool {
    match release_core(site, id, session, change, Sweep::Nothing, now) {
        Ok(claim::Released::Released) => true,
        Ok(claim::Released::Absent | claim::Released::NotHolder { .. }) => false,
        Err(error) => {
            eprintln!("greenlift: warning: could not release the claim of {session}: {error}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use greenlift::shared_state::fake::FakeState;
    use greenlift::shared_state::{
        FleetRecord, FleetRow, Principal, RowState, Shared, TicketAnswer, TicketRequest, UtcDay,
    };
    use greenlift_core::test_support::{temp_dir, TempDir};
    use greenlift_programme::programme::claim::{ClaimKey, Contest, Store, Taken};
    use greenlift_programme::programme::pause;

    use super::super::launch::{refuse_paused, unspawned_change};
    use super::super::now_unix;
    use super::super::take::refusal_lines;
    use super::*;

    fn session(id: &str) -> claim::Holder {
        claim::Holder::Session {
            id: id.to_string(),
            kind: claim::Kind::Work,
        }
    }

    #[test]
    fn a_handover_launches_only_from_the_driver() {
        assert_eq!(
            previous_holder(Some(&session("d")), "d"),
            Previous::FromDriver
        );
        assert_eq!(
            previous_holder(Some(&session("x")), "d"),
            Previous::TakeBack("x".to_string())
        );
        assert_eq!(previous_holder(None, "d"), Previous::Vanished);
        assert_eq!(
            previous_holder(Some(&claim::Holder::Unreadable), "d"),
            Previous::Vanished
        );
    }

    const ID: &str = "t1";

    struct Fixture {
        fake: FakeState,
        shared: Arc<dyn SharedState>,
        store: Store,
        state: claim::ProgrammeState,
        _dir: TempDir,
    }

    impl Fixture {
        fn new(test: &str) -> Self {
            let dir = temp_dir(&format!("hold-{test}"));
            let fake = FakeState::new();
            Self {
                shared: Arc::new(fake.clone()),
                fake,
                store: Store::in_state_dir(&dir),
                state: claim::ProgrammeState {
                    repo: "alpha".into(),
                    repo_path: "/r".into(),
                    slug: "prog".into(),
                    key: ClaimKey {
                        repo_key: "path-key".into(),
                        slug: "prog".into(),
                    },
                    shared_repo_key: Some("owner:alpha".into()),
                    ready: Vec::new(),
                    open: BTreeMap::from([(ID.to_string(), "one".to_string())]),
                    closed: BTreeSet::new(),
                    branch_held: BTreeSet::new(),
                },
                _dir: dir,
            }
        }

        fn site(&self) -> ClaimSite<'_> {
            ClaimSite {
                shared: &self.shared,
                store: &self.store,
                state: &self.state,
                node: "mac",
            }
        }

        fn claim(&self, session: &str) -> TicketGrant {
            take_ticket(&self.site(), ID, session, Contest::Refuse, now_unix())
                .expect("answered")
                .expect("claim store")
        }

        fn hand_over(&self) -> Moved {
            hand_over_core(
                &self.site(),
                ID,
                "driver",
                "fresh",
                Launched::Hand,
                now_unix(),
            )
            .expect("answered")
        }

        fn row(&self) -> FleetRow {
            let ticket = shared_ticket(&self.site(), ID).expect("shared");
            match tick::read_row(&self.fake, &ticket).expect("read") {
                Shared::Shared(Some(row)) => row,
                other => panic!("no row: {other:?}"),
            }
        }

        fn record(&self) -> FleetRecord {
            self.row().written.expect("written").record
        }

        fn file_holder(&self) -> Option<String> {
            let holds = self
                .store
                .holds(&self.state.key, now_unix())
                .expect("holds");
            holds.get(ID).map(|hold| hold.holder.short())
        }
    }

    fn peer_request() -> TicketRequest {
        TicketRequest {
            repo_key: "owner:alpha".into(),
            slug: "prog".into(),
            id: ID.into(),
            holder: Principal::operator("peer"),
            contest: Contest::Refuse,
        }
    }

    #[test]
    fn a_hand_over_writes_the_row_and_moves_the_claim_file() {
        let at = Fixture::new("over");
        at.claim("driver");
        assert!(matches!(at.hand_over(), Moved::Session));
        let record = at.record();
        assert_eq!(record.session.as_deref(), Some("fresh"));
        assert_eq!(record.node, "mac");
        assert_eq!(
            at.row().hold.expect("held").holder,
            Principal::operator("fresh")
        );
        assert_eq!(at.file_holder().as_deref(), Some("fresh"));
    }

    #[test]
    fn a_peer_that_claims_inside_the_hand_over_wins() {
        let at = Fixture::new("held");
        at.claim("driver");
        at.fake.after_next_release(|state| {
            state.claim_ticket(&peer_request()).expect("peer");
        });
        assert!(matches!(
            at.hand_over(),
            Moved::NotMoved(NotMoved::HeldBy(_))
        ));
        assert_eq!(
            at.row().hold.expect("held").holder,
            Principal::operator("peer")
        );
        assert_eq!(at.file_holder().as_deref(), Some("driver"));
    }

    #[test]
    fn a_peer_that_ran_the_ticket_inside_the_hand_over_keeps_its_row() {
        let at = Fixture::new("ran");
        at.claim("driver");
        at.fake.after_next_release(|state| {
            let TicketAnswer::Granted(lease) = state.claim_ticket(&peer_request()).expect("peer")
            else {
                panic!("the peer is granted");
            };
            let record = FleetRecord {
                node: "homelab".into(),
                session: Some("peer".into()),
                launched: Launched::Tick,
                state: RowState::Running,
                report: None,
                attempts: 0,
                cluster_failed_on: None,
            };
            state.write_fleet_row(&lease, &record).expect("write");
            state.release_ticket(&lease).expect("release");
        });
        assert!(matches!(
            at.hand_over(),
            Moved::NotMoved(NotMoved::RanElsewhere(_))
        ));
        assert_eq!(at.row().hold, None);
        assert_eq!(at.record().session.as_deref(), Some("peer"));
        assert_eq!(at.record().node, "homelab");
    }

    #[test]
    fn a_spawn_failure_leaves_no_hold_and_a_row_naming_no_session() {
        let at = Fixture::new("spawn");
        at.claim("driver");
        at.hand_over();
        let change = unspawned_change(false, true);
        assert!(release_claim(&at.site(), ID, "fresh", change, now_unix()));
        assert_eq!(at.row().hold, None);
        assert_eq!(at.record().session, None);
        assert_eq!(at.record().cluster_failed_on, None);
        assert_eq!(at.file_holder(), None);
    }

    #[test]
    fn an_unspawnable_cluster_launcher_leaves_the_day_on_the_row() {
        let at = Fixture::new("cluster");
        at.claim("driver");
        at.hand_over();
        let day = || {
            UtcDay::parse(&greenlift_programme::programme::orchestrator::today()).expect("a day")
        };
        let before = day();
        release_claim(
            &at.site(),
            ID,
            "fresh",
            unspawned_change(true, false),
            now_unix(),
        );
        let failed = at.record().cluster_failed_on.expect("a day");
        assert!(failed == before || failed == day(), "{failed}");
        assert_eq!(at.record().session, None);
        assert_eq!(at.row().hold, None);
    }

    /// The claim file failed after the hand-over: the primary's lease is
    /// already gone, and the row still names the session.
    #[test]
    fn a_row_nobody_holds_is_still_cleared_of_its_session() {
        let at = Fixture::new("free-row");
        at.claim("driver");
        at.hand_over();
        release_claim(&at.site(), ID, "fresh", RowChange::Keep, now_unix());
        assert_eq!(at.record().session.as_deref(), Some("fresh"));
        release_claim(&at.site(), ID, "fresh", RowChange::ClearSession, now_unix());
        assert_eq!(at.record().session, None);
        assert_eq!(at.row().hold, None);
    }

    #[test]
    fn a_release_on_a_paused_map_leaves_no_hold() {
        let at = Fixture::new("paused");
        at.claim("driver");
        let held = pause::Held {
            reason: "freeze".into(),
            until: "2027-01-01".into(),
            unreadable: None,
        };
        refuse_paused(&at.site(), ID, "driver", &held, now_unix());
        assert_eq!(at.row().hold, None);
        assert_eq!(at.file_holder(), None);
    }

    #[test]
    fn a_release_with_no_claim_file_gives_the_shared_hold_back() {
        let at = Fixture::new("absent");
        at.fake.claim_ticket(&peer_request()).expect("claim");
        let released = release_core(
            &at.site(),
            ID,
            "peer",
            RowChange::Keep,
            Sweep::ClosedTickets,
            now_unix(),
        );
        assert_eq!(released.expect("store"), claim::Released::Absent);
        assert_eq!(at.row().hold, None);
    }

    #[test]
    fn a_release_the_state_never_answers_ends_at_its_deadline_with_a_warning() {
        let at = Fixture::new("silent");
        at.claim("driver");
        let (sender, receiver) = std::sync::mpsc::channel::<()>();
        at.fake.after_next_release(move |_| {
            // Returns only when the test drops the sender.
            let _ = receiver.recv();
        });
        let warning = give_back_shared(
            &at.site(),
            ID,
            "driver",
            RowChange::Keep,
            Duration::from_millis(100),
        )
        .expect("a warning");
        assert!(warning.contains("it ends by itself"), "{warning}");
        assert!(warning.contains("within 100 ms"), "{warning}");
        drop(sender);
    }

    #[test]
    fn a_refusal_by_the_primary_offers_no_steal() {
        let at = Fixture::new("refusal");
        at.fake.claim_ticket(&peer_request()).expect("peer");
        let grant = at.claim("driver");
        let Taken::Refused { holder, age_secs } = grant.taken else {
            panic!("refused");
        };
        let lines = |selection, launched_by: Option<&NodeSession>| {
            refusal_lines(
                selection,
                &at.state,
                ID,
                None,
                &holder,
                age_secs,
                launched_by,
            )
        };
        let primary = lines(Selection::External, None);
        assert!(primary.iter().all(|line| !line.contains("--steal")));
        assert!(primary[0].contains("is held by peer"), "{primary:?}");
        assert_eq!(
            primary[1..],
            ["next: greenlift programme next --from alpha:prog"]
        );
        let elsewhere = NodeSession {
            node: "homelab".into(),
            session: "peer".into(),
        };
        assert_eq!(
            lines(Selection::External, Some(&elsewhere)),
            [
                "greenlift: alpha prog t1 is on homelab, in session peer",
                "next: on homelab, greenlift programme drive prog",
            ]
        );
        assert!(lines(Selection::Local, None)
            .iter()
            .any(|line| line.ends_with("--steal")));
    }
}
