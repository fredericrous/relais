// holds-until: 2027-01-14 — 30-day growth over the greenspotter-size limit of 200 lines, until the window passes the drive-only and spend-ceiling additions
//! `greenlift orchestrator stop | start`: the person's kill switch for every
//! tick-driven session start and resume, and the spend measure the daily
//! ceiling reads (ticket t23). The records and decisions live in
//! [`greenlift_programme::programme::orchestrator`]; this module does the ledger and
//! transcript work, which the library does not.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use clap::Subcommand;
use greenlift::shared_state::switch::{
    DaySpend, FleetSwitch, LocalFile, Mark, Mirror, NewCeiling, StartRequest, Started, SwitchError,
    Trip,
};
use greenlift::shared_state::Shared;
use greenlift_core::money::{CostCompleteness, MicroUsd};
use greenlift_core::paths;
use greenlift_programme::programme::budget;
use greenlift_programme::programme::launch::record::{self, LaunchRecord};
use greenlift_programme::programme::orchestrator::{self as orch, Source, Spend, Stop};

mod actor;
mod resumed;

use super::ctx::out_line;
use super::ctx::{fleet_switch, load_price_table, open_ledger};
use super::outcome::{operational, CliError, CliOutcome};
use super::report::import_session;
use greenlift_core::orchestration::PriceTable;

#[derive(Subcommand)]
pub(crate) enum OrchestratorCommand {
    /// Stop every tick-driven session start and resume. Running sessions
    /// and their claims are left alone; alerts still flow. Where nodes share
    /// a primary it stops them all; exit 3 when the stop is not complete on the
    /// primary and on this node, and stderr says which.
    Stop {
        /// Why, printed and kept in the stop file (default: stopped by the
        /// person).
        #[arg(long)]
        reason: Option<String>,
    },
    /// Lift the stop. With `--ceiling-micros`, also raise today's spend
    /// ceiling to that many micro-USD. On notional (subscription) spend it
    /// replaces today's share of the week only; the 5-hour window still holds.
    /// Where nodes share a primary it lifts the stop on them all; exit 3 when
    /// that is not complete on the primary and on this node, or a newer stop
    /// stays, and stderr says which.
    Start {
        /// The new spend ceiling, in micro-USD (1000000 is 1 USD), for today only
        /// unless `--every-day` is given. Where nodes share a primary, raising
        /// the ceiling resets every node's budget step: this node's at once, each
        /// other node's at its next tick, measured again against the new figure.
        /// A node on notional (subscription) spend resets only for a raise made
        /// without `--every-day`. A node on its own state is unaffected by
        /// another node's raise.
        #[arg(long = "ceiling-micros", verbatim_doc_comment)]
        ceiling_micros: Option<i64>,
        /// Keep `--ceiling-micros` as the ceiling of every day, on every node
        /// that shares a primary.
        ///
        /// A tick already running on this node may still use the old ceiling
        /// once. The next tick corrects the budget step; nothing to do.
        #[arg(long = "every-day", requires = "ceiling_micros", verbatim_doc_comment)]
        every_day: bool,
    },
}

pub(crate) fn orchestrator_command(cmd: &OrchestratorCommand) -> Result<CliOutcome, CliError> {
    let state_dir = paths::state_dir().map_err(CliError::Home)?;
    let switch = || super::ctx::shared_state().map(fleet_switch);
    match cmd {
        OrchestratorCommand::Stop { reason } => stop(&state_dir, reason.as_deref(), switch),
        OrchestratorCommand::Start {
            ceiling_micros,
            every_day,
        } => {
            let ceiling = new_ceiling(*ceiling_micros, *every_day)?;
            let deployment = budget::deployment(&|name| std::env::var(name).ok());
            // On notional the window figures are printed, so the spend is
            // always read; a new ceiling is decided on the spend of now.
            let read = |state_dir: &Path, now| match ceiling {
                NewCeiling::Keep => recorded_or_measured(state_dir, load_price_table, now),
                NewCeiling::Today(_) | NewCeiling::EveryDay(_) => {
                    measure_now(state_dir, load_price_table, now)
                }
            };
            start(&state_dir, ceiling, &deployment, &read, &switch()?)
        }
    }
}

fn new_ceiling(ceiling_micros: Option<i64>, every_day: bool) -> Result<NewCeiling, CliError> {
    match ceiling_micros {
        Some(micros) if micros < 0 => Err(CliError::Usage {
            detail: "--ceiling-micros is a number of micro-USD and cannot be negative".into(),
        }),
        Some(micros) if every_day => Ok(NewCeiling::EveryDay(micros)),
        Some(micros) => Ok(NewCeiling::Today(micros)),
        None => Ok(NewCeiling::Keep),
    }
}

/// What the local half of `stop` wrote or found.
enum StoppedHere {
    Wrote(Stop),
    Already(Stop),
}

fn person_stop(reason: &str) -> Stop {
    Stop {
        source: Source::Person,
        reason: reason.to_string(),
        at: orch::now_rfc3339(),
        day: orch::today(),
        spend_micros: None,
        ceiling_micros: None,
        shared: false,
    }
}

/// The event first: a crash after it leaves an event and no stop, and the
/// next trip writes the stop again. A failed append never holds the stop
/// back: the switch engages first.
fn append_person_event(state_dir: &Path, reason: &str) {
    if let Err(error) = orch::append_event(state_dir, Source::Person, reason) {
        crate::cli::ctx::say(format_args!(
            "greenlift: could not append the kill-switch event: {error}"
        ));
    }
}

fn stop_here(state_dir: &Path, reason: &str) -> Result<StoppedHere, CliError> {
    let _lock = operational(orch::lock(state_dir), "orchestrator stop: the lock")?;
    if let Some(existing) = orch::stopped(state_dir) {
        return Ok(StoppedHere::Already(existing));
    }
    append_person_event(state_dir, reason);
    let stop = person_stop(reason);
    operational(
        orch::write_stop(state_dir, &stop),
        "orchestrator stop: the stop file",
    )?;
    Ok(StoppedHere::Wrote(stop))
}

/// The line of a stop that holds, `scope` naming who obeys it.
fn say_stopped(here: &StoppedHere, scope: &str) {
    match here {
        StoppedHere::Wrote(stop) => out_line!(
            "orchestrator stopped (person){scope}: {}. Lift with: greenlift orchestrator start",
            stop.reason
        ),
        StoppedHere::Already(existing) => {
            out_line!("already stopped ({}){scope}", existing.source.word())
        }
    }
}

/// The local file is written first, before the shared state is even built;
/// then the stop goes to the primary.
fn stop(
    state_dir: &Path,
    reason: Option<&str>,
    switch: impl FnOnce() -> Result<FleetSwitch, CliError>,
) -> Result<CliOutcome, CliError> {
    let reason = orch::sanitize_reason(reason.unwrap_or("stopped by the person"));
    let here = stop_here(state_dir, &reason)?;
    let switch = match switch() {
        Ok(switch) => switch,
        Err(error) => {
            return Ok(run_again(
                &format!("stopped on this node only: {error}"),
                "greenlift orchestrator stop",
            ))
        }
    };
    if !switch.is_shared() {
        say_stopped(&here, "");
        return Ok(CliOutcome::Accepted);
    }
    // An unreadable file has no shared form: it stays, and a person's stop
    // goes to the primary.
    let here = match here {
        StoppedHere::Already(existing) if existing.source == Source::Unreadable => {
            append_person_event(state_dir, &reason);
            StoppedHere::Wrote(person_stop(&reason))
        }
        other => other,
    };
    let (StoppedHere::Wrote(wanted) | StoppedHere::Already(wanted)) = &here;
    let said = match switch.share_stop(state_dir, wanted) {
        Ok(Mark::NodeDecides) => {
            say_stopped(&here, "");
            return Ok(CliOutcome::Accepted);
        }
        Ok(Mark::Marked | Mark::Kept) => {
            say_stopped(&here, " on every node");
            return Ok(CliOutcome::Accepted);
        }
        Err(error @ SwitchError::NotTaken(_)) => format!("stopped on this node only: {error}"),
        Err(error @ (SwitchError::OutcomeUnknown(_) | SwitchError::KeptChanging)) => {
            format!("stopped: {error}")
        }
        // The primary took it; only this node's mark is missing.
        Err(error @ SwitchError::Local { .. }) => format!("stopped on every node, but {error}"),
    };
    Ok(run_again(&said, "greenlift orchestrator stop"))
}

/// The stderr lines of a command the primary did not complete, exit 3.
fn run_again(said: &str, command: &str) -> CliOutcome {
    crate::cli::ctx::say(said);
    crate::cli::ctx::say(format_args!("run again: {command}"));
    CliOutcome::Blocked
}

/// `start` with the flags it was given.
fn start_line(ceiling: NewCeiling) -> String {
    let command = "greenlift orchestrator start";
    match ceiling {
        NewCeiling::Keep => command.to_string(),
        NewCeiling::Today(limit) => format!("{command} --ceiling-micros {limit}"),
        NewCeiling::EveryDay(limit) => format!("{command} --ceiling-micros {limit} --every-day"),
    }
}

/// A local file `start` could not write, as it has always been reported.
fn start_write_error(file: LocalFile, cause: std::io::Error) -> CliError {
    CliError::Operational {
        operation: match file {
            LocalFile::Stop => "orchestrator start: the stop file",
            LocalFile::Lift => "orchestrator start: the lift record",
            LocalFile::Lock => "orchestrator start: the lock",
        },
        cause: Box::new(cause),
    }
}

/// How `start` reads this node's spend.
type SpendRead<'a> = &'a dyn Fn(&Path, chrono::DateTime<chrono::Utc>) -> Result<Spend, CliError>;

fn start(
    state_dir: &Path,
    ceiling: NewCeiling,
    deployment: &budget::Deployment,
    read: SpendRead<'_>,
    switch: &FleetSwitch,
) -> Result<CliOutcome, CliError> {
    let shared = switch.is_shared();
    if !shared && matches!(ceiling, NewCeiling::EveryDay(_)) {
        return Err(CliError::Usage {
            detail: format!(
                "--every-day sets the ceiling of the nodes that share a primary; on this node set {}",
                budget::BUDGET_ENV
            ),
        });
    }
    let now = chrono::Utc::now();
    let today = orch::today();
    // The spend is measured before the lock: an import can take a while, and
    // a person's stop must not wait on it. Only the lifted stop and the lift
    // record are written under the lock.
    let needed = shared
        || ceiling != NewCeiling::Keep
        || orch::stopped(state_dir).is_some()
        || deployment.windows.is_some();
    // A spend that cannot be measured never keeps a stop in place: the
    // person's way out is at least as tolerant as the tick.
    let own = if needed {
        match read(state_dir, now) {
            Ok(spend) => Some(spend),
            Err(error) => {
                crate::cli::ctx::say(format_args!(
                    "greenlift: spend unread ({error}); lifting with the recorded spend"
                ));
                orch::read_spend(state_dir).filter(|spend| spend.day == today)
            }
        }
    } else {
        None
    };
    // Spend unread: 0, so a new ceiling is applied and a measured spend over
    // it trips at the next tick.
    let own_micros = own.as_ref().map_or(0, |spend| spend.spend_micros);
    let nodes = match switch.day_spend(&today, MicroUsd::from_micros(own_micros)) {
        Ok(Shared::NodeDecides) => None,
        Ok(Shared::Shared(nodes)) => Some(nodes),
        Err(error) => {
            return Ok(run_again(
                &format!("nothing changed: {error}"),
                &start_line(ceiling),
            ))
        }
    };
    let measured = nodes
        .as_ref()
        .map_or(own_micros, |nodes| nodes.sum.to_micros());
    let spend = match nodes {
        Some(_) => own.map(|spend| Spend {
            spend_micros: measured,
            ..spend
        }),
        None => own,
    };
    let request = StartRequest {
        day: &today,
        spend_micros: measured,
        ceiling,
    };
    let started = match switch.lift(state_dir, request) {
        Ok(started) => started,
        Err(error @ SwitchError::Local { .. }) if shared => {
            return Ok(run_again(
                &format!("the primary took the start, but {error}"),
                &start_line(ceiling),
            ))
        }
        Err(SwitchError::Local { file, cause }) => return Err(start_write_error(file, cause)),
        Err(error @ SwitchError::NotTaken(_)) => {
            return Ok(run_again(
                &format!("nothing changed: {error}"),
                &start_line(ceiling),
            ))
        }
        Err(error @ (SwitchError::OutcomeUnknown(_) | SwitchError::KeptChanging)) => {
            return Ok(run_again(&error.to_string(), &start_line(ceiling)))
        }
    };
    // Read before the lock: no call to the primary is made under it.
    let standing = match switch.ceiling(None) {
        Ok(Shared::NodeDecides) => Some(None),
        Ok(Shared::Shared(standing)) => Some(standing),
        Err(error) => {
            crate::cli::ctx::say(format_args!(
                "greenlift: the ceiling of every node is unread: {error}"
            ));
            None
        }
    };
    let lock = orch::lock(state_dir);
    if lock.is_err() {
        crate::cli::ctx::say(format_args!(
            "greenlift: the start is in force, but did not finish on this node"
        ));
        crate::cli::ctx::say(format_args!("run again: {}", start_line(ceiling)));
    }
    let _lock = operational(lock, "orchestrator start: the lock")?;
    let Started {
        lifted,
        still_stopped,
    } = started;
    match &lifted {
        None if still_stopped.is_none() => out_line!("not stopped"),
        None => {}
        Some(stop) => say_lifted(stop),
    }
    match ceiling {
        NewCeiling::Keep => {}
        NewCeiling::Today(limit) => {
            out_line!("ceiling for today: USD {:.2}", orch::usd(limit));
            reset_or_say(state_dir, deployment, &today, spend.as_ref(), ceiling, now)?;
        }
        NewCeiling::EveryDay(limit) => {
            out_line!(
                "ceiling for every day, all nodes: USD {:.2}",
                orch::usd(limit)
            );
            if deployment.windows.is_some() {
                out_line!("  this node's spend is a subscription's: it keeps its week's pace");
            }
            reset_or_say(state_dir, deployment, &today, spend.as_ref(), ceiling, now)?;
        }
    }
    print_budget(
        state_dir,
        deployment,
        &today,
        spend.as_ref(),
        standing.flatten(),
        now,
    );
    if let Some(nodes) = &nodes {
        say_fleet(state_dir, deployment, &today, nodes, standing);
    }
    if lifted.is_some() {
        say_last_spend(state_dir);
    }
    // A stop made meanwhile: a script must not read this start as done.
    if let Some(stop) = &still_stopped {
        crate::cli::ctx::say(format_args!(
            "still stopped ({}): {}; {}",
            stop.source.word(),
            stop.reason,
            stop.hint()
        ));
        return Ok(CliOutcome::Blocked);
    }
    Ok(CliOutcome::Accepted)
}

