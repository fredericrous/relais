//! An in-memory [`SharedState`] with an external primary's semantics
//! (an-t10, an-t11): leases that expire on its own clock, a bounded spend
//! slice, a degraded mode in which claims fail closed and publish rows
//! queue, and compare-and-set claims and registry pointer. It is not shaped
//! after [`super::LocalState`]: the conformance suite runs both, so a
//! property that holds for one only would show.
//!
//! It is the shared half only, as the trait is: the node-local writes (the
//! ledger's decision and intent rows, the claim files, the registry's
//! pointer files) are [`super::node`]'s, on the caller's handles.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use super::fake_fleet::FleetStore;
use super::fleet::{
    ControlSettings, EventRequest, FleetControl, FleetNodes, FleetRecord, FleetRows, NodeBeat,
    NodeSpend, Shared, UtcDay,
};
use super::types::{
    DecisionGrant, Hold, Holds, IntentAnswer, LeaseToken, Mode, Pointer, Principal, PublishReceipt,
    PublishRow, Reservation, ResourceId, SettingsEdit, SettingsWhen, SettingsWrite, Settlement,
    Slice, Swap, TicketAnswer, TicketRequest, DECISION_GRANT_TTL_SECS,
};
use super::{Selection, SharedState, SharedStateError};
use greenlift_core::ids::RunId;
use greenlift_core::money::MicroUsd;
use greenlift_policy::policy::MachineSettings;

/// A fresh machine's settings: the schema line and nothing else.
fn bare_settings() -> String {
    format!(
        "schema_version = {}\n",
        greenlift_policy::policy::MACHINE_SCHEMA_VERSION
    )
}

/// A seat lease's time to live (an-t11's first value).
pub const SEAT_TTL_SECS: i64 = 90;
/// A ticket claim's time to live for a pod (an-t11).
pub const TICKET_TTL_SECS: i64 = 30 * 60;

#[derive(Debug, Clone)]
pub(super) struct Row {
    /// `None` once released.
    pub(super) holder: Option<Principal>,
    /// Who had it last, kept through a release.
    last_holder: Option<Principal>,
    pub(super) epoch: u64,
    /// The epoch at which the holder last changed.
    pub(super) tenure_epoch: u64,
    pub(super) expires_at: i64,
    claimed_at: i64,
}

/// What a test runs between two calls of one caller.
struct Interposed(Box<dyn FnOnce(&FakeState) + Send>);

impl std::fmt::Debug for Interposed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Interposed")
    }
}

#[derive(Debug, Default)]
pub(super) struct Inner {
    pub(super) rows: HashMap<ResourceId, Row>,
    pub(super) fleet: FleetStore,
    /// Remaining slice, micro-USD.
    slice: i64,
    /// The global counter: what every settle booked.
    spent: i64,
    /// What each settle booked, by the unix second it was booked.
    booked: Vec<(i64, i64)>,
    settled: BTreeSet<String>,
    degraded: Option<String>,
    published: BTreeMap<(String, u64), PublishRow>,
    queue: Vec<PublishRow>,
    pointer: Option<String>,
    /// The shared settings as text; `None` is a fresh machine's bare file.
    settings: Option<String>,
    schema: BTreeMap<String, u64>,
    /// Successor intents: which run holds each.
    intents: HashMap<String, RunId>,
    /// Decision grants by run, with the time each was granted: a grant
    /// whose answer never landed lapses after [`DECISION_GRANT_TTL_SECS`].
    answered: HashMap<String, i64>,
    /// The task scope the process runs under (a test knob).
    task_scope: Option<String>,
    /// When set, every ticket claim is refused with this reason (a test knob).
    claims_refused: Option<String>,
    /// When set, every release is refused with this reason (a test knob).
    releases_fail: Option<String>,
    resumes_fail: Option<String>,
    /// Run once, after the next ticket release (a test knob).
    after_release: Option<Interposed>,
    /// Each run once, outside the lock (test knobs): before the next resume,
    /// ticket release, ticket claim and fleet write, and after the next
    /// fleet write.
    before_resume: Option<Interposed>,
    before_release: Option<Interposed>,
    before_claim: Option<Interposed>,
    before_fleet_write: Option<Interposed>,
    after_fleet_write: Option<Interposed>,
    /// When set, every settle is refused with this reason (a test knob).
    settles_refused: Option<String>,
    /// When set, every settle fails with a compare-and-set conflict: an
    /// answered failure that is neither an outage nor a refusal (a test knob).
    settles_conflict: Option<String>,
    /// When set, the grant's budget is spent (a test knob).
    grant_spent: bool,
    /// When set, the session-wide renew and release sleep this long first,
    /// as a primary that does not answer would (a test knob).
    slow: Option<std::time::Duration>,
    /// Run once, before the next control swap (a test knob).
    swap_hook: Option<Hook>,
    /// Run once, after the next control read is answered and before its
    /// caller hears it (a test knob).
    read_hook: Option<Hook>,
    /// The next control swap lands and its answer is lost (a test knob).
    swap_answer_lost: bool,
}

struct Hook(Box<dyn FnOnce() + Send>);

impl std::fmt::Debug for Hook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Hook")
    }
}

/// The in-memory primary and its client in one.
#[derive(Debug, Clone)]
pub struct FakeState {
    inner: Arc<Mutex<Inner>>,
    clock: Arc<AtomicI64>,
}

impl Default for FakeState {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeState {
    /// A fresh primary at a fixed time, with a 5 USD slice.
    pub fn new() -> Self {
        let inner = Inner {
            slice: 5_000_000,
            ..Inner::default()
        };
        Self {
            inner: Arc::new(Mutex::new(inner)),
            clock: Arc::new(AtomicI64::new(1_800_000_000)),
        }
    }

    /// Move the primary's clock forward.
    pub fn advance(&self, secs: i64) {
        self.clock.fetch_add(secs, Ordering::SeqCst);
    }

    /// Lose (`Some(reason)`) or regain (`None`) the primary. Regaining it
    /// replays the queue, oldest first.
    pub fn set_degraded(&self, reason: Option<&str>) {
        let mut inner = self.lock();
        inner.degraded = reason.map(str::to_string);
        if inner.degraded.is_none() {
            let queue = std::mem::take(&mut inner.queue);
            for row in queue {
                inner
                    .published
                    .entry((row.node.clone(), row.seq))
                    .or_insert(row);
            }
        }
    }

    /// Run under the task scope (`Some`), or under none. The environment is
    /// never read.
    pub fn set_task_scope(&self, scope: Option<&str>) {
        self.lock().task_scope = scope.map(str::to_string);
    }

    /// Refuse (`Some(reason)`) or allow (`None`) every release from now on,
    /// so a test sees what a release that fails after a local refusal does.
    pub fn set_releases_fail(&self, reason: Option<&str>) {
        self.lock().releases_fail = reason.map(str::to_string);
    }

    /// Refuse (`Some(reason)`) or allow (`None`) every resume from now on,
    /// while the rows still read.
    pub fn set_resumes_fail(&self, reason: Option<&str>) {
        self.lock().resumes_fail = reason.map(str::to_string);
    }

    /// Refuse (`Some(reason)`) or allow (`None`) every settle from now on,
    /// as a primary that answers and refuses it would (the trait never
    /// refuses one for a stale seat), so a test sees what the caller does
    /// with a refusal that is not an outage.
    pub fn set_settles_refused(&self, reason: Option<&str>) {
        self.lock().settles_refused = reason.map(str::to_string);
    }

