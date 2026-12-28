//! The conformance suite every [`SharedState`] must pass: [`super::LocalState`]
//! and [`super::fake::FakeState`] here, the closed client in its own
//! repository through the `conformance` feature (an-t06, an-t13).
//!
//! [`run_all`] runs every check, each on a fresh implementation from
//! `make` and a fresh [`Fixture`] of node-local handles. The checks that
//! write locally go through [`super::node`], as greenlift does: the trait
//! sees plain values, the fixture's handles stay with the check. Each check is also
//! public, so a failing one can be run alone. The properties in [`run_all`]
//! are the ones both a single node and a primary must hold;
//! [`run_all_with_clock`] adds what only a primary holds (a decision grant
//! lapses, and the fleet rows of [`fleet_rows`]). A degraded mode stays tested
//! on the fake itself.

pub mod fleet_rows;

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};

use super::node::{self, NodeError};
use super::types::{
    DecisionGrant, Principal, PublishRow, SettingsEdit, SettingsWhen, Slice,
    DECISION_GRANT_TTL_SECS,
};
use super::{SharedState, SharedStateError, TicketClaim};
use greenlift_core::ids::{RunId, TaskId};
use greenlift_core::lifecycle::{Reason, State};
use greenlift_core::money::MicroUsd;
use greenlift_core::test_support::TempDir;
use greenlift_ledger::{
    Actor, Claim, DecisionAnswer, Ledger, NewIntent, RecordedVia, SuccessorProcess, Transition,
};
use greenlift_programme::programme::claim::{ClaimKey, Contest, Store, Taken};
use greenlift_routing::learn::fixtures::{artifact, evaluation};
use greenlift_routing::learn::registry::Registry;

/// The node-local handles a check passes: a ledger, a claim store and a
/// registry under one scratch directory, and a name unique in the process
/// (resources a [`super::LocalState`] fences are process-wide).
pub struct Fixture {
    pub name: String,
    pub ledger: Ledger,
    pub store: Store,
    pub registry: Registry,
    _dir: TempDir,
}

impl Fixture {
    pub fn new(check: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let name = format!(
            "conf-{check}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        );
        let dir = greenlift_core::test_support::temp_dir(&name);
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("a scratch ledger opens");
        let store = Store::in_state_dir(&dir);
        let registry = Registry::open(&dir.join("registry")).expect("a scratch registry opens");
        Self {
            name,
            ledger,
            store,
            registry,
            _dir: dir,
        }
    }
}

/// One property, checked on one implementation with one fixture.
pub type Check = fn(&dyn SharedState, &Fixture);

/// Every check, each on a fresh implementation and fixture.
pub fn run_all<S: SharedState>(make: impl Fn() -> S) {
    let checks: [(&str, Check); 15] = [
        ("epoch_rises_on_every_acquire", epoch_rises_on_every_acquire),
        ("a_stale_epoch_is_lease_lost", a_stale_epoch_is_lease_lost),
        (
            "a_late_settle_is_never_refused",
            a_late_settle_is_never_refused,
        ),
        (
            "a_settle_may_exceed_its_reservation",
            a_settle_may_exceed_its_reservation,
        ),
        (
            "a_reserve_beyond_the_slice_is_refused",
            a_reserve_beyond_the_slice_is_refused,
        ),
        ("a_ticket_has_one_holder", a_ticket_has_one_holder),
        ("an_intent_is_claimed_once", an_intent_is_claimed_once),
        (
            "a_registry_swap_compares_first",
            a_registry_swap_compares_first,
        ),
        ("a_rollback_compares_first", a_rollback_compares_first),
        (
            "a_session_gives_back_its_work",
            a_session_gives_back_its_work,
        ),
        ("publish_replays_idempotently", publish_replays_idempotently),
        (
            "a_fresh_state_is_online_and_empty",
            a_fresh_state_is_online_and_empty,
        ),
        ("a_counter_range_is_checked", a_counter_range_is_checked),
        ("a_counter_adds_up", a_counter_adds_up),
        (
            "holds_lists_live_seats_and_tickets",
            holds_lists_live_seats_and_tickets,
        ),
    ];
    for (name, check) in checks {
        let state = make();
        let fixture = Fixture::new(name);
        check(&state, &fixture);
    }
}

/// [`run_all`] and the checks that need the implementation's clock. A
/// client whose test primary has an injectable clock passes `advance`,
/// which moves the clock of the state it is given forward by that many
/// seconds. Every primary (an implementation that holds decision grants
/// and ticket holds) must pass it: it adds the checks [`super::LocalState`]
/// does not hold to.
pub fn run_all_with_clock<S: SharedState>(make: impl Fn() -> S, advance: impl Fn(&S, i64)) {
    run_all(&make);
    let state = make();
    let fixture = Fixture::new("a_decision_grant_lapses");
    a_decision_grant_lapses(&state, &fixture, &|secs| advance(&state, secs));
    let state = make();
    let fixture = Fixture::new("a_primary_lists_intents_and_drops_expired");
    a_primary_lists_intents_and_drops_expired(&state, &fixture, &|secs| advance(&state, secs));
    fleet_rows::run(&make, &advance);
}

fn holder(fixture: &Fixture, who: &str) -> Principal {
    Principal::task(format!("{who}-{}", fixture.name))
}

/// `holds()` lists a seat acquired and a ticket granted with their holder
/// and epoch, and not the ones released; only a single node's view is
/// incomplete.
pub fn holds_lists_live_seats_and_tickets(state: &dyn SharedState, fixture: &Fixture) {
    use super::types::HoldKind;
    use super::{Selection, TicketAnswer};
    if listed_or_unsupported(state).is_none() {
        return;
    }
    let me = holder(fixture, "a");
    let dispatch = format!("{}-d", fixture.name);
    let seat = state.acquire_seat(&me, &dispatch).expect("acquire");
    let request = ticket(fixture, "t1", &me);
    let lease = match state.claim_ticket(&request).expect("claim") {
        TicketAnswer::Granted(lease) => lease,
        TicketAnswer::NodeDecides => state.grant_ticket(&request).expect("grant"),
        TicketAnswer::Held { holder, .. } => {
            panic!("a fresh ticket is held by {holder:?}")
        }
    };
    let listed = state.holds().expect("holds");
    assert_eq!(
        listed.complete,
        state.selection() == Selection::External,
        "only a primary's list is complete"
    );
    let seat_hold = find_in(&listed, &seat.resource).expect("the seat is listed");
    assert_eq!(seat_hold.kind, HoldKind::Seat);
    assert_eq!(seat_hold.holder, me);
    assert_eq!(seat_hold.epoch, Some(seat.epoch));
    assert_eq!(seat_hold.expires_at, seat.expires_at);
    let ticket_hold = find_in(&listed, &lease.resource).expect("the ticket is listed");
    assert_eq!(ticket_hold.kind, HoldKind::Ticket);
    assert_eq!(ticket_hold.holder, me);
    assert_eq!(ticket_hold.epoch, Some(lease.epoch));
    assert_eq!(ticket_hold.expires_at, lease.expires_at);

    state.release_seat(&seat).expect("release seat");
    state.release_ticket(&lease).expect("release ticket");
    let after = state.holds().expect("holds");
    assert!(
        find_in(&after, &seat.resource).is_none() && find_in(&after, &lease.resource).is_none(),
        "released holds are absent, got {after:?}"
    );
}

/// The implementation's list, or `None` when it keeps the default
/// [`super::HOLDS_UNSUPPORTED`] refusal: relais-fabric before it implements
/// the method still conforms. The in-tree local and fake implementations
/// are held to listing by `in_tree_implementations_list_holds` below.
fn listed_or_unsupported(state: &dyn SharedState) -> Option<super::types::Holds> {
    match state.holds() {
        Ok(listed) => Some(listed),
        Err(e) if e.is_holds_unsupported() => None,
        Err(other) => panic!("holds: {other}"),
    }
}

fn find_in<'a>(
    holds: &'a super::types::Holds,
    resource: &super::types::ResourceId,
) -> Option<&'a super::types::Hold> {
    holds.holds.iter().find(|hold| &hold.resource == resource)
}

