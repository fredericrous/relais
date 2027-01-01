//! `greenlift programme reap` (t42): the fold-time worktree removal on its own,
//! with no claim, launch or model run. The drive's pass runs the same step
//! through [`reap_step`].

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use greenlift_core::procs::interrupt;
use greenlift_programme::programme::disk_floor;
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::load::{self, Found, Listed};
use greenlift_programme::programme::model::Status;
use greenlift_programme::programme::reap::{self, Reaped};
use greenlift_programme::programme::sweep_spawn::rotate_log;
use greenlift_programme::programme::Effects;

use super::check::{headed_lines, load_listed, say_notes};
use super::holders::escaped;
use super::signals::defer_signals;
use super::{
    default_root, print_stdout, programme_error, resolve_dir, CliError, CliOutcome, Fetch, Format,
};
use crate::cli::ctx::say;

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

/// Why the launches probe gave no answer. Its kept entries carry the gate.
enum ProbeFailure {
    /// The probe ran out of wall time; its stderr is kept for the line, and
    /// what the kill left running, if anything.
    TimedOut {
        left: Option<String>,
        stderr: String,
    },
    Failed(CliError),
}

impl ProbeFailure {
    fn gate(&self) -> &'static str {
        match self {
            Self::TimedOut { .. } => "launches timed out",
            Self::Failed(_) => "launches probe failed",
        }
    }

    /// The stderr line the reap prints for this map.
    fn line(&self, slug: &str) -> String {
        match self {
            Self::TimedOut { left, stderr } => {
                // Before the stderr, which is printed whole.
                let left = left
                    .as_ref()
                    .map_or_else(String::new, |detail| format!(" ({detail})"));
                let said = if stderr.is_empty() {
                    String::new()
                } else {
                    format!(": {stderr}")
                };
                format!("launches {} timed out{left}{said}", escaped(slug))
            }
            Self::Failed(error) => error.to_string(),
        }
    }
}

/// What a map whose launches probe gave no answer reports (t50): each closed
/// ticket's worktree kept with the probe's gate, and the stderr lines that say
/// why. Removes nothing. A listing that fails says the list is incomplete.
fn skipped_map(
    runner: &dyn reap::Runner,
    repo_dir: &Path,
    slug: &str,
    closed: &BTreeSet<String>,
    probe: &ProbeFailure,
) -> (Vec<reap::Entry>, Vec<String>) {
    let mut lines = note_lines(slug, &[probe.line(slug)]);
    let kept = match reap::kept_unprobed(runner, repo_dir, slug, closed, probe.gate()) {
        Ok(kept) => kept,
        Err(cause) => {
            lines.extend(note_lines(
                slug,
                &[format!(
                    "could not list its worktrees to report them: {cause}"
                )],
            ));
            Vec::new()
        }
    };
    (kept, lines)
}

/// What the launches probe said when it did not fail.
#[derive(Debug)]
enum Launches {
    /// The tickets with a session at work.
    AtWork(BTreeSet<String>),
    /// A signal ended the probe: the reap stops here, and no map failed.
    /// `left` is what the kill left running, if anything.
    Cut { left: Option<String> },
}

/// The tickets with a session at work, from how `programme launches --json`
/// ended. Pure, so each ending is testable without a process.
fn read_launches(
    slug: &str,
    ended: greenlift_core::procs::Ended,
    stdout: &str,
    stderr: &str,
    group: &greenlift_core::procs::GroupKill,
) -> Result<Launches, ProbeFailure> {
    if ended == greenlift_core::procs::Ended::Cancelled {
        return Ok(Launches::Cut {
            left: group.refusal().map(str::to_owned),
        });
    }
    if ended == greenlift_core::procs::Ended::TimedOut {
        return Err(ProbeFailure::TimedOut {
            left: group.refusal().map(str::to_owned),
            stderr: stderr.trim().to_string(),
        });
    }
    if !ended.succeeded() {
        return Err(ProbeFailure::Failed(io_error(format!(
            "launches {} {}: {}",
            escaped(slug),
            ended.describe(),
            stderr.trim()
        ))));
    }
    let rows: Vec<greenlift_programme::programme::drive::LaunchRow> =
        serde_json::from_str(stdout).map_err(|e| ProbeFailure::Failed(io_error(e)))?;
    Ok(Launches::AtWork(
        rows.into_iter()
            .filter(|row| !row.over())
            .map(|row| row.ticket)
            .collect(),
    ))
}

