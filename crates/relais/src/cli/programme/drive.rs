// holds-until: 2027-03-01 — the growth is t27's new module (2026-12-08); it splits with the programme command surface once the fleet-orchestrator tickets settle
//! `relais programme drive` and `relais programme tick` (fleet-orchestrator
//! t27): the programme skill's drive loop, run by relais itself.
//!
//! One pass of `drive` holds the programme's drive lock (a non-blocking
//! flock apart from the claim store's own lock, close-on-exec so a started
//! child never keeps it), reads the launches, claims and starts the ready
//! tickets detached, and starts one fresh model run per event. Every step
//! that already has a command (`launches`, `frontier`, `capacity`, `claim`,
//! `launch --detach`, `release`) runs as that command, through [`Relais`],
//! so the pass reads typed exit codes and JSON, not a model's prose. The
//! decisions live in [`greenlift_programme::programme::drive`].

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use greenlift_programme::programme::budget;
use greenlift_programme::programme::bumps::{Bumps, TicketRef};
use greenlift_programme::programme::claim;
use greenlift_programme::programme::drive::{
    self, Decision, Entry, Event, EventKind, HoldClass, LaunchRow, PastRun, RunSeen, RunState,
    Store,
};
use greenlift_programme::programme::heartbeat;
use greenlift_programme::programme::launch::record;
use greenlift_programme::programme::launch::{self as session, ClaudeCode, Launch, Launcher};
use greenlift_programme::programme::load::{self, RefHead, Source};
use greenlift_programme::programme::model::{MapDoc, MapStatus, Status};
use greenlift_programme::programme::reap::{self, give_back, push};
use greenlift_programme::programme::sweep_spawn::Cadence;
use greenlift_programme::programme::worktree_budget;
use greenlift_programme::programme::Effects;
use serde::Deserialize;
use serde_json::{json, Value};

use super::drift;
mod main_red;
use super::{
    claim_target_read, default_root, fetch_all, now_unix, print_stdout, programme_error,
    resolve_dir, CliError, CliOutcome, Fetch, Format, Loaded,
};
use greenlift_core::procs::interrupt::{self, Interrupt};
use greenlift_core::procs::LockFile;
pub(crate) use main_red::{GhMainCi, MainCi};

/// What `drive` was asked for.
#[derive(Clone, Copy)]
pub(crate) struct DriveArgs<'a> {
    pub(crate) slug: Option<&'a str>,
    pub(crate) root: Option<&'a Path>,
    pub(crate) dir: Option<&'a Path>,
    pub(crate) fetch: Fetch,
    pub(crate) dry_run: bool,
    pub(crate) format: Format,
}

/// Why a failed event run is the environment's, not the ticket's: it spends
/// no attempt and is retried after a backoff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EnvCause {
    Network,
    Disk,
}

impl EnvCause {
    /// The budget-events kind of the line that says it.
    fn kind(self) -> &'static str {
        match self {
            Self::Network => "network_down",
            Self::Disk => "disk_full",
        }
    }

    /// The failure cause the run lessons class as infrastructure.
    fn cause(self) -> Option<&'static str> {
        match self {
            Self::Network => None,
            Self::Disk => Some("disk_low"),
        }
    }

    fn reason(self) -> &'static str {
        match self {
            Self::Network => "an event run could not reach the API (connection refused); its attempts are not spent",
            Self::Disk => "an event run died of a full disk (ENOSPC); its attempts are not spent",
        }
    }

    fn said(self) -> &'static str {
        match self {
            Self::Network => "network down: event runs fail to connect",
            Self::Disk => "disk full: event runs fail to write",
        }
    }
}

/// One command's end: its exit status, stdout and stderr.
pub(crate) struct Ran {
    pub(crate) code: i32,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

/// One row of `programme frontier --json`, as far as a pass reads it.
#[derive(Deserialize)]
struct FrontierRow {
    id: String,
    #[serde(default)]
    due: Option<String>,
}

/// `programme capacity --json`, as far as a pass reads it.
#[derive(Deserialize)]
struct CapacityAnswer {
    free: usize,
    /// The slots a standing map leaves to waiting ticket maps; absent in a
    /// fake's answer.
    #[serde(default)]
    demand: usize,
    #[serde(default)]
    cushion: usize,
    #[serde(default)]
    yielded_to: Vec<String>,
}

/// Runs one of relais's own commands: the real one re-executes this
/// binary; a test stands a fake in.
pub(crate) trait Relais {
    fn run(&self, args: &[String]) -> std::io::Result<Ran>;

    /// One of the pass's read probes, ended at `wall` (t51): a probe that
    /// hangs fails its map's pass instead of holding the whole tick. A probe
    /// that reaches its wall is an `ErrorKind::TimedOut` error, which
    /// `Pass::ask` names; a fake answers as `run` does.
    fn probe(&self, args: &[String], _wall: Duration) -> std::io::Result<Ran> {
        self.run(args)
    }
}

/// How long one read probe of a pass (`launches`, `frontier`, `capacity`)
/// may run. agents-many-nodes' frontier takes 18 s at a load average of 840
/// (2026-12-20); on 0.112.0 it ran over 75 minutes and held the tick (t51).
/// Longer than reap's `LAUNCHES_WALL` (120 s): that probe is one of many
/// across every map of a reap, this one gates a whole map's pass.
const PROBE_WALL: Duration = Duration::from_secs(300);

/// Runs `command` to its end or to `wall`, whichever comes first; the
/// child's process group is killed at the wall (and after a normal exit,
/// harmless here: no probe leaves a child behind; a survivor holding a pipe
/// adds at most the 5 s drain grace). A timeout is an
/// `ErrorKind::TimedOut` error that carries the stderr the child wrote
/// before the kill, on one line.
fn run_bounded(command: Command, wall: Duration) -> std::io::Result<Ran> {
    use greenlift_core::procs::{run_with_timeout, Ended};
    // holds-until: `interrupt` exposes its flag as an `AtomicBool` to pass
    // as `cancel`; until then a signalled pass waits out its probe, at most
    // the wall. As before: `pass_command`'s own group never got the
    // terminal's SIGINT, and `output()` waited without any bound.
    let end = run_with_timeout(command, wall, None, None)
        .map_err(|error| std::io::Error::other(format!("probe {error}")))?;
    let code = match end.ended {
        Ended::Exited(code) => code,
        Ended::Signalled => -1,
        Ended::TimedOut => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                timed_out_text(wall, &end.stderr),
            ));
        }
        // No cancel flag is passed, so this end does not occur today.
        Ended::Cancelled => return Err(std::io::Error::other("probe cancelled")),
    };
    // A pipe cut short is said beside the stderr, so an unreadable answer
    // names its cause.
    let mut stderr = end.stderr;
    if let greenlift_core::procs::Captured::Partial { detail } = end.captured {
        stderr.push_str(&format!("\nrelais: output cut short: {detail}\n"));
    }
    Ok(Ran {
        code,
        stdout: end.stdout,
        stderr,
    })
}

/// `timed out after <n> s`, then the last three lines of `stderr` joined
/// with ` | ` and cut to their last 200 characters, so the `drive failed:`
/// line it ends up in stays one line.
fn timed_out_text(wall: Duration, stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let tail = lines[lines.len().saturating_sub(3)..].join(" | ");
    let skip = tail.chars().count().saturating_sub(200);
    let tail: String = tail.chars().skip(skip).collect();
    let secs = wall.as_secs();
    if tail.is_empty() {
        format!("timed out after {secs} s")
    } else {
        format!("timed out after {secs} s ({tail})")
    }
}

/// One of the pass's own relais commands. It carries the pass's proof of
/// itself, which `claim` and `launch` require on a map the tick drives.
fn pass_command(exe: &std::path::Path, args: &[String]) -> Command {
    let mut command = Command::new(exe);
    command
        .args(args)
        .env(greenlift_programme::programme::drive::PASS_ENV, "1")
        .stdin(std::process::Stdio::null());
    // Its own group: a Ctrl-C stops the pass between steps, never a
    // claim or a launch half way through.
    greenlift_core::procs::own_process_group(&mut command);
    command
}

/// The grant an event run carries: its own ticket, or none for a map-wide event.
fn event_grant(slug: &str, ticket: Option<&str>) -> Option<String> {
    ticket.map(|id| drive::grant_value(slug, id))
}

struct SelfExec;

impl Relais for SelfExec {
    fn run(&self, args: &[String]) -> std::io::Result<Ran> {
        let mut command = pass_command(&std::env::current_exe()?, args);
        let output = command.output()?;
        Ok(Ran {
            code: output.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }

    fn probe(&self, args: &[String], wall: Duration) -> std::io::Result<Ran> {
        run_bounded(pass_command(&std::env::current_exe()?, args), wall)
    }
}

/// The words of one pass, for the text and JSON the command prints.
#[derive(Default)]
struct Report {
    lines: Vec<String>,
    launched: usize,
    events: usize,
    held: usize,
    /// Steps that failed without ending the pass.
    failures: usize,
    skipped: Option<String>,
    /// Set when the map holds more than twice its `charter_tickets`: the
    /// pass starts nothing and says so.
    tripwire: Option<String>,
    /// The programme's state directory, once the pass knows it.
    own_dir: Option<PathBuf>,
    /// What the main-red guard held back and why.
    main_red: main_red::MainRedReport,
}

impl Report {
    fn say(&mut self, line: String) {
        self.lines.push(line);
    }

    fn summary(&self) -> String {
        match &self.skipped {
            Some(reason) => format!("idle: {reason}"),
            None if self.launched + self.events + self.held + self.failures == 0 => {
                match (&self.tripwire, self.main_red.idle_text()) {
                    (Some(line), _) => format!("idle: {line}"),
                    (None, Some(text)) => text,
                    (None, None) => {
                        format!("idle: nothing to start{}", self.main_red.pass_suffix())
                    }
                }
            }
            None => {
                let tripped = if self.tripwire.is_some() {
                    "; scope tripwire"
                } else {
                    ""
                };
                let held_back = self.main_red.pass_suffix();
                if self.failures > 0 {
                    format!(
                        "pass: {} launched, {} events, {} held, {} failed{tripped}{held_back}",
                        self.launched, self.events, self.held, self.failures
                    )
                } else {
                    format!(
                        "pass: {} launched, {} events, {} held{tripped}{held_back}",
                        self.launched, self.events, self.held
                    )
                }
            }
        }
    }
}

fn dir_text(dir: &Path) -> String {
    dir.to_string_lossy().into_owned()
}

/// Whether an event run's process still lives.
fn alive(entry: &Entry) -> bool {
    entry
        .pid
        .is_some_and(|pid| greenlift_core::procs::same_process(pid, entry.process_start.as_deref()))
}

/// Whether an event run may still be working: its process lives, or it has no
/// end on disk and its id is in a process's argv (its pid may be unwritten),
/// or it was recorded but not yet seen to spawn.
fn event_run_busy(entry: &Entry, runs_dir: &Path) -> bool {
    if alive(entry) {
        return true;
    }
    let ended = record::read_exit(&record::exit_path(runs_dir, &entry.session)).is_some()
        || std::fs::read(record::result_path(runs_dir, &entry.session))
            .is_ok_and(|bytes| !bytes.is_empty());
    !ended && (entry.state == RunState::Pending || record::session_in_argv(&entry.session))
}

/// What is known of an event run, from its process and its files.
fn run_seen(entry: &Entry, runs_dir: &Path) -> RunSeen {
    if alive(entry) {
        return RunSeen::Fine;
    }
    let exit_file = record::exit_path(runs_dir, &entry.session);
    let exit = record::read_exit(&exit_file);
    let result = std::fs::read(record::result_path(runs_dir, &entry.session))
        .ok()
        .filter(|bytes| !bytes.is_empty());
    if exit.is_none() && result.is_none() {
        // No end yet: running (its id is in a process's argv), never spawned
        // (a `pending` crash leftover), or killed before it wrote its end.
        if record::session_in_argv(&entry.session) {
            return RunSeen::Fine;
        }
        // It may have ended between the reads: look once more.
        let Some(late_exit) = record::read_exit(&exit_file) else {
            return match entry.state {
                RunState::Pending => RunSeen::NeverRan,
                RunState::Started => RunSeen::Failed,
            };
        };
        let late_result = std::fs::read(record::result_path(runs_dir, &entry.session)).ok();
        return if drive::run_failed(Some(late_exit), late_result.as_deref(), &entry.session) {
            RunSeen::Failed
        } else {
            RunSeen::Fine
        };
    }
    if drive::run_failed(exit.or(Some(0)), result.as_deref(), &entry.session) {
        RunSeen::Failed
    } else {
        RunSeen::Fine
    }
}

/// The pass's interrupt check, as a function the `gh` reader can hold.
fn interrupt_pending() -> bool {
    interrupt::pending().is_some()
}

/// Whether the main-red guard lifted a held wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WaitLift {
    Lifted,
    Standing,
}

/// The `waits` count of an event's next run: a rerun counts toward
/// `WAIT_RERUNS_MAX`, unless the main-red guard lifted the wait.
fn next_waits(waits: u32, decision: Decision, lift: WaitLift) -> u32 {
    waits + u32::from(decision == Decision::Rerun && lift == WaitLift::Standing)
}

/// The final answer of a finished event run, if it gave one.
fn finished_answer(entry: &Entry, runs_dir: &Path) -> Option<String> {
    if alive(entry) {
        return None;
    }
    let bytes = std::fs::read(record::result_path(runs_dir, &entry.session)).ok()?;
    session::read_result(&bytes, &entry.session).result
}

/// The class of the `HELD` line a finished event run answered, if it did (t45).
fn hold_class_of(entry: &Entry, runs_dir: &Path) -> Option<HoldClass> {
    drive::hold_class(&finished_answer(entry, runs_dir)?)
}

/// Whether `settle` keeps an event's entry: a drained key (dropping it would
/// write the same closing Handoff again), a drift hold (it lifts only on a
/// pause, f116), a key whose launch is still on record (its event would fire
/// again), a live run, or one under a week old.
fn retained(key: &str, entry: &Entry, listed: &BTreeSet<String>, now: i64) -> bool {
    entry.kind == EventKind::Drained
        || entry.drift_hold
        || listed.contains(key)
        || alive(entry)
        || now - entry.started_at < 7 * 24 * 3600
}

/// Whether a run left its end on disk: a parseable exit file or a non-empty
/// result.
fn run_ended(runs_dir: &Path, session: &str) -> bool {
    record::read_exit(&record::exit_path(runs_dir, session)).is_some()
        || std::fs::metadata(record::result_path(runs_dir, session))
            .is_ok_and(|meta| meta.len() > 0)
}

/// When `session`'s launch ended: its exit file's last write, which the
/// detaching shell makes once the session is over (f200's give-back delay).
fn ended_at(state_dir: &Path, session: &str) -> Option<i64> {
    let path = record::exit_path(&record::launches_dir(state_dir), session);
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    let since = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
    i64::try_from(since.as_secs()).ok()
}

/// What one pass knows while it runs.
struct Pass<'a> {
    gate: &'a greenlift_programme::programme::gitgate::Gate,
    /// The repository's name, as `claim` keys a plan's `ticket:` by.
    repo: String,
    slug: &'a str,
    dry_run: bool,
    relais: &'a dyn Relais,
    /// Whether a signal asked the pass to start nothing new.
    interrupted: &'a dyn Fn() -> bool,
    state_dir: PathBuf,
    own_dir: PathBuf,
    store_path: PathBuf,
    events: Store,
    pass_session: String,
    dir_arg: String,
    now: i64,
    open: BTreeSet<String>,
    /// Every open ticket's `# ` name, by id, for the pages.
    titles: BTreeMap<String, String>,
    closed: BTreeSet<String>,
    status: Option<MapStatus>,
    /// The map has a `## Goal anchor`: its folds write a drift line (f116).
    anchored: bool,
    /// Tickets whose session runs (or is unrecorded).
    running: BTreeSet<String>,
    /// Tickets left to an event: its run is under way, or its newest launch
    /// was already judged (relaunched, closed or held by that run).
    evented: BTreeSet<String>,
    /// Every launch session `launches` listed: their events stay on record.
    listed: BTreeSet<String>,
    /// The branch heads of open, not `held:` tickets (t46).
    parked: Vec<RefHead>,
    pending: Vec<Event>,
    ready: Vec<String>,
    /// Claims this pass holds that no session has taken over.
    unlaunched: BTreeSet<String>,
    /// The launch records that are over: session, ticket, launch time.
    over: Vec<(String, String, i64)>,
    /// Those of them that reported `DONE`.
    done: BTreeSet<String>,
    launched: usize,
    /// Set when the disk is under its floor: the pass starts nothing.
    disk_low: Option<greenlift_programme::programme::disk_floor::Low>,
    /// What the worktree budget (f200) reads of the disk and repository.
    disk: PassDisk,
    /// The open tickets with no session at work whose newest launch is over.
    ended: Vec<EndedSession>,
    /// The day's budget step and each open ticket's overrides (t28).
    budget: PassBudget,
    /// The main-red guard's wiring; `None` leaves the step out.
    main_red: Option<main_red::Guard<'a>>,
    report: &'a mut Report,
}

/// An open ticket whose newest launch is over, with no session at work.
#[derive(Debug, Clone, PartialEq, Eq)]
struct EndedSession {
    ticket: String,
    session: String,
    /// When it ended, unix seconds.
    at: i64,
}

/// The tickets whose dependencies a pass gives back (f200): their session
/// ended [`give_back::AFTER_SECS`] ago or more, and none runs again.
fn give_back_candidates(
    ended: &[EndedSession],
    running: &BTreeSet<String>,
    now: i64,
) -> BTreeSet<String> {
    ended
        .iter()
        .filter(|one| {
            now.saturating_sub(one.at) >= give_back::AFTER_SECS && !running.contains(&one.ticket)
        })
        .map(|one| one.ticket.clone())
        .collect()
}

/// What the worktree budget (f200) knows of one pass's disk.
#[derive(Debug, Clone, Default)]
struct PassDisk {
    /// The repository's claim key, shared by every map of it; `None` in a
    /// pass built without one (the budget is then off).
    repo_key: Option<String>,
    /// The main checkout of the map's repository.
    repo_dir: PathBuf,
    /// The tightest free space over the state dir and the repository;
    /// `None` when it could not be read (the budget is then off).
    free: Option<u64>,
    floor: u64,
}

/// What the budget brownout (t28) tells a pass.
#[derive(Debug, Clone, Default)]
struct PassBudget {
    /// UTC `YYYY-MM-DD`.
    day: String,
    step: budget::Step,
    /// Each open ticket's overrides, its own keys over the map's.
    tickets: std::collections::BTreeMap<String, budget::Resolved>,
    /// The map's own, for an event with no ticket.
    map: budget::Resolved,
    /// Budget-held tickets a later day starts again on their branch.
    relaunch: Vec<String>,
}

impl PassBudget {
    fn of(&self, ticket: Option<&str>) -> &budget::Resolved {
        ticket
            .and_then(|id| self.tickets.get(id))
            .unwrap_or(&self.map)
    }
}

fn command(parts: &[&str], tail: &[&str]) -> Vec<String> {
    parts
        .iter()
        .chain(tail)
        .map(|part| (*part).to_string())
        .collect()
}

/// Whether a retry of a dead-network run is free or counts as an attempt.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RetryCost {
    Free,
    Counted,
}

/// The attempt count, earlier runs and free network retries a run of the
/// event's key starts with, given the last run recorded for it.
fn next_attempt(
    previous: Option<&Entry>,
    decision: Decision,
    cost: RetryCost,
) -> (u32, Vec<PastRun>, u32) {
    match (previous, decision) {
        (None, _) => (1, Vec::new(), 0),
        (Some(entry), Decision::Retry) => {
            let mut earlier = entry.earlier.clone();
            earlier.push(PastRun {
                session: entry.session.clone(),
                started_at: entry.started_at,
                network: cost == RetryCost::Free,
            });
            if cost == RetryCost::Free {
                (entry.attempts, earlier, entry.network_retries + 1)
            } else {
                (entry.attempts + 1, earlier, entry.network_retries)
            }
        }
        (Some(entry), Decision::Rerun) => {
            let mut earlier = entry.earlier.clone();
            earlier.push(PastRun {
                session: entry.session.clone(),
                started_at: entry.started_at,
                network: false,
            });
            (1, earlier, 0)
        }
        (Some(entry), Decision::Run | Decision::Skip) => {
            (entry.attempts, entry.earlier.clone(), entry.network_retries)
        }
    }
}

/// What a command that did not exit 0 said first.
fn first_line(ran: &std::io::Result<Ran>) -> String {
    match ran {
        Ok(ran) => ran.stderr.lines().next().map_or_else(
            || format!("exit {} with no message", ran.code),
            str::to_string,
        ),
        Err(error) => error.to_string(),
    }
}

/// Why a pass starts nothing on this map, in the order the checks run: not
/// approved or standing, paused, or local work in the checkout.
fn skip_reason(
    map: &MapDoc,
    paused: Option<&greenlift_programme::programme::pause::Held>,
    source: &Source,
    slug: &str,
) -> Option<String> {
    if !matches!(
        map.status(),
        Some(MapStatus::Approved | MapStatus::Standing)
    ) {
        return Some(format!(
            "map is {} (the tick drives approved or standing maps; a hand drive runs the rest)",
            map.status_label()
        ));
    }
    if let Some(held) = paused {
        return Some(format!("paused: {}", held.line()));
    }
    if matches!(source, Source::WorkingTree) {
        return Some(format!(
            "local programme work in the checkout of {slug}: land or push it"
        ));
    }
    None
}

/// A map holding more than twice its `charter_tickets` ticket files.
struct Tripwire {
    tickets: usize,
    charter: u32,
}

impl Tripwire {
    /// `None` when the map has no charter or is within it. The count takes
    /// every ticket file, closed ones included.
    fn of(map: &MapDoc, tickets: usize) -> Option<Self> {
        let charter = map.charter_tickets?;
        let count = u64::try_from(tickets).unwrap_or(u64::MAX);
        (count > 2 * u64::from(charter)).then_some(Self { tickets, charter })
    }

    fn line(&self) -> String {
        format!(
            "scope tripwire: {} tickets > 2 x charter_tickets {}; raise it or pause",
            self.tickets, self.charter
        )
    }
}

/// Appends `scope_tripwire` to `events.jsonl` once per `(tickets,
/// charter_tickets)` pair, or drops the marker when the map is back under
/// its charter. The event goes first, then the marker (temp file and
/// rename): a crash between them repeats one event and loses none, and an
/// unreadable marker counts as unseen.
fn note_tripwire(
    state_dir: &Path,
    own_dir: &Path,
    slug: &str,
    tripwire: Option<&Tripwire>,
) -> std::io::Result<()> {
    let marker = own_dir.join("scope_tripwire");
    let Some(Tripwire { tickets, charter }) = tripwire else {
        return match std::fs::remove_file(&marker) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    };
    let key = format!("{tickets} {charter}");
    if std::fs::read_to_string(&marker).is_ok_and(|seen| seen.trim() == key) {
        return Ok(());
    }
    let line = json!({
        "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
        "kind": "scope_tripwire",
        "programme": slug,
        "tickets": tickets,
        "charter_tickets": charter,
    });
    greenlift_programme::programme::orchestrator::append_json(state_dir, &line)?;
    std::fs::create_dir_all(own_dir)?;
    let temp = own_dir.join("scope_tripwire.tmp");
    std::fs::write(&temp, format!("{key}\n"))?;
    std::fs::rename(&temp, &marker)
}