/// A primary also lists a claimed intent, and drops a hold once its lease
/// has expired on the primary's clock.
pub fn a_primary_lists_intents_and_drops_expired(
    state: &dyn SharedState,
    fixture: &Fixture,
    advance: &dyn Fn(i64),
) {
    use super::types::{HoldKind, ResourceId};
    if listed_or_unsupported(state).is_none() {
        return;
    }
    let me = holder(fixture, "a");
    let intent_id = format!("{}-intent", fixture.name);
    let run = RunId::from_stored(format!("run-{}", fixture.name));
    state.claim_intent(&intent_id, &run, None).expect("claim");
    let seat = state
        .acquire_seat(&me, &format!("{}-d", fixture.name))
        .expect("acquire");
    let listed = state.holds().expect("holds");
    let intent =
        find_in(&listed, &ResourceId::Intent(intent_id.clone())).expect("the intent is listed");
    assert_eq!(intent.kind, HoldKind::Intent);
    assert!(find_in(&listed, &seat.resource).is_some());
    advance(10_000_000);
    let later = state.holds().expect("holds");
    assert!(
        find_in(&later, &seat.resource).is_none(),
        "an expired hold is absent, got {later:?}"
    );
}

/// A primary lists a live decision grant with its acquire and lapse times,
/// which neither a listing nor a refused ask moves, and drops it once it is
/// released or lapses. It compares exact times, so the implementation's clock
/// must not move between calls except through `advance`. It is not part of [`run_all_with_clock`]: a primary
/// that lists holds but not yet grants calls it when it does. `advance` is as
/// for [`a_decision_grant_lapses`].
pub fn a_primary_lists_decision_grants(
    state: &dyn SharedState,
    fixture: &Fixture,
    advance: &dyn Fn(i64),
) {
    use super::types::{Hold, HoldKind, ResourceId};
    if listed_or_unsupported(state).is_none() {
        return;
    }
    let run = RunId::from_stored(format!("run-listed-{}", fixture.name));
    let resource = ResourceId::Decision(run.clone());
    let rows = || -> Vec<Hold> {
        let listed = state.holds().expect("holds");
        listed
            .holds
            .into_iter()
            .filter(|hold| hold.resource == resource)
            .collect()
    };
    let times = |hold: &Hold| {
        (
            hold.acquired_at.expect("a grant says when it was given"),
            hold.expires_at.expect("a grant says when it lapses"),
        )
    };
    assert_eq!(
        state.answer_decision(&run).expect("first ask"),
        DecisionGrant::Granted
    );
    let first = rows();
    let grant = first.first().expect("a granted decision is listed");
    assert_eq!(first.len(), 1, "one row per grant, got {first:?}");
    assert_eq!(grant.kind, HoldKind::Decision);
    let (acquired_at, expires_at) = times(grant);
    assert_eq!(expires_at - acquired_at, DECISION_GRANT_TTL_SECS);

    advance(1);
    assert_eq!(rows(), first, "a listing moves no timestamp");
    assert_eq!(
        state.answer_decision(&run).expect("second ask"),
        DecisionGrant::HeldElsewhere
    );
    assert_eq!(rows(), first, "a refused ask moves no timestamp");

    advance(DECISION_GRANT_TTL_SECS - 2);
    assert_eq!(rows(), first, "a grant is listed until it lapses");
    advance(1);
    assert_eq!(rows(), vec![], "a lapsed grant is absent");

    assert_eq!(
        state.answer_decision(&run).expect("ask after the lapse"),
        DecisionGrant::Granted
    );
    let again: Vec<_> = rows().iter().map(times).collect();
    assert_eq!(
        again,
        vec![(
            acquired_at + DECISION_GRANT_TTL_SECS,
            expires_at + DECISION_GRANT_TTL_SECS
        )],
        "a grant taken again is one row with its own times"
    );
    state.release_decision(&run).expect("release");
    assert_eq!(rows(), vec![], "a released grant is absent");
}

