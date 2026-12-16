//! `relais programme rearm`: puts the events a drive gave up back to pending,
//! with their attempts reset, so the next pass handles them like new events
//! (fleet-orchestrator t36). It works on each programme's `events.json`
//! under its drive lock, the lock a pass holds; `--dry-run` reads without it.
//!
//! `--json` prints one envelope: `{"dry_run": bool, "programmes":
//! [{"programme", "rearmed": [{"event", "ticket"}]}], "skipped":
//! [{"programme", "reason"}]}`.

use std::path::Path;

use greenlift_programme::programme::drive::{self, RearmFilter, Store};
use serde_json::{json, Value};

use super::{print_stdout, CliError, CliOutcome, Format};
use greenlift_core::procs::LockFile;

/// What `rearm` was asked for.
pub(crate) struct RearmArgs<'a> {
    /// A programme's slug; `None` with `all`.
    pub(crate) slug: Option<&'a str>,
    pub(crate) from: Option<&'a str>,
    pub(crate) to: Option<&'a str>,
    pub(crate) ticket: Option<&'a str>,
    pub(crate) dry_run: bool,
    pub(crate) format: Format,
}

/// The events one programme re-armed: `(key, ticket)`.
type Rearmed = Vec<(String, Option<String>)>;

fn usage(detail: String) -> CliError {
    CliError::Usage { detail }
}

