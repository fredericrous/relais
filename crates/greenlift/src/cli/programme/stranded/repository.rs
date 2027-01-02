//! One repository's part of the pass: fetch, board, probe, the steps, the
//! ledger and the events.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use greenlift::shared_state::node::within;
use greenlift::shared_state::tick::{self, TicketRef as SharedTicket};
use greenlift::shared_state::{Selection, Shared, SharedState};
use greenlift_core::procs::interrupt;

use greenlift_programme::programme::claim::{ClaimKey, Store};
use greenlift_programme::programme::disk_floor;
use greenlift_programme::programme::drive::programme_dir;
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::launch::record::{self, ProgrammeLaunches};
use greenlift_programme::programme::load::{shared_repo_key_at, ticket_closed};
use greenlift_programme::programme::model::TicketRef;
use greenlift_programme::programme::orchestrator;
use greenlift_programme::programme::reap::{ReadFailure, Real, RealProbes, Runner};
use greenlift_programme::programme::stranded::act::Actor;
use greenlift_programme::programme::stranded::board::{run_board, BoardBranch, BoardError};
use greenlift_programme::programme::stranded::forge::{ForgeError, Operation};
use greenlift_programme::programme::stranded::ledger::{Ledger, LedgerError, Repository};
use greenlift_programme::programme::stranded::pass::{self, Hooks, Line, Options, Outcome};
use greenlift_programme::programme::stranded::probe::{self, Branch, ProbeError, Probed};
use greenlift_programme::programme::stranded::{turn, Class, Event, Fact, HoldReason};
use greenlift_programme::programme::watch::roots::shell_quote;
use greenlift_programme::programme::Effects;
use serde_json::json;

use super::super::check::headed_lines;
use super::super::now_unix;
use super::listing::Row;
use super::{next_line, said_line, say_failure, Context, Selected};

const FETCH_WALL: Duration = Duration::from_secs(2 * 60);
/// The board took over five minutes for every repository of a host.
const BOARD_WALL: Duration = Duration::from_secs(10 * 60);

/// What one repository's pass came to.
#[derive(Default)]
pub(super) struct Done {
    pub(super) rows: Vec<Row>,
    pub(super) failed: bool,
    /// The repository could not be read.
    pub(super) unread: bool,
    /// The ledger could not be stored: no further step starts.
    pub(super) ledger_lost: bool,
}

/// A command of the pass that did not run or did not exit 0.
#[derive(Debug)]
struct CommandError {
    program: &'static str,
    /// Its first argument.
    argument: String,
    end: CommandEnd,
}

#[derive(Debug)]
enum CommandEnd {
    /// The process could not be spawned: the spawn text.
    Unstarted(String),
    /// The wait or timeout text.
    NotRun(String),
    /// A deferred signal ended it, or kept it from starting.
    Interrupted,
    Exit {
        code: i32,
        last: String,
    },
}

impl From<ReadFailure> for CommandEnd {
    fn from(failure: ReadFailure) -> Self {
        match failure {
            ReadFailure::Interrupted => Self::Interrupted,
            ReadFailure::Unstarted(cause) => Self::Unstarted(cause),
            ReadFailure::Failed(cause) => Self::NotRun(cause),
        }
    }
}

impl CommandError {
    fn new((program, args): (&'static str, &[&str]), end: CommandEnd) -> Self {
        Self {
            program,
            argument: args.first().copied().unwrap_or_default().to_string(),
            end,
        }
    }
}

impl CommandEnd {
    /// Ended without the command's own exit status once its process may have
    /// run. [`Self::Unstarted`] has no status either, but left nothing behind.
    fn stopped_after_spawn(&self) -> bool {
        match self {
            Self::NotRun(_) | Self::Interrupted => true,
            Self::Unstarted(_) | Self::Exit { .. } => false,
        }
    }
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let program = self.program;
        match &self.end {
            CommandEnd::Unstarted(cause) | CommandEnd::NotRun(cause) => {
                write!(f, "{program}: {cause}")
            }
            CommandEnd::Interrupted => write!(f, "{program}: interrupted"),
            CommandEnd::Exit { code, last } => {
                write!(f, "{program} {} exit {code}: {last}", self.argument)
            }
        }
    }
}

impl std::error::Error for CommandError {}

/// Why a repository could not be read; the variant picks the command that
/// shows it.
#[derive(Debug)]
enum ReadError<'a> {
    Fetch(CommandError),
    Board(BoardError),
    Probe(ProbeError),
    Forge(&'a ForgeError),
}

impl fmt::Display for ReadError<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fetch(error) => error.fmt(f),
            Self::Board(error) => error.fmt(f),
            Self::Probe(error) => error.fmt(f),
            Self::Forge(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ReadError<'_> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Fetch(error) => error.source(),
            Self::Board(error) => error.source(),
            Self::Probe(error) => error.source(),
            Self::Forge(error) => error.source(),
        }
    }
}