/// The drift read of a pass skipped for a pause, under the pass's lock; a
/// busy lock leaves it to the next pass.
fn read_drift_while_paused(
    state_dir: &Path,
    repo_key: &str,
    slug: &str,
    doc: &MapDoc,
    held: &greenlift_programme::programme::pause::Held,
) {
    let map = drift::MapState {
        slug,
        anchored: doc.goal_anchor.is_some(),
        until: Some(&held.until),
    };
    let say = |what: &str, path: &Path, error: std::io::Error| {
        eprintln!(
            "relais: {slug}: could not {what} {}: {error}",
            path.display()
        );
    };
    let own_dir = drive::programme_dir(state_dir, repo_key, slug);
    // A map never driven has no state yet, so no fold answer to read.
    if !own_dir.exists() {
        return;
    }
    let lock_path = drive::lock_path(state_dir, repo_key, slug);
    // A busy lock is another pass, which reads the answers itself.
    let _lock = match LockFile::try_acquire_private(&lock_path) {
        Ok(Some(lock)) => lock,
        Ok(None) => return,
        Err(error) => return say("lock", &lock_path, error),
    };
    let store_path = own_dir.join("events.json");
    let mut store = match Store::read(&store_path) {
        Ok(store) => store,
        Err(error) => return say("read", &store_path, error),
    };
    let read = drift::read(
        &mut store,
        &own_dir.join("runs"),
        map,
        &alive,
        &drift::Events(state_dir),
    );
    for line in read.lines.iter().chain(&read.warnings) {
        eprintln!("relais: {slug}: {line}");
    }
    if read.changed {
        if let Err(error) = store.write(&store_path) {
            say("write", &store_path, error);
        }
    }
}

/// The branch heads of the open tickets with no `held:` Handoff (f106): the
/// ones that may be stranded (t46).
fn parked_heads(
    heads: Vec<RefHead>,
    tickets: &BTreeMap<String, greenlift_programme::programme::model::Ticket>,
) -> Vec<RefHead> {
    heads
        .into_iter()
        .filter(|head| tickets.get(&head.ticket).is_some_and(parkable))
        .collect()
}

/// Whether a ticket may be stranded: open, with no `held:` Handoff.
fn parkable(ticket: &greenlift_programme::programme::model::Ticket) -> bool {
    ticket.status == Status::Open && ticket.handoff_held.is_none()
}

/// The ids whose branches the pass judges (t53): only a parkable ticket's.
fn parkable_ids(
    tickets: &BTreeMap<String, greenlift_programme::programme::model::Ticket>,
) -> BTreeSet<String> {
    tickets
        .iter()
        .filter(|(_, ticket)| parkable(ticket))
        .map(|(id, _)| id.clone())
        .collect()
}

/// The heads that may be stranded (t46), and the stranded keys on record that
/// a failed branch listing must not let `settle` prune: the next good pass
/// would make a second event for the same head. A listing that fails parks
/// nothing and says so on stderr; the pass goes on.
fn read_parked(
    gate: &greenlift_programme::programme::gitgate::Gate,
    slug: &str,
    loaded: &greenlift_programme::programme::load::Programme,
    events: &Store,
) -> (Vec<RefHead>, BTreeSet<String>) {
    match loaded.branch_heads(gate, &parkable_ids(&loaded.tickets)) {
        Ok(heads) => (parked_heads(heads, &loaded.tickets), BTreeSet::new()),
        Err(error) => {
            eprintln!("relais: {slug}: could not read the branches: {error}; stranded tickets skipped this pass");
            let kept = events
                .events
                .keys()
                .filter(|key| key.starts_with(drive::STRANDED_PREFIX))
                .cloned()
                .collect();
            (Vec::new(), kept)
        }
    }
}

/// One programme, one pass: the gate, then the steps in order. `report`
/// holds what the pass did even when it ends in an error.
// holds-until: 2027-03-01 — the pass setup splits from its steps once the fleet-orchestrator tickets settle
fn pass(
    gate: &greenlift_programme::programme::gitgate::Gate,
    slug: &str,
    dir: &Path,
    args: &DriveArgs<'_>,
    (relais, ci): (&dyn Relais, &dyn MainCi),
    disk: (&dyn greenlift_core::disk::DiskProbe, u64),
    report: &mut Report,
) -> Result<(), CliError> {
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    if let Some(stop) = greenlift_programme::programme::orchestrator::stopped(&state_dir) {
        report.skipped = Some(format!(
            "stopped ({}): run 'relais orchestrator start' to lift",
            stop.source.word()
        ));
        return Ok(());
    }
    let store = super::claim_store()?;
    let now = now_unix();
    let Loaded {
        state,
        dir: programme_dir,
        map,
        paused,
        source,
        ..
    } = claim_target_read(gate, slug, Some(dir), &store, now, args.fetch)?;
    let status = map.status();
    if let Some(reason) = skip_reason(&map, paused.as_ref(), &source, slug) {
        // A pause still reads fold answers: the fold's merge paused it (f116).
        if let (Some(held), false) = (paused.as_ref(), args.dry_run) {
            read_drift_while_paused(&state_dir, &state.key.repo_key, slug, &map, held);
        }
        report.skipped = Some(reason);
        return Ok(());
    }
    let lock_path = drive::lock_path(&state_dir, &state.key.repo_key, slug);
    if let Some(parent) = lock_path.parent() {
        std::fs::create_dir_all(parent).map_err(io_error)?;
    }
    let Some(_lock) = LockFile::try_acquire_private(&lock_path).map_err(io_error)? else {
        report.skipped = Some(format!("busy: another pass holds {}", lock_path.display()));
        return Ok(());
    };
    let own_dir = drive::programme_dir(&state_dir, &state.key.repo_key, slug);
    report.own_dir = Some(own_dir.clone());
    let store_path = own_dir.join("events.json");
    let events = Store::read(&store_path).map_err(io_error)?;
    let loaded = resolve_dir(gate, &programme_dir, Fetch::LastFetch)?
        .load(gate)
        .map_err(programme_error)?;
    let repo_dir = loaded.repo_dir.clone();
    let tripwire = Tripwire::of(&loaded.map, loaded.tickets.len());
    report.tripwire = tripwire.as_ref().map(Tripwire::line);
    if !args.dry_run {
        if let Err(error) = note_tripwire(&state_dir, &own_dir, slug, tripwire.as_ref()) {
            report.failures += 1;
            eprintln!("relais: {slug}: could not record scope_tripwire: {error}");
        }
    }
    let day = greenlift_programme::programme::orchestrator::today();
    let pass_budget = PassBudget {
        step: budget::current_step(&state_dir, &day, chrono::Utc::now()),
        day,
        tickets: ticket_overrides(slug, &loaded, &state.open),
        map: budget::Resolved::of(None, Some((&loaded.map.overrides, &map_file(slug)))),
        relaunch: Vec::new(),
    };
    let interrupted = interrupt_pending;
    let (probe, floor) = disk;
    let disk_low = greenlift_programme::programme::disk_floor::check(
        probe,
        &[state_dir.clone(), repo_dir.clone()],
        floor,
    );
    let free = greenlift_programme::programme::disk_floor::tightest(
        probe,
        &[state_dir.clone(), repo_dir.clone()],
    )
    .map(|(_, free)| free);
    let pass_disk = PassDisk {
        repo_key: Some(state.key.repo_key.clone()),
        repo_dir: repo_dir.clone(),
        free,
        floor,
    };
    let (parked, kept_stranded) = read_parked(gate, slug, &loaded, &events);
    let env = |name: &str| std::env::var(name).ok();
    let guard = main_red::Guard {
        ci,
        env: &env,
        // An unreadable machine.toml leaves the guard to its default; every
        // command that needs the file reports it.
        machine: super::super::ctx::load_machine()
            .ok()
            .and_then(|machine| machine.drive.main_red_guard),
        root: loaded.root.clone(),
        tickets: loaded
            .tickets
            .iter()
            .map(|(id, ticket)| {
                (
                    id.clone(),
                    main_red::GuardTicket {
                        repos: loaded.repos_of(ticket),
                        repairs_main: ticket.repairs_main,
                    },
                )
            })
            .collect(),
        reads: std::cell::RefCell::new(BTreeMap::new()),
    };
    let mut pass = Pass {
        gate,
        repo: state.repo.clone(),
        slug,
        dry_run: args.dry_run,
        relais,
        interrupted: &interrupted,
        state_dir,
        own_dir,
        store_path,
        events,
        pass_session: session::new_session_id().map_err(io_error)?,
        dir_arg: dir_text(&programme_dir),
        now,
        open: state.open.keys().cloned().collect(),
        titles: state.open.clone(),
        closed: state.closed.iter().cloned().collect(),
        status,
        anchored: loaded.map.goal_anchor.is_some(),
        running: BTreeSet::new(),
        evented: BTreeSet::new(),
        listed: kept_stranded,
        parked,
        pending: Vec::new(),
        ready: Vec::new(),
        unlaunched: BTreeSet::new(),
        over: Vec::new(),
        done: BTreeSet::new(),
        launched: 0,
        disk_low,
        disk: pass_disk,
        ended: Vec::new(),
        budget: pass_budget,
        main_red: Some(guard),
        report,
    };
    let ended = pass.steps(&repo_dir);
    pass.release_unlaunched();
    ended
}

