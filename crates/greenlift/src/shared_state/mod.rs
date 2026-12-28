// holds-until: 2027-03-31 — directory package kept whole until relais-modularise splits it
//! The seam between greenlift and the state several nodes must agree on
//! (programme agents-many-nodes, an-t06 and an-t14).
//!
//! The nodes keep one ledger each (an-t01). What they share is a short
//! list of single-owner operations: the machine's trust and spending
//! config, coordinator seats and their leases, the daily spend, the
//! compare-and-set claims (programme tickets, successor intents, decision
//! answers), the learned registry's pointer, the schema version, and a
//! publish sink for each node's append-only rows. [`SharedState`] names
//! them; [`LocalState`] is today's single-node behaviour behind it, and
//! the default. It also names the rows a fleet of ticks shares (ADR-0122:
//! events, a record on each lease, node beats, day spend, fleet control),
//! which a single node has none of.
//!
//! `machine.toml` selects the implementation with a top-level key:
//! `shared_state = "local"` (or no key) or `"external"`. External means a
//! private build of greenlift that links a closed client and hands its
//! factory to [`current_with`] at the CLI's composition root; a build
//! without one refuses the routed operations with
//! [`SharedStateError::ExternalAbsent`] rather than fall back, since a
//! silent fallback would split the daily cap and the claims.
//!
//! The trait is public and unstable: it changes with a minor release until
//! the closed build (an-t13) consumes it. The conformance suite
//! (`conformance`, behind the `conformance` feature) is the contract both
//! sides run: `run_all`, and `run_settings_writes`, which is handed a
//! scratch settings path so a check never writes the real one.

mod error;
mod fleet;
mod local;
pub mod node;
pub mod switch;
pub mod tick;
mod types;

#[cfg(any(test, feature = "conformance"))]
pub mod conformance;
#[cfg(any(test, feature = "conformance"))]
pub mod fake;
#[cfg(any(test, feature = "conformance"))]
mod fake_fleet;

use std::path::Path;
use std::sync::Arc;

pub use error::SharedStateError;
pub use fleet::{
    one_segment, ControlSettings, EventRequest, FleetControl, FleetLift, FleetNodes, FleetRecord,
    FleetRow, FleetRows, FleetStop, Launched, NodeBeat, NodeSpend, RowHold, RowState, SeenBeat,
    Shared, StopSource, UtcDay, WrittenRecord, EVENT_TTL_SECS,
};
pub use greenlift_policy::policy::SharedStateSelection as Selection;
pub use local::LocalState;
pub use node::{TicketClaim, TicketGrant};
pub use types::{
    DecisionGrant, Hold, HoldKind, Holds, IntentAnswer, LeaseToken, Mode, Pointer, Principal,
    PrincipalKind, PublishReceipt, PublishRow, Reservation, ResourceId, SettingsEdit, SettingsWhen,
    SettingsWrite, Settlement, Slice, Swap, TicketAnswer, TicketRequest, DECISION_GRANT_TTL_SECS,
};

use greenlift_core::ids::RunId;
use greenlift_core::money::MicroUsd;
use greenlift_policy::policy::MachineSettings;

/// Said where a line would send the person to the shared primary: `greenlift
/// counter` shows this node's side of the counter (an-t35), but no greenlift
/// command reads the primary itself, so the line says both
/// (`docs/shared-state.md`, Where to look).
pub(crate) const PRIMARY_UNREAD: &str =
    "`greenlift counter` shows this node's side; no greenlift command reads the primary itself";

/// The reason `SharedState::holds` refuses by default; a caller tells
/// "this implementation cannot list holds" from any other refusal by it.
pub const HOLDS_UNSUPPORTED: &str = "listing holds is not supported by this shared state";

/// The bounds of a [`SharedState::spent_between`] read as a range of unix seconds:
/// `Refused` for a malformed bound or `from > to`, so every implementation
/// judges them alike.
pub fn range_bounds(from: &str, to: &str) -> Result<std::ops::Range<i64>, SharedStateError> {
    let parse = |text: &str| {
        chrono::DateTime::parse_from_rfc3339(text)
            .map(|at| at.timestamp())
            .map_err(|e| SharedStateError::Refused {
                reason: format!("{text:?} is not an RFC 3339 time: {e}"),
            })
    };
    let (from, to) = (parse(from)?, parse(to)?);
    if from > to {
        return Err(SharedStateError::Refused {
            reason: "the range ends before it starts".into(),
        });
    }
    Ok(from..to)
}