fn io_error(cause: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> CliError {
    CliError::Operational {
        operation: "programme rearm",
        cause: cause.into(),
    }
}

fn instant(name: &str, text: Option<&str>) -> Result<Option<i64>, CliError> {
    text.map(|text| {
        chrono::DateTime::parse_from_rfc3339(text)
            .map(|at| at.timestamp())
            .map_err(|error| {
                usage(format!(
                    "--{name} {text:?} is not an RFC 3339 time: {error}"
                ))
            })
    })
    .transpose()
}

/// The state directories of the programmes `slug` names (every one with
/// `None`), as `(directory name, path)`. The roots store (`_roots`) is left
/// alone: it holds no programme's events.
fn stores(
    drive_dir: &Path,
    slug: Option<&str>,
) -> Result<Vec<(String, std::path::PathBuf)>, CliError> {
    let mut found = Vec::new();
    let entries = match std::fs::read_dir(drive_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(found),
        Err(error) => return Err(io_error(error)),
    };
    for entry in entries {
        let entry = entry.map_err(io_error)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !entry.path().is_dir() || name.starts_with('_') {
            continue;
        }
        let wanted = slug.is_none_or(|slug| {
            name == slug
                || name
                    .split_once('-')
                    .is_some_and(|(_, rest)| rest == clean(slug))
        });
        if wanted && entry.path().join("events.json").is_file() {
            found.push((name, entry.path()));
        }
    }
    found.sort();
    Ok(found)
}

/// A slug as a state directory name spells it.
fn clean(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub(crate) fn rearm_command(args: &RearmArgs<'_>) -> Result<CliOutcome, CliError> {
    let filter = RearmFilter {
        from: instant("from", args.from)?,
        to: instant("to", args.to)?,
        ticket: args.ticket.map(str::to_string),
    };
    if let (Some(from), Some(to)) = (filter.from, filter.to) {
        if from >= to {
            return Err(usage("--from must be before --to".to_string()));
        }
    }
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let drive_dir = drive::dir(&state_dir);
    let found = stores(&drive_dir, args.slug)?;
    if let Some(slug) = args.slug {
        match found.len() {
            1 => {}
            0 => {
                return Err(usage(format!(
                    "no programme {slug:?} has drive state; try: relais programme rearm --all --dry-run"
                )))
            }
            _ => {
                let names: Vec<&str> = found.iter().map(|(name, _)| name.as_str()).collect();
                return Err(usage(format!(
                    "slug {slug:?} names several programmes: {}; name one in full, or use --all --dry-run",
                    names.join(", ")
                )));
            }
        }
    }
    let mut lines = String::new();
    let mut objects: Vec<Value> = Vec::new();
    let mut skipped: Vec<Value> = Vec::new();
    let mut failed = false;
    for (name, dir) in found {
        let mode = if args.dry_run {
            Mode::Preview
        } else {
            Mode::Apply
        };
        match rearm_one(&drive_dir, &name, &dir, &filter, mode) {
            Ok(Some(done)) if done.is_empty() => {}
            Ok(Some(done)) => {
                let verb = if args.dry_run {
                    "would re-arm"
                } else {
                    "re-armed"
                };
                for (key, ticket) in &done {
                    lines.push_str(&format!(
                        "{name}: {verb} {key:?}{}\n",
                        ticket
                            .as_ref()
                            .map(|t| format!(" ({t})"))
                            .unwrap_or_default()
                    ));
                }
                objects.push(json!({
                    "programme": name,
                    "rearmed": done.iter().map(|(key, ticket)| json!({"event": key, "ticket": ticket})).collect::<Vec<_>>(),
                }));
            }
            Ok(None) => {
                eprintln!("relais: {name}: busy: a pass holds its drive lock; retry: relais programme rearm {}", args.slug.unwrap_or("--all"));
                skipped.push(json!({"programme": name, "reason": "busy"}));
                failed = true;
            }
            Err(error) => {
                eprintln!("relais: {name}: {error}");
                skipped.push(json!({"programme": name, "reason": error.to_string()}));
                failed = true;
            }
        }
    }
    print_report(args, &lines, &objects, &skipped)?;
    Ok(if failed {
        CliOutcome::OperationalFailure
    } else {
        CliOutcome::Accepted
    })
}

/// Prints what the run did: the one JSON envelope, or the text lines and the
/// stderr summary.
fn print_report(
    args: &RearmArgs<'_>,
    lines: &str,
    objects: &[Value],
    skipped: &[Value],
) -> Result<(), CliError> {
    let total: usize = objects
        .iter()
        .map(|o| o["rearmed"].as_array().map_or(0, Vec::len))
        .sum();
    match args.format {
        Format::Json => {
            let envelope = json!({
                "dry_run": args.dry_run,
                "programmes": objects,
                "skipped": skipped,
            });
            print_stdout(&format!("{envelope}\n"))?;
        }
        Format::Text => {
            print_stdout(lines)?;
            let (verb, next) = if args.dry_run {
                ("would re-arm", "run without --dry-run to apply")
            } else {
                ("re-armed", "the next drive pass retries them")
            };
            eprintln!(
                "{verb} {total} event(s) in {} programme(s); {next}",
                objects.len()
            );
            if args.dry_run {
                eprintln!("a dry run takes no lock: the list may be stale while a drive pass runs");
            }
        }
    }
    Ok(())
}

/// Whether a re-arm is written or only listed.
#[derive(Clone, Copy)]
enum Mode {
    Apply,
    Preview,
}

/// One programme's re-arm under its drive lock; `None` when a pass holds it.
/// A preview takes no lock and never returns `None`.
fn rearm_one(
    drive_dir: &Path,
    name: &str,
    dir: &Path,
    filter: &RearmFilter,
    mode: Mode,
) -> Result<Option<Rearmed>, CliError> {
    // A preview writes nothing and `Store::write` replaces the file whole, so
    // it reads without the lock; its list may be stale while a pass runs.
    let _lock = match mode {
        Mode::Apply => {
            let lock_path = drive_dir.join(format!("{name}.lock"));
            let Some(lock) = LockFile::try_acquire_private(&lock_path).map_err(io_error)? else {
                return Ok(None);
            };
            Some(lock)
        }
        Mode::Preview => None,
    };
    let path = dir.join("events.json");
    let mut store = Store::read(&path).map_err(io_error)?;
    let done = store.rearm(filter);
    match mode {
        Mode::Apply if !done.is_empty() => store.write(&path).map_err(io_error)?,
        Mode::Apply | Mode::Preview => {}
    }
    Ok(Some(done))
}
