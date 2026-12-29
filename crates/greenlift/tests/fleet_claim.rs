//! Two ticks that share a primary start each ready ticket once: two claim
//! stores in two directories, one `FakeState`, a Mac host and a cluster
//! host.

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use greenlift::shared_state::fake::FakeState;
use greenlift::shared_state::node::{claim_ticket, within};
use greenlift::shared_state::tick::{
    hand_over, placement, read_row, release, renew, Abandon, HandOver, Handed, HostKind, PeerSeats,
    Placement, Release, Renewal, RowChange, StartQuestion, TicketRef,
};
use greenlift::shared_state::{
    FleetRow, Launched, LocalState, NodeBeat, Principal, Shared, SharedState, SharedStateError,
    TicketAnswer, TicketClaim, TicketGrant, TicketRequest, UtcDay, WrittenRecord,
};
use greenlift_core::test_support::{temp_dir, TempDir};
use greenlift_programme::programme::claim::{ClaimKey, Contest, Store, Taken};
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::load::shared_repo_key_at;
use greenlift_programme::programme::model::Place;
use greenlift_programme::programme::place::Candidate;

const SHARED_KEY: &str = "owner:homelab";
const REPO: &str = "homelab";
const SLUG: &str = "prog";
const NOW: i64 = 1_800_000_000;
const PAST_THE_HOLD: i64 = 31 * 60;

#[derive(Clone, Copy)]
struct Ticket {
    id: &'static str,
    place: Option<Place>,
    two_repos: bool,
}

const fn ticket(id: &'static str) -> Ticket {
    Ticket {
        id,
        place: None,
        two_repos: false,
    }
}

struct Node {
    name: &'static str,
    host: HostKind,
    seats: u32,
    store: Store,
    dir: TempDir,
}

impl Node {
    fn new(test: &str, name: &'static str, host: HostKind, seats: u32) -> Self {
        let dir = temp_dir(&format!("fleet-claim-{test}-{name}"));
        Self {
            name,
            host,
            seats,
            store: Store::in_state_dir(&dir),
            dir,
        }
    }

    fn mac(test: &str) -> Self {
        Self::new(test, "mac", HostKind::Mac, 0)
    }

    fn cluster(test: &str, seats: u32) -> Self {
        Self::new(test, "homelab", HostKind::Cluster, seats)
    }

    fn key(&self) -> ClaimKey {
        ClaimKey {
            repo_key: format!("path-of-{}", self.name),
            slug: SLUG.into(),
        }
    }

    fn launchers(&self) -> BTreeMap<String, ()> {
        match self.host {
            HostKind::Mac => BTreeMap::new(),
            HostKind::Cluster => BTreeMap::from([(REPO.to_string(), ())]),
        }
    }

    fn beat(&self, state: &dyn SharedState) -> Result<(), SharedStateError> {
        state.beat_node(&NodeBeat {
            node: self.name.into(),
            free_seats: self.seats,
            repos: self.launchers().into_keys().collect(),
        })?;
        Ok(())
    }

    fn claim(&self, state: &dyn SharedState, id: &str, session: &str) -> TicketGrant {
        claim_ticket(
            state,
            &self.store,
            &TicketClaim {
                key: &self.key(),
                shared_key: Some(SHARED_KEY),
                node: self.name,
                closed: &BTreeSet::new(),
                id,
                holder: &Principal::operator(session),
                repo_display: "/r",
                contest: Contest::Refuse,
                now: NOW,
            },
        )
        .expect("answered")
    }

