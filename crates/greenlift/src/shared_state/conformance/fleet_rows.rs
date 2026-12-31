//! The fleet rows' checks (ADR-0122), run by
//! [`super::run_all_with_clock`] and not by [`super::run_all`]: a single
//! node answers `NodeDecides` to every one of these methods, so only a
//! primary holds to them. Each check is public, so a failing one can be run
//! alone, on a fresh primary. Where one needs time to pass, `advance` moves
//! the implementation's clock forward by that many seconds.

use super::super::types::{LeaseToken, Principal, ResourceId, TicketAnswer, TicketRequest};
use super::super::{
    ControlSettings, EventRequest, FleetControl, FleetLift, FleetRecord, FleetRow, FleetRows,
    FleetStop, Launched, NodeBeat, RowState, Shared, SharedState, SharedStateError, StopSource,
    UtcDay, EVENT_TTL_SECS,
};
use super::{Check, Fixture};
use greenlift_core::money::MicroUsd;
use greenlift_programme::programme::claim::Contest;

/// A check that moves the primary's clock.
pub type ClockCheck = fn(&dyn SharedState, &Fixture, &dyn Fn(i64));

/// Past the life of a ticket or an event hold, which are the same.
const LAPSE: i64 = EVENT_TTL_SECS + 1;

const SLUG: &str = "programme";

/// Every check here, each on a fresh implementation and fixture.
pub(super) fn run<S: SharedState>(make: &impl Fn() -> S, advance: &impl Fn(&S, i64)) {
    let checks: [(&str, Check); 9] = [
        (
            "a_record_reads_back_whole",
            a_record_reads_back_whole_on_a_ticket_and_an_event,
        ),
        (
            "a_fleet_write_is_fenced",
            a_fleet_write_is_fenced_and_a_refused_one_changes_nothing,
        ),
        (
            "a_released_row_keeps_its_record",
            a_released_row_keeps_its_record,
        ),
        (
            "resume_after_a_release",
            resume_after_a_release_is_lease_lost,
        ),
        (
            "a_programmes_list_is_its_own",
            a_programmes_list_leaves_out_a_slug_that_starts_the_same,
        ),
        ("fleet_rows_are_in_byte_order", fleet_rows_are_in_byte_order),
        ("a_slash_is_refused", a_slash_in_a_name_is_refused),
        (
            "a_days_spend_never_falls",
            a_days_spend_never_falls_and_days_are_apart,
        ),
        (
            "a_stale_control_revision",
            a_stale_control_revision_conflicts,
        ),
    ];
    for (name, check) in checks {
        let state = make();
        check(&state, &Fixture::new(name));
    }
    let clock_checks: [(&str, ClockCheck); 10] = [
        (
            "a_lapsed_lease_writes_nothing",
            a_lapsed_lease_writes_nothing_until_resumed,
        ),
        (
            "an_event_is_resumed_like_a_ticket",
            an_event_is_resumed_like_a_ticket,
        ),
        ("resume_after_a_lapse", resume_after_a_lapse_with_no_taker),
        (
            "resume_after_a_re_claim",
            resume_after_the_holders_own_re_claim,
        ),
        ("resume_after_a_taker", resume_after_a_taker_is_lease_lost),
        (
            "resume_after_a_released_taker",
            resume_after_a_taker_who_released_is_lease_lost,
        ),
        ("an_event_is_held_once", an_event_is_held_once_and_lapses),
        (
            "tickets_leave_events_alone",
            renewing_and_releasing_tickets_leaves_an_event_alone,
        ),
        (
            "state_since_follows_state",
            state_since_moves_only_with_the_state,
        ),
        ("a_beat_is_stamped", a_beat_is_stamped_by_the_primary),
    ];
    for (name, check) in clock_checks {
        let state = make();
        check(&state, &Fixture::new(name), &|secs| advance(&state, secs));
    }
}

fn who(fixture: &Fixture, name: &str) -> Principal {
    Principal::task(format!("{name}-{}", fixture.name))
}