/// Tickets with a session at work, from `programme launches --json`, run as
/// this binary does for the drive's pass.
fn running(slug: &str, dir: &Path) -> Result<Launches, ProbeFailure> {
    let exe = std::env::current_exe().map_err(|e| ProbeFailure::Failed(io_error(e)))?;
    let mut command = std::process::Command::new(exe);
    command
        .args(["programme", "launches", slug, "--dir"])
        .arg(dir)
        .args(["--json", "--no-fetch"])
        .stdin(std::process::Stdio::null());
    let signal = interrupt::flag();
    let ended = {
        // A second signal must not end this process before the probe's
        // session is killed.
        let _reading = interrupt::reading();
        greenlift_core::procs::run_session_with_timeout(command, LAUNCHES_WALL, Some(signal))
    }
    .map_err(|cause| ProbeFailure::Failed(io_error(format!("{cause:?}"))))?;
    read_launches(
        slug,
        ended.ended,
        &ended.stdout,
        &ended.stderr,
        &ended.group,
    )
}

/// The `reap` subcommand: a bad `GREENLIFT_DISK_FLOOR_GIB` is a usage error.
/// SIGINT and SIGTERM are deferred, as in the tick: the read under way ends its
/// `git`, and a removal under way is finished, never left half done.
pub(crate) fn reap_command(args: &ReapArgs<'_>) -> Result<CliOutcome, CliError> {
    disk_floor::floor_bytes(&|name| std::env::var(name).ok()).map_err(|error| CliError::Usage {
        detail: error.to_string(),
    })?;
    defer_signals("programme reap: handling signals")?;
    acknowledge_signal();
    let outcome = reap_with(args);
    if interrupt::pending().is_some() {
        say("greenlift: reap: interrupted; this report is partial, run the same command again");
    }
    outcome
}

/// The stderr line of a checkout left out for too many open files.
fn out_of_files_line(dir: &Path) -> String {
    format!(
        "greenlift: {}: too many open files; skipped",
        escaped(&dir.display().to_string())
    )
}

/// The stderr line of a launches probe a signal cut, with what it left.
fn interrupted_line(slug: &str, detail: &str) -> String {
    format!(
        "greenlift: launches {} interrupted; {detail}",
        escaped(slug)
    )
}

/// The stderr lines of map `slug`'s reap note: a note can span lines (a lock
/// directory's path, an error's cause), and each line keeps the head.
fn note_lines(slug: &str, note: &[String]) -> Vec<String> {
    headed_lines(&format!("greenlift: reap {slug}: "), note)
}

/// The stderr lines of a footprint of map `slug` that cannot be recorded.
fn footprint_lines(slug: &str, error: &str) -> Vec<String> {
    note_lines(
        slug,
        &[format!("could not record the worktree footprint: {error}")],
    )
}

/// The stderr lines of a repository whose maps cannot be listed.
fn list_error_lines(repo: &Path, error: &str) -> Vec<String> {
    headed_lines(&format!("greenlift: {}: ", repo.display()), &[error])
}

/// The stderr lines of a tick's `reap --all` that failed.
fn reap_all_failed_lines(error: &str) -> Vec<String> {
    headed_lines("greenlift: reap --all failed: ", &[error])
}

fn say_lines(lines: Vec<String>) {
    lines.into_iter().for_each(say);
}