/// Release then re-acquire gives a higher epoch.
pub fn epoch_rises_on_every_acquire(state: &dyn SharedState, fixture: &Fixture) {
    let me = holder(fixture, "a");
    let dispatch = format!("{}-d", fixture.name);
    let first = state.acquire_seat(&me, &dispatch).expect("first acquire");
    state.release_seat(&first).expect("release");
    let second = state.acquire_seat(&me, &dispatch).expect("second acquire");
    assert!(
        second.epoch > first.epoch,
        "epoch {} after {}: every acquire bumps it",
        second.epoch,
        first.epoch
    );
    assert_eq!(second.holder, me);
}

/// A fenced call with an old token is `lease_lost`; the current one passes.
pub fn a_stale_epoch_is_lease_lost(state: &dyn SharedState, fixture: &Fixture) {
    let me = holder(fixture, "a");
    let dispatch = format!("{}-d", fixture.name);
    let old = state.acquire_seat(&me, &dispatch).expect("acquire");
    state.release_seat(&old).expect("release");
    let current = state.acquire_seat(&me, &dispatch).expect("re-acquire");
    for (call, result) in [
        ("renew", state.renew_seat(&old).map(|_| ())),
        ("release", state.release_seat(&old)),
        (
            "reserve",
            state
                .reserve_spend(&old, MicroUsd::from_micros(1))
                .map(|_| ()),
        ),
    ] {
        assert!(
            matches!(result, Err(SharedStateError::LeaseLost { .. })),
            "{call} with a stale epoch must be lease_lost, got {result:?}"
        );
    }
    state
        .renew_seat(&current)
        .expect("the current epoch renews");
}

/// Settling a reservation after its seat moved on books it anyway.
pub fn a_late_settle_is_never_refused(state: &dyn SharedState, fixture: &Fixture) {
    let me = holder(fixture, "a");
    let dispatch = format!("{}-d", fixture.name);
    let seat = state.acquire_seat(&me, &dispatch).expect("acquire");
    let reservation = state
        .reserve_spend(&seat, MicroUsd::from_micros(1_000))
        .expect("reserve inside any slice");
    state.release_seat(&seat).expect("release");
    let _newer = state.acquire_seat(&me, &dispatch).expect("re-acquire");
    state
        .settle_spend(&reservation, MicroUsd::from_micros(900))
        .expect("a settle records spent money; it is never refused");
}

/// A settle above its reservation is a true-up, never refused: a run with
/// no coordinator reserves zero and settles what it spent (an-t24).
pub fn a_settle_may_exceed_its_reservation(state: &dyn SharedState, fixture: &Fixture) {
    let me = holder(fixture, "a");
    let seat = state
        .acquire_seat(&me, &format!("{}-over", fixture.name))
        .expect("acquire");
    let reservation = state
        .reserve_spend(&seat, MicroUsd::from_micros(0))
        .expect("a reservation for zero fits any slice");
    state
        .settle_spend(&reservation, MicroUsd::from_micros(500))
        .expect("a settle above its reservation records spent money");
    state.release_seat(&seat).expect("release");

    // A seat that lapsed or was given back before the settle (a kept settle
    // retried later, or a stored reservation after a restart) is the same
    // true-up.
    let seat = state
        .acquire_seat(&me, &format!("{}-over-late", fixture.name))
        .expect("acquire again");
    let reservation = state
        .reserve_spend(&seat, MicroUsd::from_micros(0))
        .expect("a reservation for zero fits any slice");
    state.release_seat(&seat).expect("release first");
    state
        .settle_spend(&reservation, MicroUsd::from_micros(500))
        .expect("a settle above its reservation, after its seat went back, is still booked");
}

/// A bounded slice refuses what it cannot cover; an unbounded one does not
/// refuse.
pub fn a_reserve_beyond_the_slice_is_refused(state: &dyn SharedState, fixture: &Fixture) {
    let me = holder(fixture, "a");
    let seat = state
        .acquire_seat(&me, &format!("{}-d", fixture.name))
        .expect("acquire");
    match state.slice().expect("slice") {
        Slice::Granted { remaining, .. } => {
            let over = MicroUsd::from_micros(remaining.to_micros() + 1);
            assert!(matches!(
                state.reserve_spend(&seat, over),
                Err(SharedStateError::SliceExhausted { .. })
            ));
            state
                .reserve_spend(&seat, remaining)
                .expect("the whole slice is reservable");
        }
        Slice::Unbounded => {
            state
                .reserve_spend(&seat, MicroUsd::from_micros(1_000_000))
                .expect("no slice, no refusal");
        }
    }
}

/// A second holder is refused; the first refreshes at a higher epoch.
pub fn a_ticket_has_one_holder(state: &dyn SharedState, fixture: &Fixture) {
    let key = ClaimKey {
        repo_key: fixture.name.clone(),
        slug: "programme".into(),
    };
    let closed = BTreeSet::new();
    let me = holder(fixture, "a");
    let other = holder(fixture, "b");
    fn claim<'a>(
        key: &'a ClaimKey,
        closed: &'a BTreeSet<String>,
        who: &'a Principal,
        now: i64,
    ) -> TicketClaim<'a> {
        TicketClaim {
            // The key the suite's direct ticket requests use.
            shared_key: Some(&key.repo_key),
            node: "conformance",
            key,
            closed,
            id: "t1",
            holder: who,
            repo_display: "/r",
            contest: Contest::Refuse,
            now,
        }
    }
    let now = greenlift_programme::programme::claim::now_unix();
    let first = node::claim_ticket(state, &fixture.store, &claim(&key, &closed, &me, now))
        .expect("first claim");
    assert!(matches!(first.taken, Taken::Claimed { .. }));
    let first_lease = first.lease.expect("a claim carries its lease");
    let refused = node::claim_ticket(
        state,
        &fixture.store,
        &claim(&key, &closed, &other, now + 1),
    )
    .expect("answered");
    assert!(
        matches!(refused.taken, Taken::Refused { .. }),
        "another holder is refused, got {:?}",
        refused.taken
    );
    assert!(refused.lease.is_none());
    state
        .release_ticket(&first_lease)
        .expect("a refused claim leaves the holder's lease current");
    let again = node::claim_ticket(state, &fixture.store, &claim(&key, &closed, &me, now + 2))
        .expect("refresh");
    assert!(matches!(again.taken, Taken::Claimed { .. }));
    assert!(again.lease.expect("lease").epoch > first_lease.epoch);
}

