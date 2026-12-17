//! `relais programme reap` (t42): the fold-time worktree removal on its own,
//! with no claim, launch or model run. The drive's pass runs the same step
//! through [`reap_step`].

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use greenlift_programme::programme::disk_floor;
use greenlift_programme::programme::load;
use greenlift_programme::programme::model::Status;
use greenlift_programme::programme::reap::{self, Reaped};
use greenlift_programme::programme::Effects;

use super::{
    default_root, print_stdout, programme_error, resolve_dir, CliError, CliOutcome, Fetch, Format,
};

/// How long `programme launches` may take for one programme.
const LAUNCHES_WALL: std::time::Duration = std::time::Duration::from_secs(120);

pub(crate) struct ReapArgs<'a> {
    pub(crate) slug: Option<&'a str>,
    pub(crate) dir: Option<&'a Path>,
    pub(crate) root: Option<&'a Path>,
    pub(crate) effects: Effects,
    pub(crate) format: Format,
}

/// One reap over `repo_dir` for `slug`'s closed tickets in `reapable`.
pub(super) fn reap_step(
    repo_dir: &Path,
    slug: &str,
    reapable: &BTreeSet<String>,
    effects: Effects,
    state_dir: &Path,
    interrupted: &dyn Fn() -> bool,
) -> Reaped {
    let Some(sweep_dir) = reap::default_sweep_dir() else {
        return Reaped {
            note: Some("UNKNOWN: HOME is not set".into()),
            ..Reaped::default()
        };
    };
    reap::reap(
        &reap::Request {
            repo_dir,
            slug,
            reapable,
            effects,
            interrupted,
            sweep_dir: &sweep_dir,
            lock_dir: &greenlift_programme::programme::orchestrator::dir(state_dir),
            sweep_running: greenlift_programme::programme::sweep_spawn::alive(state_dir),
            max_removals: reap::MAX_REMOVALS,
        },
        &reap::Real,
    )
}