/// The single-owner operations nodes share (an-t01's list), shaped by
/// an-t10 (slice, degraded mode, publish queue), an-t11 (an epoch in every
/// [`LeaseToken`], [`SharedStateError::LeaseLost`] on fenced calls) and
/// an-t12 (a [`Principal`] holder).
///
/// The trait is the shared half only, in plain values: no handle (the
/// ledger, the claim store, the registry), no callback and no borrowed
/// request crosses it, so a client can carry every call to a primary on
/// another node. The node half (the local write on those handles) is
/// greenlift's own, in [`node`]: shared first, then local, then one release
/// when the local step refuses after a shared grant. An implementation with
/// no shared half for an operation answers "the node decides"
/// ([`TicketAnswer::NodeDecides`], [`Pointer::NodeDecides`],
/// [`Swap::NodeDecides`], `None` from [`SharedState::daily_spent`]) or
/// grants.
///
/// A fence is only as wide as its implementation: `LocalState` fences
/// within one instance, an external client across nodes. A caller never
/// reads `lease_lost` from `LocalState` as proof that another node lost.
pub trait SharedState: Send + Sync {
    /// Which implementation this is.
    fn selection(&self) -> Selection;

    /// The scope of the task grant this process runs under, when it runs
    /// under one ([`task_scope_from`]). The primary then knows every hold of
    /// this process as `task:<scope>`, and greenlift never releases the
    /// ticket hold. Only this default reads [`TASK_SCOPE_VAR`].
    fn task_scope(&self) -> Option<String> {
        let raw_scope = std::env::var_os(TASK_SCOPE_VAR);
        task_scope_from(
            self.selection(),
            raw_scope
                .as_deref()
                .map(|raw_scope| raw_scope.to_string_lossy())
                .as_deref(),
        )
    }

    /// The machine's settings: trust grants, `[spending]` ceilings and the
    /// rest of `machine.toml`.
    fn machine_settings(&self) -> Result<MachineSettings, SharedStateError>;

    /// Write the machine settings (an-t20), the counterpart of
    /// [`SharedState::machine_settings`]: every reader goes through the
    /// trait, so every writer must, or a node would write a file nobody
    /// reads.
    ///
    /// Only an operator principal (`PrincipalKind::Operator`) may write them (an-t12: a pod
    /// never changes trust or the settings' authority, and a node's
    /// certificate does not make it the person). Any other kind is
    /// [`SharedStateError::Refused`] with nothing changed, on every
    /// implementation: the check is part of the contract
    /// (`conformance::only_an_operator_writes_settings`). The write is one
    /// atomic edit that keeps what it does not name; a write read back
    /// through `machine_settings` shows it
    /// (`conformance::a_settings_write_reads_back`).
    fn write_settings(
        &self,
        writer: &Principal,
        edit: &SettingsEdit,
    ) -> Result<SettingsWrite, SharedStateError>;

    /// What has been spent since `day_start` (RFC 3339, the start of the
    /// UTC day) by the global counter; `None` when there is none, and the
    /// node's own ledger is the count ([`node::daily_spent`]).
    fn daily_spent(&self, day_start: &str) -> Result<Option<MicroUsd>, SharedStateError>;

    /// What the global counter booked in `[from, to)` (RFC 3339 bounds),
    /// the read behind `greenlift counter` (an-t35). One rule for every
    /// implementation: the bounds are checked first (a malformed bound, or
    /// `from > to`, is [`SharedStateError::Refused`], see [`range_bounds`]),
    /// then the answer is `None` exactly when [`SharedState::daily_spent`]
    /// answers `None` (there is no counter), else `Some`; `from == to` is
    /// `Some(0)`. A counter answers it from the settles it booked, by the
    /// time it booked each one (`conformance::a_counter_adds_up`).
    fn spent_between(&self, from: &str, to: &str) -> Result<Option<MicroUsd>, SharedStateError>;

    /// The part of the daily cap this node may spend without asking.
    fn slice(&self) -> Result<Slice, SharedStateError>;

    /// Set `amount` aside under `seat`. Fenced: a stale seat is
    /// [`SharedStateError::LeaseLost`]; a slice that cannot cover it is
    /// [`SharedStateError::SliceExhausted`].
    fn reserve_spend(
        &self,
        seat: &LeaseToken,
        amount: MicroUsd,
    ) -> Result<Reservation, SharedStateError>;

    /// Book what a reservation actually cost. Never refused for a stale
    /// seat: the money is spent, so it is a true-up (an-t11).
    fn settle_spend(
        &self,
        reservation: &Reservation,
        actual: MicroUsd,
    ) -> Result<Settlement, SharedStateError>;

