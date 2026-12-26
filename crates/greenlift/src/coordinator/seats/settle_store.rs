//! The waiting settles' file, `seat-settles.json` (an-t35): its name, its row
//! format, its holder-kind names, how it is read and how it is written. The
//! [`super::SeatBook`] holds [`PendingSettle`]s and asks this module to
//! `load` and `save` them; it does not know the file's shape.

use std::path::{Path, PathBuf};

use crate::shared_state::{LeaseToken, Principal, PrincipalKind, Reservation, ResourceId};
use greenlift_core::money::MicroUsd;

/// The file the waiting settles survive a restart in, beside the ledger.
pub const SETTLES_FILE: &str = "seat-settles.json";

/// Where a coordinator keeps its waiting settles: beside the ledger it serves.
pub fn settles_path(ledger: &Path) -> PathBuf {
    ledger.with_file_name(SETTLES_FILE)
}

/// One settle waiting for the primary, as `greenlift counter` shows it
/// (an-t35): what it is worth and when it began to wait.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingSettle {
    /// The micro-dollars it will book.
    pub micros: i64,
    /// Unix seconds when it began to wait.
    pub since: i64,
}

/// Why the settles file could not be read by [`waiting_settles`].
#[derive(Debug)]
pub enum WaitingSettlesError {
    /// The file exists and cannot be read.
    Read(std::io::Error),
    /// The file is not a settle list.
    Parse(serde_json::Error),
}

impl std::fmt::Display for WaitingSettlesError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Read(e) => write!(f, "{e}"),
            Self::Parse(e) => write!(f, "not a settle list: {e}"),
        }
    }
}

impl std::error::Error for WaitingSettlesError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read(e) => Some(e),
            Self::Parse(e) => Some(e),
        }
    }
}

/// The settles waiting in `path` (see [`settles_path`]), read without
/// taking them: an absent file is an empty list. Reads the file the coordinator writes, so a settle taken
/// between the write and this read shows as still waiting.
pub fn waiting_settles(path: &Path) -> Result<Vec<WaitingSettle>, WaitingSettlesError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(WaitingSettlesError::Read(e)),
    };
    let file: SettleFile = serde_json::from_str(&text).map_err(WaitingSettlesError::Parse)?;
    Ok(file
        .settles
        .into_iter()
        .map(|row| WaitingSettle {
            micros: row.actual,
            since: row.since,
        })
        .collect())
}

/// Why a `seat-settles.json` is not a settle list.
#[derive(Debug)]
pub(super) enum SettleFileError {
    Io(std::io::Error),
    Json(serde_json::Error),
    HolderKind(String),
}

impl std::fmt::Display for SettleFileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
            Self::Json(e) => write!(f, "{e}"),
            Self::HolderKind(kind) => write!(f, "a settle names the unknown holder kind {kind:?}"),
        }
    }
}

/// What one dispatch spent that the primary has not booked yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PendingSettle {
    pub(super) dispatch: String,
    /// `None`: the dispatch never got a reservation (its reserve failed
    /// after launch); one for zero is made when it is booked.
    pub(super) reservation: Option<Reservation>,
    pub(super) actual: MicroUsd,
    /// Unix seconds when it began to wait.
    pub(super) since: i64,
    pub(super) tries: u32,
}