fn io_error(cause: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> CliError {
    CliError::Operational {
        operation: "programme reap",
        cause: cause.into(),
    }
}

/// Tickets with a session at work, from `programme launches --json`, run as
/// this binary does for the drive's pass.
fn running(slug: &str, dir: &Path) -> Result<BTreeSet<String>, CliError> {
    let mut command = std::process::Command::new(std::env::current_exe().map_err(io_error)?);
    command
        .args(["programme", "launches", slug, "--dir"])
        .arg(dir)
        .args(["--json", "--no-fetch"])
        .stdin(std::process::Stdio::null());
    let ended = greenlift_core::procs::run_with_timeout(command, LAUNCHES_WALL, None, None)
        .map_err(|cause| io_error(format!("{cause:?}")))?;
    if !ended.ended.succeeded() {
        return Err(io_error(format!(
            "launches {slug} {}: {}",
            ended.ended.describe(),
            ended.stderr.trim()
        )));
    }
    let rows: Vec<greenlift_programme::programme::drive::LaunchRow> =
        serde_json::from_str(&ended.stdout).map_err(io_error)?;
    Ok(rows
        .into_iter()
        .filter(|row| !row.over())
        .map(|row| row.ticket)
        .collect())
}

/// The `reap` subcommand: a bad `RELAIS_DISK_FLOOR_GIB` is a usage error.
pub(crate) fn reap_command(args: &ReapArgs<'_>) -> Result<CliOutcome, CliError> {
    disk_floor::floor_bytes(&|name| std::env::var(name).ok()).map_err(|error| CliError::Usage {
        detail: error.to_string(),
    })?;
    reap_with(args)
}

/// The reap itself, for the subcommand and the tick (which tolerates a bad
/// floor: it must keep guarding the disk).
pub(super) fn reap_with(args: &ReapArgs<'_>) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let mut maps: Vec<(String, PathBuf)> = Vec::new();
    match args.slug {
        Some(slug) => {
            let dir = args.dir.map_or_else(
                || PathBuf::from(format!("docs/programmes/{slug}")),
                Path::to_path_buf,
            );
            maps.push((slug.to_string(), dir));
        }
        None => {
            let root = match args.root {
                Some(root) => root.to_path_buf(),
                None => std::env::var_os("RELAIS_PROGRAMME_ROOT")
                    .filter(|configured| !configured.is_empty())
                    .map_or_else(
                        || default_root(gate),
                        |configured| Ok(PathBuf::from(configured)),
                    )?,
            };
            for repo in load::repositories_with_programmes(&root).map_err(programme_error)? {
                match load::programmes_of(gate, &repo) {
                    Ok(listed) => {
                        maps.extend(listed.found.iter().map(|one| (one.slug.clone(), one.dir())));
                    }
                    Err(error) => eprintln!("relais: {}: {error}", repo.display()),
                }
            }
        }
    }
    let mut all = Reaped::default();
    let mut failed = false;
    for (slug, dir) in maps {
        let programme = match resolve_dir(gate, &dir, Fetch::LastFetch)
            .and_then(|found| found.load(gate).map_err(programme_error))
        {
            Ok(programme) => programme,
            Err(error) => {
                eprintln!("relais: reap {slug}: {error}");
                failed = true;
                continue;
            }
        };
        let closed: BTreeSet<String> = programme
            .tickets
            .values()
            .filter(|ticket| ticket.status == Status::Closed)
            .map(|ticket| ticket.id.clone())
            .collect();
        if closed.is_empty() {
            continue;
        }
        let at_work = match running(&slug, &dir) {
            Ok(rows) => rows,
            Err(error) => {
                eprintln!("relais: reap {slug}: {error}");
                failed = true;
                continue;
            }
        };
        let reapable: BTreeSet<String> = closed.difference(&at_work).cloned().collect();
        let one = reap_step(
            &programme.repo_dir,
            &slug,
            &reapable,
            args.effects,
            &state_dir,
            &|| greenlift_core::procs::interrupt::pending().is_some(),
        );
        if let Some(note) = &one.note {
            eprintln!("relais: reap {slug}: {note}");
            failed |= one.note_is_unknown();
        }
        if args.effects == Effects::Write {
            record_measures(gate, &programme, &state_dir, &slug, &one.measures);
        }
        all.entries.extend(one.entries);
    }
    print_report(&all, args.format)?;
    Ok(if failed || all.troubled() {
        CliOutcome::OperationalFailure
    } else {
        CliOutcome::Accepted
    })
}

/// f200: a removed worktree's size is the repository's footprint.
fn record_measures(
    gate: &greenlift_programme::programme::gitgate::Gate,
    programme: &load::Programme,
    state_dir: &Path,
    slug: &str,
    measures: &[greenlift_programme::programme::worktree_budget::NewMeasure],
) {
    if measures.is_empty() {
        return;
    }
    let recorded = programme
        .claim_key(gate)
        .map_err(|error| error.to_string())
        .and_then(|key| {
            greenlift_programme::programme::worktree_budget::record(
                state_dir,
                &key.repo_key,
                measures,
                chrono::Utc::now().timestamp(),
            )
            .map_err(|error| error.to_string())
        });
    if let Err(error) = recorded {
        eprintln!("relais: reap {slug}: could not record the worktree footprint: {error}");
    }
}

fn print_report(all: &Reaped, format: Format) -> Result<(), CliError> {
    match format {
        Format::Json => {
            let worktrees: Vec<_> = all.entries.iter().map(reap::Entry::json).collect();
            print_stdout(&format!(
                "{}\n",
                serde_json::json!({
                    "worktrees": worktrees,
                    "removed": all.removed(),
                    "freed_bytes": all.freed(),
                })
            ))?;
        }
        Format::Text => {
            let mut out = String::new();
            for entry in &all.entries {
                for line in entry.lines() {
                    out.push_str(&line);
                    out.push('\n');
                }
            }
            out.push_str(&all.summary());
            out.push('\n');
            print_stdout(&out)?;
        }
    }
    Ok(())
}