/// Says at once that the first signal was taken: a removal under way, or the
/// size walk before one, is silent for as long as it lasts. The thread ends
/// with the process.
fn acknowledge_signal() {
    std::thread::spawn(|| {
        while interrupt::pending().is_none() {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        say("greenlift: reap: stopping after the step under way; repeat quits once git ends and its ref locks are cleared");
    });
}

/// The reap itself, for the subcommand and the tick (which tolerates a bad
/// floor: it must keep guarding the disk).
pub(super) fn reap_with(args: &ReapArgs<'_>) -> Result<CliOutcome, CliError> {
    let (outcome, all) = reap_collect(args)?;
    print_report(&all, args.format)?;
    Ok(outcome)
}

/// A map to reap: the one named on the command line, or one of a listing.
enum MapRef {
    Named { slug: String, dir: PathBuf },
    Listed(Found),
}

impl MapRef {
    fn slug(&self) -> &str {
        match self {
            Self::Named { slug, .. } => slug,
            Self::Listed(found) => &found.slug,
        }
    }

    /// The directory the launches probe is given: never a linked worktree the
    /// listing chose, which may be gone by then.
    fn dir(&self) -> PathBuf {
        match self {
            Self::Named { dir, .. } => dir.clone(),
            Self::Listed(found) => found.main_dir(),
        }
    }

    fn load(&self, gate: &Gate) -> Result<load::Programme, CliError> {
        match self {
            Self::Named { dir, .. } => resolve_dir(gate, dir, Fetch::LastFetch)?.load(gate),
            Self::Listed(found) => load_listed(gate, found),
        }
        .map_err(programme_error)
    }
}

/// The directory whose repositories hold the maps: `--root`, else
/// `GREENLIFT_PROGRAMME_ROOT`, else the parent of this repository.
pub(super) fn repositories_root(gate: &Gate, root: Option<&Path>) -> Result<PathBuf, CliError> {
    match root {
        Some(root) => Ok(root.to_path_buf()),
        None => std::env::var_os("GREENLIFT_PROGRAMME_ROOT")
            .filter(|configured| !configured.is_empty())
            .map_or_else(
                || default_root(gate),
                |configured| Ok(PathBuf::from(configured)),
            ),
    }
}

/// How one repository's maps are listed: [`load::programmes_of`], or a test's
/// answer for what no fake `git` can cause (a spawn out of file descriptors).
type ListRepository<'a> = &'a dyn Fn(&Gate, &Path) -> Result<Listed, load::ProgrammeError>;

/// Every map under `root`, and whether one that could not be read was left out;
/// stderr says which.
fn list_maps(
    gate: &Gate,
    root: &Path,
    list: ListRepository<'_>,
) -> Result<(Vec<MapRef>, bool), CliError> {
    let mut maps = Vec::new();
    let mut failed = false;
    for repo in load::repositories_with_programmes(root).map_err(programme_error)? {
        if interrupt::pending().is_some() {
            break;
        }
        match list(gate, &repo) {
            // A read the signal ended is not a repository that failed.
            Err(_) if interrupt::pending().is_some() => break,
            Ok(listed) => {
                say_notes(&listed.notes);
                for skipped in &listed.out_of_files {
                    say(out_of_files_line(skipped));
                }
                failed |= !listed.unreadable.is_empty() || !listed.out_of_files.is_empty();
                maps.extend(listed.found.into_iter().map(MapRef::Listed));
            }
            Err(error) => {
                say_lines(list_error_lines(&repo, &error.to_string()));
                failed = true;
            }
        }
    }
    Ok((maps, failed))
}

/// The reap without printing: its outcome and what it did, for a caller that
/// sends the report elsewhere (the tick's `reap.log`).
pub(super) fn reap_collect(args: &ReapArgs<'_>) -> Result<(CliOutcome, Reaped), CliError> {
    reap_collect_from(args, &load::programmes_of)
}

fn reap_collect_from(
    args: &ReapArgs<'_>,
    list: ListRepository<'_>,
) -> Result<(CliOutcome, Reaped), CliError> {
    let gate = &Gate::for_open_files();
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let (maps, mut failed) = match args.slug {
        Some(slug) => {
            let dir = args.dir.map_or_else(
                || PathBuf::from(format!("docs/programmes/{slug}")),
                Path::to_path_buf,
            );
            let named = MapRef::Named {
                slug: slug.to_string(),
                dir,
            };
            (vec![named], false)
        }
        None => {
            match repositories_root(gate, args.root).and_then(|root| list_maps(gate, &root, list)) {
                Ok(listed) => listed,
                Err(_) if interrupt::pending().is_some() => (Vec::new(), false),
                Err(error) => return Err(error),
            }
        }
    };
    let mut all = Reaped::default();
    for map in maps {
        if interrupt::pending().is_some() {
            break;
        }
        let (slug, dir) = (map.slug().to_string(), map.dir());
        let programme = match map.load(gate) {
            Ok(programme) => programme,
            Err(_) if interrupt::pending().is_some() => break,
            Err(error) => {
                say_lines(note_lines(&slug, &[error.to_string()]));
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
            Ok(Launches::AtWork(rows)) => rows,
            Ok(Launches::Cut { left }) => {
                if let Some(detail) = left {
                    say(interrupted_line(&slug, &detail));
                }
                break;
            }
            Err(probe) => {
                let (kept, lines) =
                    skipped_map(&reap::Real, &programme.repo_dir, &slug, &closed, &probe);
                say_lines(lines);
                all.entries.extend(kept);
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
            &|| interrupt::pending().is_some(),
        );
        if one.note.is_some() {
            say_lines(note_lines(&slug, one.note.as_slice()));
            failed |= one.note_is_unknown();
        }
        if args.effects == Effects::Write {
            record_measures(gate, &programme, &state_dir, &slug, &one.measures);
        }
        all.entries.extend(one.entries);
    }
    // A reap stopped part way: the maps left were not looked at.
    let outcome = if let Some(signal) = interrupt::pending() {
        super::drive::signal_outcome(signal)
    } else if failed || all.troubled() {
        CliOutcome::OperationalFailure
    } else {
        CliOutcome::Accepted
    };
    Ok((outcome, all))
}

/// The text report of a reap: one block per worktree, then the summary.
fn render_text(all: &Reaped) -> String {
    let mut out = String::new();
    for entry in &all.entries {
        for line in entry.lines() {
            out.push_str(&line);
            out.push('\n');
        }
    }
    out.push_str(&all.summary());
    out.push('\n');
    out
}

/// The tick's reap log: `<state>/orchestrator/reap.log`.
pub(super) fn log_path(state_dir: &Path) -> PathBuf {
    greenlift_programme::programme::orchestrator::dir(state_dir).join("reap.log")
}

/// t49: the tick's step after a reap. Its stdout is /dev/null under launchd,
/// so the report goes to [`log_path`], headed by its time and exit status.
/// An empty clean pass appends nothing; a reap that failed appends one line.
/// A failed append is one stderr line naming the path, never a tick failure.
pub(super) fn log_reap(
    state_dir: &Path,
    now: chrono::DateTime<chrono::Utc>,
    reaped: &Result<(CliOutcome, Reaped), CliError>,
) {
    let stamp = now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let record = match reaped {
        Ok((outcome, all)) => {
            let exit = crate::cli::outcome::exit_code(outcome);
            if exit != 0 {
                say(format_args!("greenlift: reap --all ended with exit {exit}"));
            }
            if all.entries.is_empty() && matches!(outcome, CliOutcome::Accepted) {
                return;
            }
            let cut = if matches!(outcome, CliOutcome::Sigint | CliOutcome::Sigterm) {
                "interrupted, "
            } else {
                ""
            };
            format!(
                "== {stamp} reap --all ({cut}exit {exit})\n{}",
                render_text(all)
            )
        }
        Err(error) => {
            say_lines(reap_all_failed_lines(&error.to_string()));
            format!("== {stamp} reap --all failed: {error}\n")
        }
    };
    if let Err(error) = append_record(state_dir, &record) {
        say(format_args!(
            "greenlift: reap.log write or rotation failed at {}: {error}",
            log_path(state_dir).display()
        ));
    }
}

/// Appends `record` in one write, so two writers do not interleave. Once the
/// log holds [`LOG_LIMIT`] bytes it first moves to `reap.log.1`; a rotation
/// that fails is reported after the append, which still happens.
fn append_record(state_dir: &Path, record: &str) -> std::io::Result<()> {
    use std::io::Write;
    greenlift_programme::programme::orchestrator::ensure_dir(state_dir)?;
    let log = log_path(state_dir);
    // holds-until: the tick is the only writer (once an hour) - take a lock
    // around the rotation and the append when a second writer is added.
    let rotated = rotate_log(&log);
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log)?
        .write_all(record.as_bytes())?;
    rotated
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
        say_lines(footprint_lines(slug, &error));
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
            let out = render_text(all);
            print_stdout(&out)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::Path;
    use std::time::Duration;

    use greenlift_core::procs::{Ended, GroupKill};
    use greenlift_programme::programme::reap::{Entry, Out, Runner, Verdict};
    use greenlift_programme::programme::sweep_spawn::LOG_LIMIT;

    fn scratch(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("greenlift-reap-log-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path); // a fresh scratch: absence is fine
        std::fs::create_dir_all(&path).expect("scratch");
        path
    }

    fn report(why: &str) -> Reaped {
        let mut all = Reaped::default();
        all.entries.push(Entry {
            branch: "prog/x/t01".into(),
            path: PathBuf::from("/w/t01"),
            verdict: Verdict::Kept(why.into()),
        });
        all
    }

    /// How `reap --all` ends over one repository listed with `out_of_files`.
    fn reap_all_with_skipped(root: &Path, out_of_files: &[PathBuf]) -> CliOutcome {
        let listings = std::cell::Cell::new(0);
        let list = |_: &Gate, _: &Path| {
            listings.set(listings.get() + 1);
            Ok(Listed {
                found: Vec::new(),
                notes: Vec::new(),
                unreadable: Vec::new(),
                out_of_files: out_of_files.to_vec(),
            })
        };
        let args = ReapArgs {
            slug: None,
            dir: None,
            root: Some(root),
            effects: Effects::DryRun,
            format: Format::Text,
        };
        let (outcome, _) = reap_collect_from(&args, &list).expect("the root is listed");
        assert_eq!(listings.get(), 1, "the one repository is listed");
        outcome
    }

    #[test]
    fn a_reap_that_skips_a_checkout_for_too_many_open_files_fails() {
        let root = scratch("skipped");
        for dir in [".git", "docs/programmes"] {
            std::fs::create_dir_all(root.join("alpha").join(dir)).expect("dir");
        }
        assert_eq!(reap_all_with_skipped(&root, &[]), CliOutcome::Accepted);
        assert_eq!(
            reap_all_with_skipped(&root, &[root.join("alpha-wt")]),
            CliOutcome::OperationalFailure
        );
    }

    #[test]
    fn the_log_names_a_kept_worktree_and_its_gate() {
        let dir = scratch("names");
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-19T10:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        log_reap(
            &dir,
            now,
            &Ok((CliOutcome::Accepted, report("not on origin/main"))),
        );
        log_reap(&dir, now, &Ok((CliOutcome::Accepted, report("dirty"))));
        let text = std::fs::read_to_string(log_path(&dir)).unwrap();
        assert_eq!(
            text.matches("== 2026-12-19T10:00:00Z reap --all (exit 0)")
                .count(),
            2,
            "each append has its own header"
        );
        assert!(!text.contains('\u{1b}'), "the log holds no ANSI escape");
        assert!(text.contains("kept prog/x/t01: not on origin/main"));
        assert!(text.contains("kept prog/x/t01: dirty"));
        assert!(text.contains("reap: 0 removed"));
    }

    #[test]
    fn a_full_log_rotates_to_one_older_file() {
        let dir = scratch("rotate");
        let orch = greenlift_programme::programme::orchestrator::ensure_dir(&dir).unwrap();
        std::fs::write(orch.join("reap.log"), vec![b'#'; LOG_LIMIT as usize]).unwrap();
        log_reap(
            &dir,
            chrono::Utc::now(),
            &Ok((CliOutcome::Accepted, report("dirty"))),
        );
        let fresh = std::fs::read_to_string(orch.join("reap.log")).unwrap();
        assert!(fresh.starts_with("== "), "a new log starts after the cut");
        let old = std::fs::read(orch.join("reap.log.1")).unwrap();
        assert_eq!(
            old,
            vec![b'#'; LOG_LIMIT as usize],
            "the old bytes moved whole"
        );
        assert!(
            !fresh.contains('#'),
            "the new log holds only the new report"
        );
    }

    #[test]
    fn an_empty_clean_pass_appends_nothing_and_a_failure_is_one_line() {
        let dir = scratch("empty");
        let now = chrono::Utc::now();
        log_reap(&dir, now, &Ok((CliOutcome::Accepted, Reaped::default())));
        assert!(!log_path(&dir).exists());
        let failed = Err(CliError::Usage {
            detail: "no root".into(),
        });
        log_reap(&dir, now, &failed);
        let text = std::fs::read_to_string(log_path(&dir)).unwrap();
        assert!(text.contains("reap --all failed: "), "{text}");
        assert!(text.contains("no root"), "{text}");
    }

    #[test]
    fn a_troubled_pass_logs_its_exit_status() {
        let dir = scratch("troubled");
        let troubled_pass = Ok((CliOutcome::OperationalFailure, report("UNKNOWN probe")));
        log_reap(&dir, chrono::Utc::now(), &troubled_pass);
        let text = std::fs::read_to_string(log_path(&dir)).unwrap();
        assert!(text.contains("reap --all (exit 1)"), "{text}");
    }

    #[test]
    fn a_reap_cut_by_a_signal_says_so_even_with_nothing_to_list() {
        let dir = scratch("cut");
        let cut = Ok((CliOutcome::Sigterm, Reaped::default()));
        log_reap(&dir, chrono::Utc::now(), &cut);
        let text = std::fs::read_to_string(log_path(&dir)).unwrap();
        assert!(
            text.contains("reap --all (interrupted, exit 143)"),
            "{text}"
        );
    }

    #[test]
    fn an_unwritable_state_dir_is_an_error_not_a_panic() {
        let dir = scratch("unwritable");
        std::fs::write(
            dir.join("orchestrator"),
            b"a file where the directory belongs",
        )
        .unwrap();
        assert!(append_record(&dir, "x\n").is_err());
    }

    #[test]
    fn a_failed_rotation_still_appends() {
        let dir = scratch("norotate");
        let orch = greenlift_programme::programme::orchestrator::ensure_dir(&dir).unwrap();
        std::fs::write(orch.join("reap.log"), vec![b'#'; LOG_LIMIT as usize]).unwrap();
        std::fs::create_dir(orch.join("reap.log.1")).unwrap();
        std::fs::write(orch.join("reap.log.1").join("keep"), b"x").unwrap();
        assert!(
            append_record(&dir, "new\n").is_err(),
            "the rotation fault is reported"
        );
        let text = std::fs::read_to_string(orch.join("reap.log")).unwrap();
        assert!(text.ends_with("new\n"), "the record was appended anyway");
    }

    use super::{
        footprint_lines, interrupted_line, list_error_lines, note_lines, out_of_files_line,
        read_launches, reap_all_failed_lines, skipped_map, Launches, ProbeFailure,
    };

    const ODD: &str = "al\npha\r\u{1b}";
    const SHOWN: &str = "al\\npha\\r\\u{1b}";

    #[test]
    fn a_skipped_checkout_and_a_cut_probe_are_one_line_each() {
        assert_eq!(
            out_of_files_line(Path::new(ODD)),
            format!("greenlift: {SHOWN}: too many open files; skipped")
        );
        assert_eq!(
            interrupted_line(ODD, "left"),
            format!("greenlift: launches {SHOWN} interrupted; left")
        );
    }

    #[test]
    fn a_probe_failure_spells_out_the_slug() {
        let timed_out = ProbeFailure::TimedOut {
            left: None,
            stderr: String::new(),
        };
        assert_eq!(timed_out.line(ODD), format!("launches {SHOWN} timed out"));
        let failed = read_launches(
            ODD,
            greenlift_core::procs::Ended::Exited(3),
            "",
            "why",
            &greenlift_core::procs::GroupKill::Killed,
        )
        .unwrap_err();
        let line = failed.line(ODD);
        assert!(line.contains(&format!("launches {SHOWN} ")), "{line}");
        assert!(!line.contains(['\n', '\r', '\u{1b}']), "{line}");
    }

    #[test]
    fn every_line_of_a_reap_note_keeps_the_head() {
        let note = vec!["UNKNOWN: /state/first\nsecond\r\nthird: busy".to_string()];
        assert_eq!(
            note_lines("p", &note),
            [
                "greenlift: reap p: UNKNOWN: /state/first",
                "greenlift: reap p: second",
                "greenlift: reap p: third: busy"
            ]
        );
    }

    #[test]
    fn every_line_of_a_skipped_map_keeps_the_head() {
        let runner = Git(Err("spawn failed:\r\nno such file".into()));
        let (_, lines) = skipped_map(
            &runner,
            Path::new("/tmp/main"),
            "p",
            &closed(&["t1"]),
            &ProbeFailure::TimedOut {
                left: None,
                stderr: "fatal: first\nsecond".into(),
            },
        );
        assert_eq!(
            lines,
            [
                "greenlift: reap p: launches p timed out: fatal: first",
                "greenlift: reap p: second",
                "greenlift: reap p: could not list its worktrees to report them: git worktree: spawn failed:",
                "greenlift: reap p: no such file",
            ]
        );
    }

    #[test]
    fn every_line_of_a_footprint_error_keeps_the_head() {
        assert_eq!(
            footprint_lines("p", "first\r\nsecond"),
            [
                "greenlift: reap p: could not record the worktree footprint: first",
                "greenlift: reap p: second",
            ]
        );
        assert_eq!(
            footprint_lines("p", "locked"),
            ["greenlift: reap p: could not record the worktree footprint: locked"]
        );
    }

    #[test]
    fn every_line_of_a_repository_list_error_keeps_the_head() {
        let repo = Path::new("/r/alpha");
        assert_eq!(
            list_error_lines(repo, "first\nsecond"),
            ["greenlift: /r/alpha: first", "greenlift: /r/alpha: second"]
        );
        assert_eq!(
            list_error_lines(repo, "denied"),
            ["greenlift: /r/alpha: denied"]
        );
    }

    #[test]
    fn every_line_of_a_failed_reap_all_keeps_the_head() {
        assert_eq!(
            reap_all_failed_lines("first\rsecond"),
            [
                "greenlift: reap --all failed: first",
                "greenlift: reap --all failed: second",
            ]
        );
        assert_eq!(
            reap_all_failed_lines("no root"),
            ["greenlift: reap --all failed: no root"]
        );
    }

    /// Answers every `git` call with one fixed result: an exit code and its
    /// stdout, or a spawn failure.
    struct Git(Result<(i32, String), String>);

    impl Runner for Git {
        fn run(
            &self,
            _program: &str,
            _args: &[&str],
            _cwd: &Path,
            _wall: Duration,
        ) -> Result<Out, String> {
            self.0.clone().map(|(code, stdout)| Out {
                code,
                stdout,
                stderr: String::new(),
            })
        }
    }

    fn listing(stdout: &str) -> Git {
        Git(Ok((0, stdout.to_string())))
    }

    const WORKTREES: &str = "worktree /tmp/main\nHEAD aaa\nbranch refs/heads/main\n\n\
        worktree /tmp/wt1\nHEAD aaa\nbranch refs/heads/prog/p/t1\n\n\
        worktree /tmp/wt2\nHEAD aaa\nbranch refs/heads/prog/p/t2\n\n";

    fn closed(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    #[test]
    fn a_timed_out_map_keeps_its_closed_worktrees_and_says_why() {
        let (kept, lines) = skipped_map(
            &listing(WORKTREES),
            Path::new("/tmp/main"),
            "p",
            &closed(&["t1"]),
            &ProbeFailure::TimedOut {
                left: None,
                stderr: String::new(),
            },
        );
        assert_eq!(
            kept,
            vec![Entry {
                branch: "prog/p/t1".into(),
                path: "/tmp/wt1".into(),
                verdict: Verdict::Kept("launches timed out".into()),
            }]
        );
        assert_eq!(lines, vec!["greenlift: reap p: launches p timed out"]);
    }

    #[test]
    fn a_failed_listing_says_the_list_is_incomplete() {
        let runner = Git(Err("git worktree list: killed".into()));
        let (kept, lines) = skipped_map(
            &runner,
            Path::new("/tmp/main"),
            "p",
            &closed(&["t1"]),
            &ProbeFailure::TimedOut {
                left: None,
                stderr: String::new(),
            },
        );
        assert!(kept.is_empty());
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(
            lines[1].contains("could not list its worktrees") && lines[1].contains("killed"),
            "{lines:?}"
        );
    }

    #[test]
    fn a_non_zero_listing_is_reported_with_its_exit() {
        let runner = Git(Ok((128, String::new())));
        let (kept, lines) = skipped_map(
            &runner,
            Path::new("/tmp/main"),
            "p",
            &closed(&["t1"]),
            &ProbeFailure::Failed(super::io_error("launches p exit 1")),
        );
        assert!(kept.is_empty());
        assert!(lines[1].contains("git worktree list exit 128"), "{lines:?}");
    }

    #[test]
    fn a_probe_cut_by_a_signal_is_no_probe_failure() {
        // Only a probe failure keeps worktrees with a gate (`skipped_map`).
        let read = read_launches("p", Ended::Cancelled, "", "", &GroupKill::Killed);
        assert!(matches!(read, Ok(Launches::Cut { left: None })));
    }

    #[test]
    fn a_cut_probe_carries_what_the_kill_left_running() {
        let group = GroupKill::Refused {
            detail: "still running after the kill: pid 7".to_string(),
        };
        let Ok(Launches::Cut { left }) = read_launches("p", Ended::Cancelled, "", "", &group)
        else {
            panic!("a cancelled probe is cut");
        };
        assert_eq!(left.as_deref(), Some("still running after the kill: pid 7"));
    }

    #[test]
    fn a_timeout_is_the_timed_out_gate_with_its_stderr_tail() {
        let failure =
            read_launches("p", Ended::TimedOut, "", " slow \n", &GroupKill::Killed).unwrap_err();
        assert_eq!(failure.gate(), "launches timed out");
        assert_eq!(failure.line("p"), "launches p timed out: slow");
    }

    #[test]
    fn a_timeout_without_stderr_has_no_trailing_colon() {
        let failure = read_launches("p", Ended::TimedOut, "", "", &GroupKill::Killed).unwrap_err();
        assert_eq!(failure.line("p"), "launches p timed out");
    }

    #[test]
    fn a_timeout_says_what_the_kill_left_running_before_the_stderr() {
        let left = GroupKill::Refused {
            detail: "still running after the kill: pid 7".to_string(),
        };
        let line = |stderr| {
            read_launches("p", Ended::TimedOut, "", stderr, &left)
                .unwrap_err()
                .line("p")
        };
        assert_eq!(
            line("slow\n"),
            "launches p timed out (still running after the kill: pid 7): slow"
        );
        assert_eq!(
            line(""),
            "launches p timed out (still running after the kill: pid 7)"
        );
    }

    #[test]
    fn a_non_zero_exit_is_the_probe_failed_gate_not_a_timeout() {
        let failure =
            read_launches("p", Ended::Exited(1), "", "boom", &GroupKill::Killed).unwrap_err();
        assert!(matches!(failure, ProbeFailure::Failed(_)));
        assert_eq!(failure.gate(), "launches probe failed");
        assert!(failure.line("p").contains("boom"));
    }

    #[test]
    fn an_unparsable_answer_is_the_probe_failed_gate() {
        let failure =
            read_launches("p", Ended::Exited(0), "not json", "", &GroupKill::Killed).unwrap_err();
        assert_eq!(failure.gate(), "launches probe failed");
    }

    #[test]
    fn an_empty_answer_is_no_ticket_at_work() {
        let Ok(Launches::AtWork(at_work)) =
            read_launches("p", Ended::Exited(0), "[]", "", &GroupKill::Killed)
        else {
            panic!("an empty answer must read as no ticket at work");
        };
        assert!(at_work.is_empty());
    }
}