fn shared<T>(answer: Result<Shared<T>, SharedStateError>) -> T {
    match answer.expect("answered") {
        Shared::Shared(kept) => kept,
        Shared::NodeDecides => panic!("a primary answers a fleet call itself"),
    }
}

fn granted(answer: Result<TicketAnswer, SharedStateError>) -> LeaseToken {
    match answer.expect("answered") {
        TicketAnswer::Granted(lease) => lease,
        other => panic!("expected a grant, got {other:?}"),
    }
}

fn ticket_request(fixture: &Fixture, slug: &str, id: &str, holder: &Principal) -> TicketRequest {
    TicketRequest {
        repo_key: fixture.name.clone(),
        slug: slug.into(),
        id: id.into(),
        holder: holder.clone(),
        contest: Contest::Refuse,
    }
}

fn claim(state: &dyn SharedState, fixture: &Fixture, id: &str, holder: &Principal) -> LeaseToken {
    granted(state.claim_ticket(&ticket_request(fixture, SLUG, id, holder)))
}

fn event_request(fixture: &Fixture, key: &str, holder: &Principal) -> EventRequest {
    EventRequest {
        repo_key: fixture.name.clone(),
        slug: SLUG.into(),
        key: key.into(),
        holder: holder.clone(),
    }
}

fn record(fixture: &Fixture, state: RowState) -> FleetRecord {
    FleetRecord {
        node: fixture.name.clone(),
        session: Some("session".into()),
        launched: Launched::Tick,
        state,
        report: None,
        attempts: 1,
        cluster_failed_on: None,
    }
}

fn rows(state: &dyn SharedState, fixture: &Fixture) -> FleetRows {
    shared(state.fleet_rows(&fixture.name, SLUG))
}

fn row_of(state: &dyn SharedState, fixture: &Fixture, resource: &ResourceId) -> FleetRow {
    rows(state, fixture)
        .rows
        .into_iter()
        .find(|row| &row.resource == resource)
        .unwrap_or_else(|| panic!("{resource} is listed"))
}

fn holder_of(row: &FleetRow) -> Option<&Principal> {
    row.hold.as_ref().map(|hold| &hold.holder)
}

fn record_on(row: &FleetRow) -> Option<&FleetRecord> {
    row.written.as_ref().map(|written| &written.record)
}

fn assert_lease_lost<T: std::fmt::Debug>(answer: Result<T, SharedStateError>, after: &str) {
    assert!(
        matches!(answer, Err(SharedStateError::LeaseLost { .. })),
        "{after} must be lease_lost, got {answer:?}"
    );
}

fn assert_refused<T: std::fmt::Debug>(answer: Result<T, SharedStateError>, what: &str) {
    assert!(
        matches!(answer, Err(SharedStateError::Refused { .. })),
        "{what} must be refused, got {answer:?}"
    );
}

/// A record is written under the current lease only: an older epoch or a
/// released lease is `LeaseLost` and changes nothing, and a seat or intent
/// lease is `Refused`.
pub fn a_fleet_write_is_fenced_and_a_refused_one_changes_nothing(
    state: &dyn SharedState,
    fixture: &Fixture,
) {
    let me = who(fixture, "me");
    let old = claim(state, fixture, "t1", &me);
    let current = claim(state, fixture, "t1", &me);
    assert_eq!(row_of(state, fixture, &current.resource).written, None);
    let written = record(fixture, RowState::Running);
    shared(state.write_fleet_row(&current, &written));
    let before = row_of(state, fixture, &current.resource);
    assert_eq!(record_on(&before), Some(&written));
    assert_eq!(holder_of(&before), Some(&me));
    assert_eq!(before.epoch, current.epoch);

    let other = record(fixture, RowState::Held);
    assert_lease_lost(state.write_fleet_row(&old, &other), "an older epoch");
    assert_eq!(row_of(state, fixture, &current.resource), before);
    let stranger = LeaseToken {
        holder: who(fixture, "other"),
        ..current.clone()
    };
    assert_lease_lost(state.write_fleet_row(&stranger, &other), "another holder");
    state.release_ticket(&current).expect("release");
    assert_lease_lost(state.write_fleet_row(&current, &other), "a released lease");
    let after = row_of(state, fixture, &current.resource);
    assert_eq!(record_on(&after), Some(&written));

    let seat = state
        .acquire_seat(&me, &format!("{}-d", fixture.name))
        .expect("seat");
    assert_refused(state.write_fleet_row(&seat, &other), "a seat lease");
    let intent = LeaseToken {
        resource: ResourceId::Intent(format!("{}-intent", fixture.name)),
        ..seat
    };
    assert_refused(state.write_fleet_row(&intent, &other), "an intent lease");
}

