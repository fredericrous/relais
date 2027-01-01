//! One kill switch and one daily spend ceiling for the ticks that share a
//! primary (`docs/plans/2026-12-26-one-switch-and-ceiling.md`).
//!
//! The primary's control row is the switch; `stop.json` and `lifted.json`
//! mirror it for every reader of the local files. Under
//! [`Selection::Local`] each operation is what the local files do alone and
//! nothing is called on the state.
//!
//! Every call runs through [`node::within`] under [`CONTROL_DEADLINE`] and
//! none is made while [`orch::lock`] is held: a person's `stop` waits on that
//! lock. A local file is written after a call only while it still is what it
//! was before the call.
//!
//! The conversions between the row's records and the files' records live
//! here and nowhere else.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use greenlift_core::money::MicroUsd;
use greenlift_programme::programme::orchestrator::{self as orch, Lift, Source, Stop};

use super::node::{self, Unanswered};
use super::{
    ControlSettings, FleetControl, FleetLift, FleetStop, NodeSpend, Selection, Shared, SharedState,
    SharedStateError, StopSource, UtcDay,
};

/// How long one call to the primary may take.
pub const CONTROL_DEADLINE: Duration = Duration::from_secs(3);

/// How many swaps one change to the control row may take.
const SWAP_ATTEMPTS: u32 = 3;

/// Whether the start gate settles the local files or only reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mirror {
    Write,
    /// A dry run.
    ReadOnly,
}

/// The ceiling a `start` asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewCeiling {
    /// None given: today's raised limit, if any, stays.
    Keep,
    /// Today's limit, in micro-USD.
    Today(i64),
    /// The standing limit of every node and every day, in micro-USD.
    EveryDay(i64),
}

/// What a `start` asks of the switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartRequest<'a> {
    /// UTC `YYYY-MM-DD`.
    pub day: &'a str,
    /// The day's measured spend, micro-USD.
    pub spend_micros: i64,
    pub ceiling: NewCeiling,
}

/// What a `start` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Started {
    /// The stop that was lifted; `None` when nothing was stopped.
    pub lifted: Option<Stop>,
    /// A stop newer than the one `start` read, which stays.
    pub still_stopped: Option<Stop>,
}

/// Whether a shared stop was marked so in this node's file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// No primary: the file is all there is.
    NodeDecides,
    Marked,
    /// The file holds another stop, or none, and stays as it is.
    Kept,
}

/// What a trip came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trip {
    /// The spend does not pass the figure in force.
    Under,
    AlreadyStopped(Stop),
    Tripped(Stop),
}

/// The day's spend of the fleet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaySpend {
    pub nodes: Vec<NodeSpend>,
    pub sum: MicroUsd,
}

/// Why the primary did not answer, or the record could not be sent.
#[derive(Debug)]
pub enum Cause {
    Shared(SharedStateError),
    Unanswered(Unanswered),
    /// The host has no usable name, so this node cannot be told apart.
    NoNodeName,
    /// Only a shared primary keeps a standing ceiling.
    NoSharedPrimary,
    /// A local record that the control row cannot hold.
    Unshareable(String),
}

impl std::fmt::Display for Cause {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Cause::Shared(error) => write!(f, "{error}"),
            Cause::Unanswered(unanswered) => write!(f, "{unanswered}"),
            Cause::NoNodeName => write!(f, "this host has no usable name"),
            Cause::NoSharedPrimary => write!(f, "there is no shared primary"),
            Cause::Unshareable(why) => write!(f, "{why}"),
        }
    }
}

/// What of this node's orchestrator directory an operation needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalFile {
    Stop,
    Lift,
    Lock,
}

/// Why a switch operation did not do what it was asked.
#[derive(Debug)]
pub enum SwitchError {
    /// The primary did not take it.
    NotTaken(Cause),
    /// A swap got no answer and the row could not show whether it landed.
    OutcomeUnknown(Cause),
    /// The control row changed under every attempt.
    KeptChanging,
    /// A file of this node's orchestrator directory could not be written, or
    /// its lock taken. On a shared primary the row already holds the change.
    Local { file: LocalFile, cause: io::Error },
}

