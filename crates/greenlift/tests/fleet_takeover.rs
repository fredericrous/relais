//! A lapsed lease is taken over once and the old session is fenced
//! (ADR-0122): two nodes, one `FakeState` whose clock the test moves by hand.
//! The Mac launches a ticket and goes quiet; the cluster host takes the
//! ticket once the lease lapses, through the same claim and hand-over the
//! drive runs.

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use greenlift::shared_state::fake::FakeState;
use greenlift::shared_state::node::claim_ticket;
use greenlift::shared_state::tick::{
    hand_over, mark_held, open_to_takeover, placement, read_row_at, release, renew, Abandon,
    HandOver, Handed, HostKind, NodeSession, PeerSeats, Placement, Release, Renewal, RowChange,
    StartQuestion, TicketRef, HAND_CLAIM_SECS, LEASE_TTL_SECS,
};
use greenlift::shared_state::{
    FleetRecord, FleetRow, Launched, NodeBeat, Principal, RowState, Shared, SharedState,
    SharedStateError, TicketAnswer, TicketClaim, TicketGrant, TicketRequest, UtcDay,
};
use greenlift_core::test_support::{temp_dir, TempDir};
use greenlift_programme::programme::claim::{ClaimKey, Contest, Store, Taken};
use greenlift_programme::programme::place::Candidate;

const SHARED_KEY: &str = "owner:homelab";
const REPO: &str = "homelab";
const SLUG: &str = "prog";
const ID: &str = "t1";

struct Node {
    name: &'static str,
    host: HostKind,
    store: Store,
    _dir: TempDir,
}

impl Node {
    fn new(test: &str, name: &'static str, host: HostKind) -> Self {
        let dir = temp_dir(&format!("fleet-takeover-{test}-{name}"));
        Self {
            name,
            host,
            store: Store::in_state_dir(&dir),
            _dir: dir,
        }
    }

    fn mac(test: &str) -> Self {
        Self::new(test, "mac", HostKind::Mac)
    }

    fn cluster(test: &str) -> Self {
        Self::new(test, "homelab", HostKind::Cluster)
    }

    fn launchers(&self) -> BTreeMap<String, ()> {
        match self.host {
            HostKind::Mac => BTreeMap::new(),
            HostKind::Cluster => BTreeMap::from([(REPO.to_string(), ())]),
        }
    }

    fn claim(&self, state: &dyn SharedState, session: &str) -> TicketGrant {
        let now = clock(state);
        claim_ticket(
            state,
            &self.store,
            &TicketClaim {
                key: &ClaimKey {
                    repo_key: format!("path-of-{}", self.name),
                    slug: SLUG.into(),
                },
                shared_key: Some(SHARED_KEY),
                node: self.name,
                closed: &BTreeSet::new(),
                id: ID,
                holder: &Principal::operator(session),
                repo_display: "/r",
                contest: Contest::Refuse,
                now,
            },
        )
        .expect("answered")
    }

