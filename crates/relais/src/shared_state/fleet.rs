//! The plain types of the rows a fleet of ticks shares (ADR-0122): the
//! record on a ticket or event lease, the nodes' beats, each day's spend and
//! the one control row. A primary stores and fences them; which state may
//! follow which is the tick's rule.

use greenlift_core::money::MicroUsd;

use super::types::{Principal, ResourceId};
use super::SharedStateError;

/// How long an event claim lasts, the same as a ticket's.
pub const EVENT_TTL_SECS: i64 = 30 * 60;

/// A shared half's answer, or that there is no shared half.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shared<T> {
    /// No shared half: the node decides, and nothing was kept.
    NodeDecides,
    Shared(T),
}

/// One request for a programme event, as the primary keys it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventRequest {
    /// Must be equal on every node that asks for the same event.
    pub repo_key: String,
    pub slug: String,
    pub key: String,
    pub holder: Principal,
}

impl EventRequest {
    /// The resource the request names.
    pub fn resource(&self) -> ResourceId {
        ResourceId::Event {
            repo_key: self.repo_key.clone(),
            slug: self.slug.clone(),
            key: self.key.clone(),
        }
    }
}

/// A calendar day in UTC, built only by [`UtcDay::parse`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UtcDay(chrono::NaiveDate);

impl UtcDay {
    /// `YYYY-MM-DD` and nothing else; any other text is
    /// [`SharedStateError::Refused`].
    pub fn parse(text: &str) -> Result<Self, SharedStateError> {
        let shaped = text.len() == 10
            && text.bytes().enumerate().all(|(at, byte)| match at {
                4 | 7 => byte == b'-',
                _ => byte.is_ascii_digit(),
            });
        shaped
            .then(|| chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").ok())
            .flatten()
            .map(Self)
            .ok_or_else(|| SharedStateError::Refused {
                reason: format!("{text:?} is not a day as YYYY-MM-DD"),
            })
    }
}

impl std::fmt::Display for UtcDay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0.format("%Y-%m-%d"))
    }
}

/// Who launched the session on a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Launched {
    Tick,
    Hand,
}

/// Where the work on a row stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowState {
    Running,
    Reported,
    Folding,
    Folded,
    Held,
}

/// What a holder writes on its row, replaced whole by each write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FleetRecord {
    pub node: String,
    pub session: Option<String>,
    pub launched: Launched,
    pub state: RowState,
    pub report: Option<String>,
    pub attempts: u32,
    pub cluster_failed_on: Option<UtcDay>,
}

/// One ticket or event of a programme: its lease and the record on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FleetRow {
    pub resource: ResourceId,
    pub epoch: u64,
    /// `None` once released; a hold that merely lapsed stays, since a
    /// takeover needs to see whose it was.
    pub hold: Option<RowHold>,
    /// `None` for a row claimed and not yet written.
    pub written: Option<WrittenRecord>,
}

/// Who has a row, live or lapsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowHold {
    pub holder: Principal,
    /// Unix seconds by the primary's clock.
    pub expires_at: i64,
}

/// The record last written on a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenRecord {
    pub record: FleetRecord,
    /// Unix seconds; moves only when the record's `state` changes.
    pub state_since: i64,
}

/// A programme's rows with the primary's clock, so a tick judges ages
/// without trusting its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FleetRows {
    pub now: i64,
    pub rows: Vec<FleetRow>,
}

/// What a node says about itself on each tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeBeat {
    pub node: String,
    pub free_seats: u32,
    pub repos: Vec<String>,
}

/// A node's last beat and when the primary took it, in unix seconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeenBeat {
    pub beat: NodeBeat,
    pub at: i64,
}

/// Every node's last beat with the primary's clock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FleetNodes {
    pub now: i64,
    pub nodes: Vec<SeenBeat>,
}

/// What one node has spent on one day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeSpend {
    pub node: String,
    pub spent: MicroUsd,
}

/// Who stopped the fleet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopSource {
    Person,
    Ceiling,
}

/// A fleet-wide stop (mirrors the orchestrator's `Stop`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FleetStop {
    pub source: StopSource,
    pub reason: String,
    /// Unix seconds by the writer's clock.
    pub at: i64,
    pub day: UtcDay,
    pub spend: Option<MicroUsd>,
    pub ceiling: Option<MicroUsd>,
}

/// A day's lifted limit (mirrors the orchestrator's `Lift`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FleetLift {
    pub day: UtcDay,
    /// The spend the lift allowed: a further trip needs more than this.
    pub spend: MicroUsd,
    /// A limit raised for the rest of the day.
    pub ceiling: Option<MicroUsd>,
}

/// The settings of the one control row, swapped whole.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ControlSettings {
    pub stop: Option<FleetStop>,
    pub ceiling: Option<MicroUsd>,
    pub lift: Option<FleetLift>,
}

/// The control row; revision 0 and empty settings when never written.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FleetControl {
    pub revision: u64,
    pub settings: ControlSettings,
}

/// A slug, ticket id or event key is one path segment: a `/` in it would
/// make two different rows read as one, so it is
/// [`SharedStateError::Refused`]. Public so that a closed client refuses it
/// with the same words.
pub fn one_segment(field: &str, segment: &str) -> Result<(), SharedStateError> {
    if segment.contains('/') {
        return Err(SharedStateError::Refused {
            reason: format!("the {field} {segment:?} may not hold a `/`"),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_utc_day_is_built_only_from_year_month_day() {
        assert_eq!(
            UtcDay::parse("2027-01-05").expect("a day").to_string(),
            "2027-01-05"
        );
        for text in [
            "2027-1-5",
            "2027-02-30",
            "2027-01-05T00:00:00Z",
            " 2027-01-05",
            "+027-01-05",
            "",
        ] {
            assert!(
                matches!(UtcDay::parse(text), Err(SharedStateError::Refused { .. })),
                "{text:?}"
            );
        }
    }
}
