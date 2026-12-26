// holds-until: 2027-01-14 — 30-day growth over the greenspotter-size limit of 200 lines, until the window passes the drive-only and spend-ceiling additions
//! `greenlift orchestrator stop | start`: the person's kill switch for every
//! tick-driven session start and resume, and the spend measure the daily
//! ceiling reads (ticket t23). The records and decisions live in
//! [`greenlift_programme::programme::orchestrator`]; this module does the ledger and
//! transcript work, which the library does not.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use clap::Subcommand;
use greenlift_core::money::{CostCompleteness, MicroUsd};
use greenlift_core::paths;
use greenlift_programme::programme::budget;
use greenlift_programme::programme::launch::record::{self, LaunchRecord};
use greenlift_programme::programme::orchestrator::{self as orch, Lift, Source, Spend, Stop};

mod actor;
mod resumed;

use super::ctx::out_line;
use super::ctx::{load_price_table, open_ledger};
use super::outcome::{operational, CliError, CliOutcome};
use super::report::import_session;
use greenlift_core::orchestration::PriceTable;

#[derive(Subcommand)]
pub(crate) enum OrchestratorCommand {
    /// Stop every tick-driven session start and resume. Running sessions
    /// and their claims are left alone; alerts still flow.
    Stop {
        /// Why, printed and kept in the stop file (default: stopped by the
        /// person).
        #[arg(long)]
        reason: Option<String>,
    },
    /// Lift the stop. With `--ceiling-micros`, also raise today's spend
    /// ceiling to that many micro-USD. On notional (subscription) spend it
    /// replaces today's share of the week only; the 5-hour window still holds.
    Start {
        #[arg(long = "ceiling-micros")]
        ceiling_micros: Option<i64>,
    },
}

pub(crate) fn orchestrator_command(cmd: &OrchestratorCommand) -> Result<CliOutcome, CliError> {
    let state_dir = paths::state_dir().map_err(CliError::Home)?;
    match cmd {
        OrchestratorCommand::Stop { reason } => stop(&state_dir, reason.as_deref()),
        OrchestratorCommand::Start { ceiling_micros } => start(&state_dir, *ceiling_micros),
    }
}

fn stop(state_dir: &Path, reason: Option<&str>) -> Result<CliOutcome, CliError> {
    let _lock = operational(orch::lock(state_dir), "orchestrator stop: the lock")?;
    if let Some(existing) = orch::stopped(state_dir) {
        out_line!("already stopped ({})", existing.source.word());
        return Ok(CliOutcome::Accepted);
    }
    let reason = orch::sanitize_reason(reason.unwrap_or("stopped by the person"));
    // The event first: a crash after it leaves an event and no stop, and the
    // next trip writes the stop again.
    // A failed append never holds the stop back: the switch engages first.
    if let Err(error) = orch::append_event(state_dir, Source::Person, &reason) {
        eprintln!("greenlift: could not append the kill-switch event: {error}");
    }
    let stop = Stop {
        source: Source::Person,
        reason: reason.clone(),
        at: orch::now_rfc3339(),
        day: orch::today(),
        spend_micros: None,
        ceiling_micros: None,
        shared: false,
    };
    operational(
        orch::write_stop(state_dir, &stop),
        "orchestrator stop: the stop file",
    )?;
    out_line!("orchestrator stopped (person): {reason}. Lift with: greenlift orchestrator start");
    Ok(CliOutcome::Accepted)
}