    /// Fail every settle with a conflict on `expected` (`Some`), or allow
    /// them again (`None`): an answered failure that is neither an outage
    /// nor a refusal.
    pub fn set_settles_conflict(&self, expected: Option<&str>) {
        self.lock().settles_conflict = expected.map(str::to_string);
    }

    /// Spend the grant: from now on every reserve is refused with nothing
    /// left, except a zero one on a `settle:` seat, as the primary answers.
    /// Settles are never refused.
    pub fn spend_grant(&self) {
        self.lock().grant_spent = true;
    }

    /// Run `between` once, right after the next ticket release succeeds, so
    /// a test puts another node's work between two calls of one caller.
    pub fn after_next_release(&self, between: impl FnOnce(&FakeState) + Send + 'static) {
        self.lock().after_release = Some(Interposed(Box::new(between)));
    }

    /// Run `hook` once, before the next resume is judged.
    pub fn before_next_resume(&self, hook: impl FnOnce(&FakeState) + Send + 'static) {
        self.lock().before_resume = Some(Interposed(Box::new(hook)));
    }

    /// Run `hook` once, before the next ticket release is judged.
    pub fn before_next_release(&self, hook: impl FnOnce(&FakeState) + Send + 'static) {
        self.lock().before_release = Some(Interposed(Box::new(hook)));
    }

    /// Refuse every ticket claim with `reason`.
    pub fn refuse_claims(&self, reason: &str) {
        self.lock().claims_refused = Some(reason.to_string());
    }

    /// Run `hook` once, before the next ticket claim is judged.
    pub fn before_next_claim(&self, hook: impl FnOnce(&FakeState) + Send + 'static) {
        self.lock().before_claim = Some(Interposed(Box::new(hook)));
    }

    /// Run `hook` once, before the next fleet write is judged.
    pub fn before_next_fleet_write(&self, hook: impl FnOnce(&FakeState) + Send + 'static) {
        self.lock().before_fleet_write = Some(Interposed(Box::new(hook)));
    }

    /// Run `hook` once, after the next fleet write and before its caller
    /// hears the answer.
    pub fn after_next_fleet_write(&self, hook: impl FnOnce(&FakeState) + Send + 'static) {
        self.lock().after_fleet_write = Some(Interposed(Box::new(hook)));
    }

    /// Run the hook `take` removes, with the lock let go.
    fn interpose(&self, take: impl FnOnce(&mut Inner) -> Option<Interposed>) {
        // Taken out first: the hook calls back into the fake.
        let hook = take(&mut self.lock());
        if let Some(Interposed(hook)) = hook {
            hook(self);
        }
    }

    /// Make the session-wide renew and release, `holds()`, and the fleet's
    /// control and day-spend calls take `delay` (`None`: answer at once), so
    /// a test sees what a caller with a deadline does.
    pub fn set_slow(&self, delay: Option<std::time::Duration>) {
        self.lock().slow = delay;
    }

    /// Run `hook` once, before the next control swap is judged, so a test
    /// lands something between a caller's read and its swap.
    pub fn before_next_swap(&self, hook: impl FnOnce() + Send + 'static) {
        self.lock().swap_hook = Some(Hook(Box::new(hook)));
    }

    /// Run `hook` once, after the next control read has its answer and before
    /// the caller hears it, so a test lands something behind a read.
    pub fn after_next_control_read(&self, hook: impl FnOnce() + Send + 'static) {
        self.lock().read_hook = Some(Hook(Box::new(hook)));
    }

    /// The next control swap that lands answers
    /// [`SharedStateError::Unreachable`], as a lost answer would.
    pub fn lose_next_swap_answer(&self) {
        self.lock().swap_answer_lost = true;
    }

    fn wait_if_slow(&self) {
        let delay = self.lock().slow;
        if let Some(delay) = delay {
            std::thread::sleep(delay);
        }
    }

    /// The run holding `intent_id`, if any.
    pub fn intent_holder(&self, intent_id: &str) -> Option<RunId> {
        self.lock().intents.get(intent_id).cloned()
    }

    /// Rows the sink holds.
    pub fn published_count(&self) -> usize {
        self.lock().published.len()
    }

    /// Set the global counter, as if other nodes had settled that much
    /// (a test knob: nothing in the runner feeds it until an-t17).
    pub fn set_spent(&self, amount: MicroUsd) {
        let at = self.now();
        let mut inner = self.lock();
        inner.spent = amount.to_micros();
        inner.booked = vec![(at, amount.to_micros())];
    }

    /// What every settle booked against the global counter.
    pub fn spent(&self) -> MicroUsd {
        MicroUsd::from_micros(self.lock().spent)
    }

    pub(super) fn now(&self) -> i64 {
        self.clock.load(Ordering::SeqCst)
    }

    fn settings_text(&self) -> String {
        self.lock().settings.clone().unwrap_or_else(bare_settings)
    }

    pub(super) fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Online, and releases are not refused by the test knob.
    fn may_release(&self) -> Result<(), SharedStateError> {
        self.online()?;
        match &self.lock().releases_fail {
            Some(reason) => Err(SharedStateError::Refused {
                reason: reason.clone(),
            }),
            None => Ok(()),
        }
    }

    pub(super) fn online(&self) -> Result<(), SharedStateError> {
        match &self.lock().degraded {
            Some(reason) => Err(SharedStateError::Unreachable {
                detail: reason.clone(),
            }),
            None => Ok(()),
        }
    }

    /// Take `resource` for `holder`: refused while another holder's row is
    /// live; else the epoch bumps.
    fn acquire(
        &self,
        resource: ResourceId,
        holder: &Principal,
        ttl: i64,
    ) -> Result<LeaseToken, SharedStateError> {
        match self.try_acquire(resource.clone(), holder, ttl)? {
            Ok(lease) => Ok(lease),
            Err(_held) => Err(SharedStateError::ClaimLost { resource }),
        }
    }

    /// [`Self::acquire`], answering the live holder and its age when
    /// refused, read under the same lock as the refusal.
    pub(super) fn try_acquire(
        &self,
        resource: ResourceId,
        holder: &Principal,
        ttl: i64,
    ) -> Result<Result<LeaseToken, (Principal, u64)>, SharedStateError> {
        self.online()?;
        let now = self.now();
        let mut inner = self.lock();
        let row = inner.rows.entry(resource.clone()).or_insert(Row {
            holder: None,
            last_holder: None,
            epoch: 0,
            tenure_epoch: 0,
            expires_at: 0,
            claimed_at: now,
        });
        if let Some(current) = &row.holder {
            if current != holder && row.expires_at > now {
                return Ok(Err((current.clone(), (now - row.claimed_at).max(0) as u64)));
            }
        }
        if row.holder.as_ref() != Some(holder) || row.expires_at <= now {
            row.claimed_at = now;
        }
        row.epoch += 1;
        if row.last_holder.as_ref() != Some(holder) {
            row.tenure_epoch = row.epoch;
            row.last_holder = Some(holder.clone());
        }
        row.holder = Some(holder.clone());
        row.expires_at = now + ttl;
        Ok(Ok(LeaseToken {
            resource,
            holder: holder.clone(),
            epoch: row.epoch,
            expires_at: Some(row.expires_at),
        }))
    }