    /// One pass over the one ticket, as the drive walks it: place, claim,
    /// hand over. The session launched, if any. [`Launch::Fails`] stops the
    /// hand-over before it starts, as a launch that fails does.
    fn tick_with(
        &self,
        state: &dyn SharedState,
        pass: u32,
        launched: Launched,
        launch: Launch,
    ) -> Option<String> {
        state
            .beat_node(&NodeBeat {
                node: self.name.into(),
                free_seats: u32::from(self.host == HostKind::Cluster),
                repos: self.launchers().into_keys().collect(),
            })
            .expect("beat");
        let mut peers = PeerSeats::fresh(&state.fleet_nodes().expect("nodes"), self.name);
        let (row, now) = row_at(state);
        let launchers = self.launchers();
        let question = StartQuestion {
            ticket: Candidate {
                place: None,
                map_repo: REPO,
                repos: None,
                launchers: &launchers,
            },
            row: row.as_ref(),
            node: self.name,
            now,
            today: UtcDay::parse("2027-01-15").expect("a day"),
            failed_here: false,
            free_seats: 1,
        };
        if placement(self.host, &question, &mut peers) != Placement::Here {
            return None;
        }
        let driver = format!("driver-{}-{pass}", self.name);
        let grant = self.claim(state, &driver);
        if !matches!(grant.taken, Taken::Claimed { .. }) {
            return None;
        }
        let ticket = shared();
        if launch == Launch::Fails {
            // The launch failed before its session existed: the claim goes back.
            release(state, &ticket, self.name, &driver, RowChange::Keep).expect("released");
            self.store
                .end_session_once(&driver, clock(state))
                .expect("local claim released");
            return None;
        }
        let session = format!("{}-{pass}", self.name);
        let handed = hand_over(
            state,
            &HandOver {
                ticket: &ticket,
                node: self.name,
                driver: &driver,
                session: &session,
                launched,
                abandon: &Abandon::default(),
            },
        )
        .expect("handed");
        matches!(handed, Handed::Written(_)).then_some(session)
    }

    fn tick(&self, state: &dyn SharedState, pass: u32) -> Option<String> {
        self.tick_with(state, pass, Launched::Tick, Launch::Starts)
    }

    fn renew(&self, state: &dyn SharedState, session: &str) -> Renewal {
        renew(state, &shared(), self.name, session, Launched::Tick).expect("renewal answered")
    }
}

/// Whether the launch after the claim starts its session.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Launch {
    Starts,
    Fails,
}

fn shared() -> TicketRef {
    TicketRef {
        repo_key: SHARED_KEY.into(),
        slug: SLUG.into(),
        id: ID.into(),
    }
}

fn row_at(state: &dyn SharedState) -> (Option<FleetRow>, i64) {
    match read_row_at(state, &shared()).expect("read") {
        Shared::Shared(read) => read,
        Shared::NodeDecides => panic!("a fake answers"),
    }
}

fn clock(state: &dyn SharedState) -> i64 {
    match state.fleet_nodes().expect("nodes") {
        Shared::Shared(nodes) => nodes.now,
        Shared::NodeDecides => panic!("a fake answers"),
    }
}

fn record(state: &dyn SharedState) -> FleetRecord {
    row_at(state)
        .0
        .and_then(|row| row.written)
        .expect("a written row")
        .record
}

#[test]
fn a_lapsed_tick_lease_is_taken_over_once_and_the_row_names_the_taker() {
    let state = FakeState::new();
    let mac = Node::mac("once");
    let cluster = Node::cluster("once");
    let old = mac.tick(&state, 1).expect("the mac starts it");

    state.advance(LEASE_TTL_SECS - 60);
    assert_eq!(cluster.tick(&state, 1), None, "a live lease is kept");

    state.advance(120);
    let (row, now) = row_at(&state);
    assert!(open_to_takeover(row.as_ref().expect("a row"), now));
    let taker = cluster.tick(&state, 2).expect("the peer takes it over");
    let written = record(&state);
    assert_eq!(written.node, "homelab");
    assert_eq!(written.session.as_deref(), Some(taker.as_str()));
    assert_eq!(written.state, RowState::Running);

    assert_eq!(cluster.tick(&state, 3), None, "taken once");
    assert_eq!(
        mac.tick(&state, 2),
        None,
        "the old node does not start it again"
    );
    assert_ne!(taker, old, "a new session");
}

