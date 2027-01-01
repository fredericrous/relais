//! `greenlift programme stranded`: one pass over every repository with a map at
//! work, finishing what gone sessions left
//! (docs/plans/2026-12-24-tick-finishes-stranded-work.md). The tick starts it
//! detached; `--dry-run` only lists.

mod listing;
mod repository;

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use greenlift_core::procs::interrupt;
use greenlift_core::procs::LockFile;
use greenlift_programme::programme::disk_floor;
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::load;
use greenlift_programme::programme::model::MapStatus;
use greenlift_programme::programme::orchestrator;
use greenlift_programme::programme::stranded::ledger::Ledger;
use greenlift_programme::programme::stranded::spawn;
use greenlift_programme::programme::watch::roots::shell_quote;
use greenlift_programme::programme::Effects;

use super::check::{load_listed, say_notes};
use super::holders::escaped;
use super::reap::repositories_root;
use super::{print_stdout, programme_error, CliError, CliOutcome, Format};

pub(crate) struct StrandedArgs<'a> {
    /// Directory names to keep; all when empty.
    pub(crate) repos: &'a [String],
    pub(crate) root: Option<&'a Path>,
    pub(crate) effects: Effects,
    pub(crate) format: Format,
    pub(crate) quiet: bool,
    /// A hand run that writes was asked for.
    pub(crate) yes: bool,
    /// Started by the tick: the stop file ends it.
    pub(crate) from_tick: bool,
}

/// What every repository's pass reads.
struct Context {
    /// The `--root` given, said again in each command to run next.
    root: Option<PathBuf>,
    state_dir: PathBuf,
    home: PathBuf,
    floor: u64,
    effects: Effects,
    quiet: bool,
    from_tick: bool,
    /// The skipped-record and fence-marker lines said this pass: every
    /// repository reads one launches directory, so each distinct line is said
    /// once.
    said: RefCell<BTreeSet<String>>,
}

impl Context {
    /// A signal, or the stop file for a tick-started pass.
    fn should_stop(&self) -> bool {
        interrupt::pending().is_some()
            || (self.from_tick && orchestrator::stopped(&self.state_dir).is_some())
    }

    fn say(&self, line: &str) {
        if !self.quiet {
            crate::cli::ctx::say(said_line(line));
        }
    }

    /// The dry run of one repository, under the same root.
    fn dry_run_again(&self, name: &str) -> String {
        let root = self.root.as_ref().map_or_else(String::new, |root| {
            format!(" --root {}", shell_quote(&root.display().to_string()))
        });
        format!(
            "greenlift programme stranded --dry-run{root} --repo {}",
            shell_quote(name)
        )
    }

    fn ledger_path(&self) -> PathBuf {
        orchestrator::dir(&self.state_dir).join("stranded.json")
    }
}