/// Runs a command that has to exit 0; its stdout. It is a guarded read: a
/// deferred signal sends its process group SIGTERM and kills what still
/// runs 1 s later, so a `git fetch` removes the locks it holds instead
/// of leaving them to fail the next fetch, though a SIGTERM or SIGINT during its
/// ref writes can leave a 0-byte lock (on SIGKILL it removes none).
fn output(
    selected: &Selected,
    command: (&'static str, &[&str]),
    wall: Duration,
) -> Result<String, CommandError> {
    let (program, args) = command;
    let failed = |end| CommandError::new(command, end);
    let out = RealProbes
        .read(program, args, &selected.dir, wall)
        .map_err(|failure| failed(failure.into()))?;
    if out.code != 0 {
        let said = out.stderr.lines().chain(out.stdout.lines());
        let last = said.map(str::trim).rfind(|line| !line.is_empty());
        return Err(failed(CommandEnd::Exit {
            code: out.code,
            last: last.unwrap_or_default().to_string(),
        }));
    }
    Ok(out.stdout)
}

/// How far file timestamps may trail `SystemTime::now()`; a concurrent git's
/// lock taken this recently before the start is cleared too.
const CLOCK_SLACK: Duration = Duration::from_secs(2);

/// How long each of the search for a stopped fetch's locks and their removal
/// may take; the limit is checked between filesystem calls and does not cut
/// short one that blocks.
const SWEEP_WALL: Duration = Duration::from_secs(5);

/// The board fetch's arguments. A dry run changes no ref but what a fetch adds:
/// it prunes none, whatever `fetch.prune` says, and starts no auto
/// maintenance, whose `pack-refs` would lock `packed-refs`.
fn fetch_args(effects: Effects) -> &'static [&'static str] {
    match effects {
        Effects::Write => &["fetch", "origin", "--prune"],
        Effects::DryRun => &["fetch", "origin", "--no-prune", "--no-auto-maintenance"],
    }
}