/// A decision's answer writes one intent; one run claims it, a second is
/// told who holds it, and the claim is given back before its run starts.
pub fn an_intent_is_claimed_once(state: &dyn SharedState, fixture: &Fixture) {
    let ledger = &fixture.ledger;
    let decided = RunId::from_stored("run-decided");
    ledger
        .insert_run(&decided, "/r", None, &TaskId::from_stored("task-a"), "rk")
        .expect("run row");
    ledger
        .record_transition(&Transition {
            run_id: decided.clone(),
            attempt_id: None,
            from_state: None,
            to_state: State::NeedsDecision,
            reason: "scope_exceeded".into(),
            detail: None,
            at: ledger.now(),
        })
        .expect("waiting");
    let answer = DecisionAnswer {
        resolution: Reason::DecisionRevised,
        actor: Actor::Orchestrator,
        person_quote: None,
        recorded_via: RecordedVia::Cli,
        note: None,
        successor_run: None,
        from_state: State::NeedsDecision,
        to_state: State::Failed,
    };
    let intent = node::resolve_decision_with_intent(
        state,
        ledger,
        &decided,
        &answer,
        &NewIntent {
            predecessor: decided.clone(),
            contract_digest: "digest".into(),
            contract_json: "{}".into(),
            scope_delta: Vec::new(),
            candidate: None,
            review: None,
        },
    )
    .expect("written")
    .expect("the decision was open");
    let gone = |_: u32| SuccessorProcess::Gone;
    let first = RunId::from_stored("run-first");
    assert!(matches!(
        node::claim_intent(state, ledger, &intent.intent_id, &first, &gone).expect("claim"),
        Claim::Claimed(_)
    ));
    match node::claim_intent(
        state,
        ledger,
        &intent.intent_id,
        &RunId::from_stored("run-second"),
        &gone,
    )
    .expect("answered")
    {
        Claim::AlreadyClaimed { run } => assert_eq!(run, first),
        other => panic!("a second run must be told the holder, got {other:?}"),
    }
    assert!(
        node::release_claim(state, ledger, &intent.intent_id, &first, "never started")
            .expect("release")
    );
}

/// The pointer swaps only from the value the caller expected.
pub fn a_registry_swap_compares_first(state: &dyn SharedState, fixture: &Fixture) {
    let registry = &fixture.registry;
    for id in ["art-a", "art-b"] {
        registry
            .store(&artifact(id, Some(evaluation(id, true))))
            .expect("store");
    }
    let a = registry.evaluated("art-a").expect("evidence holds");
    let b = registry.evaluated("art-b").expect("evidence holds");
    let start = node::registry_pointer(state, registry).expect("read");
    node::swap_registry_pointer(state, registry, start.as_deref(), &a)
        .expect("swap from what was read");
    assert_eq!(
        node::registry_pointer(state, registry)
            .expect("read")
            .as_deref(),
        Some("art-a")
    );
    match node::swap_registry_pointer(state, registry, start.as_deref(), &b) {
        Err(NodeError::Shared(SharedStateError::CasConflict { found, .. })) => {
            assert_eq!(found.as_deref(), Some("art-a"))
        }
        other => panic!("a stale expectation must be cas_conflict, got {other:?}"),
    }
    node::swap_registry_pointer(state, registry, Some("art-a"), &b)
        .expect("swap from the current value");
}

/// A rollback lands only from the artifact the caller judged, and then
/// the shared and the node's pointers both name the previous artifact.
pub fn a_rollback_compares_first(state: &dyn SharedState, fixture: &Fixture) {
    let registry = &fixture.registry;
    for id in ["art-a", "art-b"] {
        registry
            .store(&artifact(id, Some(evaluation(id, true))))
            .expect("store");
    }
    let start = node::registry_pointer(state, registry).expect("read");
    for (expected, id) in [(start.as_deref(), "art-a"), (Some("art-a"), "art-b")] {
        let evaluated = registry.evaluated(id).expect("evidence holds");
        node::swap_registry_pointer(state, registry, expected, &evaluated).expect("promote");
    }
    match node::roll_back_registry(state, registry, "art-a") {
        Err(NodeError::Shared(SharedStateError::CasConflict { found, .. })) => {
            assert_eq!(found.as_deref(), Some("art-b"))
        }
        other => panic!("a rollback judged against art-a must be cas_conflict, got {other:?}"),
    }
    assert_eq!(
        node::roll_back_registry(state, registry, "art-b")
            .expect("rollback from the current value")
            .as_deref(),
        Some("art-a")
    );
    assert_eq!(
        node::registry_pointer(state, registry)
            .expect("read")
            .as_deref(),
        Some("art-a")
    );
    assert_eq!(
        registry.active_id().expect("read").as_deref(),
        Some("art-a")
    );
    assert_eq!(
        node::roll_back_registry(state, registry, "art-a").expect("nothing to return to"),
        None,
        "the previous artifact is the active one now"
    );
}

fn ticket(fixture: &Fixture, id: &str, who: &Principal) -> super::TicketRequest {
    super::TicketRequest {
        repo_key: fixture.name.clone(),
        slug: "programme".into(),
        id: id.into(),
        holder: who.clone(),
        contest: Contest::Refuse,
    }
}

