//! `greenlift programme rearm`: puts the events a drive gave up back to pending,
//! with their attempts reset, so the next pass handles them like new events
//! (fleet-orchestrator t36). It works on each programme's `events.json`
//! under its drive lock, the lock a pass holds; `--dry-run` reads without it.
//!
//! `--json` prints one envelope: `{"dry_run": bool, "programmes":
//! [{"programme", "rearmed": [{"event", "ticket"}]}], "skipped":
//! [{"programme", "reason"}]}`. `--held` and `--rerun` add `"forgiven": N`
//! to their programme: the recorded holds they forgave.

use std::path::Path;

use greenlift_programme::programme::claim;
use greenlift_programme::programme::drive::{self, RearmFilter, Rerun, RerunRefusal, Store};
use serde_json::{json, Value};

use super::claim_cli::{claim_io, claim_target, dir_argument, paused_line};
use super::take::held_line;
use super::{claim_store, now_unix, print_stdout, CliError, CliOutcome, Format};
use crate::cli::ctx::say;
use crate::cli::event_runs::alive;
use greenlift_core::procs::LockFile;

/// What `rearm` was asked for.
pub(crate) struct RearmArgs<'a> {
    /// A programme's slug; `None` with `all`.
    pub(crate) slug: Option<&'a str>,
    pub(crate) from: Option<&'a str>,
    pub(crate) to: Option<&'a str>,
    pub(crate) ticket: Option<&'a str>,
    /// Release the held `ticket` instead of re-arming given-up events (f280).
    pub(crate) held: bool,
    /// Judge the held `ticket`'s event again (f221).
    pub(crate) rerun: bool,
    /// The programme's directory, with `rerun`.
    pub(crate) dir: Option<&'a Path>,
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
    if args.held {
        return release_command(args);
    }
    if args.rerun {
        return rerun_command(args);
    }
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
        one_store(slug, &found)?;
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
                eprintln!("greenlift: {name}: busy: a pass holds its drive lock; retry: greenlift programme rearm {}", args.slug.unwrap_or("--all"));
                skipped.push(json!({"programme": name, "reason": "busy"}));
                failed = true;
            }
            Err(error) => {
                eprintln!("greenlift: {name}: {error}");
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

/// The one store `slug` names, or the usage error that says why not.
fn one_store<'a>(
    slug: &str,
    found: &'a [(String, std::path::PathBuf)],
) -> Result<&'a (String, std::path::PathBuf), CliError> {
    match found {
        [one] => Ok(one),
        [] => Err(usage(format!(
            "no programme {slug:?} has drive state; try: greenlift programme rearm --all --dry-run"
        ))),
        _ => {
            let names: Vec<&str> = found.iter().map(|(name, _)| name.as_str()).collect();
            Err(usage(format!(
                "slug {slug:?} names several programmes: {}; name one in full, or use --all --dry-run",
                names.join(", ")
            )))
        }
    }
}

/// How `rearm` names the programme: its slug, or its state directory's name
/// when several repositories have a map of that slug.
#[deny(clippy::print_stderr)]
fn programme_argument(state_dir: &Path, repo_key: &str, slug: &str) -> String {
    let dir = drive::programme_dir(state_dir, repo_key, slug);
    let full = || {
        dir.file_name().map_or_else(
            || slug.to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
    };
    match stores(&drive::dir(state_dir), Some(slug)) {
        Ok(found) if found.len() > 1 => full(),
        Ok(_) => slug.to_string(),
        // Whether the slug is shared is unknown: the full name is never ambiguous.
        Err(error) => {
            say(format_args!(
                "greenlift: {slug}: could not list the programmes: {error}"
            ));
            full()
        }
    }
}

/// The command that lets a bounced ticket start again.
pub(super) fn held_command(state_dir: &Path, repo_key: &str, slug: &str, id: &str) -> String {
    format!(
        "greenlift programme rearm {} --held --ticket {id}",
        programme_argument(state_dir, repo_key, slug)
    )
}

/// The refusal of an automatic launch of a bounced ticket, said: exit 8 and
/// one JSON line. A store that cannot be read is an error, so nothing starts.
#[deny(clippy::print_stderr)]
pub(super) fn refuse_bounced(
    state_dir: &Path,
    key: &claim::ClaimKey,
    repo: &str,
    slug: &str,
    id: &str,
) -> Result<Option<CliOutcome>, CliError> {
    let path = drive::programme_dir(state_dir, &key.repo_key, slug).join("events.json");
    let store = Store::read(&path).map_err(|error| {
        say(format_args!(
            "next: repair {} and retry; deleting it loses the recorded holds",
            path.display()
        ));
        CliError::Operational {
            operation: "programme: reading the recorded holds",
            cause: Box::new(std::io::Error::other(format!(
                "{}: {error}",
                path.display()
            ))),
        }
    })?;
    if !store.bounced(id) {
        return Ok(None);
    }
    let last = store
        .holds
        .get(id)
        .and_then(|holds| holds.counted().last())
        .map_or("", |record| record.reason.as_str());
    say(format_args!(
        "greenlift: {repo} {slug} {id}: bounced after {} holds: {last}",
        store.counted_holds(id)
    ));
    say(format_args!(
        "next: {}",
        held_command(state_dir, &key.repo_key, slug, id)
    ));
    let facts = json!({"repo": repo, "slug": slug, "ticket": id, "stopped": "bounced"});
    print_stdout(&format!("{facts}\n"))?;
    Ok(Some(CliOutcome::NeedsDecision))
}

/// What the text says of the holds forgiven, empty for none.
fn forgiven_note(count: usize, mode: Mode) -> String {
    let verb = match mode {
        Mode::Preview => "would forgive",
        Mode::Apply => "forgave",
    };
    match count {
        0 => String::new(),
        1 => format!("; {verb} 1 hold"),
        more => format!("; {verb} {more} holds"),
    }
}

/// Where a release leaves its ticket, as `--json` spells it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Released {
    /// The next drive pass starts it, once it is due.
    NextPass,
    /// A judgement run of the ticket is still under way; the ticket starts
    /// after it ends.
    AfterRun,
    /// It was already released; only recorded holds, if any, are forgiven.
    Already,
}