impl Pass<'_> {
    fn steps(&mut self, repo_dir: &Path) -> Result<(), CliError> {
        self.promote_executed()?;
        self.read_drift()?;
        self.read_launches()?;
        self.push_ended_branches();
        self.read_stranded();
        self.reap_closed(repo_dir);
        self.measure_and_give_back(repo_dir);
        self.remove_lossless(repo_dir);
        if let Some(low) = self.disk_low.clone() {
            // Under the floor the pass starts nothing and runs no event
            // model run; its events stay for when space is back.
            let line = low.line();
            eprintln!("relais: {}: {line}", self.slug);
            self.report.skipped = Some(line);
            return Ok(());
        }
        self.read_frontier()?;
        self.guard_main_red();
        let waiting = self.events_waiting_for_a_run();
        let drift_held = drift::holding(&self.events);
        if !drift_held.is_empty() {
            for line in drift::held_lines(self.slug, &drift_held) {
                if !self.dry_run {
                    eprintln!("relais: {}: {line}", self.slug);
                }
                self.report.say(line);
            }
        } else if let Some(line) = &self.report.tripwire {
            eprintln!("relais: {}: {line}", self.slug);
        } else if waiting == 0 {
            self.start_ready()?;
        } else if !self.ready.is_empty() {
            self.report.say(format!(
                "held back launches: {waiting} ended/held ticket(s) wait for their event run"
            ));
        }
        self.add_drained();
        self.run_events(repo_dir)?;
        self.settle()
    }

    /// Reads each ended fold run's drift line once (f116). A live pass runs
    /// only on an unpaused map, so a `contradicts` read here holds the drive.
    fn read_drift(&mut self) -> Result<(), CliError> {
        if self.dry_run {
            return Ok(());
        }
        let map = drift::MapState {
            slug: self.slug,
            anchored: self.anchored,
            until: None,
        };
        let read = drift::read(
            &mut self.events,
            &self.own_dir.join("runs"),
            map,
            &alive,
            &drift::Events(&self.state_dir),
        );
        for line in &read.lines {
            eprintln!("relais: {}: {line}", self.slug);
            self.report.say(line.clone());
        }
        for warning in read.warnings {
            self.warn(warning);
        }
        if read.changed {
            self.events.write(&self.store_path).map_err(io_error)?;
        }
        Ok(())
    }

    /// A `pending` key whose run did execute and has ended (the pass died, or
    /// its write failed, after the spawn) is marked started, so it is judged,
    /// held and swept like any started run. Only an end on disk promotes: a
    /// run still working has no pid here, so a started key would read as
    /// ended and get its ticket held, and a failed process listing would
    /// turn a never-spawned key into a phantom run.
    fn promote_executed(&mut self) -> Result<(), CliError> {
        if self.dry_run {
            return Ok(());
        }
        let runs_dir = self.own_dir.join("runs");
        let mut promoted = false;
        for entry in self.events.events.values_mut() {
            if entry.state == RunState::Pending && run_ended(&runs_dir, &entry.session) {
                entry.state = RunState::Started;
                promoted = true;
            }
        }
        if promoted {
            self.events.write(&self.store_path).map_err(io_error)?;
        }
        Ok(())
    }

    /// Removes the worktrees of open tickets that no session or claim holds
    /// once removing them loses nothing (follow-ups f206).
    fn remove_lossless(&mut self, repo_dir: &Path) {
        let Some(repo_key) = self.disk.repo_key.clone() else {
            return;
        };
        let key = claim::ClaimKey {
            repo_key,
            slug: self.slug.to_string(),
        };
        let held = match claim::Store::in_state_dir(&self.state_dir).held_ids(&key, self.now) {
            Ok(held) => held,
            Err(error) => {
                self.warn(format!("lossless reap: claims unreadable: {error}"));
                return;
            }
        };
        let candidates: BTreeSet<String> = self
            .open
            .iter()
            .filter(|id| !self.running.contains(*id) && !held.contains(*id))
            .cloned()
            .collect();
        let ended: BTreeSet<String> = self
            .ended
            .iter()
            .map(|one| one.ticket.clone())
            .filter(|id| candidates.contains(id))
            .collect();
        // Fold runs make their own worktrees; with none alive they are over.
        let runs_dir = self.own_dir.join("runs");
        let events_idle = !self
            .events
            .events
            .values()
            .any(|entry| event_run_busy(entry, &runs_dir));
        let Some(sweep_dir) = reap::default_sweep_dir() else {
            return;
        };
        let effects = Effects::from_dry_run(self.dry_run);
        let keep_dir = self.state_dir.join("removed-files");
        let lock_dir = greenlift_programme::programme::orchestrator::dir(&self.state_dir);
        let projects = greenlift_core::paths::claude_projects_dir().ok();
        let running = self.running.clone();
        let state_dir = self.state_dir.clone();
        let done = reap::lossless::lossless(
            &reap::lossless::Request {
                repo_dir,
                slug: self.slug,
                candidates: &candidates,
                ended: &ended,
                events_idle,
                effects,
                interrupted: self.interrupted,
                sweep_dir: &sweep_dir,
                keep_dir: &keep_dir,
                lock_dir: &lock_dir,
                sweep_running: greenlift_programme::programme::sweep_spawn::alive(&self.state_dir),
                projects_dir: projects.as_deref(),
                now: self.now as f64,
                still_candidate: &|id| {
                    !running.contains(id)
                        && claim::Store::in_state_dir(&state_dir)
                            .held_ids(&key, now_unix())
                            .is_ok_and(|held| !held.contains(id))
                },
            },
            &reap::Real,
        );
        if let Some(note) = &done.note {
            if note.starts_with("UNKNOWN") {
                self.warn(format!("lossless reap: {note}"));
            } else {
                self.report.say(note.clone());
            }
        }
        for entry in &done.entries {
            for line in entry.lines() {
                self.report.say(line);
            }
            self.hold_dirty(entry);
            if matches!(entry.verdict, reap::Verdict::Removed(_)) && !self.dry_run {
                let line = serde_json::json!({
                    "kind": "worktree_removed",
                    "programme": self.slug,
                    "branch": entry.branch,
                    "path": entry.path.display().to_string(),
                    "at": self.now,
                });
                if let Err(error) = greenlift_programme::programme::orchestrator::append_json(
                    &self.state_dir,
                    &line,
                ) {
                    self.warn(format!("could not append worktree_removed: {error}"));
                }
            }
        }
        if !done.entries.is_empty() {
            self.report.say(format!("lossless {}", done.summary()));
        }
        if done.troubled() {
            self.report.failures += 1;
        }
    }

    /// f209: an ended launch left real edits in its worktree. The ticket is
    /// held (`ticket_held`, which the notifier pages) once per session, and
    /// the worktree stays.
    fn hold_dirty(&mut self, entry: &reap::Entry) {
        let reap::Verdict::Dirty(files) = entry.verdict else {
            return;
        };
        let prefix = format!("prog/{}/", self.slug);
        let Some(ticket) = entry.branch.strip_prefix(&prefix) else {
            return;
        };
        let Some(session) = self
            .ended
            .iter()
            .find(|one| one.ticket == ticket)
            .map(|one| one.session.clone())
        else {
            return;
        };
        let marker = self.own_dir.join("dirty-held").join(&session);
        if self.dry_run || marker.exists() {
            return;
        }
        let reason = format!(
            "HELD dirty worktree {}: {files} files",
            entry.path.display()
        );
        let line = json!({
            "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
            "kind": "ticket_held",
            "programme": self.slug,
            "ticket": ticket,
            "title": self.titles.get(ticket),
            "event": session,
            "reason": reason,
        });
        match greenlift_programme::programme::orchestrator::append_json(&self.state_dir, &line) {
            Ok(()) => {
                self.report.held += 1;
                self.report.say(format!("held {ticket}: {reason}"));
                let written = std::fs::create_dir_all(marker.parent().unwrap_or(&self.own_dir))
                    .and_then(|()| std::fs::write(&marker, &reason));
                if let Err(error) = written {
                    self.warn(format!("could not record the dirty hold: {error}"));
                }
            }
            // No marker: the next pass appends it again.
            Err(error) => self.warn(format!("could not append ticket_held: {error}")),
        }
    }

    /// Removes the worktrees of closed tickets with no session at work (t42).
    fn reap_closed(&mut self, repo_dir: &Path) {
        let reapable: BTreeSet<String> = self.closed.difference(&self.running).cloned().collect();
        if reapable.is_empty() {
            return;
        }
        if !self.dry_run {
            let markers = self.push_markers();
            for id in &reapable {
                push::clear_marker(&markers, self.slug, id);
            }
        }
        let effects = Effects::from_dry_run(self.dry_run);
        let reaped = super::reap::reap_step(
            repo_dir,
            self.slug,
            &reapable,
            effects,
            &self.state_dir,
            self.interrupted,
        );
        if let Some(note) = &reaped.note {
            self.warn(format!("reap: {note}"));
        }
        for entry in &reaped.entries {
            for line in entry.lines() {
                self.report.say(line);
            }
        }
        if !reaped.entries.is_empty() {
            let summary = reaped.summary();
            self.report.say(summary);
        }
        if reaped.troubled() {
            self.report.failures += 1;
        }
        self.record_footprints(&reaped.measures);
    }

    fn run(&self, parts: &[&str], tail: &[&str]) -> Result<Ran, CliError> {
        self.relais.run(&command(parts, tail)).map_err(io_error)
    }

    /// Records measured worktree sizes as the repository's footprint (f200);
    /// a dry run records nothing.
    fn record_footprints(&mut self, measures: &[worktree_budget::NewMeasure]) {
        if self.dry_run || measures.is_empty() {
            return;
        }
        let Some(repo_key) = self.disk.repo_key.as_deref() else {
            return;
        };
        if let Err(error) = worktree_budget::record(&self.state_dir, repo_key, measures, self.now) {
            self.warn(format!("could not record the worktree footprint: {error}"));
        }
    }

    /// f200: measures the worktree of each ticket whose session ended, once
    /// per session (so the first held tickets of a repository set its
    /// footprint), then gives back the dependency directories of the tickets
    /// whose session ended [`give_back::AFTER_SECS`] ago. Runs under the disk
    /// floor too: it is what frees the disk.
    fn measure_and_give_back(&mut self, repo_dir: &Path) {
        let Some(repo_key) = self.disk.repo_key.clone() else {
            return;
        };
        if self.ended.is_empty() {
            return;
        }
        // A store that cannot be read would read every session as unseen and
        // walk each worktree on every pass: measure nothing until it can.
        let store = match worktree_budget::Footprints::read_checked(&self.state_dir) {
            Ok(store) => Some(store),
            Err(error) => {
                self.warn(format!(
                    "worktree budget: {}: {error}; measuring nothing",
                    worktree_budget::path(&self.state_dir).display()
                ));
                None
            }
        };
        let unseen: BTreeMap<String, String> = self
            .ended
            .iter()
            .filter(|one| {
                let source = worktree_budget::MeasureSource::Session(one.session.clone());
                store
                    .as_ref()
                    .is_some_and(|store| !store.seen(&repo_key, &source.key()))
            })
            .map(|one| (one.ticket.clone(), one.session.clone()))
            .collect();
        if !unseen.is_empty() && !self.dry_run {
            let ids: BTreeSet<String> = unseen.keys().cloned().collect();
            match give_back::measure(&reap::Real, repo_dir, self.slug, &ids) {
                Ok(sizes) => {
                    let measures: Vec<worktree_budget::NewMeasure> = sizes
                        .into_iter()
                        .filter_map(|(id, bytes)| {
                            let session = unseen.get(&id)?.clone();
                            Some(worktree_budget::NewMeasure {
                                source: worktree_budget::MeasureSource::Session(session),
                                bytes,
                            })
                        })
                        .collect();
                    self.record_footprints(&measures);
                }
                Err(error) => self.warn(format!(
                    "could not measure the ended tickets' worktrees: {error}"
                )),
            }
        }
        let candidates = give_back_candidates(&self.ended, &self.running, self.now);
        if candidates.is_empty() {
            return;
        }
        let effects = Effects::from_dry_run(self.dry_run);
        let lock_dir = greenlift_programme::programme::orchestrator::dir(&self.state_dir);
        let done = give_back::give_back(
            &give_back::Request {
                repo_dir,
                slug: self.slug,
                candidates: &candidates,
                effects,
                interrupted: self.interrupted,
                lock_dir: &lock_dir,
                sweep_running: greenlift_programme::programme::sweep_spawn::alive(&self.state_dir),
            },
            &reap::Real,
        );
        if let Some(note) = &done.note {
            if note.starts_with("UNKNOWN") {
                self.warn(format!("give back: {note}"));
            } else {
                self.report.say(note.clone());
            }
        }
        for entry in &done.entries {
            if let Some(line) = entry.line(effects) {
                self.report.say(line);
            }
        }
        if done.troubled() {
            self.report.failures += 1;
        }
        self.record_footprints(&done.measures);
    }

    fn push_markers(&self) -> PathBuf {
        greenlift_programme::programme::orchestrator::dir(&self.state_dir).join("push-failed")
    }

    /// f208: a session that ended with no report cannot push for itself, so
    /// the pass pushes the branch of each open ticket whose launch ended and
    /// that has no session at work, before anything else reads the map. One
    /// attempt a pass bounds the gate time; a ticket the marker holds back,
    /// or with nothing to push, does not count against it.
    fn push_ended_branches(&mut self) {
        self.push_ended_with(&reap::Real, push::WALL);
    }

    fn push_ended_with(&mut self, runner: &dyn reap::Runner, wall: std::time::Duration) {
        if self.dry_run {
            return;
        }
        let tickets: BTreeSet<String> = self
            .ended
            .iter()
            .map(|one| one.ticket.clone())
            .filter(|ticket| !self.running.contains(ticket))
            .collect();
        let markers = self.push_markers();
        for ticket in tickets {
            if (self.interrupted)() {
                return;
            }
            let pushed = push::push_ended(
                runner,
                &self.disk.repo_dir,
                self.slug,
                &ticket,
                &markers,
                self.now,
                wall,
            );
            let at = greenlift_programme::programme::orchestrator::now_rfc3339();
            let (line, say) = match pushed {
                push::Pushed::Nothing => continue,
                push::Pushed::Pushed { head } => {
                    let short: String = head.chars().take(7).collect();
                    (
                        json!({"at": at, "kind": "pushed", "programme": self.slug,
                            "ticket": ticket, "head": head}),
                        format!("pushed {ticket} {short}"),
                    )
                }
                push::Pushed::Failed { head, reason } => {
                    let said = format!(
                        "held, push failed: {ticket}: {}",
                        push::first_line(&reason, 100)
                    );
                    eprintln!("relais: {}: {said}", self.slug);
                    (
                        json!({"at": at, "kind": "push_failed", "programme": self.slug,
                            "ticket": ticket, "head": head, "reason": reason}),
                        said,
                    )
                }
            };
            if let Err(error) =
                greenlift_programme::programme::orchestrator::append_json(&self.state_dir, &line)
            {
                self.warn(format!("could not append the push event: {error}"));
            }
            self.report.say(say);
            return;
        }
    }

    /// A step that failed without ending the pass: said on stdout with the
    /// pass's other lines, and on stderr.
    fn warn(&mut self, line: String) {
        eprintln!("relais: {}: {line}", self.slug);
        self.report.failures += 1;
        self.report.say(line);
    }

    /// Runs one of relais's own read commands and parses its JSON stdout; a
    /// non-zero exit or an unreadable answer is an error, never an empty list.
    fn ask<T: serde::de::DeserializeOwned>(
        &self,
        parts: &[&str],
        tail: &[&str],
    ) -> Result<T, CliError> {
        let what = parts.last().copied().unwrap_or("command");
        let ran = match self.relais.probe(&command(parts, tail), PROBE_WALL) {
            Ok(ran) => ran,
            Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
                return Err(io_error(format!(
                    "programme {what}: {error}; time it by hand: relais {}",
                    command(parts, tail).join(" ")
                )));
            }
            Err(error) => return Err(io_error(error)),
        };
        if ran.code != 0 {
            let line = ran.stderr.lines().next().unwrap_or("no message");
            return Err(io_error(format!(
                "programme {what} exited {}: {line}",
                ran.code
            )));
        }
        serde_json::from_str(ran.stdout.trim())
            .map_err(|error| io_error(format!("programme {what}: unreadable answer: {error}")))
    }

    /// Releases every claim this pass took that no session holds now. A claim
    /// the launch already released is left as it is.
    fn release_unlaunched(&mut self) {
        for id in std::mem::take(&mut self.unlaunched) {
            let session_id = self.pass_session.clone();
            self.release(&id, &session_id);
        }
    }

    fn release(&mut self, id: &str, session_id: &str) {
        let ran = self.relais.run(&command(
            &["programme", "release"],
            &[
                self.slug,
                id,
                "--dir",
                &self.dir_arg,
                "--session",
                session_id,
            ],
        ));
        if !matches!(&ran, Ok(ran) if ran.code == 0) {
            self.warn(format!("could not release {id}: {}", first_line(&ran)));
        }
    }

    /// What the launches are now: release what ended, make its events.
    fn read_launches(&mut self) -> Result<(), CliError> {
        let rows: Vec<LaunchRow> = self.ask(
            &["programme", "launches"],
            &[
                self.slug,
                "--dir",
                &self.dir_arg,
                "--json",
                "--no-fetch",
                "--driver",
                &self.pass_session,
            ],
        )?;
        for row in &rows {
            self.listed.insert(row.session.clone());
            if !row.over() {
                self.running.insert(row.ticket.clone());
                continue;
            }
            if self.events.events.contains_key(&row.session) {
                self.evented.insert(row.ticket.clone());
            }
            if row.claim_held && !self.dry_run {
                self.release(&row.ticket, &row.session);
            }
            self.over.push((
                row.session.clone(),
                row.ticket.clone(),
                row.launched_at.unwrap_or(self.now),
            ));
            if self.open.contains(&row.ticket) {
                let ended_at = ended_at(&self.state_dir, &row.session)
                    .unwrap_or_else(|| row.launched_at.unwrap_or(self.now));
                self.ended.push(EndedSession {
                    ticket: row.ticket.clone(),
                    session: row.session.clone(),
                    at: ended_at,
                });
            }
            if self.held_on_budget(row) {
                continue;
            }
            if let Some(event) = row.event(self.open.contains(&row.ticket)) {
                if event.kind == EventKind::Done {
                    self.done.insert(row.session.clone());
                }
                // An event whose run was started needs nothing more, and
                // must not keep the map from reading as drained.
                if self.decide(&event.key) == Decision::Skip {
                    self.say_given_up(&event.key);
                } else {
                    self.evented.insert(row.ticket.clone());
                    self.pending.push(event);
                }
            }
        }
        Ok(())
    }

    /// An open ticket parked in flight with nobody on it becomes one `ended`
    /// event per branch head (t46). Left out: a ticket with a session at
    /// work or a live claim (`running`), a launch whose event was made or is
    /// pending (`evented`), and a budget hold that starts again today. The
    /// head's key stays listed while the branch stands there, so its entry
    /// outlives the week and the same head never makes a second event.
    fn read_stranded(&mut self) {
        let parked = std::mem::take(&mut self.parked);
        let before = self.pending.len();
        for head in &parked {
            let key = drive::stranded_key(&head.ticket, &head.tip);
            self.listed.insert(key.clone());
            if self.running.contains(&head.ticket)
                || self.evented.contains(&head.ticket)
                || self.budget.relaunch.contains(&head.ticket)
            {
                continue;
            }
            let launched = self
                .over
                .iter()
                .filter(|(_, ticket, _)| *ticket == head.ticket)
                .map(|(_, _, at)| *at)
                .max();
            let Some(event) = drive::stranded_event(head, launched, self.now) else {
                continue;
            };
            // Whatever the answer, the ticket is the event's, not the frontier's.
            self.evented.insert(head.ticket.clone());
            if self.decide(&event.key) == Decision::Skip {
                self.say_given_up(&event.key);
            } else {
                self.pending.push(event);
            }
        }
        let made = self.pending.len() - before;
        if made > 0 {
            self.report
                .say(format!("stranded: {made} ticket(s) -> events"));
        }
    }

    /// What to do with the event of `key`, given the store and the runs.
    fn decide(&self, key: &str) -> Decision {
        let runs_dir = self.own_dir.join("runs");
        let entry = self.events.events.get(key);
        let decision = drive::decide(entry, &|entry| run_seen(entry, &runs_dir));
        match entry {
            Some(entry)
                if decision == Decision::Skip && run_seen(entry, &runs_dir) == RunSeen::Fine =>
            {
                match self.main_red_wait(entry) {
                    Some(main_red::RedState::Clear) => Decision::Rerun,
                    Some(main_red::RedState::Red) => Decision::Skip,
                    Some(main_red::RedState::Unread) | None
                        if drive::wait_due(entry, hold_class_of(entry, &runs_dir), self.now) =>
                    {
                        Decision::Rerun
                    }
                    Some(main_red::RedState::Unread) | None => decision,
                }
            }
            _ => decision,
        }
    }

    /// How the ticket's repositories read, when the entry's answer is
    /// `HELD wait: main red`; `None` for any other answer.
    fn main_red_wait(&self, entry: &Entry) -> Option<main_red::RedState> {
        let answer = finished_answer(entry, &self.own_dir.join("runs"))?;
        drive::waits_on_main_red(&answer).then(|| self.main_red_state(entry.ticket.as_deref()))
    }

    /// The ready tickets: not due later, not running, not left to an
    /// event. A ticket whose newest launch has an event is left to that
    /// event's run, which relaunches, closes or holds it: the pass never
    /// starts what it just saw end. A held ticket starts again when someone
    /// launches it by hand (a newer launch), or once its record is pruned.
    fn read_frontier(&mut self) -> Result<(), CliError> {
        let rows: Vec<FrontierRow> = self.ask(
            &["programme", "frontier"],
            &[&self.dir_arg, "--json", "--no-fetch"],
        )?;
        let today = chrono::Local::now().date_naive();
        // A run still at work (a relaunch it makes, say) also holds its ticket.
        let runs_dir = self.own_dir.join("runs");
        let under_way: Vec<String> = self
            .events
            .events
            .values()
            .filter(|entry| entry.state == RunState::Pending || alive(entry))
            .filter(|entry| run_seen(entry, &runs_dir) != RunSeen::NeverRan)
            .filter_map(|entry| entry.ticket.clone())
            .collect();
        self.evented.extend(under_way);
        for id in std::mem::take(&mut self.budget.relaunch) {
            if !self.evented.contains(&id) && !self.running.contains(&id) {
                self.ready.push(id);
            }
        }
        let queued = self.queued_ids();
        for row in rows {
            let due_later = match row.due.as_deref().map(parse_due) {
                Some(Ok(due)) => due > today,
                Some(Err(text)) => {
                    self.warn(format!("{}: unreadable due date {text:?}", row.id));
                    continue;
                }
                None => false,
            };
            if due_later
                || self.evented.contains(&row.id)
                || self.running.contains(&row.id)
                || self.ready.contains(&row.id)
            {
                continue;
            }
            self.ready.push(row.id);
        }
        // The bumped ready tickets first, in queue order; the rest keep theirs.
        let ready = std::mem::take(&mut self.ready);
        let (mut first, rest): (Vec<String>, Vec<String>) =
            ready.into_iter().partition(|id| queued.contains(id));
        first.sort_by_key(|id| queued.iter().position(|queued_id| queued_id == id));
        first.extend(rest);
        self.ready = first;
        Ok(())
    }

    fn queue_key(&self, id: &str) -> String {
        format!("{}:{}/{id}", self.repo, self.slug)
    }

    /// This map's bump queue, oldest first. An entry whose ticket is no
    /// longer open (closed, out of scope or gone) is dropped here and
    /// journalled; a dry run only skips it. A queue that cannot be read is
    /// said once and reads as empty.
    fn queued_ids(&mut self) -> Vec<String> {
        let bumps = Bumps::in_state_dir(&self.state_dir);
        let keys = match bumps.for_map(&self.repo, self.slug) {
            Ok(keys) => keys,
            Err(error) => {
                self.warn(format!("bump queue unread: {error}"));
                return Vec::new();
            }
        };
        for path in bumps.unreadable() {
            self.warn(format!(
                "{}: unreadable bump entry, skipped",
                path.display()
            ));
        }
        let mut live = Vec::new();
        for key in keys {
            if self.open.contains(&key.id) {
                live.push(key.id);
            } else if !self.dry_run {
                match bumps.remove(&key) {
                    Ok(Some(entry)) => self.journal_bump(
                        "ticket_unbumped",
                        &entry.ticket,
                        &[("by", "drive".into()), ("why", "closed".into())],
                    ),
                    Ok(None) => {}
                    Err(error) => self.warn(format!("could not drop {key}: {error}")),
                }
            }
        }
        live
    }

    /// One `events.jsonl` line about a bump.
    fn journal_bump(&mut self, kind: &str, ticket: &str, more: &[(&str, serde_json::Value)]) {
        let mut line = serde_json::json!({
            "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
            "kind": kind,
            "ticket": ticket,
        });
        if let Some(object) = line.as_object_mut() {
            for (field, content) in more {
                object.insert((*field).to_string(), content.clone());
            }
        }
        if let Err(error) =
            greenlift_programme::programme::orchestrator::append_json(&self.state_dir, &line)
        {
            self.warn(format!("could not record {kind}: {error}"));
        }
    }

    /// The bump phase (f205): the queued ready tickets start first, at the
    /// slots `capacity --bumped` frees, never over the worktree budget.
    fn start_bumped(&mut self) -> Result<(), CliError> {
        let queued = self.queued_ids();
        let bumped: Vec<String> = self
            .ready
            .iter()
            .filter(|id| queued.contains(id))
            .cloned()
            .collect();
        if bumped.is_empty() || (self.interrupted)() {
            return Ok(());
        }
        let budget = self.worktree_budget();
        let admissible = budget
            .as_ref()
            .map_or(bumped.len(), |budget| budget.allowed.min(bumped.len()));
        let answer: CapacityAnswer = self.ask(
            &["programme", "capacity"],
            &["--dir", &self.dir_arg, "--json", "--bumped"],
        )?;
        let take = answer.free.min(admissible);
        for id in bumped.iter().take(take) {
            if (self.interrupted)() {
                break;
            }
            let key = self.queue_key(id);
            if self.dry_run {
                self.report.say(format!("would launch {id} (bumped)"));
                self.report.launched += 1;
                self.ready.retain(|ready| ready != id);
                continue;
            }
            self.report.say(format!("starting bumped {key}"));
            let before = self.launched;
            self.start_one(id)?;
            if self.launched > before {
                self.settle_bump(id, answer.free, take);
            } else {
                self.journal_bump(
                    "ticket_bump_failed",
                    &key,
                    &[("reason", "claim or launch did not start it".into())],
                );
            }
            // Started or failed, it was tried: the normal phase does not retry it.
            self.ready.retain(|ready| ready != id);
        }
        Ok(())
    }

    /// A launched ticket that was queued leaves the queue and its launch is
    /// journalled with who bumped it and why. Any other ticket is a no-op.
    fn settle_bump(&mut self, id: &str, free: usize, take: usize) {
        let key = self.queue_key(id);
        let Ok(ticket) = TicketRef::parse(&key) else {
            return;
        };
        let removed = Bumps::in_state_dir(&self.state_dir).remove(&ticket);
        match removed {
            Ok(None) => {}
            Err(error) => self.warn(format!(
                "could not remove {key} from the bump queue: {error}"
            )),
            Ok(Some(entry)) => self.journal_bump(
                "ticket_bump_launched",
                &key,
                &[
                    ("by", entry.by.into()),
                    ("why", entry.why.into()),
                    ("free", free.into()),
                    ("take", take.into()),
                ],
            ),
        }
    }

    /// Capacity, then claim and start each ticket it allows.
    fn start_ready(&mut self) -> Result<(), CliError> {
        if self.ready.is_empty() || (self.interrupted)() {
            return Ok(());
        }
        self.start_bumped()?;
        if self.ready.is_empty() {
            // Only bumped tickets were ready: what is unclaimed is nothing.
            if self.launched > 0 && !self.dry_run {
                self.record_demand(0);
            }
            return Ok(());
        }
        let normal_from = self.launched;
        let budget = self.worktree_budget();
        // A map the budget holds back publishes only the demand it can run,
        // so standing maps do not yield slots to it (ADR-0017).
        let admissible = budget.as_ref().map_or(self.ready.len(), |budget| {
            budget.allowed.min(self.ready.len())
        });
        let count = admissible.to_string();
        let mut tail = vec!["--dir", &self.dir_arg, "--json"];
        if !self.dry_run {
            tail.extend(["--ready", &count]);
        }
        let answer: CapacityAnswer = self.ask(&["programme", "capacity"], &tail)?;
        let take = answer.free.min(admissible);
        self.note_budget(budget.as_ref(), take, answer.free);
        let launched_before = self.launched;
        let mut failure = None;
        for id in self.ready.clone().iter().take(take) {
            if (self.interrupted)() {
                break;
            }
            if self.dry_run {
                self.report.say(format!("would launch {id}"));
                self.report.launched += 1;
            } else {
                let before = self.launched;
                if let Err(error) = self.start_one(id) {
                    failure = Some(error);
                    break;
                }
                if self.launched > before {
                    self.settle_bump(id, answer.free, take);
                }
            }
        }
        if !self.dry_run {
            self.log_capacity(&answer, launched_before, budget.as_ref().map(|b| b.allowed));
        }
        if let Some(error) = failure {
            return Err(error);
        }
        if self.launched > 0 {
            // What is still unclaimed stops counting the launched as demand.
            self.record_demand(admissible.saturating_sub(self.launched - normal_from));
        }
        Ok(())
    }

    /// Records the map's remaining unclaimed ready count as demand.
    fn record_demand(&mut self, left: usize) {
        let left = left.to_string();
        // A probe too: its want record is written to a temporary file and
        // renamed, so a kill at the wall leaves no half record.
        let ran = self.relais.probe(
            &command(
                &["programme", "capacity"],
                &["--dir", &self.dir_arg, "--ready", &left, "--json"],
            ),
            PROBE_WALL,
        );
        if !matches!(&ran, Ok(ran) if ran.code == 0) {
            self.warn(format!("demand not recorded: {}", first_line(&ran)));
        }
    }

    /// The pass's capacity answer, one `pass.log` line (f109), so the wait of
    /// ready tickets can be counted later: `capacity ready=R free=F demand=D
    /// cushion=C launched=L`, and ` yielded=<slugs>` when a standing map
    /// left slots to ticket maps.
    fn log_capacity(
        &mut self,
        answer: &CapacityAnswer,
        launched_before: usize,
        budget: Option<usize>,
    ) {
        let line = capacity_line(
            self.ready.len(),
            answer,
            self.launched.saturating_sub(launched_before),
            budget,
        );
        if let Err(error) = pass_log(&self.own_dir, &line) {
            self.warn(format!("could not write pass.log: {error}"));
        }
    }

    /// The repository's worktree budget for this pass (f200), `None` when it
    /// is off: no footprint recorded, free space unread, or the running
    /// launches unreadable (said once).
    fn worktree_budget(&mut self) -> Option<worktree_budget::Budget> {
        let repo_key = self.disk.repo_key.clone()?;
        let free = self.disk.free?;
        let footprint = worktree_budget::Footprints::read(&self.state_dir).footprint(&repo_key)?;
        let launches = record::launches_dir(&self.state_dir);
        let in_flight = match worktree_budget::in_flight(&launches, &repo_key, self.now) {
            Ok(count) => count,
            Err(error) => {
                self.warn(format!(
                    "worktree budget off: {}: {error}",
                    launches.display()
                ));
                return None;
            }
        };
        worktree_budget::Budget::of(
            &self.repo,
            &repo_key,
            free,
            self.disk.floor,
            Some(footprint),
            in_flight,
        )
    }

    /// Says a pass the budget caps, and pages it once per episode: capped is
    /// the budget starting fewer than the ready tickets the host would take.
    fn note_budget(&mut self, budget: Option<&worktree_budget::Budget>, take: usize, host: usize) {
        let ready = self.ready.len();
        let capped = budget.filter(|budget| budget.allowed < ready.min(host));
        if let Some(budget) = capped {
            let line = budget.line(take, ready);
            if !self.dry_run {
                eprintln!("relais: {}: {line}", self.slug);
                if let Err(error) = pass_log(&self.own_dir, &line) {
                    self.warn(format!("could not write pass.log: {error}"));
                }
            }
            self.report.say(line);
        }
        if self.dry_run {
            return;
        }
        let event = capped.map(|budget| budget.event(self.slug, ready));
        if let Err(error) =
            worktree_budget::note_episode(&self.state_dir, &self.own_dir, event.as_ref())
        {
            self.warn(format!("could not record worktree_budget: {error}"));
        }
    }

    fn start_one(&mut self, id: &str) -> Result<(), CliError> {
        let claimed = self.run(
            &["programme", "claim"],
            &[
                self.slug,
                id,
                "--dir",
                &self.dir_arg,
                "--session",
                &self.pass_session,
            ],
        )?;
        if claimed.code != 0 {
            let reason = claimed.stderr.lines().next().unwrap_or("not claimed");
            self.report.say(format!("skipped {id}: {reason}"));
            return Ok(());
        }
        self.unlaunched.insert(id.to_string());
        self.report.say(format!("claimed {id}"));
        if (self.interrupted)() {
            return Ok(());
        }
        let choice = budget::ticket_launch(self.budget.step, self.budget.of(Some(id)));
        if let Some(file) = &choice.skipped_by {
            self.say_skipped(Some(id), file, choice.model.unwrap_or_default());
        }
        let mut tail = vec![
            self.slug,
            id,
            "--dir",
            &self.dir_arg,
            "--driver",
            &self.pass_session,
            "--detach",
        ];
        if let Some(model) = choice.model {
            tail.extend(["--model", model]);
        }
        if let Some(cap) = choice.cap {
            tail.extend(["--budget-cap", cap]);
        }
        let started = self.relais.run(&command(&["programme", "launch"], &tail));
        match &started {
            Ok(ran) if ran.code == 0 => {
                self.unlaunched.remove(id);
                self.launched += 1;
                self.report.launched += 1;
                let line = format!(
                    "launched {id} {}",
                    ran.stdout.trim().trim_start_matches("started ")
                );
                // The digest counts the day's `launched` lines of pass.log.
                if let Err(error) = pass_log(&self.own_dir, &line) {
                    self.warn(format!("could not write pass.log: {error}"));
                }
                self.report.say(line);
            }
            _ => {
                // A claim whose launch failed to start is released at once.
                self.warn(format!("failed {id}: {}", first_line(&started)));
                self.release_unlaunched();
            }
        }
        Ok(())
    }

    /// Drained: nothing runs, nothing is ready, nothing is evented.
    fn add_drained(&mut self) {
        let evented = self
            .events
            .events
            .values()
            .any(|entry| entry.ticket.is_some() && alive(entry));
        let drained = self.running.is_empty()
            && self.ready.is_empty()
            && self.pending.is_empty()
            && !evented
            && self.launched == 0
            && self.report.main_red.held_back.is_empty()
            && matches!(self.status, Some(MapStatus::Approved));
        if !drained {
            return;
        }
        let detail = if self.open.is_empty() {
            "every ticket is closed or out of scope".to_string()
        } else {
            let open = self.open.iter().cloned().collect::<Vec<_>>().join(", ");
            format!("open and not ready: {open}")
        };
        self.pending.push(Event {
            key: drive::drained_key(&self.open, &self.closed),
            kind: EventKind::Drained,
            ticket: None,
            detail,
        });
    }

    /// How many pending `ended` and `held` events this pass will leave
    /// without a model run: over the judgement cap, or in network or disk
    /// backoff. A ticket half done is finished before a new one starts, so
    /// a pass with any starts no ready ticket. It changes nothing.
    fn events_waiting_for_a_run(&self) -> usize {
        let mut events: Vec<&Event> = self
            .pending
            .iter()
            .filter(|event| matches!(event.kind, EventKind::Ended | EventKind::Held))
            .collect();
        events.sort_by_key(|event| event.kind.priority());
        let in_day = drive::runs_in_day(&self.events.events, self.now, EventKind::Ended);
        let mut started = 0usize;
        // Runs the day count gains: a free network or disk retry gains none,
        // as `start_run` keeps its dead run out of the count.
        let mut added = 0usize;
        let mut waiting = 0usize;
        for event in events {
            let decision = self.decide(&event.key);
            if decision == Decision::Skip {
                continue;
            }
            let previous = self.events.events.get(&event.key);
            let env_cause =
                decision == Decision::Retry && self.last_run_cause(&event.key).is_some();
            let backing_off = env_cause
                && previous
                    .is_some_and(|entry| self.now - entry.started_at < drive::NETWORK_BACKOFF_SECS);
            if backing_off
                || started >= event.kind.runs_per_pass()
                || in_day + added >= event.kind.runs_per_day()
            {
                waiting += 1;
                continue;
            }
            started += 1;
            let free = env_cause
                && previous.is_some_and(|entry| entry.network_retries < drive::NETWORK_RETRIES_MAX);
            if !free {
                added += 1;
            }
        }
        waiting
    }

    /// Whether the over-the-cap line of `key` is new today. Said keys are
    /// kept in `capped.txt` of the programme's own drive directory, one
    /// `<key> <day>` per line, and the days gone by are dropped.
    fn cap_line_is_new(&self, key: &str) -> bool {
        let day = (self.now / 86_400).to_string();
        let path = self.own_dir.join("capped.txt");
        let before = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => {
                eprintln!("relais: could not read {}: {error}", path.display());
                String::new()
            }
        };
        let mut kept: Vec<&str> = before
            .lines()
            .filter(|line| line.rsplit_once(' ').is_some_and(|(_, said)| said == day))
            .collect();
        let line = format!("{key} {day}");
        if kept.contains(&line.as_str()) {
            return false;
        }
        if self.dry_run {
            return true;
        }
        kept.push(&line);
        let written = std::fs::create_dir_all(&self.own_dir)
            .and_then(|()| greenlift_core::fsutil::write_atomic(&path, &kept.join("\n")));
        if let Err(error) = written {
            eprintln!("relais: could not write {}: {error}", path.display());
        }
        true
    }

    /// One model run per event, in the order ended, held, drained, relay and
    /// waiting, then done. A kind's runs are at most its `runs_per_pass` and
    /// `runs_per_day`: `done` runs have their own allowance.
    fn run_events(&mut self, repo_dir: &Path) -> Result<(), CliError> {
        let env = |name: &str| std::env::var(name).ok();
        let launcher = ClaudeCode::from_environment();
        let mut started_judgement = 0usize;
        let mut started_done = 0usize;
        let mut events = std::mem::take(&mut self.pending);
        events.sort_by_key(|event| event.kind.priority());
        for event in events {
            if (self.interrupted)() {
                break;
            }
            // The drained event is made after the launches' were filtered.
            let decision = self.decide(&event.key);
            if decision == Decision::Skip {
                self.say_given_up(&event.key);
                continue;
            }
            if decision == Decision::Retry && self.network_backoff(&event.key) {
                continue;
            }
            let started_now = if event.kind.small() {
                started_done
            } else {
                started_judgement
            };
            if started_now >= event.kind.runs_per_pass()
                || drive::runs_in_day(&self.events.events, self.now, event.kind)
                    >= event.kind.runs_per_day()
            {
                if self.cap_line_is_new(&event.key) {
                    self.report.say(format!(
                        "event {} {}: over the run cap",
                        event.kind.word(),
                        event.key
                    ));
                }
                continue;
            }
            let mut model = drive::model_for(event.kind, &env).map_err(model_error)?;
            if !event.kind.small() {
                let (moved, held_by) = budget::moved_model(
                    self.budget.step,
                    &model,
                    self.budget.of(event.ticket.as_deref()),
                );
                if let Some(file) = held_by {
                    self.say_skipped(event.ticket.as_deref(), &file, &moved);
                }
                model = moved;
            }
            self.report.events += 1;
            if self.dry_run {
                self.report.say(format!(
                    "would run {} {} on {model}",
                    event.kind.word(),
                    event.key
                ));
                // A dry run counts what it would start, so it says what a
                // real pass does.
                if event.kind.small() {
                    started_done += 1;
                } else {
                    started_judgement += 1;
                }
                continue;
            }
            if decision == Decision::Retry {
                self.report.say(format!(
                    "event {} {}: the last run failed, starting another",
                    event.kind.word(),
                    event.key
                ));
            }
            if decision == Decision::Rerun {
                self.report.say(format!(
                    "event {} {}: HELD wait, running it again",
                    event.kind.word(),
                    event.key
                ));
            }
            if self.start_run(&launcher, &event, decision, &model, repo_dir)? {
                if event.kind.small() {
                    started_done += 1;
                } else {
                    started_judgement += 1;
                }
            }
        }
        Ok(())
    }

    /// Whether the last run of `key` failed on a dead network (no API turn
    /// was taken). Such a run is not an attempt; it is retried after
    /// [`drive::NETWORK_BACKOFF_SECS`], so one outage does not spend every
    /// event's runs in a few minutes.
    fn last_run_network_down(&self, key: &str) -> bool {
        let Some(entry) = self.events.events.get(key) else {
            return false;
        };
        let result = std::fs::read(record::result_path(
            &self.own_dir.join("runs"),
            &entry.session,
        ));
        drive::run_network_down(result.ok().as_deref())
    }

    /// Whether the last run of `key` died of a full disk (t43): the
    /// environment's failure like a dead network, so no attempt is spent.
    fn last_run_disk_full(&self, key: &str) -> bool {
        let Some(entry) = self.events.events.get(key) else {
            return false;
        };
        let runs = self.own_dir.join("runs");
        let result = std::fs::read(record::result_path(&runs, &entry.session)).ok();
        let err = std::fs::read(record::err_path(&runs, &entry.session)).ok();
        drive::run_disk_full(result.as_deref(), err.as_deref())
    }

    /// The environment cause of the last run of `key`, if it was one.
    fn last_run_cause(&self, key: &str) -> Option<EnvCause> {
        if self.last_run_network_down(key) {
            Some(EnvCause::Network)
        } else if self.last_run_disk_full(key) {
            Some(EnvCause::Disk)
        } else {
            None
        }
    }

    /// Holds a retry back while the network is down or the disk is full. The
    /// first held event of a UTC day is written to the pass log and the
    /// budget events, once; the rest wait silently.
    fn network_backoff(&mut self, key: &str) -> bool {
        let Some(cause) = self.last_run_cause(key) else {
            return false;
        };
        let Some(started_at) = self.events.events.get(key).map(|entry| entry.started_at) else {
            return false;
        };
        if self.now - started_at >= drive::NETWORK_BACKOFF_SECS {
            return false;
        }
        if self.dry_run {
            return true;
        }
        let day = self.budget.day.clone();
        if self
            .events
            .budget
            .first_today(&day, cause.kind(), self.slug)
        {
            let mut line = json!({
                "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
                "kind": cause.kind(),
                "source": "drive",
                "programme": self.slug,
                "reason": cause.reason(),
            });
            if let Some(class) = cause.cause() {
                line["cause"] = json!(class);
            }
            self.append_budget(line);
            if let Err(error) = self.events.write(&self.store_path) {
                self.warn(format!("could not write events.json: {error}"));
            }
            self.report.say(format!(
                "{}; retrying each after {} s, attempts kept",
                cause.said(),
                drive::NETWORK_BACKOFF_SECS
            ));
        }
        true
    }

    /// Says once that an event's runs all failed: nothing starts it again.
    fn say_given_up(&mut self, key: &str) {
        if self.dry_run {
            return;
        }
        let runs_dir = self.own_dir.join("runs");
        let Some(entry) = self.events.events.get_mut(key) else {
            return;
        };
        if entry.failed_said || run_seen(entry, &runs_dir) != RunSeen::Failed {
            return;
        }
        let session = entry.session.clone();
        let attempts = entry.attempts;
        let ticket = entry.ticket.clone();
        // The pager's line first, then `failed_said`: a failed append is
        // tried again next pass (an outbox, as `ticket_held`).
        let line = json!({
            "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
            "kind": "session_given_up",
            "source": "drive",
            "programme": self.slug,
            "ticket": ticket,
            "title": ticket.as_ref().and_then(|id| self.titles.get(id)),
            "session": session,
            "reason": format!("{attempts} event runs failed"),
        });
        if let Err(error) =
            greenlift_programme::programme::orchestrator::append_json(&self.state_dir, &line)
        {
            self.warn(format!("could not append session_given_up: {error}"));
            return;
        }
        if let Some(entry) = self.events.events.get_mut(key) {
            entry.failed_said = true;
        }
        if let Err(error) = self.events.write(&self.store_path) {
            self.warn(format!("could not write events.json: {error}"));
        }
        self.warn(format!(
            "event {key}: {attempts} runs failed, the last {session}; nothing starts it again"
        ));
    }

    /// The final answer of the ticket session whose launch made `event`.
    fn answer_of(&mut self, event: &Event) -> Option<String> {
        event.ticket.as_ref()?;
        let launches = record::launches_dir(&self.state_dir);
        match record::read_result_file(&launches, &event.key) {
            Ok(bytes) => bytes.and_then(|bytes| session::read_result(&bytes, &event.key).result),
            Err(error) => {
                self.warn(format!(
                    "could not read the answer of {}: {error}",
                    event.key
                ));
                None
            }
        }
    }

    /// The ticket key a held event's run is told to relaunch, when its reason
    /// names a preview and its branch carries no plan naming the ticket. A
    /// branch that cannot be read is warned about once and judged as reported.
    fn preview_without_plan(&mut self, event: &Event, repo_dir: &Path) -> Option<String> {
        let id = event.ticket.as_deref()?;
        let key =
            greenlift_programme::programme::plan_holder::ticket_key(&self.repo, self.slug, id);
        let (gate, slug) = (self.gate, self.slug);
        let read = || load::branch_plan(gate, repo_dir, slug, id, &key);
        match drive::preview_without_plan(event, &key, read, &self.events.events) {
            Ok(chosen) => chosen,
            Err(error) => {
                let text = error.to_string();
                let line = text.lines().next().unwrap_or_default();
                self.warn(format!(
                    "could not read the plans of prog/{slug}/{id}: {line}; the hold is judged as reported"
                ));
                None
            }
        }
    }

    /// Says, once its run started, that a held event was not held.
    /// `previous` is the entry this run replaced: marked, the run is a retry.
    fn say_relaunch_asked(&mut self, event: &Event, key: Option<&str>, previous: Option<&Entry>) {
        let (Some(key), Some(id)) = (key, &event.ticket) else {
            return;
        };
        let retry = previous.is_some_and(|entry| entry.preview_relaunch);
        self.report.say(format!(
            "event held {id}: preview with no plan naming {key}, relaunch asked; no hold recorded{}",
            if retry { " (a retry of the same event)" } else { "" }
        ));
    }

    /// Writes the event's key, then spawns the run; a failed spawn puts the
    /// key back as it was, so the next tick retries with the same count.
    fn start_run(
        &mut self,
        launcher: &dyn Launcher,
        event: &Event,
        decision: Decision,
        model: &str,
        repo_dir: &Path,
    ) -> Result<bool, CliError> {
        let answer = self.answer_of(event);
        let answer_file = record::result_path(&record::launches_dir(&self.state_dir), &event.key);
        let slug = self.slug;
        let preview_key = self.preview_without_plan(event, repo_dir);
        let run_session = session::new_session_id().map_err(io_error)?;
        let runs_dir = self.own_dir.join("runs");
        std::fs::create_dir_all(&runs_dir).map_err(io_error)?;
        // A retry (the last run executed and failed) counts one more attempt
        // and keeps that run's session; a key that never ran keeps its count.
        let previous = self.events.events.get(&event.key).cloned();
        let network_down = decision == Decision::Retry && self.last_run_cause(&event.key).is_some();
        // A dead-network run is free for NETWORK_RETRIES_MAX runs in a row,
        // so a permanent fault that reads like one still ends.
        let free = network_down
            && previous
                .as_ref()
                .is_some_and(|entry| entry.network_retries < drive::NETWORK_RETRIES_MAX);
        let cost = if free {
            RetryCost::Free
        } else {
            RetryCost::Counted
        };
        let (attempts, earlier, network_retries) = next_attempt(previous.as_ref(), decision, cost);
        // A rerun the guard lifted is no backoff rerun: it never counts.
        let waits = previous.as_ref().map_or(0, |entry| {
            let lift = if matches!(self.main_red_wait(entry), Some(main_red::RedState::Clear)) {
                WaitLift::Lifted
            } else {
                WaitLift::Standing
            };
            next_waits(entry.waits, decision, lift)
        });
        let red_note = match event.kind {
            EventKind::Held | EventKind::Ended => self.main_red_note(event.ticket.as_deref()),
            EventKind::Done
            | EventKind::Drained
            | EventKind::Relay
            | EventKind::Waiting
            | EventKind::MainRed => None,
        };
        self.events.events.insert(
            event.key.clone(),
            Entry {
                attempts,
                earlier,
                network_retries,
                waits,
                preview_relaunch: preview_key.is_some(),
                left_checked: event.kind == EventKind::Done,
                ..Entry::pending(
                    run_session.clone(),
                    event.kind,
                    event.ticket.clone(),
                    self.now,
                )
            },
        );
        self.events.write(&self.store_path).map_err(io_error)?;
        let ticket_file = event.ticket.as_ref().map_or_else(
            || format!("docs/programmes/{slug}/map.md"),
            |id| format!("docs/programmes/{slug}/{id}.md"),
        );
        let launch = Launch {
            session: run_session.clone(),
            driver: self.pass_session.clone(),
            name: format!("{slug}/{}", event.kind.word()),
            cwd: repo_dir.to_path_buf(),
            brief: drive::brief_with_main_red(
                event,
                repo_dir,
                slug,
                &ticket_file,
                &run_session,
                &drive::Said {
                    answer: answer.as_deref(),
                    answer_path: answer.as_ref().map(|_| answer_file.as_path()),
                    truncated: answer.as_deref().is_some_and(drive::answer_truncated),
                    preview_without_plan: preview_key.as_deref(),
                    anchored: self.anchored,
                },
                red_note.as_ref(),
            ),
            model: Some(model.to_string()),
            budget_cap: None,
            permission_mode: "bypassPermissions".to_string(),
            result_file: record::result_path(&runs_dir, &run_session),
            grant: event_grant(slug, event.ticket.as_deref()),
        };
        match launcher.start(&launch) {
            Ok(running_run) => {
                if let Some(entry) = self.events.events.get_mut(&event.key) {
                    entry.state = RunState::Started;
                    entry.pid = running_run.pid();
                    entry.process_start = entry.pid.and_then(greenlift_core::procs::start_time);
                }
                self.events.write(&self.store_path).map_err(io_error)?;
                self.log_done(event);
                self.say_relaunch_asked(event, preview_key.as_deref(), previous.as_ref());
                self.report.say(format!(
                    "event {} {} -> {model} {run_session}",
                    event.kind.word(),
                    event.ticket.as_deref().unwrap_or(slug)
                ));
                Ok(true)
            }
            Err(error) => self.start_failed(event, previous, &error),
        }
    }

    /// A spawn that failed puts the event's key back as it was, then warns.
    fn start_failed(
        &mut self,
        event: &Event,
        previous: Option<Entry>,
        error: &std::io::Error,
    ) -> Result<bool, CliError> {
        match previous {
            Some(entry) => self.events.events.insert(event.key.clone(), entry),
            None => self.events.events.remove(&event.key),
        };
        self.events.write(&self.store_path).map_err(io_error)?;
        let cause = spawn_failure_cause(error);
        self.warn(format!("failed event {}: {error}{cause}", event.key));
        Ok(false)
    }

    /// The digest counts the day's `done` lines of pass.log as closures: a
    /// DONE report's run folds the ticket's closure into the map.
    fn log_done(&mut self, event: &Event) {
        let (EventKind::Done, Some(ticket)) = (event.kind, &event.ticket) else {
            return;
        };
        if let Err(error) = pass_log(&self.own_dir, &format!("done {ticket}")) {
            self.warn(format!("could not write pass.log: {error}"));
        }
    }

    /// A ticket still held after its run is recorded once, a stale run
    /// once, and old finished entries leave the store.
    fn settle(&mut self) -> Result<(), CliError> {
        if self.dry_run {
            return Ok(());
        }
        let now = self.now;
        let ready: BTreeSet<&String> = self.ready.iter().collect();
        let mut changed = false;
        let mut warnings = Vec::new();
        let mut unpushed = Vec::new();
        let runs_dir = self.own_dir.join("runs");
        let red_waits: BTreeSet<String> = self
            .events
            .events
            .iter()
            .filter(|(_, entry)| self.main_red_wait(entry) == Some(main_red::RedState::Red))
            .map(|(key, _)| key.clone())
            .collect();
        for (key, entry) in &mut self.events.events {
            if alive(entry) {
                if now - entry.started_at > drive::STALE_SECS && !entry.stale_said {
                    let line = format!("stale run {} for event {key}", entry.session);
                    match pass_log(&self.own_dir, &line) {
                        Ok(()) => {
                            entry.stale_said = true;
                            changed = true;
                        }
                        Err(error) => warnings.push(format!("could not write pass.log: {error}")),
                    }
                }
                continue;
            }
            let Some(ticket) = entry.ticket.clone() else {
                continue;
            };
            // A `HELD wait` with re-runs left is not paged: the tick runs it
            // again (t45).
            let waiting = drive::wait_pending(entry, hold_class_of(entry, &runs_dir))
                || red_waits.contains(key);
            let held = entry.state == RunState::Started
                && !entry.emitted
                && !waiting
                && self.open.contains(&ticket)
                && !self.running.contains(&ticket)
                && !ready.contains(&ticket);
            if held {
                // f200: whether the held work is on origin, or only in its
                // worktree (a lower bound: the ref is as last fetched).
                let pushed =
                    give_back::pushed(&reap::Real, &self.disk.repo_dir, self.slug, &ticket);
                let line = json!({
                    "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
                    "kind": "ticket_held",
                    "programme": self.slug,
                    "ticket": ticket,
                    "title": self.titles.get(&ticket),
                    "event": key,
                    "pushed": pushed.as_ref().map(|(on_origin, _)| *on_origin),
                });
                if let Some((false, worktree)) = &pushed {
                    unpushed.push(format!(
                        "held, unpushed: {ticket}; run 'git -C {} push origin prog/{}/{ticket}'",
                        worktree.display(),
                        self.slug
                    ));
                }
                match greenlift_programme::programme::orchestrator::append_json(
                    &self.state_dir,
                    &line,
                ) {
                    Ok(()) => {
                        entry.emitted = true;
                        changed = true;
                        self.report.held += 1;
                        self.report.say(format!("held {ticket}"));
                    }
                    // Not emitted: the next pass appends it again.
                    Err(error) => warnings.push(format!("could not append ticket_held: {error}")),
                }
            }
        }
        for warning in warnings {
            self.warn(warning);
        }
        for line in unpushed {
            eprintln!("relais: {}: {line}", self.slug);
            self.report.say(line);
        }
        let before = self.events.events.len();
        let listed = &self.listed;
        self.events
            .events
            .retain(|key, entry| retained(key, entry, listed, now));
        if changed || self.events.events.len() != before {
            self.events.write(&self.store_path).map_err(io_error)?;
        }
        self.forget_closed();
        Ok(())
    }

    /// A launch that reported `HELD budget` while its ticket is open: the
    /// ticket waits for a later UTC day than the one the hold was first seen
    /// on, then starts again once on its branch; a second budget hold in a
    /// row is an ordinary `held` event. True when the row is dealt with.
    fn held_on_budget(&mut self, row: &LaunchRow) -> bool {
        let report = row.report.as_ref().map(|report| report.text.as_str());
        let held = row.state == drive::RowState::Held
            && self.open.contains(&row.ticket)
            && report.is_some_and(budget::held_on_budget);
        if !held {
            return false;
        }
        let (step, mark) = drive::budget_hold(
            self.events.budget.held.get(&row.ticket),
            &row.session,
            &self.budget.day,
        );
        let changed = self.events.budget.held.get(&row.ticket) != mark.as_ref();
        match mark {
            Some(mark) => self.events.budget.held.insert(row.ticket.clone(), mark),
            None => self.events.budget.held.remove(&row.ticket),
        };
        let dealt = match step {
            drive::HoldStep::Wait { first } => {
                self.evented.insert(row.ticket.clone());
                if first {
                    self.append_budget(json!({
                        "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
                        "kind": "budget_held",
                        "slug": self.slug,
                        "ticket": row.ticket,
                        "session": row.session,
                        "message": format!("{} held on the budget; starts again after 00:00 UTC", row.ticket),
                    }));
                    self.report.say(format!(
                        "held {} on the budget until a later UTC day",
                        row.ticket
                    ));
                }
                true
            }
            drive::HoldStep::Relaunch => {
                self.budget.relaunch.push(row.ticket.clone());
                true
            }
            drive::HoldStep::Judge => false,
        };
        if changed && !self.dry_run {
            if let Err(error) = self.events.write(&self.store_path) {
                self.warn(format!("could not write events.json: {error}"));
            }
        }
        dealt
    }

    /// Logs once per ticket a day that an override held a downshift back.
    fn say_skipped(&mut self, ticket: Option<&str>, file: &str, model: &str) {
        let subject = ticket.unwrap_or(self.slug).to_string();
        if self.dry_run
            || !self.events.budget.first_today(
                &self.budget.day,
                "budget_downshift_skipped",
                &subject,
            )
        {
            return;
        }
        // The line first, then the memo: a crash between them repeats the
        // line and never loses it.
        self.append_budget(json!({
            "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
            "kind": "budget_downshift_skipped",
            "slug": self.slug,
            "ticket": subject,
            "step": self.budget.step.word(),
            "held_by": file,
            "model": model,
        }));
        if let Err(error) = self.events.write(&self.store_path) {
            self.warn(format!("could not write events.json: {error}"));
        }
        self.report
            .say(format!("{subject}: budget downshift held back by {file}"));
    }

    fn append_budget(&mut self, line: Value) {
        if self.dry_run {
            return;
        }
        if let Err(error) =
            greenlift_programme::programme::orchestrator::append_json(&self.state_dir, &line)
        {
            self.warn(format!("could not append a budget event: {error}"));
        }
    }

    /// Deletes the launch records of closed tickets once they are older than
    /// the spend ceiling reads and nothing is left to read from them: a
    /// `DONE` whose run has not started keeps its record for the next pass.
    fn forget_closed(&mut self) {
        let launches = record::launches_dir(&self.state_dir);
        for (session_id, ticket, launched_at) in std::mem::take(&mut self.over) {
            let unfolded = self.done.contains(&session_id)
                && self
                    .events
                    .events
                    .get(&session_id)
                    .is_none_or(|entry| entry.state != RunState::Started);
            let counted = self.now - launched_at < drive::CLOSED_KEEP_SECS;
            if self.closed.contains(&ticket) {
                self.events.budget.held.remove(&ticket);
            }
            if !self.closed.contains(&ticket) || unfolded || counted {
                continue;
            }
            if let Err(error) = record::remove(&launches, &session_id) {
                self.warn(format!("could not remove the launch {session_id}: {error}"));
            }
        }
    }
}