/// A released row has no holder and no expiry, and its record stays
/// readable.
pub fn a_released_row_keeps_its_record(state: &dyn SharedState, fixture: &Fixture) {
    let me = who(fixture, "me");
    let lease = claim(state, fixture, "t1", &me);
    let written = record(fixture, RowState::Reported);
    shared(state.write_fleet_row(&lease, &written));
    state.release_ticket(&lease).expect("release");
    let row = row_of(state, fixture, &lease.resource);
    assert_eq!(row.hold, None);
    assert_eq!(record_on(&row), Some(&written));
}

/// Every field of a record reads back as written, on a ticket's row and on an
/// event's, and the next write replaces all of them.
pub fn a_record_reads_back_whole_on_a_ticket_and_an_event(
    state: &dyn SharedState,
    fixture: &Fixture,
) {
    let me = who(fixture, "me");
    let ticket = claim(state, fixture, "t1", &me);
    let event = granted(state.claim_event(&event_request(fixture, "e1", &me)));
    let full = FleetRecord {
        node: format!("{}-node", fixture.name),
        session: Some("session".into()),
        launched: Launched::Hand,
        state: RowState::Folding,
        report: Some("DONE #1".into()),
        attempts: 3,
        cluster_failed_on: Some(UtcDay::parse("2027-01-15").expect("a day")),
    };
    let bare = FleetRecord {
        session: None,
        ..record(fixture, RowState::Folded)
    };
    for lease in [&ticket, &event] {
        for written in [&full, &bare] {
            shared(state.write_fleet_row(lease, written));
            let row = row_of(state, fixture, &lease.resource);
            assert_eq!(record_on(&row), Some(written), "{}", lease.resource);
        }
    }
}

/// A lease past its life writes nothing, though its holder is still named; once
/// resumed it writes again.
pub fn a_lapsed_lease_writes_nothing_until_resumed(
    state: &dyn SharedState,
    fixture: &Fixture,
    advance: &dyn Fn(i64),
) {
    let me = who(fixture, "me");
    let lease = claim(state, fixture, "t1", &me);
    advance(LAPSE);
    let written = record(fixture, RowState::Running);
    assert_lease_lost(state.write_fleet_row(&lease, &written), "a lapsed lease");
    assert_eq!(row_of(state, fixture, &lease.resource).written, None);
    let resumed = shared(state.resume(&lease));
    shared(state.write_fleet_row(&resumed, &written));
    let row = row_of(state, fixture, &lease.resource);
    assert_eq!(record_on(&row), Some(&written));
}

/// An event's hold is resumed after a lapse with no taker, and lost once
/// another holder has taken it.
pub fn an_event_is_resumed_like_a_ticket(
    state: &dyn SharedState,
    fixture: &Fixture,
    advance: &dyn Fn(i64),
) {
    let me = who(fixture, "me");
    let other = who(fixture, "other");
    let lease = granted(state.claim_event(&event_request(fixture, "e1", &me)));
    advance(LAPSE);
    let resumed = shared(state.resume(&lease));
    assert_eq!(resumed.resource, lease.resource);
    assert_eq!(resumed.epoch, lease.epoch);
    assert!(resumed.expires_at > lease.expires_at);
    advance(LAPSE);
    granted(state.claim_event(&event_request(fixture, "e1", &other)));
    assert_lease_lost(state.resume(&resumed), "a taker of the event");
}

