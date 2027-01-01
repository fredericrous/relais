//! `greenlift programme reclaim` (t48): free regenerable disk space until free
//! space reaches the floor plus `CLEAR_MARGIN`. The tick runs the same step
//! (`reclaim_for_tick`) before it pages `disk_low`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use greenlift_core::procs::interrupt;
use greenlift_programme::programme::disk_floor;
use greenlift_programme::programme::load;
use greenlift_programme::programme::reap::{Real, RealProbes};
use greenlift_programme::programme::reclaim::repository::{Checkouts, Removals};
use greenlift_programme::programme::reclaim::{self, Outcome, RealHost, Report, Source};
use greenlift_programme::programme::repos::clone_command;
use greenlift_programme::programme::Effects;

use super::super::ctx::{out_line, say};
use super::check::headed_lines;
use super::{default_root, programme_error, CliError, CliOutcome, Format};

/// The worktree, cache and temp sources stop listing and starting steps after
/// this long together, and so do the two checkout sources, counted from the
/// first one's turn: `greenbelay board` alone can take the whole of it on a
/// busy host. A step already running still ends within its own wall.
const BUDGET: Duration = Duration::from_secs(300);

pub(crate) struct ReclaimArgs<'a> {
    pub(crate) root: Option<&'a Path>,
    pub(crate) effects: Effects,
    /// Whether whole checkouts may go.
    pub(crate) removals: Removals,
    pub(crate) format: Format,
}