impl std::fmt::Display for SwitchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SwitchError::NotTaken(cause) => write!(f, "{cause}"),
            SwitchError::OutcomeUnknown(cause) => {
                write!(f, "the outcome on the primary is unknown: {cause}")
            }
            SwitchError::KeptChanging => write!(
                f,
                "the fleet control row kept changing over {SWAP_ATTEMPTS} attempts"
            ),
            SwitchError::Local { file, cause } => match file {
                LocalFile::Stop => write!(f, "cannot write the stop file: {cause}"),
                LocalFile::Lift => write!(f, "cannot write the lift record: {cause}"),
                LocalFile::Lock => write!(f, "cannot take the orchestrator lock: {cause}"),
            },
        }
    }
}

impl std::error::Error for SwitchError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SwitchError::NotTaken(Cause::Shared(error))
            | SwitchError::OutcomeUnknown(Cause::Shared(error)) => Some(error),
            SwitchError::Local { cause, .. } => Some(cause),
            SwitchError::NotTaken(_)
            | SwitchError::OutcomeUnknown(_)
            | SwitchError::KeptChanging => None,
        }
    }
}

fn local(file: LocalFile) -> impl FnOnce(io::Error) -> SwitchError {
    move |cause| SwitchError::Local { file, cause }
}

/// A file as it was at one moment.
#[derive(Debug, PartialEq, Eq)]
struct Snapshot(Result<Option<Vec<u8>>, io::ErrorKind>);

fn snapshot(path: PathBuf) -> Snapshot {
    Snapshot(match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.kind()),
    })
}

fn unix_seconds(at: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(at)
        .ok()
        .map(|at| at.timestamp())
}

/// Two records are one stop when who and when (to the second) agree. A time
/// that cannot be read agrees with none.
fn same_stop(a: &Stop, b: &Stop) -> bool {
    let at = unix_seconds(&a.at);
    a.source == b.source && at.is_some() && at == unix_seconds(&b.at)
}

fn utc_day(day: &str) -> Result<UtcDay, Cause> {
    UtcDay::parse(day).map_err(Cause::Shared)
}

fn stop_from_row(stop: &FleetStop) -> Stop {
    Stop {
        source: match stop.source {
            StopSource::Person => Source::Person,
            StopSource::Ceiling => Source::Ceiling,
        },
        reason: orch::sanitize_reason(&stop.reason),
        at: chrono::DateTime::from_timestamp(stop.at, 0)
            .map(|at| at.to_rfc3339())
            .unwrap_or_default(),
        day: stop.day.to_string(),
        spend_micros: stop.spend.map(MicroUsd::to_micros),
        ceiling_micros: stop.ceiling.map(MicroUsd::to_micros),
        shared: true,
    }
}

fn stop_to_row(stop: &Stop) -> Result<FleetStop, Cause> {
    let source = match stop.source {
        Source::Person => StopSource::Person,
        Source::Ceiling => StopSource::Ceiling,
        Source::Unreadable | Source::Unread => {
            return Err(Cause::Unshareable(format!(
                "a stop that is {} has no shared form",
                stop.source.word()
            )))
        }
    };
    let at = unix_seconds(&stop.at)
        .ok_or_else(|| Cause::Unshareable(format!("{:?} is not an RFC 3339 time", stop.at)))?;
    Ok(FleetStop {
        source,
        reason: stop.reason.clone(),
        at,
        day: utc_day(&stop.day)?,
        spend: stop.spend_micros.map(MicroUsd::from_micros),
        ceiling: stop.ceiling_micros.map(MicroUsd::from_micros),
    })
}

fn lift_from_row(lift: &FleetLift) -> Lift {
    Lift {
        day: lift.day.to_string(),
        spend_micros: lift.spend.to_micros(),
        ceiling_micros: lift.ceiling.map(MicroUsd::to_micros),
    }
}

/// The row's lift when it is `day`'s.
fn lift_of(settings: &ControlSettings, day: &str) -> Option<Lift> {
    settings
        .lift
        .as_ref()
        .map(lift_from_row)
        .filter(|lift| lift.day == day)
}