/// A session's end gives back its `work` holds, and the next claimant of
/// the ticket is not refused.
pub fn a_session_gives_back_its_work(state: &dyn SharedState, fixture: &Fixture) {
    use super::TicketAnswer;
    let me = holder(fixture, "a");
    let other = holder(fixture, "b");
    let held = |answer: &TicketAnswer| matches!(answer, TicketAnswer::Held { .. });
    let work = state
        .claim_ticket(&ticket(fixture, "t1", &me))
        .expect("claim");
    if let TicketAnswer::NodeDecides = work {
        state
            .grant_ticket(&ticket(fixture, "t1", &me))
            .expect("fence");
    }
    state.renew_tickets(&me).expect("renew");
    state.release_tickets(&me).expect("release");
    let after = state
        .claim_ticket(&ticket(fixture, "t1", &other))
        .expect("answered");
    assert!(
        !held(&after),
        "an ended session's work is free, got {after:?}"
    );
    state
        .release_tickets(&holder(fixture, "nobody"))
        .expect("nothing to give back");
}

/// Publishing the same rows twice names the same high-water mark, and
/// every row is accounted for once each time.
pub fn publish_replays_idempotently(state: &dyn SharedState, fixture: &Fixture) {
    let rows: Vec<PublishRow> = (1..=3)
        .map(|seq| PublishRow {
            node: fixture.name.clone(),
            seq,
            table: "transitions".into(),
            payload: format!("{{\"n\":{seq}}}"),
        })
        .collect();
    let first = state.publish(&rows).expect("publish");
    let again = state.publish(&rows).expect("replay");
    for receipt in [first, again] {
        assert_eq!(receipt.through_seq, Some(3));
        assert_eq!(
            receipt.accepted + receipt.duplicates + receipt.queued,
            3,
            "every row is accounted for once: {receipt:?}"
        );
    }
    state
        .announce_schema(&fixture.name, greenlift_ledger::LEDGER_SCHEMA_VERSION)
        .expect("announce");
}

/// A fresh state talks to its primary, queues nothing and has spent
/// nothing today on a fresh ledger.
pub fn a_fresh_state_is_online_and_empty(state: &dyn SharedState, fixture: &Fixture) {
    assert_eq!(state.mode(), super::Mode::Online);
    assert_eq!(state.queued().expect("depth"), 0);
    assert_eq!(
        node::daily_spent(state, &fixture.ledger, "2000-01-01T00:00:00+00:00").expect("spent"),
        MicroUsd::ZERO
    );
}

const EPOCH: &str = "1970-01-01T00:00:00+00:00";
const FAR: &str = "2200-01-01T00:00:00+00:00";

/// `spent_between` judges its bounds the same way everywhere (an-t35): a
/// malformed bound or a range that ends before it starts is refused, and
/// an empty range or one nothing was booked in reads as zero or as no
/// counter.
pub fn a_counter_range_is_checked(state: &dyn SharedState, _fixture: &Fixture) {
    let refused = |from: &str, to: &str| {
        matches!(
            state.spent_between(from, to),
            Err(super::SharedStateError::Refused { .. })
        )
    };
    assert!(refused("yesterday", FAR), "a malformed start is refused");
    assert!(refused(EPOCH, "2026-13-45"), "a malformed end is refused");
    assert!(refused(FAR, EPOCH), "a reversed range is refused");
    let zero_or_none = |from: &str, to: &str| {
        matches!(
            state.spent_between(from, to).expect("a valid range reads"),
            None | Some(MicroUsd::ZERO)
        )
    };
    assert!(zero_or_none(FAR, FAR), "an empty range is zero");
    assert!(
        zero_or_none("2000-01-01T00:00:00+00:00", "2000-01-02T00:00:00+00:00"),
        "nothing was booked in the year 2000"
    );
}

/// The counter's reads add up (an-t35): after a settle, the whole range
/// equals `daily_spent` from its start, a split at any midpoint adds up to
/// the whole, and `None` is answered exactly when `daily_spent` answers
/// `None`. The check needs no clock: it never says which day a settle fell
/// on, since a client's clock is its own.
pub fn a_counter_adds_up(state: &dyn SharedState, fixture: &Fixture) {
    let me = holder(fixture, "a");
    let seat = state
        .acquire_seat(&me, &format!("{}-d", fixture.name))
        .expect("acquire");
    let reservation = state
        .reserve_spend(&seat, MicroUsd::from_micros(1_000))
        .expect("reserve inside any slice");
    state
        .settle_spend(&reservation, MicroUsd::from_micros(700))
        .expect("settle");
    let whole = state.spent_between(EPOCH, FAR).expect("whole range");
    let daily = state.daily_spent(EPOCH).expect("daily");
    assert_eq!(
        whole, daily,
        "spent_between answers None exactly when daily_spent does, and the same sum"
    );
    let Some(whole) = whole else { return };
    for middle in [
        "2000-01-01T00:00:00+00:00",
        "2026-11-26T12:00:00+00:00",
        "2100-01-01T00:00:00+00:00",
    ] {
        let low = state.spent_between(EPOCH, middle).expect("low half");
        let high = state.spent_between(middle, FAR).expect("high half");
        assert_eq!(
            low.expect("a counter")
                .saturating_add(high.expect("a counter")),
            whole,
            "a split at {middle} adds up"
        );
    }
}

/// A decision grant that is held is exclusive until [`DECISION_GRANT_TTL_SECS`]
/// have passed, and lapses then when its answer never lands. This is for an
/// implementation that holds grants (a primary): [`super::LocalState`]
/// holds none and is not run through it. `advance` moves the
/// implementation's clock forward by that many seconds. The primary is
/// fresh for each check (`run_all_with_clock` calls `make`); a check that
/// panics leaves its grant held.
pub fn a_decision_grant_lapses(state: &dyn SharedState, fixture: &Fixture, advance: &dyn Fn(i64)) {
    let run = RunId::from_stored(format!("run-grant-{}", fixture.name));
    assert_eq!(
        state.answer_decision(&run).expect("first ask"),
        DecisionGrant::Granted
    );
    assert_eq!(
        state.answer_decision(&run).expect("second ask"),
        DecisionGrant::HeldElsewhere,
        "a held grant is exclusive until it is released or lapses"
    );
    advance(DECISION_GRANT_TTL_SECS - 1);
    assert_eq!(
        state
            .answer_decision(&run)
            .expect("ask just before the lapse"),
        DecisionGrant::HeldElsewhere,
        "a grant is held until {DECISION_GRANT_TTL_SECS} s have passed"
    );
    advance(2);
    assert_eq!(
        state.answer_decision(&run).expect("ask after the lapse"),
        DecisionGrant::Granted,
        "a grant whose answer never landed lapses after {DECISION_GRANT_TTL_SECS} s"
    );
    state.release_decision(&run).expect("release");
}

