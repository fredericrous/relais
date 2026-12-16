//! The place each run took and why (homelab-offload t08, t40): where it
//! ran, the node or lane name when there is one, one reason code and its
//! detail. The status line is plain text; no colour carries meaning.

use crate::error::SqlResultExt;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{Ledger, Result};

/// A run leaves the laptop at `load5 / ncpu` at or above this.
pub const LEAVE_AT: f64 = 0.75;
/// A run that left returns once `load5 / ncpu` is strictly below this.
pub const RETURN_BELOW: f64 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Laptop,
    Cluster,
    Node,
    Deferred,
}

impl Place {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Laptop => "laptop",
            Self::Cluster => "cluster",
            Self::Node => "node",
            Self::Deferred => "deferred",
        }
    }

    pub const ALL: [Self; 4] = [Self::Laptop, Self::Cluster, Self::Node, Self::Deferred];
}

/// The text named no place or reason code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownPlacement(pub String);

impl std::fmt::Display for UnknownPlacement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unknown placement text `{}`", self.0)
    }
}

impl std::error::Error for UnknownPlacement {}

impl std::fmt::Display for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for Place {
    type Err = UnknownPlacement;

    fn from_str(stored: &str) -> std::result::Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|place| place.as_str() == stored)
            .ok_or_else(|| UnknownPlacement(stored.to_string()))
    }
}

/// The reason codes of t08.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReasonCode {
    BelowThreshold,
    LoadOverThreshold,
    SlotWait,
    PlatformBound,
    Pinned,
    NotOptedIn,
    ClusterUnavailable,
    NodeBusy,
    DeferredToCi,
}

impl ReasonCode {
    pub const ALL: [Self; 9] = [
        Self::BelowThreshold,
        Self::LoadOverThreshold,
        Self::SlotWait,
        Self::PlatformBound,
        Self::Pinned,
        Self::NotOptedIn,
        Self::ClusterUnavailable,
        Self::NodeBusy,
        Self::DeferredToCi,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::BelowThreshold => "below-threshold",
            Self::LoadOverThreshold => "load-over-threshold",
            Self::SlotWait => "slot-wait",
            Self::PlatformBound => "platform-bound",
            Self::Pinned => "pinned",
            Self::NotOptedIn => "not-opted-in",
            Self::ClusterUnavailable => "cluster-unavailable",
            Self::NodeBusy => "node-busy",
            Self::DeferredToCi => "deferred-to-ci",
        }
    }
}

impl std::fmt::Display for ReasonCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for ReasonCode {
    type Err = UnknownPlacement;

    fn from_str(stored: &str) -> std::result::Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|code| code.as_str() == stored)
            .ok_or_else(|| UnknownPlacement(stored.to_string()))
    }
}

/// Whether the previous placement decision left the laptop; `Left` keeps a
/// run away until the load falls below [`RETURN_BELOW`] (hysteresis).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviousPlace {
    /// The previous decision stayed on the laptop.
    Stayed,
    /// The previous decision left the laptop.
    Left,
}

/// A gate's `onBusy` policy when the lane quota is full.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnBusy {
    /// Any `onBusy` policy other than `defer`: the gate waits on the cluster.
    Wait,
    /// The gate defers to CI when the lane quota is full.
    Defer,
}

/// One run's place and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placement {
    pub place: Place,
    pub name: Option<String>,
    pub reason: ReasonCode,
    pub detail: String,
}

