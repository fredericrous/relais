//! `relais orchestrator stop | start`: the person's kill switch for every
//! tick-driven session start and resume, and the spend measure the daily
//! ceiling reads (ticket t23). The records and decisions live in
//! [`relais::programme::orchestrator`]; this module does the ledger and
//! transcript work, which the library does not.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use clap::Subcommand;
use greenlift_core::money::CostCompleteness;
use greenlift_core::paths;
use relais::programme::launch::record::{self, LaunchRecord};
use relais::programme::orchestrator::{self as orch, Lift, Source, Spend, Stop};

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
    /// ceiling to that many micro-USD.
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
        println!("already stopped ({})", existing.source.word());
        return Ok(CliOutcome::Accepted);
    }
    let reason = orch::sanitize_reason(reason.unwrap_or("stopped by the person"));
    // The event first: a crash after it leaves an event and no stop, and the
    // next trip writes the stop again.
    // A failed append never holds the stop back: the switch engages first.
    if let Err(error) = orch::append_event(state_dir, Source::Person, &reason) {
        eprintln!("relais: could not append the kill-switch event: {error}");
    }
    let stop = Stop {
        source: Source::Person,
        reason: reason.clone(),
        at: orch::now_rfc3339(),
        day: orch::today(),
        spend_micros: None,
        ceiling_micros: None,
    };
    operational(
        orch::write_stop(state_dir, &stop),
        "orchestrator stop: the stop file",
    )?;
    println!("orchestrator stopped (person): {reason}. Lift with: relais orchestrator start");
    Ok(CliOutcome::Accepted)
}

fn start(state_dir: &Path, ceiling_micros: Option<i64>) -> Result<CliOutcome, CliError> {
    if ceiling_micros.is_some_and(|micros| micros < 0) {
        return Err(CliError::Usage {
            detail: "--ceiling-micros is a number of micro-USD and cannot be negative".into(),
        });
    }
    let today = orch::today();
    // The spend is measured before the lock: an import can take a while, and
    // a person's stop must not wait on it. Only the lifted stop and the lift
    // record are written under the lock.
    let needed = ceiling_micros.is_some() || orch::stopped(state_dir).is_some();
    // A spend that cannot be measured never keeps a stop in place: the
    // person's way out is at least as tolerant as the tick.
    let spend = if needed {
        match current_spend(state_dir, load_price_table) {
            Ok(spend) => Some(spend),
            Err(error) => {
                eprintln!("relais: spend unread ({error}); lifting with the recorded spend");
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
            let recorded = spend.map_or(0, |spend| spend.spend_micros);
            write_lift(state_dir, &today, recorded, Some(limit))?;
            println!("not stopped");
            println!("ceiling for today: USD {:.2}", orch::usd(limit));
        } else {
            println!("not stopped");
        }
        return Ok(CliOutcome::Accepted);
    };
    // The lift allows the spend the tick saw, and never less than the spend
    // that tripped it: a stale measure cannot re-trip the lift.
    let measured = spend.map_or(0, |spend| spend.spend_micros);
    let allowed = measured.max(stop.spend_micros.unwrap_or(0));
    write_lift(state_dir, &today, allowed, ceiling_micros)?;
    operational(
        orch::remove_stop(state_dir),
        "orchestrator start: the stop file",
    )?;
    match stop.source {
        Source::Ceiling => println!(
            "orchestrator started (lifted ceiling stop from {}: spend USD {:.2}, limit USD {:.2})",
            stop.at,
            orch::usd(stop.spend_micros.unwrap_or(0)),
            orch::usd(stop.ceiling_micros.unwrap_or(0)),
        ),
        other => println!(
            "orchestrator started (lifted {} stop from {})",
            other.word(),
            stop.at
        ),
    }
    if let Some(limit) = ceiling_micros {
        println!("ceiling for today: USD {:.2}", orch::usd(limit));
    }
    if let Some(last) = orch::read_spend(state_dir) {
        let age = chrono::DateTime::parse_from_rfc3339(&last.at)
            .map(|at| (chrono::Utc::now() - at.with_timezone(&chrono::Utc)).num_seconds())
            .map(|seconds| seconds.max(0).to_string() + "s")
            .unwrap_or_else(|_| "unknown".to_string());
        println!(
            "last spend USD {:.2} (complete: {}, age {age})",
            orch::usd(last.spend_micros),
            last.complete,
        );
        if !last.complete {
            println!("ceiling may undercount: a session's cost is unknown");
        }
    }
    Ok(CliOutcome::Accepted)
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

/// The day's spend as the last tick measured it, when that was today;
/// otherwise measured now.
fn current_spend(state_dir: &Path, prices: PriceLoader) -> Result<Spend, CliError> {
    match orch::read_spend(state_dir) {
        Some(spend) if spend.day == orch::today() => Ok(spend),
        _ => measure(state_dir, prices),
    }
}

/// Measures the day's spend: imports the transcripts of the sessions the
/// programme launched (and of the tick's model runs) (idempotent), then sums their orchestration cost for
/// today. A session with no cost adds nothing and makes the sum incomplete.
pub(crate) fn measure(state_dir: &Path, prices: PriceLoader) -> Result<Spend, CliError> {
    let today = orch::today();
    let ledger = open_ledger()?;
    let price_table = prices()?;
    let projects_dir = paths::claude_projects_dir().map_err(CliError::Home)?;
    let (mut sessions, mut complete) = launched_sessions(state_dir);
    // The tick's own model runs cost money too.
    let two_days_ago = chrono::Utc::now().timestamp() - 2 * 24 * 3600;
    let (runs, runs_complete) =
        relais::programme::drive::run_sessions_since(state_dir, two_days_ago);
    sessions.extend(runs);
    complete &= runs_complete;
    for session in &sessions {
        if let Err(error) = import_session(&ledger, &projects_dir, &price_table, session) {
            eprintln!("relais: session {session} not imported, not counted: {error}");
            complete = false;
        }
    }
    let (total, completeness) = operational(
        ledger.orchestration_spend_for_sessions_since(&sessions, &format!("{today}T00:00:00")),
        "orchestrator: the spend sum",
    )?;
    Ok(Spend {
        day: today,
        spend_micros: total.to_micros(),
        complete: complete && completeness == CostCompleteness::Actual,
        at: orch::now_rfc3339(),
    })
}

/// The sessions of launch records written in the last two days. The tick
/// keeps a closed ticket's record for three days, so a session resumed across
/// midnight is still counted. The flag is false when a record could
/// not be read, so the sum is then a lower bound.
fn launched_sessions(state_dir: &Path) -> (Vec<String>, bool) {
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
            Ok(launch) => sessions.push(launch.session),
            Err(error) => {
                eprintln!("relais: launch record {} unread: {error}", path.display());
                complete = false;
            }
        }
    }
    (sessions, complete)
}