fn map_file(slug: &str) -> String {
    format!("docs/programmes/{slug}/map.md")
}

/// Each open ticket's budget overrides: its own keys, else its map's.
fn ticket_overrides(
    slug: &str,
    loaded: &load::Programme,
    open: &std::collections::BTreeMap<String, String>,
) -> std::collections::BTreeMap<String, budget::Resolved> {
    let map = map_file(slug);
    loaded
        .tickets
        .iter()
        .filter(|(id, _)| open.contains_key(*id))
        .map(|(id, ticket)| {
            let file = format!("docs/programmes/{slug}/{id}.md");
            let resolved = budget::Resolved::of(
                Some((&ticket.overrides, &file)),
                Some((&loaded.map.overrides, &map)),
            );
            (id.clone(), resolved)
        })
        .collect()
}

/// A frontier `due` date.
fn parse_due(text: &str) -> Result<chrono::NaiveDate, &str> {
    chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").map_err(|_| text)
}

fn model_error(error: drive::ModelError) -> CliError {
    CliError::Usage {
        detail: error.to_string(),
    }
}

fn io_error(cause: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> CliError {
    CliError::Operational {
        operation: "programme drive",
        cause: cause.into(),
    }
}

/// The `capacity` line of `pass.log`: what the pass was answered for its
/// ready tickets and how many it launched.
fn capacity_line(
    ready: usize,
    answer: &CapacityAnswer,
    launched: usize,
    budget: Option<usize>,
) -> String {
    let mut line = format!(
        "capacity ready={ready} free={} demand={} cushion={} launched={launched}",
        answer.free, answer.demand, answer.cushion
    );
    if !answer.yielded_to.is_empty() {
        line.push_str(&format!(" yielded={}", answer.yielded_to.join(",")));
    }
    match budget {
        Some(allowed) => line.push_str(&format!(" budget={allowed}")),
        None => line.push_str(" budget=off"),
    }
    line
}

/// One timestamped line of a programme's `pass.log`.
fn pass_log(own_dir: &Path, text: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(own_dir)?;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(own_dir.join("pass.log"))?;
    writeln!(
        file,
        "{} {text}",
        greenlift_programme::programme::orchestrator::now_rfc3339()
    )
}

/// One map a `drive` call runs.
struct Target {
    /// `<repo>/<slug>`, which tells two repositories' slugs apart.
    label: String,
    slug: String,
    dir: PathBuf,
}

/// Whether a map has an overdue ready ticket, and the arrival of its oldest
/// ready bumped one (f205). Standings that cannot be read order it last.
fn map_order(
    gate: &greenlift_programme::programme::gitgate::Gate,
    programme: &greenlift_programme::programme::load::Programme,
    store: &claim::Store,
    (repo_name, slug): (&str, &str),
    queue: &[greenlift_programme::programme::bumps::Entry],
    (now, today): (i64, chrono::NaiveDate),
) -> (bool, Option<u64>) {
    match programme.standings(gate, Some(store), now) {
        Ok(standings) => {
            let ready = |id: &str| {
                standings
                    .get(id)
                    .is_some_and(greenlift_programme::programme::frontier::is_ready)
            };
            // A bump never starts a ticket before its due date.
            let startable = |id: &str| {
                ready(id)
                    && programme
                        .tickets
                        .get(id)
                        .is_some_and(|ticket| ticket.due.is_none_or(|due| due <= today))
            };
            let overdue = programme
                .tickets
                .values()
                .any(|ticket| ready(&ticket.id) && ticket.due.is_some_and(|due| due <= today));
            let bumped_at = queue
                .iter()
                .filter(|entry| {
                    entry.key().is_some_and(|key| {
                        key.repo == repo_name && key.slug == slug && startable(&key.id)
                    })
                })
                .map(|entry| entry.at_ms)
                .min();
            (overdue, bumped_at)
        }
        Err(error) => {
            eprintln!("relais: {slug}: standings unread, ordered as not overdue: {error}");
            (false, None)
        }
    }
}

/// The eligible maps under `root`, in t04's order after f205's: a map with a
/// ready bumped ticket first (the oldest bump first), then an overdue ready ticket
/// first, approved before standing, then the programme idle longest. A
/// repository or map that cannot be read is named in the returned
/// problems, never dropped without a word.
fn eligible(
    gate: &greenlift_programme::programme::gitgate::Gate,
    root: &Path,
    state_dir: &Path,
) -> Result<Eligible, CliError> {
    let mut found = Vec::new();
    let mut problems = Vec::new();
    let mut skipped = Vec::new();
    for repo in load::repositories_with_programmes(root).map_err(programme_error)? {
        match load::programmes_of(gate, &repo) {
            Ok(listed) => {
                if !listed.unreadable.is_empty() {
                    problems.extend(
                        listed
                            .notes
                            .iter()
                            .map(|note| format!("{}: {note}", repo.display())),
                    );
                }
                // Skipped for lack of file descriptors: no note says so;
                // the caller prints one summary for them all.
                skipped.extend(listed.out_of_files);
                found.extend(listed.found);
            }
            Err(error) => problems.push(format!("{}: {error}", repo.display())),
        }
    }
    let store = claim::Store::in_state_dir(state_dir);
    let now = now_unix();
    let today = chrono::Local::now().date_naive();
    // The bump queue is read once per tick; one that cannot be read orders nothing.
    let queue = Bumps::in_state_dir(state_dir)
        .list()
        .unwrap_or_else(|error| {
            eprintln!("relais: bump queue unread, no map ordered first: {error}");
            Vec::new()
        });
    let mut rows: Vec<EligibleRow> = Vec::new();
    for one in found {
        let programme = match one.load(gate) {
            Ok(programme) => programme,
            Err(error) => {
                problems.push(format!("{}: {error}", one.dir().display()));
                continue;
            }
        };
        let Some(status) = programme.map.status() else {
            continue;
        };
        if !matches!(status, MapStatus::Approved | MapStatus::Standing) {
            continue;
        }
        let repo_name = one.repo.file_name().map_or_else(
            || one.repo.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let (overdue, bumped_at) = map_order(
            gate,
            &programme,
            &store,
            (&repo_name, &one.slug),
            &queue,
            (now, today),
        );
        let log = drive::programme_dir(state_dir, &claim::repo_key(&one.repo), &one.slug)
            .join("pass.log");
        let idle = std::fs::metadata(log)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|since| i64::try_from(since.as_secs()).ok())
            .unwrap_or(0);
        rows.push((
            bumped_at.map_or((true, 0), |at| (false, at)),
            !overdue,
            !matches!(status, MapStatus::Approved),
            idle,
            Target {
                label: format!("{repo_name}/{}", one.slug),
                slug: one.slug.clone(),
                dir: one.dir(),
            },
        ));
    }
    order_rows(&mut rows);
    Ok(Eligible {
        targets: rows.into_iter().map(|row| row.4).collect(),
        problems,
        skipped,
    })
}

/// Orders the eligible maps: a ready bumped ticket first (the oldest bump
/// first), then an overdue ready ticket, approved before standing, then the
/// programme idle longest.
fn order_rows(rows: &mut [EligibleRow]) {
    rows.sort_by(|left, right| {
        (left.0, left.1, left.2, left.3, &left.4.label).cmp(&(
            right.0,
            right.1,
            right.2,
            right.3,
            &right.4.label,
        ))
    });
}

/// One eligible map with its sort key: not bumped (and the arrival of its
/// oldest ready bumped ticket), not overdue, not approved, idle seconds.
type EligibleRow = ((bool, u64), bool, bool, i64, Target);

/// The maps a `drive` call runs, the problems met finding them, and the
/// directories skipped for lack of file descriptors.
#[derive(Default)]
struct Eligible {
    targets: Vec<Target>,
    problems: Vec<String>,
    skipped: Vec<PathBuf>,
}

/// The root `drive --all` reads: `RELAIS_PROGRAMME_ROOT`, else the default.
fn programme_root(
    gate: &greenlift_programme::programme::gitgate::Gate,
) -> Result<PathBuf, CliError> {
    match std::env::var_os("RELAIS_PROGRAMME_ROOT").filter(|root| !root.is_empty()) {
        Some(root) => Ok(PathBuf::from(root)),
        None => default_root(gate),
    }
}

/// Whether the tick has a map to drive: any eligible map under the root
/// `drive --all` reads. A state directory, root or map that cannot be read is
/// `Unknown`, with the reason.
pub(crate) fn driving() -> relais::doctor::Driving {
    use relais::doctor::Driving;
    let state_dir = match greenlift_core::paths::state_dir() {
        Ok(state_dir) => state_dir,
        Err(error) => return Driving::Unknown(error.to_string()),
    };
    let gate = greenlift_programme::programme::gitgate::Gate::for_open_files();
    match programme_root(&gate).and_then(|root| eligible(&gate, &root, &state_dir)) {
        Ok(found) if found.targets.is_empty() => Driving::No,
        Ok(_) => Driving::Yes,
        Err(error) => Driving::Unknown(error.to_string()),
    }
}

pub(crate) fn drive_command(args: &DriveArgs<'_>) -> Result<CliOutcome, CliError> {
    let floor =
        greenlift_programme::programme::disk_floor::floor_bytes(&|name| std::env::var(name).ok())
            .map_err(|error| CliError::Usage {
            detail: error.to_string(),
        })?;
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    drive_with(
        args,
        &SelfExec,
        (&greenlift_core::disk::StatvfsProbe, floor),
        &GhMainCi::in_state(&state_dir, interrupt_pending),
    )
}

/// The maps a `drive` call runs: the one named, else every eligible one,
/// with the problems met while finding them.
fn targets(
    gate: &greenlift_programme::programme::gitgate::Gate,
    args: &DriveArgs<'_>,
) -> Result<Eligible, CliError> {
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    Ok(match args.slug {
        Some(slug) => {
            let dir = args.dir.map_or_else(
                || PathBuf::from(format!("docs/programmes/{slug}")),
                Path::to_path_buf,
            );
            let target = Target {
                label: slug.to_string(),
                slug: slug.to_string(),
                dir,
            };
            Eligible {
                targets: vec![target],
                ..Eligible::default()
            }
        }
        None => {
            let root = match args.root {
                Some(root) => root.to_path_buf(),
                None => programme_root(gate)?,
            };
            // One fetch per repository for the whole round, before the maps
            // are read and ordered; every pass then reads that fetch (t52).
            if args.fetch == Fetch::Origin {
                let mut repos =
                    load::repositories_with_programmes(&root).map_err(programme_error)?;
                repos.sort();
                repos.dedup();
                fetch_all(gate, &repos);
            }
            eligible(gate, &root, &state_dir)?
        }
    })
}

/// The fetch each pass of a drive makes: a drive over every map fetched its
/// repositories once up front ([`targets`]), so its passes read that fetch; a
/// drive of one named map fetches in its own pass.
fn pass_fetch(named: Option<&str>, requested: Fetch) -> Fetch {
    match named {
        None => Fetch::LastFetch,
        Some(_) => requested,
    }
}

/// The `pass.log` line of one map's pass.
fn log_pass(report: &Report, failure: Option<&CliError>, prefix: &str) {
    let Some(own) = &report.own_dir else {
        return;
    };
    let counts = format!(
        "launched={} events={} held={} failed={}",
        report.launched, report.events, report.held, report.failures
    );
    let line = match (failure, &report.skipped) {
        (Some(error), _) => format!("failed: {error} {counts}"),
        (None, Some(reason)) => format!("skipped: {reason} {counts}"),
        (None, None) => format!("pass {counts}"),
    };
    if let Err(error) = pass_log(own, &line) {
        eprintln!("{prefix}could not write pass.log: {error}");
    }
}

pub(crate) fn drive_with(
    args: &DriveArgs<'_>,
    relais: &dyn Relais,
    disk: (&dyn greenlift_core::disk::DiskProbe, u64),
    ci: &dyn MainCi,
) -> Result<CliOutcome, CliError> {
    // Models are validated before anything starts, so a typo never shows up
    // as a failed detached run nobody reads: a usage error, exit 2.
    let env = |name: &str| std::env::var(name).ok();
    for kind in [EventKind::Done, EventKind::Held] {
        drive::model_for(kind, &env).map_err(model_error)?;
    }
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let Eligible {
        targets,
        problems,
        skipped,
    } = targets(gate, args)?;
    interrupt::defer().map_err(io_error)?;
    let mut failed: Vec<String> = Vec::new();
    for problem in problems {
        eprintln!("relais: cannot drive {problem}");
        failed.push(problem);
    }
    if !skipped.is_empty() {
        eprint!(
            "{}",
            greenlift_programme::programme::gitgate::skipped_summary(
                &skipped,
                greenlift_programme::programme::gitgate::soft_limit()
            )
        );
        failed.push(format!("{} skipped for too many open files", skipped.len()));
    }
    let mut driven = Driven {
        objects: Vec::new(),
        out: String::new(),
        failed,
    };
    drive_targets(&targets, args, &mut driven, &mut |target, report| {
        let pass_args = DriveArgs {
            fetch: pass_fetch(args.slug, args.fetch),
            ..*args
        };
        pass(
            gate,
            &target.slug,
            &target.dir,
            &pass_args,
            (relais, ci),
            disk,
            report,
        )
    });
    finish(args, driven.objects, &driven.out, &driven.failed)
}

/// What the passes of one drive left: the JSON objects, the text, and the
/// labels of the maps that failed.
struct Driven {
    objects: Vec<Value>,
    out: String,
    failed: Vec<String>,
}

/// One pass per target, in order. A pass that fails (a probe that timed
/// out at its wall included, t51) is said on stderr and in pass.log and
/// counted failed, and the next target runs: one map never holds the rest.
fn drive_targets(
    targets: &[Target],
    args: &DriveArgs<'_>,
    driven: &mut Driven,
    run_pass: &mut dyn FnMut(&Target, &mut Report) -> Result<(), CliError>,
) {
    let many = args.slug.is_none();
    for target in targets {
        if interrupt::pending().is_some() {
            break;
        }
        let (slug, label) = (&target.slug, &target.label);
        let mut report = Report::default();
        let failure = run_pass(target, &mut report).err();
        let prefix = if many {
            format!("{label}: ")
        } else {
            String::new()
        };
        for line in &report.lines {
            driven.out.push_str(&format!("{prefix}{line}\n"));
        }
        match &failure {
            None => {
                driven
                    .out
                    .push_str(&format!("{prefix}{}\n", report.summary()));
                // A hand pass says why it skipped; the tick, every minute,
                // leaves routine skips to stdout and pass.log.
                if let (Some(reason), Format::Text, false) = (&report.skipped, args.format, many) {
                    eprintln!("skipped: {reason}");
                }
                if report.failures > 0 {
                    driven.failed.push(label.clone());
                }
            }
            Some(error) => {
                driven.failed.push(label.clone());
                eprintln!("{}", failure_text(&prefix, error, slug));
            }
        }
        if !args.dry_run {
            log_pass(&report, failure.as_ref(), &prefix);
        }
        driven.objects.push(json!({
            "programme": label,
            "result": match (&failure, &report.skipped) {
                (Some(_), _) => "failed",
                (None, Some(_)) => "skipped",
                (None, None) => "pass",
            },
            "reason": report.skipped,
            "launched": report.launched,
            "events": report.events,
            "held": report.held,
            "lines": report.lines,
        }));
    }
}

/// The stderr lines of a failed pass.
fn failure_text(prefix: &str, error: &CliError, slug: &str) -> String {
    format!("{prefix}drive failed: {error}\nnext: relais programme drive {slug}")
}

/// The end of a drive: what the passes printed, then the interrupt notice or
/// the failed summary, and the outcome they decide.
fn finish(
    args: &DriveArgs<'_>,
    objects: Vec<Value>,
    out: &str,
    failed: &[String],
) -> Result<CliOutcome, CliError> {
    match args.format {
        Format::Json => {
            let value = if args.slug.is_none() {
                Value::Array(objects)
            } else {
                objects.into_iter().next().unwrap_or(Value::Null)
            };
            print_stdout(&format!("{value}\n"))?;
        }
        Format::Text => print_stdout(out)?,
    }
    if let Some(signal) = interrupt::pending() {
        eprintln!("relais: interrupted; nothing new was started");
        return Ok(signal_outcome(signal));
    }
    if failed.is_empty() {
        Ok(CliOutcome::Accepted)
    } else {
        eprintln!("drive failed for: {}", failed.join(", "));
        Ok(CliOutcome::OperationalFailure)
    }
}

/// `relais programme tick`: `watch --all --end-dead --resume`, then `drive
/// --all`, even when the watch failed, then `notify` whatever both ended
/// with (also under the stop file: that is when a page matters). The
/// launchd job runs it.
pub(crate) struct TickArgs<'a> {
    pub(crate) root: Option<&'a Path>,
    pub(crate) dry_run: bool,
    pub(crate) quiet: bool,
}