fn start(state_dir: &Path, ceiling_micros: Option<i64>) -> Result<CliOutcome, CliError> {
    if ceiling_micros.is_some_and(|micros| micros < 0) {
        return Err(CliError::Usage {
            detail: "--ceiling-micros is a number of micro-USD and cannot be negative".into(),
        });
    }
    let now = chrono::Utc::now();
    let today = orch::today();
    let deployment = budget::deployment(&|name| std::env::var(name).ok());
    // The spend is measured before the lock: an import can take a while, and
    // a person's stop must not wait on it. Only the lifted stop and the lift
    // record are written under the lock. On notional the window figures are
    // printed, so the spend is always read; a new ceiling always measures.
    let needed = ceiling_micros.is_some()
        || orch::stopped(state_dir).is_some()
        || deployment.windows.is_some();
    // A spend that cannot be measured never keeps a stop in place: the
    // person's way out is at least as tolerant as the tick.
    let spend = if needed {
        let read = if ceiling_micros.is_some() {
            // A new figure is decided on the spend of now.
            measure_now(state_dir, load_price_table, now)
        } else {
            recorded_or_measured(state_dir, load_price_table, now)
        };
        match read {
            Ok(spend) => Some(spend),
            Err(error) => {
                eprintln!("greenlift: spend unread ({error}); lifting with the recorded spend");
                orch::read_spend(state_dir).filter(|spend| spend.day == today)
            }
        }
    } else {
        None
    };
    let _lock = operational(orch::lock(state_dir), "orchestrator start: the lock")?;
    let Some(stop) = orch::stopped(state_dir) else {
        if let Some(limit) = ceiling_micros {
            // Spend unread: the lift records 0, so the ceiling is applied and
            // a measured spend over it trips at the next tick.
            let recorded = spend.as_ref().map_or(0, |spend| spend.spend_micros);
            write_lift(state_dir, &today, recorded, Some(limit))?;
            out_line!("not stopped");
            out_line!("ceiling for today: USD {:.2}", orch::usd(limit));
            reset_or_say(state_dir, &today, spend.as_ref(), limit, now)?;
        } else {
            out_line!("not stopped");
        }
        print_budget(state_dir, &today, spend.as_ref(), now);
        return Ok(CliOutcome::Accepted);
    };
    // The lift allows the spend the tick saw, and never less than the spend
    // that tripped it: a stale measure cannot re-trip the lift.
    let measured = spend.as_ref().map_or(0, |spend| spend.spend_micros);
    let allowed = measured.max(stop.spend_micros.unwrap_or(0));
    write_lift(state_dir, &today, allowed, ceiling_micros)?;
    operational(
        orch::remove_stop(state_dir),
        "orchestrator start: the stop file",
    )?;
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
    if let Some(limit) = ceiling_micros {
        out_line!("ceiling for today: USD {:.2}", orch::usd(limit));
        reset_or_say(state_dir, &today, spend.as_ref(), limit, now)?;
    }
    print_budget(state_dir, &today, spend.as_ref(), now);
    if let Some(last) = orch::read_spend(state_dir) {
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
            eprintln!(
                "{} session(s) had no cost: USD {:.2} of the spend is estimated",
                last.estimated.len(),
                orch::usd(last.estimate_micros)
            );
        }
    }
    Ok(CliOutcome::Accepted)
}