fn say_lifted(stop: &Stop) {
    match stop.source {
        Source::Ceiling => out_line!(
            "orchestrator started (lifted ceiling stop from {}: spend USD {:.2}, limit USD {:.2})",
            stop.at,
            orch::usd(stop.spend_micros.unwrap_or(0)),
            orch::usd(stop.ceiling_micros.unwrap_or(0)),
        ),
        other => out_line!(
            "orchestrator started (lifted {} stop from {})",
            other.word(),
            stop.at
        ),
    }
    if stop.shared {
        out_line!("lifted on every node that shares the stop");
    }
}

fn say_last_spend(state_dir: &Path) {
    let Some(last) = orch::read_spend(state_dir) else {
        return;
    };
    let age = chrono::DateTime::parse_from_rfc3339(&last.at)
        .map(|at| (chrono::Utc::now() - at.with_timezone(&chrono::Utc)).num_seconds())
        .map(|seconds| seconds.max(0).to_string() + "s")
        .unwrap_or_else(|_| "unknown".to_string());
    out_line!(
        "last spend USD {:.2} (complete: {}, age {age})",
        orch::usd(last.spend_micros),
        last.complete,
    );
    if !last.complete {
        crate::cli::ctx::say(format_args!(
            "{} session(s) had no cost: USD {:.2} of the spend is estimated",
            last.estimated.len(),
            orch::usd(last.estimate_micros)
        ));
    }
}

/// The day's spend of the fleet, node by node, and where the figure in force
/// comes from. A subscription node's standing figure is its week's pace.
fn say_fleet(
    state_dir: &Path,
    deployment: &budget::Deployment,
    day: &str,
    spend: &DaySpend,
    standing: Option<Option<i64>>,
) {
    let parts: Vec<String> = spend
        .nodes
        .iter()
        .map(|node| format!("{} {:.2}", node.node, orch::usd(node.spent.to_micros())))
        .collect();
    out_line!(
        "fleet today: USD {:.2} ({})",
        orch::usd(spend.sum.to_micros()),
        parts.join(", ")
    );
    // With the standing ceiling unread the figure in force is not known.
    let Some(standing) = standing else {
        return;
    };
    let billed = deployment.windows.is_none();
    let lifted = orch::read_lift(state_dir, day).and_then(|lift| lift.ceiling_micros);
    let (figure, source) = match (lifted, standing.filter(|_| billed)) {
        (Some(limit), _) => (Some(limit), "today"),
        (None, Some(limit)) => (Some(limit), "every day, all nodes"),
        (None, None) => (billed.then_some(deployment.budget_micros), "this node"),
    };
    match figure {
        Some(limit) => out_line!("ceiling in force: USD {:.2} ({source})", orch::usd(limit)),
        None => out_line!("ceiling in force: the week's pace ({source})"),
    }
}