/// One settings-write check, run on a state it is given.
type SettingsCheck = fn(&dyn SharedState);

/// The settings-write checks (an-t20). `make` is handed the path of a
/// scratch settings file in a directory of its own; an implementation that
/// writes a node's file (`LocalState::at`) uses it, one that writes
/// elsewhere ignores it. They are kept out of [`run_all`], whose `make`
/// takes no path, so that no check ever writes the real settings file.
pub fn run_settings_writes<S: SharedState>(make: impl Fn(&std::path::Path) -> S) {
    let checks: [(&str, SettingsCheck); 2] = [
        (
            "only_an_operator_writes_settings",
            only_an_operator_writes_settings,
        ),
        ("a_settings_write_reads_back", a_settings_write_reads_back),
    ];
    for (name, check) in checks {
        let dir = greenlift_core::test_support::temp_dir(&format!("conf-settings-{name}"));
        let state = make(&dir.join("machine.toml"));
        check(&state);
    }
}

fn trust_record() -> greenlift_policy::policy::TrustGrant {
    greenlift_policy::policy::TrustGrant {
        granted_at: "2026-11-25T00:00:00Z".into(),
        reviewed_by: "conformance".into(),
        note: None,
        repo: None,
    }
}

fn routing_envelope() -> greenlift_policy::policy::RoutingEnvelope {
    greenlift_policy::policy::RoutingEnvelope {
        granted_at: "2026-11-25T00:00:00Z".into(),
        by: "conformance".into(),
        epsilon_max: 0.1,
        source: "install".into(),
    }
}

/// A node and a task are refused, with nothing changed; an operator is
/// not (an-t12: pods never change trust, a node is not the person).
pub fn only_an_operator_writes_settings(state: &dyn SharedState) {
    let edit = SettingsEdit::GrantRepository {
        repo_key: "repo-a".into(),
        record: trust_record(),
    };
    for refused in [Principal::node("n1"), Principal::task("t1")] {
        match state.write_settings(&refused, &edit) {
            Err(SharedStateError::Refused { .. }) => {}
            other => panic!("{refused:?} may not write settings: {other:?}"),
        }
    }
    assert!(
        state
            .machine_settings()
            .expect("settings")
            .trust_repos
            .is_empty(),
        "a refused write changes nothing"
    );
    let done = state
        .write_settings(&Principal::operator("person"), &edit)
        .expect("an operator writes");
    assert!(done.written, "{done:?}");
}

/// Each edit reads back through `machine_settings`; a repeated grant is
/// `written: false`; an `IfAbsent` write leaves a grant or a tombstone
/// alone; an `off` edit says whether it removed one.
pub fn a_settings_write_reads_back(state: &dyn SharedState) {
    let operator = Principal::operator("person");
    let write = |edit: SettingsEdit| state.write_settings(&operator, &edit).expect("write");
    let read = || state.machine_settings().expect("settings");

    let repo = SettingsEdit::GrantRepository {
        repo_key: "repo-a".into(),
        record: trust_record(),
    };
    assert!(write(repo.clone()).written);
    assert!(read().trust_repos.contains_key("repo-a"));
    assert!(!write(repo).written, "a repository trusted once stays once");
    let exact = SettingsEdit::GrantTrust {
        key: "key-a".into(),
        record: trust_record(),
    };
    assert!(write(exact.clone()).written);
    assert!(read().trust.contains_key("key-a"));
    assert!(!write(exact).written);

    let grant = greenlift_policy::policy::AutoPromote {
        granted_at: "2026-11-25T00:00:00Z".into(),
        by: "conformance".into(),
        source: "install".into(),
    };
    let off = greenlift_policy::policy::AutoPromoteOff {
        at: "2026-11-25T01:00:00Z".into(),
        by: "conformance".into(),
        source: "plugin-ask".into(),
    };
    let when_absent = SettingsEdit::SetAutoPromote {
        grant: grant.clone(),
        when: SettingsWhen::IfAbsent,
    };
    assert!(write(when_absent.clone()).written);
    assert_eq!(read().learning.auto_promote, Some(grant));
    assert!(!write(when_absent.clone()).written, "a grant is left alone");
    let turned_off = write(SettingsEdit::AutoPromoteOff(off.clone()));
    assert!(turned_off.removed, "{turned_off:?}");
    assert_eq!(read().learning.auto_promote, None);
    assert_eq!(read().learning.off, Some(off.clone()));
    assert!(
        !write(when_absent).written,
        "promotion turned off stays off"
    );
    assert!(!write(SettingsEdit::AutoPromoteOff(off)).removed);

    let envelope = routing_envelope();
    let routing_off = greenlift_policy::policy::RoutingOff {
        at: "2026-11-25T01:00:00Z".into(),
        by: "conformance".into(),
        source: "plugin-ask".into(),
    };
    let when_absent = SettingsEdit::SetRoutingEnvelope {
        envelope: envelope.clone(),
        when: SettingsWhen::IfAbsent,
    };
    assert!(write(when_absent.clone()).written);
    assert_eq!(read().session_routing.envelope, Some(envelope.clone()));
    assert!(
        !write(when_absent.clone()).written,
        "an envelope is left alone"
    );
    assert!(write(SettingsEdit::RoutingOff(routing_off.clone())).removed);
    assert_eq!(read().session_routing.envelope, None);
    assert_eq!(read().session_routing.off, Some(routing_off));
    assert!(!write(when_absent).written, "routing turned off stays off");
    assert!(
        write(SettingsEdit::SetRoutingEnvelope {
            envelope: envelope.clone(),
            when: SettingsWhen::Always,
        })
        .written,
        "an explicit envelope replaces the tombstone"
    );
    assert_eq!(read().session_routing.off, None);
    assert_eq!(read().session_routing.envelope, Some(envelope));
}