/// A release ends `resume`, and a seat or an intent is never resumed. The
/// same holder claiming again after its release has its earlier lease back:
/// no other holder had the row in between.
pub fn resume_after_a_release_is_lease_lost(state: &dyn SharedState, fixture: &Fixture) {
    let me = who(fixture, "me");
    let lease = claim(state, fixture, "t1", &me);
    state.release_ticket(&lease).expect("release");
    assert_lease_lost(state.resume(&lease), "a release by the holder");
    let again = claim(state, fixture, "t1", &me);
    assert_eq!(shared(state.resume(&lease)).epoch, again.epoch);

    let seat = state
        .acquire_seat(&me, &format!("{}-d", fixture.name))
        .expect("seat");
    assert_refused(state.resume(&seat), "resuming a seat");
    let intent = LeaseToken {
        resource: ResourceId::Intent(format!("{}-intent", fixture.name)),
        ..seat
    };
    assert_refused(state.resume(&intent), "resuming an intent");
}

/// A hold that lapsed with no taker stays named, and `resume` extends it by
/// its full life; a live hold is extended too.
pub fn resume_after_a_lapse_with_no_taker(
    state: &dyn SharedState,
    fixture: &Fixture,
    advance: &dyn Fn(i64),
) {
    let me = who(fixture, "me");
    let lease = claim(state, fixture, "t1", &me);
    advance(LAPSE);
    let now = rows(state, fixture).now;
    let row = row_of(state, fixture, &lease.resource);
    assert_eq!(holder_of(&row), Some(&me), "a lapse keeps the name");
    assert!(row.hold.is_some_and(|hold| hold.expires_at <= now));
    let resumed = shared(state.resume(&lease));
    assert_eq!(resumed.epoch, lease.epoch);
    assert!(resumed.expires_at > lease.expires_at);
    shared(state.write_fleet_row(&resumed, &record(fixture, RowState::Running)));
    advance(100);
    let extended = shared(state.resume(&resumed));
    assert!(
        extended.expires_at >= resumed.expires_at.map(|at| at + 100),
        "a live hold is extended: {extended:?} after {resumed:?}"
    );
}

/// The holder's own re-claims bump the epoch without losing the hold:
/// `resume` accepts every epoch from the one at which its holder last changed
/// to the current one, and answers the current one.
pub fn resume_after_the_holders_own_re_claim(
    state: &dyn SharedState,
    fixture: &Fixture,
    advance: &dyn Fn(i64),
) {
    let other = who(fixture, "other");
    let me = who(fixture, "me");
    let theirs = claim(state, fixture, "t1", &other);
    advance(LAPSE);
    let first = claim(state, fixture, "t1", &me);
    let second = claim(state, fixture, "t1", &me);
    let third = claim(state, fixture, "t1", &me);
    // A grant is exactly one epoch above the row's last, so a reader one
    // above what it saw knows of one grant since.
    assert_eq!(first.epoch, theirs.epoch + 1, "a taker's grant");
    assert_eq!(second.epoch, first.epoch + 1, "a re-claim");
    assert_eq!(third.epoch, second.epoch + 1, "a re-claim");
    assert_eq!(row_of(state, fixture, &third.resource).epoch, third.epoch);
    for lease in [&first, &second, &third] {
        assert_eq!(shared(state.resume(lease)).epoch, third.epoch);
    }
    let ahead = LeaseToken {
        epoch: third.epoch + 1,
        ..third.clone()
    };
    assert_lease_lost(state.resume(&ahead), "an epoch never granted");
    let before_tenure = LeaseToken {
        epoch: theirs.epoch,
        ..first
    };
    assert_lease_lost(
        state.resume(&before_tenure),
        "an epoch from before the holder's tenure",
    );
    state.release_ticket(&third).expect("release");
    assert_eq!(row_of(state, fixture, &third.resource).epoch, third.epoch);
    let after_release = claim(state, fixture, "t1", &me);
    assert_eq!(after_release.epoch, third.epoch + 1, "after a release");
}

