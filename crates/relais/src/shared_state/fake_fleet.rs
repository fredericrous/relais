//! The fleet half of [`super::fake::FakeState`]: the record on a ticket or
//! event lease, the nodes' beats, each day's spend and the control row, as a
//! primary keeps them. [`super::SharedState`]'s fleet methods on the fake
//! are these.

use std::collections::{BTreeMap, HashMap};

use super::fake::{FakeState, TICKET_TTL_SECS};
use super::fleet::{
    one_segment, ControlSettings, EventRequest, FleetControl, FleetNodes, FleetRecord, FleetRow,
    FleetRows, NodeBeat, NodeSpend, SeenBeat, Shared, UtcDay, EVENT_TTL_SECS,
};
use super::types::{LeaseToken, ResourceId, TicketAnswer};
use super::SharedStateError;
use greenlift_core::money::MicroUsd;

/// What the fake primary keeps beside its leases.
#[derive(Debug, Default)]
pub(super) struct FleetStore {
    /// Each row's record and the second its state last changed.
    records: HashMap<ResourceId, (FleetRecord, i64)>,
    beats: BTreeMap<String, SeenBeat>,
    spend: BTreeMap<(UtcDay, String), MicroUsd>,
    control: FleetControl,
}

impl FakeState {
    pub(super) fn resume_hold(
        &self,
        lease: &LeaseToken,
    ) -> Result<Shared<LeaseToken>, SharedStateError> {
        self.online()?;
        let ttl = match lease.resource {
            ResourceId::Ticket { .. } => TICKET_TTL_SECS,
            ResourceId::Event { .. } => EVENT_TTL_SECS,
            ResourceId::Seat { .. } | ResourceId::Intent(_) => {
                return Err(not_a_fleet_row(&lease.resource))
            }
        };
        let now = self.now();
        let mut inner = self.lock();
        let row = inner.rows.get_mut(&lease.resource).filter(|row| {
            row.holder.as_ref() == Some(&lease.holder)
                && (row.tenure_epoch..=row.epoch).contains(&lease.epoch)
        });
        let Some(row) = row else {
            return Err(SharedStateError::LeaseLost {
                resource: lease.resource.clone(),
                epoch: lease.epoch,
            });
        };
        row.expires_at = now + ttl;
        Ok(Shared::Shared(LeaseToken {
            resource: lease.resource.clone(),
            holder: lease.holder.clone(),
            epoch: row.epoch,
            expires_at: Some(row.expires_at),
        }))
    }

    pub(super) fn claim_event_row(
        &self,
        request: &EventRequest,
    ) -> Result<TicketAnswer, SharedStateError> {
        self.online()?;
        one_segment("programme slug", &request.slug)?;
        one_segment("event key", &request.key)?;
        Ok(
            match self.try_acquire(request.resource(), &request.holder, EVENT_TTL_SECS)? {
                Ok(lease) => TicketAnswer::Granted(lease),
                Err((holder, age_secs)) => TicketAnswer::Held { holder, age_secs },
            },
        )
    }

    pub(super) fn write_record(
        &self,
        lease: &LeaseToken,
        record: &FleetRecord,
    ) -> Result<Shared<()>, SharedStateError> {
        self.online()?;
        match &lease.resource {
            ResourceId::Ticket { slug, id, .. } => {
                one_segment("programme slug", slug)?;
                one_segment("ticket id", id)?;
            }
            ResourceId::Event { slug, key, .. } => {
                one_segment("programme slug", slug)?;
                one_segment("event key", key)?;
            }
            ResourceId::Seat { .. } | ResourceId::Intent(_) => {
                return Err(not_a_fleet_row(&lease.resource))
            }
        }
        let now = self.now();
        // One lock across the fence and the write.
        let mut inner = self.lock();
        inner.fence(lease, now)?;
        let since = match inner.fleet.records.get(&lease.resource) {
            Some((old, since)) if old.state == record.state => *since,
            _ => now,
        };
        inner
            .fleet
            .records
            .insert(lease.resource.clone(), (record.clone(), since));
        Ok(Shared::Shared(()))
    }