impl Released {
    fn key(self) -> &'static str {
        match self {
            Self::NextPass => "next_pass",
            Self::AfterRun => "after_run",
            Self::Already => "already",
        }
    }
}

/// Whether a judgement run of `ticket` is still under way, as a pass reads it
/// (`read_frontier`'s `under_way`): pending or alive, and seen to run.
fn run_under_way(store: &Store, ticket: &str, runs_dir: &Path) -> bool {
    store.events.values().any(|entry| {
        entry.ticket.as_deref() == Some(ticket)
            && (entry.state == drive::RunState::Pending || alive(entry))
            && super::drive::run_seen(entry, runs_dir) != drive::RunSeen::NeverRan
    })
}

// holds-until: 2027-03-01 — `release_command` is over the 100-line function limit; split before this date
/// `rearm <slug> --held --ticket <id>`: records the release under the drive
/// lock (f280). Refusals go to stderr only; the result line to stdout.
fn release_command(args: &RearmArgs<'_>) -> Result<CliOutcome, CliError> {
    let (Some(slug), Some(ticket)) = (args.slug, args.ticket) else {
        return Err(usage("--held needs a programme and --ticket".to_string()));
    };
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let drive_dir = drive::dir(&state_dir);
    let found = stores(&drive_dir, Some(slug))?;
    let (name, dir) = one_store(slug, &found)?;
    let _lock = if args.dry_run {
        None
    } else {
        let lock_path = drive_dir.join(format!("{name}.lock"));
        let Some(lock) = LockFile::try_acquire_private(&lock_path).map_err(io_error)? else {
            eprintln!("greenlift: {name}: busy: a pass holds its drive lock; retry: greenlift programme rearm {slug} --held --ticket {ticket}");
            if args.format == Format::Json {
                let envelope = json!({
                    "dry_run": false,
                    "programmes": [],
                    "skipped": [{"programme": name, "reason": "busy"}],
                });
                print_stdout(&format!("{envelope}\n"))?;
            }
            return Ok(CliOutcome::OperationalFailure);
        };
        Some(lock)
    };
    let path = dir.join("events.json");
    let mut store = Store::read(&path).map_err(io_error)?;
    // A pruned event entry leaves the holds, which a release forgives.
    if !store.holds_ticket(ticket) && !store.holds.contains_key(ticket) {
        eprintln!("greenlift: refused: no held or ended event for {ticket} in {slug}");
        eprintln!("nothing released");
        let known = store.held_tickets();
        for id in &known {
            eprintln!("{id}");
        }
        if let Some(first) = known.first() {
            eprintln!("next: greenlift programme rearm {slug} --held --ticket {first}");
        }
        return Ok(CliOutcome::InvalidInput);
    }
    let state = if store.released.contains_key(ticket) {
        Released::Already
    } else if run_under_way(&store, ticket, &dir.join("runs")) {
        Released::AfterRun
    } else {
        Released::NextPass
    };
    let forgiven = store.counted_holds(ticket);
    if !args.dry_run && (state != Released::Already || forgiven > 0) {
        store.release(ticket, chrono::Utc::now().timestamp());
        store.forgive(ticket);
        store.write(&path).map_err(io_error)?;
    }
    let line = match (state, args.dry_run) {
        (Released::Already, _) => format!("{name}: already released {ticket}"),
        (_, true) => format!("{name}: would release {ticket}"),
        (Released::NextPass, false) => {
            format!("{name}: released {ticket}; the next drive pass starts it once it is due")
        }
        (Released::AfterRun, false) => format!(
            "{name}: released {ticket}; a judgement run is still under way, it starts after that run ends and once it is due"
        ),
    };
    let mode = if args.dry_run {
        Mode::Preview
    } else {
        Mode::Apply
    };
    let line = format!("{line}{}", forgiven_note(forgiven, mode));
    // An already released ticket says nothing else of when it starts.
    let line = if state == Released::Already && forgiven > 0 && !args.dry_run {
        format!("{line}; the next drive pass can start it once it is due")
    } else {
        line
    };
    match args.format {
        Format::Json => {
            let envelope = json!({
                "dry_run": args.dry_run,
                "programmes": [{
                    "programme": name,
                    "forgiven": forgiven,
                    "rearmed": [],
                    "released": [{"ticket": ticket, "state": state.key()}],
                }],
                "skipped": [],
            });
            print_stdout(&format!("{envelope}\n"))?;
        }
        Format::Text => {
            print_stdout(&format!("{line}\n"))?;
            let writes = state != Released::Already || forgiven > 0;
            if args.dry_run && state == Released::Already && writes {
                eprintln!("run without --dry-run to apply");
            } else if args.dry_run && writes {
                eprintln!("would release 1 ticket; run without --dry-run to apply");
                eprintln!("a dry run takes no lock: the list may be stale while a drive pass runs");
            } else if state != Released::Already {
                eprintln!("released 1 ticket; the next drive pass starts it once it is due and no run holds it");
            }
        }
    }
    Ok(CliOutcome::Accepted)
}