/// The board's fetch. When it ended without git's own exit (a signal's kill,
/// its wall, a death by a signal; a git that exited non-zero on its own with
/// a signal pending reads the same), git may not have removed its locks: SIGKILL
/// gives it no chance (it removes none), a SIGTERM or SIGINT during its
/// ref writes can leave a 0-byte lock, and the group is dead by now. The locks modified
/// since the fetch started (a concurrent git's in the same checkout included)
/// are removed, so the next fetch does not trip on them. A command that could
/// not be spawned locked nothing: nothing is swept.
fn fetch_board(
    context: &Context,
    selected: &Selected,
    command: (&'static str, &[&str]),
    wall: Duration,
) -> Result<(), CommandError> {
    let git_dir = common_git_dir(&selected.dir);
    // A signal that cancelled the `rev-parse`, or landed since, stops the run
    // here: no fetch starts.
    if interrupt::pending().is_some() {
        return Err(CommandError::new(command, CommandEnd::Interrupted));
    }
    let since = std::time::SystemTime::now()
        .checked_sub(CLOCK_SLACK)
        .unwrap_or(std::time::UNIX_EPOCH);
    // Held across the fetch and its sweep: the fetch's own guard is gone once
    // a second signal killed it, and a repeated signal must not end the
    // process before the sweep removed the locks. The sweep is bounded by its
    // walls (a filesystem call that blocks is not cut short).
    let reading = interrupt::reading();
    let fetched = output(selected, command, wall);
    if !matches!(&fetched, Err(error) if error.end.stopped_after_spawn()) {
        return fetched.map(|_| ());
    }
    let name = &selected.name;
    // Said whatever `--quiet` says: the first signal's line promised that a
    // repeat quits once git ends and its locks are cleared, and a lock
    // that stays fails the next fetch.
    let warn = |line: String| crate::cli::ctx::say(said_line(&line));
    let hint = || {
        warn(format!(
            "{name}: if the next fetch fails with \"cannot lock ref\" or \
             \".lock': File exists\", remove that .lock file (with reftable, \
             reftable/tables.list.lock in the common git directory) once no git runs there"
        ));
    };
    let git_dir = match git_dir {
        Ok(git_dir) => git_dir,
        Err(cause) => {
            drop(reading);
            warn(format!(
                "{name}: could not look for locks the stopped fetch left: {cause}"
            ));
            hint();
            return fetched.map(|_| ());
        }
    };
    // A repeat waits only when a signal stopped the fetch (not its wall).
    let waits = if interrupt::pending().is_some() {
        "; a repeated signal waits"
    } else {
        ""
    };
    // Written from a thread the sweep does not wait for: a stderr that blocks
    // must not keep a repeated signal deferred. Joined once the guard is
    // gone, so the lines keep their order.
    let announce = said_line(&format!(
        "{name}: clearing the stopped fetch's locks{waits}"
    ));
    let spawned = std::thread::Builder::new()
        .name("stranded-lock-sweep".into())
        .spawn({
            let announce = announce.clone();
            move || crate::cli::ctx::say(announce)
        });
    signal_in_sweep_for_test();
    let (removed, failures) =
        clear_fetch_locks(&git_dir, since, context.effects, std::time::Instant::now);
    drop(reading);
    match spawned {
        Ok(handle) => drop(handle.join()), // a panic there: the panic hook already reported it
        // No thread: the line is said now that repeats are no longer held.
        Err(_) => crate::cli::ctx::say(announce),
    }
    if removed > 0 {
        context.say(&format!(
            "{name}: removed {removed} lock(s) the stopped fetch left"
        ));
    }
    for failure in &failures {
        warn(format!("{name}: a lock stays: {failure}"));
    }
    if !failures.is_empty() {
        hint();
    }
    fetched.map(|_| ())
}

/// The test seam `GREENLIFT_TEST_SIGNAL_IN_LOCK_SWEEP` (`INT` or `TERM`):
/// sends this process that signal as the sweep starts, and gives the handler
/// 200 ms to record it, so a test lands a repeat signal inside the sweep.
fn signal_in_sweep_for_test() {
    let flag = match std::env::var("GREENLIFT_TEST_SIGNAL_IN_LOCK_SWEEP").as_deref() {
        Ok("INT") => "-INT",
        Ok("TERM") => "-TERM",
        _ => return,
    };
    let sent = std::process::Command::new("kill")
        .arg(flag)
        .arg(std::process::id().to_string())
        .status()
        .is_ok_and(|status| status.success());
    if !sent {
        crate::cli::ctx::say("greenlift: the test signal could not be sent");
        return;
    }
    std::thread::sleep(Duration::from_millis(200));
}

/// The common git directory of the checkout at `dir`, where refs live for
/// every worktree.
fn common_git_dir(dir: &std::path::Path) -> Result<PathBuf, String> {
    let out = RealProbes.run(
        "git",
        &["rev-parse", "--git-common-dir"],
        dir,
        Duration::from_secs(20),
    )?;
    if out.code == 0 {
        Ok(dir.join(out.stdout.trim()))
    } else {
        Err(format!(
            "git rev-parse exit {}: {}",
            out.code,
            out.stderr.trim()
        ))
    }
}

/// Removes the `*.lock` files a fetch takes (under `refs/remotes/origin`,
/// `refs/tags` and `reftable`, `shallow.lock`, and, when `effects` is `Write`,
/// so the fetch pruned, `packed-refs.lock` and `packed-refs.new`) that were
/// modified since `since`: how many went, and why each that stays does. `now`
/// is the clock both [`SWEEP_WALL`]s read.
fn clear_fetch_locks(
    git_dir: &std::path::Path,
    since: std::time::SystemTime,
    effects: Effects,
    mut now: impl FnMut() -> std::time::Instant,
) -> (usize, Vec<String>) {
    let mut pending = vec![
        git_dir.join("refs/remotes/origin"),
        git_dir.join("refs/tags"),
        git_dir.join("reftable"),
    ];
    let mut files = vec![git_dir.join("shallow.lock")];
    match effects {
        Effects::Write => files.extend([
            git_dir.join("packed-refs.lock"),
            git_dir.join("packed-refs.new"),
        ]),
        Effects::DryRun => {}
    }
    let mut failures = Vec::new();
    let deadline = now() + SWEEP_WALL;
    let mut searched_out = false;
    'search: while let Some(directory) = pending.pop() {
        // Checked before each directory too: empty or unreadable ones never
        // reach the entry loop's check.
        if now() >= deadline {
            searched_out = true;
            break;
        }
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                failures.push(format!("{}: {error}", directory.display()));
                continue;
            }
        };
        for entry in entries {
            if now() >= deadline {
                searched_out = true;
                break 'search;
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    failures.push(format!("{}: {error}", directory.display()));
                    continue;
                }
            };
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => pending.push(path),
                Ok(_) => {
                    if path.extension().is_some_and(|e| e == "lock") {
                        files.push(path);
                    }
                }
                Err(error) => failures.push(format!("{}: {error}", path.display())),
            }
        }
    }
    if searched_out {
        failures.push("the search for locks ran out of time".to_string());
    }
    let deadline = now() + SWEEP_WALL;
    let mut removed = 0;
    for file in files {
        if now() >= deadline {
            failures.push("the removal of locks ran out of time".to_string());
            break;
        }
        let fresh = match std::fs::symlink_metadata(&file).and_then(|meta| meta.modified()) {
            Ok(modified) => modified >= since,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                failures.push(format!("{}: {error}", file.display()));
                continue;
            }
        };
        if !fresh {
            continue;
        }
        match std::fs::remove_file(&file) {
            Ok(()) => removed += 1,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => failures.push(format!("{}: {error}", file.display())),
        }
    }
    (removed, failures)
}