    fn fence(&self, lease: &LeaseToken) -> Result<(), SharedStateError> {
        let now = self.now();
        self.lock().fence(lease, now)
    }
}

impl Inner {
    /// Whether `lease` is the current, live hold of its resource at `now`.
    pub(super) fn fence(&self, lease: &LeaseToken, now: i64) -> Result<(), SharedStateError> {
        match self.rows.get(&lease.resource) {
            Some(row)
                if row.epoch == lease.epoch
                    && row.holder.as_ref() == Some(&lease.holder)
                    && row.expires_at > now =>
            {
                Ok(())
            }
            _ => Err(SharedStateError::LeaseLost {
                resource: lease.resource.clone(),
                epoch: lease.epoch,
            }),
        }
    }
}

impl SharedState for FakeState {
    fn selection(&self) -> Selection {
        Selection::External
    }

    fn task_scope(&self) -> Option<String> {
        self.lock().task_scope.clone()
    }

    fn machine_settings(&self) -> Result<MachineSettings, SharedStateError> {
        let text = self.settings_text();
        MachineSettings::from_toml_str(&text).map_err(|cause| SharedStateError::Refused {
            reason: cause.to_string(),
        })
    }

    fn write_settings(
        &self,
        writer: &Principal,
        edit: &SettingsEdit,
    ) -> Result<SettingsWrite, SharedStateError> {
        super::local::require_operator(writer)?;
        // A failed edit is the local writer's `SettingsWrite`, as on
        // `LocalState`; `Refused` stays for a writer that is not an operator.
        let refused = |reason: String| SharedStateError::SettingsWrite {
            cause: reason.into(),
        };
        // One lock across read, edit and store: two writers both land.
        let mut inner = self.lock();
        let text = inner.settings.clone().unwrap_or_else(bare_settings);
        let current = MachineSettings::from_toml_str(&text).map_err(|e| refused(e.to_string()))?;
        let (edited, removed) = match edit {
            SettingsEdit::GrantTrust { key, record } => (
                (!current.trust.contains_key(key))
                    .then(|| greenlift_routing::trust::add_grant_to(&text, "trust", key, record)),
                false,
            ),
            SettingsEdit::GrantRepository { repo_key, record } => (
                (!current.trust_repos.contains_key(repo_key)).then(|| {
                    greenlift_routing::trust::add_grant_to(&text, "trust_repos", repo_key, record)
                }),
                false,
            ),
            SettingsEdit::SetAutoPromote { grant, when } => (
                (*when == SettingsWhen::Always
                    || (current.learning.auto_promote.is_none() && current.learning.off.is_none()))
                .then(|| greenlift_routing::learn::envelope::set_auto_promote(&text, grant)),
                false,
            ),
            SettingsEdit::AutoPromoteOff(off) => (
                Some(greenlift_routing::learn::envelope::set_off(&text, off)),
                current.learning.auto_promote.is_some(),
            ),
            SettingsEdit::SetRoutingEnvelope { envelope, when } => (
                (*when == SettingsWhen::Always
                    || (current.session_routing.envelope.is_none()
                        && current.session_routing.off.is_none()))
                .then(|| greenlift_routing::router::set_envelope(&text, envelope)),
                false,
            ),
            SettingsEdit::RoutingOff(off) => (
                Some(greenlift_routing::router::set_off(&text, off)),
                current.session_routing.envelope.is_some(),
            ),
        };
        let written = match edited {
            None => false,
            Some(edited_text) => {
                let edited = edited_text.map_err(|e| refused(e.to_string()))?;
                MachineSettings::from_toml_str(&edited).map_err(|e| refused(e.to_string()))?;
                inner.settings = Some(edited);
                true
            }
        };
        Ok(SettingsWrite { written, removed })
    }

    fn daily_spent(&self, _day_start: &str) -> Result<Option<MicroUsd>, SharedStateError> {
        Ok(Some(self.spent()))
    }

    fn spent_between(&self, from: &str, to: &str) -> Result<Option<MicroUsd>, SharedStateError> {
        let range = super::range_bounds(from, to)?;
        let total: i64 = self
            .lock()
            .booked
            .iter()
            .filter(|(at, _)| range.contains(at))
            .map(|(_, micros)| micros)
            .sum();
        Ok(Some(MicroUsd::from_micros(total)))
    }

    fn slice(&self) -> Result<Slice, SharedStateError> {
        let now = self.now();
        Ok(Slice::Granted {
            remaining: MicroUsd::from_micros(self.lock().slice),
            valid_until: now - now.rem_euclid(86_400) + 86_400,
        })
    }

    fn reserve_spend(
        &self,
        seat: &LeaseToken,
        amount: MicroUsd,
    ) -> Result<Reservation, SharedStateError> {
        self.fence(seat)?;
        let mut inner = self.lock();
        let requested = amount.to_micros();
        if inner.grant_spent {
            let settling = matches!(
                &seat.resource,
                ResourceId::Seat { dispatch, .. } if dispatch.starts_with("settle:")
            );
            if requested != 0 || !settling {
                return Err(SharedStateError::SliceExhausted {
                    requested: amount,
                    remaining: MicroUsd::from_micros(0),
                });
            }
        } else if requested > inner.slice {
            return Err(SharedStateError::SliceExhausted {
                requested: amount,
                remaining: MicroUsd::from_micros(inner.slice),
            });
        }
        inner.slice -= requested;
        Ok(Reservation {
            id: format!("{}#{}", seat.resource, seat.epoch),
            seat: seat.clone(),
            amount,
        })
    }

    fn settle_spend(
        &self,
        reservation: &Reservation,
        actual: MicroUsd,
    ) -> Result<Settlement, SharedStateError> {
        if let Some(reason) = self.lock().settles_refused.clone() {
            return Err(SharedStateError::Refused { reason });
        }
        if let Some(expected) = self.lock().settles_conflict.clone() {
            return Err(SharedStateError::CasConflict {
                expected: Some(expected),
                found: None,
            });
        }
        let current = self.fence(&reservation.seat).is_ok();
        let now = self.now();
        let mut inner = self.lock();
        // Idempotent by reservation: a replayed settle books nothing twice.
        if inner.settled.insert(reservation.id.clone()) {
            inner.spent += actual.to_micros();
            inner.booked.push((now, actual.to_micros()));
            inner.slice += reservation.amount.to_micros() - actual.to_micros();
        }
        Ok(if current {
            Settlement::Booked
        } else {
            Settlement::TrueUp
        })
    }

    fn acquire_seat(
        &self,
        holder: &Principal,
        dispatch: &str,
    ) -> Result<LeaseToken, SharedStateError> {
        self.acquire(
            ResourceId::Seat {
                node: "fake".into(),
                dispatch: dispatch.into(),
            },
            holder,
            SEAT_TTL_SECS,
        )
    }

    fn renew_seat(&self, lease: &LeaseToken) -> Result<LeaseToken, SharedStateError> {
        self.online()?;
        self.fence(lease)?;
        let now = self.now();
        let mut inner = self.lock();
        let row = inner
            .rows
            .get_mut(&lease.resource)
            .expect("a fenced lease has a row");
        row.expires_at = now + SEAT_TTL_SECS;
        Ok(LeaseToken {
            expires_at: Some(row.expires_at),
            ..lease.clone()
        })
    }

    fn release_seat(&self, lease: &LeaseToken) -> Result<(), SharedStateError> {
        self.online()?;
        self.fence(lease)?;
        if let Some(row) = self.lock().rows.get_mut(&lease.resource) {
            row.holder = None;
            row.expires_at = 0;
        }
        Ok(())
    }

    fn claim_ticket(&self, request: &TicketRequest) -> Result<TicketAnswer, SharedStateError> {
        self.interpose(|inner| inner.before_claim.take());
        if let Some(reason) = self.lock().claims_refused.clone() {
            return Err(SharedStateError::Refused { reason });
        }
        Ok(
            match self.try_acquire(request.resource(), &request.holder, TICKET_TTL_SECS)? {
                Ok(lease) => TicketAnswer::Granted(lease),
                Err((holder, age_secs)) => TicketAnswer::Held { holder, age_secs },
            },
        )
    }