    pub(super) fn programme_rows(
        &self,
        repo_key: &str,
        slug: &str,
    ) -> Result<Shared<FleetRows>, SharedStateError> {
        self.online()?;
        one_segment("programme slug", slug)?;
        let now = self.now();
        let inner = self.lock();
        let mut rows: Vec<FleetRow> = inner
            .rows
            .iter()
            .filter(|(resource, _)| match resource {
                ResourceId::Ticket {
                    repo_key: repo,
                    slug: programme,
                    ..
                }
                | ResourceId::Event {
                    repo_key: repo,
                    slug: programme,
                    ..
                } => repo == repo_key && programme == slug,
                ResourceId::Seat { .. } | ResourceId::Intent(_) => false,
            })
            .map(|(resource, row)| {
                let written = inner.fleet.records.get(resource);
                FleetRow {
                    resource: resource.clone(),
                    holder: row.holder.clone(),
                    epoch: row.epoch,
                    expires_at: row.holder.as_ref().map(|_| row.expires_at),
                    record: written.map(|(record, _)| record.clone()),
                    state_since: written.map(|(_, since)| *since),
                }
            })
            .collect();
        rows.sort_by_cached_key(|row| row.resource.to_string());
        Ok(Shared::Shared(FleetRows { now, rows }))
    }

    pub(super) fn take_beat(&self, beat: &NodeBeat) -> Result<Shared<()>, SharedStateError> {
        self.online()?;
        let at = self.now();
        self.lock().fleet.beats.insert(
            beat.node.clone(),
            SeenBeat {
                beat: beat.clone(),
                at,
            },
        );
        Ok(Shared::Shared(()))
    }

    pub(super) fn beats(&self) -> Result<Shared<FleetNodes>, SharedStateError> {
        self.online()?;
        let now = self.now();
        let nodes = self.lock().fleet.beats.values().cloned().collect();
        Ok(Shared::Shared(FleetNodes { now, nodes }))
    }

    pub(super) fn keep_day_spend(
        &self,
        node: &str,
        day: &UtcDay,
        spent: MicroUsd,
    ) -> Result<Shared<MicroUsd>, SharedStateError> {
        self.online()?;
        let mut inner = self.lock();
        let kept = inner
            .fleet
            .spend
            .entry((*day, node.to_string()))
            .or_insert(spent);
        *kept = (*kept).max(spent);
        Ok(Shared::Shared(*kept))
    }

    pub(super) fn day_spend(
        &self,
        day: &UtcDay,
    ) -> Result<Shared<Vec<NodeSpend>>, SharedStateError> {
        self.online()?;
        let spends = self
            .lock()
            .fleet
            .spend
            .iter()
            .filter(|((spent_on, _), _)| spent_on == day)
            .map(|((_, node), spent)| NodeSpend {
                node: node.clone(),
                spent: *spent,
            })
            .collect();
        Ok(Shared::Shared(spends))
    }

    pub(super) fn control(&self) -> Result<Shared<FleetControl>, SharedStateError> {
        self.online()?;
        Ok(Shared::Shared(self.lock().fleet.control.clone()))
    }

    pub(super) fn swap_control(
        &self,
        expected: u64,
        settings: &ControlSettings,
    ) -> Result<Shared<u64>, SharedStateError> {
        self.online()?;
        let mut inner = self.lock();
        let found = inner.fleet.control.revision;
        if found != expected {
            return Err(SharedStateError::CasConflict {
                expected: Some(expected.to_string()),
                found: Some(found.to_string()),
            });
        }
        inner.fleet.control = FleetControl {
            revision: found + 1,
            settings: settings.clone(),
        };
        Ok(Shared::Shared(found + 1))
    }
}

/// A seat or an intent has no fleet row, and nothing resumes it.
fn not_a_fleet_row(resource: &ResourceId) -> SharedStateError {
    SharedStateError::Refused {
        reason: format!("{resource} is not a ticket or an event"),
    }
}