fn board(context: &Context, selected: &Selected) -> Result<Vec<BoardBranch>, ReadError<'static>> {
    let name = &selected.name;
    context.say(&format!("{name}: fetching origin"));
    let fetch = ("git", fetch_args(context.effects));
    fetch_board(context, selected, fetch, FETCH_WALL).map_err(ReadError::Fetch)?;
    context.say(&format!("{name}: reading the board"));
    run_board(&selected.dir, BOARD_WALL).map_err(ReadError::Board)
}

/// Whether a branch's ticket has a live claim; `None` when that cannot be
/// read, the store's error then said once per message in `said`.
fn live_claim(
    store: &Store,
    selected: &Selected,
    branch: &str,
    said: &RefCell<BTreeSet<String>>,
) -> Option<bool> {
    let Some((slug, id)) = probe::ticket_of(branch) else {
        return Some(false);
    };
    if selected.unread.contains(slug) {
        return None;
    }
    if !selected.slugs.contains(slug) {
        return Some(false);
    }
    let key = ClaimKey {
        repo_key: selected.repo_key.clone(),
        slug: slug.to_string(),
    };
    match store.held_ids(&key, now_unix()) {
        Ok(held) => Some(held.contains(id)),
        Err(error) => {
            let message = error.to_string();
            if said.borrow_mut().insert(message.clone()) {
                crate::cli::ctx::say(said_line(&format!("{}: {message}", selected.name)));
            }
            None
        }
    }
}

/// How long one row read on the shared primary may take.
const ROW_DEADLINE: Duration = Duration::from_secs(5);

/// The shared primary, for rule 5 of the takeover (ADR-0122): `None` under a
/// local state.
struct Primary {
    state: Arc<dyn SharedState>,
    node: String,
    /// The repository's key there; `None` when it could not be read.
    repo_key: Option<String>,
}

/// Whether a `prog/` branch is another holder's (ADR-0122, rule 5): its
/// launch session was fenced on this node, or the row on a shared primary
/// names another node's session. The stranded pass then treats it as claimed
/// and pushes nothing; it is asked after the drive released the claim.
struct FleetHold<'a> {
    /// `Err` when the shared state could not be opened: every `prog/` branch
    /// is unknown.
    primary: Result<Option<Primary>, String>,
    state_dir: PathBuf,
    /// What stderr calls the repository.
    name: String,
    repo_key: String,
    seen: RefCell<BTreeMap<String, Option<bool>>>,
    /// The launch records of each programme, read once: there are thousands
    /// of files, and a repository can hold as many branches. `None` when they
    /// could not be read.
    launches: RefCell<BTreeMap<String, Option<ProgrammeLaunches>>>,
    /// [`Context::said`].
    said: &'a RefCell<BTreeSet<String>>,
}

impl<'a> FleetHold<'a> {
    fn open(context: &'a Context, selected: &Selected) -> Self {
        let primary = crate::cli::ctx::shared_state()
            .and_then(|state| {
                if state.selection() == Selection::Local {
                    return Ok(None);
                }
                let node = super::super::hold::node_name(&*state)?;
                let repo_key = shared_repo_key_at(&Gate::new(1), &selected.dir)
                    .ok()
                    .flatten();
                Ok(Some(Primary {
                    state,
                    node,
                    repo_key,
                }))
            })
            .map_err(|error| error.to_string());
        if let Err(why) = &primary {
            context.say(&format!(
                "{}: shared state unread ({why}): its prog/ branches wait for a later pass",
                selected.name
            ));
        }
        Self {
            primary,
            state_dir: context.state_dir.clone(),
            name: selected.name.clone(),
            repo_key: selected.repo_key.clone(),
            seen: RefCell::new(BTreeMap::new()),
            launches: RefCell::new(BTreeMap::new()),
            said: &context.said,
        }
    }

    /// Says a skipped-record or fence-marker line once a pass, whatever
    /// `--quiet` says, as the pass's other causes. Lines are told apart before
    /// they are escaped, so two names that print alike are both said.
    fn say_once(&self, line: String) {
        let mut said = self.said.borrow_mut();
        if !said.contains(&line) {
            crate::cli::ctx::say(said_line(&line));
            said.insert(line);
        }
    }

    /// Whether the machine may share its rows with a peer: then no `prog/`
    /// branch is rebased.
    fn shared_primary(&self) -> bool {
        !matches!(self.primary, Ok(None))
    }

    /// `Some(true)` when the branch is another holder's, `None` when that
    /// cannot be read.
    fn holds(&self, branch: &str) -> Option<bool> {
        let Some((slug, id)) = probe::ticket_of(branch) else {
            return Some(false);
        };
        if let Some(seen) = self.seen.borrow().get(branch) {
            return *seen;
        }
        let held = match self.fenced_here(slug, id) {
            Some(false) => match &self.primary {
                Ok(None) => Some(false),
                Err(_) => None,
                Ok(Some(primary)) => taken_elsewhere(primary, slug, id),
            },
            fenced => fenced,
        };
        self.seen.borrow_mut().insert(branch.to_string(), held);
        held
    }