    fn renew_tickets(&self, holder: &Principal) -> Result<(), SharedStateError> {
        self.wait_if_slow();
        self.online()?;
        let now = self.now();
        for (resource, row) in self.lock().rows.iter_mut() {
            if matches!(resource, ResourceId::Ticket { .. })
                && row.holder.as_ref() == Some(holder)
                && row.expires_at > now
            {
                row.expires_at = now + TICKET_TTL_SECS;
            }
        }
        Ok(())
    }

    fn release_tickets(&self, holder: &Principal) -> Result<(), SharedStateError> {
        self.wait_if_slow();
        self.may_release()?;
        for (resource, row) in self.lock().rows.iter_mut() {
            if matches!(resource, ResourceId::Ticket { .. }) && row.holder.as_ref() == Some(holder)
            {
                row.holder = None;
                row.expires_at = 0;
            }
        }
        Ok(())
    }

    fn grant_ticket(&self, request: &TicketRequest) -> Result<LeaseToken, SharedStateError> {
        // A primary never answers `NodeDecides`, so nothing calls this; it
        // grants as a claim would.
        self.acquire(request.resource(), &request.holder, TICKET_TTL_SECS)
    }

    fn release_ticket(&self, lease: &LeaseToken) -> Result<(), SharedStateError> {
        self.interpose(|inner| inner.before_release.take());
        self.may_release()?;
        let now = self.now();
        {
            // One lock across the fence and the clear.
            let mut inner = self.lock();
            inner.fence(lease, now)?;
            if let Some(row) = inner.rows.get_mut(&lease.resource) {
                row.holder = None;
                row.expires_at = 0;
            }
        }
        self.interpose(|inner| inner.after_release.take());
        Ok(())
    }

    fn claim_intent(
        &self,
        intent_id: &str,
        run: &RunId,
        replacing: Option<&RunId>,
    ) -> Result<IntentAnswer, SharedStateError> {
        // Fails closed offline: two nodes must not both launch it (an-t10).
        self.online()?;
        let mut inner = self.lock();
        match inner.intents.get(intent_id) {
            Some(holder) if holder != run && Some(holder) != replacing => {
                Ok(IntentAnswer::HeldBy {
                    run: holder.clone(),
                })
            }
            _ => {
                inner.intents.insert(intent_id.to_string(), run.clone());
                Ok(IntentAnswer::Granted)
            }
        }
    }

    fn release_intent(&self, intent_id: &str, run: &RunId) -> Result<(), SharedStateError> {
        self.may_release()?;
        let mut inner = self.lock();
        if inner.intents.get(intent_id) == Some(run) {
            inner.intents.remove(intent_id);
        }
        Ok(())
    }

    fn answer_decision(&self, run: &RunId) -> Result<DecisionGrant, SharedStateError> {
        self.online()?;
        let now = self.now();
        let mut inner = self.lock();
        match inner.answered.get(run.as_str()) {
            Some(at) if now < at + DECISION_GRANT_TTL_SECS => Ok(DecisionGrant::HeldElsewhere),
            _ => {
                inner.answered.insert(run.to_string(), now);
                Ok(DecisionGrant::Granted)
            }
        }
    }

    fn release_decision(&self, run: &RunId) -> Result<(), SharedStateError> {
        self.may_release()?;
        self.lock().answered.remove(run.as_str());
        Ok(())
    }

    fn registry_pointer(&self) -> Result<Pointer, SharedStateError> {
        // A cached read is served offline (an-t10).
        Ok(Pointer::Shared(self.lock().pointer.clone()))
    }

    fn swap_registry_pointer(
        &self,
        expected: Option<&str>,
        to: Option<&str>,
    ) -> Result<Swap, SharedStateError> {
        self.online()?;
        let mut inner = self.lock();
        if inner.pointer.as_deref() != expected {
            return Err(SharedStateError::CasConflict {
                expected: expected.map(str::to_string),
                found: inner.pointer.clone(),
            });
        }
        inner.pointer = to.map(str::to_string);
        Ok(Swap::Swapped)
    }

    fn announce_schema(&self, node: &str, version: u64) -> Result<(), SharedStateError> {
        self.online()?;
        self.lock().schema.insert(node.to_string(), version);
        Ok(())
    }

    fn publish(&self, rows: &[PublishRow]) -> Result<PublishReceipt, SharedStateError> {
        let mut inner = self.lock();
        let mut receipt = PublishReceipt::default();
        for row in rows {
            let key = (row.node.clone(), row.seq);
            let known = inner.published.contains_key(&key)
                || inner
                    .queue
                    .iter()
                    .any(|queued| (queued.node.as_str(), queued.seq) == (key.0.as_str(), key.1));
            if known {
                receipt.duplicates += 1;
            } else if inner.degraded.is_some() {
                inner.queue.push(row.clone());
                receipt.queued += 1;
            } else {
                inner.published.insert(key, row.clone());
                receipt.accepted += 1;
            }
        }
        receipt.through_seq = rows.iter().map(|row| row.seq).max();
        Ok(receipt)
    }

    fn queued(&self) -> Result<u64, SharedStateError> {
        Ok(self.lock().queue.len() as u64)
    }

    fn mode(&self) -> Mode {
        match &self.lock().degraded {
            Some(reason) => Mode::Degraded {
                reason: reason.clone(),
            },
            None => Mode::Online,
        }
    }

    fn holds(&self) -> Result<Holds, SharedStateError> {
        self.wait_if_slow();
        self.online()?;
        let now = self.now();
        let inner = self.lock();
        let mut holds = Vec::new();
        for (resource, row) in &inner.rows {
            let Some(holder) = &row.holder else { continue };
            if row.expires_at <= now {
                continue;
            }
            let mut hold = Hold::new(resource.clone(), holder.clone())
                .with_epoch(row.epoch)
                .with_acquired_at(row.claimed_at)
                .with_expires_at(row.expires_at);
            if let ResourceId::Seat { node, .. } = resource {
                hold = hold.with_node(node.clone());
            }
            holds.push(hold);
        }
        for (intent_id, run) in &inner.intents {
            holds.push(Hold::new(
                ResourceId::Intent(intent_id.clone()),
                Principal::task(run.to_string()),
            ));
        }
        for (run, &granted_at) in &inner.answered {
            let lapses_at = granted_at + DECISION_GRANT_TTL_SECS;
            if lapses_at <= now {
                continue;
            }
            // The fake sees no credential: the holder is the run answered.
            holds.push(
                Hold::new(
                    ResourceId::Decision(RunId::from_stored(run.clone())),
                    Principal::task(run.clone()),
                )
                .with_acquired_at(granted_at)
                .with_expires_at(lapses_at),
            );
        }
        holds.sort_by_cached_key(|hold| hold.resource.to_string());
        Ok(Holds::new(holds, true))
    }

    fn resume(&self, lease: &LeaseToken) -> Result<Shared<LeaseToken>, SharedStateError> {
        self.interpose(|inner| inner.before_resume.take());
        if let Some(reason) = self.lock().resumes_fail.clone() {
            return Err(SharedStateError::Refused { reason });
        }
        self.resume_hold(lease)
    }

    fn claim_event(&self, request: &EventRequest) -> Result<TicketAnswer, SharedStateError> {
        self.claim_event_row(request)
    }