/// A taker ends `resume` for the previous holder, while it holds the row and
/// after the previous holder has taken the row back.
pub fn resume_after_a_taker_is_lease_lost(
    state: &dyn SharedState,
    fixture: &Fixture,
    advance: &dyn Fn(i64),
) {
    let me = who(fixture, "me");
    let other = who(fixture, "other");
    let mine = claim(state, fixture, "t1", &me);
    advance(LAPSE);
    claim(state, fixture, "t1", &other);
    assert_lease_lost(state.resume(&mine), "a taker");
    advance(LAPSE);
    let back = claim(state, fixture, "t1", &me);
    assert_lease_lost(state.resume(&mine), "a lease from before a taker");
    assert_eq!(shared(state.resume(&back)).epoch, back.epoch);
}

/// A taker who has since released the row still ended the previous holder's
/// hold.
pub fn resume_after_a_taker_who_released_is_lease_lost(
    state: &dyn SharedState,
    fixture: &Fixture,
    advance: &dyn Fn(i64),
) {
    let me = who(fixture, "me");
    let other = who(fixture, "other");
    let mine = claim(state, fixture, "t1", &me);
    advance(LAPSE);
    let theirs = claim(state, fixture, "t1", &other);
    state.release_ticket(&theirs).expect("release");
    assert_lease_lost(state.resume(&mine), "a taker who released");
}

/// An event has one holder for [`EVENT_TTL_SECS`]; a release or a lapse
/// frees it.
pub fn an_event_is_held_once_and_lapses(
    state: &dyn SharedState,
    fixture: &Fixture,
    advance: &dyn Fn(i64),
) {
    let me = who(fixture, "me");
    let other = who(fixture, "other");
    let ask = |holder: &Principal| state.claim_event(&event_request(fixture, "e1", holder));
    let first = granted(ask(&me));
    match ask(&other).expect("answered") {
        TicketAnswer::Held { holder, .. } => assert_eq!(holder, me),
        answer => panic!("a held event is refused, got {answer:?}"),
    }
    let now = rows(state, fixture).now;
    let left = row_of(state, fixture, &first.resource)
        .hold
        .map(|hold| hold.expires_at - now);
    assert!(
        left.is_some_and(|left| left > EVENT_TTL_SECS - 60 && left <= EVENT_TTL_SECS),
        "{left:?}"
    );
    state.release_ticket(&first).expect("release");
    let second = granted(ask(&other));
    assert!(second.epoch > first.epoch);
    advance(LAPSE);
    assert!(granted(ask(&me)).epoch > second.epoch);
}

/// `renew_tickets` and `release_tickets` are about tickets: the same
/// holder's event hold is neither extended nor given back.
pub fn renewing_and_releasing_tickets_leaves_an_event_alone(
    state: &dyn SharedState,
    fixture: &Fixture,
    advance: &dyn Fn(i64),
) {
    let me = who(fixture, "me");
    let other = who(fixture, "other");
    let event =
        |key: &str, holder: &Principal| state.claim_event(&event_request(fixture, key, holder));
    let ticket = |holder: &Principal| {
        state
            .claim_ticket(&ticket_request(fixture, SLUG, "t1", holder))
            .expect("answered")
    };
    granted(event("e1", &me));
    claim(state, fixture, "t1", &me);
    advance(EVENT_TTL_SECS - 10);
    state.renew_tickets(&me).expect("renew");
    advance(20);
    assert!(matches!(ticket(&other), TicketAnswer::Held { .. }));
    granted(event("e1", &other));

    granted(event("e2", &me));
    state.release_tickets(&me).expect("release");
    assert!(matches!(
        event("e2", &other).expect("answered"),
        TicketAnswer::Held { .. }
    ));
}