    /// One pass: what this node launched, as `(ticket, session)`.
    fn tick(
        &self,
        state: &dyn SharedState,
        tickets: &[Ticket],
    ) -> Result<Vec<(&'static str, String)>, SharedStateError> {
        self.beat(state)?;
        let mut peers = PeerSeats::fresh(&state.fleet_nodes()?, self.name);
        let launchers = self.launchers();
        let other = [REPO.to_string(), "relais".to_string()];
        let mut seats = self.seats;
        let mut launched = Vec::new();
        for ticket in tickets {
            let (row, now) = rows_of(state, ticket.id)?;
            let question = StartQuestion {
                ticket: Candidate {
                    place: ticket.place,
                    map_repo: REPO,
                    repos: ticket.two_repos.then_some(&other[..]),
                    launchers: &launchers,
                },
                row: row.as_ref(),
                node: self.name,
                now,
                today: day_of(now),
                failed_here: false,
                free_seats: seats,
            };
            if placement(self.host, &question, &mut peers) != Placement::Here {
                continue;
            }
            let driver = format!("driver-{}", self.name);
            if !matches!(
                self.claim(state, ticket.id, &driver).taken,
                Taken::Claimed { .. }
            ) {
                continue;
            }
            let session = format!("{}-{}", self.name, ticket.id);
            let handed = hand_over(
                state,
                &HandOver {
                    ticket: &shared(ticket.id),
                    node: self.name,
                    driver: &driver,
                    session: &session,
                    launched: Launched::Tick,
                    abandon: &Abandon::default(),
                },
            )?;
            if matches!(handed, Handed::Written(_)) {
                seats = seats.saturating_sub(1);
                launched.push((ticket.id, session));
            }
        }
        Ok(launched)
    }
}

fn shared(id: &str) -> TicketRef {
    TicketRef {
        repo_key: SHARED_KEY.into(),
        slug: SLUG.into(),
        id: id.into(),
    }
}

/// The ticket's row and the primary's clock.
fn rows_of(state: &dyn SharedState, id: &str) -> Result<(Option<FleetRow>, i64), SharedStateError> {
    let now = match state.fleet_nodes()? {
        Shared::Shared(nodes) => nodes.now,
        Shared::NodeDecides => NOW,
    };
    Ok(match read_row(state, &shared(id))? {
        Shared::Shared(row) => (row, now),
        Shared::NodeDecides => (None, now),
    })
}

fn day_of(now: i64) -> UtcDay {
    let text = chrono::DateTime::from_timestamp(now, 0)
        .expect("a time")
        .format("%Y-%m-%d")
        .to_string();
    UtcDay::parse(&text).expect("a day")
}

fn row(state: &dyn SharedState, id: &str) -> FleetRow {
    rows_of(state, id).expect("read").0.expect("a row")
}