    fn write_fleet_row(
        &self,
        lease: &LeaseToken,
        record: &FleetRecord,
    ) -> Result<Shared<()>, SharedStateError> {
        self.interpose(|inner| inner.before_fleet_write.take());
        let written = self.write_record(lease, record);
        self.interpose(|inner| inner.after_fleet_write.take());
        written
    }

    fn fleet_rows(
        &self,
        repo_key: &str,
        slug: &str,
    ) -> Result<Shared<FleetRows>, SharedStateError> {
        self.programme_rows(repo_key, slug)
    }

    fn beat_node(&self, beat: &NodeBeat) -> Result<Shared<()>, SharedStateError> {
        self.take_beat(beat)
    }

    fn fleet_nodes(&self) -> Result<Shared<FleetNodes>, SharedStateError> {
        self.beats()
    }

    fn record_day_spend(
        &self,
        node: &str,
        day: &UtcDay,
        spent: MicroUsd,
    ) -> Result<Shared<MicroUsd>, SharedStateError> {
        self.wait_if_slow();
        self.keep_day_spend(node, day, spent)
    }

    fn fleet_day_spend(&self, day: &UtcDay) -> Result<Shared<Vec<NodeSpend>>, SharedStateError> {
        self.wait_if_slow();
        self.day_spend(day)
    }

    fn fleet_control(&self) -> Result<Shared<FleetControl>, SharedStateError> {
        self.wait_if_slow();
        let read = self.control();
        // Taken out first, so the hook's own reads do not run it again.
        let hook = self.lock().read_hook.take();
        if let Some(Hook(hook)) = hook {
            hook();
        }
        read
    }

    fn swap_fleet_control(
        &self,
        expected: u64,
        settings: &ControlSettings,
    ) -> Result<Shared<u64>, SharedStateError> {
        self.wait_if_slow();
        // Taken out first, so the hook's own swaps do not run it again.
        let hook = self.lock().swap_hook.take();
        if let Some(Hook(hook)) = hook {
            hook();
        }
        let swapped = self.swap_control(expected, settings)?;
        if std::mem::take(&mut self.lock().swap_answer_lost) {
            return Err(SharedStateError::Unreachable {
                detail: "the swap's answer was lost".into(),
            });
        }
        Ok(swapped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared_state::HoldKind;

    fn seat(state: &FakeState, dispatch: &str) -> LeaseToken {
        state
            .acquire_seat(&Principal::task("pod-a"), dispatch)
            .expect("seat")
    }

    #[test]
    fn a_settle_is_counted_on_the_day_it_was_booked() {
        let state = FakeState::new();
        let book = |dispatch: &str, micros: i64| {
            let lease = seat(&state, dispatch);
            let reservation = state
                .reserve_spend(&lease, MicroUsd::from_micros(micros))
                .expect("reserve");
            state
                .settle_spend(&reservation, MicroUsd::from_micros(micros))
                .expect("settle");
        };
        // 1_800_000_000 is 2027-01-15T08:00:00Z.
        book("d1", 300);
        state.advance(86_400);
        book("d2", 500);
        let day = |from: &str, to: &str| state.spent_between(from, to).expect("read");
        assert_eq!(
            day("2027-01-15T00:00:00Z", "2027-01-16T00:00:00Z"),
            Some(MicroUsd::from_micros(300))
        );
        assert_eq!(
            day("2027-01-16T00:00:00Z", "2027-01-17T00:00:00Z"),
            Some(MicroUsd::from_micros(500))
        );
        assert_eq!(
            day("2027-01-15T00:00:00Z", "2027-01-17T00:00:00Z"),
            Some(MicroUsd::from_micros(800)),
            "a seat past its day books where it is booked"
        );
    }

    #[test]
    fn a_seat_past_its_ttl_is_lost_and_its_late_settle_is_a_true_up() {
        let state = FakeState::new();
        let lease = seat(&state, "d1");
        let reservation = state
            .reserve_spend(&lease, MicroUsd::from_micros(1_000))
            .expect("reserve");
        state.advance(SEAT_TTL_SECS + 1);
        assert!(matches!(
            state.renew_seat(&lease),
            Err(SharedStateError::LeaseLost { .. })
        ));
        assert_eq!(
            state
                .settle_spend(&reservation, MicroUsd::from_micros(800))
                .expect("never refused"),
            Settlement::TrueUp
        );
        assert_eq!(state.spent(), MicroUsd::from_micros(800));
        // Replayed: booked once.
        state
            .settle_spend(&reservation, MicroUsd::from_micros(800))
            .expect("replay");
        assert_eq!(state.spent(), MicroUsd::from_micros(800));
    }

    #[test]
    fn another_holder_waits_for_expiry_then_takes_the_seat_at_a_new_epoch() {
        let state = FakeState::new();
        let first = seat(&state, "d2");
        let other = Principal::task("pod-b");
        assert!(matches!(
            state.acquire_seat(&other, "d2"),
            Err(SharedStateError::ClaimLost { .. })
        ));
        state.advance(SEAT_TTL_SECS + 1);
        let second = state.acquire_seat(&other, "d2").expect("free after ttl");
        assert!(second.epoch > first.epoch);
        assert!(matches!(
            state.release_seat(&first),
            Err(SharedStateError::LeaseLost { .. })
        ));
    }

    #[test]
    fn degraded_claims_fail_closed_and_publish_rows_queue_then_replay_once() {
        let state = FakeState::new();
        state.set_degraded(Some("primary down"));
        assert!(matches!(
            state.acquire_seat(&Principal::task("pod-a"), "d3"),
            Err(SharedStateError::Unreachable { .. })
        ));
        let rows: Vec<PublishRow> = (1..=2)
            .map(|seq| PublishRow {
                node: "n1".into(),
                seq,
                table: "transitions".into(),
                payload: "{}".into(),
            })
            .collect();
        let receipt = state.publish(&rows).expect("queued");
        assert_eq!(receipt.queued, 2);
        assert_eq!(state.queued().expect("depth"), 2);
        assert!(matches!(state.mode(), Mode::Degraded { .. }));
        state.set_degraded(None);
        assert_eq!(state.queued().expect("depth"), 0);
        assert_eq!(state.published_count(), 2);
        let again = state.publish(&rows).expect("replay");
        assert_eq!(again.duplicates, 2);
        assert_eq!(state.published_count(), 2);
    }

    // The node half against the fake: shared first, then local, then one
    // release when the local step refuses.

    use super::super::node::{self, NodeError};
    use greenlift_core::lifecycle::{Reason, State};
    use greenlift_ledger::{
        Actor, Claim, Clock, DecisionAnswer, Ledger, NewIntent, RecordedVia, SuccessorProcess,
        Transition, CLAIM_GRACE_SECONDS,
    };
    use std::sync::atomic::AtomicI64;

    /// A ledger clock a test moves by hand.
    struct Tick(Arc<AtomicI64>);

    impl Clock for Tick {
        fn now_rfc3339(&self) -> String {
            chrono::DateTime::from_timestamp(1_800_000_000 + self.0.load(Ordering::SeqCst), 0)
                .expect("a time")
                .to_rfc3339()
        }
    }

    fn run(id: &str) -> RunId {
        RunId::from_stored(id)
    }

    /// A ledger on a hand clock with `run-a` waiting on a decision.
    fn waiting(
        label: &str,
    ) -> (
        Ledger,
        Arc<AtomicI64>,
        greenlift_core::test_support::TempDir,
    ) {
        let dir = greenlift_core::test_support::temp_dir(&format!("fake-node-{label}"));
        let seconds = Arc::new(AtomicI64::new(0));
        let ledger = Ledger::open_with_clock(
            &dir.join("ledger.sqlite"),
            Box::new(Tick(Arc::clone(&seconds))),
        )
        .expect("ledger");
        ledger
            .insert_run(
                &run("run-a"),
                "/r",
                None,
                &greenlift_core::ids::TaskId::from_stored("task-a"),
                "rk",
            )
            .expect("run");
        ledger
            .record_transition(&Transition {
                run_id: run("run-a"),
                attempt_id: None,
                from_state: None,
                to_state: State::NeedsDecision,
                reason: "scope_exceeded".into(),
                detail: None,
                at: ledger.now(),
            })
            .expect("waiting");
        (ledger, seconds, dir)
    }

    fn answer() -> DecisionAnswer<'static> {
        DecisionAnswer {
            resolution: Reason::DecisionRevised,
            actor: Actor::Orchestrator,
            person_quote: None,
            recorded_via: RecordedVia::Cli,
            note: None,
            successor_run: None,
            from_state: State::NeedsDecision,
            to_state: State::Failed,
        }
    }

    fn intent() -> NewIntent {
        NewIntent {
            predecessor: run("run-a"),
            contract_digest: "digest".into(),
            contract_json: "{}".into(),
            scope_delta: Vec::new(),
            candidate: None,
            review: None,
        }
    }

    fn up(_: u32) -> SuccessorProcess {
        SuccessorProcess::Alive { started: None }
    }

    /// The decision answered on `ledger` through the fake: its intent id.
    fn answered(state: &FakeState, ledger: &Ledger) -> String {
        node::resolve_decision_with_intent(state, ledger, &run("run-a"), &answer(), &intent())
            .expect("written")
            .expect("open")
            .intent_id
    }

    #[test]
    fn a_local_refusal_after_a_shared_grant_leaves_the_intent_free() {
        let (ledger, _seconds, _dir) = waiting("unknown");
        let state = FakeState::new();
        assert_eq!(
            node::claim_intent(&state, &ledger, "intent-nowhere", &run("run-1"), &up)
                .expect("answered"),
            Claim::Unknown
        );
        assert_eq!(state.intent_holder("intent-nowhere"), None);
    }

    #[test]
    fn a_claim_held_by_a_gone_run_moves_to_the_new_run() {
        let (ledger, seconds, _dir) = waiting("takeover");
        let state = FakeState::new();
        let id = answered(&state, &ledger);
        assert!(matches!(
            node::claim_intent(&state, &ledger, &id, &run("run-1"), &up).expect("claim"),
            Claim::Claimed(_)
        ));
        // run-1 never got a run row: past the grace, it is abandoned.
        seconds.store(CLAIM_GRACE_SECONDS + 1, Ordering::SeqCst);
        assert!(matches!(
            node::claim_intent(&state, &ledger, &id, &run("run-2"), &up).expect("claim"),
            Claim::Claimed(intent) if intent.run_id == Some(run("run-2"))
        ));
        assert_eq!(state.intent_holder(&id), Some(run("run-2")));
    }

    #[test]
    fn a_shared_holder_this_ledger_never_saw_stays_the_holder() {
        let (ledger, seconds, _dir) = waiting("elsewhere");
        let state = FakeState::new();
        let id = answered(&state, &ledger);
        // Another node's run holds it; this ledger's row is still pending.
        state
            .claim_intent(&id, &run("run-elsewhere"), None)
            .expect("claimed elsewhere");
        seconds.store(CLAIM_GRACE_SECONDS + 1, Ordering::SeqCst);
        assert_eq!(
            node::claim_intent(&state, &ledger, &id, &run("run-2"), &up).expect("answered"),
            Claim::AlreadyClaimed {
                run: run("run-elsewhere")
            }
        );
        assert_eq!(state.intent_holder(&id), Some(run("run-elsewhere")));
        let local = ledger
            .successor_intent(&id)
            .expect("read")
            .expect("the intent");
        assert_eq!(local.run_id, None, "no local write");
    }

    #[test]
    fn a_decision_held_elsewhere_is_refused_until_its_grant_lapses() {
        let (ledger, _seconds, _dir) = waiting("decision");
        let state = FakeState::new();
        // Another answerer took the decision and never wrote its answer.
        assert_eq!(
            state.answer_decision(&run("run-a")).expect("granted"),
            DecisionGrant::Granted
        );
        assert!(
            matches!(
                node::resolve_decision_with_intent(
                    &state,
                    &ledger,
                    &run("run-a"),
                    &answer(),
                    &intent()
                ),
                Err(NodeError::Shared(SharedStateError::Refused { .. }))
            ),
            "held elsewhere, said as such"
        );
        // Its grant lapses; this node's answer is then written.
        state.advance(DECISION_GRANT_TTL_SECS + 1);
        assert!(
            node::resolve_decision_with_intent(
                &state,
                &ledger,
                &run("run-a"),
                &answer(),
                &intent()
            )
            .expect("written")
            .is_some(),
            "the decision was still open on this node"
        );
        // A run with no open decision here gives the grant back.
        assert_eq!(
            node::resolve_decision_with_intent(
                &state,
                &ledger,
                &run("run-z"),
                &answer(),
                &intent()
            )
            .expect("answered"),
            None
        );
        assert_eq!(
            state.answer_decision(&run("run-z")).expect("free again"),
            DecisionGrant::Granted
        );
    }

    fn plain_answer() -> DecisionAnswer<'static> {
        DecisionAnswer {
            resolution: Reason::DecisionApproved,
            actor: Actor::Orchestrator,
            person_quote: None,
            recorded_via: RecordedVia::Cli,
            note: None,
            successor_run: None,
            from_state: State::NeedsDecision,
            to_state: State::Accepted,
        }
    }