#[test]
fn the_old_holder_is_lost_and_its_write_under_the_old_epoch_is_refused() {
    let state = FakeState::new();
    let mac = Node::mac("fence");
    let cluster = Node::cluster("fence");
    let old = mac.tick(&state, 1).expect("started");
    let (row, _) = row_at(&state);
    let row = row.expect("a row");
    let old_lease = greenlift::shared_state::LeaseToken {
        resource: row.resource.clone(),
        holder: Principal::operator(old.as_str()),
        epoch: row.epoch,
        expires_at: row.hold.as_ref().map(|hold| hold.expires_at),
    };
    state.advance(LEASE_TTL_SECS + 60);
    let taker = cluster.tick(&state, 1).expect("taken over");

    match mac.renew(&state, &old) {
        Renewal::Lost { holder } => assert_eq!(holder, Principal::operator(taker.as_str())),
        other => panic!("expected lost, got {other:?}"),
    }
    let report = FleetRecord {
        state: RowState::Reported,
        report: Some("DONE https://example/pr/1".into()),
        ..record(&state)
    };
    assert!(matches!(
        state.write_fleet_row(&old_lease, &report),
        Err(SharedStateError::LeaseLost { .. })
    ));
    assert_eq!(record(&state).session.as_deref(), Some(taker.as_str()));
}

#[test]
fn a_hand_lease_is_kept_for_eight_hours_and_a_refused_peer_leaves_its_hold() {
    let state = FakeState::new();
    let mac = Node::mac("hand");
    let cluster = Node::cluster("hand");
    let old = mac
        .tick_with(&state, 1, Launched::Hand, Launch::Starts)
        .expect("started by hand");
    let before = row_at(&state).0.expect("a row");

    state.advance(LEASE_TTL_SECS + 60);
    assert_eq!(cluster.tick(&state, 1), None, "a hand claim is left alone");
    let grant = cluster.claim(&state, "driver-direct");
    assert!(matches!(grant.taken, Taken::Refused { .. }));
    assert_eq!(
        grant.launched_by,
        Some(NodeSession {
            node: "mac".into(),
            session: old.clone()
        })
    );
    let after = row_at(&state).0.expect("a row");
    assert_eq!(after.epoch, before.epoch, "no claim was made");
    assert_eq!(after.hold, before.hold, "the lapsed hold is not given back");
    assert_eq!(
        mac.renew(&state, &old),
        Renewal::Renewed,
        "and still resumes"
    );

    state.advance(HAND_CLAIM_SECS);
    let taker = cluster.tick(&state, 2).expect("taken after 8 h");
    assert_eq!(record(&state).session.as_deref(), Some(taker.as_str()));
}

#[test]
fn with_no_taker_the_old_holder_resumes_and_goes_on() {
    let state = FakeState::new();
    let mac = Node::mac("resume");
    let old = mac.tick(&state, 1).expect("started");
    state.advance(LEASE_TTL_SECS + 60);

    assert_eq!(mac.renew(&state, &old), Renewal::Renewed);
    let (row, now) = row_at(&state);
    let row = row.expect("a row");
    assert!(row.hold.as_ref().expect("held").expires_at > now);
    let lease = greenlift::shared_state::LeaseToken {
        resource: row.resource.clone(),
        holder: Principal::operator(old.as_str()),
        epoch: row.epoch,
        expires_at: row.hold.as_ref().map(|hold| hold.expires_at),
    };
    let report = FleetRecord {
        state: RowState::Reported,
        ..record(&state)
    };
    state
        .write_fleet_row(&lease, &report)
        .expect("its write goes through");
}

#[test]
fn a_takeover_whose_launch_fails_leaves_the_ticket_startable() {
    let state = FakeState::new();
    let mac = Node::mac("abandon");
    let cluster = Node::cluster("abandon");
    let old = mac.tick(&state, 1).expect("started");
    state.advance(LEASE_TTL_SECS + 60);

    assert_eq!(
        cluster.tick_with(&state, 1, Launched::Tick, Launch::Fails),
        None
    );
    let written = record(&state);
    assert_eq!(
        written.session, None,
        "the lapsed session is no longer named"
    );
    assert_eq!(written.node, "mac");
    assert!(row_at(&state).0.expect("a row").hold.is_none());

    assert!(cluster.tick(&state, 2).is_some(), "the next walk starts it");
    assert!(matches!(mac.renew(&state, &old), Renewal::Lost { .. }));
}