/// `state_since` stays through a write that keeps the state and moves with a
/// write that changes it.
pub fn state_since_moves_only_with_the_state(
    state: &dyn SharedState,
    fixture: &Fixture,
    advance: &dyn Fn(i64),
) {
    let me = who(fixture, "me");
    let lease = claim(state, fixture, "t1", &me);
    let since = || {
        row_of(state, fixture, &lease.resource)
            .written
            .map(|written| written.state_since)
    };
    assert_eq!(since(), None);
    shared(state.write_fleet_row(&lease, &record(fixture, RowState::Running)));
    let started = since().expect("written");
    advance(100);
    let again = FleetRecord {
        attempts: 2,
        ..record(fixture, RowState::Running)
    };
    shared(state.write_fleet_row(&lease, &again));
    assert_eq!(since(), Some(started), "the state did not change");
    shared(state.write_fleet_row(&lease, &record(fixture, RowState::Reported)));
    let moved = since().expect("written");
    assert!(moved >= started + 100, "{moved} after {started}");
}

/// A programme's list holds its own tickets and events only, not those of a
/// programme whose slug starts the same, or of another repository.
pub fn a_programmes_list_leaves_out_a_slug_that_starts_the_same(
    state: &dyn SharedState,
    fixture: &Fixture,
) {
    let me = who(fixture, "me");
    let mine = claim(state, fixture, "t1", &me);
    let event = granted(state.claim_event(&event_request(fixture, "e1", &me)));
    let longer = format!("{SLUG}-two");
    granted(state.claim_ticket(&ticket_request(fixture, &longer, "t2", &me)));
    granted(state.claim_ticket(&TicketRequest {
        repo_key: format!("{}-other", fixture.name),
        ..ticket_request(fixture, SLUG, "t3", &me)
    }));
    let listed: Vec<ResourceId> = rows(state, fixture)
        .rows
        .into_iter()
        .map(|row| row.resource)
        .collect();
    assert_eq!(listed, [event.resource, mine.resource]);
}

/// The rows come in byte order: `B`, then `a-c`, then `ab`.
pub fn fleet_rows_are_in_byte_order(state: &dyn SharedState, fixture: &Fixture) {
    let me = who(fixture, "me");
    for id in ["ab", "B", "a-c"] {
        claim(state, fixture, id, &me);
    }
    let ids: Vec<String> = rows(state, fixture)
        .rows
        .into_iter()
        .map(|row| match row.resource {
            ResourceId::Ticket { id, .. } => id,
            other => panic!("only tickets were claimed, got {other}"),
        })
        .collect();
    assert_eq!(ids, ["B", "a-c", "ab"]);
}

/// A `/` in a slug, ticket id or event key is `Refused` by `fleet_rows`,
/// `claim_event` and `write_fleet_row`.
pub fn a_slash_in_a_name_is_refused(state: &dyn SharedState, fixture: &Fixture) {
    let me = who(fixture, "me");
    assert_refused(state.fleet_rows(&fixture.name, "a/b"), "a slug to list");
    let asked = event_request(fixture, "e1", &me);
    assert_refused(
        state.claim_event(&EventRequest {
            slug: "a/b".into(),
            ..asked.clone()
        }),
        "an event's slug",
    );
    assert_refused(
        state.claim_event(&EventRequest {
            key: "a/b".into(),
            ..asked
        }),
        "an event's key",
    );
    let ticket = |slug: &str, id: &str| ResourceId::Ticket {
        repo_key: fixture.name.clone(),
        slug: slug.into(),
        id: id.into(),
    };
    let event = |slug: &str, key: &str| ResourceId::Event {
        repo_key: fixture.name.clone(),
        slug: slug.into(),
        key: key.into(),
    };
    for resource in [
        ticket("a/b", "t1"),
        ticket(SLUG, "a/b"),
        event("a/b", "e1"),
        event(SLUG, "a/b"),
    ] {
        let lease = LeaseToken {
            resource,
            holder: me.clone(),
            epoch: 1,
            expires_at: None,
        };
        assert_refused(
            state.write_fleet_row(&lease, &record(fixture, RowState::Running)),
            "a row to write",
        );
    }
}