    /// Take the seat for `dispatch`; every acquire bumps the epoch.
    fn acquire_seat(
        &self,
        holder: &Principal,
        dispatch: &str,
    ) -> Result<LeaseToken, SharedStateError>;

    /// Extend a held seat. Fenced.
    fn renew_seat(&self, lease: &LeaseToken) -> Result<LeaseToken, SharedStateError>;

    /// Give a seat back. Fenced.
    fn release_seat(&self, lease: &LeaseToken) -> Result<(), SharedStateError>;

    /// The shared half of taking a programme ticket as `work`; the claim
    /// file's rules ([`greenlift_programme::programme::claim::SlugLock::claim_work`]) run
    /// on the node in [`node::claim_ticket`].
    fn claim_ticket(&self, request: &TicketRequest) -> Result<TicketAnswer, SharedStateError>;

    /// Fence a claim the node's claim file granted under
    /// [`TicketAnswer::NodeDecides`]; every grant bumps the epoch.
    fn grant_ticket(&self, request: &TicketRequest) -> Result<LeaseToken, SharedStateError>;

    /// Give a ticket hold back. Fenced.
    fn release_ticket(&self, lease: &LeaseToken) -> Result<(), SharedStateError>;

    /// Extend every live `work` hold `holder` has: the session is still
    /// working (a resumed session, a claim command). A hold already lapsed
    /// stays lapsed; nothing is refused.
    fn renew_tickets(&self, holder: &Principal) -> Result<(), SharedStateError>;

    /// Give back every `work` hold `holder` has (its session ended). The
    /// shared side holds no `handoff` any more; an older claim file's stays.
    fn release_tickets(&self, holder: &Principal) -> Result<(), SharedStateError>;

    /// The shared half of claiming a successor intent for `run`.
    /// `replacing` names the run this claim takes over, as a compare-and-set:
    /// granted only when that run is still the holder.
    fn claim_intent(
        &self,
        intent_id: &str,
        run: &RunId,
        replacing: Option<&RunId>,
    ) -> Result<IntentAnswer, SharedStateError>;

    /// Give an intent claim back (its run never started, or the node's
    /// ledger refused it).
    fn release_intent(&self, intent_id: &str, run: &RunId) -> Result<(), SharedStateError>;

    /// The shared half of answering `run`'s decision: one answer per
    /// decision, compare-and-set. The answer and its intent are written on
    /// the node, in one ledger transaction ([`node::resolve_decision_with_intent`]).
    ///
    /// An implementation that holds the grant answers
    /// [`DecisionGrant::HeldElsewhere`] to a second ask, and lets the grant
    /// lapse [`DECISION_GRANT_TTL_SECS`] after it was given unless
    /// [`SharedState::release_decision`] gave it back, so an answerer that
    /// died before its ledger write does not hold the decision for good.
    /// `LocalState` holds none: the node's ledger decides. The lapse is
    /// checked by `conformance::a_decision_grant_lapses`. The node's ledger
    /// fences a late answer only within that one ledger.
    fn answer_decision(&self, run: &RunId) -> Result<DecisionGrant, SharedStateError>;

    /// Give a decision grant back when the node had no open decision.
    fn release_decision(&self, run: &RunId) -> Result<(), SharedStateError>;

    /// The id the shared active pointer names.
    fn registry_pointer(&self) -> Result<Pointer, SharedStateError>;

    /// Point the shared pointer at `to` when it still names `expected`;
    /// else [`SharedStateError::CasConflict`].
    fn swap_registry_pointer(
        &self,
        expected: Option<&str>,
        to: Option<&str>,
    ) -> Result<Swap, SharedStateError>;

    /// Say which ledger schema version this node runs.
    fn announce_schema(&self, node: &str, version: u64) -> Result<(), SharedStateError>;

    /// Hand append-only rows to the sink; idempotent by node and sequence.
    fn publish(&self, rows: &[PublishRow]) -> Result<PublishReceipt, SharedStateError>;

    /// Rows waiting for the primary to come back.
    fn queued(&self) -> Result<u64, SharedStateError>;

    /// Whether the node talks to its primary.
    fn mode(&self) -> Mode;

    /// The live holds (seats, tickets and, where kept, events, intents and
    /// decision grants), read-only. Released or expired holds are absent. The
    /// default refuses with [`HOLDS_UNSUPPORTED`].
    fn holds(&self) -> Result<Holds, SharedStateError> {
        Err(SharedStateError::Refused {
            reason: HOLDS_UNSUPPORTED.into(),
        })
    }