    /// Whether the latest launch of ticket `id` on this node is a session its
    /// drive fenced (its `fenced-<session>` marker): a later launch here works
    /// the branch again. `None` when that cannot be read. Each record skipped
    /// and a marker that cannot be read are said.
    fn fenced_here(&self, slug: &str, id: &str) -> Option<bool> {
        let mut read = self.launches.borrow_mut();
        let launches = read
            .entry(slug.to_string())
            .or_insert_with(|| {
                let dir = record::launches_dir(&self.state_dir);
                record::read_programme(&dir, &self.repo_key, slug)
                    .inspect(|launches| {
                        for entry in &launches.skipped {
                            self.say_once(format!(
                                "skipped launch record {entry}; \
                                 a ticket with no readable record waits"
                            ));
                        }
                    })
                    .inspect_err(|error| {
                        crate::cli::ctx::say(said_line(&format!(
                            "{}: launch records of {slug}: {error}",
                            self.name
                        )));
                    })
                    .ok()
            })
            .as_ref()?;
        let Some(latest) = launches
            .records
            .iter()
            .rev()
            .find(|launch| launch.ticket == id)
        else {
            // An unreadable record may be this ticket's latest launch.
            return launches.skipped.is_empty().then_some(false);
        };
        let marker = programme_dir(&self.state_dir, &self.repo_key, slug)
            .join(format!("fenced-{}", latest.session));
        match std::fs::symlink_metadata(&marker) {
            Ok(_) => Some(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(false),
            Err(error) => {
                self.say_once(format!(
                    "fence marker not read: {}: {error}; \
                     its ticket branch waits",
                    marker.display()
                ));
                None
            }
        }
    }
}

/// Whether the ticket's row names another node's session; `None` when the
/// row cannot be read.
fn taken_elsewhere(primary: &Primary, slug: &str, id: &str) -> Option<bool> {
    let ticket = SharedTicket {
        repo_key: primary.repo_key.clone()?,
        slug: slug.to_string(),
        id: id.to_string(),
    };
    let node = primary.node.clone();
    let read = within(&primary.state, ROW_DEADLINE, move |state| {
        tick::read_row(state, &ticket)
    });
    match read {
        Ok(Ok(Shared::Shared(row))) => {
            Some(row.is_some_and(|row| tick::launched_elsewhere(&row, &node).is_some()))
        }
        Ok(Ok(Shared::NodeDecides)) => Some(false),
        Ok(Err(_)) | Err(_) => None,
    }
}

/// Appends one event; what the log refused.
fn append(context: &Context, event: &serde_json::Value) -> Result<(), String> {
    orchestrator::append_json(&context.state_dir, event).map_err(|cause| {
        format!(
            "could not append to {}: {cause}",
            orchestrator::events_path(&context.state_dir).display()
        )
    })
}

fn rfc3339(at: i64) -> String {
    chrono::DateTime::from_timestamp(at, 0)
        .unwrap_or_default()
        .to_rfc3339()
}

/// The event line, with what the hold page pastes: the worktree of
/// uncommitted files, else the pull request.
fn event_of(line: &Line, branch: Option<&Branch>) -> serde_json::Value {
    let mut event = json!(line);
    event["at"] = rfc3339(line.at).into();
    if let Some(branch) = branch.filter(|_| line.kind == Event::Held) {
        if branch.class == Class::Held(HoldReason::Uncommitted) {
            if let Some(path) = &branch.worktree {
                event["path"] = path.display().to_string().into();
            }
        } else if let Some((_, url)) = &branch.pr {
            event["url"] = url.clone().into();
        }
    }
    event
}

/// Stores the document with this repository's part replaced.
fn store(
    context: &Context,
    ledger: &Ledger,
    name: &str,
    repository: &Repository,
) -> Result<(), LedgerError> {
    let mut document = ledger.clone();
    document.repos.insert(name.to_string(), repository.clone());
    document.store(&context.ledger_path())
}

/// What to run to see the read that failed: the tool itself when the error
/// names one, rather than this pass again.
fn read_again(context: &Context, selected: &Selected, error: &ReadError<'_>) -> String {
    let dir = shell_quote(&selected.dir.display().to_string());
    match error {
        ReadError::Fetch(_) => {
            format!("git -C {dir} {}", fetch_args(context.effects).join(" "))
        }
        ReadError::Forge(error) if error.operation().is_some_and(Operation::is_gh) => {
            format!("(cd {dir} && gh pr list --state all --limit 5)")
        }
        ReadError::Board(_) => {
            format!("(cd {dir} && GREENBELAY_PLAN_ROOT={dir} greenbelay board --since 14d --json)")
        }
        ReadError::Probe(_) | ReadError::Forge(_) => context.dry_run_again(&selected.name),
    }
}

/// The `greengate ci wait` of `branch`'s pull request, when one of its causes
/// is that command's.
fn ci_wait_again(
    selected: &Selected,
    branch: Option<&Branch>,
    causes: &[ForgeError],
) -> Option<String> {
    let (number, _) = branch?.pr.as_ref()?;
    causes
        .iter()
        .any(|cause| cause.operation() == Some(Operation::CiWait))
        .then(|| {
            format!(
                "(cd {} && greengate ci wait --pr {number} --wait 0)",
                shell_quote(&selected.dir.display().to_string())
            )
        })
}

/// The command a cause names of its own: the pull request a `merge-after:`
/// looked up on GitHub.
fn looked_up(cause: &ForgeError) -> Option<String> {
    match cause {
        ForgeError::MergeAfter {
            repo,
            number,
            cause,
            ..
        } => (cause.operation() == Some(Operation::GhPrView)).then(|| {
            format!(
                "gh pr view {number} --repo {} --json state",
                shell_quote(repo)
            )
        }),
        ForgeError::Interrupted
        | ForgeError::Remote { .. }
        | ForgeError::Run { .. }
        | ForgeError::Response { .. }
        | ForgeError::Cut { .. }
        | ForgeError::Repository { .. } => None,
    }
}

/// A branch's cause, before [`said_line`] heads and escapes it.
fn cause_line(repo: &str, branch: &str, cause: &ForgeError) -> String {
    format!("{repo} {branch}: {cause}")
}

/// Says one branch's causes on stderr, whatever `--quiet` says, each distinct
/// line once. `ci_wait` is the `next:` to put under a `ci wait` cause; `None`
/// when the branch's failure line carries it.
fn say_causes(selected: &Selected, name: &str, causes: &[ForgeError], mut ci_wait: Option<String>) {
    let mut said = BTreeSet::new();
    for cause in causes {
        let line = cause_line(&selected.name, name, cause);
        if !said.insert(line.clone()) {
            continue;
        }
        crate::cli::ctx::say(said_line(&line));
        let next = match cause.operation() {
            Some(Operation::CiWait) => ci_wait.take(),
            Some(
                Operation::GitConfig
                | Operation::GitRemote
                | Operation::GhPrList
                | Operation::GhPrView
                | Operation::GhPrCreate
                | Operation::GhRunList
                | Operation::GhRunRerun
                | Operation::ForgejoPullList
                | Operation::ForgejoPull
                | Operation::ForgejoPullCreate,
            )
            | None => looked_up(cause),
        };
        if let Some(next) = next {
            crate::cli::ctx::say(next_line(&next));
        }
    }
}

/// What the probe could not read, by branch.
type Causes = BTreeMap<String, Vec<ForgeError>>;

fn by_branch(causes: Vec<(String, ForgeError)>) -> Causes {
    let mut found = Causes::new();
    for (branch, cause) in causes {
        found.entry(branch).or_default().push(cause);
    }
    found
}

/// Says the causes of the branches no row speaks of.
fn say_rest(selected: &Selected, probed: &BTreeMap<String, Branch>, causes: Causes) {
    for (name, causes) in causes {
        let ci_wait = ci_wait_again(selected, probed.get(&name), &causes);
        say_causes(selected, &name, &causes, ci_wait);
    }
}

fn keyed(branches: &[Branch]) -> BTreeMap<String, Branch> {
    branches
        .iter()
        .map(|branch| (branch.name.clone(), branch.clone()))
        .collect()
}

/// Counts a repository the pass could not read; the third in a row is an
/// event.
fn unread(
    context: &Context,
    selected: &Selected,
    error: &ReadError<'_>,
    ledger: &Ledger,
    repository: &mut Repository,
) -> Done {
    let name = selected.name.as_str();
    let next = read_again(context, selected, error);
    let reason = error.to_string();
    say_failure(name, None, &reason, &next);
    let mut done = Done {
        failed: true,
        unread: true,
        ..Done::default()
    };
    if context.effects == Effects::DryRun {
        return done;
    }
    if repository.pass_failed() {
        let event = json!({"at": rfc3339(now_unix()), "kind": "stranded_unread",
            "repo": name, "reason": reason});
        if let Err(why) = append(context, &event) {
            say_failure(name, None, &why, &next);
            repository.page_lost();
        }
    }
    if let Err(error) = store(context, ledger, name, repository) {
        say_failure(name, None, &error.to_string(), &next);
        done.ledger_lost = true;
    }
    done
}

fn row_of(repo: &str, branch: &Branch, class: Class, outcome: Outcome) -> Row {
    Row {
        repo: repo.to_string(),
        branch: branch.name.clone(),
        pr: branch.pr.as_ref().map(|(number, _)| *number),
        url: branch.pr.as_ref().map(|(_, url)| url.clone()),
        head: branch.head.clone(),
        owner: branch.owner_id.clone(),
        class,
        outcome,
    }
}

/// The command that shows a failed branch.
fn look_at(selected: &Selected, branch: &Branch) -> String {
    match (&branch.pr, &branch.worktree) {
        (Some((_, url)), _) if url.starts_with("https://github.com/") => {
            format!("gh pr view {}", shell_quote(url))
        }
        (Some((_, url)), _) => url.clone(),
        (None, worktree) => {
            let dir = worktree.as_ref().unwrap_or(&selected.dir);
            format!(
                "git -C {} log --oneline -5 {}",
                shell_quote(&dir.display().to_string()),
                shell_quote(&branch.name)
            )
        }
    }
}

pub(super) fn pass(context: &Context, selected: &Selected, ledger: &mut Ledger) -> Done {
    let name = selected.name.as_str();
    let mut repository = ledger.repos.get(name).cloned().unwrap_or_default();
    let done = run(context, selected, ledger, &mut repository);
    if context.effects == Effects::Write {
        ledger.repos.insert(name.to_string(), repository);
    }
    done
}

fn run(
    context: &Context,
    selected: &Selected,
    ledger: &Ledger,
    repository: &mut Repository,
) -> Done {
    let name = selected.name.as_str();
    let store_of_claims = Store::in_state_dir(&context.state_dir);
    let fleet = FleetHold::open(context, selected);
    let claims_said = RefCell::new(BTreeSet::new());
    // A branch another holder has counts as claimed.
    let claim = |branch: &str| match fleet.holds(branch) {
        Some(false) => live_claim(&store_of_claims, selected, branch, &claims_said),
        held => held,
    };
    let netrc = context.home.join(".netrc");
    let probed: Result<Probed, ReadError<'_>> = board(context, selected).and_then(|board| {
        let review_dir = context
            .home
            .join(".claude/greenbelay/implementation-review/by-tree");
        let record = |session: &str| {
            probe::session_record(&context.state_dir, session, greenlift_core::procs::alive)
        };
        let gate = Gate::for_open_files();
        let root = selected.dir.parent().unwrap_or(&selected.dir);
        let cause_closed = |cause: &TicketRef| ticket_closed(&gate, root, cause).ok();
        let pulls_dir = orchestrator::dir(&context.state_dir).join("stranded-pulls");
        let say = |notice: probe::Notice<'_>| match notice {
            probe::Notice::ReadingPulls => {
                context.say(&format!("{}: reading pull requests", selected.name));
            }
            // Said whatever `--quiet` says.
            probe::Notice::PullsCache(note) => {
                for line in pulls_note_lines(&selected.name, note) {
                    crate::cli::ctx::say(line);
                }
            }
        };
        let inputs = probe::Inputs {
            repo_dir: &selected.dir,
            board: &board,
            live_claim: &claim,
            cause_closed: &cause_closed,
            record: &record,
            ledger: repository,
            review_dir: &review_dir,
            netrc: &netrc,
            pulls_dir: &pulls_dir,
            say: &say,
            now: now_unix(),
        };
        probe::probe(&RealProbes, &inputs).map_err(ReadError::Probe)
    });
    // A read a signal or the stop file cut short is no failure of the
    // repository.
    if context.should_stop() {
        return Done::default();
    }
    let probed = match probed {
        Ok(probed) => probed,
        Err(error) => return unread(context, selected, &error, ledger, repository),
    };
    if let Some(error) = &probed.forge_error {
        let error = ReadError::Forge(error);
        let mut done = unread(context, selected, &error, ledger, repository);
        done.rows = probed
            .branches
            .iter()
            .map(|branch| row_of(name, branch, branch.class.clone(), Outcome::Nothing))
            .collect();
        return done;
    }
    if context.effects == Effects::Write {
        repository.pass_succeeded(now_unix());
    }
    steps(
        context,
        selected,
        ledger,
        repository,
        probed,
        &claim,
        fleet.shared_primary(),
    )
}