    #[test]
    fn a_plain_answer_held_elsewhere_is_refused_and_leaves_the_decision_open() {
        let (ledger, _seconds, _dir) = waiting("plain-held");
        let state = FakeState::new();
        state
            .answer_decision(&run("run-a"))
            .expect("another answerer took it");
        let refused = node::resolve_decision(&state, &ledger, &run("run-a"), &plain_answer())
            .expect_err("held elsewhere");
        assert!(
            node::is_decision_held_elsewhere(&refused, &run("run-a")),
            "{refused}"
        );
        assert!(!node::is_decision_held_elsewhere(&refused, &run("run-b")));
        let decision = ledger
            .decision_of_run(&run("run-a"))
            .expect("read")
            .expect("row");
        assert!(decision.resolved_at.is_none(), "still open");
        // The grant lapses; the answer is then written and keeps the grant.
        state.advance(DECISION_GRANT_TTL_SECS + 1);
        assert!(
            node::resolve_decision(&state, &ledger, &run("run-a"), &plain_answer())
                .expect("written")
        );
        assert_eq!(
            state.answer_decision(&run("run-a")).expect("ask"),
            DecisionGrant::HeldElsewhere,
            "a written answer keeps its grant"
        );
    }

    fn decision_holds(state: &FakeState) -> Vec<Hold> {
        let listed = state.holds().expect("holds");
        listed
            .holds
            .into_iter()
            .filter(|hold| hold.kind == HoldKind::Decision)
            .collect()
    }