/// One pass under `reclaim.lock`; `Ok(None)` when another run holds it.
fn pass(
    root: Option<&Path>,
    (effects, removals): (Effects, Removals),
    floor: u64,
) -> Result<Option<Report>, CliError> {
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let home = PathBuf::from(
        std::env::var_os("HOME").ok_or_else(|| io_error("HOME is not set; set HOME"))?,
    );
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let root = match root {
        Some(root) => root.to_path_buf(),
        None => std::env::var_os("GREENLIFT_PROGRAMME_ROOT")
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
    let mut checkouts = Checkouts::new(&RealProbes, gate, &root, &state_dir, &home);
    let checking = || say("greenlift: checking which checkouts are idle and safe to free");
    checkouts.on_check = Some(&checking);
    checkouts.removals = removals;
    checkouts.projects_dir =
        greenlift_core::paths::claude_projects_dir().map_err(CliError::Home)?;
    let mut host = RealHost::new(
        &greenlift_core::disk::StatvfsProbe,
        vec![state_dir.clone(), root, home.clone()],
        repos,
        home,
        &RealProbes,
    );
    host.cleaners = &Real;
    host.checkouts = Some(checkouts);
    let started = Instant::now();
    let checkouts_started = std::cell::OnceCell::new();
    Ok(Some(reclaim::reclaim(
        &host,
        floor.saturating_add(disk_floor::CLEAR_MARGIN),
        effects,
        &reclaim::ledger_path(&state_dir),
        &|source| {
            let since = match source {
                Source::RepoOutput | Source::Repository => {
                    checkouts_started.get_or_init(Instant::now)
                }
                Source::WorktreeTarget | Source::ToolCache | Source::Tmp => &started,
            };
            since.elapsed() > BUDGET || interrupt::pending().is_some()
        },
    )))
}

fn io_error(cause: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> CliError {
    CliError::Operational {
        operation: "programme reclaim",
        cause: cause.into(),
    }
}

/// The `reclaim` subcommand: a bad `GREENLIFT_DISK_FLOOR_GIB` is a usage error.
pub(crate) fn reclaim_command(args: &ReclaimArgs<'_>) -> Result<CliOutcome, CliError> {
    let floor = disk_floor::floor_bytes(&|name| std::env::var(name).ok()).map_err(|error| {
        CliError::Usage {
            detail: error.to_string(),
        }
    })?;
    // A step under way ends whole: a removal is never cut between two moves.
    interrupt::defer().map_err(io_error)?;
    let Some(report) = pass(args.root, (args.effects, args.removals), floor)? else {
        say("greenlift: reclaim already running (reclaim.lock held), skipped; retry shortly");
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
    say_removed(&report);
    let whole = |entry: &reclaim::Entry| {
        (entry.source, &entry.outcome) == (Source::Repository, &Outcome::WouldFree)
    };
    if args.removals == Removals::NotConfirmed && report.entries.iter().any(whole) {
        say("greenlift: the whole checkouts above (repository) go only with --yes");
    }
    if let Some(signal) = interrupt::pending() {
        say("greenlift: interrupted; what was not reached stays");
        return Ok(super::drive::signal_outcome(signal));
    }
    Ok(if report.ok() {
        CliOutcome::Accepted
    } else {
        CliOutcome::OperationalFailure
    })
}

/// One stderr line per checkout that was removed, with the way back.
fn say_removed(report: &Report) {
    for entry in &report.entries {
        if let (Source::Repository, Outcome::Removed(_)) = (entry.source, &entry.outcome) {
            say(format_args!(
                "greenlift: removed {} ({}), whose work is all on origin; bring it back: {}",
                entry.label,
                disk_floor::human(entry.estimate),
                clone_command(Path::new(&entry.label))
            ));
        }
    }
}

/// The tick's part, run only when the disk reads under the floor: reclaim
/// quietly on stdout, one line each on stderr, and never fail the tick.
pub(crate) fn reclaim_for_tick(root: Option<&Path>, floor: u64) {
    say("greenlift: disk under the floor; reclaiming regenerable space");
    reclaim_for(root, floor);
}

/// Reclaims to `floor` and its margin, saying on stderr what it did.
pub(crate) fn reclaim_for(root: Option<&Path>, floor: u64) {
    match pass(root, (Effects::Write, Removals::Allowed), floor) {
        Ok(Some(report)) => {
            let ledger = greenlift_core::paths::state_dir()
                .map(|state| reclaim::ledger_path(&state).display().to_string())
                .unwrap_or_else(|_| "reclaimed.jsonl".into());
            say(format_args!(
                "greenlift: reclaim freed {}, free now {} ({}; ledger {ledger})",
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
            ));
            say_removed(&report);
            for line in note_lines(&report.notes) {
                say(line);
            }
        }
        Ok(None) => say("greenlift: reclaim skipped: reclaim.lock held"),
        Err(error) => {
            for line in failed_lines(&error.to_string()) {
                say(line);
            }
        }
    }
}

/// The stderr lines of the reclaim report's notes: a note can span lines (a
/// source's error cause), and each line keeps the head.
fn note_lines(notes: &[String]) -> Vec<String> {
    headed_lines("greenlift: reclaim: ", notes)
}

/// The stderr lines of a reclaim that failed: the cause can quote a path or
/// git's stderr.
fn failed_lines(error: &str) -> Vec<String> {
    headed_lines("greenlift: reclaim failed: ", &[error])
}

#[cfg(test)]
mod note_tests {
    use super::{failed_lines, note_lines};

    #[test]
    fn every_line_of_a_reclaim_failure_is_headed_and_escaped() {
        assert_eq!(
            failed_lines("a\u{1b}b\nc"),
            [
                r"greenlift: reclaim failed: a\u{1b}b",
                "greenlift: reclaim failed: c"
            ]
        );
    }

    #[test]
    fn every_line_of_a_reclaim_note_keeps_the_head() {
        let notes = vec![
            "cache: one".to_string(),
            "worktrees: first\nsecond\r\nthird".to_string(),
        ];
        assert_eq!(
            note_lines(&notes),
            [
                "greenlift: reclaim: cache: one",
                "greenlift: reclaim: worktrees: first",
                "greenlift: reclaim: second",
                "greenlift: reclaim: third"
            ]
        );
    }
}
