//! `relais programme reap` (t42): the fold-time worktree removal on its own,
//! with no claim, launch or model run. The drive's pass runs the same step
//! through [`reap_step`].

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use relais::programme::disk_floor;
use relais::programme::load;
use relais::programme::model::Status;
use relais::programme::reap::{self, Reaped};

use super::{
    default_root, print_stdout, programme_error, resolve_dir, CliError, CliOutcome, Fetch, Format,
};

pub(crate) struct ReapArgs<'a> {
    pub(crate) slug: Option<&'a str>,
    pub(crate) dir: Option<&'a Path>,
    pub(crate) root: Option<&'a Path>,
    pub(crate) dry_run: bool,
    pub(crate) format: Format,
}

/// One reap over `repo_dir` for `slug`'s closed tickets in `reapable`.
pub(super) fn reap_step(
    repo_dir: &Path,
    slug: &str,
    reapable: &BTreeSet<String>,
    dry_run: bool,
    state_dir: &Path,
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
            dry_run,
            sweep_dir: &sweep_dir,
            lock_dir: &relais::programme::orchestrator::dir(state_dir),
            sweep_running: relais::programme::sweep_spawn::alive(state_dir),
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
    let output = command.output().map_err(io_error)?;
    if !output.status.success() {
        return Err(io_error(format!(
            "launches {slug} exited {:?}: {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let rows: Vec<relais::programme::drive::LaunchRow> =
        serde_json::from_slice(&output.stdout).map_err(io_error)?;
    Ok(rows
        .into_iter()
        .filter(|row| !row.over())
        .map(|row| row.ticket)
        .collect())
}

pub(crate) fn reap_command(args: &ReapArgs<'_>) -> Result<CliOutcome, CliError> {
    reap_with(args)
}

fn reap_with(args: &ReapArgs<'_>) -> Result<CliOutcome, CliError> {
    disk_floor::floor_bytes(&|name| std::env::var(name).ok()).map_err(|error| CliError::Usage {
        detail: error.to_string(),
    })?;
    let gate = &relais::programme::gitgate::Gate::for_open_files();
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
                    .filter(|value| !value.is_empty())
                    .map_or_else(|| default_root(gate), |value| Ok(PathBuf::from(value)))?,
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
            args.dry_run,
            &state_dir,
        );
        if let Some(note) = &one.note {
            eprintln!("relais: reap {slug}: {note}");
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