/// `reset_step` for `start`: a failure is an operational exit that says the
/// lift already holds, so running `start` again is safe.
fn reset_or_say(
    state_dir: &Path,
    deployment: &budget::Deployment,
    day: &str,
    spend: Option<&Spend>,
    ceiling: NewCeiling,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<(), CliError> {
    let (limit, every_day) = match ceiling {
        NewCeiling::Keep => return Ok(()),
        NewCeiling::Today(limit) => (limit, false),
        NewCeiling::EveryDay(limit) => (limit, true),
    };
    let reset = match deployment.windows {
        // The standing ceiling leaves a subscription node on its week's pace.
        Some(_) if every_day => return Ok(()),
        Some(windows) => reset_notional(state_dir, deployment, windows, day, spend, limit, now),
        None => reset_step(
            state_dir,
            deployment,
            day,
            spend.map_or(0, |spend| spend.spend_micros),
            limit,
        ),
    };
    if reset.is_err() {
        crate::cli::ctx::say(format_args!(
            "greenlift: the new figure is in force, but today's step was not reset"
        ));
        crate::cli::ctx::say(format_args!("run again: {}", start_line(ceiling)));
    }
    operational(reset, "orchestrator start: budget.json")
}

/// A person's new figure for the day replaces the day's step: the step is
/// measured again against it, so a raised budget lifts a downshift and a
/// lowered one enters its steps at once, each with its `events.jsonl` line.
/// The move is said on stderr. The caller holds the lock.
fn reset_step(
    state_dir: &Path,
    deployment: &budget::Deployment,
    day: &str,
    spend: i64,
    limit: i64,
) -> std::io::Result<()> {
    // A torn record pages nothing: the new figure sets the step silently.
    let (before, warned, pages) = match budget::read_state(state_dir) {
        budget::Stored::Read(state) if state.day == day => (state.step, state.warned, true),
        budget::Stored::Read(state) => (budget::Step::Normal, state.warned, true),
        budget::Stored::Absent => (budget::Step::Normal, None, true),
        budget::Stored::Unreadable(_) => (budget::Step::Normal, None, false),
    };
    let after = budget::step_for(spend, limit);
    if !pages {
        crate::cli::ctx::say(format_args!(
            "budget step: reset to {} (USD {:.2} of {:.2})",
            after.word(),
            orch::usd(spend),
            orch::usd(limit)
        ));
    } else if after != before {
        crate::cli::ctx::say(format_args!(
            "budget step: {} -> {} (USD {:.2} of {:.2})",
            before.word(),
            after.word(),
            orch::usd(spend),
            orch::usd(limit)
        ));
    }
    let in_force = budget::Deployment {
        budget_micros: limit,
        ..deployment.clone()
    };
    for entered in budget::Step::ALL
        .into_iter()
        .filter(|step| pages && *step > before && *step <= after)
    {
        // As in the tick: `over` on real spend is the stop's own line.
        if entered == budget::Step::Over && in_force.billing == budget::Billing::Real {
            continue;
        }
        if let Some(event) = budget::step_event(entered, spend, &in_force) {
            orch::append_json(state_dir, &event)?;
        }
    }
    budget::write_state(
        state_dir,
        &budget::State {
            day: day.to_string(),
            step: after,
            warned,
            limit_micros: Some(limit),
            ..budget::State::default()
        },
    )
}

/// A new figure on notional spend (t34): the ceiling replaces today's share
/// of the week, the week's part is measured again against it (a raised
/// figure lifts a step, with one `budget_lift`), and the 5-hour window keeps
/// its own step, which `start` says. The caller holds the lock.
fn reset_notional(
    state_dir: &Path,
    deployment: &budget::Deployment,
    windows: budget::Windows,
    day: &str,
    spend: Option<&Spend>,
    limit: i64,
    now: chrono::DateTime<chrono::Utc>,
) -> std::io::Result<()> {
    let stored = budget::read_state(state_dir);
    // Spend unread: the recorded day total, and no window figure, so the
    // stored window step holds rather than reading as zero.
    let spend = spend.cloned().unwrap_or_else(|| Spend {
        day: day.to_string(),
        spend_micros: match &stored {
            budget::Stored::Read(state) => state.days.get(day).copied().unwrap_or(0),
            budget::Stored::Absent | budget::Stored::Unreadable(_) => 0,
        },
        complete: false,
        at: now.to_rfc3339(),
        estimated: Vec::new(),
        estimate_micros: 0,
        window_micros: None,
    });
    let stored = without_day_step(stored, day);
    let notional = step_notional(
        state_dir,
        deployment,
        windows,
        &spend,
        Ceiling::Reset(limit),
        now,
        stored,
    )?;
    if notional.window_step > notional.day_step {
        for line in window_hold_lines(notional.window_step, now) {
            crate::cli::ctx::say(line);
        }
    }
    Ok(())
}

/// The record without `day`'s week part, so the next measure sets it against
/// the new figure and can lower it.
fn without_day_step(stored: budget::Stored, day: &str) -> budget::Stored {
    match stored {
        budget::Stored::Read(state) if state.day == day => budget::Stored::Read(budget::State {
            day_step: Some(budget::Step::Normal),
            ..state
        }),
        other @ (budget::Stored::Read(_)
        | budget::Stored::Absent
        | budget::Stored::Unreadable(_)) => other,
    }
}

/// What `start --ceiling-micros` says when the 5-hour window still holds a
/// step the new figure does not lift; each line within 80 columns.
fn window_hold_lines(step: budget::Step, now: chrono::DateTime<chrono::Utc>) -> [String; 2] {
    [
        "greenlift: --ceiling-micros lifts today's share only.".into(),
        format!(
            "  The 5-hour window still holds {} until {} at the latest.",
            step.word(),
            hhmm(now + chrono::Duration::seconds(budget::WINDOW_SECS))
        ),
    ]
}

/// `HH:MMZ`.
fn hhmm(at: chrono::DateTime<chrono::Utc>) -> String {
    at.format("%H:%MZ").to_string()
}

/// `budget: <step> (<billing>, <how it was read>)`: which deployment the
/// tick believes it runs on decides whether 100% stops anything. The figure
/// is the one in force today: a lift's ceiling, else the configured budget.
/// On notional spend, the two windows and the week's pace (t34).
fn print_budget(
    state_dir: &Path,
    deployment: &budget::Deployment,
    day: &str,
    spend: Option<&Spend>,
    standing: Option<i64>,
    now: chrono::DateTime<chrono::Utc>,
) {
    for warning in &deployment.warnings {
        crate::cli::ctx::say(warning);
    }
    if let Some(windows) = deployment.windows {
        for line in notional_lines(state_dir, day, spend, now, windows) {
            out_line!("{line}");
        }
        out_line!(
            "  {} spend: {}",
            deployment.billing.word(),
            how_billing_was_read(deployment)
        );
        return;
    }
    let step = budget::current_step(state_dir, day, now);
    let limit = orch::read_lift(state_dir, day)
        .and_then(|lift| lift.ceiling_micros)
        .or(standing)
        .unwrap_or(deployment.budget_micros);
    out_line!(
        "budget: {} (USD {:.2} today)",
        step.describe(),
        orch::usd(limit)
    );
    out_line!(
        "  {} spend: {}",
        deployment.billing.word(),
        how_billing_was_read(deployment)
    );
}

/// `start`'s notional lines, each within 80 columns: the step and what set
/// it, when it lifts, the measure's age, the 5-hour window, and the week's
/// pace.
fn notional_lines(
    state_dir: &Path,
    day: &str,
    spend: Option<&Spend>,
    now: chrono::DateTime<chrono::Utc>,
    windows: budget::Windows,
) -> Vec<String> {
    let stored = budget::read_state(state_dir);
    let step = budget::in_force(&stored, day, now);
    let cause = match &stored {
        budget::Stored::Read(state) => state.cause,
        budget::Stored::Absent | budget::Stored::Unreadable(_) => None,
    };
    let mut lines = vec![match cause {
        Some(cause) if step > budget::Step::Normal => {
            format!("budget: {}, set by {}", step.word(), cause.describe())
        }
        _ => format!("budget: {}", step.word()),
    }];
    if step > budget::Step::Normal {
        lines.push(format!("  {}", step.describe()));
    }
    if step > budget::Step::Normal {
        match cause {
            Some(budget::Cause::Window) => lines.push(format!(
                "  lifts by {} at the latest if no new spend",
                hhmm(now + chrono::Duration::seconds(budget::WINDOW_SECS))
            )),
            Some(budget::Cause::Week) => lines.push("  holds until 00:00Z (week pace)".into()),
            Some(budget::Cause::Day) | None => {}
        }
    }
    let Some(spend) = spend else {
        lines.push("  spend: unread (the cause is on stderr)".into());
        return lines;
    };
    if let Ok(at) = chrono::DateTime::parse_from_rfc3339(&spend.at) {
        let at = at.with_timezone(&chrono::Utc);
        let minutes = (now - at).num_minutes().max(0);
        lines.push(format!("  measured {} ({minutes} min ago)", hhmm(at)));
    }
    let window = spend.window_micros.unwrap_or(0);
    lines.push(format!(
        "  5-hour window: USD {:.2} of {:.2} ({}%)",
        orch::usd(window),
        orch::usd(windows.window_micros),
        budget::basis_points(window, windows.window_micros) / 100
    ));
    let days = match &stored {
        budget::Stored::Read(state) => state.days.clone(),
        budget::Stored::Absent | budget::Stored::Unreadable(_) => std::collections::BTreeMap::new(),
    };
    let today = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap_or(now.date_naive());
    let pace = budget::week_pace(&days, today, windows.week_micros);
    lines.push(format!(
        "  week from {}: USD {:.2} of {:.2} spent before today",
        pace.week_start,
        orch::usd(pace.before_micros),
        orch::usd(windows.week_micros)
    ));
    let share = match orch::read_lift(state_dir, day).and_then(|lift| lift.ceiling_micros) {
        Some(ceiling) => {
            lines.push(format!(
                "  today's limit: USD {:.2} (start --ceiling-micros)",
                orch::usd(ceiling)
            ));
            ceiling
        }
        None => {
            lines.push(format!(
                "  today's share: USD {:.2} ({} {} left)",
                orch::usd(pace.share_micros),
                pace.days_left,
                if pace.days_left == 1 { "day" } else { "days" }
            ));
            pace.share_micros
        }
    };
    lines.push(format!(
        "  today: USD {:.2} ({}% of share)",
        orch::usd(spend.spend_micros),
        budget::basis_points(spend.spend_micros, share) / 100
    ));
    lines
}

/// Why the tick believes the spend is billed or not, in the words a person
/// checks: the variable that decided it, and its state.
fn how_billing_was_read(deployment: &budget::Deployment) -> String {
    if !deployment.inferred {
        return format!("from {}", budget::SPEND_ENV);
    }
    let state = match deployment.billing {
        budget::Billing::Real => "set",
        budget::Billing::Notional => "unset",
    };
    format!("{} {state}", budget::API_KEY_ENV)
}

/// How a command loads the price table: handed in, so the builder is called
/// by the command's own entry and not from a helper.
pub(crate) type PriceLoader = fn() -> Result<PriceTable, CliError>;

/// How old the tick's `spend.json` may be for `start` to reuse it.
const SPEND_REUSE_SECS: i64 = 10 * 60;

/// The spend as the last tick measured it, when that was under 10 minutes
/// ago by its own stamp (not in the future) and carries the 5-hour window;
/// otherwise measured now.
fn recorded_or_measured(
    state_dir: &Path,
    prices: PriceLoader,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<Spend, CliError> {
    match orch::read_spend(state_dir) {
        Some(spend) if reusable(&spend, now) => Ok(spend),
        Some(_) | None => measure_now(state_dir, prices, now),
    }
}

/// The spend measured now, said on stderr: the import can take a while.
fn measure_now(
    state_dir: &Path,
    prices: PriceLoader,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<Spend, CliError> {
    crate::cli::ctx::say(format_args!(
        "greenlift: measuring spend (Ctrl-C is safe)..."
    ));
    measure(state_dir, prices, now)
}

/// Whether a recorded spend is recent enough for `start` to show.
fn reusable(spend: &Spend, now: chrono::DateTime<chrono::Utc>) -> bool {
    if spend.window_micros.is_none() || spend.day != now.format("%Y-%m-%d").to_string() {
        return false;
    }
    chrono::DateTime::parse_from_rfc3339(&spend.at).is_ok_and(|at| {
        let age = (now - at.with_timezone(&chrono::Utc)).num_seconds();
        (0..SPEND_REUSE_SECS).contains(&age)
    })
}

/// Measures the day's spend: imports the transcripts of the sessions the
/// programme launched, of the tick's model runs and of the sessions the tick
/// resumed (idempotent), then sums their priced cost for today, a resumed
/// session's from its first resume (t33). A launched or run session whose
/// cost is unknown (no import, or an unpriced row) adds an estimate instead
/// of zero (t28), and the spend names it; a resumed one keeps its recorded
/// rows and leaves the total a lower bound.
pub(crate) fn measure(
    state_dir: &Path,
    prices: PriceLoader,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<Spend, CliError> {
    let today = now.format("%Y-%m-%d").to_string();
    let day_start = format!("{today}T00:00:00");
    let window_start = (now - chrono::Duration::seconds(budget::WINDOW_SECS))
        .format("%Y-%m-%dT%H:%M:%S")
        .to_string();
    // The earlier of the two: a session counts from it, then each sum
    // clamps up to its own start.
    let floor = day_start.as_str().min(window_start.as_str()).to_string();
    let ledger = open_ledger()?;
    let price_table = prices()?;
    let projects_dir = paths::claude_projects_dir().map_err(CliError::Home)?;
    let (launched, mut complete) = launched_sessions(state_dir);
    let launches_dir = record::launches_dir(state_dir);
    let (actors, lines) = actor::readbacks(&launches_dir, &launched);
    for line in &lines {
        crate::cli::ctx::say(line);
    }
    let launches: Vec<String> = launched.into_iter().map(|(session, _)| session).collect();
    // The tick's own model runs cost money too.
    let two_days_ago = now.timestamp() - 2 * 24 * 3600;
    let (runs, runs_complete) =
        greenlift_programme::programme::drive::run_sessions_since(state_dir, two_days_ago);
    complete &= runs_complete;
    let resumed = resumed::resumed_sessions(state_dir, &floor, SystemTime::from(now));
    for (path, error) in &resumed.unread {
        crate::cli::ctx::say(format_args!("{}", resumed::Resumed::line(path, error)));
    }
    complete &= resumed.unread.is_empty();
    let measured = measured_sessions(launches, runs, resumed.bounds, &floor);
    let mut unimported = std::collections::BTreeSet::new();
    for one in &measured {
        let session = &one.session;
        // An actor's transcript is in the actor: its cost is the readback's.
        if actors.contains_key(session) {
            continue;
        }
        if let Err(error) = import_session(&ledger, &projects_dir, &price_table, session) {
            if one.group.estimated() {
                crate::cli::ctx::say(format_args!(
                    "greenlift: session {session} not imported, estimated: {error}"
                ));
            } else {
                crate::cli::ctx::say(format_args!(
                    "greenlift: session {session} ({}) not imported: {error}; recorded spend retained as a lower bound",
                    one.group.word()
                ));
            }
            unimported.insert(session.clone());
        }
    }
    let sum_from = |start: &str| -> Result<budget::Estimated, CliError> {
        let measured = clamped(&measured, start);
        let bounds: Vec<(String, String)> = measured
            .iter()
            .map(|one| (one.session.clone(), one.since.clone()))
            .collect();
        let by_session = operational(
            ledger.orchestration_spend_by_session_bounded(&bounds),
            "orchestrator: the spend sum",
        )?;
        let rows = session_rows(&measured, &by_session, &unimported, &actors);
        Ok(budget::with_estimates(&rows))
    };
    let estimated = sum_from(&day_start)?;
    let window = sum_from(&window_start)?;
    Ok(Spend {
        day: today,
        spend_micros: estimated.total_micros,
        complete: complete && estimated.all_known,
        at: now.to_rfc3339(),
        estimated: estimated.estimated,
        estimate_micros: estimated.estimate_micros,
        window_micros: Some(window.total_micros),
    })
}

/// The sessions with each bound clamped up to `start` (a sum's own start).
fn clamped(measured: &[Measured], start: &str) -> Vec<Measured> {
    measured
        .iter()
        .map(|one| Measured {
            since: one.since.as_str().max(start).to_string(),
            ..one.clone()
        })
        .collect()
}

/// One session the day's spend measures.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Measured {
    session: String,
    group: budget::SpendGroup,
    /// The ledger bound it counts from, `%Y-%m-%dT%H:%M:%S` in UTC.
    since: String,
}

/// One row per measured session. Launched and run sessions count from
/// `floor` (the earlier of 00:00 and the window's start; each sum clamps
/// further) and keep their group when the tick also resumed them; a session
/// only resumed counts from its bound.
///
/// holds-until: stamps carry the resumed process's own start; until then a
/// session resumed yesterday counts from 00:00, use the tick did not cause
/// included, and a stamp whose 24 h window rolled over counts from the new
/// resume only (t33's known limits).
fn measured_sessions(
    launches: Vec<String>,
    runs: Vec<String>,
    resumed: std::collections::BTreeMap<String, String>,
    floor: &str,
) -> Vec<Measured> {
    let day_start = floor.to_string();
    let mut seen = std::collections::BTreeSet::new();
    let mut measured = Vec::new();
    let started = launches
        .into_iter()
        .map(|session| (session, budget::SpendGroup::Launch))
        .chain(
            runs.into_iter()
                .map(|session| (session, budget::SpendGroup::Run)),
        );
    for (session, group) in started {
        if seen.insert(session.clone()) {
            measured.push(Measured {
                session,
                group,
                since: day_start.clone(),
            });
        }
    }
    for (session, since) in resumed {
        if seen.insert(session.clone()) {
            measured.push(Measured {
                session,
                group: budget::SpendGroup::Resume,
                since,
            });
        }
    }
    measured
}

/// The estimate's rows: each measured session's priced spend within its
/// bound, known when its import succeeded and every row has a price. A
/// session with no rows is 0 and known.
fn session_rows(
    measured: &[Measured],
    by_session: &std::collections::BTreeMap<String, (MicroUsd, CostCompleteness)>,
    unimported: &std::collections::BTreeSet<String>,
    actors: &std::collections::BTreeMap<String, Option<actor::Readback>>,
) -> Vec<budget::SessionSpend> {
    measured
        .iter()
        .map(|one| {
            if let Some(measured_cost) = actors.get(&one.session) {
                // The whole readback counts in each sum whose bound it
                // finished after (a result is one lump: t49's known limit).
                let (micros, known) = match measured_cost {
                    Some(cost) if cost.finished.as_str() >= one.since.as_str() => {
                        (cost.micros, true)
                    }
                    Some(_) => (0, true),
                    None => (0, false),
                };
                return budget::SessionSpend {
                    session: one.session.clone(),
                    group: one.group,
                    micros,
                    known,
                };
            }
            let (micros, completeness) = by_session
                .get(&one.session)
                .map_or((0, CostCompleteness::Actual), |(total, completeness)| {
                    (total.to_micros(), *completeness)
                });
            budget::SessionSpend {
                session: one.session.clone(),
                group: one.group,
                micros,
                known: !unimported.contains(&one.session)
                    && matches!(
                        completeness,
                        CostCompleteness::Actual | CostCompleteness::Estimated
                    ),
            }
        })
        .collect()
}

/// The sessions of launch records written in the last two days. The tick
/// keeps a closed ticket's record for three days, so a session resumed across
/// midnight is still counted. The flag is false when a record could
/// not be read, so the sum is then a lower bound.
fn launched_sessions(state_dir: &Path) -> (Vec<(String, bool)>, bool) {
    let launches = record::launches_dir(state_dir);
    let cutoff = SystemTime::now()
        .checked_sub(Duration::from_secs(2 * 24 * 3600))
        .unwrap_or(SystemTime::UNIX_EPOCH);
    let Ok(entries) = std::fs::read_dir(&launches) else {
        return (Vec::new(), true);
    };
    let mut sessions = Vec::new();
    let mut complete = true;
    for entry in entries.flatten() {
        let path: PathBuf = entry.path();
        // `<session>.launch.json` is the record; `<session>.json` beside it
        // is the session's result, not a record.
        let is_record = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with(".launch.json"));
        if !is_record {
            continue;
        }
        let recent = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|modified| modified >= cutoff);
        if !recent {
            continue;
        }
        let launch = std::fs::read_to_string(&path)
            .map_err(|error| error.to_string())
            .and_then(|text| {
                serde_json::from_str::<LaunchRecord>(&text).map_err(|error| error.to_string())
            });
        match launch {
            Ok(launch) => sessions.push((launch.session, launch.actor)),
            Err(error) => {
                crate::cli::ctx::say(format_args!(
                    "greenlift: launch record {} unread: {error}",
                    path.display()
                ));
                complete = false;
            }
        }
    }
    (sessions, complete)
}

/// The tick's budget step, run by `programme watch` before any resume. It
/// measures the day's spend, writes this node's figure for `start`, reads the
/// fleet's sum and standing ceiling when nodes share a primary, moves the
/// day's budget step (one `events.jsonl` line per step entered), and on a
/// deployment whose spend is real trips the switch past 100%. It reports on
/// stderr and never stops the tick: an unreadable ledger or primary is one
/// line and no step. The answer is a stop for this pass alone, when the trip
/// did not reach the primary.
pub(crate) fn tick_budget(
    state_dir: &Path,
    switch: &FleetSwitch,
    prices: PriceLoader,
) -> Option<Stop> {
    let deployment = budget::deployment(&|name| std::env::var(name).ok());
    let now = chrono::Utc::now();
    let spend = match measure(state_dir, prices, now) {
        Ok(spend) => spend,
        Err(error) => {
            crate::cli::ctx::say(format_args!(
                "greenlift: daily spend unread, no budget step this tick: {error}"
            ));
            return None;
        }
    };
    if let Err(error) = orch::write_spend(state_dir, &spend) {
        crate::cli::ctx::say(format_args!(
            "greenlift: could not write the daily spend: {error}"
        ));
    }
    tick_fleet(state_dir, switch, deployment, spend, now)
}

/// The budget work on the figures of the whole fleet, read before the
/// orchestrator lock is taken. A standing ceiling this node changes in
/// between is judged at its old figure for this pass, and the next tick
/// corrects the step: a lag kept on purpose.
// holds-until: something other than a person's `start` changes the standing
// ceiling, so the race stops being rare; then read the row again.
fn tick_fleet(
    state_dir: &Path,
    switch: &FleetSwitch,
    deployment: budget::Deployment,
    spend: Spend,
    now: chrono::DateTime<chrono::Utc>,
) -> Option<Stop> {
    // The step reads the day's lift from this node's mirror: settled first,
    // so a limit a peer raised is the one judged.
    if switch.is_shared() {
        let gate = switch.stopped(state_dir, Mirror::Write);
        if let Some(unread) = gate.filter(|stop| stop.source == Source::Unread) {
            crate::cli::ctx::say(format_args!(
                "greenlift: fleet spend unread, no budget step this tick: {}",
                unread.reason
            ));
            return None;
        }
    }
    match fleet_figures(switch, deployment, spend) {
        Ok((deployment, spend, budget)) => {
            tick_measured(state_dir, switch, &deployment, &spend, budget, now)
        }
        Err(error) => {
            crate::cli::ctx::say(format_args!(
                "greenlift: fleet spend unread, no budget step this tick: {error}"
            ));
            None
        }
    }
}

/// The deployment and spend the steps and the trip judge: on a shared
/// primary the day's sum replaces this node's spend, and the standing
/// ceiling a billed node's daily budget. The last answer is that budget, and
/// whether the row or this node holds it.
fn fleet_figures(
    switch: &FleetSwitch,
    deployment: budget::Deployment,
    spend: Spend,
) -> Result<(budget::Deployment, Spend, budget::Figure), SwitchError> {
    let own = MicroUsd::from_micros(spend.spend_micros);
    let stated = budget::Figure::Own(deployment.budget_micros);
    let Shared::Shared(nodes) = switch.day_spend(&spend.day, own)? else {
        return Ok((deployment, spend, stated));
    };
    let spend = Spend {
        spend_micros: nodes.sum.to_micros(),
        ..spend
    };
    // A subscription node keeps its week's pace.
    if deployment.windows.is_some() {
        return Ok((deployment, spend, stated));
    }
    let Shared::Shared(Some(standing)) = switch.ceiling(deployment.stated_micros)? else {
        return Ok((deployment, spend, stated));
    };
    let mut warnings = deployment.warnings.clone();
    if let Some(stated) = deployment
        .stated_micros
        .filter(|stated| *stated != standing)
    {
        warnings.push(format!(
            "greenlift: warning: this node's daily budget USD {:.2} is not the\n  \
             USD {:.2} every node holds to; change it with:\n    \
             greenlift orchestrator start --ceiling-micros <micro-USD> --every-day\n  \
             (it also lifts a stop)",
            orch::usd(stated),
            orch::usd(standing)
        ));
    }
    let deployment = budget::Deployment {
        budget_micros: standing,
        warnings,
        ..deployment
    };
    Ok((deployment, spend, budget::Figure::Row(standing)))
}

/// The tick's budget work once the figures are in hand: under the lock, the
/// day's step against the figure in force (a lift's, else `budget`, or the
/// week's pace); then, the lock released, on real spend the trip.
fn tick_measured(
    state_dir: &Path,
    switch: &FleetSwitch,
    deployment: &budget::Deployment,
    spend: &Spend,
    budget: budget::Figure,
    now: chrono::DateTime<chrono::Utc>,
) -> Option<Stop> {
    {
        let _lock = match orch::lock(state_dir) {
            Ok(lock) => lock,
            Err(error) => {
                crate::cli::ctx::say(format_args!(
                    "greenlift: the orchestrator lock: {error}; budget step skipped"
                ));
                return None;
            }
        };
        let lift = orch::read_lift(state_dir, &spend.day);
        let ceiling = lift.as_ref().and_then(|lift| lift.ceiling_micros);
        // A shared node's lift mirrors the row's.
        let lifted = ceiling.map(|micros| {
            if switch.is_shared() {
                budget::Figure::Row(micros)
            } else {
                budget::Figure::Own(micros)
            }
        });
        if let Some(windows) = deployment.windows {
            let stored = budget::read_state(state_dir);
            let raised =
                lifted.filter(|lift| budget::raised_from(&stored, &spend.day, *lift).is_some());
            let (stored, ceiling) = match raised {
                Some(lift) => (
                    without_day_step(stored, &spend.day),
                    Ceiling::Reset(lift.micros()),
                ),
                None => (stored, ceiling.into()),
            };
            if let Err(error) =
                step_notional(state_dir, deployment, windows, spend, ceiling, now, stored)
            {
                crate::cli::ctx::say(format_args!("greenlift: could not write budget.json: {error}; the step is not saved, the next tick tries again"));
            }
            return None;
        }
        step_budget(state_dir, deployment, spend, lifted.unwrap_or(budget));
    }
    match deployment.billing {
        budget::Billing::Real => trip(state_dir, switch, spend, deployment.budget_micros),
        budget::Billing::Notional => None,
    }
}

/// t23's trip, on a deployment whose spend is real: checked every tick,
/// apart from the step, so more spend after a lift trips again and a stop
/// whose write failed is written at the next tick. A trip the primary did not
/// confirm answers a stop, which holds this pass and is written nowhere.
fn trip(state_dir: &Path, switch: &FleetSwitch, spend: &Spend, limit: i64) -> Option<Stop> {
    match switch.trip(state_dir, spend.spend_micros, limit, &spend.day) {
        Ok(Trip::Under | Trip::AlreadyStopped(_)) => None,
        Ok(Trip::Tripped(stop)) => {
            crate::cli::ctx::say(format_args!(
                "orchestrator stopped (ceiling): {}",
                stop.reason
            ));
            crate::cli::ctx::say(format_args!("{}", stop.hint()));
            None
        }
        Err(error @ SwitchError::Local { .. }) if switch.is_shared() => {
            crate::cli::ctx::say(format_args!(
                "greenlift: the ceiling stop is on the primary, but {error}"
            ));
            None
        }
        Err(SwitchError::Local {
            file: LocalFile::Stop,
            cause,
        }) => {
            crate::cli::ctx::say(format_args!(
                "greenlift: spend is over the ceiling but the stop was NOT written ({cause}); run: greenlift orchestrator stop"
            ));
            None
        }
        Err(error @ SwitchError::Local { .. }) => {
            crate::cli::ctx::say(format_args!(
                "greenlift: the ceiling was not checked: {error}"
            ));
            None
        }
        Err(
            error @ (SwitchError::NotTaken(_)
            | SwitchError::OutcomeUnknown(_)
            | SwitchError::KeptChanging),
        ) => {
            crate::cli::ctx::say(format_args!(
                "greenlift: the ceiling's stop is not confirmed on the primary: {error}; no resumes this pass"
            ));
            crate::cli::ctx::say(format_args!(
                "to stop this node now: greenlift orchestrator stop"
            ));
            Some(Stop::unread(&error.to_string()))
        }
    }
}

/// Moves the day's step and writes its events, the event first: a crash
/// between the two repeats one line and never loses one, and a failed
/// append keeps the step below it so the next tick enters it again. A
/// `figure` a peer raised measures the step afresh, so it can fall. The
/// caller holds the lock.
fn step_budget(
    state_dir: &Path,
    deployment: &budget::Deployment,
    spend: &Spend,
    figure: budget::Figure,
) {
    let stored = budget::read_state(state_dir);
    let warned = daily_warnings(state_dir, &stored, deployment, spend);
    let limit = figure.micros();
    let measured = budget::step_for(spend.spend_micros, limit);
    let (mut step, entered) = budget::advance(&stored, &spend.day, measured);
    if let Some(was) = budget::raised_from(&stored, &spend.day, figure) {
        if measured < step {
            crate::cli::ctx::say(format_args!(
                "budget step: {} -> {} (USD {:.2} of {:.2}, was {:.2})",
                step.word(),
                measured.word(),
                orch::usd(spend.spend_micros),
                orch::usd(limit),
                orch::usd(was)
            ));
        }
        step = measured;
    }
    let in_force = budget::Deployment {
        budget_micros: limit,
        ..deployment.clone()
    };
    for entered in &entered {
        // A step `over` on a real deployment is paged by the stop's own
        // `kill_switch_tripped` line.
        if *entered == budget::Step::Over && deployment.billing == budget::Billing::Real {
            continue;
        }
        let Some(event) = budget::step_event(*entered, spend.spend_micros, &in_force) else {
            continue;
        };
        if let Err(error) = orch::append_json(state_dir, &event) {
            crate::cli::ctx::say(format_args!(
                "greenlift: could not append the {} event ({error}); the next tick tries again",
                entered.word()
            ));
            // Keep the step below this one, so the next tick enters it.
            step = below(*entered);
            break;
        }
        crate::cli::ctx::say(format_args!(
            "{} (USD {:.2} of {:.2}, {})",
            event["message"].as_str().unwrap_or_default(),
            orch::usd(spend.spend_micros),
            orch::usd(limit),
            deployment.billing.word()
        ));
    }
    let state = budget::State {
        day: spend.day.clone(),
        step,
        warned,
        limit_micros: Some(limit),
        ..budget::State::default()
    };
    if let Err(error) = budget::write_state(state_dir, &state) {
        crate::cli::ctx::say(format_args!("greenlift: could not write budget.json: {error}; the step is not saved, the next tick tries again"));
    }
}

/// The step just below `step`.
fn below(step: budget::Step) -> budget::Step {
    budget::Step::ALL
        .into_iter()
        .rev()
        .find(|lower| *lower < step)
        .unwrap_or_default()
}

/// What today's limit is on notional spend.
#[derive(Debug, Clone, Copy)]
enum Ceiling {
    /// The week's pace sets today's share.
    Pace,
    /// A lift's ceiling replaces the share.
    Lift(i64),
    /// A new ceiling, from `start` here or a peer's raise: a fall is that
    /// figure's.
    Reset(i64),
}

impl From<Option<i64>> for Ceiling {
    fn from(ceiling: Option<i64>) -> Self {
        ceiling.map_or(Self::Pace, Self::Lift)
    }
}

/// The notional step (t34): the week's pace and the 5-hour window, each
/// step entered one event (the event first), a fall one `budget_lift`, and
/// the record with today's total for the pace. `ceiling` replaces today's
/// share when a lift set one. A spend without a window figure keeps the
/// stored window step. A failed append keeps the step below the event, so
/// the next tick enters it again. The caller holds the lock.
fn step_notional(
    state_dir: &Path,
    deployment: &budget::Deployment,
    windows: budget::Windows,
    spend: &Spend,
    ceiling: Ceiling,
    now: chrono::DateTime<chrono::Utc>,
    stored: budget::Stored,
) -> std::io::Result<budget::Notional> {
    let warned = daily_warnings(state_dir, &stored, deployment, spend);
    let today =
        chrono::NaiveDate::parse_from_str(&spend.day, "%Y-%m-%d").unwrap_or(now.date_naive());
    let days = match &stored {
        budget::Stored::Read(state) => state.days.clone(),
        budget::Stored::Absent => std::collections::BTreeMap::new(),
        budget::Stored::Unreadable(_) => {
            crate::cli::ctx::say(format_args!(
                "greenlift: budget.json unreadable: the week's pace restarts from today"
            ));
            std::collections::BTreeMap::new()
        }
    };
    let share = match ceiling {
        Ceiling::Lift(micros) | Ceiling::Reset(micros) => micros,
        Ceiling::Pace => budget::week_pace(&days, today, windows.week_micros).share_micros,
    };
    let window = spend.window_micros.unwrap_or(0);
    let measured_day = budget::step_for(spend.spend_micros, share);
    let measured_window = match spend.window_micros {
        Some(window) => budget::step_for(window, windows.window_micros),
        None => budget::window_in_force(&stored, now),
    };
    let mut notional =
        budget::advance_notional(&stored, &spend.day, now, measured_day, measured_window);
    let (figure, budget_micros) = match notional.cause {
        budget::Cause::Window => (window, windows.window_micros),
        budget::Cause::Week | budget::Cause::Day => (spend.spend_micros, share),
    };
    for entered in std::mem::take(&mut notional.entered) {
        let Some(event) = budget::cause_event(
            entered,
            notional.cause,
            figure,
            budget_micros,
            deployment.billing,
        ) else {
            continue;
        };
        if let Err(error) = orch::append_json(state_dir, &event) {
            crate::cli::ctx::say(format_args!(
                "greenlift: could not append the {} event ({error}); the next tick tries again",
                entered.word()
            ));
            let kept = below(entered);
            notional.step = kept;
            notional.day_step = notional.day_step.min(kept);
            notional.window_paged = match &stored {
                budget::Stored::Read(state) => state.window_paged.clone(),
                budget::Stored::Absent | budget::Stored::Unreadable(_) => None,
            };
            break;
        }
        crate::cli::ctx::say(format_args!(
            "greenlift: {} (notional)",
            event["message"].as_str().unwrap_or_default()
        ));
    }
    if let Some(from) = notional.fell_from {
        let why = match ceiling {
            Ceiling::Reset(_) => budget::Cause::Week,
            Ceiling::Pace | Ceiling::Lift(_) => budget::Cause::Window,
        };
        let event = budget::lift_event(from, notional.step, why, deployment.billing);
        match orch::append_json(state_dir, &event) {
            Ok(()) => crate::cli::ctx::say(format_args!(
                "greenlift: {}",
                event["message"].as_str().unwrap_or_default()
            )),
            Err(error) => crate::cli::ctx::say(format_args!(
                "greenlift: could not append the budget_lift event ({error})"
            )),
        }
    }
    let state = budget::State {
        day: spend.day.clone(),
        step: notional.step,
        warned,
        day_step: Some(notional.day_step),
        window_step: notional.window_step,
        cause: Some(notional.cause),
        at: Some(now.to_rfc3339()),
        days: budget::record_day(&days, today, spend.spend_micros),
        window_paged: notional.window_paged.clone(),
        lifted: notional.lifted.clone(),
        limit_micros: Some(share),
    };
    budget::write_state(state_dir, &state)?;
    Ok(notional)
}

/// The once-a-day warnings (unparsable figures, estimated spend) and the
/// unreadable-record line; returns the day the warnings were last printed.
fn daily_warnings(
    state_dir: &Path,
    stored: &budget::Stored,
    deployment: &budget::Deployment,
    spend: &Spend,
) -> Option<String> {
    let mut warned = match stored {
        budget::Stored::Read(state) => state.warned.clone(),
        budget::Stored::Absent | budget::Stored::Unreadable(_) => None,
    };
    if budget::warn_today(stored, &spend.day) {
        let mut said = false;
        for warning in &deployment.warnings {
            crate::cli::ctx::say(warning);
            said = true;
        }
        if !spend.complete {
            crate::cli::ctx::say(format_args!(
                "greenlift: warning: {} session(s) had no cost today; USD {:.2} of the spend is estimated (greenlift usage import --session <id> adds one)",
                spend.estimated.len(),
                orch::usd(spend.estimate_micros)
            ));
            said = true;
        }
        if said {
            warned = Some(spend.day.clone());
        }
    }
    if let budget::Stored::Unreadable(why) = stored {
        crate::cli::ctx::say(format_args!(
            "greenlift: {} unreadable ({why}); today's step holds at downshift or higher, no alert sent",
            budget::state_path(state_dir).display()
        ));
    }
    warned
}

#[cfg(test)]
mod tests {
    use super::*;
    use greenlift::shared_state::fake::FakeState;
    use greenlift_programme::programme::orchestrator::Lift;
    use std::sync::Arc;

    fn deployment(billing: budget::Billing) -> budget::Deployment {
        budget::Deployment {
            billing,
            inferred: false,
            budget_micros: 100_000_000,
            stated_micros: None,
            windows: (billing == budget::Billing::Notional).then_some(budget::Windows {
                window_micros: 100_000_000,
                week_micros: 7_000_000_000,
            }),
            warnings: Vec::new(),
        }
    }

    #[test]
    fn start_help_says_what_a_raise_does_to_every_node() {
        let mut root = OrchestratorCommand::augment_subcommands(clap::Command::new("orchestrator"));
        let start = root.find_subcommand_mut("start").expect("start");
        let help = start.render_long_help().to_string();
        let entry = [
            "          The new spend ceiling, in micro-USD (1000000 is 1 USD), for today only",
            "          unless `--every-day` is given. Where nodes share a primary, raising",
            "          the ceiling resets every node's budget step: this node's at once, each",
            "          other node's at its next tick, measured again against the new figure.",
            "          A node on notional (subscription) spend resets only for a raise made",
            "          without `--every-day`. A node on its own state is unaffected by",
            "          another node's raise.",
        ]
        .join("\n");
        assert!(help.contains(&entry), "{help}");
    }

    #[test]
    fn start_help_says_a_running_tick_may_use_the_old_ceiling_once() {
        let mut root = OrchestratorCommand::augment_subcommands(clap::Command::new("orchestrator"));
        let start = root.find_subcommand_mut("start").expect("start");
        let help = start.render_long_help().to_string();
        let entry = [
            "          A tick already running on this node may still use the old ceiling",
            "          once. The next tick corrects the budget step; nothing to do.",
        ]
        .join("\n");
        assert!(help.contains(&entry), "{help}");
    }

    fn local_switch() -> FleetSwitch {
        FleetSwitch::new(Arc::new(greenlift::shared_state::LocalState::new()), None)
    }

    fn spend_of(micros: i64) -> Spend {
        Spend {
            day: orch::today(),
            spend_micros: micros,
            complete: true,
            at: orch::now_rfc3339(),
            estimated: Vec::new(),
            estimate_micros: 0,
            window_micros: Some(0),
        }
    }

    fn at(text: &str) -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::parse_from_rfc3339(text)
            .expect("rfc3339")
            .with_timezone(&chrono::Utc)
    }

    /// A notional tick at `now`: `day` spent today, `window` in 5 hours.
    fn tick_at(state: &Path, now: &str, day: i64, window: i64) {
        let now = at(now);
        let spend = Spend {
            day: now.format("%Y-%m-%d").to_string(),
            spend_micros: day,
            window_micros: Some(window),
            at: now.to_rfc3339(),
            ..spend_of(0)
        };
        let switch = local_switch();
        tick_measured(
            state,
            &switch,
            &deployment(budget::Billing::Notional),
            &spend,
            budget::Figure::Own(deployment(budget::Billing::Notional).budget_micros),
            now,
        );
    }

    fn events(state: &Path) -> Vec<serde_json::Value> {
        std::fs::read_to_string(orch::events_path(state))
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).expect("json line"))
            .collect()
    }

    /// One tick's budget work after the measure: the path `tick_budget`
    /// runs.
    fn tick(state: &Path, deployment: &budget::Deployment, micros: i64) {
        tick_measured(
            state,
            &local_switch(),
            deployment,
            &spend_of(micros),
            budget::Figure::Own(deployment.budget_micros),
            chrono::Utc::now(),
        );
    }

    #[test]
    fn the_tick_warns_once_at_70_percent() {
        let state = greenlift_core::test_support::short_temp_dir("budget-warn");
        let local = deployment(budget::Billing::Real);
        tick(&state, &local, 69_000_000);
        assert!(events(&state).is_empty());
        tick(&state, &local, 70_000_000);
        tick(&state, &local, 71_000_000);
        let lines = events(&state);
        assert_eq!(lines.len(), 1, "one line per step entered: {lines:?}");
        assert_eq!(lines[0]["kind"], "budget_warn");
        assert_eq!(lines[0]["pct"], 70);
        assert_eq!(
            budget::current_step(&state, &orch::today(), chrono::Utc::now()),
            budget::Step::Warn
        );
    }

    /// An event that could not be appended is entered again at the next
    /// tick: the step is kept below it, so its line is never lost.
    #[test]
    fn a_failed_append_keeps_the_step_below_until_the_line_is_written() {
        let state = greenlift_core::test_support::short_temp_dir("budget-append");
        let local = deployment(budget::Billing::Real);
        // A directory where events.jsonl goes: every append fails.
        std::fs::create_dir_all(orch::events_path(&state)).expect("block the log");
        tick(&state, &local, 86_000_000);
        assert_eq!(
            budget::current_step(&state, &orch::today(), chrono::Utc::now()),
            budget::Step::Normal
        );
        std::fs::remove_dir(orch::events_path(&state)).expect("unblock the log");
        tick(&state, &local, 86_000_000);
        let kinds: Vec<_> = events(&state)
            .iter()
            .map(|line| line["step"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(kinds, ["warn", "downshift"]);
        assert_eq!(
            budget::current_step(&state, &orch::today(), chrono::Utc::now()),
            budget::Step::Downshift
        );
    }

    #[test]
    fn locally_100_percent_pages_once_and_writes_no_stop() {
        let state = greenlift_core::test_support::short_temp_dir("budget-local");
        tick_at(&state, "2026-12-09T10:00:00Z", 150_000_000, 150_000_000);
        tick_at(&state, "2026-12-09T10:01:00Z", 150_000_000, 150_000_000);
        assert!(orch::stopped(&state).is_none());
        let kinds: Vec<String> = events(&state)
            .iter()
            .map(|line| format!("{}:{}", line["kind"], line["step"]))
            .collect();
        assert_eq!(
            kinds,
            [
                "\"budget_warn\":\"warn\"",
                "\"budget_downshift\":\"downshift\"",
                "\"budget_downshift\":\"downshift_all\"",
                "\"budget_downshift\":\"over\"",
            ]
        );
    }

    #[test]
    fn on_real_spend_100_percent_stops_and_trips_again_after_a_lift() {
        let state = greenlift_core::test_support::short_temp_dir("budget-real");
        let blue = deployment(budget::Billing::Real);
        tick(&state, &blue, 101_000_000);
        let stop = orch::stopped(&state).expect("a ceiling stop");
        assert_eq!(stop.source, Source::Ceiling);
        let trips = |state: &Path| {
            events(state)
                .iter()
                .filter(|line| line["kind"] == "kill_switch_tripped")
                .count()
        };
        assert_eq!(trips(&state), 1);
        // A person lifts it at the spend it tripped on; the step stays `over`.
        orch::write_lift(
            &state,
            &Lift {
                day: orch::today(),
                spend_micros: 101_000_000,
                ceiling_micros: None,
            },
        )
        .expect("lift");
        orch::remove_stop(&state).expect("start");
        tick(&state, &blue, 101_000_000);
        assert!(orch::stopped(&state).is_none(), "the lift allows its spend");
        tick(&state, &blue, 102_000_000);
        assert!(orch::stopped(&state).is_some(), "more spend trips again");
        assert_eq!(trips(&state), 2);
        let steps = events(&state)
            .iter()
            .filter(|line| line["kind"] != "kill_switch_tripped")
            .count();
        assert_eq!(steps, 3, "warn, downshift, downshift_all; never repeated");
    }

    #[test]
    fn a_resumed_session_that_was_also_launched_counts_once_from_midnight() {
        let resumed: std::collections::BTreeMap<String, String> = [
            ("l-1", "2026-12-09T08:00:00"),
            ("only-resumed", "2026-12-09T09:30:00"),
        ]
        .into_iter()
        .map(|(session, since)| (session.to_string(), since.to_string()))
        .collect();
        let measured = measured_sessions(
            vec!["l-1".into(), "l-1".into()],
            vec!["run-1".into()],
            resumed,
            "2026-12-09T00:00:00",
        );
        let one = |session: &str, group, since: &str| Measured {
            session: session.into(),
            group,
            since: since.into(),
        };
        assert_eq!(
            measured,
            vec![
                one("l-1", budget::SpendGroup::Launch, "2026-12-09T00:00:00"),
                one("run-1", budget::SpendGroup::Run, "2026-12-09T00:00:00"),
                one(
                    "only-resumed",
                    budget::SpendGroup::Resume,
                    "2026-12-09T09:30:00"
                ),
            ]
        );
    }

    #[test]
    fn an_unimported_resumed_session_keeps_its_rows_and_adds_no_estimate() {
        let one = |session: &str, group| Measured {
            session: session.into(),
            group,
            since: "2026-12-09T00:00:00".into(),
        };
        let measured = vec![
            one("known-launch", budget::SpendGroup::Launch),
            one("failed-resume", budget::SpendGroup::Resume),
        ];
        let by_session: std::collections::BTreeMap<String, (MicroUsd, CostCompleteness)> =
            [("known-launch", 500), ("failed-resume", 1_200)]
                .into_iter()
                .map(|(session, micros)| {
                    (
                        session.to_string(),
                        (MicroUsd::from_micros(micros), CostCompleteness::Actual),
                    )
                })
                .collect();
        let unimported: std::collections::BTreeSet<String> =
            ["failed-resume".to_string()].into_iter().collect();
        let rows = session_rows(
            &measured,
            &by_session,
            &unimported,
            &std::collections::BTreeMap::new(),
        );
        assert!(!rows[1].known, "a failed import is not known");
        assert_eq!(rows[1].micros, 1_200, "its recorded rows stay");
        let estimated = budget::with_estimates(&rows);
        assert_eq!(estimated.total_micros, 1_700);
        assert_eq!(estimated.estimate_micros, 0, "no median for a resume");
        assert!(!estimated.all_known, "the spend is a lower bound");
    }

    fn actor_row(readback: Option<actor::Readback>, since: &str) -> Vec<budget::SessionSpend> {
        let measured = vec![Measured {
            session: "in-actor".into(),
            group: budget::SpendGroup::Launch,
            since: since.into(),
        }];
        let actors = [("in-actor".to_string(), readback)].into_iter().collect();
        session_rows(
            &measured,
            &std::collections::BTreeMap::new(),
            &std::collections::BTreeSet::new(),
            &actors,
        )
    }

    fn readback(usd: i64, finished: &str) -> Option<actor::Readback> {
        Some(actor::Readback {
            micros: usd * 1_000_000,
            finished: finished.into(),
        })
    }

    #[test]
    fn an_actor_flag_survives_the_launch_record() {
        let state = greenlift_core::test_support::short_temp_dir("ceiling-actor");
        let launches = record::launches_dir(&state);
        let session = "0a1b2c3d-0000-4000-8000-00000000beef";
        record::write(
            &launches,
            &LaunchRecord {
                version: 1,
                repo: "r".into(),
                repo_key: "r".into(),
                slug: "p".into(),
                ticket: "t1".into(),
                session: session.into(),
                driver: session.into(),
                pid: None,
                started: None,
                launcher_pid: None,
                launched_at: 0,
                launched_at_ms: None,
                actor: true,
                resume: None,
                heartbeat: None,
                claimed_at: None,
                cluster: false,
                charged: Vec::new(),
                by_tick: false,
            },
        )
        .expect("record");
        assert_eq!(
            launched_sessions(&state),
            (vec![(session.to_string(), true)], true)
        );
    }

    #[test]
    fn a_session_run_in_an_actor_trips_the_ceiling() {
        let rows = actor_row(readback(30, "2026-12-09T12:00:00"), "2026-12-09T00:00:00");
        let spend = budget::with_estimates(&rows);
        assert_eq!(spend.total_micros, 30_000_000);
        assert!(spend.all_known);
        assert!(orch::trips(spend.total_micros, 25_000_000, None));
        let stop = orch::ceiling_stop(
            spend.total_micros,
            25_000_000,
            orch::now_rfc3339(),
            "2026-12-09".into(),
        );
        assert_eq!(
            stop.reason,
            "daily spend USD 30.00 passed the USD 25.00 ceiling"
        );
    }

    #[test]
    fn an_actor_session_without_a_readback_is_unknown_not_zero() {
        let rows = actor_row(None, "2026-12-09T00:00:00");
        assert!(!rows[0].known);
        assert_eq!(rows[0].micros, 0);
    }

    #[test]
    fn an_actor_result_counts_in_the_sums_whose_bound_it_finished_after() {
        let finished = "2026-12-09T00:30:00";
        // The window's bound is yesterday 20:00, the day's 00:00.
        let window = actor_row(readback(30, finished), "2026-12-08T20:00:00");
        let day_before = actor_row(readback(30, finished), "2026-12-09T00:00:00");
        let after = actor_row(readback(30, finished), "2026-12-09T00:30:01");
        assert_eq!(window[0].micros, 30_000_000);
        assert_eq!(day_before[0].micros, 30_000_000);
        assert_eq!(after[0].micros, 0, "finished before the bound");
        let on_the_bound = actor_row(readback(30, finished), finished);
        assert_eq!(
            on_the_bound[0].micros, 30_000_000,
            "the bound itself counts"
        );
        assert!(after[0].known);
    }

    #[test]
    fn the_window_counts_across_midnight_and_the_day_from_midnight() {
        // At 01:00 the window starts at 20:00 yesterday, before 00:00.
        let resumed: std::collections::BTreeMap<String, String> = [("res", "2026-12-08T21:30:00")]
            .into_iter()
            .map(|(session, since)| (session.to_string(), since.to_string()))
            .collect();
        let floor = "2026-12-08T20:00:00";
        let measured = measured_sessions(vec!["l-22h".into()], Vec::new(), resumed, floor);
        let since = |rows: Vec<Measured>| -> Vec<String> {
            rows.into_iter().map(|one| one.since).collect()
        };
        assert_eq!(
            since(clamped(&measured, "2026-12-09T00:00:00")),
            ["2026-12-09T00:00:00", "2026-12-09T00:00:00"],
            "the day sum keeps its 00:00 bound"
        );
        assert_eq!(
            since(clamped(&measured, floor)),
            ["2026-12-08T20:00:00", "2026-12-08T21:30:00"],
            "the window reaches back past midnight"
        );
    }

    #[test]
    fn a_notional_window_step_rolls_off_with_one_lift() {
        let state = greenlift_core::test_support::short_temp_dir("budget-roll");
        // 88 of the 100 window: downshift, caused by the window.
        tick_at(&state, "2026-12-09T10:00:00Z", 88_000_000, 88_000_000);
        let now = at("2026-12-09T10:00:30Z");
        assert_eq!(
            budget::current_step(&state, "2026-12-09", now),
            budget::Step::Downshift
        );
        let lines = events(&state);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(lines[1]["window"], "5h");
        assert_eq!(
            lines[1]["message"],
            "5-hour window 88% (USD 88 of 100): downshift; new tickets run on sonnet"
        );
        // 15:01: the window rolled; the day's share (1000) is far.
        tick_at(&state, "2026-12-09T15:01:00Z", 88_000_000, 0);
        tick_at(&state, "2026-12-09T15:02:00Z", 88_000_000, 0);
        let lines = events(&state);
        assert_eq!(lines.len(), 3, "one lift, not one per tick: {lines:?}");
        assert_eq!(lines[2]["kind"], "budget_lift");
        assert_eq!(
            lines[2]["message"],
            "5-hour window rolled: downshift -> normal"
        );
        assert_eq!(
            budget::current_step(&state, "2026-12-09", at("2026-12-09T15:03:00Z")),
            budget::Step::Normal
        );
        let budget::Stored::Read(record) = budget::read_state(&state) else {
            panic!("a record");
        };
        assert_eq!(record.days.get("2026-12-09"), Some(&88_000_000));
    }

    #[test]
    fn the_week_pace_reads_the_days_recorded_before_today() {
        let state = greenlift_core::test_support::short_temp_dir("budget-pace");
        // Monday spends 6000 of a 7000 week; Tuesday's share is 1000 / 6.
        tick_at(&state, "2026-12-07T20:00:00Z", 6_000_000_000, 0);
        tick_at(&state, "2026-12-08T09:00:00Z", 150_000_000, 0);
        let budget::Stored::Read(record) = budget::read_state(&state) else {
            panic!("a record");
        };
        // 150 of a 166.67 share is 90%: downshift, set by the week.
        assert_eq!(record.step, budget::Step::Downshift);
        assert_eq!(record.cause, Some(budget::Cause::Week));
        let last = events(&state).pop().expect("an event");
        assert_eq!(last["window"], "week");
    }

    #[test]
    fn a_new_ceiling_with_the_spend_unread_keeps_the_window_and_the_day() {
        let state = greenlift_core::test_support::short_temp_dir("budget-unread");
        let now = chrono::Utc::now();
        let day = now.format("%Y-%m-%d").to_string();
        let local = deployment(budget::Billing::Notional);
        let spend = Spend {
            day: day.clone(),
            spend_micros: 40_000_000,
            window_micros: Some(90_000_000),
            at: now.to_rfc3339(),
            ..spend_of(0)
        };
        tick_measured(
            &state,
            &local_switch(),
            &local,
            &spend,
            budget::Figure::Own(local.budget_micros),
            now,
        );
        assert_eq!(
            budget::current_step(&state, &day, now),
            budget::Step::Downshift
        );
        let windows = local.windows.expect("notional");
        reset_notional(&state, &local, windows, &day, None, 500_000_000, now).expect("reset");
        let budget::Stored::Read(record) = budget::read_state(&state) else {
            panic!("a record");
        };
        assert_eq!(
            record.window_step,
            budget::Step::Downshift,
            "the window holds"
        );
        assert_eq!(record.step, budget::Step::Downshift);
        assert_eq!(record.days.get(&day), Some(&40_000_000), "the day is kept");
        assert_eq!(record.limit_micros, Some(500_000_000));
    }

    #[test]
    fn start_reuses_a_spend_under_ten_minutes_old_only() {
        let now = at("2026-12-09T10:00:00Z");
        let recorded = |age_secs: i64, window: Option<i64>| Spend {
            day: "2026-12-09".into(),
            at: (now - chrono::Duration::seconds(age_secs)).to_rfc3339(),
            window_micros: window,
            ..spend_of(0)
        };
        assert!(reusable(&recorded(9 * 60, Some(1)), now));
        assert!(!reusable(&recorded(11 * 60, Some(1)), now));
        assert!(!reusable(&recorded(-60, Some(1)), now), "a future stamp");
        assert!(!reusable(&recorded(60, None), now), "a record before t34");
        let mut torn = recorded(60, Some(1));
        torn.at = "soon".into();
        assert!(!reusable(&torn, now));
    }

    #[test]
    fn every_notional_start_line_fits_80_columns() {
        let state = greenlift_core::test_support::short_temp_dir("budget-lines");
        tick_at(&state, "2026-12-09T10:00:00Z", 93_040_000, 97_000_000);
        let now = at("2026-12-09T10:05:00Z");
        let spend = Spend {
            day: "2026-12-09".into(),
            spend_micros: 93_040_000,
            window_micros: Some(41_200_000),
            at: at("2026-12-09T10:00:00Z").to_rfc3339(),
            ..spend_of(0)
        };
        let windows = budget::Windows {
            window_micros: 102_000_000,
            week_micros: 5_026_000_000,
        };
        let lines = notional_lines(&state, "2026-12-09", Some(&spend), now, windows);
        for line in &lines {
            assert!(line.len() <= 80, "{} columns: {line}", line.len());
        }
        for step in budget::Step::ALL {
            for line in window_hold_lines(step, now) {
                assert!(line.len() <= 80, "{} columns: {line}", line.len());
            }
        }
        assert_eq!(lines[0], "budget: downshift_all, set by the 5-hour window");
        assert_eq!(lines[1], "  driver and event runs on sonnet, from 95%");
        assert!(lines
            .iter()
            .any(|line| line == "  lifts by 15:05Z at the latest if no new spend"));
        assert!(lines
            .iter()
            .any(|line| line == "  measured 10:00Z (5 min ago)"));
        assert!(lines
            .iter()
            .any(|line| line == "  5-hour window: USD 41.20 of 102.00 (40%)"));
        assert!(
            lines
                .iter()
                .any(|line| line == "  today: USD 93.04 (9% of share)"),
            "{lines:?}"
        );
    }

    #[test]
    fn a_result_file_beside_a_record_is_not_read_as_a_record() {
        let state = greenlift_core::test_support::short_temp_dir("ceiling-records");
        let launches = record::launches_dir(&state);
        let session = "0a1b2c3d-0000-4000-8000-00000000abcd";
        record::write(
            &launches,
            &LaunchRecord {
                version: 1,
                repo: "r".into(),
                repo_key: "r".into(),
                slug: "p".into(),
                ticket: "t1".into(),
                session: session.into(),
                driver: session.into(),
                pid: None,
                started: None,
                launcher_pid: None,
                launched_at: 0,
                launched_at_ms: None,
                actor: false,
                resume: None,
                heartbeat: None,
                claimed_at: None,
                cluster: false,
                charged: Vec::new(),
                by_tick: false,
            },
        )
        .expect("record");
        std::fs::write(
            record::result_path(&launches, session),
            r#"{"type":"result"}"#,
        )
        .expect("result");
        assert_eq!(
            launched_sessions(&state),
            (vec![(session.to_string(), false)], true)
        );
    }

    fn fleet_of(primary: &FakeState, name: &str) -> FleetSwitch {
        FleetSwitch::new(Arc::new(primary.clone()), Some(name.to_string()))
    }

    fn down() -> FakeState {
        let primary = FakeState::new();
        primary.set_degraded(Some("gone"));
        primary
    }

    fn start_with(
        state: &Path,
        switch: FleetSwitch,
        ceiling: NewCeiling,
        deployment: &budget::Deployment,
        micros: i64,
    ) -> Result<CliOutcome, CliError> {
        let read = |_: &Path, _| Ok(spend_of(micros));
        start(state, ceiling, deployment, &read, &switch)
    }

    #[test]
    fn a_stop_with_the_primary_down_keeps_the_local_stop_and_is_blocked() {
        let state = greenlift_core::test_support::short_temp_dir("fleet-stop-down");
        let outcome = stop(&state, None, || Ok(fleet_of(&down(), "mac"))).expect("stop");
        assert_eq!(outcome, CliOutcome::Blocked);
        let file = orch::stopped(&state).expect("the local stop");
        assert!(!file.shared, "the primary did not take it");
        // A state that cannot be built stops this node all the same.
        let state = greenlift_core::test_support::short_temp_dir("fleet-stop-unbuilt");
        let unbuilt = || {
            assert!(orch::stopped(&state).is_some(), "written before the build");
            Err(CliError::Usage {
                detail: "no client".into(),
            })
        };
        let outcome = stop(&state, None, unbuilt).expect("stop");
        assert_eq!(outcome, CliOutcome::Blocked);
        assert!(orch::stopped(&state).is_some());
    }

    #[test]
    fn a_stop_run_again_shares_the_stop_of_a_node_stopped_alone() {
        let state = greenlift_core::test_support::short_temp_dir("fleet-stop-again");
        let primary = FakeState::new();
        primary.set_degraded(Some("gone"));
        stop(&state, None, || Ok(fleet_of(&primary, "mac"))).expect("stop");
        primary.set_degraded(None);
        let outcome = stop(&state, None, || Ok(fleet_of(&primary, "mac"))).expect("stop");
        assert_eq!(outcome, CliOutcome::Accepted);
        assert!(orch::stopped(&state).expect("stopped").shared);
        let peer = greenlift_core::test_support::short_temp_dir("fleet-stop-peer");
        let gate = fleet_of(&primary, "homelab").stopped(&peer, Mirror::ReadOnly);
        assert_eq!(gate.expect("the peer is stopped").source, Source::Person);
    }

    #[test]
    fn a_start_with_the_primary_down_changes_nothing_and_is_blocked() {
        let state = greenlift_core::test_support::short_temp_dir("fleet-start-down");
        stop(&state, None, || Ok(fleet_of(&down(), "mac"))).expect("stop");
        let before = orch::stopped(&state);
        let outcome = start_with(
            &state,
            fleet_of(&down(), "mac"),
            NewCeiling::Keep,
            &deployment(budget::Billing::Real),
            0,
        )
        .expect("start");
        assert_eq!(outcome, CliOutcome::Blocked);
        assert_eq!(orch::stopped(&state), before);
        assert_eq!(orch::read_lift(&state, &orch::today()), None);
    }

    #[test]
    fn every_day_set_on_one_node_trips_the_other_at_that_figure() {
        let primary = FakeState::new();
        let mac = greenlift_core::test_support::short_temp_dir("fleet-every-mac");
        let homelab = greenlift_core::test_support::short_temp_dir("fleet-every-homelab");
        let billed = deployment(budget::Billing::Real);
        let outcome = start_with(
            &mac,
            fleet_of(&primary, "mac"),
            NewCeiling::EveryDay(10_000_000),
            &billed,
            0,
        )
        .expect("start");
        assert_eq!(outcome, CliOutcome::Accepted);
        let peer = fleet_of(&primary, "homelab");
        tick_fleet(
            &homelab,
            &peer,
            billed.clone(),
            spend_of(11_000_000),
            chrono::Utc::now(),
        );
        let stop = orch::stopped(&homelab).expect("tripped at the standing figure");
        assert_eq!(stop.ceiling_micros, Some(10_000_000));
    }

    #[test]
    fn a_node_whose_stated_budget_is_not_the_standing_one_says_so() {
        let primary = FakeState::new();
        let stating = |micros| budget::Deployment {
            budget_micros: micros,
            stated_micros: Some(micros),
            ..deployment(budget::Billing::Real)
        };
        let figures = |name: &str, micros| {
            let switch = fleet_of(&primary, name);
            fleet_figures(&switch, stating(micros), spend_of(0))
                .expect("read")
                .0
        };
        // The first writer fills the standing ceiling and agrees with it.
        let first = figures("mac", 25_000_000);
        assert_eq!(first.budget_micros, 25_000_000);
        assert!(first.warnings.is_empty(), "{:?}", first.warnings);
        let second = figures("homelab", 100_000_000);
        assert_eq!(second.budget_micros, 25_000_000, "both trip at one figure");
        assert_eq!(second.warnings.len(), 1, "{:?}", second.warnings);
        assert!(second.warnings[0].contains("--every-day"));

        // The widest figures there are still wrap at 80 columns.
        let primary = FakeState::new();
        let widest = |name: &str, micros| {
            let switch = fleet_of(&primary, name);
            fleet_figures(&switch, stating(micros), spend_of(0))
                .expect("read")
                .0
        };
        widest("mac", i64::MAX);
        let warned = widest("homelab", i64::MAX - 1_000_000).warnings;
        assert_eq!(warned.len(), 1, "{warned:?}");
        assert!(
            warned[0].lines().all(|line| line.chars().count() <= 80),
            "{}",
            warned[0]
        );
        assert!(
            warned[0].lines().any(|line| line
                == "    greenlift orchestrator start --ceiling-micros <micro-USD> --every-day"),
            "{}",
            warned[0]
        );
    }

    #[test]
    fn a_limit_a_peer_raised_is_the_one_the_step_judges() {
        let primary = FakeState::new();
        let mac = greenlift_core::test_support::short_temp_dir("fleet-raise-mac");
        let homelab = greenlift_core::test_support::short_temp_dir("fleet-raise-homelab");
        let billed = deployment(budget::Billing::Real);
        let raised = NewCeiling::Today(1_000_000_000);
        start_with(&mac, fleet_of(&primary, "mac"), raised, &billed, 0).expect("start");
        // 90 of this node's own 100, of the raised 1000.
        let held = tick_fleet(
            &homelab,
            &fleet_of(&primary, "homelab"),
            billed,
            spend_of(90_000_000),
            chrono::Utc::now(),
        );
        assert_eq!(held, None);
        assert_eq!(
            budget::current_step(&homelab, &orch::today(), chrono::Utc::now()),
            budget::Step::Normal
        );
    }

    #[test]
    fn a_trip_the_primary_did_not_confirm_holds_this_pass_and_writes_no_stop() {
        let state = greenlift_core::test_support::short_temp_dir("fleet-unconfirmed");
        let primary = FakeState::new();
        let gone = primary.clone();
        primary.before_next_swap(move || gone.set_degraded(Some("gone")));
        let held = tick_fleet(
            &state,
            &fleet_of(&primary, "mac"),
            deployment(budget::Billing::Real),
            spend_of(101_000_000),
            chrono::Utc::now(),
        );
        assert_eq!(held.expect("held").source, Source::Unread);
        assert!(orch::stopped(&state).is_none());
    }

    #[test]
    fn a_start_that_leaves_a_newer_stop_is_blocked() {
        let state = greenlift_core::test_support::short_temp_dir("fleet-start-newer");
        let primary = FakeState::new();
        let peer = fleet_of(&primary, "homelab");
        let peer_dir = greenlift_core::test_support::short_temp_dir("fleet-start-newer-peer");
        primary.before_next_swap(move || {
            peer.share_stop(&peer_dir, &person_stop("newer"))
                .expect("shared");
        });
        let outcome = start_with(
            &state,
            fleet_of(&primary, "mac"),
            NewCeiling::Today(1),
            &deployment(budget::Billing::Real),
            0,
        )
        .expect("start");
        assert_eq!(outcome, CliOutcome::Blocked);
        assert_eq!(orch::stopped(&state).expect("stopped").reason, "newer");
    }

    #[test]
    fn every_day_on_a_local_state_is_a_usage_error_naming_the_variable() {
        let state = greenlift_core::test_support::short_temp_dir("fleet-every-local");
        let error = start_with(
            &state,
            local_switch(),
            NewCeiling::EveryDay(1),
            &deployment(budget::Billing::Real),
            0,
        )
        .expect_err("usage");
        assert!(matches!(error, CliError::Usage { .. }));
        assert!(error.to_string().contains(budget::BUDGET_ENV), "{error}");
    }

    #[test]
    fn a_subscription_node_keeps_the_weeks_pace_under_a_standing_ceiling() {
        let primary = FakeState::new();
        let state = greenlift_core::test_support::short_temp_dir("fleet-pace");
        let switch = fleet_of(&primary, "mac");
        switch.ceiling(Some(1_000_000)).expect("a standing ceiling");
        // 150 of a 1000 share: far under, whatever the standing figure says.
        tick_fleet(
            &state,
            &switch,
            deployment(budget::Billing::Notional),
            spend_of(150_000_000),
            chrono::Utc::now(),
        );
        assert_eq!(
            budget::current_step(&state, &orch::today(), chrono::Utc::now()),
            budget::Step::Normal
        );
        assert!(orch::stopped(&state).is_none());
    }

    fn record_of(state: &Path) -> budget::State {
        match budget::read_state(state) {
            budget::Stored::Read(record) => record,
            other => panic!("no record: {other:?}"),
        }
    }

    fn step_and_limit(state: &Path) -> (budget::Step, Option<i64>) {
        let record = record_of(state);
        (record.step, record.limit_micros)
    }

    /// One `tick_fleet` at `spent`, with no window spend.
    fn fleet_tick(state: &Path, switch: &FleetSwitch, deployment: &budget::Deployment, spent: i64) {
        tick_fleet(
            state,
            switch,
            deployment.clone(),
            spend_of(spent),
            chrono::Utc::now(),
        );
    }

    /// `mac`, billed and with nothing spent, sets a figure.
    fn peer_sets(primary: &FakeState, ceiling: NewCeiling) {
        let mac = greenlift_core::test_support::short_temp_dir("fleet-peer-sets");
        let billed = deployment(budget::Billing::Real);
        start_with(&mac, fleet_of(primary, "mac"), ceiling, &billed, 0).expect("start");
        assert_eq!(
            record_of(&mac).limit_micros,
            match ceiling {
                NewCeiling::Keep => None,
                NewCeiling::Today(limit) | NewCeiling::EveryDay(limit) => Some(limit),
            }
        );
    }

    /// A subscription whose share today is USD 100 with nothing spent before.
    fn subscription_of_100() -> budget::Deployment {
        let today = chrono::Utc::now().date_naive();
        let days_left = budget::week_pace(&Default::default(), today, 0).days_left;
        budget::Deployment {
            windows: Some(budget::Windows {
                window_micros: 100_000_000,
                week_micros: 100_000_000 * days_left,
            }),
            ..deployment(budget::Billing::Notional)
        }
    }

    fn lifts(state: &Path) -> Vec<serde_json::Value> {
        events(state)
            .into_iter()
            .filter(|line| line["kind"] == "budget_lift")
            .map(|line| line["message"].clone())
            .collect()
    }

    #[test]
    fn a_ceiling_a_peer_raised_for_today_returns_a_downshifted_node_to_its_full_step() {
        let primary = FakeState::new();
        let homelab = greenlift_core::test_support::short_temp_dir("fleet-reset-today");
        let switch = fleet_of(&primary, "homelab");
        let billed = deployment(budget::Billing::Real);
        fleet_tick(&homelab, &switch, &billed, 90_000_000);
        assert_eq!(
            step_and_limit(&homelab),
            (budget::Step::Downshift, Some(100_000_000))
        );
        let before = events(&homelab);
        peer_sets(&primary, NewCeiling::Today(1_000_000_000));
        let raised = (budget::Step::Normal, Some(1_000_000_000));
        fleet_tick(&homelab, &switch, &billed, 90_000_000);
        assert_eq!(step_and_limit(&homelab), raised);
        fleet_tick(&homelab, &switch, &billed, 90_000_000);
        assert_eq!(step_and_limit(&homelab), raised);
        assert_eq!(events(&homelab), before, "a fall pages nothing");

        // More spend at the new figure enters each step again, once.
        fleet_tick(&homelab, &switch, &billed, 860_000_000);
        fleet_tick(&homelab, &switch, &billed, 860_000_000);
        let entered: Vec<_> = events(&homelab)[before.len()..]
            .iter()
            .map(|line| line["step"].clone())
            .collect();
        assert_eq!(entered, ["warn", "downshift"]);
    }

    #[test]
    fn a_standing_ceiling_a_peer_raised_lifts_the_step() {
        let primary = FakeState::new();
        let homelab = greenlift_core::test_support::short_temp_dir("fleet-reset-every");
        let switch = fleet_of(&primary, "homelab");
        let billed = deployment(budget::Billing::Real);
        fleet_tick(&homelab, &switch, &billed, 90_000_000);
        assert_eq!(record_of(&homelab).step, budget::Step::Downshift);
        peer_sets(&primary, NewCeiling::EveryDay(1_000_000_000));
        fleet_tick(&homelab, &switch, &billed, 90_000_000);
        assert_eq!(
            step_and_limit(&homelab),
            (budget::Step::Normal, Some(1_000_000_000))
        );
    }

    /// One `tick_fleet` at 90 spent that has read the standing ceiling when
    /// `homelab`'s own `start --every-day` sets it to `limit`.
    /// Answers the step and figure that start recorded.
    fn tick_raced_by_every_day(
        primary: &FakeState,
        homelab: &Path,
        limit: i64,
    ) -> (budget::Step, Option<i64>) {
        let (row, state) = (primary.clone(), homelab.to_path_buf());
        let (sent, started) = std::sync::mpsc::channel();
        // The tick's first control read settles the mirror; its second is
        // the standing ceiling.
        primary.after_next_control_read(move || {
            row.clone().after_next_control_read(move || {
                let own = fleet_of(&row, "homelab");
                let billed = deployment(budget::Billing::Real);
                start_with(
                    &state,
                    own,
                    NewCeiling::EveryDay(limit),
                    &billed,
                    90_000_000,
                )
                .expect("start");
                sent.send(step_and_limit(&state)).expect("the test listens");
            });
        });
        let switch = fleet_of(primary, "homelab");
        fleet_tick(
            homelab,
            &switch,
            &deployment(budget::Billing::Real),
            90_000_000,
        );
        started.try_recv().expect("the start ran inside the tick")
    }

    /// The lag is deliberate: the tick reads the row before it takes the
    /// lock, and the next tick corrects the step.
    #[test]
    fn a_ceiling_this_node_changes_mid_tick_is_judged_at_the_old_figure_for_one_pass() {
        let primary = FakeState::new();
        let homelab = greenlift_core::test_support::short_temp_dir("fleet-race");
        let switch = fleet_of(&primary, "homelab");
        let billed = deployment(budget::Billing::Real);
        let low = (budget::Step::Downshift, Some(100_000_000));
        let high = (budget::Step::Normal, Some(1_000_000_000));
        let steps_entered = || -> Vec<_> {
            events(&homelab)
                .iter()
                .map(|line| line["step"].clone())
                .collect()
        };
        switch.ceiling(Some(1_000_000_000)).expect("the ceiling");
        fleet_tick(&homelab, &switch, &billed, 90_000_000);
        assert_eq!(step_and_limit(&homelab), high);

        let started = tick_raced_by_every_day(&primary, &homelab, 100_000_000);
        assert_eq!(started, low);
        assert_eq!(step_and_limit(&homelab), high, "lowered: one pass behind");
        fleet_tick(&homelab, &switch, &billed, 90_000_000);
        assert_eq!(step_and_limit(&homelab), low);
        assert_eq!(steps_entered(), ["warn", "downshift", "warn", "downshift"]);

        let started = tick_raced_by_every_day(&primary, &homelab, 1_000_000_000);
        assert_eq!(started, high);
        assert_eq!(step_and_limit(&homelab), low, "raised: one pass behind");
        assert_eq!(steps_entered()[4..], ["warn", "downshift"]);
        fleet_tick(&homelab, &switch, &billed, 90_000_000);
        assert_eq!(step_and_limit(&homelab), high);
        assert_eq!(steps_entered().len(), 6, "a fall pages nothing");
    }

    /// A tick still holding the older figures trips at the row's ceiling.
    #[test]
    fn a_tick_behind_a_lowered_ceiling_still_trips_at_the_new_figure() {
        let primary = FakeState::new();
        let homelab = greenlift_core::test_support::short_temp_dir("fleet-race-trip");
        let billed = deployment(budget::Billing::Real);
        let own = fleet_of(&primary, "homelab");
        let lowered = NewCeiling::EveryDay(100_000_000);
        start_with(&homelab, own, lowered, &billed, 90_000_000).expect("start");
        let older = budget::Deployment {
            budget_micros: 1_000_000_000,
            ..billed
        };
        tick_measured(
            &homelab,
            &fleet_of(&primary, "homelab"),
            &older,
            &spend_of(101_000_000),
            budget::Figure::Row(older.budget_micros),
            chrono::Utc::now(),
        );
        let stop = orch::stopped(&homelab).expect("tripped");
        assert_eq!(stop.ceiling_micros, Some(100_000_000));
    }

    #[test]
    fn a_plain_start_leaves_a_pending_raise_for_the_tick() {
        let primary = FakeState::new();
        let homelab = greenlift_core::test_support::short_temp_dir("fleet-reset-plain");
        let switch = fleet_of(&primary, "homelab");
        let billed = deployment(budget::Billing::Real);
        fleet_tick(&homelab, &switch, &billed, 90_000_000);
        peer_sets(&primary, NewCeiling::Today(1_000_000_000));
        let before = record_of(&homelab);
        let own = fleet_of(&primary, "homelab");
        start_with(&homelab, own, NewCeiling::Keep, &billed, 90_000_000).expect("start");
        assert_eq!(record_of(&homelab), before);
        fleet_tick(&homelab, &switch, &billed, 90_000_000);
        assert_eq!(record_of(&homelab).step, budget::Step::Normal);
    }

    #[test]
    fn a_subscription_start_for_every_day_leaves_the_record() {
        let primary = FakeState::new();
        let homelab = greenlift_core::test_support::short_temp_dir("fleet-reset-sub-every");
        let subscription = subscription_of_100();
        fleet_tick(
            &homelab,
            &fleet_of(&primary, "homelab"),
            &subscription,
            90_000_000,
        );
        let before = record_of(&homelab);
        let own = fleet_of(&primary, "homelab");
        let every_day = NewCeiling::EveryDay(1_000_000_000);
        start_with(&homelab, own, every_day, &subscription, 90_000_000).expect("start");
        assert_eq!(record_of(&homelab), before);
    }

    #[test]
    fn a_raise_the_spend_still_fills_keeps_the_downshift() {
        let primary = FakeState::new();
        let homelab = greenlift_core::test_support::short_temp_dir("fleet-reset-filled");
        let switch = fleet_of(&primary, "homelab");
        let billed = deployment(budget::Billing::Real);
        fleet_tick(&homelab, &switch, &billed, 90_000_000);
        let before = events(&homelab);
        peer_sets(&primary, NewCeiling::Today(101_000_000));
        fleet_tick(&homelab, &switch, &billed, 90_000_000);
        assert_eq!(
            step_and_limit(&homelab),
            (budget::Step::Downshift, Some(101_000_000))
        );
        assert_eq!(events(&homelab), before);
    }

    #[test]
    fn a_raised_lift_lowers_a_subscription_nodes_day_step() {
        let primary = FakeState::new();
        let homelab = greenlift_core::test_support::short_temp_dir("fleet-reset-sub");
        let switch = fleet_of(&primary, "homelab");
        let subscription = subscription_of_100();
        peer_sets(&primary, NewCeiling::Today(100_000_000));
        fleet_tick(&homelab, &switch, &subscription, 90_000_000);
        assert_eq!(
            step_and_limit(&homelab),
            (budget::Step::Downshift, Some(100_000_000))
        );
        peer_sets(&primary, NewCeiling::Today(1_000_000_000));
        let raised = (budget::Step::Normal, Some(1_000_000_000));
        fleet_tick(&homelab, &switch, &subscription, 90_000_000);
        assert_eq!(step_and_limit(&homelab), raised);
        fleet_tick(&homelab, &switch, &subscription, 90_000_000);
        assert_eq!(step_and_limit(&homelab), raised);
        assert_eq!(
            lifts(&homelab),
            ["new ceiling for today: downshift -> normal"]
        );
    }

    #[test]
    fn a_first_lift_above_the_weeks_share_lowers_the_day_step() {
        let primary = FakeState::new();
        let homelab = greenlift_core::test_support::short_temp_dir("fleet-reset-pace");
        let switch = fleet_of(&primary, "homelab");
        let subscription = subscription_of_100();
        fleet_tick(&homelab, &switch, &subscription, 90_000_000);
        assert_eq!(
            step_and_limit(&homelab),
            (budget::Step::Downshift, Some(100_000_000))
        );
        peer_sets(&primary, NewCeiling::Today(1_000_000_000));
        fleet_tick(&homelab, &switch, &subscription, 90_000_000);
        assert_eq!(record_of(&homelab).step, budget::Step::Normal);
        assert_eq!(lifts(&homelab).len(), 1);
    }

    #[test]
    fn a_window_step_holds_over_a_raised_lift() {
        let primary = FakeState::new();
        let homelab = greenlift_core::test_support::short_temp_dir("fleet-reset-window");
        let switch = fleet_of(&primary, "homelab");
        let subscription = subscription_of_100();
        let tick = || {
            let spend = Spend {
                window_micros: Some(96_000_000),
                ..spend_of(90_000_000)
            };
            let now = chrono::Utc::now();
            tick_fleet(&homelab, &switch, subscription.clone(), spend, now);
        };
        tick();
        peer_sets(&primary, NewCeiling::Today(1_000_000_000));
        tick();
        let record = record_of(&homelab);
        assert_eq!(record.step, budget::Step::DownshiftAll);
        assert_eq!(record.day_step, Some(budget::Step::Normal));
        assert!(lifts(&homelab).is_empty());
    }

    #[test]
    fn a_nodes_own_higher_budget_never_lowers_the_step() {
        let billed = deployment(budget::Billing::Real);
        let richer = budget::Deployment {
            budget_micros: 1_000_000_000,
            ..billed.clone()
        };
        // Local state, then a shared one with no standing ceiling.
        let primary = FakeState::new();
        for switch in [local_switch(), fleet_of(&primary, "homelab")] {
            let state = greenlift_core::test_support::short_temp_dir("fleet-reset-own");
            fleet_tick(&state, &switch, &billed, 90_000_000);
            fleet_tick(&state, &switch, &richer, 90_000_000);
            assert_eq!(
                step_and_limit(&state),
                (budget::Step::Downshift, Some(1_000_000_000))
            );
        }
    }

    #[test]
    fn a_record_without_a_figure_is_not_reset_and_gets_one() {
        let primary = FakeState::new();
        let state = greenlift_core::test_support::short_temp_dir("fleet-reset-old");
        let switch = fleet_of(&primary, "homelab");
        switch
            .ceiling(Some(1_000_000_000))
            .expect("a standing ceiling");
        let old = budget::State {
            day: orch::today(),
            step: budget::Step::Downshift,
            ..budget::State::default()
        };
        budget::write_state(&state, &old).expect("write");
        let billed = deployment(budget::Billing::Real);
        fleet_tick(&state, &switch, &billed, 90_000_000);
        assert_eq!(
            step_and_limit(&state),
            (budget::Step::Downshift, Some(1_000_000_000))
        );
    }
}