/// `reset_step` for `start`: a failure is an operational exit that says the
/// lift already holds, so running `start` again is safe.
fn reset_or_say(
    state_dir: &Path,
    day: &str,
    spend: Option<&Spend>,
    limit: i64,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<(), CliError> {
    let deployment = budget::deployment(&|name| std::env::var(name).ok());
    let reset = match deployment.windows {
        Some(windows) => reset_notional(state_dir, &deployment, windows, day, spend, limit, now),
        None => reset_step(
            state_dir,
            day,
            spend.map_or(0, |spend| spend.spend_micros),
            limit,
        ),
    };
    if reset.is_err() {
        eprintln!("greenlift: the new figure is in force, but today's step was not reset");
        eprintln!("run again: greenlift orchestrator start --ceiling-micros {limit}");
    }
    operational(reset, "orchestrator start: budget.json")
}

/// A person's new figure for the day replaces the day's step: the step is
/// measured again against it, so a raised budget lifts a downshift and a
/// lowered one enters its steps at once, each with its `events.jsonl` line.
/// The move is said on stderr. The caller holds the lock.
fn reset_step(state_dir: &Path, day: &str, spend: i64, limit: i64) -> std::io::Result<()> {
    let deployment = budget::deployment(&|name| std::env::var(name).ok());
    // A torn record pages nothing: the new figure sets the step silently.
    let (before, warned, pages) = match budget::read_state(state_dir) {
        budget::Stored::Read(state) if state.day == day => (state.step, state.warned, true),
        budget::Stored::Read(state) => (budget::Step::Normal, state.warned, true),
        budget::Stored::Absent => (budget::Step::Normal, None, true),
        budget::Stored::Unreadable(_) => (budget::Step::Normal, None, false),
    };
    let after = budget::step_for(spend, limit);
    if !pages {
        eprintln!(
            "budget step: reset to {} (USD {:.2} of {:.2})",
            after.word(),
            orch::usd(spend),
            orch::usd(limit)
        );
    } else if after != before {
        eprintln!(
            "budget step: {} -> {} (USD {:.2} of {:.2})",
            before.word(),
            after.word(),
            orch::usd(spend),
            orch::usd(limit)
        );
    }
    let in_force = budget::Deployment {
        budget_micros: limit,
        ..deployment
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
    let mut stored = budget::read_state(state_dir);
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
    if let budget::Stored::Read(state) = &mut stored {
        if state.day == day {
            // The week's part is measured afresh against the new figure.
            state.day_step = Some(budget::Step::Normal);
        }
    }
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
            eprintln!("{line}");
        }
    }
    Ok(())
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
    day: &str,
    spend: Option<&Spend>,
    now: chrono::DateTime<chrono::Utc>,
) {
    let deployment = budget::deployment(&|name| std::env::var(name).ok());
    for warning in &deployment.warnings {
        eprintln!("{warning}");
    }
    if let Some(windows) = deployment.windows {
        for line in notional_lines(state_dir, day, spend, now, windows) {
            out_line!("{line}");
        }
        out_line!(
            "  {} spend: {}",
            deployment.billing.word(),
            how_billing_was_read(&deployment)
        );
        return;
    }
    let step = budget::current_step(state_dir, day, now);
    let limit = orch::read_lift(state_dir, day)
        .and_then(|lift| lift.ceiling_micros)
        .unwrap_or(deployment.budget_micros);
    out_line!(
        "budget: {} (USD {:.2} today)",
        step.describe(),
        orch::usd(limit)
    );
    out_line!(
        "  {} spend: {}",
        deployment.billing.word(),
        how_billing_was_read(&deployment)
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

fn write_lift(
    state_dir: &Path,
    day: &str,
    spend_micros: i64,
    ceiling_micros: Option<i64>,
) -> Result<(), CliError> {
    operational(
        orch::write_lift(
            state_dir,
            &Lift {
                day: day.to_string(),
                spend_micros,
                ceiling_micros,
            },
        ),
        "orchestrator start: the lift record",
    )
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
    eprintln!("greenlift: measuring spend (Ctrl-C is safe)...");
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
        eprintln!("{line}");
    }
    let launches: Vec<String> = launched.into_iter().map(|(session, _)| session).collect();
    // The tick's own model runs cost money too.
    let two_days_ago = now.timestamp() - 2 * 24 * 3600;
    let (runs, runs_complete) =
        greenlift_programme::programme::drive::run_sessions_since(state_dir, two_days_ago);
    complete &= runs_complete;
    let resumed = resumed::resumed_sessions(state_dir, &floor, SystemTime::from(now));
    for (path, error) in &resumed.unread {
        eprintln!("{}", resumed::Resumed::line(path, error));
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
                eprintln!("greenlift: session {session} not imported, estimated: {error}");
            } else {
                eprintln!(
                    "greenlift: session {session} ({}) not imported: {error}; recorded spend retained as a lower bound",
                    one.group.word()
                );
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
                eprintln!(
                    "greenlift: launch record {} unread: {error}",
                    path.display()
                );
                complete = false;
            }
        }
    }
    (sessions, complete)
}

