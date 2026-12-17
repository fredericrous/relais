//! `relais programme reclaim` (t48): free regenerable disk space until free
//! space reaches the floor plus `CLEAR_MARGIN`. The tick runs the same step
//! (`reclaim_for_tick`) before it pages `disk_low`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use greenlift_programme::programme::disk_floor;
use greenlift_programme::programme::load;
use greenlift_programme::programme::reap::Real;
use greenlift_programme::programme::reclaim::{self, RealHost, Report};
use greenlift_programme::programme::Effects;

use super::super::ctx::out_line;
use super::{default_root, programme_error, CliError, CliOutcome, Format};

/// The pass stops listing and starting steps after this long; a step
/// already running (a cleaner, a `du`) still ends within its own wall.
const BUDGET: Duration = Duration::from_secs(300);

pub(crate) struct ReclaimArgs<'a> {
    pub(crate) root: Option<&'a Path>,
    pub(crate) effects: Effects,
    pub(crate) format: Format,
}

/// One pass under `reclaim.lock`; `Ok(None)` when another run holds it.
fn pass(root: Option<&Path>, effects: Effects, floor: u64) -> Result<Option<Report>, CliError> {
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let home = PathBuf::from(
        std::env::var_os("HOME").ok_or_else(|| io_error("HOME is not set; set HOME"))?,
    );
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let root = match root {
        Some(root) => root.to_path_buf(),
        None => std::env::var_os("RELAIS_PROGRAMME_ROOT")
            .filter(|configured| !configured.is_empty())
            .map_or_else(
                || default_root(gate),
                |configured| Ok(PathBuf::from(configured)),
            )?,
    };
    let repos = load::repositories_with_programmes(&root).map_err(programme_error)?;
    let dir = greenlift_programme::programme::orchestrator::dir(&state_dir);
    let _lock = match effects {
        Effects::DryRun => None,
        Effects::Write => {
            std::fs::create_dir_all(&dir).map_err(io_error)?;
            match greenlift_core::procs::LockFile::try_acquire_private(&dir.join("reclaim.lock"))
                .map_err(io_error)?
            {
                Some(lock) => Some(lock),
                None => return Ok(None),
            }
        }
    };
    let host = RealHost::new(
        &greenlift_core::disk::StatvfsProbe,
        vec![state_dir.clone(), root, home.clone()],
        repos,
        home,
        &Real,
    );
    let started = Instant::now();
    Ok(Some(reclaim::reclaim(
        &host,
        floor.saturating_add(disk_floor::CLEAR_MARGIN),
        effects,
        &reclaim::ledger_path(&state_dir),
        &|| started.elapsed() > BUDGET || greenlift_core::procs::interrupt::pending().is_some(),
    )))
}

fn io_error(cause: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> CliError {
    CliError::Operational {
        operation: "programme reclaim",
        cause: cause.into(),
    }
}

/// The `reclaim` subcommand: a bad `RELAIS_DISK_FLOOR_GIB` is a usage error.
pub(crate) fn reclaim_command(args: &ReclaimArgs<'_>) -> Result<CliOutcome, CliError> {
    let floor = disk_floor::floor_bytes(&|name| std::env::var(name).ok()).map_err(|error| {
        CliError::Usage {
            detail: error.to_string(),
        }
    })?;
    let Some(report) = pass(args.root, args.effects, floor)? else {
        eprintln!("relais: reclaim already running (reclaim.lock held), skipped; retry shortly");
        return Ok(CliOutcome::OperationalFailure);
    };
    match args.format {
        Format::Json => out_line!("{}", report.json()),
        Format::Text => {
            for line in report.lines(args.effects) {
                out_line!("{line}");
            }
        }
    }
    Ok(if report.ok() {
        CliOutcome::Accepted
    } else {
        CliOutcome::OperationalFailure
    })
}

/// The tick's part, run only when the disk reads under the floor: reclaim
/// quietly on stdout, one line each on stderr, and never fail the tick.
pub(crate) fn reclaim_for_tick(root: Option<&Path>, floor: u64) {
    eprintln!("relais: disk under the floor; reclaiming regenerable space");
    match pass(root, Effects::Write, floor) {
        Ok(Some(report)) => {
            let ledger = greenlift_core::paths::state_dir()
                .map(|state| reclaim::ledger_path(&state).display().to_string())
                .unwrap_or_else(|_| "reclaimed.jsonl".into());
            eprintln!(
                "relais: reclaim freed {}, free now {} ({}; ledger {ledger})",
                disk_floor::human(report.freed()),
                report
                    .free_after
                    .map_or("unknown".into(), disk_floor::human),
                if report.ok() {
                    "target reached"
                } else if report.reached {
                    "target reached, with kept or failed steps"
                } else {
                    "still below target"
                },
            );
            for note in &report.notes {
                eprintln!("relais: reclaim: {note}");
            }
        }
        Ok(None) => eprintln!("relais: reclaim skipped: reclaim.lock held"),
        Err(error) => eprintln!("relais: reclaim failed: {error}"),
    }
}