/// A step that failed, else a fact no probe could read.
fn failure_of(row: &pass::Row, branch: &Branch) -> Option<String> {
    match (&row.outcome, &row.class) {
        (Outcome::Failed(why) | Outcome::Unsafe(why), _) => Some(why.clone()),
        // A rebase conflict or a refused merge, not a class that asks.
        (Outcome::NeedsSession(why), _) if branch.class.step().acts() => Some(why.clone()),
        (
            Outcome::Nothing
            | Outcome::Done
            | Outcome::WouldDo
            | Outcome::Deferred
            | Outcome::Finishing(_)
            | Outcome::Queued(_)
            | Outcome::Refused(_)
            | Outcome::NeedsSession(_),
            class,
        ) => matches!(class, Class::Unknown(_)).then(|| row.class.reason()),
    }
}

/// Where the `ci wait` retry command goes: under its cause, or as the `next:`
/// of the failure. Only a failure to read the checks is shown by `ci wait`.
fn place_retry(
    failure: Option<&str>,
    class: &Class,
    retry: Option<String>,
) -> (Option<String>, Option<String>) {
    if failure.is_some() && matches!(class, Class::Unknown(Fact::Checks)) {
        (None, retry)
    } else {
        (retry, None)
    }
}

/// Says each row's causes and failure, then the causes no row speaks of; the
/// rows to list, and whether one failed.
fn rows(
    selected: &Selected,
    judged: Vec<pass::Row>,
    probed: &BTreeMap<String, Branch>,
    mut causes: Causes,
) -> (Vec<Row>, bool) {
    let name = selected.name.as_str();
    let mut listed = Vec::new();
    let mut failed = false;
    for row in judged {
        let Some(branch) = probed.get(&row.branch) else {
            continue;
        };
        let failure = failure_of(&row, branch);
        let causes = causes.remove(&row.branch).unwrap_or_default();
        let retry = ci_wait_again(selected, Some(branch), &causes);
        let (under_cause, on_failure) = place_retry(failure.as_deref(), &row.class, retry);
        say_causes(selected, &row.branch, &causes, under_cause);
        if let Some(why) = failure {
            let next = on_failure.unwrap_or_else(|| look_at(selected, branch));
            say_failure(name, Some(&row.branch), &why, &next);
            failed = true;
        }
        listed.push(row_of(name, branch, row.class, row.outcome));
    }
    say_rest(selected, probed, causes);
    (listed, failed)
}