/// The tick's budget step, run by `programme watch` before any resume. It
/// measures the day's spend, writes it for `start`, moves the day's budget
/// step (one `events.jsonl` line per step entered), and on a deployment
/// whose spend is real trips the switch past 100%. It reports on stderr and
/// never stops the tick: an unreadable ledger is one line and no step.
pub(crate) fn tick_budget(state_dir: &Path, prices: PriceLoader) {
    let deployment = budget::deployment(&|name| std::env::var(name).ok());
    let now = chrono::Utc::now();
    let spend = match measure(state_dir, prices, now) {
        Ok(spend) => spend,
        Err(error) => {
            eprintln!("greenlift: daily spend unread, no budget step this tick: {error}");
            return;
        }
    };
    if let Err(error) = orch::write_spend(state_dir, &spend) {
        eprintln!("greenlift: could not write the daily spend: {error}");
    }
    tick_measured(state_dir, &deployment, &spend, now);
}

/// The tick's budget work once the spend is measured: under the lock, the
/// day's step against the figure in force (a lift's, else the budget), then
/// on real spend the trip.
fn tick_measured(
    state_dir: &Path,
    deployment: &budget::Deployment,
    spend: &Spend,
    now: chrono::DateTime<chrono::Utc>,
) {
    let _lock = match orch::lock(state_dir) {
        Ok(lock) => lock,
        Err(error) => {
            eprintln!("greenlift: the orchestrator lock: {error}; budget step skipped");
            return;
        }
    };
    let lift = orch::read_lift(state_dir, &spend.day);
    let ceiling = lift.as_ref().and_then(|lift| lift.ceiling_micros);
    if let Some(windows) = deployment.windows {
        let stored = budget::read_state(state_dir);
        if let Err(error) = step_notional(
            state_dir,
            deployment,
            windows,
            spend,
            ceiling.into(),
            now,
            stored,
        ) {
            eprintln!("greenlift: could not write budget.json: {error}");
        }
        return;
    }
    let limit = ceiling.unwrap_or(deployment.budget_micros);
    step_budget(state_dir, deployment, spend, limit);
    if deployment.billing == budget::Billing::Real {
        trip_real(state_dir, spend, deployment.budget_micros, lift.as_ref());
    }
}