#[test]
fn an_ended_session_whose_hold_lapsed_is_released_and_not_taken() {
    let state = FakeState::new();
    let mac = Node::mac("ended");
    let cluster = Node::cluster("ended");
    let old = mac.tick(&state, 1).expect("started");
    state.advance(LEASE_TTL_SECS + 60);

    let released = release(&state, &shared(), "mac", &old, RowChange::Keep).expect("answered");
    assert_eq!(released, Release::Released);
    let (row, now) = row_at(&state);
    assert!(!open_to_takeover(row.as_ref().expect("a row"), now));
    assert_eq!(cluster.tick(&state, 1), None, "its report is on the mac");
}

#[test]
fn a_hold_is_marked_only_on_the_sessions_own_running_row() {
    let state = FakeState::new();
    let mac = Node::mac("mark");
    let session = mac.tick(&state, 1).expect("started");
    let mark =
        |node: &str, session: &str| mark_held(&state, &shared(), node, session).expect("answered");
    assert!(!mark("homelab", &session), "another node's row");
    assert!(!mark("mac", "other"), "another session");

    assert!(mark("mac", &session), "the session's own hold is kept");
    assert_eq!(record(&state).state, RowState::Held);
    assert!(row_at(&state).0.expect("a row").hold.is_none());

    // Running again on the row, then held by another.
    assert_eq!(mac.renew(&state, &session), Renewal::Claimed);
    release(&state, &shared(), "mac", &session, RowChange::Keep).expect("released");
    let other = state
        .claim_ticket(&TicketRequest {
            repo_key: SHARED_KEY.into(),
            slug: SLUG.into(),
            id: ID.into(),
            holder: Principal::operator("other"),
            contest: Contest::Refuse,
        })
        .expect("answered");
    assert!(matches!(other, TicketAnswer::Granted(_)));
    assert!(!mark("mac", &session), "another holder's hold");
    state.advance(LEASE_TTL_SECS + 1);
    assert!(!mark("mac", &session), "another holder's lapsed hold");
    assert_eq!(record(&state).state, RowState::Running);
    assert!(row_at(&state).0.expect("a row").hold.is_some());
}

#[test]
fn a_held_row_renewed_by_its_session_reads_running_again() {
    let state = FakeState::new();
    let mac = Node::mac("again");
    let session = mac
        .tick_with(&state, 1, Launched::Hand, Launch::Starts)
        .expect("started by hand");
    let (row, _) = row_at(&state);
    let row = row.expect("a row");
    let lease = greenlift::shared_state::LeaseToken {
        resource: row.resource.clone(),
        holder: Principal::operator(session.as_str()),
        epoch: row.epoch,
        expires_at: row.hold.as_ref().map(|hold| hold.expires_at),
    };
    let held = FleetRecord {
        state: RowState::Held,
        report: Some("HELD needs sudo".into()),
        ..record(&state)
    };
    state.write_fleet_row(&lease, &held).expect("written");

    assert_eq!(mac.renew(&state, &session), Renewal::Renewed);
    let written = record(&state);
    assert_eq!(written.state, RowState::Running);
    assert_eq!(written.launched, Launched::Hand);
    assert_eq!(written.report.as_deref(), Some("HELD needs sudo"));
}

#[test]
fn a_held_row_that_cannot_be_written_keeps_no_hold_and_is_written_later() {
    let state = FakeState::new();
    let mac = Node::mac("unwritten");
    let session = mac.tick(&state, 1).expect("started");
    release(&state, &shared(), "mac", &session, RowChange::Keep).expect("released");
    state.before_next_fleet_write(|state| state.set_degraded(Some("gone")));
    state.after_next_fleet_write(|state| state.set_degraded(None));

    mark_held(&state, &shared(), "mac", &session).expect_err("not written");
    assert_eq!(record(&state).state, RowState::Running);
    assert!(row_at(&state).0.expect("a row").hold.is_none());

    assert!(mark_held(&state, &shared(), "mac", &session).expect("answered"));
    assert_eq!(record(&state).state, RowState::Held);
}