/// A beat is stamped with the primary's clock, and the next one replaces it.
pub fn a_beat_is_stamped_by_the_primary(
    state: &dyn SharedState,
    fixture: &Fixture,
    advance: &dyn Fn(i64),
) {
    let beat = NodeBeat {
        node: fixture.name.clone(),
        free_seats: 2,
        repos: vec!["greenlift".into()],
    };
    let seen = || {
        let nodes = shared(state.fleet_nodes());
        let mut mine: Vec<_> = nodes
            .nodes
            .into_iter()
            .filter(|seen| seen.beat.node == fixture.name)
            .collect();
        assert_eq!(mine.len(), 1, "one beat per node: {mine:?}");
        (nodes.now, mine.remove(0))
    };
    shared(state.beat_node(&beat));
    let (_, first) = seen();
    assert_eq!(first.beat, beat);
    advance(100);
    let (now, later) = seen();
    assert_eq!(later.at, first.at);
    assert!(now >= first.at + 100, "{now} after {}", first.at);
    let busier = NodeBeat {
        free_seats: 0,
        ..beat.clone()
    };
    shared(state.beat_node(&busier));
    let (_, replaced) = seen();
    assert_eq!(replaced.beat, busier);
    assert!(replaced.at >= first.at + 100);
}

/// A node's spend for a day only rises, each day is its own, and the answer
/// is sorted by node.
pub fn a_days_spend_never_falls_and_days_are_apart(state: &dyn SharedState, fixture: &Fixture) {
    let day = UtcDay::parse("2027-01-15").expect("a day");
    let next = UtcDay::parse("2027-01-16").expect("a day");
    let (first, second) = (format!("{}-1", fixture.name), format!("{}-2", fixture.name));
    let keep = |node: &str, day: &UtcDay, micros: i64| {
        shared(state.record_day_spend(node, day, MicroUsd::from_micros(micros))).to_micros()
    };
    assert_eq!(keep(&second, &day, 500), 500);
    assert_eq!(keep(&second, &day, 300), 500);
    assert_eq!(keep(&second, &day, 900), 900);
    assert_eq!(keep(&first, &day, 40), 40);
    assert_eq!(keep(&second, &next, 100), 100);
    let of = |day: &UtcDay| -> Vec<(String, i64)> {
        shared(state.fleet_day_spend(day))
            .into_iter()
            .filter(|spend| spend.node.starts_with(&fixture.name))
            .map(|spend| (spend.node, spend.spent.to_micros()))
            .collect()
    };
    assert_eq!(of(&day), [(first, 40), (second.clone(), 900)]);
    assert_eq!(of(&next), [(second, 100)]);
}

/// The control row starts empty at revision 0, and a swap judged on an old
/// revision is a conflict that changes nothing.
pub fn a_stale_control_revision_conflicts(state: &dyn SharedState, _fixture: &Fixture) {
    assert_eq!(shared(state.fleet_control()), FleetControl::default());
    let day = UtcDay::parse("2027-01-15").expect("a day");
    let stopped = ControlSettings {
        stop: Some(FleetStop {
            source: StopSource::Ceiling,
            reason: "over the ceiling".into(),
            at: 1_799_999_999,
            day,
            spend: Some(MicroUsd::from_micros(2)),
            ceiling: Some(MicroUsd::from_micros(1)),
        }),
        ceiling: Some(MicroUsd::from_micros(1)),
        lift: None,
    };
    assert_eq!(shared(state.swap_fleet_control(0, &stopped)), 1);
    let lifted = ControlSettings {
        stop: Some(FleetStop {
            source: StopSource::Person,
            reason: "by hand".into(),
            at: 1_800_000_000,
            day,
            spend: None,
            ceiling: None,
        }),
        ceiling: None,
        lift: Some(FleetLift {
            day,
            spend: MicroUsd::from_micros(2),
            ceiling: Some(MicroUsd::from_micros(5)),
        }),
    };
    match state.swap_fleet_control(0, &lifted) {
        Err(SharedStateError::CasConflict { expected, found }) => {
            assert_eq!(expected.as_deref(), Some("0"));
            assert_eq!(found.as_deref(), Some("1"));
        }
        other => panic!("a stale revision must be cas_conflict, got {other:?}"),
    }
    assert_eq!(
        shared(state.fleet_control()),
        FleetControl {
            revision: 1,
            settings: stopped,
        }
    );
    assert_eq!(shared(state.swap_fleet_control(1, &lifted)), 2);
    assert_eq!(shared(state.fleet_control()).settings, lifted);
    let cleared = ControlSettings::default();
    assert_eq!(shared(state.swap_fleet_control(2, &cleared)), 3);
    assert_eq!(shared(state.fleet_control()).settings, cleared);
}