    // The fleet rows (ADR-0122). Each method is required: a client that
    // lacks one does not compile. `NodeDecides` means there is no shared
    // half and nothing was kept. An unreachable primary is
    // [`SharedStateError::Unreachable`] on every one, reads included: nothing
    // is answered from a cache.

    /// Extend a ticket or event hold by its full TTL and answer the row's
    /// current epoch, when the row's current holder is the lease's holder, it
    /// is not released, and no other holder has had it since the lease's
    /// epoch (so the holder's own re-claims, which bump the epoch, do not
    /// lose it). A hold that lapsed with no taker is resumed, and a live one
    /// is extended too. Released and claimed again by the same holder, with no
    /// other in between, is still its hold. Taken over, taken over and
    /// released, or released by its own holder and not claimed again is [`SharedStateError::LeaseLost`], and only this
    /// method's `LeaseLost` means the hold is lost. A seat or an intent is
    /// [`SharedStateError::Refused`].
    fn resume(&self, lease: &LeaseToken) -> Result<Shared<LeaseToken>, SharedStateError>;

    /// [`SharedState::claim_ticket`]'s rule on [`ResourceId::Event`], for
    /// [`EVENT_TTL_SECS`]. [`SharedState::release_ticket`] gives it back and
    /// [`SharedState::resume`] extends it; [`SharedState::renew_tickets`] and
    /// [`SharedState::release_tickets`] leave it alone. A `/` in the slug or
    /// the key is [`SharedStateError::Refused`].
    fn claim_event(&self, request: &EventRequest) -> Result<TicketAnswer, SharedStateError>;

    /// Replace the record on the lease's row. A lease that is not current is
    /// [`SharedStateError::LeaseLost`] and changes nothing; that may only
    /// mean the holder claimed again, so the caller resumes and writes again.
    /// A seat or intent lease, or a `/` in the slug, ticket id or event key,
    /// is [`SharedStateError::Refused`]. `state_since` moves only when the
    /// record's state changes.
    fn write_fleet_row(
        &self,
        lease: &LeaseToken,
        record: &FleetRecord,
    ) -> Result<Shared<()>, SharedStateError>;

    /// The programme's tickets and events that have a lease or a record, in
    /// byte order of the resource (events before tickets), with the primary's
    /// clock. A `/` in `slug` is [`SharedStateError::Refused`].
    fn fleet_rows(&self, repo_key: &str, slug: &str)
        -> Result<Shared<FleetRows>, SharedStateError>;

    /// Replace the node's beat, stamped by the primary's clock.
    fn beat_node(&self, beat: &NodeBeat) -> Result<Shared<()>, SharedStateError>;

    /// Every node's last beat, with the primary's clock.
    fn fleet_nodes(&self) -> Result<Shared<FleetNodes>, SharedStateError>;

    /// Keep the larger of the stored and the given spend of `node` on `day`,
    /// and answer what is kept.
    fn record_day_spend(
        &self,
        node: &str,
        day: &UtcDay,
        spent: MicroUsd,
    ) -> Result<Shared<MicroUsd>, SharedStateError>;

    /// The spend of `day`, one figure per node, sorted by node.
    fn fleet_day_spend(&self, day: &UtcDay) -> Result<Shared<Vec<NodeSpend>>, SharedStateError>;

    /// The one control row: revision 0 and empty settings when never written.
    fn fleet_control(&self) -> Result<Shared<FleetControl>, SharedStateError>;

    /// Write the control settings when the revision still is `expected`, and
    /// answer the next one; else [`SharedStateError::CasConflict`] naming
    /// both revisions.
    fn swap_fleet_control(
        &self,
        expected: u64,
        settings: &ControlSettings,
    ) -> Result<Shared<u64>, SharedStateError>;
}

/// Builds the closed client. A private build passes one to
/// [`current_with`] from the CLI's composition root (an-t13).
pub type ExternalFactory = fn() -> Result<Arc<dyn SharedState>, SharedStateError>;

/// The environment variable that names the scope of the task grant a
/// launcher put this process under.
pub const TASK_SCOPE_VAR: &str = "GREENLIFT_TASK_SCOPE";

/// The task scope `raw_scope` (the variable's text, `None` when unset) gives under
/// `selection`: a non-empty one under an external state. A local state has no
/// primary to know a task.
pub fn task_scope_from(selection: Selection, raw_scope: Option<&str>) -> Option<String> {
    match selection {
        Selection::Local => None,
        Selection::External => raw_scope
            .filter(|scope| !scope.is_empty())
            .map(str::to_string),
    }
}