/// What a refresh does to `stop.json`.
enum Settle {
    Write(Stop),
    Remove,
    Leave,
}

/// The plan's table: the row's stop against this node's file.
fn settle(row: Option<&Stop>, file: Option<&Stop>) -> Settle {
    match (row, file) {
        (Some(row), None) => Settle::Write(row.clone()),
        (_, Some(file)) if file.source == Source::Unreadable => Settle::Leave,
        (Some(row), Some(file)) if file.shared && file != row => Settle::Write(row.clone()),
        (Some(row), Some(file)) if !file.shared && same_stop(row, file) => Settle::Write(Stop {
            shared: true,
            ..file.clone()
        }),
        (None, Some(file)) if file.shared => Settle::Remove,
        _ => Settle::Leave,
    }
}

/// What a `start` made of the row.
struct RowLift {
    /// The stop it lifts, the row's before this node's own.
    lifted: Option<Stop>,
    /// The row's stop newer than the one first read, which stays.
    newer: Option<Stop>,
    /// The lift written; `None` when the row was left as it is.
    lift: Option<Lift>,
}

/// The switch of the fleet this node is part of.
pub struct FleetSwitch {
    state: Arc<dyn SharedState>,
    /// `None`: an external state on a host with no usable name.
    node: Option<String>,
    deadline: Duration,
}

impl FleetSwitch {
    /// `host` is the OS's host name, judged as [`node::seat_holder`] judges it.
    pub fn new(state: Arc<dyn SharedState>, host: Option<String>) -> Self {
        let node = node::seat_holder(state.selection(), host).map(|holder| holder.id);
        Self {
            state,
            node,
            deadline: CONTROL_DEADLINE,
        }
    }

    /// The same switch with another deadline than [`CONTROL_DEADLINE`].
    pub fn with_deadline(self, deadline: Duration) -> Self {
        Self { deadline, ..self }
    }

    /// Whether nodes share this switch through a primary.
    pub fn is_shared(&self) -> bool {
        self.state.selection() == Selection::External
    }