/// Whitespace and control characters collapse to single spaces, so a record
/// is one line whatever its text.
fn one_line(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

impl Placement {
    /// `place <place> [<name>]  reason <code>: <detail>`.
    pub fn line(&self) -> String {
        let name = self
            .name
            .as_deref()
            .map(one_line)
            .filter(|name| !name.is_empty())
            .map(|name| format!(" {name}"))
            .unwrap_or_default();
        format!(
            "place {}{name}  reason {}: {}",
            self.place.as_str(),
            self.reason.as_str(),
            one_line(&self.detail)
        )
    }

    /// The place a worker run takes today (t08 item 2: none leave until t02
    /// lands). `previous` says whether the previous decision left the laptop. `None`
    /// when `ncpu` is 0 or `load5` is not a usable figure.
    pub fn decide(load5: f64, ncpu: usize, previous: PreviousPlace) -> Option<Self> {
        if ncpu == 0 || !load5.is_finite() || load5 < 0.0 {
            return None;
        }
        let ratio = load5 / ncpu as f64;
        let held_away = match previous {
            PreviousPlace::Left => ratio >= RETURN_BELOW,
            PreviousPlace::Stayed => false,
        };
        let over = ratio >= LEAVE_AT || held_away;
        let limit = LEAVE_AT * ncpu as f64;
        Some(if over {
            Self {
                place: Place::Laptop,
                name: None,
                reason: ReasonCode::NotOptedIn,
                detail: format!(
                    "load5 {load5:.1} of {ncpu} CPUs (limit {limit:.1}); worker runs leave only once t02 lands"
                ),
            }
        } else {
            Self {
                place: Place::Laptop,
                name: None,
                reason: ReasonCode::BelowThreshold,
                detail: format!("load5 {load5:.1} of {ncpu} CPUs (limit {limit:.1})"),
            }
        })
    }

    /// An `x86_64-linux` gate waiting for the lane (t40's decision): the
    /// laptop cannot run it, so it never prints `laptop`. It waits on the
    /// cluster, and defers to CI only when the gate's `onBusy` is `defer`.
    pub fn linux_gate_waiting(on_busy: OnBusy) -> Self {
        match on_busy {
            OnBusy::Defer => Self {
                place: Place::Deferred,
                name: None,
                reason: ReasonCode::DeferredToCi,
                detail: "x86_64-linux gate, lane quota full, CI runs it".into(),
            },
            OnBusy::Wait => Self {
                place: Place::Cluster,
                name: None,
                reason: ReasonCode::ClusterUnavailable,
                detail: "lane quota full, waiting".into(),
            },
        }
    }
}

impl Ledger {
    /// Record where a run took place; a later decision for the run replaces
    /// the row, so a stale `waiting` line does not persist.
    pub fn record_placement(
        &self,
        run: &greenlift_core::ids::RunId,
        placement: &Placement,
    ) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO run_placements (run_id, place, name, reason, detail, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(run_id) DO UPDATE SET
                place = excluded.place, name = excluded.name, reason = excluded.reason,
                detail = excluded.detail, recorded_at = excluded.recorded_at",
                params![
                    run.as_str(),
                    placement.place.as_str(),
                    placement.name,
                    placement.reason.as_str(),
                    placement.detail,
                    self.now()
                ],
            )
            .db()?;
        Ok(())
    }

    /// The run's recorded placement, or `None` for a run with none (one from
    /// before v52, or whose load could not be read). A stored value this
    /// binary does not know reads as `None`, never as a failure of `status`.
    pub fn run_placement(&self, run: &greenlift_core::ids::RunId) -> Result<Option<Placement>> {
        let row = self
            .conn
            .query_row(
                "SELECT place, name, reason, detail FROM run_placements WHERE run_id = ?1",
                params![run.as_str()],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                },
            )
            .optional()
            .db()?;
        Ok(row.and_then(|(place, name, reason, detail)| {
            Some(Placement {
                place: place.parse().ok()?,
                name,
                reason: reason.parse().ok()?,
                detail,
            })
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use greenlift_core::ids::{RunId, TaskId};

    fn decide(load5: f64, ncpu: usize, previous: PreviousPlace) -> Placement {
        Placement::decide(load5, ncpu, previous).expect("a usable load")
    }

    #[test]
    fn t08_examples_print_as_decided() {
        assert_eq!(
            decide(3.1, 12, PreviousPlace::Stayed).line(),
            "place laptop  reason below-threshold: load5 3.1 of 12 CPUs (limit 9.0)"
        );
        let cluster = Placement {
            place: Place::Cluster,
            name: Some("wk-3".into()),
            reason: ReasonCode::LoadOverThreshold,
            detail: "load5 14.2 >= 9.0 (12 CPUs)".into(),
        };
        assert_eq!(
            cluster.line(),
            "place cluster wk-3  reason load-over-threshold: load5 14.2 >= 9.0 (12 CPUs)"
        );
        assert_eq!(
            Placement::linux_gate_waiting(OnBusy::Wait).line(),
            "place cluster  reason cluster-unavailable: lane quota full, waiting"
        );
        assert_eq!(
            Placement::linux_gate_waiting(OnBusy::Defer).line(),
            "place deferred  reason deferred-to-ci: x86_64-linux gate, lane quota full, CI runs it"
        );
    }

    #[test]
    fn the_threshold_and_its_hysteresis_band() {
        assert_eq!(
            decide(6.5, 12, PreviousPlace::Left).reason,
            ReasonCode::NotOptedIn
        );
        assert_eq!(
            decide(5.9, 12, PreviousPlace::Left).reason,
            ReasonCode::BelowThreshold
        );
        assert_eq!(
            decide(6.0, 12, PreviousPlace::Left).reason,
            ReasonCode::NotOptedIn
        );
        assert_eq!(
            decide(6.0, 12, PreviousPlace::Stayed).reason,
            ReasonCode::BelowThreshold
        );
        assert_eq!(
            decide(9.0, 12, PreviousPlace::Stayed).reason,
            ReasonCode::NotOptedIn
        );
        assert_eq!(
            decide(8.9, 12, PreviousPlace::Stayed).reason,
            ReasonCode::BelowThreshold
        );
        assert_eq!(decide(9.0, 12, PreviousPlace::Left).place, Place::Laptop);
    }

    #[test]
    fn an_unusable_input_decides_nothing() {
        assert!(Placement::decide(1.0, 0, PreviousPlace::Stayed).is_none());
        assert!(Placement::decide(f64::NAN, 4, PreviousPlace::Stayed).is_none());
        assert!(Placement::decide(-1.0, 4, PreviousPlace::Stayed).is_none());
    }

    #[test]
    fn a_line_is_one_line_with_no_control_bytes() {
        let p = Placement {
            place: Place::Node,
            name: Some("n\x1b[31m1\n".into()),
            reason: ReasonCode::NodeBusy,
            detail: "a\nb\x1b[0m\tc".into(),
        };
        let line = p.line();
        assert!(!line.chars().any(char::is_control), "{line:?}");
        assert!(line.starts_with("place node n [31m1  reason node-busy: a b [0m c"));
    }

    #[test]
    fn places_round_trip_and_unknown_text_errors() {
        for place in Place::ALL {
            assert_eq!(place.to_string().parse::<Place>(), Ok(place));
        }
        assert!("elsewhere".parse::<Place>().is_err());
        assert!("nope".parse::<ReasonCode>().is_err());
    }

    #[test]
    fn reason_codes_round_trip() {
        for code in ReasonCode::ALL {
            assert_eq!(code.to_string().parse::<ReasonCode>(), Ok(code));
            assert_eq!(
                serde_json::to_string(&code).expect("json"),
                format!("\"{}\"", code.as_str()),
                "the wire spelling is the stored spelling"
            );
        }
    }

    #[test]
    fn a_placement_round_trips_and_a_later_one_replaces_it() {
        let dir = greenlift_core::test_support::short_temp_dir("placement");
        let ledger = Ledger::open(&dir.to_path_buf().join("ledger.sqlite")).expect("ledger");
        let run = RunId::from_stored("run-p");
        ledger
            .insert_run(&run, "/repo", None, &TaskId::from_stored("task-p"), "rk")
            .expect("run");
        assert_eq!(ledger.run_placement(&run).expect("read"), None);
        let first = Placement::linux_gate_waiting(OnBusy::Wait);
        ledger.record_placement(&run, &first).expect("record");
        assert_eq!(ledger.run_placement(&run).expect("read"), Some(first));
        let second = decide(3.0, 12, PreviousPlace::Stayed);
        ledger.record_placement(&run, &second).expect("again");
        assert_eq!(ledger.run_placement(&run).expect("read"), Some(second));
    }

    #[test]
    fn an_unknown_stored_reason_reads_as_none() {
        let dir = greenlift_core::test_support::short_temp_dir("placement-unknown");
        let ledger = Ledger::open(&dir.to_path_buf().join("ledger.sqlite")).expect("ledger");
        let run = RunId::from_stored("run-u");
        ledger
            .conn
            .execute(
                "INSERT INTO run_placements (run_id, place, name, reason, detail, recorded_at)
                 VALUES ('run-u','laptop',NULL,'future-code','d','now')",
                [],
            )
            .expect("insert");
        assert_eq!(ledger.run_placement(&run).expect("read"), None);
    }
}