/// Runs the library's pass over the probed branches.
fn steps(
    context: &Context,
    selected: &Selected,
    ledger: &Ledger,
    repository: &mut Repository,
    found: Probed,
    claim: &dyn Fn(&str) -> Option<bool>,
    shared_primary: bool,
) -> Done {
    let name = selected.name.as_str();
    let dir = orchestrator::dir(&context.state_dir);
    let scratch = dir.join("stranded-scratch");
    // The very directory the drive gives `push_ended`.
    let markers: PathBuf = dir.join("push-failed");
    let netrc = context.home.join(".netrc");
    let turn_script = context.home.join(turn::DEFAULT_SCRIPT);
    let actor = Actor {
        runner: &Real,
        repo: name,
        repo_dir: &selected.dir,
        scratch: &scratch,
        marker_dir: &markers,
        netrc: &netrc,
        turn_script: &turn_script,
        live_claim: claim,
        now: now_unix(),
    };
    let watched = [context.state_dir.clone(), selected.dir.clone()];
    let options = Options {
        dry_run: context.effects == Effects::DryRun,
        rebase_allowed: disk_floor::check(
            &greenlift_core::disk::StatvfsProbe,
            &watched,
            context.floor,
        )
        .is_none(),
        shared_primary,
    };
    let causes = by_branch(found.causes);
    let branches = found.branches;
    let probed = keyed(&branches);
    let mut lost_events = Vec::new();
    let should_stop = || context.should_stop();
    let before_step = |branch: &str, step: greenlift_programme::programme::stranded::Step| {
        context.say(&format!("{name} {branch}: {}", step.words()));
    };
    let hooks = Hooks {
        should_stop: &should_stop,
        before_step: &before_step,
        persist: &mut |repository| store(context, ledger, name, repository),
        emit: &mut |line| {
            append(context, &event_of(line, probed.get(&line.branch))).inspect_err(|why| {
                lost_events.push((line.branch.clone(), why.clone()));
            })
        },
    };
    let report = pass::run(&actor, branches, repository, options, hooks);
    let mut done = Done::default();
    for (branch, why) in lost_events {
        let next = context.dry_run_again(name);
        say_failure(name, Some(&branch), &why, &next);
        done.failed = true;
    }
    let report = match report {
        Ok(report) => report,
        Err(error) => {
            say_rest(selected, &probed, causes);
            let next = context.dry_run_again(name);
            say_failure(name, None, &error.to_string(), &next);
            done.failed = true;
            done.ledger_lost = true;
            return done;
        }
    };
    if let Some(why) = &report.sweep_error {
        let next = format!(
            "git -C {} worktree list",
            shell_quote(&selected.dir.display().to_string())
        );
        say_failure(name, None, why, &next);
        done.failed = true;
    }
    for unread in &report.line_errors {
        let why = format!("the merge line cannot be read: {}", unread.why);
        say_failure(name, None, &why, &unread.next);
        done.failed = true;
    }
    let (listed, failed) = rows(selected, report.rows, &probed, causes);
    done.rows = listed;
    done.failed |= failed;
    done
}

/// The stderr lines of repository `name`'s pulls-cache note: a note can span
/// lines (a cache path, an error's cause), and each line keeps the head.
fn pulls_note_lines(name: &str, note: &str) -> Vec<String> {
    headed_lines(&format!("greenlift: stranded: {name}: "), &[note])
}

#[cfg(test)]
mod tests;