fn ids(launched: &[(&'static str, String)]) -> Vec<&'static str> {
    launched.iter().map(|(id, _)| *id).collect()
}

#[test]
fn two_ticks_start_each_ready_ticket_once_and_the_mac_leaves_only_what_the_peer_takes() {
    let state = FakeState::new();
    let mac = Node::mac("once");
    let cluster = Node::cluster("once", 1);
    let tickets = [
        ticket("eligible"),
        ticket("past-the-seats"),
        Ticket {
            place: Some(Place::Mac),
            ..ticket("mac-only")
        },
        Ticket {
            two_repos: true,
            ..ticket("two-repos")
        },
    ];
    cluster.beat(&state).expect("beat");

    let on_mac = mac.tick(&state, &tickets).expect("mac");
    let on_cluster = cluster.tick(&state, &tickets).expect("cluster");
    assert_eq!(ids(&on_mac), ["past-the-seats", "mac-only", "two-repos"]);
    assert_eq!(ids(&on_cluster), ["eligible"]);

    assert!(mac.tick(&state, &tickets).expect("mac again").is_empty());
    assert!(cluster.tick(&state, &tickets).expect("again").is_empty());
}

#[test]
fn a_beat_past_180_seconds_leaves_nothing_to_the_peer() {
    for (age, mac_starts) in [(180, 0), (181, 1)] {
        let state = FakeState::new();
        let mac = Node::mac("stale");
        let cluster = Node::cluster("stale", 1);
        cluster.beat(&state).expect("beat");
        state.advance(age);
        let launched = mac.tick(&state, &[ticket("t1")]).expect("mac");
        assert_eq!(launched.len(), mac_starts, "a beat {age} s old");
    }
}

#[test]
fn a_tick_whose_state_is_unreachable_starts_nothing() {
    let state = FakeState::new();
    let mac = Node::mac("down");
    state.set_degraded(Some("network down"));
    let answer = mac.tick(&state, &[ticket("t1")]);
    assert!(
        matches!(answer, Err(SharedStateError::Unreachable { .. })),
        "{answer:?}"
    );
    assert!(mac.store.records(&mac.key()).expect("records").is_empty());
}

fn git(dir: &Path, args: &[&str]) {
    let done = greenlift_core::git::git_command(dir)
        .args(args)
        .output()
        .expect("git runs");
    assert!(done.status.success(), "git {args:?}: {done:?}");
}

/// A new repository under `node`'s directory.
fn checkout_of(node: &Node) -> PathBuf {
    let checkout = node.dir.join("checkout");
    std::fs::create_dir_all(&checkout).expect("checkout");
    git(&checkout, &["init", "--quiet"]);
    checkout
}

#[test]
fn two_checkouts_of_one_repository_claim_one_ticket_under_one_key() {
    let state = FakeState::new();
    let mac = Node::mac("key");
    let cluster = Node::cluster("key", 1);
    let gate = Gate::new(2);
    let key_of = |node: &Node, url: &str| {
        let checkout = checkout_of(node);
        assert_eq!(
            shared_repo_key_at(&gate, &checkout).expect("no origin"),
            None
        );
        git(&checkout, &["remote", "add", "origin", url]);
        shared_repo_key_at(&gate, &checkout)
            .expect("read")
            .expect("a key")
    };
    let ssh = key_of(&mac, "git@forge.example:Owner/HomeLab.git");
    let https = key_of(&cluster, "https://other.example:8443/owner/homelab");
    assert_eq!(ssh, SHARED_KEY);
    assert_eq!(https, SHARED_KEY);
    assert!(shared_repo_key_at(&gate, &mac.dir.join("absent")).is_err());

    assert!(matches!(
        mac.claim(&state, "t1", "one").taken,
        Taken::Claimed { .. }
    ));
    assert!(matches!(
        cluster.claim(&state, "t1", "two").taken,
        Taken::Refused { .. }
    ));
}

#[test]
fn a_shared_state_with_no_shared_key_is_refused_with_the_next_command() {
    let state = FakeState::new();
    let mac = Node::mac("nokey");
    // A space forces the quoting on every platform, as a Windows path's
    // backslashes do.
    let checkout = mac.dir.join("check out");
    std::fs::create_dir_all(&checkout).expect("checkout");
    git(&checkout, &["init", "--quiet"]);
    let display = checkout.display().to_string();
    let refusal = |verb: &str| {
        let answer = claim_ticket(
            &state,
            &mac.store,
            &TicketClaim {
                key: &mac.key(),
                shared_key: None,
                node: mac.name,
                closed: &BTreeSet::new(),
                id: "t1",
                holder: &Principal::operator("s"),
                repo_display: &display,
                contest: Contest::Refuse,
                now: NOW,
            },
        );
        let said = answer.expect_err("refused").to_string();
        assert!(
            said.contains(&format!(
                "next: git -C '{display}' remote {verb} origin <url>"
            )),
            "{said}"
        );
    };
    refusal("add");
    git(&checkout, &["remote", "add", "origin", "/somewhere"]);
    refusal("set-url");
}

#[test]
fn a_claim_on_a_row_another_node_ran_is_given_back_and_names_it() {
    let state = FakeState::new();
    let mac = Node::mac("ran");
    let cluster = Node::cluster("ran", 1);
    // The peer starts and ends between the mac's row read and its claim.
    state.before_next_claim(|state| {
        let cluster = Node::cluster("ran", 1);
        let launched = cluster.tick(state, &[ticket("t1")]).expect("peer");
        assert_eq!(ids(&launched), ["t1"]);
        let done = release(
            state,
            &shared("t1"),
            "homelab",
            "homelab-t1",
            RowChange::Keep,
        );
        assert_eq!(done.expect("peer releases"), Release::Released);
    });

    let grant = mac.claim(&state, "t1", "mine");
    let launch = grant.launched_by.expect("named");
    assert_eq!(
        (launch.node.as_str(), launch.session.as_str()),
        ("homelab", "homelab-t1")
    );
    assert!(grant.lease.is_none());
    assert!(row(&state, "t1").hold.is_none(), "given back");
    // The node that launched it is not refused.
    assert!(cluster.claim(&state, "t1", "again").launched_by.is_none());
}

#[test]
fn a_peer_that_runs_inside_the_hand_over_leaves_nothing_spawned() {
    let state = FakeState::new();
    let mac = Node::mac("race");
    mac.claim(&state, "t1", "driver-mac");
    state.after_next_release(|state| {
        let cluster = Node::cluster("race", 1);
        let launched = cluster.tick(state, &[ticket("t1")]).expect("peer");
        assert_eq!(ids(&launched), ["t1"]);
        let done = release(
            state,
            &shared("t1"),
            "homelab",
            "homelab-t1",
            RowChange::Keep,
        );
        assert_eq!(done.expect("peer releases"), Release::Released);
    });

    let handed = hand_over(
        &state,
        &HandOver {
            ticket: &shared("t1"),
            node: "mac",
            driver: "driver-mac",
            session: "mac-t1",
            launched: Launched::Hand,
            abandon: &Abandon::default(),
        },
    )
    .expect("answered");
    assert!(matches!(handed, Handed::RanElsewhere(_)), "{handed:?}");
    let row = row(&state, "t1");
    assert!(row.hold.is_none());
    let record = row.written.expect("the peer's row stands").record;
    assert_eq!(record.node, "homelab");
    assert_eq!(record.session.as_deref(), Some("homelab-t1"));
}

#[test]
fn a_session_that_ended_unfolded_is_not_started_by_the_peer() {
    let state = FakeState::new();
    let mac = Node::mac("unfolded");
    let cluster = Node::cluster("unfolded", 1);
    let on_cluster = cluster.tick(&state, &[ticket("t1")]).expect("cluster");
    assert_eq!(ids(&on_cluster), ["t1"]);
    let t1 = shared("t1");
    let done = release(&state, &t1, "homelab", "homelab-t1", RowChange::Keep);
    assert_eq!(done.expect("released"), Release::Released);
    state.advance(PAST_THE_HOLD);
    assert!(mac.tick(&state, &[ticket("t1")]).expect("mac").is_empty());
}

#[test]
fn a_failed_cluster_start_goes_to_the_mac_and_not_the_cluster_that_day() {
    let state = FakeState::new();
    let mac = Node::mac("failed");
    let cluster = Node::cluster("failed", 2);
    cluster.tick(&state, &[ticket("t1")]).expect("cluster");
    let today = day_of(NOW);
    let done = release(
        &state,
        &shared("t1"),
        "homelab",
        "homelab-t1",
        RowChange::ClusterFailed(today),
    );
    assert_eq!(done.expect("released"), Release::Released);
    let record = row(&state, "t1").written.expect("written").record;
    assert_eq!(record.session, None);
    assert_eq!(record.cluster_failed_on, Some(today));

    assert!(cluster
        .tick(&state, &[ticket("t1")])
        .expect("cluster")
        .is_empty());
    assert_eq!(
        ids(&mac.tick(&state, &[ticket("t1")]).expect("mac")),
        ["t1"]
    );
    let record = row(&state, "t1").written.expect("written").record;
    assert_eq!(record.cluster_failed_on, Some(today), "the day is kept");
}

#[test]
fn a_renewal_claims_an_unheld_row_and_says_a_lost_one() {
    let state = FakeState::new();
    let t1 = shared("t1");
    let renewal =
        |session: &str| renew(&state, &t1, "mac", session, Launched::Tick).expect("answered");
    assert_eq!(renewal("old"), Renewal::Claimed);
    let record = row(&state, "t1").written.expect("written").record;
    assert_eq!(record.session.as_deref(), Some("old"));
    state.advance(PAST_THE_HOLD);
    assert_eq!(renewal("old"), Renewal::Renewed);
    assert_eq!(
        renewal("other"),
        Renewal::Lost {
            holder: Principal::operator("old")
        }
    );
    // Another session's release changes nothing.
    let not_mine = release(&state, &t1, "mac", "other", RowChange::ClearSession);
    assert_eq!(not_mine.expect("answered"), Release::NotHeld);
    assert!(row(&state, "t1").hold.is_some());
}

#[test]
fn a_renewal_takes_a_row_whose_other_holder_lapsed() {
    let state = FakeState::new();
    let t1 = shared("t1");
    let renewal =
        |session: &str| renew(&state, &t1, "mac", session, Launched::Tick).expect("answered");
    assert_eq!(renewal("old"), Renewal::Claimed);
    state.advance(PAST_THE_HOLD);
    assert_eq!(renewal("new"), Renewal::Claimed);
    let taken = row(&state, "t1");
    assert_eq!(taken.hold.expect("held").holder, Principal::operator("new"));
    let record = taken.written.expect("written").record;
    assert_eq!(record.session.as_deref(), Some("new"));
}

/// `t1`, launched by `homelab` and given back, then held by `mac-t1`. The
/// claim is the raw one: `node::claim_ticket` gives it back on such a row.
fn held_on_the_peers_row(test: &str) -> (FakeState, WrittenRecord) {
    let state = FakeState::new();
    let cluster = Node::cluster(test, 1);
    let on_cluster = cluster.tick(&state, &[ticket("t1")]).expect("cluster");
    assert_eq!(ids(&on_cluster), ["t1"]);
    let t1 = shared("t1");
    let done = release(&state, &t1, "homelab", "homelab-t1", RowChange::Keep);
    assert_eq!(done.expect("released"), Release::Released);
    let claimed = state.claim_ticket(&TicketRequest {
        repo_key: t1.repo_key,
        slug: t1.slug,
        id: t1.id,
        holder: Principal::operator("mac-t1"),
        contest: Contest::Refuse,
    });
    let claimed = claimed.expect("answered");
    assert!(matches!(claimed, TicketAnswer::Granted(_)), "{claimed:?}");
    let before = row(&state, "t1");
    assert_eq!(
        before.hold.expect("held").holder,
        Principal::operator("mac-t1")
    );
    (state, before.written.expect("written"))
}

fn renew_on_mac(state: &FakeState) -> Renewal {
    renew(state, &shared("t1"), "mac", "mac-t1", Launched::Tick).expect("answered")
}

fn lost_to_the_peer() -> Renewal {
    Renewal::Lost {
        holder: Principal::operator("homelab-t1"),
    }
}

#[test]
fn a_renewal_lost_to_the_peers_row_gives_back_the_lease_it_resumed() {
    for (test, waited) in [("resumed-live", 0), ("resumed-lapsed", PAST_THE_HOLD)] {
        let (state, record) = held_on_the_peers_row(test);
        state.advance(waited);
        assert_eq!(renew_on_mac(&state), lost_to_the_peer(), "{test}");
        let after = row(&state, "t1");
        assert!(after.hold.is_none(), "{test}: {:?}", after.hold);
        assert_eq!(after.written, Some(record), "{test}");
        let peer = renew(
            &state,
            &shared("t1"),
            "homelab",
            "homelab-t1",
            Launched::Tick,
        );
        assert_eq!(peer.expect("answered"), Renewal::Claimed, "{test}");
    }
}

#[test]
fn a_lost_renewal_whose_give_back_fails_still_says_lost() {
    let (state, record) = held_on_the_peers_row("give-back-fails");
    state.set_releases_fail(Some("no release"));
    // The second renewal resumes the kept hold and tries again.
    for _ in 0..2 {
        assert_eq!(renew_on_mac(&state), lost_to_the_peer());
        let after = row(&state, "t1");
        assert_eq!(
            after.hold.expect("kept").holder,
            Principal::operator("mac-t1")
        );
        assert_eq!(after.written, Some(record.clone()));
    }
    state.set_releases_fail(None);
    assert_eq!(renew_on_mac(&state), lost_to_the_peer());
    assert!(row(&state, "t1").hold.is_none());
}

#[test]
fn a_renewal_on_the_peers_lapsed_row_is_lost_and_leaves_the_row_alone() {
    let state = FakeState::new();
    let cluster = Node::cluster("peer-lapsed", 1);
    let on_cluster = cluster.tick(&state, &[ticket("t1")]).expect("cluster");
    assert_eq!(ids(&on_cluster), ["t1"]);
    state.advance(PAST_THE_HOLD);
    let before = row(&state, "t1");
    assert_eq!(renew_on_mac(&state), lost_to_the_peer());
    assert_eq!(row(&state, "t1"), before);
}

fn renew_on_homelab(state: &FakeState) -> Renewal {
    renew(
        state,
        &shared("t1"),
        "homelab",
        "homelab-t1",
        Launched::Tick,
    )
    .expect("answered")
}

#[test]
fn the_owner_renewing_while_a_losing_pass_runs_is_not_lost() {
    let state = FakeState::new();
    let cluster = Node::cluster("owner-renews", 1);
    let on_cluster = cluster.tick(&state, &[ticket("t1")]).expect("cluster");
    assert_eq!(ids(&on_cluster), ["t1"]);
    state.advance(PAST_THE_HOLD);
    let before = row(&state, "t1");
    let seen: Arc<Mutex<Option<Renewal>>> = Arc::default();
    let in_release = Arc::clone(&seen);
    state.before_next_release(move |state| {
        *in_release.lock().unwrap() = Some(renew_on_homelab(state));
    });
    let claimed = Arc::new(AtomicBool::new(false));
    let in_claim = Arc::clone(&claimed);
    state.before_next_claim(move |_| in_claim.store(true, Ordering::SeqCst));

    assert_eq!(renew_on_mac(&state), lost_to_the_peer());
    // The losing pass neither claims nor gives back, so the owner's renewal
    // never meets its claim.
    assert_eq!(
        *seen.lock().unwrap(),
        None,
        "the owner renewed in that moment"
    );
    assert!(!claimed.load(Ordering::SeqCst), "the losing pass claimed");
    assert_eq!(row(&state, "t1"), before);
    assert_eq!(renew_on_homelab(&state), Renewal::Renewed);
}

#[test]
fn a_renewal_on_a_row_another_session_holds_names_the_rows_session() {
    // `mac-t1` holds a row that names `homelab-t1`, as a hand-over between its
    // claim and its check does: a third session is lost to the row's session.
    let (state, _) = held_on_the_peers_row("third-session");
    let before = row(&state, "t1");
    let third = renew(&state, &shared("t1"), "mac", "mac-t2", Launched::Tick);
    assert_eq!(third.expect("answered"), lost_to_the_peer());
    assert_eq!(row(&state, "t1"), before);
}

#[test]
fn a_renewal_on_the_peers_released_row_is_lost_and_the_owner_claims_it() {
    let state = FakeState::new();
    let cluster = Node::cluster("peer-released", 1);
    let on_cluster = cluster.tick(&state, &[ticket("t1")]).expect("cluster");
    assert_eq!(ids(&on_cluster), ["t1"]);
    let done = release(
        &state,
        &shared("t1"),
        "homelab",
        "homelab-t1",
        RowChange::Keep,
    );
    assert_eq!(done.expect("released"), Release::Released);
    let before = row(&state, "t1");
    assert!(before.hold.is_none(), "{:?}", before.hold);
    assert_eq!(renew_on_mac(&state), lost_to_the_peer());
    assert_eq!(row(&state, "t1"), before);
    assert_eq!(renew_on_homelab(&state), Renewal::Claimed);
}

#[test]
fn a_row_the_peer_takes_between_the_read_and_the_claim_is_given_back() {
    let state = FakeState::new();
    state.before_next_claim(|state| {
        let cluster = Node::cluster("taken-between", 1);
        let launched = cluster.tick(state, &[ticket("t1")]).expect("peer");
        assert_eq!(ids(&launched), ["t1"]);
        let done = release(
            state,
            &shared("t1"),
            "homelab",
            "homelab-t1",
            RowChange::Keep,
        );
        assert_eq!(done.expect("peer releases"), Release::Released);
    });
    assert_eq!(renew_on_mac(&state), lost_to_the_peer());
    let after = row(&state, "t1");
    assert!(after.hold.is_none(), "{:?}", after.hold);
    let record = after.written.expect("the peer's row stands").record;
    assert_eq!(record.node, "homelab");
    assert_eq!(record.session.as_deref(), Some("homelab-t1"));
}

#[test]
fn a_row_naming_this_session_under_another_node_is_claimed_and_rewritten() {
    let state = FakeState::new();
    let t1 = shared("t1");
    let elsewhere = renew(&state, &t1, "homelab", "mac-t1", Launched::Tick);
    assert_eq!(elsewhere.expect("answered"), Renewal::Claimed);
    let done = release(&state, &t1, "homelab", "mac-t1", RowChange::Keep);
    assert_eq!(done.expect("released"), Release::Released);
    assert!(row(&state, "t1").hold.is_none());
    assert_eq!(renew_on_mac(&state), Renewal::Claimed);
    let record = row(&state, "t1").written.expect("written").record;
    assert_eq!(record.node, "mac");
    assert_eq!(record.session.as_deref(), Some("mac-t1"));
}

#[test]
fn a_release_is_bounded_and_clears_a_session_that_never_ran() {
    let fake = FakeState::new();
    let mac = Node::mac("bounded");
    mac.tick(&fake, &[ticket("t1")]).expect("mac");
    let state: Arc<dyn SharedState> = Arc::new(fake.clone());
    let done = within(&state, Duration::from_secs(5), |state| {
        release(
            state,
            &shared("t1"),
            "mac",
            "mac-t1",
            RowChange::ClearSession,
        )
    });
    assert_eq!(done.expect("in time").expect("released"), Release::Released);
    let row = row(&fake, "t1");
    assert!(row.hold.is_none());
    assert_eq!(row.written.expect("written").record.session, None);
}

#[test]
fn under_a_local_state_every_rule_changes_nothing() {
    let state = LocalState::new();
    let t1 = shared("t1");
    assert_eq!(
        renew(&state, &t1, "mac", "s", Launched::Tick).expect("renew"),
        Renewal::NodeDecides
    );
    assert_eq!(
        release(&state, &t1, "mac", "s", RowChange::ClearSession).expect("release"),
        Release::NodeDecides
    );
    let over = HandOver {
        ticket: &t1,
        node: "mac",
        driver: "d",
        session: "s",
        launched: Launched::Tick,
        abandon: &Abandon::default(),
    };
    assert_eq!(
        hand_over(&state, &over).expect("hand-over"),
        Handed::NodeDecides
    );
    let mut peers = PeerSeats::fresh(&state.fleet_nodes().expect("nodes"), "mac");
    let launchers: BTreeMap<String, ()> = BTreeMap::new();
    let question = StartQuestion {
        ticket: Candidate {
            place: None,
            map_repo: REPO,
            repos: None,
            launchers: &launchers,
        },
        row: None,
        node: "mac",
        now: NOW,
        today: day_of(NOW),
        failed_here: false,
        free_seats: 0,
    };
    for host in [HostKind::Mac, HostKind::Cluster] {
        assert_eq!(placement(host, &question, &mut peers), Placement::Here);
    }
}

/// `mac-t1` holds `t1`, and the clock has moved a little since.
fn held_by_the_mac(test: &str) -> FakeState {
    let state = FakeState::new();
    let mac = Node::mac(test);
    mac.tick(&state, &[ticket("t1")]).expect("mac");
    state.advance(60);
    state
}

fn give_back_of_the_mac(state: &dyn SharedState) -> Result<Release, SharedStateError> {
    release(state, &shared("t1"), "mac", "mac-t1", RowChange::Keep)
}

#[test]
fn a_refused_give_back_leaves_the_expiry_as_it_was() {
    let state = held_by_the_mac("refused-keep");
    let before = row(&state, "t1");
    state.set_releases_fail(Some("no release today"));
    let answer = give_back_of_the_mac(&state);
    assert!(
        matches!(answer, Err(SharedStateError::Refused { .. })),
        "{answer:?}"
    );
    assert_eq!(row(&state, "t1"), before);
}

#[test]
fn a_give_back_of_a_lapsed_hold_releases_it_and_keeps_the_record() {
    let state = held_by_the_mac("lapsed-keep");
    state.advance(PAST_THE_HOLD);
    let before = row(&state, "t1");
    let answer = give_back_of_the_mac(&state).expect("answered");
    assert_eq!(answer, Release::Released);
    let after = row(&state, "t1");
    assert!(after.hold.is_none(), "{:?}", after.hold);
    assert_eq!(after.written, before.written);
}

#[test]
fn a_hold_taken_under_the_give_back_is_not_held() {
    let state = held_by_the_mac("taken-keep");
    state.before_next_release(|state| {
        state.advance(PAST_THE_HOLD);
        let request = TicketRequest {
            repo_key: SHARED_KEY.into(),
            slug: SLUG.into(),
            id: "t1".into(),
            holder: Principal::operator("peer"),
            contest: Contest::Refuse,
        };
        state.claim_ticket(&request).expect("peer");
    });
    let answer = give_back_of_the_mac(&state).expect("answered");
    assert_eq!(answer, Release::NotHeld);
    let hold = row(&state, "t1").hold.expect("held");
    assert_eq!(hold.holder, Principal::operator("peer"));
}

#[test]
fn a_hold_claimed_again_under_the_give_back_is_an_error() {
    let state = held_by_the_mac("renewed-keep");
    let claimed: Arc<Mutex<Option<FleetRow>>> = Arc::default();
    let in_release = Arc::clone(&claimed);
    state.before_next_release(move |state| {
        claim_again_as_the_mac(state);
        *in_release.lock().unwrap() = Some(row(state, "t1"));
        // So that a resume would set a later expiry than the claim did.
        state.advance(60);
    });
    let answer = give_back_of_the_mac(&state);
    assert!(
        matches!(answer, Err(SharedStateError::LeaseLost { .. })),
        "{answer:?}"
    );
    let claimed = claimed.lock().unwrap().clone().expect("claimed again");
    assert_eq!(row(&state, "t1").hold, claimed.hold);
}

#[test]
fn a_hold_claimed_again_before_the_resume_is_an_error() {
    let state = held_by_the_mac("renewed-before-resume");
    state.advance(PAST_THE_HOLD);
    state.before_next_resume(claim_again_as_the_mac);
    let answer = give_back_of_the_mac(&state);
    assert!(
        matches!(answer, Err(SharedStateError::LeaseLost { .. })),
        "{answer:?}"
    );
    let hold = row(&state, "t1").hold.expect("kept");
    assert_eq!(hold.holder, Principal::operator("mac-t1"));
}

#[test]
fn a_give_back_whose_resume_fails_is_that_error() {
    let state = held_by_the_mac("resume-fails");
    state.advance(PAST_THE_HOLD);
    let before = row(&state, "t1");
    state.set_resumes_fail(Some("no resume today"));
    let answer = give_back_of_the_mac(&state);
    assert!(
        matches!(answer, Err(SharedStateError::Refused { .. })),
        "{answer:?}"
    );
    assert_eq!(row(&state, "t1"), before);
}

/// The holder's own claim raises the epoch without losing the hold.
fn claim_again_as_the_mac(state: &FakeState) {
    let request = TicketRequest {
        repo_key: SHARED_KEY.into(),
        slug: SLUG.into(),
        id: "t1".into(),
        holder: Principal::operator("mac-t1"),
        contest: Contest::Refuse,
    };
    let claimed = state.claim_ticket(&request).expect("claimed again");
    assert!(matches!(claimed, TicketAnswer::Granted(_)), "{claimed:?}");
}

#[test]
fn a_give_back_under_a_task_scope_leaves_the_hold_to_the_task() {
    let state = FakeState::new();
    state.set_task_scope(Some("scope-1"));
    let renewed = renew(&state, &shared("t1"), "mac", "mac-t1", Launched::Tick);
    assert_eq!(renewed.expect("claimed"), Renewal::Claimed);
    state.advance(60);
    let before = row(&state, "t1");
    let answer = give_back_of_the_mac(&state).expect("answered");
    assert_eq!(answer, Release::Released);
    assert_eq!(row(&state, "t1"), before);
}