#[cfg(test)]
mod tests {
    use super::super::types::{
        IntentAnswer, Mode, Pointer, PublishReceipt, Reservation, SettingsWrite, Settlement, Swap,
    };
    use super::super::{LeaseToken, LocalState, Selection, TicketAnswer, TicketRequest};
    use super::*;

    #[test]
    fn local_state_conforms_on_settings_writes() {
        run_settings_writes(|path| super::super::LocalState::at(path.to_path_buf()));
    }

    #[test]
    fn the_fake_conforms_on_settings_writes() {
        run_settings_writes(|_| super::super::fake::FakeState::new());
    }

    /// A stub that overrides nothing it need not, so it keeps the default
    /// `holds()`.
    struct Stub(LocalState);
    impl SharedState for Stub {
        fn selection(&self) -> Selection {
            self.0.selection()
        }
        fn machine_settings(
            &self,
        ) -> Result<greenlift_policy::policy::MachineSettings, SharedStateError> {
            self.0.machine_settings()
        }
        fn write_settings(
            &self,
            writer: &Principal,
            edit: &SettingsEdit,
        ) -> Result<SettingsWrite, SharedStateError> {
            self.0.write_settings(writer, edit)
        }
        fn daily_spent(&self, d: &str) -> Result<Option<MicroUsd>, SharedStateError> {
            self.0.daily_spent(d)
        }
        fn spent_between(&self, f: &str, t: &str) -> Result<Option<MicroUsd>, SharedStateError> {
            self.0.spent_between(f, t)
        }
        fn slice(&self) -> Result<Slice, SharedStateError> {
            self.0.slice()
        }
        fn reserve_spend(
            &self,
            seat: &LeaseToken,
            amount: MicroUsd,
        ) -> Result<Reservation, SharedStateError> {
            self.0.reserve_spend(seat, amount)
        }
        fn settle_spend(
            &self,
            r: &Reservation,
            actual: MicroUsd,
        ) -> Result<Settlement, SharedStateError> {
            self.0.settle_spend(r, actual)
        }
        fn acquire_seat(&self, h: &Principal, d: &str) -> Result<LeaseToken, SharedStateError> {
            self.0.acquire_seat(h, d)
        }
        fn renew_seat(&self, l: &LeaseToken) -> Result<LeaseToken, SharedStateError> {
            self.0.renew_seat(l)
        }
        fn release_seat(&self, l: &LeaseToken) -> Result<(), SharedStateError> {
            self.0.release_seat(l)
        }
        fn claim_ticket(&self, r: &TicketRequest) -> Result<TicketAnswer, SharedStateError> {
            self.0.claim_ticket(r)
        }
        fn grant_ticket(&self, r: &TicketRequest) -> Result<LeaseToken, SharedStateError> {
            self.0.grant_ticket(r)
        }
        fn release_ticket(&self, l: &LeaseToken) -> Result<(), SharedStateError> {
            self.0.release_ticket(l)
        }
        fn renew_tickets(&self, h: &Principal) -> Result<(), SharedStateError> {
            self.0.renew_tickets(h)
        }
        fn release_tickets(&self, h: &Principal) -> Result<(), SharedStateError> {
            self.0.release_tickets(h)
        }
        fn claim_intent(
            &self,
            i: &str,
            r: &RunId,
            p: Option<&RunId>,
        ) -> Result<IntentAnswer, SharedStateError> {
            self.0.claim_intent(i, r, p)
        }
        fn release_intent(&self, i: &str, r: &RunId) -> Result<(), SharedStateError> {
            self.0.release_intent(i, r)
        }
        fn answer_decision(&self, r: &RunId) -> Result<DecisionGrant, SharedStateError> {
            self.0.answer_decision(r)
        }
        fn release_decision(&self, r: &RunId) -> Result<(), SharedStateError> {
            self.0.release_decision(r)
        }
        fn registry_pointer(&self) -> Result<Pointer, SharedStateError> {
            self.0.registry_pointer()
        }
        fn swap_registry_pointer(
            &self,
            e: Option<&str>,
            t: Option<&str>,
        ) -> Result<Swap, SharedStateError> {
            self.0.swap_registry_pointer(e, t)
        }
        fn announce_schema(&self, n: &str, v: u64) -> Result<(), SharedStateError> {
            self.0.announce_schema(n, v)
        }
        fn publish(&self, rows: &[PublishRow]) -> Result<PublishReceipt, SharedStateError> {
            self.0.publish(rows)
        }
        fn queued(&self) -> Result<u64, SharedStateError> {
            self.0.queued()
        }
        fn mode(&self) -> Mode {
            self.0.mode()
        }
        fn resume(
            &self,
            lease: &super::super::LeaseToken,
        ) -> Result<super::super::Shared<super::super::LeaseToken>, SharedStateError> {
            self.0.resume(lease)
        }
        fn claim_event(
            &self,
            request: &super::super::EventRequest,
        ) -> Result<super::super::TicketAnswer, SharedStateError> {
            self.0.claim_event(request)
        }
        fn write_fleet_row(
            &self,
            lease: &super::super::LeaseToken,
            record: &super::super::FleetRecord,
        ) -> Result<super::super::Shared<()>, SharedStateError> {
            self.0.write_fleet_row(lease, record)
        }
        fn fleet_rows(
            &self,
            repo_key: &str,
            slug: &str,
        ) -> Result<super::super::Shared<super::super::FleetRows>, SharedStateError> {
            self.0.fleet_rows(repo_key, slug)
        }
        fn beat_node(
            &self,
            beat: &super::super::NodeBeat,
        ) -> Result<super::super::Shared<()>, SharedStateError> {
            self.0.beat_node(beat)
        }
        fn fleet_nodes(
            &self,
        ) -> Result<super::super::Shared<super::super::FleetNodes>, SharedStateError> {
            self.0.fleet_nodes()
        }
        fn record_day_spend(
            &self,
            node: &str,
            day: &super::super::UtcDay,
            spent: greenlift_core::money::MicroUsd,
        ) -> Result<super::super::Shared<greenlift_core::money::MicroUsd>, SharedStateError>
        {
            self.0.record_day_spend(node, day, spent)
        }
        fn fleet_day_spend(
            &self,
            day: &super::super::UtcDay,
        ) -> Result<super::super::Shared<Vec<super::super::NodeSpend>>, SharedStateError> {
            self.0.fleet_day_spend(day)
        }
        fn fleet_control(
            &self,
        ) -> Result<super::super::Shared<super::super::FleetControl>, SharedStateError> {
            self.0.fleet_control()
        }
        fn swap_fleet_control(
            &self,
            expected: u64,
            settings: &super::super::ControlSettings,
        ) -> Result<super::super::Shared<u64>, SharedStateError> {
            self.0.swap_fleet_control(expected, settings)
        }
    }