fn io_error(cause: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> CliError {
    CliError::Operational {
        operation: "programme stranded",
        cause: cause.into(),
    }
}

/// One stderr line of the pass, control characters spelled out so it stays
/// one line.
fn said_line(line: &str) -> String {
    format!("greenlift: stranded: {}", escaped(line))
}

/// The `next:` line, marked when escaping changed the command.
fn next_line(command: &str) -> String {
    let shown = escaped(command);
    if shown == command {
        format!("next: {shown}")
    } else {
        format!("next: {shown}  # escaped, not runnable as pasted")
    }
}

/// A failure's two lines: what failed, and what to run next.
fn failure_lines(repo: &str, branch: Option<&str>, line: &str, next: &str) -> [String; 2] {
    let what = branch.map_or_else(|| repo.to_string(), |branch| format!("{repo} {branch}"));
    let line = line
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("failed");
    [said_line(&format!("{what}: {line}")), next_line(next)]
}

/// One failure on stderr.
fn say_failure(repo: &str, branch: Option<&str>, line: &str, next: &str) {
    crate::cli::ctx::say(failure_lines(repo, branch, line, next).join("\n"));
}

fn name_of(dir: &Path) -> String {
    dir.file_name().map_or_else(
        || dir.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// The repositories under the root, those `--repo` names when it is given; a
/// name none has is a usage error.
fn named(root: &Path, names: &[String]) -> Result<Vec<PathBuf>, CliError> {
    let repos = load::repositories_with_programmes(root).map_err(programme_error)?;
    let found: BTreeSet<String> = repos.iter().map(|repo| name_of(repo)).collect();
    if let Some(unknown) = names.iter().find(|name| !found.contains(*name)) {
        return Err(CliError::Usage {
            detail: format!(
                "--repo {unknown}: no repository of that name with programmes under {}",
                root.display()
            ),
        });
    }
    Ok(repos
        .into_iter()
        .filter(|repo| names.is_empty() || names.contains(&name_of(repo)))
        .collect())
}

/// A repository the pass works.
struct Selected {
    name: String,
    dir: PathBuf,
    /// The key its claims are filed under.
    repo_key: String,
    /// The slugs of its maps.
    slugs: BTreeSet<String>,
    /// The slugs whose map could not be read: their claims are unknown.
    unread: BTreeSet<String>,
}

/// `repo` when it holds an approved or standing map whose pause does not
/// hold; `true` when a map of it could not be read.
fn select(context: &Context, gate: &Gate, repo: &Path) -> (Option<Selected>, bool) {
    let name = name_of(repo);
    let next = context.dry_run_again(&name);
    let listed = match load::programmes_of(gate, repo) {
        Ok(listed) => listed,
        Err(error) => {
            say_failure(&name, None, &error.to_string(), &next);
            return (None, true);
        }
    };
    say_notes(&listed.notes);
    let mut failed = !listed.unreadable.is_empty() || !listed.out_of_files.is_empty();
    let mut unread: BTreeSet<String> = listed.unreadable.iter().map(|dir| name_of(dir)).collect();
    unread.extend(listed.out_of_files.iter().map(|dir| name_of(dir)));
    let mut slugs = unread.clone();
    let today = chrono::Local::now().date_naive();
    let mut repo_key = None;
    for found in &listed.found {
        slugs.insert(found.slug.clone());
        let loaded = load_listed(gate, found).and_then(|programme| {
            let at_work = matches!(
                programme.map.status(),
                Some(MapStatus::Approved | MapStatus::Standing)
            ) && programme.paused(gate, today).is_none();
            at_work.then(|| programme.claim_key(gate)).transpose()
        });
        match loaded {
            Ok(Some(key)) => repo_key = Some(key.repo_key),
            Ok(None) => {}
            Err(error) => {
                say_failure(&name, None, &error.to_string(), &next);
                unread.insert(found.slug.clone());
                failed = true;
            }
        }
    }
    let selected = repo_key.map(|repo_key| Selected {
        name,
        dir: repo.to_path_buf(),
        repo_key,
        slugs,
        unread,
    });
    (selected, failed)
}

/// The lock of a live pass; `Ok(None)` when another holds it, said on stderr.
fn lock(context: &Context) -> Result<Option<LockFile>, CliError> {
    let dir = orchestrator::ensure_dir(&context.state_dir).map_err(io_error)?;
    let path = dir.join("stranded.lock");
    match LockFile::try_acquire_private(&path).map_err(io_error)? {
        Some(mut lock) => {
            lock.write_pid().map_err(io_error)?;
            Ok(Some(lock))
        }
        None => {
            // The pid only informs: an unreadable file leaves it unnamed.
            let pid = std::fs::read_to_string(&path).unwrap_or_default();
            let pid = match pid.trim() {
                "" => "unknown",
                pid => pid,
            };
            crate::cli::ctx::say(format_args!(
                "greenlift: stranded: another pass is running (pid {pid}); wait for it, \
                 or list with --dry-run\nwhen the tick started it, its log is {}",
                spawn::log_path(&context.state_dir).display()
            ));
            Ok(None)
        }
    }
}

/// Says, as soon as the first signal comes, that the step under way is let
/// finish: a land or a rebase can take minutes. A signal handler cannot print,
/// so a thread watches for it.
fn say_at_first_signal() {
    let watcher = std::thread::Builder::new().name("stranded-signal".into());
    // Without the thread the pass still stops; only the line is lost.
    let _ = watcher.spawn(|| {
        while interrupt::pending().is_none() {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        crate::cli::ctx::say(
            "greenlift: stranded: stopping after this step; repeat quits once git ends and its ref locks are cleared",
        );
    });
}

/// The `stranded` subcommand.
pub(crate) fn stranded_command(args: &StrandedArgs<'_>) -> Result<CliOutcome, CliError> {
    if args.effects == Effects::Write && !args.yes && !args.from_tick {
        return Err(CliError::Usage {
            detail: "this pass pushes, opens pull requests and merges; \
                     run it again with --dry-run to list, then with --yes"
                .into(),
        });
    }
    // A step under way ends or aborts, and no other starts.
    interrupt::defer().map_err(io_error)?;
    say_at_first_signal();
    let context = Context {
        root: args.root.map(Path::to_path_buf),
        state_dir: greenlift_core::paths::state_dir().map_err(CliError::Home)?,
        home: PathBuf::from(
            std::env::var_os("HOME").ok_or_else(|| io_error("HOME is not set; set HOME"))?,
        ),
        floor: disk_floor::floor_or_default(),
        effects: args.effects,
        quiet: args.quiet,
        from_tick: args.from_tick,
        said: RefCell::new(BTreeSet::new()),
    };
    let gate = &Gate::for_open_files();
    let repos = named(&repositories_root(gate, args.root)?, args.repos)?;
    let _lock = match args.effects {
        Effects::DryRun => None,
        Effects::Write => match lock(&context)? {
            Some(lock) => Some(lock),
            None => return Ok(CliOutcome::OperationalFailure),
        },
    };
    let mut ledger = Ledger::load(&context.ledger_path()).map_err(io_error)?;
    let mut rows = Vec::new();
    let mut failed = false;
    let mut stopped = false;
    let mut partly = false;
    for repo in repos {
        if context.should_stop() {
            context.say("stopped; no further step starts");
            stopped = true;
            break;
        }
        let (selected, unread) = select(&context, gate, &repo);
        failed |= unread;
        partly |= unread;
        let Some(selected) = selected else {
            continue;
        };
        let done = repository::pass(&context, &selected, &mut ledger);
        rows.extend(done.rows);
        failed |= done.failed;
        partly |= done.unread;
        if done.ledger_lost {
            stopped = true;
            break;
        }
    }
    let read = if stopped || context.should_stop() {
        listing::Read::Stopped
    } else if partly {
        listing::Read::Partly
    } else {
        listing::Read::Full
    };
    match args.format {
        Format::Json => print_stdout(&format!("{}\n", listing::json(&rows)))?,
        Format::Text => print_stdout(&listing::text(&rows, args.effects, read))?,
    }
    if let Some(signal) = interrupt::pending() {
        crate::cli::ctx::say("greenlift: interrupted; no further step was started");
        return Ok(super::drive::signal_outcome(signal));
    }
    Ok(if failed {
        CliOutcome::OperationalFailure
    } else {
        CliOutcome::Accepted
    })
}

#[cfg(test)]
mod tests {
    use super::{failure_lines, next_line, said_line};

    const ODD: &str = "al\npha\r\u{1b}";
    const SHOWN: &str = "al\\npha\\r\\u{1b}";

    #[test]
    fn a_said_line_spells_out_control_characters() {
        assert_eq!(
            said_line(&format!("{ODD}: fetching origin")),
            format!("greenlift: stranded: {SHOWN}: fetching origin")
        );
        assert_eq!(said_line("widget: x"), "greenlift: stranded: widget: x");
    }

    #[test]
    fn a_next_line_says_it_is_not_runnable_only_when_escaped() {
        assert_eq!(
            next_line(&format!("ls '{ODD}'")),
            format!("next: ls '{SHOWN}'  # escaped, not runnable as pasted")
        );
        assert_eq!(next_line("ls 'widget'"), "next: ls 'widget'");
    }

    #[test]
    fn a_failure_is_two_lines_whatever_its_names_hold() {
        assert_eq!(
            failure_lines(ODD, Some(ODD), "why\n", &format!("ls {ODD}")),
            [
                format!("greenlift: stranded: {SHOWN} {SHOWN}: why"),
                format!("next: ls {SHOWN}  # escaped, not runnable as pasted"),
            ]
        );
        assert_eq!(
            failure_lines("widget", None, "first\nlast", "ls"),
            ["greenlift: stranded: widget: last", "next: ls"]
        );
    }
}