#[cfg(test)]
mod tests {
    use super::super::super::fake::FakeState;
    use super::super::super::LocalState;
    use super::*;

    #[test]
    fn the_fake_passes_every_fleet_rows_check() {
        run(&FakeState::new, &|state: &FakeState, secs| {
            state.advance(secs)
        });
    }

    /// `None` for "the node decides"; a shared value fails the test.
    fn undecided<T>(
        answer: Result<Shared<T>, SharedStateError>,
    ) -> Result<Option<()>, SharedStateError> {
        answer.map(|answer| match answer {
            Shared::NodeDecides => None,
            Shared::Shared(_) => panic!("a shared answer"),
        })
    }

    /// Call every one of the ten methods and hand `judge` what each came to.
    fn all_ten(
        state: &dyn SharedState,
        judge: impl Fn(&str, Result<Option<()>, SharedStateError>),
    ) {
        let fixture = Fixture::new("all-ten");
        let me = who(&fixture, "me");
        let lease = LeaseToken {
            resource: ticket_request(&fixture, SLUG, "t1", &me).resource(),
            holder: me.clone(),
            epoch: 1,
            expires_at: None,
        };
        let day = UtcDay::parse("2027-01-15").expect("a day");
        let beat = NodeBeat {
            node: "n".into(),
            free_seats: 0,
            repos: Vec::new(),
        };
        judge("resume", undecided(state.resume(&lease)));
        judge(
            "claim_event",
            state
                .claim_event(&event_request(&fixture, "e1", &me))
                .map(|answer| match answer {
                    TicketAnswer::NodeDecides => None,
                    other => panic!("a shared answer: {other:?}"),
                }),
        );
        let written = record(&fixture, RowState::Running);
        judge(
            "write_fleet_row",
            undecided(state.write_fleet_row(&lease, &written)),
        );
        judge(
            "fleet_rows",
            undecided(state.fleet_rows(&fixture.name, SLUG)),
        );
        judge("beat_node", undecided(state.beat_node(&beat)));
        judge("fleet_nodes", undecided(state.fleet_nodes()));
        judge(
            "record_day_spend",
            undecided(state.record_day_spend("n", &day, MicroUsd::ZERO)),
        );
        judge("fleet_day_spend", undecided(state.fleet_day_spend(&day)));
        judge("fleet_control", undecided(state.fleet_control()));
        judge(
            "swap_fleet_control",
            undecided(state.swap_fleet_control(7, &ControlSettings::default())),
        );
    }

    #[test]
    fn local_state_answers_node_decides_to_all_ten_fleet_rows_methods() {
        all_ten(&LocalState::new(), |method, answer| {
            assert!(matches!(answer, Ok(None)), "{method}: {answer:?}");
        });
    }

    #[test]
    fn a_degraded_fake_is_unreachable_on_all_ten_fleet_rows_methods() {
        let state = FakeState::new();
        state.set_degraded(Some("primary down"));
        all_ten(&state, |method, answer| {
            assert!(
                matches!(answer, Err(SharedStateError::Unreachable { .. })),
                "{method}: {answer:?}"
            );
        });
    }
}