    /// The default `holds()` refuses with the named reason.
    #[test]
    fn the_default_holds_refuses_as_unsupported() {
        match Stub(LocalState::new()).holds() {
            Err(SharedStateError::Refused { reason }) => {
                assert_eq!(reason, super::super::HOLDS_UNSUPPORTED)
            }
            other => panic!("expected the unsupported refusal, got {other:?}"),
        }
    }

    #[test]
    fn the_fake_lists_decision_grants() {
        let fake = super::super::fake::FakeState::new();
        let fixture = Fixture::new("lists-decisions");
        a_primary_lists_decision_grants(&fake, &fixture, &|secs| fake.advance(secs));
    }

    /// The check is not satisfied by listing nothing: `LocalState` grants and
    /// lists no grant.
    #[test]
    #[should_panic(expected = "a granted decision is listed")]
    fn the_decision_list_check_fails_an_implementation_that_lists_none() {
        let fixture = Fixture::new("lists-no-decision");
        a_primary_lists_decision_grants(&super::super::LocalState::new(), &fixture, &|_| {});
    }

    #[test]
    fn a_primary_that_cannot_list_holds_passes_the_decision_list_check() {
        let fixture = Fixture::new("unsupported-decisions");
        a_primary_lists_decision_grants(&Stub(LocalState::new()), &fixture, &|_| {});
    }

    /// The early return on `HOLDS_UNSUPPORTED` above is for an external
    /// implementation that has not implemented `holds()` yet; the in-tree
    /// ones must list, or the holds cases would pass without listing.
    #[test]
    fn in_tree_implementations_list_holds() {
        assert!(super::super::LocalState::new().holds().is_ok());
        assert!(super::super::fake::FakeState::new().holds().is_ok());
    }

    #[test]
    fn local_state_conforms() {
        run_all(super::super::LocalState::new);
    }

    #[test]
    fn the_fake_conforms() {
        run_all(super::super::fake::FakeState::new);
    }

    #[test]
    fn the_fake_conforms_with_its_clock() {
        run_all_with_clock(
            super::super::fake::FakeState::new,
            |state: &super::super::fake::FakeState, secs| state.advance(secs),
        );
    }

    /// The check is not satisfied by holding nothing: `LocalState` grants
    /// every ask, so the second ask is not `HeldElsewhere`.
    #[test]
    #[should_panic(expected = "a held grant is exclusive")]
    fn the_lapse_check_fails_an_implementation_that_never_holds() {
        let fixture = Fixture::new("never-holds");
        a_decision_grant_lapses(&super::super::LocalState::new(), &fixture, &|_| {});
    }

    /// Nor by lapsing early: a clock that runs twice as fast ends the grant
    /// before its TTL.
    #[test]
    #[should_panic(expected = "held until")]
    fn the_lapse_check_fails_a_grant_that_lapses_early() {
        let fixture = Fixture::new("lapses-early");
        let fake = super::super::fake::FakeState::new();
        a_decision_grant_lapses(&fake, &fixture, &|secs| fake.advance(secs * 2));
    }

    /// Nor by holding forever: a clock that does not move never lapses.
    #[test]
    #[should_panic(expected = "lapses after")]
    fn the_lapse_check_fails_a_grant_that_never_lapses() {
        let fixture = Fixture::new("never-lapses");
        let fake = super::super::fake::FakeState::new();
        a_decision_grant_lapses(&fake, &fixture, &|_| {});
    }

    /// Two swaps racing from the same expectation: exactly one lands. Each
    /// thread opens its own lock file description, as two processes would.
    #[test]
    fn concurrent_local_swaps_land_exactly_once() {
        let dir = greenlift_core::test_support::temp_dir("conf-race");
        let registry_dir = dir.join("registry");
        let registry = Registry::open(&registry_dir).expect("registry");
        for id in ["art-x", "art-y"] {
            registry
                .store(&artifact(id, Some(evaluation(id, true))))
                .expect("store");
        }
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let handles: Vec<_> = ["art-x", "art-y"]
            .into_iter()
            .map(|id| {
                let registry_dir = registry_dir.clone();
                let barrier = std::sync::Arc::clone(&barrier);
                std::thread::spawn(move || {
                    // Its own registry handle and its own lock file
                    // description, as a second process would have.
                    let registry = Registry::open(&registry_dir).expect("registry");
                    let evaluated = registry.evaluated(id).expect("evidence");
                    barrier.wait();
                    node::swap_registry_pointer(
                        &super::super::LocalState::new(),
                        &registry,
                        None,
                        &evaluated,
                    )
                })
            })
            .collect();
        let results: Vec<_> = handles
            .into_iter()
            .map(|handle| handle.join().expect("thread"))
            .collect();
        let landed = results.iter().filter(|r| r.is_ok()).count();
        let conflicts = results
            .iter()
            .filter(|r| {
                matches!(
                    r,
                    Err(NodeError::Shared(SharedStateError::CasConflict { .. }))
                )
            })
            .count();
        assert_eq!((landed, conflicts), (1, 1), "{results:?}");
    }
}