pub(crate) fn tick_command(args: &TickArgs<'_>) -> Result<CliOutcome, CliError> {
    // Deferred before the watch, which ends and resumes sessions: a stop
    // lets the step under way finish.
    interrupt::defer().map_err(io_error)?;
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    // The heartbeat `relais doctor` reads: touched now and when the pass
    // returns, whatever its result; a hang, a kill or a panic leaves it stale.
    let watch_dir = greenlift_programme::programme::watch::resume::watch_dir(&state_dir);
    let _beat = (!args.dry_run).then(|| {
        heartbeat::touch(&watch_dir);
        heartbeat::Guard::new(&watch_dir)
    });
    let floor = greenlift_programme::programme::disk_floor::floor_or_default();
    let effects = Effects::from_dry_run(args.dry_run);
    let mut watched_paths = vec![state_dir.clone()];
    watched_paths.extend(
        args.root
            .map(Path::to_path_buf)
            .or_else(|| std::env::var_os("RELAIS_PROGRAMME_ROOT").map(PathBuf::from))
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from)),
    );
    // Under the floor, free regenerable space first: the page below opens
    // only if free space is still short afterwards.
    if !args.dry_run
        && greenlift_programme::programme::disk_floor::check(
            &greenlift_core::disk::StatvfsProbe,
            &watched_paths,
            floor,
        )
        .is_some()
    {
        super::reclaim::reclaim_for_tick(args.root, floor);
    }
    // The page is once per episode (the episode file); the line is the
    // pass's own, so a dry run prints it from the drive below.
    let low = greenlift_programme::programme::disk_floor::tick(
        &state_dir,
        &greenlift_core::disk::StatvfsProbe,
        &watched_paths,
        floor,
        effects,
    );
    let watched = if args.dry_run {
        eprintln!("relais: --dry-run: the watch is skipped (it ends and resumes sessions)");
        Ok(CliOutcome::Accepted)
    } else {
        super::watch_command(&super::WatchArgs {
            slug: None,
            dir: None,
            end_dead: true,
            // Under the floor a dead session's claim is freed but nothing
            // is resumed.
            resume: low.is_none(),
            format: Format::Text,
        })
    };
    if let Some(signal) = interrupt::pending() {
        if let Err(error) = &watched {
            eprintln!("watch failed: {error}");
        }
        eprintln!("relais: interrupted after the watch; the drive did not run");
        return Ok(signal_outcome(signal));
    }
    // The tick tolerates a bad floor variable (`floor_or_default` said so):
    // it must keep guarding the disk, so it does not go through the strict
    // `drive_command`.
    let driven = drive_with(
        &DriveArgs {
            slug: None,
            root: args.root,
            dir: None,
            fetch: Fetch::Origin,
            dry_run: args.dry_run,
            format: Format::Text,
        },
        &SelfExec,
        (&greenlift_core::disk::StatvfsProbe, floor),
        &GhMainCi::in_state(&state_dir, interrupt_pending),
    );
    if !args.dry_run && interrupt::pending().is_none() {
        let cadence = if low.is_some() {
            Cadence::DiskLow
        } else {
            Cadence::Hourly
        };
        sweep_hourly(&state_dir, args.root, cadence);
    }
    let notified = notify(args);
    if let Some(signal) = interrupt::pending() {
        eprintln!("relais: interrupted; the tick stopped after its step");
        return Ok(signal_outcome(signal));
    }
    let ticked = tick_outcome(watched, driven);
    // A notify failure (a failed post, a refused webhook file) is the
    // tick's exit 1 only when watch and drive both did their part.
    match (ticked, notified) {
        (Ok(CliOutcome::Accepted), false) => Ok(CliOutcome::OperationalFailure),
        (ticked, _) => ticked,
    }
}

/// About once an hour (every 10 minutes while the disk is low): claim the
/// due time, reap every map's closed tickets, then start the hand sweep
/// detached for what that misses. A missing script is one stderr line,
/// never a tick failure.
fn sweep_hourly(state_dir: &Path, root: Option<&Path>, cadence: Cadence) {
    use greenlift_programme::programme::sweep_spawn::{self, Started};
    if !sweep_spawn::claim_due(state_dir, now_unix(), cadence) {
        return;
    }
    // A sweep that still runs keeps every worktree anyway: skip the reap.
    if !sweep_spawn::alive(state_dir) {
        let reaped = super::reap::reap_collect(&super::reap::ReapArgs {
            slug: None,
            dir: None,
            root,
            effects: Effects::Write,
            format: Format::Text,
        });
        super::reap::log_reap(state_dir, chrono::Utc::now(), &reaped);
    }
    let Some(script) = sweep_spawn::script() else {
        eprintln!("relais: sweep not started: HOME is not set; set RELAIS_SWEEP_SCRIPT");
        return;
    };
    match sweep_spawn::start(state_dir, &script, "python3") {
        Started::Skipped(why) => eprintln!("relais: sweep not started: {why}"),
        Started::Spawned(pid) => eprintln!(
            "relais: sweep started (pid {pid}); see sweep.log in the orchestrator directory"
        ),
        Started::Running => {}
    }
}

/// Runs notify after the drive; false when it failed. Skipped by
/// `--dry-run`, which writes nothing.
fn notify(args: &TickArgs<'_>) -> bool {
    if args.dry_run {
        return true;
    }
    match super::notify_command(&super::NotifyArgs {
        dry_run: false,
        digest: None,
        quiet: args.quiet,
        caller: super::Caller::Tick,
    }) {
        Ok(CliOutcome::Accepted) => true,
        Ok(_) => false,
        Err(error) => {
            eprintln!("notify failed: {error}");
            false
        }
    }
}

fn tick_outcome(
    watched: Result<CliOutcome, CliError>,
    driven: Result<CliOutcome, CliError>,
) -> Result<CliOutcome, CliError> {
    match (watched, driven) {
        (Ok(CliOutcome::Accepted), Ok(CliOutcome::Accepted)) => Ok(CliOutcome::Accepted),
        (Ok(CliOutcome::Accepted), Ok(drive)) => Ok(drive),
        (watch, Ok(drive)) => {
            match &watch {
                Err(error) => eprintln!("watch failed: {error}"),
                Ok(outcome) => eprintln!(
                    "watch ended with exit {}",
                    crate::cli::outcome::exit_code(outcome)
                ),
            }
            Ok(if drive == CliOutcome::Accepted {
                CliOutcome::OperationalFailure
            } else {
                drive
            })
        }
        (watch, Err(error)) => {
            if let Err(first) = watch {
                eprintln!("watch failed: {first}");
            }
            Err(error)
        }
    }
}

fn signal_outcome(signal: Interrupt) -> CliOutcome {
    match signal {
        Interrupt::Int => CliOutcome::Sigint,
        Interrupt::Term => CliOutcome::Sigterm,
    }
}