/// The tick's ceiling step, run by `programme watch` before any resume. It
/// measures the day's spend, writes it for `start`, and trips the switch
/// when the spend passes the ceiling. It reports on stderr and never stops
/// the tick: an unreadable ledger is one line and no trip.
pub(crate) fn tick_ceiling(state_dir: &Path, prices: PriceLoader) {
    let (limit, warning) = orch::parse_ceiling(std::env::var(orch::CEILING_ENV).ok().as_deref());
    if let Some(warning) = warning {
        eprintln!("{warning}");
    }
    let spend = match measure(state_dir, prices) {
        Ok(spend) => spend,
        Err(error) => {
            eprintln!("relais: daily spend unread, no trip this tick: {error}");
            return;
        }
    };
    if !spend.complete {
        eprintln!("warning: daily spend is a lower bound: a session has no cost");
    }
    if let Err(error) = orch::write_spend(state_dir, &spend) {
        eprintln!("relais: could not write the daily spend: {error}");
    }
    let _lock = match orch::lock(state_dir) {
        Ok(lock) => lock,
        Err(error) => {
            eprintln!("relais: the orchestrator lock: {error}; trip check skipped");
            return;
        }
    };
    if orch::stopped(state_dir).is_some() {
        return;
    }
    let lift = orch::read_lift(state_dir, &spend.day);
    if !orch::trips(spend.spend_micros, limit, lift.as_ref()) {
        return;
    }
    let limit_in_force = lift
        .as_ref()
        .and_then(|lift| lift.ceiling_micros)
        .unwrap_or(limit);
    let stop = orch::ceiling_stop(
        spend.spend_micros,
        limit_in_force,
        orch::now_rfc3339(),
        spend.day.clone(),
    );
    if let Err(error) = orch::append_event(state_dir, Source::Ceiling, &stop.reason) {
        eprintln!(
            "relais: could not append the kill-switch event ({error}): t19 will not see this trip"
        );
    }
    if let Err(error) = orch::write_stop(state_dir, &stop) {
        eprintln!(
            "relais: spend is over the ceiling but the stop was NOT written ({error}); run: relais orchestrator stop"
        );
        return;
    }
    eprintln!("orchestrator stopped (ceiling): {}", stop.reason);
    eprintln!("lift with: relais orchestrator start");
}

#[cfg(test)]
mod tests {
    use super::*;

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
            },
        )
        .expect("record");
        std::fs::write(
            record::result_path(&launches, session),
            r#"{"type":"result"}"#,
        )
        .expect("result");
        assert_eq!(launched_sessions(&state), (vec![session.to_string()], true));
    }
}