/// The plain fields of a [`PendingSettle`] in `seat-settles.json`, so no
/// public type gains a derive.
#[derive(serde::Serialize, serde::Deserialize)]
struct SettleRow {
    dispatch: String,
    actual: i64,
    since: i64,
    tries: u32,
    reservation: Option<ReservationRow>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ReservationRow {
    id: String,
    amount: i64,
    node: String,
    seat_dispatch: String,
    holder_kind: String,
    holder_id: String,
    epoch: u64,
    expires_at: Option<i64>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SettleFile {
    settles: Vec<SettleRow>,
}

fn kind_name(kind: PrincipalKind) -> &'static str {
    match kind {
        PrincipalKind::Operator => "operator",
        PrincipalKind::Node => "node",
        PrincipalKind::Task => "task",
    }
}

fn kind_from(name: &str) -> Option<PrincipalKind> {
    match name {
        "operator" => Some(PrincipalKind::Operator),
        "node" => Some(PrincipalKind::Node),
        "task" => Some(PrincipalKind::Task),
        _ => None,
    }
}

impl SettleRow {
    /// `None` for a settle whose reservation is not under a seat (none is).
    fn of(pending: &PendingSettle) -> Option<Self> {
        let reservation = match &pending.reservation {
            None => None,
            Some(reservation) => {
                let ResourceId::Seat { node, dispatch } = &reservation.seat.resource else {
                    return None;
                };
                Some(ReservationRow {
                    id: reservation.id.clone(),
                    amount: reservation.amount.to_micros(),
                    node: node.clone(),
                    seat_dispatch: dispatch.clone(),
                    holder_kind: kind_name(reservation.seat.holder.kind).into(),
                    holder_id: reservation.seat.holder.id.clone(),
                    epoch: reservation.seat.epoch,
                    expires_at: reservation.seat.expires_at,
                })
            }
        };
        Some(Self {
            dispatch: pending.dispatch.clone(),
            actual: pending.actual.to_micros(),
            since: pending.since,
            tries: pending.tries,
            reservation,
        })
    }

    fn into_pending(self) -> Result<PendingSettle, SettleFileError> {
        let reservation = match self.reservation {
            None => None,
            Some(row) => Some(Reservation {
                id: row.id,
                amount: MicroUsd::from_micros(row.amount),
                seat: LeaseToken {
                    resource: ResourceId::Seat {
                        node: row.node,
                        dispatch: row.seat_dispatch,
                    },
                    holder: Principal {
                        kind: kind_from(&row.holder_kind)
                            .ok_or_else(|| SettleFileError::HolderKind(row.holder_kind.clone()))?,
                        id: row.holder_id,
                    },
                    epoch: row.epoch,
                    expires_at: row.expires_at,
                },
            }),
        };
        Ok(PendingSettle {
            dispatch: self.dispatch,
            reservation,
            actual: MicroUsd::from_micros(self.actual),
            since: self.since,
            tries: self.tries,
        })
    }
}
/// Read the settles the file holds: `None` when there is no file.
pub(super) fn load(path: &Path) -> Result<Option<Vec<PendingSettle>>, SettleFileError> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<SettleFile>(&text)
            .map_err(SettleFileError::Json)
            .and_then(|file| {
                file.settles
                    .into_iter()
                    .map(SettleRow::into_pending)
                    .collect::<Result<Vec<_>, _>>()
            })
            .map(Some),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(SettleFileError::Io(e)),
    }
}

/// What [`save`] did with the settles it was given.
pub(super) struct Saved {
    /// How many settles have no seat reservation to write and are not kept.
    pub(super) unsaveable: usize,
    /// The write: owner-only (the rows carry seat tokens), directory
    /// fsynced. An empty list removes the file.
    pub(super) written: std::io::Result<()>,
}

/// Write `settles` to `path`, owner-only, atomically.
pub(super) fn save(path: &Path, settles: &[PendingSettle]) -> Saved {
    if settles.is_empty() {
        let written = match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
        return Saved {
            unsaveable: 0,
            written,
        };
    }
    let rows: Vec<SettleRow> = settles.iter().filter_map(SettleRow::of).collect();
    let unsaveable = settles.len() - rows.len();
    let file = SettleFile { settles: rows };
    let written = serde_json::to_string(&file)
        .map_err(std::io::Error::other)
        .and_then(|json| greenlift_core::fsutil::write_atomic_with_mode(path, &json, Some(0o600)));
    Saved {
        unsaveable,
        written,
    }
}

#[cfg(test)]
mod tests;