/// The suffix of a failed spawn's warning: a full disk is named, since the
/// attempt is kept (t43).
fn spawn_failure_cause(error: &std::io::Error) -> &'static str {
    if drive::run_disk_full(Some(error.to_string().as_bytes()), None) {
        " (disk_low: the attempt is kept)"
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_ticket_event_grants_that_ticket_and_a_map_event_none() {
        assert_eq!(event_grant("p", Some("t1")).as_deref(), Some("p/t1"));
        assert_eq!(event_grant("p", None), None);
    }

    #[test]
    fn a_pass_command_carries_the_passs_proof() {
        let command = pass_command(std::path::Path::new("relais"), &["programme".to_string()]);
        let proof = command
            .get_envs()
            .find(|(name, _)| *name == greenlift_programme::programme::drive::PASS_ENV)
            .and_then(|(_, value)| value);
        assert_eq!(proof, Some(std::ffi::OsStr::new("1")));
    }

    use super::*;
    use greenlift_programme::programme::model::Ticket;
    use std::cell::{Cell, RefCell};

    #[test]
    fn pass_fetch_reads_the_last_fetch_unless_a_map_is_named() {
        assert_eq!(pass_fetch(None, Fetch::Origin), Fetch::LastFetch);
        assert_eq!(pass_fetch(None, Fetch::LastFetch), Fetch::LastFetch);
        assert_eq!(pass_fetch(Some("s"), Fetch::Origin), Fetch::Origin);
        assert_eq!(pass_fetch(Some("s"), Fetch::LastFetch), Fetch::LastFetch);
    }

    fn ticket_with(id: &str, status: &str, handoff: &str) -> (String, Ticket) {
        let text = format!(
            "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"{status}\"\nblocked_by = []\n+++\n# T\n{handoff}"
        );
        let (ticket, _) = greenlift_programme::programme::parse::parse_ticket(id, &text);
        (id.to_string(), ticket.expect("ticket"))
    }

    /// t53: only an open ticket with no `held:` Handoff has its branches
    /// judged, and `parked_heads` keeps the same ones.
    #[test]
    fn only_parkable_tickets_have_their_branches_judged() {
        let tickets: BTreeMap<String, Ticket> = [
            ticket_with("open", "open", ""),
            ticket_with("held", "open", "## Handoff\n\nheld: waiting\n"),
            ticket_with("closed", "closed", "## Resolution\n\ngist: done\n"),
        ]
        .into();
        assert_eq!(
            parkable_ids(&tickets).into_iter().collect::<Vec<_>>(),
            ["open"]
        );
        let head = |ticket: &str| RefHead {
            ticket: ticket.into(),
            tip: "abc".into(),
            committed_unix: 1,
            merged: false,
        };
        let kept = parked_heads(vec![head("open"), head("held"), head("closed")], &tickets);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].ticket, "open");
    }

    fn entry(attempts: u32, network_retries: u32) -> Entry {
        Entry {
            session: "s1".to_string(),
            state: RunState::Started,
            kind: EventKind::Done,
            ticket: None,
            started_at: 7,
            pid: None,
            process_start: None,
            emitted: false,
            stale_said: false,
            attempts,
            failed_said: false,
            earlier: Vec::new(),
            network_retries,
            preview_relaunch: false,
            drift_said: false,
            drift_hold: false,
            left_checked: false,
            waits: 0,
        }
    }

    #[test]
    fn a_full_disk_spawn_failure_warns_with_the_disk_low_suffix() {
        let error = std::io::Error::other("No space left on device (os error 28)");
        assert_eq!(
            spawn_failure_cause(&error),
            " (disk_low: the attempt is kept)"
        );
    }

    #[test]
    fn an_ordinary_spawn_failure_warns_without_the_suffix() {
        let error = std::io::Error::from(std::io::ErrorKind::NotFound);
        assert_eq!(spawn_failure_cause(&error), "");
    }

    #[test]
    fn next_attempt_counts_a_first_run_a_free_retry_a_counted_retry_and_a_rerun() {
        assert_eq!(
            next_attempt(None, Decision::Run, RetryCost::Counted),
            (1, Vec::new(), 0)
        );
        let last = entry(2, 1);
        let (attempts, earlier, network) =
            next_attempt(Some(&last), Decision::Retry, RetryCost::Free);
        assert_eq!(
            (attempts, network, earlier.len(), earlier[0].network),
            (2, 2, 1, true)
        );
        let (attempts, earlier, network) =
            next_attempt(Some(&last), Decision::Retry, RetryCost::Counted);
        assert_eq!(
            (attempts, network, earlier.len(), earlier[0].network),
            (3, 1, 1, false)
        );
        assert_eq!(
            next_attempt(Some(&last), Decision::Run, RetryCost::Counted),
            (2, Vec::new(), 1)
        );
    }

    #[test]
    fn a_rerun_keeps_the_old_run_in_earlier_and_counts_toward_the_day() {
        let mut last = entry(3, 5);
        last.started_at = 50;
        let (attempts, earlier, network) =
            next_attempt(Some(&last), Decision::Rerun, RetryCost::Counted);
        assert_eq!(
            (attempts, network, earlier.len(), earlier[0].network),
            (1, 0, 1, false)
        );
        let mut map = BTreeMap::new();
        let mut next = entry(attempts, network);
        next.earlier = earlier;
        next.started_at = 90;
        map.insert("k".to_string(), next);
        assert_eq!(drive::runs_in_day(&map, 100, EventKind::Done), 2);
    }

    #[test]
    fn a_wait_answer_reads_from_the_result_file_and_a_person_answer_does_not() {
        let dir = std::env::temp_dir().join(format!("relais-t45-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |session: &str, answer: &str| {
            let body = json!({"is_error": false, "session_id": session, "result": answer});
            std::fs::write(record::result_path(&dir, session), body.to_string()).unwrap();
        };
        let mut waiting = entry(1, 0);
        waiting.session = "w".into();
        waiting.started_at = 0;
        write("w", "checked\nHELD wait: CI pending");
        let mut person = entry(1, 0);
        person.session = "p".into();
        person.started_at = 0;
        write("p", "HELD person: sudo");
        let day = 24 * 3600;
        let due = |entry: &Entry, at: i64| drive::wait_due(entry, hold_class_of(entry, &dir), at);
        assert!(!due(&waiting, 3599));
        assert!(due(&waiting, 3600));
        assert!(!due(&person, 100 * day));
        waiting.waits = drive::WAIT_RERUNS_MAX;
        assert!(!due(&waiting, 100 * day));
        assert!(!drive::wait_pending(
            &waiting,
            hold_class_of(&waiting, &dir)
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn skip_reason_names_a_working_tree_map_and_passes_an_approved_one_from_a_ref() {
        let (map, _) = greenlift_programme::programme::parse::parse_map(
            "+++\nstatus = \"approved\"\napproved = \"2026-12-01\"\n+++\n## Destination\nx\n",
        );
        assert_eq!(
            skip_reason(&map, None, &Source::WorkingTree, "p").as_deref(),
            Some("local programme work in the checkout of p: land or push it")
        );
        let proposed = greenlift_programme::programme::parse::parse_map(
            "+++\nstatus = \"proposed\"\n+++\n## Destination\nx\n",
        )
        .0;
        assert!(skip_reason(&proposed, None, &Source::WorkingTree, "p")
            .is_some_and(|reason| reason.starts_with("map is proposed")));
        assert_eq!(
            skip_reason(&map, None, &Source::Ref("origin/main".into()), "p"),
            None
        );
    }

    /// Answers every command with exit 0, and raises the interrupt once the
    /// command named `at` has run.
    struct Interrupting<'a> {
        at: &'a str,
        raised: Cell<bool>,
        calls: RefCell<Vec<String>>,
    }

    impl Relais for Interrupting<'_> {
        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            let name = args.get(1).cloned().unwrap_or_default();
            if name == self.at {
                self.raised.set(true);
            }
            let stdout = if name == "capacity" {
                r#"{"free":2}"#.to_string()
            } else {
                String::new()
            };
            self.calls.borrow_mut().push(name);
            Ok(Ran {
                code: 0,
                stdout,
                stderr: String::new(),
            })
        }
    }

    fn calls_when_interrupted_after(at: &str) -> Vec<String> {
        let relais = Interrupting {
            at,
            raised: Cell::new(false),
            calls: RefCell::new(Vec::new()),
        };
        let interrupted = || relais.raised.get();
        let mut report = Report::default();
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let mut pass = Pass {
            gate: &gate,
            repo: "alpha".to_string(),
            slug: "p",
            dry_run: false,
            relais: &relais,
            interrupted: &interrupted,
            state_dir: PathBuf::new(),
            own_dir: PathBuf::new(),
            store_path: PathBuf::new(),
            events: Store::default(),
            pass_session: "pass".to_string(),
            dir_arg: "d".to_string(),
            now: 0,
            open: BTreeSet::new(),
            titles: BTreeMap::new(),
            closed: BTreeSet::new(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            ready: vec!["t1".to_string(), "t2".to_string()],
            unlaunched: BTreeSet::new(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk::default(),
            ended: Vec::new(),
            budget: PassBudget::default(),
            main_red: None,
            report: &mut report,
        };
        pass.start_ready().expect("the pass runs");
        pass.release_unlaunched();
        relais.calls.into_inner()
    }

    #[derive(PartialEq)]
    enum PassMode {
        Live,
        DryRun,
    }

    /// Runs `start_ready` for two ready tickets against `Recording` (capacity
    /// answers free 5) with `pass.log` in `own_dir`; the file's text.
    fn pass_log_after_start_ready(mode: PassMode) -> String {
        let relais = Recording {
            launches: String::new(),
            calls: RefCell::new(Vec::new()),
        };
        pass_log_with(&relais, mode).1
    }

    /// `start_ready`'s result and the `pass.log` text, against `relais`.
    fn pass_log_with(relais: &dyn Relais, mode: PassMode) -> (Result<(), CliError>, String) {
        let own_dir = greenlift_core::test_support::short_temp_dir("f109-pass-log");
        let mut report = Report::default();
        let result = on_pass(
            relais,
            mode,
            (own_dir.to_path_buf(), PathBuf::new()),
            &mut report,
            |pass: &mut Pass<'_>| pass.start_ready(),
        );
        (
            result,
            std::fs::read_to_string(own_dir.join("pass.log")).unwrap_or_default(),
        )
    }

    /// Runs `step` on a pass over two ready tickets against `relais`, with
    /// `own_dir` and `state_dir` as given.
    fn on_pass(
        relais: &dyn Relais,
        mode: PassMode,
        (own_dir, state_dir): (PathBuf, PathBuf),
        report: &mut Report,
        step: impl FnOnce(&mut Pass<'_>) -> Result<(), CliError>,
    ) -> Result<(), CliError> {
        let interrupted = || false;
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let mut pass = Pass {
            gate: &gate,
            repo: "alpha".to_string(),
            slug: "p",
            dry_run: mode == PassMode::DryRun,
            relais,
            interrupted: &interrupted,
            state_dir,
            own_dir,
            store_path: PathBuf::new(),
            events: Store::default(),
            pass_session: "pass".to_string(),
            dir_arg: "d".to_string(),
            now: 0,
            open: BTreeSet::new(),
            titles: BTreeMap::new(),
            closed: BTreeSet::new(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            ready: vec!["t1".to_string(), "t2".to_string()],
            unlaunched: BTreeSet::new(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk::default(),
            ended: Vec::new(),
            budget: PassBudget::default(),
            main_red: None,
            report,
        };
        step(&mut pass)
    }

    /// A relais whose `claim` cannot run: the capacity answer still comes.
    struct ClaimFails;

    impl Relais for ClaimFails {
        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            match args.get(1).map(String::as_str) {
                Some("claim") => Err(std::io::Error::other("no relais")),
                _ => Ok(Ran {
                    code: 0,
                    stdout: r#"{"free":2}"#.to_string(),
                    stderr: String::new(),
                }),
            }
        }
    }

    /// f200: capacity answers free 7, `claim` refuses (so nothing starts),
    /// every call recorded whole.
    struct Budgeted(RefCell<Vec<Vec<String>>>);

    impl Relais for Budgeted {
        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            self.0.borrow_mut().push(args.to_vec());
            let (code, stdout) = match args.get(1).map(String::as_str) {
                Some("capacity") => (0, r#"{"free":7}"#.to_string()),
                Some("claim") => (1, String::new()),
                _ => (0, String::new()),
            };
            Ok(Ran {
                code,
                stdout,
                stderr: "taken\n".to_string(),
            })
        }
    }

    const GB: u64 = 1_000_000_000;
    const GIB: u64 = 1024 * 1024 * 1024;

    /// One live `start_ready` over 7 ready tickets of repository `k` with
    /// `free` bytes free over a 20 GiB floor, in `state`: the calls made and
    /// the report lines.
    fn footprint_pass(state: &Path, free: u64) -> (Vec<Vec<String>>, Vec<String>) {
        let relais = Budgeted(RefCell::new(Vec::new()));
        let interrupted = || false;
        let mut report = Report::default();
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let mut pass = Pass {
            gate: &gate,
            repo: "happier".to_string(),
            slug: "p",
            dry_run: false,
            relais: &relais,
            interrupted: &interrupted,
            state_dir: state.to_path_buf(),
            own_dir: state.join("own"),
            store_path: PathBuf::new(),
            events: Store::default(),
            pass_session: "pass".to_string(),
            dir_arg: "d".to_string(),
            now: chrono::Utc::now().timestamp(),
            open: BTreeSet::new(),
            titles: BTreeMap::new(),
            closed: BTreeSet::new(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            ready: (1..=7).map(|n| format!("f0{n}")).collect(),
            unlaunched: BTreeSet::new(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk {
                repo_key: Some("k".into()),
                repo_dir: PathBuf::new(),
                free: Some(free),
                floor: 20 * GIB,
            },
            ended: Vec::new(),
            budget: PassBudget::default(),
            main_red: None,
            report: &mut report,
        };
        pass.start_ready().expect("the pass runs");
        let calls = relais.0.into_inner();
        (calls, report.lines.clone())
    }

    /// A 7 GB measure of a closed ticket's worktree, to seed a footprint.
    fn seed(branch: &str) -> worktree_budget::NewMeasure {
        worktree_budget::NewMeasure {
            source: worktree_budget::MeasureSource::Reap(branch.into()),
            bytes: 7 * GB,
        }
    }

    #[test]
    fn dependencies_are_given_back_a_day_after_the_session_and_never_while_one_runs() {
        let now = 1_000_000;
        let ended = |ticket: &str, ago: i64| EndedSession {
            ticket: ticket.into(),
            session: format!("s-{ticket}"),
            at: now - ago,
        };
        let hour = 3600;
        let all = [
            ended("t23", 23 * hour),
            ended("t25", 25 * hour),
            ended("again", 25 * hour),
        ];
        let running: BTreeSet<String> = ["again".to_string()].into();
        let picked = give_back_candidates(&all, &running, now);
        assert_eq!(picked, ["t25".to_string()].into());
    }

    fn capacity_ready(calls: &[Vec<String>]) -> Option<String> {
        let capacity = calls.iter().find(|call| call[1] == "capacity")?;
        let at = capacity.iter().position(|arg| arg == "--ready")?;
        capacity.get(at + 1).cloned()
    }

    fn claims(calls: &[Vec<String>]) -> usize {
        calls.iter().filter(|call| call[1] == "claim").count()
    }

    fn budget_events(state: &Path) -> usize {
        std::fs::read_to_string(
            greenlift_programme::programme::orchestrator::dir(state).join("events.jsonl"),
        )
        .unwrap_or_default()
        .lines()
        .filter(|line| line.contains("\"worktree_budget\""))
        .count()
    }

    #[test]
    fn the_replay_of_2026_12_13_starts_nothing_and_says_why_once() {
        // 7 ready happier tickets, a 7 GB footprint, 27 GB free over a 20 GiB
        // floor (21.47 GB): no worktree fits.
        let state = greenlift_core::test_support::short_temp_dir("f200-replay");
        worktree_budget::record(&state, "k", &[seed("prog/p/old")], 1).expect("seed");
        let (calls, lines) = footprint_pass(&state, 27 * GB);
        assert_eq!(claims(&calls), 0, "{calls:?}");
        assert_eq!(
            capacity_ready(&calls).as_deref(),
            Some("0"),
            "no demand published"
        );
        assert!(
            lines.iter().any(|line| line.starts_with(
                "worktree budget: happier allows 0 more (free 25.1 GiB, floor 20.0 GiB, footprint 6.5 GiB, in flight 0); starting 0 of 7 ready"
            )),
            "{lines:?}"
        );
        assert_eq!(budget_events(&state), 1);
        let log = std::fs::read_to_string(state.join("own/pass.log")).expect("pass.log");
        assert!(log.contains("launched=0 budget=0"), "{log}");
        // The second pass of the same episode pages nothing more.
        footprint_pass(&state, 27 * GB);
        assert_eq!(budget_events(&state), 1);
        // Room again: the marker clears, and the next cap is a new episode.
        let (calls, _) = footprint_pass(&state, 100 * GB);
        assert_eq!(claims(&calls), 7);
        assert!(!state.join("own/worktree_budget").exists());
    }

    #[test]
    fn a_session_in_flight_in_another_map_reserves_its_footprint() {
        let state = greenlift_core::test_support::short_temp_dir("f200-inflight");
        worktree_budget::record(&state, "k", &[seed("prog/q/old")], 1).expect("seed");
        let running = record::LaunchRecord {
            version: record::RECORD_VERSION,
            repo: "happier".into(),
            repo_key: "k".into(),
            slug: "other-map".into(),
            ticket: "t1".into(),
            session: "0a000000-0000-4000-8000-0000000000f2".into(),
            driver: "d".into(),
            pid: Some(std::process::id()),
            started: None,
            launcher_pid: None,
            launched_at: chrono::Utc::now().timestamp(),
            actor: false,
            resume: None,
            heartbeat: None,
            claimed_at: None,
        };
        record::write(&record::launches_dir(&state), &running).expect("record");
        // 45 GB - 21.47 GB = 23.5 GB holds 3; one is in flight.
        let (calls, _) = footprint_pass(&state, 45 * GB);
        assert_eq!(claims(&calls), 2, "{calls:?}");
        assert_eq!(capacity_ready(&calls).as_deref(), Some("2"));
    }

    #[test]
    fn with_no_footprint_the_budget_is_off() {
        let state = greenlift_core::test_support::short_temp_dir("f200-off");
        let (calls, lines) = footprint_pass(&state, 27 * GB);
        assert_eq!(claims(&calls), 7);
        assert_eq!(capacity_ready(&calls).as_deref(), Some("7"));
        assert!(!lines.iter().any(|line| line.starts_with("worktree budget")));
        let log = std::fs::read_to_string(state.join("own/pass.log")).expect("pass.log");
        assert!(log.contains("budget=off"), "{log}");
        assert_eq!(budget_events(&state), 0);
    }

    fn git_in(dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(["-c", "core.hooksPath=/dev/null"])
            .args(args)
            .current_dir(dir)
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn an_ended_session_sets_the_footprint_once_so_the_next_pass_is_capped() {
        // The cold start of 2026-12-13: nothing closed, nothing measured yet,
        // a held ticket's worktree on disk.
        let root = greenlift_core::test_support::short_temp_dir("f200-cold");
        let repo = root.join("repo");
        std::fs::create_dir_all(&repo).expect("repo");
        git_in(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "a\n").expect("write");
        git_in(&repo, &["add", "a.txt"]);
        git_in(&repo, &["commit", "-q", "-m", "a"]);
        let worktree = root.join("wt");
        git_in(
            &repo,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "prog/p/f05",
                worktree.to_str().expect("utf8"),
            ],
        );
        std::fs::create_dir_all(worktree.join("node_modules/x")).expect("modules");
        std::fs::write(
            worktree.join("node_modules/x/big.js"),
            vec![b'x'; 64 * 1024],
        )
        .expect("big");
        let state = root.join("state");
        let interrupted = || false;
        let relais = Budgeted(RefCell::new(Vec::new()));
        let mut report = Report::default();
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let now = chrono::Utc::now().timestamp();
        let mut pass = Pass {
            gate: &gate,
            repo: "happier".to_string(),
            slug: "p",
            dry_run: false,
            relais: &relais,
            interrupted: &interrupted,
            state_dir: state.clone(),
            own_dir: state.join("own"),
            store_path: PathBuf::new(),
            events: Store::default(),
            pass_session: "pass".to_string(),
            dir_arg: "d".to_string(),
            now,
            open: BTreeSet::new(),
            titles: BTreeMap::new(),
            closed: BTreeSet::new(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            ready: Vec::new(),
            unlaunched: BTreeSet::new(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk {
                repo_key: Some("k".into()),
                repo_dir: repo.clone(),
                free: Some(GB),
                floor: 0,
            },
            ended: vec![EndedSession {
                ticket: "f05".into(),
                session: "s1".into(),
                at: now - 60,
            }],
            budget: PassBudget::default(),
            main_red: None,
            report: &mut report,
        };
        pass.measure_and_give_back(&repo);
        let store = worktree_budget::Footprints::read(&state);
        let footprint = store.footprint("k").expect("measured");
        assert!(footprint >= 64 * 1024, "{footprint}");
        assert!(store.seen("k", "session:s1"));
        // Seen: a second pass walks nothing more and records nothing new.
        pass.measure_and_give_back(&repo);
        let again = worktree_budget::Footprints::read(&state);
        assert_eq!(again.repos["k"].measures.len(), 1);
        // Ended 60 s ago: under the give-back delay, its modules stay.
        assert!(worktree.join("node_modules/x/big.js").exists());
        // The next start is capped by that footprint: room for one more.
        pass.disk.free = Some(footprint + footprint / 2);
        pass.ready = (1..=3).map(|n| format!("f1{n}")).collect();
        pass.start_ready().expect("the pass runs");
        drop(pass);
        let calls = relais.0.into_inner();
        assert_eq!(claims(&calls), 1, "{calls:?}");
        assert_eq!(capacity_ready(&calls).as_deref(), Some("1"));
        assert!(
            report
                .lines
                .iter()
                .any(|line| line.starts_with("worktree budget: happier allows 1 more")),
            "{:?}",
            report.lines
        );
    }

    /// Real git and lsof; the push gate is `env GIT_TERMINAL_PROMPT=0 greengate
    /// land ...`, stood in for by a push of HEAD.
    struct PushingGate;

    impl reap::Runner for PushingGate {
        fn run(
            &self,
            program: &str,
            args: &[&str],
            cwd: &Path,
            wall: std::time::Duration,
        ) -> Result<reap::Out, String> {
            if program == "lsof" {
                return Ok(reap::Out {
                    code: 1,
                    stdout: String::new(),
                    stderr: String::new(),
                });
            }
            if program == "env" {
                assert_eq!(
                    args.get(1..),
                    Some(&["greengate", "land", "--detach", "--json"][..])
                );
                git_in(cwd, &["push", "-q", "origin", "HEAD:refs/heads/prog/p/f05"]);
                return Ok(reap::Out {
                    code: 0,
                    stdout: "{}".into(),
                    stderr: String::new(),
                });
            }
            reap::Real.run(program, args, cwd, wall)
        }
    }

    #[test]
    fn an_ended_launch_with_no_report_and_one_unpushed_commit_is_pushed_by_the_pass() {
        let root = greenlift_core::test_support::short_temp_dir("f208-pass");
        let origin = root.join("origin.git");
        let repo = root.join("repo");
        std::fs::create_dir_all(&origin).expect("origin");
        git_in(&origin, &["init", "-q", "--bare", "-b", "main"]);
        std::fs::create_dir_all(&repo).expect("repo");
        git_in(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "a\n").expect("write");
        git_in(&repo, &["add", "a.txt"]);
        git_in(&repo, &["commit", "-q", "-m", "a"]);
        git_in(
            &repo,
            &["remote", "add", "origin", origin.to_str().expect("utf8")],
        );
        git_in(&repo, &["push", "-q", "origin", "main"]);
        git_in(&repo, &["fetch", "-q", "origin"]);
        let worktree = root.join("wt");
        git_in(
            &repo,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "prog/p/f05",
                worktree.to_str().expect("utf8"),
                "origin/main",
            ],
        );
        std::fs::write(worktree.join("b.txt"), "b\n").expect("write");
        git_in(&worktree, &["add", "b.txt"]);
        git_in(&worktree, &["commit", "-q", "-m", "b"]);
        let state = root.join("state");
        let interrupted = || false;
        let relais = Budgeted(RefCell::new(Vec::new()));
        let mut report = Report::default();
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let now = chrono::Utc::now().timestamp();
        let mut pass = Pass {
            gate: &gate,
            repo: "relais".to_string(),
            slug: "p",
            dry_run: true,
            relais: &relais,
            interrupted: &interrupted,
            state_dir: state.clone(),
            own_dir: state.join("own"),
            store_path: PathBuf::new(),
            events: Store::default(),
            pass_session: "pass".to_string(),
            dir_arg: "d".to_string(),
            now,
            open: BTreeSet::new(),
            titles: BTreeMap::new(),
            closed: BTreeSet::new(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            ready: Vec::new(),
            unlaunched: BTreeSet::new(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk {
                repo_key: Some("k".into()),
                repo_dir: repo.clone(),
                free: Some(GB),
                floor: 0,
            },
            ended: vec![EndedSession {
                ticket: "f05".into(),
                session: "s1".into(),
                at: now - 60,
            }],
            budget: PassBudget::default(),
            main_red: None,
            report: &mut report,
        };
        let wall = std::time::Duration::from_secs(60);
        let branch = |dir: &Path| {
            Command::new("git")
                .args(["rev-parse", "--verify", "-q", "refs/heads/prog/p/f05"])
                .current_dir(dir)
                .output()
                .expect("git runs")
                .status
                .success()
        };
        // A dry run pushes nothing and writes no marker.
        pass.push_ended_with(&PushingGate, wall);
        assert!(!branch(&origin));
        pass.dry_run = false;
        pass.push_ended_with(&PushingGate, wall);
        assert!(branch(&origin), "the branch reads on origin");
        let events = std::fs::read_to_string(
            greenlift_programme::programme::orchestrator::dir(&state).join("events.jsonl"),
        )
        .expect("events");
        assert!(events.contains("\"kind\":\"pushed\""), "{events}");
        drop(pass);
        assert!(
            report
                .lines
                .iter()
                .any(|line| line.starts_with("pushed f05 ")),
            "{:?}",
            report.lines
        );
    }

    /// Real git and a lsof that finds nothing; the push gate refuses.
    struct RefusingGate(std::cell::Cell<u32>);

    impl reap::Runner for RefusingGate {
        fn run(
            &self,
            program: &str,
            args: &[&str],
            cwd: &Path,
            wall: std::time::Duration,
        ) -> Result<reap::Out, String> {
            match program {
                "lsof" => Ok(reap::Out {
                    code: 1,
                    stdout: String::new(),
                    stderr: String::new(),
                }),
                "env" => {
                    self.0.set(self.0.get() + 1);
                    Ok(reap::Out {
                        code: 1,
                        stdout: String::new(),
                        stderr: "gate said no\n".into(),
                    })
                }
                _ => reap::Real.run(program, args, cwd, wall),
            }
        }
    }

    #[test]
    fn a_refused_gate_holds_one_ticket_a_pass_with_its_reason_and_the_second_waits() {
        let root = greenlift_core::test_support::short_temp_dir("f208-refused");
        let origin = root.join("origin.git");
        let repo = root.join("repo");
        std::fs::create_dir_all(&origin).expect("origin");
        git_in(&origin, &["init", "-q", "--bare", "-b", "main"]);
        std::fs::create_dir_all(&repo).expect("repo");
        git_in(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "a\n").expect("write");
        git_in(&repo, &["add", "a.txt"]);
        git_in(&repo, &["commit", "-q", "-m", "a"]);
        git_in(
            &repo,
            &["remote", "add", "origin", origin.to_str().expect("utf8")],
        );
        git_in(&repo, &["push", "-q", "origin", "main"]);
        git_in(&repo, &["fetch", "-q", "origin"]);
        for id in ["f05", "f06"] {
            let worktree = root.join(id);
            git_in(
                &repo,
                &[
                    "worktree",
                    "add",
                    "-q",
                    "-b",
                    &format!("prog/p/{id}"),
                    worktree.to_str().expect("utf8"),
                    "origin/main",
                ],
            );
            std::fs::write(worktree.join("b.txt"), "b\n").expect("write");
            git_in(&worktree, &["add", "b.txt"]);
            git_in(&worktree, &["commit", "-q", "-m", "b"]);
        }
        let state = root.join("state");
        let interrupted = || false;
        let relais = Budgeted(RefCell::new(Vec::new()));
        let mut report = Report::default();
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let now = chrono::Utc::now().timestamp();
        let mut pass = Pass {
            gate: &gate,
            repo: "relais".to_string(),
            slug: "p",
            dry_run: true,
            relais: &relais,
            interrupted: &interrupted,
            state_dir: state.clone(),
            own_dir: state.join("own"),
            store_path: PathBuf::new(),
            events: Store::default(),
            pass_session: "pass".to_string(),
            dir_arg: "d".to_string(),
            now,
            open: BTreeSet::new(),
            titles: BTreeMap::new(),
            closed: BTreeSet::new(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            ready: Vec::new(),
            unlaunched: BTreeSet::new(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk {
                repo_key: Some("k".into()),
                repo_dir: repo.clone(),
                free: Some(GB),
                floor: 0,
            },
            ended: vec![
                EndedSession {
                    ticket: "f05".into(),
                    session: "s1".into(),
                    at: now - 60,
                },
                EndedSession {
                    ticket: "f06".into(),
                    session: "s2".into(),
                    at: now - 60,
                },
            ],
            budget: PassBudget::default(),
            main_red: None,
            report: &mut report,
        };
        let wall = std::time::Duration::from_secs(60);
        let refusing = RefusingGate(std::cell::Cell::new(0));
        pass.dry_run = true;
        pass.push_ended_with(&refusing, wall);
        assert_eq!(refusing.0.get(), 0, "a dry run runs no gate");
        assert!(!pass.push_markers().exists(), "a dry run writes no marker");
        pass.dry_run = false;
        pass.push_ended_with(&refusing, wall);
        assert_eq!(refusing.0.get(), 1, "one attempt a pass");
        // The next pass skips the held head (its marker) and tries the second.
        pass.push_ended_with(&refusing, wall);
        assert_eq!(refusing.0.get(), 2);
        pass.push_ended_with(&refusing, wall);
        assert_eq!(refusing.0.get(), 2, "both heads are held for the hour");
        let events = std::fs::read_to_string(
            greenlift_programme::programme::orchestrator::dir(&state).join("events.jsonl"),
        )
        .expect("events");
        assert_eq!(
            events.matches("\"kind\":\"push_failed\"").count(),
            2,
            "{events}"
        );
        assert!(events.contains("gate said no"), "{events}");
        drop(pass);
        assert!(
            report
                .lines
                .iter()
                .any(|line| line.starts_with("held, push failed: f05: ")),
            "{:?}",
            report.lines
        );
    }

    #[test]
    fn a_failing_claim_still_logs_the_capacity_answer() {
        let (result, log) = pass_log_with(&ClaimFails, PassMode::Live);
        assert!(result.is_err());
        assert!(
            log.lines().any(|line| line
                .ends_with("capacity ready=2 free=2 demand=0 cushion=0 launched=0 budget=off")),
            "{log}"
        );
    }

    #[test]
    fn a_live_pass_logs_its_capacity_answer_and_a_dry_run_does_not() {
        let log = pass_log_after_start_ready(PassMode::Live);
        assert!(
            log.lines().any(|line| line
                .ends_with("capacity ready=2 free=5 demand=0 cushion=0 launched=2 budget=off")),
            "{log}"
        );
        assert_eq!(pass_log_after_start_ready(PassMode::DryRun), "");
    }

    #[test]
    fn capacity_line_names_the_answer() {
        let answer: CapacityAnswer = serde_json::from_str(
            r#"{"free":0,"demand":1,"cushion":1,"yielded_to":["a","b"],"pools":[]}"#,
        )
        .expect("parses");
        assert_eq!(
            capacity_line(3, &answer, 0, None),
            "capacity ready=3 free=0 demand=1 cushion=1 launched=0 yielded=a,b budget=off"
        );
        let bare: CapacityAnswer = serde_json::from_str(r#"{"free":2}"#).expect("parses");
        assert_eq!(
            capacity_line(2, &bare, 2, Some(4)),
            "capacity ready=2 free=2 demand=0 cushion=0 launched=2 budget=4"
        );
    }

    /// Answers every command with exit 0 and records each one whole;
    /// `launches` answers with the rows it is given.
    struct Recording {
        launches: String,
        calls: RefCell<Vec<Vec<String>>>,
    }

    impl Relais for Recording {
        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            let name = args.get(1).cloned().unwrap_or_default();
            let stdout = match name.as_str() {
                "capacity" => r#"{"free":5}"#.to_string(),
                "launches" => self.launches.clone(),
                "frontier" => "[]".to_string(),
                _ => String::new(),
            };
            self.calls.borrow_mut().push(args.to_vec());
            Ok(Ran {
                code: 0,
                stdout,
                stderr: String::new(),
            })
        }
    }

    fn opus_floor() -> budget::Resolved {
        budget::Resolved::of(
            Some((
                &budget::Overrides {
                    model_floor: Some(budget::ModelFloor::Opus),
                    never: false,
                },
                "docs/programmes/p/t2.md",
            )),
            None,
        )
    }

    /// A pass over `ready` at `step`, with t2 floored at opus, whose
    /// `launches` answers `launches`; returns the calls and the events.
    fn budget_pass(
        name: &str,
        step: budget::Step,
        ready: &[&str],
        launches: &str,
        store: Store,
    ) -> (Vec<Vec<String>>, Vec<Value>, Store) {
        let temp = greenlift_core::test_support::short_temp_dir(name);
        let state = temp.to_path_buf();
        let relais = Recording {
            launches: launches.to_string(),
            calls: RefCell::new(Vec::new()),
        };
        let interrupted = || false;
        let mut report = Report::default();
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let mut pass = Pass {
            gate: &gate,
            repo: "alpha".to_string(),
            slug: "p",
            dry_run: false,
            relais: &relais,
            interrupted: &interrupted,
            state_dir: state.clone(),
            own_dir: state.join("own"),
            store_path: state.join("events.json"),
            events: store,
            pass_session: "pass".to_string(),
            dir_arg: "d".to_string(),
            now: 0,
            open: ["t1", "t2", "t3"].map(str::to_string).into(),
            closed: BTreeSet::new(),
            titles: BTreeMap::new(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            ready: ready.iter().map(|id| id.to_string()).collect(),
            unlaunched: BTreeSet::new(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk::default(),
            ended: Vec::new(),
            budget: PassBudget {
                day: "2026-12-08".into(),
                step,
                tickets: [("t2".to_string(), opus_floor())].into(),
                map: budget::Resolved::default(),
                relaunch: Vec::new(),
            },
            main_red: None,
            report: &mut report,
        };
        pass.read_launches().expect("launches");
        pass.read_frontier().expect("frontier");
        pass.start_ready().expect("the pass runs");
        let pending = pass.pending.len();
        let store = pass.events.clone();
        let events = std::fs::read_to_string(
            greenlift_programme::programme::orchestrator::events_path(&state),
        )
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).expect("json"))
        .chain((pending > 0).then(|| json!({"kind": "pending_event"})))
        .collect();
        (relais.calls.into_inner(), events, store)
    }

    fn parked(ticket: &str, tip: &str, merged: bool, at: i64) -> RefHead {
        RefHead {
            ticket: ticket.into(),
            tip: tip.into(),
            committed_unix: at,
            merged,
        }
    }

    /// What one `read_stranded` left in the pass.
    struct Stranded {
        keys: Vec<String>,
        evented: BTreeSet<String>,
        listed: BTreeSet<String>,
        lines: Vec<String>,
    }

    /// One `read_stranded` over `heads` at day 10, with t2 running, t3
    /// evented, `over` launches ended and `relaunch` budget relaunches.
    fn stranded_pass_with(
        heads: Vec<RefHead>,
        store: Store,
        over: Vec<(String, String, i64)>,
        relaunch: Vec<String>,
    ) -> Stranded {
        let temp = greenlift_core::test_support::short_temp_dir("stranded");
        let state = temp.to_path_buf();
        let relais = Recording {
            launches: "[]".to_string(),
            calls: RefCell::new(Vec::new()),
        };
        let interrupted = || false;
        let mut report = Report::default();
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let mut pass = Pass {
            gate: &gate,
            repo: "alpha".to_string(),
            slug: "p",
            dry_run: false,
            relais: &relais,
            interrupted: &interrupted,
            state_dir: state.clone(),
            own_dir: state.join("own"),
            store_path: state.join("events.json"),
            events: store,
            pass_session: "pass".to_string(),
            dir_arg: "d".to_string(),
            now: 10 * 86_400,
            open: ["t1", "t2", "t3", "t4", "t5", "t6"]
                .map(str::to_string)
                .into(),
            closed: BTreeSet::new(),
            titles: BTreeMap::new(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: ["t2".to_string()].into(),
            evented: ["t3".to_string()].into(),
            listed: BTreeSet::new(),
            parked: heads,
            pending: Vec::new(),
            ready: Vec::new(),
            unlaunched: BTreeSet::new(),
            over,
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk::default(),
            ended: Vec::new(),
            budget: PassBudget {
                relaunch,
                ..PassBudget::default()
            },
            main_red: None,
            report: &mut report,
        };
        pass.read_stranded();
        Stranded {
            keys: pass.pending.iter().map(|event| event.key.clone()).collect(),
            evented: pass.evented.clone(),
            listed: pass.listed.clone(),
            lines: pass.report.lines.clone(),
        }
    }

    fn stranded_pass(heads: Vec<RefHead>, store: Store) -> Stranded {
        stranded_pass_with(heads, store, Vec::new(), Vec::new())
    }

    #[test]
    fn a_stranded_branch_makes_one_event_and_its_ticket_leaves_the_frontier() {
        let old = 5 * 86_400;
        let heads = vec![
            parked("t1", "aaa", false, old),
            parked("t2", "bbb", false, old), // a session runs it
            parked("t3", "ccc", false, old), // an event already holds it
            parked("t4", "ddd", true, old),  // merged, ticket still open
            parked("t5", "eee", false, 10 * 86_400 - 60), // recent: none
        ];
        let seen = stranded_pass(heads, Store::default());
        assert_eq!(seen.lines, ["stranded: 2 ticket(s) -> events"]);
        assert_eq!(seen.keys, ["stranded:t1:aaa", "stranded:t4:ddd"]);
        assert!(seen.evented.contains("t1") && seen.evented.contains("t4"));
        assert!(!seen.evented.contains("t5"));
        // Every head stays listed, so its entry outlives the week.
        assert!(seen.listed.contains("stranded:t3:ccc") && seen.listed.contains("stranded:t5:eee"));
    }

    #[test]
    fn a_recent_launch_or_a_budget_relaunch_makes_no_event() {
        let old = 5 * 86_400;
        let heads = vec![
            parked("t1", "aaa", false, old),
            parked("t4", "ddd", false, old),
            parked("t5", "eee", false, old),
        ];
        let over = vec![
            ("s1".to_string(), "t1".to_string(), 10 * 86_400 - 3_600),
            ("s2".to_string(), "t5".to_string(), 2 * 86_400),
        ];
        let seen = stranded_pass_with(heads, Store::default(), over, vec!["t4".to_string()]);
        // t1: launched an hour ago; t4: starts again today; t5: launched long ago.
        assert_eq!(seen.keys, ["stranded:t5:eee"]);
        assert!(!seen.evented.contains("t1") && !seen.evented.contains("t4"));
    }

    #[test]
    fn the_same_head_makes_no_second_event_once_its_run_is_on_record() {
        let mut store = Store::default();
        let mut ended = entry(drive::MAX_ATTEMPTS, 0);
        ended.kind = EventKind::Ended;
        ended.ticket = Some("t1".into());
        store.events.insert("stranded:t1:aaa".into(), ended);
        let seen = stranded_pass(vec![parked("t1", "aaa", false, 86_400)], store);
        // The given-up line is the only one: no new `stranded:` summary.
        assert!(seen.lines.iter().all(|line| !line.starts_with("stranded:")));
        assert!(seen.keys.is_empty());
        assert!(
            seen.evented.contains("t1"),
            "the ticket still is the event's"
        );
    }

    #[test]
    fn a_listed_stranded_key_is_kept_past_the_week_and_an_unlisted_one_is_not() {
        let mut ended = entry(drive::MAX_ATTEMPTS, 0);
        ended.kind = EventKind::Ended;
        ended.started_at = 0;
        let now = 10 * 86_400;
        let listed: BTreeSet<String> = ["stranded:t1:aaa".to_string()].into();
        assert!(retained("stranded:t1:aaa", &ended, &listed, now));
        assert!(!retained("stranded:t1:bbb", &ended, &listed, now));
    }

    #[test]
    fn only_the_heads_of_open_tickets_without_a_held_handoff_are_parked() {
        let ticket = |id: &str, status: &str, handoff: &str| {
            let text = format!(
                "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"{status}\"\nblocked_by = []\n+++\n# T\n\n## Question\nq\n{handoff}"
            );
            let (parsed, _) = greenlift_programme::programme::parse::parse_ticket(id, &text);
            (id.to_string(), parsed.expect("a ticket"))
        };
        let tickets: BTreeMap<_, _> = [
            ticket("t1", "open", ""),
            ticket("t2", "closed", ""),
            ticket("t3", "open", "\n## Handoff\nheld: needs sudo\n"),
        ]
        .into();
        let heads = ["t1", "t2", "t3", "t9"]
            .map(|id| parked(id, "aaa", false, 0))
            .to_vec();
        let kept: Vec<String> = parked_heads(heads, &tickets)
            .into_iter()
            .map(|head| head.ticket)
            .collect();
        assert_eq!(kept, ["t1"]);
    }

    /// The calls one `steps` run makes with the disk `low` or not, and why
    /// the report says it skipped.
    fn steps_calls(
        name: &str,
        low: Option<greenlift_programme::programme::disk_floor::Low>,
    ) -> (Vec<String>, Option<String>) {
        let temp = greenlift_core::test_support::short_temp_dir(name);
        let state = temp.to_path_buf();
        let relais = Recording {
            launches: "[]".to_string(),
            calls: RefCell::new(Vec::new()),
        };
        let interrupted = || false;
        let mut report = Report::default();
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let mut pass = Pass {
            gate: &gate,
            repo: "alpha".to_string(),
            slug: "p",
            dry_run: false,
            relais: &relais,
            interrupted: &interrupted,
            state_dir: state.clone(),
            own_dir: state.join("own"),
            store_path: state.join("events.json"),
            events: Store::default(),
            pass_session: "pass".to_string(),
            dir_arg: "d".to_string(),
            now: 0,
            open: ["t1"].map(str::to_string).into(),
            closed: BTreeSet::new(),
            titles: BTreeMap::new(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            ready: Vec::new(),
            unlaunched: BTreeSet::new(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: low,
            disk: PassDisk::default(),
            ended: Vec::new(),
            budget: PassBudget::default(),
            main_red: None,
            report: &mut report,
        };
        pass.steps(&state).expect("the pass runs");
        let skipped = pass.report.skipped.clone();
        let names = relais
            .calls
            .into_inner()
            .iter()
            .map(|call| call.get(1).cloned().unwrap_or_default())
            .collect();
        (names, skipped)
    }

    #[test]
    fn under_the_floor_a_pass_reads_launches_but_reads_no_frontier_and_starts_nothing() {
        let low = greenlift_programme::programme::disk_floor::Low {
            mount: "/".into(),
            free: 5 << 30,
            floor: 20 << 30,
        };
        let (calls, skipped) = steps_calls("floor-low", Some(low));
        assert_eq!(calls, ["launches"]);
        assert!(skipped
            .expect("skipped")
            .starts_with("disk low: 5.0 GiB free under the 20.0 GiB floor on /"));
        let (calls, skipped) = steps_calls("floor-ok", None);
        assert!(calls.contains(&"frontier".to_string()), "{calls:?}");
        assert_eq!(skipped, None);
    }

    /// Answers like `Recording`, with `t1` ready on the frontier.
    struct ReadyOne(RefCell<Vec<String>>);

    impl Relais for ReadyOne {
        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            let name = args.get(1).cloned().unwrap_or_default();
            let stdout = match name.as_str() {
                "capacity" => r#"{"free":5}"#,
                "launches" => "[]",
                "frontier" => r#"[{"id":"t1"}]"#,
                _ => "",
            };
            self.0.borrow_mut().push(name);
            Ok(Ran {
                code: 0,
                stdout: stdout.to_string(),
                stderr: String::new(),
            })
        }
    }

    /// A started fold run of `t9`, its answer on disk under `runs`.
    fn fold_run(runs: &Path, answer: &str) -> Entry {
        std::fs::create_dir_all(runs).unwrap();
        let result =
            json!({"type": "result", "is_error": false, "session_id": "r1", "result": answer});
        std::fs::write(record::result_path(runs, "r1"), result.to_string()).unwrap();
        let mut fold = entry(1, 0);
        fold.session = "r1".into();
        fold.ticket = Some("t9".into());
        fold
    }

    /// The commands one pass asks for with `fold` in its store (`t1` ready),
    /// what it reported, and its store after.
    fn drift_pass(state: &Path, fold: Entry, dry_run: bool) -> (Vec<String>, Vec<String>, Store) {
        let relais = ReadyOne(RefCell::new(Vec::new()));
        let interrupted = || false;
        let mut report = Report::default();
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let mut events = Store::default();
        events.events.insert("done:t9".into(), fold);
        let mut pass = Pass {
            gate: &gate,
            repo: "alpha".to_string(),
            slug: "p",
            dry_run,
            relais: &relais,
            interrupted: &interrupted,
            state_dir: state.to_path_buf(),
            own_dir: state.join("own"),
            store_path: state.join("events.json"),
            events,
            pass_session: "pass".to_string(),
            dir_arg: "d".to_string(),
            now: 0,
            open: ["t1"].map(str::to_string).into(),
            closed: BTreeSet::new(),
            titles: BTreeMap::new(),
            status: Some(MapStatus::Approved),
            anchored: true,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            ready: Vec::new(),
            unlaunched: BTreeSet::new(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk::default(),
            ended: Vec::new(),
            budget: PassBudget::default(),
            main_red: None,
            report: &mut report,
        };
        pass.steps(state).expect("the pass runs");
        let said = pass.report.lines.clone();
        let store = pass.events.clone();
        (relais.0.into_inner(), said, store)
    }

    fn drift_events(state: &Path) -> Vec<Value> {
        std::fs::read_to_string(greenlift_programme::programme::orchestrator::events_path(
            state,
        ))
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
    }

    const HELD: &str = "drift: held: t9 contradicted the goal anchor, no pause seen";

    #[test]
    fn a_live_pass_reads_a_contradicts_answer_appends_it_and_starts_nothing() {
        let temp = greenlift_core::test_support::short_temp_dir("drift-live");
        let fold = fold_run(
            &temp.join("own").join("runs"),
            "drift: contradicts — builds a hold\nDONE 7",
        );
        let (calls, said, store) = drift_pass(&temp, fold, false);
        assert!(!calls.contains(&"capacity".to_string()), "{calls:?}");
        assert!(said.iter().any(|line| line == HELD), "{said:?}");
        assert!(store.events["done:t9"].drift_hold && store.events["done:t9"].drift_said);
        let events = drift_events(&temp);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["kind"], "drift_contradicts");
        assert_eq!(events[0]["line"], "builds a hold");
    }

    #[test]
    fn a_dry_run_reads_no_drift_and_a_pass_without_a_hold_starts_the_ready_ticket() {
        let temp = greenlift_core::test_support::short_temp_dir("drift-dry");
        let runs = temp.join("own").join("runs");
        let fold = fold_run(&runs, "drift: contradicts - x\nDONE 7");
        let (calls, said, store) = drift_pass(&temp, fold, true);
        assert!(drift_events(&temp).is_empty());
        assert!(!store.events["done:t9"].drift_said);
        assert!(calls.contains(&"capacity".to_string()), "{calls:?}");
        assert!(
            said.iter().any(|line| line == "would launch t1"),
            "{said:?}"
        );
        let mut held = fold_run(&runs, "DONE 7");
        held.drift_said = true;
        held.drift_hold = true;
        let (calls, said, _) = drift_pass(&temp, held, true);
        assert!(!calls.contains(&"capacity".to_string()), "{calls:?}");
        assert!(said.iter().any(|line| line == HELD), "{said:?}");
    }

    #[test]
    fn a_pass_skipped_for_a_pause_still_records_the_fold_answer_with_its_until() {
        let temp = greenlift_core::test_support::short_temp_dir("drift-paused-pass");
        let own = drive::programme_dir(&temp, "k", "p");
        let mut store = Store::default();
        let fold = fold_run(&own.join("runs"), "drift: contradicts - x\nDONE 7");
        store.events.insert("done:t9".into(), fold);
        store.write(&own.join("events.json")).unwrap();
        let (doc, _) = greenlift_programme::programme::parse::parse_map("## Destination\nx\n");
        let held = greenlift_programme::programme::pause::Held {
            reason: "drift: x".into(),
            until: "relais:p/d1".into(),
            unreadable: None,
        };
        read_drift_while_paused(&temp, "k", "p", &doc, &held);
        let events = drift_events(&temp);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["until"], "relais:p/d1");
        let after = Store::read(&own.join("events.json")).unwrap();
        assert!(after.events["done:t9"].drift_said);
        assert!(!after.events["done:t9"].drift_hold);
    }

    #[test]
    fn settle_keeps_a_held_fold_run_past_its_week() {
        let mut store = Store::default();
        let mut held = entry(1, 0);
        held.drift_hold = true;
        store.events.insert("held".into(), held);
        store.events.insert("old".into(), entry(1, 0));
        let now = 10 * 24 * 3600;
        store
            .events
            .retain(|key, entry| retained(key, entry, &BTreeSet::new(), now));
        assert!(store.events.contains_key("held"));
        assert!(!store.events.contains_key("old"));
    }

    /// Starts no process: keeps each brief it was handed.
    struct Briefed(RefCell<Vec<String>>);

    struct NoProcess;

    impl session::Running for NoProcess {
        fn try_end(&mut self) -> std::io::Result<Option<session::Ended>> {
            Ok(Some(session::Ended { exit: Some(0) }))
        }

        fn pid(&self) -> Option<u32> {
            None
        }
    }

    impl Launcher for Briefed {
        fn start(&self, launch: &Launch) -> std::io::Result<Box<dyn session::Running>> {
            self.0.borrow_mut().push(launch.brief.clone());
            Ok(Box::new(NoProcess))
        }

        fn describe(&self) -> String {
            "a fake".to_string()
        }
    }

    fn git(dir: &Path, args: &[&str]) {
        let out = greenlift_core::git::git_command(dir)
            .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
            .args([
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .expect("git runs");
        assert!(out.status.success(), "git {args:?}");
    }

    fn held_for_a_preview(key: &str, ticket: &str) -> Event {
        Event {
            key: key.to_string(),
            kind: EventKind::Held,
            ticket: Some(ticket.to_string()),
            detail: "HELD push-preview guard needs a person's approval".to_string(),
        }
    }

    #[test]
    fn a_plan_less_preview_hold_is_marked_and_briefed_to_relaunch_once() {
        let temp = greenlift_core::test_support::short_temp_dir("drive-preview");
        let (state, repo) = (temp.join("state"), temp.join("repo"));
        std::fs::create_dir_all(&repo).expect("repo dir");
        git(&repo, &["init", "-q"]);
        git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
        git(&repo, &["branch", "prog/p/t1"]);
        let relais = Recording {
            launches: "[]".to_string(),
            calls: RefCell::new(Vec::new()),
        };
        let interrupted = || false;
        let mut report = Report::default();
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let mut pass = Pass {
            gate: &gate,
            repo: "alpha".to_string(),
            slug: "p",
            dry_run: false,
            relais: &relais,
            interrupted: &interrupted,
            state_dir: state.clone(),
            own_dir: state.join("own"),
            store_path: state.join("events.json"),
            events: Store::default(),
            pass_session: "pass".to_string(),
            dir_arg: "d".to_string(),
            now: 0,
            open: ["t1", "t2"].map(str::to_string).into(),
            closed: BTreeSet::new(),
            titles: BTreeMap::new(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            ready: Vec::new(),
            unlaunched: BTreeSet::new(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk::default(),
            ended: Vec::new(),
            budget: PassBudget {
                day: "2026-12-11".into(),
                step: budget::Step::default(),
                tickets: BTreeMap::new(),
                map: budget::Resolved::default(),
                relaunch: Vec::new(),
            },
            main_red: None,
            report: &mut report,
        };
        let fake = Briefed(RefCell::new(Vec::new()));
        let run = |pass: &mut Pass<'_>, key: &str, ticket: &str, dir: &Path| {
            let event = held_for_a_preview(key, ticket);
            let started = pass.start_run(&fake, &event, Decision::Run, "opus", dir);
            assert!(started.expect("the run starts"));
            fake.0.borrow().last().cloned().expect("a brief")
        };
        // The branch exists and no plan names the ticket: marked, relaunch.
        let first = run(&mut pass, "s1", "t1", &repo);
        assert!(pass.events.events["s1"].preview_relaunch);
        assert!(first.contains("ADR-0098"), "{first}");
        assert!(first.contains("ticket: alpha:p/t1"), "{first}");
        let said = |pass: &Pass<'_>, what: &str| {
            let lines = &pass.report.lines;
            lines.iter().filter(|line| line.contains(what)).count()
        };
        assert_eq!(said(&pass, "relaunch asked; no hold recorded"), 1);
        // A later preview hold of the same ticket is judged as reported.
        let later = run(&mut pass, "s2", "t1", &repo);
        assert!(!pass.events.events["s2"].preview_relaunch);
        assert!(later.contains("hold it: leave the ticket open"), "{later}");
        assert_eq!(said(&pass, "relaunch asked"), 1);
        assert_eq!(pass.report.failures, 0);
        // A branch that cannot be read: one warning, the hold as reported.
        let unread = run(&mut pass, "s3", "t2", &temp.join("not-a-repository"));
        assert!(!pass.events.events["s3"].preview_relaunch);
        assert!(!unread.contains("ADR-0098"), "{unread}");
        assert_eq!(said(&pass, "could not read the plans of prog/p/t2"), 1);
        assert_eq!(pass.report.failures, 1);
    }

    fn launch_tail(calls: &[Vec<String>], id: &str) -> Vec<String> {
        calls
            .iter()
            .find(|call| call[1] == "launch" && call[3] == id)
            .map(|call| call[4..].to_vec())
            .unwrap_or_default()
    }

    #[test]
    fn below_85_percent_a_launch_names_no_model() {
        let (calls, events, _) = budget_pass(
            "budget-warn-launch",
            budget::Step::Warn,
            &["t1"],
            "[]",
            Store::default(),
        );
        let tail = launch_tail(&calls, "t1");
        assert!(!tail.contains(&"--model".to_string()), "{tail:?}");
        assert!(events.is_empty());
    }

    #[test]
    fn past_85_percent_a_launch_runs_on_sonnet_capped_and_a_floor_keeps_opus() {
        let (calls, events, _) = budget_pass(
            "budget-downshift-launch",
            budget::Step::Downshift,
            &["t1", "t2"],
            r#"[{"ticket":"t3","session":"s3","state":"running"}]"#,
            Store::default(),
        );
        let t1 = launch_tail(&calls, "t1");
        assert!(
            t1.windows(2).any(|w| w == ["--model", "sonnet"])
                && t1
                    .windows(2)
                    .any(|w| w == ["--budget-cap", "implementation"]),
            "{t1:?}"
        );
        let t2 = launch_tail(&calls, "t2");
        assert!(t2.windows(2).any(|w| w == ["--model", "opus"]), "{t2:?}");
        assert!(!t2.contains(&"--budget-cap".to_string()));
        // The running session of t3 is left alone: nothing is sent to it.
        assert!(calls.iter().all(|call| !call.contains(&"t3".to_string())));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["kind"], "budget_downshift_skipped");
        assert_eq!(events[0]["held_by"], "docs/programmes/p/t2.md");
    }

    const HELD_T1: &str = r#"[{"ticket":"t1","session":"s1","state":"held","report":{"text":"HELD budget: the capped attempt and its escalation failed"}}]"#;

    #[test]
    fn a_budget_hold_waits_for_a_later_day_then_starts_once_more() {
        // First seen today: no model event, not started, one line.
        let (calls, events, store) = budget_pass(
            "budget-hold-1",
            budget::Step::Downshift,
            &[],
            HELD_T1,
            Store::default(),
        );
        assert!(launch_tail(&calls, "t1").is_empty());
        assert_eq!(events.len(), 1, "{events:?}");
        assert_eq!(events[0]["kind"], "budget_held");
        assert_eq!(store.budget.held["t1"].day, "2026-12-08");
        // A pass on a later day starts it again.
        let mut later = store.clone();
        later.budget.held.get_mut("t1").expect("mark").day = "2026-12-07".into();
        let (calls, events, store) =
            budget_pass("budget-hold-2", budget::Step::Normal, &[], HELD_T1, later);
        assert!(!launch_tail(&calls, "t1").is_empty(), "{calls:?}");
        assert!(events.is_empty());
        assert!(store.budget.held["t1"].relaunched);
        // The relaunch held on the budget again: an ordinary event to judge.
        let again = HELD_T1.replace("\"s1\"", "\"s2\"");
        let (calls, events, store) =
            budget_pass("budget-hold-3", budget::Step::Normal, &[], &again, store);
        assert!(launch_tail(&calls, "t1").is_empty());
        assert_eq!(events, [json!({"kind": "pending_event"})]);
        assert!(!store.budget.held.contains_key("t1"));
    }

    #[test]
    fn a_signal_after_a_claim_releases_it_and_launches_nothing() {
        assert_eq!(
            calls_when_interrupted_after("claim"),
            ["capacity", "claim", "release"]
        );
    }

    #[test]
    fn a_signal_during_a_launch_finishes_it_and_claims_no_other() {
        assert_eq!(
            calls_when_interrupted_after("launch"),
            ["capacity", "claim", "launch", "capacity"]
        );
    }

    /// f205: a script of the slots. `--bumped` capacity answers `bumped`, the
    /// plain one `plain`; `claim` and `launch` succeed; every call recorded.
    struct Slots {
        bumped: u32,
        plain: u32,
        /// The exit code of `launch`.
        launch_code: i32,
        calls: RefCell<Vec<Vec<String>>>,
    }

    impl Relais for Slots {
        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            self.calls.borrow_mut().push(args.to_vec());
            let stdout = match args.get(1).map(String::as_str) {
                Some("capacity") => {
                    let free = if args.iter().any(|arg| arg == "--bumped") {
                        self.bumped
                    } else {
                        self.plain
                    };
                    format!(r#"{{"free":{free}}}"#)
                }
                Some("launch") => "started s".to_string(),
                Some("launches") => "[]".to_string(),
                Some("frontier") => r#"[{"id":"t1"},{"id":"t2"}]"#.to_string(),
                _ => String::new(),
            };
            let code = if args.get(1).map(String::as_str) == Some("launch") {
                self.launch_code
            } else {
                0
            };
            Ok(Ran {
                code,
                stdout,
                stderr: String::new(),
            })
        }
    }

    impl Slots {
        fn new(bumped: u32, plain: u32) -> Self {
            Self {
                bumped,
                plain,
                launch_code: 0,
                calls: RefCell::new(Vec::new()),
            }
        }

        fn launched(&self) -> Vec<String> {
            self.calls
                .borrow()
                .iter()
                .filter(|call| call.get(1).map(String::as_str) == Some("launch"))
                .map(|call| call[2].clone())
                .collect()
        }
    }

    /// Runs `body` on a pass over `ready` (t1, t2 open) whose state holds a
    /// bump queue with `queued`; returns the state directory.
    fn bump_pass(
        tag: &str,
        status: MapStatus,
        relais: &dyn Relais,
        queued: &[&str],
        open: &[&str],
        body: impl FnOnce(&mut Pass<'_>),
    ) -> greenlift_core::test_support::TempDir {
        let state = greenlift_core::test_support::short_temp_dir(tag);
        let bumps = Bumps::in_state_dir(&state);
        for (index, id) in queued.iter().enumerate() {
            let ticket = TicketRef::parse(&format!("alpha:p/{id}")).expect("ticket");
            bumps
                .add(&ticket, "person", "t111 unblocks five", 10 + index as u64)
                .expect("queue");
        }
        let interrupted = || false;
        let mut report = Report::default();
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let mut pass = Pass {
            gate: &gate,
            repo: "alpha".to_string(),
            slug: "p",
            dry_run: false,
            relais,
            interrupted: &interrupted,
            state_dir: state.to_path_buf(),
            own_dir: state.join("own"),
            store_path: PathBuf::new(),
            events: Store::default(),
            pass_session: "pass".to_string(),
            dir_arg: "d".to_string(),
            now: 0,
            open: open.iter().map(|id| id.to_string()).collect(),
            titles: BTreeMap::new(),
            closed: BTreeSet::new(),
            status: Some(status),
            anchored: false,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            ready: Vec::new(),
            unlaunched: BTreeSet::new(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk::default(),
            ended: Vec::new(),
            budget: PassBudget::default(),
            main_red: None,
            report: &mut report,
        };
        std::fs::create_dir_all(&pass.own_dir).expect("own dir");
        body(&mut pass);
        state
    }

    fn events_of(state: &Path) -> String {
        std::fs::read_to_string(
            greenlift_programme::programme::orchestrator::dir(state).join("events.jsonl"),
        )
        .unwrap_or_default()
    }

    #[test]
    fn a_bumped_ticket_goes_first_and_waits_on_a_full_host() {
        // Full host: capacity answers free 0 to both asks, so nothing starts and
        // the entry stays.
        let full = Slots::new(0, 0);
        let state = bump_pass(
            "f205-full",
            MapStatus::Approved,
            &full,
            &["t2"],
            &["t1", "t2"],
            |pass| {
                pass.read_frontier().expect("frontier");
                assert_eq!(pass.ready, ["t2", "t1"], "the bumped ticket leads");
                pass.start_ready().expect("pass");
            },
        );
        assert!(full.launched().is_empty(), "{:?}", full.calls.borrow());
        let queued = Bumps::in_state_dir(&state).list().expect("queue");
        assert_eq!(queued.len(), 1);
        assert!(!events_of(&state).contains("ticket_bump_launched"));
        // One slot frees: the bumped ticket starts, not the earlier-ready t1.
        let one = Slots::new(1, 0);
        let state = bump_pass(
            "f205-one",
            MapStatus::Approved,
            &one,
            &["t2"],
            &["t1", "t2"],
            |pass| {
                pass.read_frontier().expect("frontier");
                pass.start_ready().expect("pass");
                assert_eq!(pass.launched, 1);
            },
        );
        let launched = one.launched();
        assert_eq!(launched[0], "p", "{launched:?}");
        let first_launch = one
            .calls
            .borrow()
            .iter()
            .find(|call| call.get(1).map(String::as_str) == Some("launch"))
            .cloned()
            .expect("a launch");
        assert_eq!(first_launch[3], "t2", "{first_launch:?}");
        assert!(Bumps::in_state_dir(&state)
            .list()
            .expect("queue")
            .is_empty());
        let events = events_of(&state);
        assert!(events.contains("ticket_bump_launched"), "{events}");
        assert!(
            events.contains("alpha:p/t2") && events.contains("person"),
            "{events}"
        );
        assert!(events.contains("t111 unblocks five"), "{events}");
    }

    #[test]
    fn a_standing_map_asks_for_its_bumped_slots_as_a_ticket_map() {
        let slots = Slots::new(1, 0);
        bump_pass(
            "f205-standing",
            MapStatus::Standing,
            &slots,
            &["t1"],
            &["t1", "t2"],
            |pass| {
                pass.read_frontier().expect("frontier");
                pass.start_ready().expect("pass");
            },
        );
        let bumped_ask = slots.calls.borrow().iter().any(|call| {
            call.get(1).map(String::as_str) == Some("capacity")
                && call.iter().any(|a| a == "--bumped")
        });
        assert!(bumped_ask);
        assert_eq!(slots.launched().len(), 1);
    }

    #[test]
    fn a_bump_never_launches_past_the_bumped_free_count_or_in_a_dry_run() {
        let two = Slots::new(1, 0);
        bump_pass(
            "f205-cap",
            MapStatus::Approved,
            &two,
            &["t1", "t2"],
            &["t1", "t2"],
            |pass| {
                pass.read_frontier().expect("frontier");
                pass.start_ready().expect("pass");
                assert_eq!(pass.launched, 1);
            },
        );
        assert_eq!(two.launched().len(), 1);
        let dry = Slots::new(1, 1);
        let state = bump_pass(
            "f205-dry",
            MapStatus::Approved,
            &dry,
            &["t2"],
            &["t1", "t2"],
            |pass| {
                pass.dry_run = true;
                pass.read_frontier().expect("frontier");
                pass.start_ready().expect("pass");
            },
        );
        assert!(dry.launched().is_empty());
        assert_eq!(Bumps::in_state_dir(&state).list().expect("queue").len(), 1);
    }

    #[test]
    fn a_closed_ticket_leaves_the_queue_with_a_journal_line() {
        let slots = Slots::new(1, 1);
        let state = bump_pass(
            "f205-closed",
            MapStatus::Approved,
            &slots,
            &["t2"],
            &["t1"],
            |pass| {
                assert!(pass.queued_ids().is_empty());
            },
        );
        assert!(Bumps::in_state_dir(&state)
            .list()
            .expect("queue")
            .is_empty());
        let events = events_of(&state);
        assert!(
            events.contains("ticket_unbumped") && events.contains("closed"),
            "{events}"
        );
    }

    #[test]
    fn a_failed_bumped_launch_keeps_its_entry_and_is_not_retried_in_the_pass() {
        let mut slots = Slots::new(1, 1);
        slots.launch_code = 1;
        let state = bump_pass(
            "f205-fail",
            MapStatus::Approved,
            &slots,
            &["t2"],
            &["t1", "t2"],
            |pass| {
                pass.read_frontier().expect("frontier");
                pass.start_ready().expect("pass");
                assert_eq!(pass.launched, 0);
            },
        );
        let tries_of_t2 = slots
            .calls
            .borrow()
            .iter()
            .filter(|call| call.get(1).map(String::as_str) == Some("launch") && call[3] == "t2")
            .count();
        assert_eq!(tries_of_t2, 1, "{:?}", slots.calls.borrow());
        assert_eq!(Bumps::in_state_dir(&state).list().expect("queue").len(), 1);
        let events = events_of(&state);
        assert!(events.contains("ticket_bump_failed"), "{events}");
        assert!(!events.contains("ticket_bump_launched"), "{events}");
    }

    #[test]
    fn under_the_disk_floor_a_bump_starts_nothing() {
        let slots = Slots::new(3, 3);
        let state = bump_pass(
            "f205-floor",
            MapStatus::Approved,
            &slots,
            &["t2"],
            &["t1", "t2"],
            |pass| {
                pass.disk_low = Some(greenlift_programme::programme::disk_floor::Low {
                    mount: "/".into(),
                    free: 5 << 30,
                    floor: 20 << 30,
                });
                pass.steps(Path::new(".")).expect("steps");
            },
        );
        assert!(slots.launched().is_empty(), "{:?}", slots.calls.borrow());
        assert!(!slots
            .calls
            .borrow()
            .iter()
            .any(|call| call.get(1).map(String::as_str) == Some("capacity")));
        assert_eq!(Bumps::in_state_dir(&state).list().expect("queue").len(), 1);
    }

    #[test]
    fn a_map_with_a_ready_bump_sorts_before_overdue_and_approved_maps_by_arrival() {
        let target = |label: &str| Target {
            label: label.to_string(),
            slug: label.to_string(),
            dir: PathBuf::new(),
        };
        // (bumped arrival, not overdue, not approved, idle, target)
        let mut rows: Vec<EligibleRow> = vec![
            ((true, 0), false, false, 0, target("overdue-approved")),
            ((false, 90), true, true, 5, target("bumped-late-standing")),
            ((true, 0), true, false, 1, target("plain-approved")),
            ((false, 40), true, true, 9, target("bumped-early-standing")),
        ];
        order_rows(&mut rows);
        let order: Vec<&str> = rows.iter().map(|row| row.4.label.as_str()).collect();
        assert_eq!(
            order,
            [
                "bumped-early-standing",
                "bumped-late-standing",
                "overdue-approved",
                "plain-approved"
            ]
        );
    }

    // t51: the pass's read probes end at their wall.

    #[test]
    fn a_bounded_run_ends_a_hung_child_at_its_wall() {
        let mut command = Command::new("sleep");
        command.arg("600");
        let Err(error) = run_bounded(command, Duration::from_secs(1)) else {
            panic!("a hung child is ended at its wall");
        };
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
        assert!(
            error.to_string().starts_with("timed out after 1 s"),
            "{error}"
        );
    }

    // `/bin/sh` exists only on Unix: on Windows the spawn fails with
    // "The system cannot find the path specified".
    #[cfg(unix)]
    #[test]
    fn a_bounded_run_keeps_the_exit_code_the_output_and_the_pass_proof() {
        let command = pass_command(
            Path::new("/bin/sh"),
            &[
                "-c".to_string(),
                "printf %s \"$RELAIS_DRIVE_PASS\"; exit 3".to_string(),
            ],
        );
        let ran = run_bounded(command, Duration::from_secs(60)).expect("runs");
        assert_eq!(ran.code, 3);
        assert_eq!(ran.stdout, "1");
    }

    #[test]
    fn a_timeout_names_the_last_stderr_lines_on_one_line() {
        let wall = Duration::from_secs(300);
        assert_eq!(timed_out_text(wall, ""), "timed out after 300 s");
        assert_eq!(
            timed_out_text(wall, "a\nb\n\nc\nd\n"),
            "timed out after 300 s (b | c | d)"
        );
        let long = "x".repeat(500);
        let text = timed_out_text(wall, &long);
        assert!(!text.contains('\n'));
        assert_eq!(text.len(), "timed out after 300 s ()".len() + 200);
    }

    /// Answers like `Recording`, except that the probe named `what` times
    /// out; every command is recorded by name.
    struct TimesOut {
        what: &'static str,
        calls: RefCell<Vec<String>>,
    }

    impl Relais for TimesOut {
        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            let name = args.get(1).cloned().unwrap_or_default();
            self.calls.borrow_mut().push(name.clone());
            let stdout = match name.as_str() {
                "capacity" => r#"{"free":5}"#,
                "launches" | "frontier" => "[]",
                _ => "",
            };
            Ok(Ran {
                code: 0,
                stdout: stdout.to_string(),
                stderr: String::new(),
            })
        }

        fn probe(&self, args: &[String], wall: Duration) -> std::io::Result<Ran> {
            if args.get(1).map(String::as_str) == Some(self.what) {
                self.calls
                    .borrow_mut()
                    .push(format!("{} (timed out)", self.what));
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    timed_out_text(wall, "still reading"),
                ));
            }
            self.run(args)
        }
    }

    #[test]
    fn a_timed_out_probe_fails_the_pass_naming_it_and_starts_nothing() {
        let relais = TimesOut {
            what: "capacity",
            calls: RefCell::new(Vec::new()),
        };
        let (result, _) = pass_log_with(&relais, PassMode::Live);
        let error = result.expect_err("the pass fails").to_string();
        assert!(
            error.contains(
                "programme capacity: timed out after 300 s (still reading); \
                 time it by hand: relais programme capacity --dir d --json --ready 2"
            ),
            "{error}"
        );
        assert_eq!(*relais.calls.borrow(), ["capacity (timed out)"]);
    }

    #[test]
    fn a_timed_out_frontier_fails_the_pass_with_the_command_to_time() {
        let relais = TimesOut {
            what: "frontier",
            calls: RefCell::new(Vec::new()),
        };
        let state = greenlift_core::test_support::short_temp_dir("t51-frontier");
        let mut report = Report::default();
        let error = on_pass(
            &relais,
            PassMode::Live,
            (state.join("own"), state.to_path_buf()),
            &mut report,
            |pass: &mut Pass<'_>| pass.read_frontier(),
        )
        .expect_err("the pass fails")
        .to_string();
        assert_eq!(
            error,
            "programme drive: programme frontier: timed out after 300 s (still reading); \
             time it by hand: relais programme frontier d --json --no-fetch"
        );
    }

    #[test]
    fn a_timed_out_demand_record_only_warns() {
        let relais = TimesOut {
            what: "capacity",
            calls: RefCell::new(Vec::new()),
        };
        let state = greenlift_core::test_support::short_temp_dir("t51-demand");
        let mut report = Report::default();
        on_pass(
            &relais,
            PassMode::Live,
            (state.join("own"), state.to_path_buf()),
            &mut report,
            |pass: &mut Pass<'_>| {
                pass.record_demand(1);
                Ok(())
            },
        )
        .expect("a demand record that timed out is no failure of the pass");
        assert_eq!(report.failures, 1);
        assert_eq!(
            report.lines,
            ["demand not recorded: timed out after 300 s (still reading)"]
        );
    }

    #[test]
    fn a_map_whose_frontier_times_out_fails_and_the_next_map_still_runs() {
        let scratch = greenlift_core::test_support::short_temp_dir("t51-two-maps");
        let targets: Vec<Target> = ["a", "b"]
            .iter()
            .map(|slug| Target {
                label: format!("repo/{slug}"),
                slug: slug.to_string(),
                dir: PathBuf::from(slug),
            })
            .collect();
        let args = DriveArgs {
            slug: None,
            root: None,
            dir: None,
            fetch: Fetch::LastFetch,
            dry_run: false,
            format: Format::Text,
        };
        let mut driven = Driven {
            objects: Vec::new(),
            out: String::new(),
            failed: Vec::new(),
        };
        let hangs = TimesOut {
            what: "frontier",
            calls: RefCell::new(Vec::new()),
        };
        let answers = TimesOut {
            what: "none",
            calls: RefCell::new(Vec::new()),
        };
        let mut ran = Vec::new();
        drive_targets(&targets, &args, &mut driven, &mut |target, report| {
            ran.push(target.slug.clone());
            let own = scratch.join(&target.slug);
            report.own_dir = Some(own.clone());
            let relais: &dyn Relais = if target.slug == "a" { &hangs } else { &answers };
            on_pass(
                relais,
                PassMode::Live,
                (own, scratch.to_path_buf()),
                report,
                |pass: &mut Pass<'_>| pass.read_frontier(),
            )
        });
        assert_eq!(ran, ["a", "b"]);
        assert_eq!(driven.failed, ["repo/a"]);
        let results: Vec<&str> = driven
            .objects
            .iter()
            .map(|object| object["result"].as_str().expect("result"))
            .collect();
        assert_eq!(results, ["failed", "pass"]);
        assert!(driven.out.starts_with("repo/b: "), "{}", driven.out);
        let log = std::fs::read_to_string(scratch.join("a").join("pass.log")).expect("pass.log");
        assert!(
            log.contains("failed: programme drive: programme frontier: timed out after 300 s"),
            "{log}"
        );
        let error = io_error("programme frontier: timed out after 300 s");
        assert_eq!(
            failure_text("repo/a: ", &error, "a"),
            "repo/a: drive failed: programme drive: programme frontier: timed out after 300 s\n\
             next: relais programme drive a"
        );
    }
}