    #[test]
    fn a_live_decision_grant_is_listed_until_it_lapses_or_is_released() {
        let state = FakeState::new();
        let granted_at = state.now();
        state.answer_decision(&run("run-a")).expect("granted");
        let expected = Hold::new(ResourceId::Decision(run("run-a")), Principal::task("run-a"))
            .with_acquired_at(granted_at)
            .with_expires_at(granted_at + DECISION_GRANT_TTL_SECS);
        assert_eq!(expected.resource.to_string(), "decision:run-a");
        state.advance(DECISION_GRANT_TTL_SECS - 1);
        assert_eq!(decision_holds(&state), vec![expected]);
        state.advance(1);
        assert_eq!(decision_holds(&state), vec![]);
        state.answer_decision(&run("run-b")).expect("granted");
        state.release_decision(&run("run-b")).expect("released");
        assert_eq!(decision_holds(&state), vec![]);
    }

    #[test]
    fn an_answered_decision_stays_listed() {
        let (ledger, _seconds, _dir) = waiting("listed");
        let state = FakeState::new();
        assert!(
            node::resolve_decision(&state, &ledger, &run("run-a"), &plain_answer())
                .expect("written")
        );
        let listed = decision_holds(&state);
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0].resource, ResourceId::Decision(run("run-a")));
    }

    #[test]
    fn a_plain_answer_with_no_open_decision_gives_the_grant_back() {
        let (ledger, _seconds, _dir) = waiting("plain-none");
        let state = FakeState::new();
        assert!(
            !node::resolve_decision(&state, &ledger, &run("run-z"), &plain_answer())
                .expect("answered")
        );
        assert_eq!(
            state.answer_decision(&run("run-z")).expect("free again"),
            DecisionGrant::Granted
        );
    }

    #[test]
    fn an_answer_under_grant_keeps_the_grant_only_for_a_closed_decision() {
        let state = FakeState::new();
        // Closed: kept, on `Ok` and on `Err` alike.
        for (name, outcome) in [("kept-ok", Ok(1)), ("kept-err", Err("receipt.json"))] {
            let id = run(name);
            let got = node::answer_under_grant(&state, &id, || outcome, |_| true).expect("grant");
            assert_eq!(got, outcome);
            assert_eq!(
                state.answer_decision(&id).expect("ask"),
                DecisionGrant::HeldElsewhere,
                "{name}: the grant is kept"
            );
        }
        // Not closed: given back, on `Ok` and on `Err` alike.
        for (name, outcome) in [("freed-ok", Ok(1)), ("freed-err", Err("refused"))] {
            let id = run(name);
            let got = node::answer_under_grant(&state, &id, || outcome, |_| false).expect("grant");
            assert_eq!(got, outcome);
            assert_eq!(
                state.answer_decision(&id).expect("ask"),
                DecisionGrant::Granted,
                "{name}: the grant is given back"
            );
        }
        // Held elsewhere: refused, and `write` never runs.
        let id = run("held");
        state.answer_decision(&id).expect("taken");
        let mut ran = false;
        let refused = node::answer_under_grant(
            &state,
            &id,
            || {
                ran = true;
                Ok::<_, ()>(())
            },
            |_| true,
        );
        assert!(matches!(
            refused,
            Err(NodeError::Shared(SharedStateError::Refused { .. }))
        ));
        assert!(!ran, "a refusal writes nothing");
    }

    #[test]
    fn a_failed_release_after_a_local_refusal_returns_the_refusal() {
        let (ledger, _seconds, _dir) = waiting("release-fails");
        let state = FakeState::new();
        state.set_releases_fail(Some("primary refused the release"));
        assert_eq!(
            node::claim_intent(&state, &ledger, "intent-nowhere", &run("run-1"), &up)
                .expect("the refusal, not the release failure"),
            Claim::Unknown
        );
        // The hold the release could not give back is still there.
        assert_eq!(state.intent_holder("intent-nowhere"), Some(run("run-1")));
    }

    #[test]
    fn a_claim_file_refusal_after_a_shared_grant_gives_the_ticket_back() {
        use greenlift_programme::programme::claim::{ClaimKey, Contest, Store, Taken, LOCK_WAIT};
        let dir = greenlift_core::test_support::temp_dir("fake-node-ticket");
        let store = Store::in_state_dir(&dir);
        let key = ClaimKey {
            repo_key: "rk".into(),
            slug: "programme".into(),
        };
        let now = greenlift_programme::programme::claim::now_unix();
        // Another session on this node holds the claim file; the shared
        // half has never heard of it.
        store
            .lock(&key, LOCK_WAIT, now)
            .expect("lock")
            .claim_work("t1", "session-local", "/r", Contest::Refuse, now)
            .expect("claimed locally");
        let state = FakeState::new();
        let me = Principal::operator("session-me");
        let closed = BTreeSet::new();
        let grant = node::claim_ticket(
            &state,
            &store,
            &super::super::TicketClaim {
                shared_key: Some(&key.repo_key),
                node: "node-a",
                key: &key,
                closed: &closed,
                id: "t1",
                holder: &me,
                repo_display: "/r",
                contest: Contest::Refuse,
                now: now + 1,
            },
        )
        .expect("answered");
        assert!(matches!(grant.taken, Taken::Refused { .. }), "{grant:?}");
        assert!(grant.lease.is_none());
        // The shared hold was given back: another holder gets it at once.
        let other = TicketRequest {
            repo_key: "rk".into(),
            slug: "programme".into(),
            id: "t1".into(),
            holder: Principal::operator("session-other"),
            contest: Contest::Refuse,
        };
        assert!(matches!(
            state.claim_ticket(&other).expect("answered"),
            TicketAnswer::Granted(_)
        ));
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_local_promote_puts_the_shared_pointer_back() {
        use greenlift_routing::learn::fixtures::{artifact, evaluation};
        use greenlift_routing::learn::registry::Registry;
        let dir = greenlift_core::test_support::temp_dir("fake-node-promote");
        let registry_dir = dir.join("registry");
        let registry = Registry::open(&registry_dir).expect("registry");
        registry
            .store(&artifact("art-a", Some(evaluation("art-a", true))))
            .expect("store");
        let evaluated = registry.evaluated("art-a").expect("evidence");
        let state = FakeState::new();
        // The pointer files cannot be written: the local promote fails.
        let read_only = |mode: u32| {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&registry_dir, std::fs::Permissions::from_mode(mode))
                .expect("chmod");
        };
        // The lock file exists before the directory turns read-only: only
        // the pointer writes fail, after the shared swap.
        drop(
            greenlift_core::procs::LockFile::try_acquire(&registry_dir.join(".pointer.lock"))
                .expect("lock"),
        );
        read_only(0o555);
        let swap = node::swap_registry_pointer(&state, &registry, None, &evaluated);
        read_only(0o755);
        assert!(swap.is_err(), "the promote failed: {swap:?}");
        assert_eq!(
            state.registry_pointer().expect("read"),
            Pointer::Shared(None),
            "the shared pointer is back where it was"
        );
    }

    use greenlift_routing::learn::registry::Registry;

    /// A registry with `art-z` promoted then `art-a` (so `art-a` is active
    /// and `art-z` previous) and `art-b` stored, all with passing evidence.
    fn three_artifacts(label: &str) -> (Registry, greenlift_core::test_support::TempDir) {
        use greenlift_routing::learn::fixtures::{artifact, evaluation};
        let dir = greenlift_core::test_support::temp_dir(label);
        let registry = Registry::open(&dir.join("registry")).expect("registry");
        for id in ["art-z", "art-a", "art-b"] {
            registry
                .store(&artifact(id, Some(evaluation(id, true))))
                .expect("store");
        }
        for id in ["art-z", "art-a"] {
            registry
                .promote(&registry.evaluated(id).expect("evidence"))
                .expect("promote");
        }
        (registry, dir)
    }

    fn is_conflict(attempt: &Result<impl std::fmt::Debug, node::NodeError>) -> bool {
        matches!(
            attempt,
            Err(node::NodeError::Shared(
                SharedStateError::CasConflict { .. }
            ))
        )
    }

    /// A promote of `art-b` and a rollback, both judged against `art-a`:
    /// whichever lands first, the other is a compare-and-set conflict.
    fn race(state: &dyn SharedState, label: &str) {
        for promote_first in [true, false] {
            let (registry, _dir) = three_artifacts(&format!("{label}-{promote_first}"));
            let b = registry.evaluated("art-b").expect("evidence");
            let promote = || node::swap_registry_pointer(state, &registry, Some("art-a"), &b);
            let rollback = || node::roll_back_registry(state, &registry, "art-a");
            let (promoted, rolled) = if promote_first {
                let p = promote();
                (p, rollback())
            } else {
                let r = rollback();
                (promote(), r)
            };
            let wins = [promoted.is_ok(), rolled.is_ok()];
            assert_eq!(
                wins.iter().filter(|w| **w).count(),
                1,
                "exactly one wins: {promoted:?} {rolled:?}"
            );
            assert!(is_conflict(&promoted) || is_conflict(&rolled));
            let winner = if promote_first { "art-b" } else { "art-z" };
            assert_eq!(registry.active_id().expect("read").as_deref(), Some(winner));
            // Put the shared pointer back for the next order.
            if let Pointer::Shared(current) = state.registry_pointer().expect("read") {
                state
                    .swap_registry_pointer(current.as_deref(), Some("art-a"))
                    .expect("reset");
            }
        }
    }

    #[test]
    fn a_promote_and_a_rollback_judged_against_one_artifact_cannot_both_win() {
        race(&super::super::LocalState::new(), "race-local");
        let fake = FakeState::new();
        fake.swap_registry_pointer(None, Some("art-a"))
            .expect("seed");
        race(&fake, "race-fake");
    }

    #[test]
    fn a_held_pointer_lock_refuses_both_paths_and_moves_nothing() {
        let (registry, dir) = three_artifacts("pointer-lock");
        let _held = greenlift_core::procs::LockFile::try_acquire(
            &dir.join("registry").join(".pointer.lock"),
        )
        .expect("lock")
        .expect("free");
        let b = registry.evaluated("art-b").expect("evidence");
        let fake = FakeState::new();
        fake.swap_registry_pointer(None, Some("art-a"))
            .expect("seed");
        let local = super::super::LocalState::new();
        for state in [&fake as &dyn SharedState, &local] {
            let no_wait = std::time::Duration::ZERO;
            for refused in [
                node::swap_within(state, &registry, Some("art-a"), &b, no_wait).map(|_| None),
                node::roll_back_within(state, &registry, "art-a", no_wait),
            ] {
                assert!(
                    matches!(
                        refused,
                        Err(node::NodeError::Shared(SharedStateError::Refused { .. }))
                    ),
                    "{refused:?}"
                );
            }
        }
        assert_eq!(
            fake.registry_pointer().expect("read"),
            Pointer::Shared(Some("art-a".into()))
        );
        assert_eq!(
            registry.active_id().expect("read").as_deref(),
            Some("art-a")
        );
    }

    #[test]
    fn a_shared_pointer_ahead_is_healed_before_the_next_swap() {
        let (registry, _dir) = three_artifacts("heal");
        let fake = FakeState::new();
        // A promote of art-b won the shared swap and died before its local
        // half: the shared pointer is ahead of this node's.
        fake.swap_registry_pointer(None, Some("art-b"))
            .expect("ahead");
        let restored = node::roll_back_registry(&fake, &registry, "art-b").expect("rolled back");
        assert_eq!(
            restored.as_deref(),
            Some("art-a"),
            "healed to art-b, then back"
        );
        assert_eq!(
            registry.active_id().expect("read").as_deref(),
            Some("art-a")
        );
        assert_eq!(
            fake.registry_pointer().expect("read"),
            Pointer::Shared(Some("art-a".into()))
        );
    }

    #[test]
    fn a_shared_pointer_naming_an_artifact_this_node_lacks_fails_closed() {
        let (registry, _dir) = three_artifacts("heal-missing");
        let fake = FakeState::new();
        fake.swap_registry_pointer(None, Some("art-elsewhere"))
            .expect("ahead");
        let b = registry.evaluated("art-b").expect("evidence");
        let swap = node::swap_registry_pointer(&fake, &registry, Some("art-elsewhere"), &b);
        assert!(
            matches!(
                &swap,
                Err(node::NodeError::Shared(SharedStateError::Refused { reason }))
                    if reason.starts_with(
                        "the shared registry pointer names art-elsewhere, which this node \
                         cannot make active (no artifact art-elsewhere in this registry"
                    )
            ),
            "{swap:?}"
        );
        assert_eq!(
            registry.active_id().expect("read").as_deref(),
            Some("art-a")
        );
    }

    fn ticket(id: &str, who: &Principal) -> TicketRequest {
        TicketRequest {
            repo_key: "rk".into(),
            slug: "programme".into(),
            id: id.into(),
            holder: who.clone(),
            contest: greenlift_programme::programme::claim::Contest::Refuse,
        }
    }

    #[test]
    fn a_work_hold_renewed_stays_and_one_left_alone_lapses() {
        let state = FakeState::new();
        let me = Principal::operator("session-me");
        let other = Principal::operator("session-other");
        assert!(matches!(
            state.claim_ticket(&ticket("t1", &me)).expect("claim"),
            TicketAnswer::Granted(_)
        ));
        state.advance(TICKET_TTL_SECS - 10);
        state.renew_tickets(&me).expect("renew");
        state.advance(20);
        assert!(matches!(
            state.claim_ticket(&ticket("t1", &other)).expect("answered"),
            TicketAnswer::Held { .. }
        ));
        state.advance(TICKET_TTL_SECS + 1);
        assert!(matches!(
            state.claim_ticket(&ticket("t1", &other)).expect("answered"),
            TicketAnswer::Granted(_)
        ));
    }

    #[test]
    fn a_session_end_gives_back_the_shared_work() {
        use greenlift_programme::programme::claim::{ClaimKey, Contest, Store};
        let dir = greenlift_core::test_support::temp_dir("fake-node-session");
        let store = Store::in_state_dir(&dir);
        let key = ClaimKey {
            repo_key: "rk".into(),
            slug: "programme".into(),
        };
        let now = greenlift_programme::programme::claim::now_unix();
        let me = Principal::operator("session-me");
        let state: Arc<dyn SharedState> = Arc::new(FakeState::new());
        let closed = BTreeSet::new();
        node::claim_ticket(
            &*state,
            &store,
            &super::super::TicketClaim {
                shared_key: Some(&key.repo_key),
                node: "node-a",
                key: &key,
                closed: &closed,
                id: "t1",
                holder: &me,
                repo_display: "/r",
                contest: Contest::Refuse,
                now,
            },
        )
        .expect("claimed");
        let pass = node::end_session(&state, &store, "session-me", now + 1, None);
        pass.shared.expect("given back");
        pass.local.expect("claim files");
        let other = Principal::operator("session-other");
        assert!(matches!(
            state.claim_ticket(&ticket("t1", &other)).expect("answered"),
            TicketAnswer::Granted(_)
        ));
        let records = store.records(&key).expect("records");
        assert!(!records.contains_key("t1"), "{records:?}");
    }
}
