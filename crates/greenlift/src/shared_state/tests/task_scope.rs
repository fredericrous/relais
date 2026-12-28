//! Under a task grant every hold is `task:<scope>`, and the ticket hold is
//! never given back.

use std::collections::BTreeSet;
use std::sync::Arc;

use greenlift_core::money::MicroUsd;
use greenlift_core::test_support::{temp_dir, TempDir};
use greenlift_programme::programme::claim::{ClaimKey, Contest, Store, Taken};

use crate::shared_state::fake::FakeState;
use crate::shared_state::node::{self, TicketGrant};
use crate::shared_state::tick::{self, Release, Renewal, RowChange, TicketRef};
use crate::shared_state::{
    Launched, Principal, Shared, SharedState, SharedStateError, TicketClaim,
};

const SCOPE: &str = "scope-7f3a9c21-long";

struct Task {
    fake: FakeState,
    state: Arc<dyn SharedState>,
    store: Store,
    key: ClaimKey,
    now: i64,
    _dir: TempDir,
}

impl Task {
    fn new(test: &str) -> Self {
        let dir = temp_dir(&format!("task-scope-{test}"));
        let fake = FakeState::new();
        fake.set_task_scope(Some(SCOPE));
        Self {
            state: Arc::new(fake.clone()),
            fake,
            store: Store::in_state_dir(&dir),
            key: ClaimKey {
                repo_key: "rk".into(),
                slug: "programme".into(),
            },
            now: greenlift_programme::programme::claim::now_unix(),
            _dir: dir,
        }
    }

    fn claim(&self, session: &str) -> TicketGrant {
        self.try_claim(session).expect("claimed")
    }

    fn try_claim(&self, session: &str) -> Result<TicketGrant, node::NodeError> {
        let holder = Principal::operator(session);
        let closed = BTreeSet::new();
        node::claim_ticket(
            &*self.state,
            &self.store,
            &TicketClaim {
                key: &self.key,
                shared_key: Some("rk"),
                node: "node-a",
                closed: &closed,
                id: "t1",
                holder: &holder,
                repo_display: "/r",
                contest: Contest::Refuse,
                now: self.now,
            },
        )
    }

    fn ticket(&self) -> TicketRef {
        TicketRef {
            repo_key: "rk".into(),
            slug: "programme".into(),
            id: "t1".into(),
        }
    }

    /// Who holds the ticket on the primary.
    fn holder(&self) -> Option<Principal> {
        let resource = self.ticket().resource();
        self.fake
            .holds()
            .expect("holds")
            .holds
            .into_iter()
            .find(|hold| hold.resource == resource)
            .map(|hold| hold.holder)
    }

    fn named_session(&self) -> Option<String> {
        match tick::read_row(&*self.state, &self.ticket()).expect("row") {
            Shared::Shared(row) => row?.written?.record.session,
            Shared::NodeDecides => None,
        }
    }

    fn renew(&self, session: &str) -> Renewal {
        let ticket = self.ticket();
        tick::renew(&*self.state, &ticket, "node-a", session, Launched::Tick).expect("renewed")
    }

    fn release(&self, session: &str, change: RowChange) -> Release {
        tick::release(&*self.state, &self.ticket(), "node-a", session, change).expect("release")
    }
}

fn task() -> Option<Principal> {
    Some(Principal::task(SCOPE))
}

#[test]
fn claim_renew_and_seats_are_held_as_the_task() {
    let at = Task::new("holders");
    let grant = at.claim("s1");
    assert_eq!(grant.lease.map(|lease| lease.holder), task());
    assert_eq!(at.holder(), task());
    at.renew("s1");
    assert_eq!(at.renew("s1"), Renewal::Renewed);
    assert_eq!(at.holder(), task());
    node::refresh_session(&at.state, &at.store, "s1", at.now + 1, None)
        .shared
        .expect("renewed as the task");

    let seat = node::seat_principal(&*at.state, Some("mac-1".into()));
    assert_eq!(seat, task());
    node::book_unmanaged_spend(
        &*at.state,
        &seat.expect("a holder"),
        "d1",
        MicroUsd::from_micros(120),
    )
    .expect("booked");
}

#[test]
fn session_end_leaves_the_ticket_held() {
    let at = Task::new("end");
    at.claim("s1");
    let pass = node::end_session(&at.state, &at.store, "s1", at.now + 1, None);
    pass.shared.expect("nothing to give back");
    pass.local.expect("claim files");
    let records = at.store.records(&at.key).expect("records");
    assert!(!records.contains_key("t1"), "{records:?}");
    assert_eq!(at.holder(), task());
}

#[test]
fn a_release_clears_the_row_and_keeps_the_hold() {
    let at = Task::new("release");
    // No claim file names the session: the hold and the row are all there is.
    at.renew("s1");
    assert_eq!(at.named_session().as_deref(), Some("s1"));
    assert_eq!(at.release("s1", RowChange::ClearSession), Release::Released);
    assert_eq!(at.named_session(), None);
    assert_eq!(at.holder(), task());
}

#[test]
fn a_claim_the_claim_file_refuses_keeps_the_hold() {
    let at = Task::new("refused");
    at.claim("s1");
    let second = at.claim("s2");
    assert!(matches!(second.taken, Taken::Refused { .. }), "{second:?}");
    assert_eq!(at.holder(), task());
}

#[test]
fn a_hand_over_and_its_withdrawal_keep_the_hold() {
    let at = Task::new("hand-over");
    at.claim("driver");
    let abandon = tick::Abandon::default();
    let handed = tick::hand_over(
        &*at.state,
        &tick::HandOver {
            ticket: &at.ticket(),
            node: "node-a",
            driver: "driver",
            session: "fresh",
            launched: Launched::Tick,
            abandon: &abandon,
        },
    )
    .expect("handed over");
    assert!(matches!(handed, tick::Handed::Written(_)), "{handed:?}");
    assert_eq!(at.holder(), task());
    tick::withdraw(&*at.state, &at.ticket(), "fresh").expect("withdrawn");
    assert_eq!(at.named_session(), None);
    assert_eq!(at.holder(), task());
}

#[test]
fn a_forbidden_refusal_names_the_holder_sent_and_the_scope() {
    let fake = FakeState::new();
    let line = |holder: &Principal| {
        let refused = Err::<(), _>(SharedStateError::Refused {
            reason: "Forbidden".into(),
        });
        node::name_forbidden_holder(&fake, holder, refused)
            .expect_err("refused")
            .to_string()
    };
    let unset = line(&Principal::operator("s1"));
    assert!(unset.contains("operator:s1"), "{unset}");
    assert!(unset.contains("GREENLIFT_TASK_SCOPE=unset"), "{unset}");
    fake.set_task_scope(Some(SCOPE));
    let set = line(&Principal::task(SCOPE));
    assert!(set.contains(&format!("task:{SCOPE}")), "{set}");
    assert!(set.contains("grant's scope"), "{set}");
}

#[test]
fn a_claim_refused_as_forbidden_says_who_asked() {
    let at = Task::new("refused");
    at.fake.refuse_claims("Forbidden");
    let Err(refused) = at.try_claim("s1") else {
        panic!("refused");
    };
    let refusal = refused.to_string();
    assert!(refusal.contains(&format!("task:{SCOPE}")), "{refusal}");
    assert!(refusal.contains("GREENLIFT_TASK_SCOPE"), "{refusal}");
}

#[test]
fn a_task_is_named_whole_and_a_session_cut_short() {
    assert_eq!(Principal::task(SCOPE).label(), format!("task:{SCOPE}"));
    assert_eq!(Principal::operator("0123456789").label(), "01234567");
}