    fn call<T: Send + 'static>(
        &self,
        call: impl FnOnce(&dyn SharedState) -> Result<T, SharedStateError> + Send + 'static,
    ) -> Result<T, Cause> {
        if self.node.is_none() {
            return Err(Cause::NoNodeName);
        }
        node::within(&self.state, self.deadline, call)
            .map_err(Cause::Unanswered)?
            .map_err(Cause::Shared)
    }

    fn read_row(&self) -> Result<Shared<FleetControl>, Cause> {
        self.call(|state| state.fleet_control())
    }

    /// Change the control row: `judge` says what the row is to hold (`None`:
    /// leave it) and what that means. A conflict, or a swap with no answer,
    /// reads again and judges again, [`SWAP_ATTEMPTS`] swaps at most.
    fn change_row<V>(
        &self,
        mut judge: impl FnMut(&ControlSettings) -> Result<(Option<ControlSettings>, V), Cause>,
    ) -> Result<Shared<V>, SwitchError> {
        let mut row = match self.read_row().map_err(SwitchError::NotTaken)? {
            Shared::NodeDecides => return Ok(Shared::NodeDecides),
            Shared::Shared(row) => row,
        };
        // Set once a swap may have landed unheard.
        let mut doubt: Option<Cause> = None;
        for _ in 0..SWAP_ATTEMPTS {
            let (wanted, outcome) = judge(&row.settings).map_err(SwitchError::NotTaken)?;
            let Some(wanted) = wanted else {
                return Ok(Shared::Shared(outcome));
            };
            let (expected, settings) = (row.revision, wanted.clone());
            match self.call(move |state| state.swap_fleet_control(expected, &settings)) {
                Ok(Shared::Shared(_)) => return Ok(Shared::Shared(outcome)),
                Ok(Shared::NodeDecides) => return Ok(Shared::NodeDecides),
                Err(Cause::Shared(SharedStateError::CasConflict { .. })) => {}
                Err(
                    cause @ (Cause::Unanswered(_)
                    | Cause::Shared(SharedStateError::Unreachable { .. })),
                ) => doubt = Some(cause),
                Err(cause) => {
                    return Err(match doubt {
                        Some(unheard) => SwitchError::OutcomeUnknown(unheard),
                        None => SwitchError::NotTaken(cause),
                    })
                }
            }
            row = match self.read_row() {
                Ok(Shared::Shared(row)) => row,
                Ok(Shared::NodeDecides) => return Ok(Shared::NodeDecides),
                Err(cause) => {
                    return Err(match doubt {
                        Some(unheard) => SwitchError::OutcomeUnknown(unheard),
                        None => SwitchError::NotTaken(cause),
                    })
                }
            };
            if doubt.is_some() && row.settings == wanted {
                return Ok(Shared::Shared(outcome));
            }
        }
        Err(match doubt {
            Some(unheard) => SwitchError::OutcomeUnknown(unheard),
            None => SwitchError::KeptChanging,
        })
    }

    /// The start gate. Reads the row, settles `stop.json` and today's lift
    /// (under [`Mirror::Write`]) and answers the stop in force. A primary
    /// that does not answer is a stop of source [`Source::Unread`] and no
    /// file is touched.
    #[deny(clippy::print_stderr)]
    pub fn stopped(&self, state_dir: &Path, mirror: Mirror) -> Option<Stop> {
        use std::io::Write as _;
        if !self.is_shared() {
            return orch::stopped(state_dir);
        }
        let stop_before = snapshot(orch::stop_path(state_dir));
        let lift_before = snapshot(orch::lift_path(state_dir));
        let settings = match self.read_row() {
            Ok(Shared::Shared(row)) => row.settings,
            Ok(Shared::NodeDecides) => return orch::stopped(state_dir),
            Err(cause) => return Some(Stop::unread(&cause.to_string())),
        };
        let row = settings.stop.as_ref().map(stop_from_row);
        let lock = match mirror {
            Mirror::ReadOnly => None,
            Mirror::Write => orch::lock(state_dir)
                .inspect_err(|error| {
                    let line = format!("greenlift: the shared switch was not mirrored: {error}");
                    let _ = writeln!(std::io::stderr(), "{line}"); // stderr closed: nobody to tell
                })
                .ok(),
        };
        if snapshot(orch::stop_path(state_dir)) != stop_before {
            return orch::stopped(state_dir).or(row);
        }
        let file = orch::stopped(state_dir);
        // Unsettled for want of the lock: either record stops the gate.
        if mirror == Mirror::Write && lock.is_none() {
            return file.or(row);
        }
        let settled = settle(row.as_ref(), file.as_ref());
        if lock.is_some() {
            let written = match &settled {
                Settle::Write(stop) => orch::write_stop(state_dir, stop),
                Settle::Remove => orch::remove_stop(state_dir),
                Settle::Leave => Ok(()),
            };
            if let Err(error) = written {
                let line = format!("greenlift: the shared stop was not mirrored: {error}");
                let _ = writeln!(std::io::stderr(), "{line}"); // stderr closed: nobody to tell
            }
            if snapshot(orch::lift_path(state_dir)) == lift_before {
                if let Err(error) = mirror_lift(state_dir, &settings) {
                    let line = format!("greenlift: the shared lift was not mirrored: {error}");
                    let _ = writeln!(std::io::stderr(), "{line}"); // stderr closed: nobody to tell
                }
            }
        }
        match settled {
            Settle::Write(stop) => Some(stop),
            Settle::Remove => None,
            Settle::Leave => file,
        }
    }

    /// Put a stop this node already wrote on the primary, then mark the file
    /// shared.
    pub fn share_stop(&self, state_dir: &Path, stop: &Stop) -> Result<Mark, SwitchError> {
        if !self.is_shared() {
            return Ok(Mark::NodeDecides);
        }
        let wanted = stop_to_row(stop).map_err(SwitchError::NotTaken)?;
        let swapped = self.change_row(|settings| {
            let held = settings.stop.as_ref() == Some(&wanted);
            let next = (!held).then(|| ControlSettings {
                stop: Some(wanted.clone()),
                ..settings.clone()
            });
            Ok((next, ()))
        })?;
        if swapped == Shared::NodeDecides {
            return Ok(Mark::NodeDecides);
        }
        let _lock = orch::lock(state_dir).map_err(local(LocalFile::Lock))?;
        match orch::stopped(state_dir) {
            Some(file) if file.source != Source::Unreadable && same_stop(&file, stop) => {
                let marked = Stop {
                    shared: true,
                    ..file
                };
                orch::write_stop(state_dir, &marked).map_err(local(LocalFile::Stop))?;
                Ok(Mark::Marked)
            }
            _ => Ok(Mark::Kept),
        }
    }

    /// The `start` half: lift what is stopped, on the row and then here.
    pub fn lift(
        &self,
        state_dir: &Path,
        request: StartRequest<'_>,
    ) -> Result<Started, SwitchError> {
        if !self.is_shared() {
            return lift_alone(state_dir, request);
        }
        let stop_before = snapshot(orch::stop_path(state_dir));
        let lift_before = snapshot(orch::lift_path(state_dir));
        let file = orch::stopped(state_dir);
        let day = utc_day(request.day).map_err(SwitchError::NotTaken)?;
        // The row's stop as first read: the only one this `start` may clear.
        let mut first: Option<Option<FleetStop>> = None;
        let changed = self.change_row(|settings| {
            let read = first.get_or_insert_with(|| settings.stop.clone());
            let read_stop = read.as_ref().map(stop_from_row);
            // Compared as the row holds them: a time this node cannot read
            // still agrees with itself.
            let newer = settings.stop.as_ref().filter(|now| {
                !read
                    .as_ref()
                    .is_some_and(|read| read.source == now.source && read.at == now.at)
            });
            let lifted = read_stop.clone().or_else(|| file.clone());
            if lifted.is_none() && request.ceiling == NewCeiling::Keep {
                let untouched = RowLift {
                    lifted: None,
                    newer: newer.map(stop_from_row),
                    lift: None,
                };
                return Ok((None, untouched));
            }
            let allowed = [read_stop.as_ref(), file.as_ref()]
                .into_iter()
                .flatten()
                .filter_map(|stop| stop.spend_micros)
                .fold(request.spend_micros, i64::max);
            let kept = lift_of(settings, request.day).and_then(|lift| lift.ceiling_micros);
            let (today, standing) = match request.ceiling {
                NewCeiling::Keep => (kept.map(MicroUsd::from_micros), settings.ceiling),
                NewCeiling::Today(limit) => (Some(MicroUsd::from_micros(limit)), settings.ceiling),
                NewCeiling::EveryDay(limit) => (None, Some(MicroUsd::from_micros(limit))),
            };
            let lift = FleetLift {
                day,
                spend: MicroUsd::from_micros(allowed),
                ceiling: today,
            };
            let row_lift = RowLift {
                lifted,
                newer: newer.map(stop_from_row),
                lift: Some(lift_from_row(&lift)),
            };
            let next = ControlSettings {
                stop: newer.cloned(),
                ceiling: standing,
                lift: Some(lift),
            };
            Ok((Some(next), row_lift))
        })?;
        let RowLift {
            lifted,
            newer,
            lift,
        } = match changed {
            Shared::NodeDecides => return lift_alone(state_dir, request),
            Shared::Shared(row_lift) => row_lift,
        };
        let Some(lift) = lift else {
            return Ok(Started {
                lifted: None,
                still_stopped: newer,
            });
        };
        let _lock = orch::lock(state_dir).map_err(local(LocalFile::Lock))?;
        if snapshot(orch::lift_path(state_dir)) == lift_before {
            orch::write_lift(state_dir, &lift).map_err(local(LocalFile::Lift))?;
        }
        // A gate of this node may have mirrored the lifted stop meanwhile.
        let mirrored = orch::stopped(state_dir)
            .zip(lifted.as_ref())
            .is_some_and(|(now, lifted)| now.shared && same_stop(&now, lifted));
        let still_stopped = if mirrored || snapshot(orch::stop_path(state_dir)) == stop_before {
            match &newer {
                Some(stop) => orch::write_stop(state_dir, stop),
                None => orch::remove_stop(state_dir),
            }
            .map_err(local(LocalFile::Stop))?;
            newer
        } else {
            orch::stopped(state_dir).or(newer)
        };
        Ok(Started {
            lifted,
            still_stopped,
        })
    }

    /// Record this node's spend of `day` and read every node's.
    pub fn day_spend(&self, day: &str, own: MicroUsd) -> Result<Shared<DaySpend>, SwitchError> {
        if !self.is_shared() {
            return Ok(Shared::NodeDecides);
        }
        let day = utc_day(day).map_err(SwitchError::NotTaken)?;
        let Some(node) = self.node.clone() else {
            return Err(SwitchError::NotTaken(Cause::NoNodeName));
        };
        let recorded = self
            .call(move |state| state.record_day_spend(&node, &day, own))
            .map_err(SwitchError::NotTaken)?;
        if recorded == Shared::NodeDecides {
            return Ok(Shared::NodeDecides);
        }
        let nodes = self
            .call(move |state| state.fleet_day_spend(&day))
            .map_err(SwitchError::NotTaken)?;
        Ok(match nodes {
            Shared::NodeDecides => Shared::NodeDecides,
            Shared::Shared(nodes) => {
                let sum = nodes
                    .iter()
                    .fold(MicroUsd::ZERO, |sum, node| sum.saturating_add(node.spent));
                Shared::Shared(DaySpend { nodes, sum })
            }
        })
    }

    /// The standing ceiling in micro-USD. An empty one is filled from
    /// `stated`, this node's stated budget; a set one is never replaced.
    pub fn ceiling(&self, stated: Option<i64>) -> Result<Shared<Option<i64>>, SwitchError> {
        if !self.is_shared() {
            return Ok(Shared::NodeDecides);
        }
        self.change_row(|settings| {
            let seed = stated.filter(|micros| *micros >= 0 && settings.ceiling.is_none());
            let next = seed.map(|micros| ControlSettings {
                ceiling: Some(MicroUsd::from_micros(micros)),
                ..settings.clone()
            });
            let standing = settings.ceiling.map(MicroUsd::to_micros).or(seed);
            Ok((next, standing))
        })
    }

    /// Stop the fleet when the day's spend `sum` passes the figure in force:
    /// today's lift, else the standing ceiling, else `limit`. The
    /// `kill_switch_tripped` event is appended before the first swap.
    pub fn trip(
        &self,
        state_dir: &Path,
        sum: i64,
        limit: i64,
        day: &str,
    ) -> Result<Trip, SwitchError> {
        if !self.is_shared() {
            return trip_alone(state_dir, sum, limit, day);
        }
        let stop_before = snapshot(orch::stop_path(state_dir));
        // Its time is kept from the first judgement that trips, so a swap of
        // ours that landed unheard is recognised.
        let mut ours: Option<Stop> = None;
        let changed = self.change_row(|settings| {
            if let Some(held) = &settings.stop {
                let held = stop_from_row(held);
                let trip = if ours.as_ref().is_some_and(|ours| same_stop(ours, &held)) {
                    Trip::Tripped(held)
                } else {
                    Trip::AlreadyStopped(held)
                };
                return Ok((None, trip));
            }
            let standing = settings.ceiling.map_or(limit, MicroUsd::to_micros);
            let lift = lift_of(settings, day);
            if !orch::trips(sum, standing, lift.as_ref()) {
                return Ok((None, Trip::Under));
            }
            let in_force = lift.and_then(|l| l.ceiling_micros).unwrap_or(standing);
            let at = ours.as_ref().map(|built| built.at.clone());
            let first_trip = at.is_none();
            let built = orch::ceiling_stop(
                sum,
                in_force,
                at.unwrap_or_else(orch::now_rfc3339),
                day.to_string(),
            );
            if first_trip {
                append_trip(state_dir, &built);
            }
            let next = ControlSettings {
                stop: Some(stop_to_row(&built)?),
                ..settings.clone()
            };
            let shared = Stop {
                shared: true,
                ..built.clone()
            };
            ours = Some(built);
            Ok((Some(next), Trip::Tripped(shared)))
        })?;
        let trip = match changed {
            Shared::NodeDecides => return trip_alone(state_dir, sum, limit, day),
            Shared::Shared(trip) => trip,
        };
        if let Trip::Tripped(stop) = &trip {
            let _lock = orch::lock(state_dir).map_err(local(LocalFile::Lock))?;
            let alone = orch::stopped(state_dir).is_some_and(|file| !file.shared);
            if !alone && snapshot(orch::stop_path(state_dir)) == stop_before {
                orch::write_stop(state_dir, stop).map_err(local(LocalFile::Stop))?;
            }
        }
        Ok(trip)
    }
}