/// The `shared_state` value `machine.toml` text gives: `Ok(None)` when the
/// key is absent, `Err` with a sentence when it is not one of the two
/// values or the text is not TOML.
pub fn selection_in(text: &str) -> Result<Option<Selection>, String> {
    let table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    match table.get("shared_state") {
        None => Ok(None),
        Some(toml::Value::String(value)) => Selection::parse(value).map(Some),
        Some(other) => Err(format!(
            "shared_state = {other}: expected \"local\" or \"external\""
        )),
    }
}

/// The selection `machine.toml` at `path` states. Anything that keeps the
/// key from being read (no file, an unreadable or invalid one, an unknown
/// value) selects [`Selection::Local`]: the strict read that follows
/// reports the error exactly as it did before the key existed.
pub fn selection_at(path: &Path) -> Selection {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| selection_in(&text).ok().flatten())
        .unwrap_or_default()
}

/// The implementation the machine selects, given the closed client this
/// build links (`None` in public greenlift). Built per call: `LocalState`
/// resolves its paths at each call, so a test that points `HOME` elsewhere
/// gets the new paths.
pub fn current_with(
    external: Option<ExternalFactory>,
) -> Result<Arc<dyn SharedState>, SharedStateError> {
    let path = greenlift_core::paths::machine_settings_path().map_err(SharedStateError::Home);
    let selection = match &path {
        Ok(path) => selection_at(path),
        // No home: no machine.toml to select from. The local read says so.
        Err(_) => Selection::Local,
    };
    match selection {
        Selection::Local => Ok(Arc::new(LocalState::new())),
        Selection::External => match external {
            Some(factory) => factory(),
            None => Err(SharedStateError::ExternalAbsent {
                machine_toml: path?,
            }),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod task_scope;

    #[test]
    fn a_task_scope_is_a_non_empty_value_under_an_external_state() {
        let external = Selection::External;
        assert_eq!(task_scope_from(external, Some("s-1")), Some("s-1".into()));
        assert_eq!(task_scope_from(external, Some("")), None);
        assert_eq!(task_scope_from(external, None), None);
        assert_eq!(task_scope_from(Selection::Local, Some("s-1")), None);
        assert_eq!(task_scope_from(Selection::Local, None), None);
    }

    #[test]
    fn the_key_reads_as_its_two_values_and_absent_is_none() {
        assert_eq!(selection_in("schema_version = 1\n"), Ok(None));
        assert_eq!(
            selection_in("shared_state = \"local\"\n"),
            Ok(Some(Selection::Local))
        );
        assert_eq!(
            selection_in("shared_state = \"external\"\n"),
            Ok(Some(Selection::External))
        );
        assert!(selection_in("shared_state = \"bogus\"\n").is_err());
        assert!(selection_in("shared_state = 3\n").is_err());
    }

    #[test]
    fn the_strict_settings_parse_accepts_the_key_and_refuses_a_bad_value() {
        let base = format!(
            "schema_version = {}\n",
            greenlift_policy::policy::MACHINE_SCHEMA_VERSION
        );
        let plain = MachineSettings::from_toml_str(&base).expect("no key");
        for value in ["local", "external"] {
            let with_key = format!("shared_state = \"{value}\"\n{base}");
            assert_eq!(
                MachineSettings::from_toml_str(&with_key).expect("a valid key"),
                plain,
                "the key selects; it is not a setting"
            );
        }
        let bogus = format!("shared_state = \"bogus\"\n{base}");
        let error = MachineSettings::from_toml_str(&bogus).expect_err("an unknown value");
        assert!(error.to_string().contains("shared_state"), "{error}");
    }

    #[test]
    fn an_unreadable_or_unknown_selection_falls_back_to_local() {
        let dir = greenlift_core::test_support::temp_dir("shared-state-selection");
        let path = dir.join("machine.toml");
        assert_eq!(selection_at(&path), Selection::Local, "absent file");
        std::fs::write(&path, "shared_state = \"bogus\"\n").expect("write");
        assert_eq!(selection_at(&path), Selection::Local, "unknown value");
        std::fs::write(&path, "not toml [").expect("write");
        assert_eq!(selection_at(&path), Selection::Local, "invalid file");
        std::fs::write(&path, "shared_state = \"external\"\n").expect("write");
        assert_eq!(selection_at(&path), Selection::External);
    }
}