/// Prints `--rerun`'s one envelope: the event it re-armed, or why the
/// programme was skipped.
fn print_rerun(
    dry_run: bool,
    name: &str,
    rearmed: Option<(&str, &str)>,
    forgiven: usize,
    skipped: &[Value],
) -> Result<(), CliError> {
    let events: Vec<Value> = rearmed
        .iter()
        .map(|(key, ticket)| json!({"event": key, "ticket": ticket}))
        .collect();
    let programmes: Vec<Value> = (!events.is_empty() || forgiven > 0)
        .then(|| json!({"programme": name, "rearmed": events, "forgiven": forgiven}))
        .into_iter()
        .collect();
    let envelope = json!({
        "dry_run": dry_run,
        "programmes": programmes,
        "skipped": skipped,
    });
    print_stdout(&format!("{envelope}\n"))
}

/// `rearm <slug> --rerun --ticket <id>`: marks the ticket's held event for
/// one more judgement run by the next pass (f221). It reads the map, as
/// `claim` does, for the pause and the claims, and works on that map's own
/// store. Refusals go to stderr and write nothing.
fn rerun_command(args: &RearmArgs<'_>) -> Result<CliOutcome, CliError> {
    let (Some(slug), Some(ticket)) = (args.slug, args.ticket) else {
        return Err(usage("--rerun needs a programme and --ticket".to_string()));
    };
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let claims = claim_store()?;
    let now = now_unix();
    let loaded = claim_target(gate, slug, args.dir, &claims, now)?;
    let state = &loaded.state;
    let ticket = match super::resolve_in_state(state, slug, ticket) {
        Ok(stem) => stem,
        Err(outcome) => return Ok(outcome),
    };
    let ticket = ticket.as_str();
    let again = |ticket: &str| {
        format!(
            "greenlift programme rearm {slug} --rerun --ticket {ticket}{}",
            dir_argument(args.dir)
        )
    };
    if let Some(held) = &loaded.paused {
        eprintln!("{}", paused_line(slug, held));
        eprintln!("nothing re-armed");
        eprintln!("next: once the pause lifts, {}", again(ticket));
        return Ok(CliOutcome::NeedsDecision);
    }
    if !state.open.contains_key(ticket) {
        eprintln!(
            "greenlift: refused: {} {slug} {ticket}: no open ticket",
            state.repo
        );
        eprintln!("nothing re-armed");
        eprintln!(
            "next: greenlift programme show {}",
            super::shell_quote(&loaded.dir.to_string_lossy())
        );
        return Ok(CliOutcome::InvalidInput);
    }
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let dir = drive::programme_dir(&state_dir, &state.key.repo_key, slug);
    let name = dir.file_name().map_or_else(
        || slug.to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let path = dir.join("events.json");
    // The pass claims and launches under this lock, so the claims are read
    // once it is held.
    let _lock = if args.dry_run || !path.is_file() {
        None
    } else {
        let lock_path = drive::lock_path(&state_dir, &state.key.repo_key, slug);
        let Some(lock) = LockFile::try_acquire_private(&lock_path).map_err(io_error)? else {
            eprintln!(
                "greenlift: {name}: busy: a pass holds its drive lock; retry: {}",
                again(ticket)
            );
            if args.format == Format::Json {
                let busy = [json!({"programme": name, "reason": "busy"})];
                print_rerun(false, &name, None, 0, &busy)?;
            }
            return Ok(CliOutcome::OperationalFailure);
        };
        Some(lock)
    };
    if let Some(hold) = claims.holds(&state.key, now).map_err(claim_io)?.get(ticket) {
        let age = u64::try_from(now.saturating_sub(hold.since)).unwrap_or(0);
        eprintln!(
            "greenlift: refused: {}",
            held_line(state, slug, ticket, &hold.holder, age)
        );
        eprintln!("nothing re-armed");
        eprintln!("next: once that claim ends, {}", again(ticket));
        return Ok(CliOutcome::Blocked);
    }
    let mut store = Store::read(&path).map_err(io_error)?;
    let forgiven = store.counted_holds(ticket);
    let found = match store.rerun(ticket) {
        Ok(found) => Some(found),
        // No event to judge again, but holds to forgive: a pruned entry, or
        // a ticket already released.
        Err(RerunRefusal::Released | RerunRefusal::NoEvent) if forgiven > 0 => None,
        Err(refusal) => {
            refuse_rerun(&store, slug, args.dir, ticket, refusal, &again);
            return Ok(CliOutcome::InvalidInput);
        }
    };
    if !args.dry_run && (matches!(found, Some(Rerun::Marked(_))) || forgiven > 0) {
        store.forgive(ticket);
        store.write(&path).map_err(io_error)?;
    }
    report_rerun(args, &name, ticket, found.as_ref(), forgiven)?;
    Ok(CliOutcome::Accepted)
}

/// Prints what `--rerun` did, or would do in a dry run.
fn report_rerun(
    args: &RearmArgs<'_>,
    name: &str,
    ticket: &str,
    found: Option<&Rerun>,
    forgiven: usize,
) -> Result<(), CliError> {
    let (key, line) = match found {
        None => {
            let when = if args.dry_run {
                "once applied, the next drive pass can start it"
            } else {
                "the next drive pass can start it once it is due"
            };
            (
                None,
                format!("no held run to judge again ({ticket}); {when}"),
            )
        }
        Some(Rerun::Already(key)) => (None, format!("already re-armed {key} ({ticket})")),
        Some(Rerun::Marked(key)) if args.dry_run => {
            (Some(key), format!("would re-arm {key} ({ticket})"))
        }
        Some(Rerun::Marked(key)) => (
            Some(key),
            format!(
                "re-armed {key} ({ticket}); the next drive pass with a free run judges it again"
            ),
        ),
    };
    let mode = if args.dry_run {
        Mode::Preview
    } else {
        Mode::Apply
    };
    let line = format!("{line}{}", forgiven_note(forgiven, mode));
    match args.format {
        Format::Json => {
            let rearmed = key.map(|key| (key.as_str(), ticket));
            print_rerun(args.dry_run, name, rearmed, forgiven, &[])
        }
        Format::Text => {
            print_stdout(&format!("{name}: {line}\n"))?;
            if args.dry_run {
                eprintln!("run without --dry-run to apply");
                eprintln!("a dry run takes no lock: it may be stale while a drive pass runs");
            }
            Ok(())
        }
    }
}

/// Says why `--rerun` marks nothing, and what to run instead.
fn refuse_rerun(
    store: &Store,
    slug: &str,
    dir: Option<&Path>,
    ticket: &str,
    refusal: RerunRefusal,
    again: &dyn Fn(&str) -> String,
) {
    let why = match refusal {
        RerunRefusal::NoEvent => format!("no event for {ticket} in {slug}"),
        RerunRefusal::NotHeld => format!("the newest event of {ticket} is not held"),
        RerunRefusal::Released => {
            format!("{ticket} is released: the next drive pass starts it once it is due")
        }
    };
    eprintln!("greenlift: refused: {why}");
    eprintln!("nothing re-armed");
    if refusal == RerunRefusal::Released {
        return;
    }
    let held = store.rerunnable_tickets();
    for id in &held {
        eprintln!("{id}");
    }
    match held.first() {
        Some(first) => eprintln!("next: {}", again(first)),
        None => eprintln!(
            "next: greenlift programme drive {slug}{} --dry-run",
            dir_argument(dir)
        ),
    }
}