/// Today's local lift follows the row's. The caller holds the lock.
fn mirror_lift(state_dir: &Path, settings: &ControlSettings) -> io::Result<()> {
    let today = orch::today();
    let file = orch::read_lift(state_dir, &today);
    match lift_of(settings, &today) {
        Some(row) if file.as_ref() != Some(&row) => orch::write_lift(state_dir, &row),
        None if file.is_some() => orch::remove_lift(state_dir),
        Some(_) | None => Ok(()),
    }
}

#[deny(clippy::print_stderr)]
fn append_trip(state_dir: &Path, stop: &Stop) {
    use std::io::Write as _;
    if let Err(error) = orch::append_event(state_dir, Source::Ceiling, &stop.reason) {
        let line = format!(
            "greenlift: could not append the kill-switch event ({error}): the kill-switch watcher will not see this trip"
        );
        let _ = writeln!(std::io::stderr(), "{line}"); // stderr closed: nobody to tell
    }
}

/// `start` with no primary: the local files alone.
fn lift_alone(state_dir: &Path, request: StartRequest<'_>) -> Result<Started, SwitchError> {
    let ceiling = match request.ceiling {
        NewCeiling::Keep => None,
        NewCeiling::Today(limit) => Some(limit),
        NewCeiling::EveryDay(_) => {
            return Err(SwitchError::NotTaken(Cause::NoSharedPrimary));
        }
    };
    let _lock = orch::lock(state_dir).map_err(local(LocalFile::Lock))?;
    let stop = orch::stopped(state_dir);
    if stop.is_some() || ceiling.is_some() {
        let tripped_at = stop.as_ref().and_then(|stop| stop.spend_micros);
        let lift = Lift {
            day: request.day.to_string(),
            spend_micros: request.spend_micros.max(tripped_at.unwrap_or(0)),
            ceiling_micros: ceiling,
        };
        orch::write_lift(state_dir, &lift).map_err(local(LocalFile::Lift))?;
    }
    if stop.is_some() {
        orch::remove_stop(state_dir).map_err(local(LocalFile::Stop))?;
    }
    Ok(Started {
        lifted: stop,
        still_stopped: None,
    })
}

/// A trip with no primary: the local files alone.
fn trip_alone(state_dir: &Path, sum: i64, limit: i64, day: &str) -> Result<Trip, SwitchError> {
    let _lock = orch::lock(state_dir).map_err(local(LocalFile::Lock))?;
    if let Some(stop) = orch::stopped(state_dir) {
        return Ok(Trip::AlreadyStopped(stop));
    }
    let lift = orch::read_lift(state_dir, day);
    if !orch::trips(sum, limit, lift.as_ref()) {
        return Ok(Trip::Under);
    }
    let in_force = lift.and_then(|l| l.ceiling_micros).unwrap_or(limit);
    let stop = orch::ceiling_stop(sum, in_force, orch::now_rfc3339(), day.to_string());
    append_trip(state_dir, &stop);
    orch::write_stop(state_dir, &stop).map_err(local(LocalFile::Stop))?;
    Ok(Trip::Tripped(stop))
}