/// Moves the day's step and writes its events, the event first: a crash
/// between the two repeats one line and never loses one, and a failed
/// append keeps the step below it so the next tick enters it again. The
/// caller holds the lock.
fn step_budget(state_dir: &Path, deployment: &budget::Deployment, spend: &Spend, limit: i64) {
    let stored = budget::read_state(state_dir);
    let warned = daily_warnings(state_dir, &stored, deployment, spend);
    let measured = budget::step_for(spend.spend_micros, limit);
    let (mut step, entered) = budget::advance(&stored, &spend.day, measured);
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
            eprintln!(
                "greenlift: could not append the {} event ({error}); the next tick tries again",
                entered.word()
            );
            // Keep the step below this one, so the next tick enters it.
            step = below(*entered);
            break;
        }
        eprintln!(
            "{} (USD {:.2} of {:.2}, {})",
            event["message"].as_str().unwrap_or_default(),
            orch::usd(spend.spend_micros),
            orch::usd(limit),
            deployment.billing.word()
        );
    }
    let state = budget::State {
        day: spend.day.clone(),
        step,
        warned,
        ..budget::State::default()
    };
    if let Err(error) = budget::write_state(state_dir, &state) {
        eprintln!("greenlift: could not write budget.json: {error}");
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
    /// A person's new ceiling, set now: a fall is that figure's.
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
            eprintln!("greenlift: budget.json unreadable: the week's pace restarts from today");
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
            eprintln!(
                "greenlift: could not append the {} event ({error}); the next tick tries again",
                entered.word()
            );
            let kept = below(entered);
            notional.step = kept;
            notional.day_step = notional.day_step.min(kept);
            notional.window_paged = match &stored {
                budget::Stored::Read(state) => state.window_paged.clone(),
                budget::Stored::Absent | budget::Stored::Unreadable(_) => None,
            };
            break;
        }
        eprintln!(
            "greenlift: {} (notional)",
            event["message"].as_str().unwrap_or_default()
        );
    }
    if let Some(from) = notional.fell_from {
        let why = match ceiling {
            Ceiling::Reset(_) => budget::Cause::Week,
            Ceiling::Pace | Ceiling::Lift(_) => budget::Cause::Window,
        };
        let event = budget::lift_event(from, notional.step, why, deployment.billing);
        match orch::append_json(state_dir, &event) {
            Ok(()) => eprintln!(
                "greenlift: {}",
                event["message"].as_str().unwrap_or_default()
            ),
            Err(error) => eprintln!("greenlift: could not append the budget_lift event ({error})"),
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
            eprintln!("{warning}");
            said = true;
        }
        if !spend.complete {
            eprintln!(
                "greenlift: warning: {} session(s) had no cost today; USD {:.2} of the spend is estimated (greenlift usage import --session <id> adds one)",
                spend.estimated.len(),
                orch::usd(spend.estimate_micros)
            );
            said = true;
        }
        if said {
            warned = Some(spend.day.clone());
        }
    }
    if let budget::Stored::Unreadable(why) = stored {
        eprintln!(
            "greenlift: {} unreadable ({why}); today's step holds at downshift or higher, no alert sent",
            budget::state_path(state_dir).display()
        );
    }
    warned
}

/// t23's trip, on a deployment whose spend is real: checked every tick,
/// apart from the step, so more spend after a lift trips again and a stop
/// whose write failed is written at the next tick. The caller holds the
/// lock.
fn trip_real(state_dir: &Path, spend: &Spend, limit: i64, lift: Option<&Lift>) {
    if orch::stopped(state_dir).is_some() {
        return;
    }
    if !orch::trips(spend.spend_micros, limit, lift) {
        return;
    }
    let limit_in_force = lift.and_then(|lift| lift.ceiling_micros).unwrap_or(limit);
    let stop = orch::ceiling_stop(
        spend.spend_micros,
        limit_in_force,
        orch::now_rfc3339(),
        spend.day.clone(),
    );
    if let Err(error) = orch::append_event(state_dir, Source::Ceiling, &stop.reason) {
        eprintln!(
            "greenlift: could not append the kill-switch event ({error}): the kill-switch watcher will not see this trip"
        );
    }
    if let Err(error) = orch::write_stop(state_dir, &stop) {
        eprintln!(
            "greenlift: spend is over the ceiling but the stop was NOT written ({error}); run: greenlift orchestrator stop"
        );
        return;
    }
    eprintln!("orchestrator stopped (ceiling): {}", stop.reason);
    eprintln!("lift with: greenlift orchestrator start");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deployment(billing: budget::Billing) -> budget::Deployment {
        budget::Deployment {
            billing,
            inferred: false,
            budget_micros: 100_000_000,
            windows: (billing == budget::Billing::Notional).then_some(budget::Windows {
                window_micros: 100_000_000,
                week_micros: 7_000_000_000,
            }),
            warnings: Vec::new(),
        }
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
        tick_measured(state, &deployment(budget::Billing::Notional), &spend, now);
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
        tick_measured(state, deployment, &spend_of(micros), chrono::Utc::now());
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
                actor: true,
                resume: None,
                heartbeat: None,
                claimed_at: None,
                cluster: false,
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
        tick_measured(&state, &local, &spend, now);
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
                actor: false,
                resume: None,
                heartbeat: None,
                claimed_at: None,
                cluster: false,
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
}
