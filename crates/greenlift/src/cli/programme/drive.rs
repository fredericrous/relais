//! `greenlift programme drive` and `greenlift programme tick` (fleet-orchestrator
//! t27): the programme skill's drive loop, run by greenlift itself.
//!
//! One pass of `drive` holds the programme's drive lock (a non-blocking
//! flock apart from the claim store's own lock, close-on-exec so a started
//! child never keeps it), reads the launches, claims and starts the ready
//! tickets detached, and starts one fresh model run per event. Every step
//! that already has a command (`launches`, `frontier`, `capacity`, `claim`,
//! `launch --detach`, `release`) runs as that command, through [`Greenlift`],
//! so the pass reads typed exit codes and JSON, not a model's prose. The
//! decisions live in [`greenlift_programme::programme::drive`].

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

use greenlift_policy::policy::ClusterLauncher;
use greenlift_programme::programme::budget;
use greenlift_programme::programme::capacity::{Host, LoadGate, LoadShut, LoadWord};
use greenlift_programme::programme::drive::{
    self, Decision, Entry, Event, EventKind, EventPlaces, HoldClass, Place, RunSeen, RunState,
    Store,
};
use greenlift_programme::programme::gitgate::{Gate, OriginsUnread};
use greenlift_programme::programme::launch as session;
use greenlift_programme::programme::launch::record;
use greenlift_programme::programme::load::RefHead;
use greenlift_programme::programme::model::MapStatus;
use greenlift_programme::programme::reap::give_back;
use serde::Deserialize;

mod main_red;
use super::{CliError, Fetch, Format};
use crate::cli::event_runs::alive;
pub(super) use eligible::programme_root;
use eligible::{pass_log, Dues};
use greenlift_core::procs::{interrupt, GroupKill};
pub(crate) use main_red::{GhMainCi, MainCi};
pub(super) use pass::{drive_lines, tell_drive, tell_headed, tell_warning};
pub(crate) use tick::{drive_command, driving, signal_outcome, tick_command, TickArgs};

mod api;
mod bump_spend;
mod bump_waits;
mod cause;
mod eligible;
mod events;
mod fleet;
mod holds;
mod in_process;
mod intake;
mod owner;
mod pass;
mod prepare;
mod queue;
mod read;
mod reads;
mod releases;
mod runs;
mod ship;
mod start;
mod steps;
mod tick;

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
    free: u32,
    /// The places a standing map leaves to waiting ticket maps.
    demand: u32,
    cushion: u32,
    yielded_to: Vec<String>,
    host: Host,
    load_gate: LoadWord,
    load_shut: Option<LoadShut>,
    /// Absent when the seats are off or were not asked for.
    #[serde(default)]
    cluster: Option<ClusterAnswer>,
}

/// The cluster's seats in a capacity answer.
#[derive(Deserialize)]
struct ClusterAnswer {
    free: u32,
    #[serde(default)]
    unread: Option<String>,
}

impl CapacityAnswer {
    /// The load gate with its numbers. `shut` without them proves nothing.
    fn gate(&self) -> LoadGate {
        match (self.load_shut, self.load_gate) {
            (Some(shut), _) => LoadGate::Shut(shut),
            (None, LoadWord::Open) => LoadGate::Open,
            (None, LoadWord::Shut | LoadWord::Unknown) => LoadGate::Unknown,
        }
    }
}

/// One ticket the walk started, or would start in a dry run.
struct Started {
    id: String,
    tier: &'static str,
    /// Its place among the drive's starts, from 1.
    order: u32,
}

/// The ready tickets a pass left, and why.
struct Waiting {
    /// Each distinct reason with how many tickets wait for it, in the order
    /// the walk met them.
    reasons: Vec<(String, usize)>,
}

impl Waiting {
    /// Counts the tickets of one reason together.
    fn grouped<'a>(waits: impl IntoIterator<Item = (&'a str, usize)>) -> Self {
        let mut reasons: Vec<(String, usize)> = Vec::new();
        for (said, count) in waits {
            match reasons.iter_mut().find(|(known, _)| known == said) {
                Some((_, known)) => *known += count,
                None => reasons.push((said.to_string(), count)),
            }
        }
        Self { reasons }
    }
}

impl std::fmt::Display for Waiting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ready: usize = self.reasons.iter().map(|(_, count)| count).sum();
        write!(f, "{ready} ready, ")?;
        if let [(reason, _)] = self.reasons.as_slice() {
            return f.write_str(reason);
        }
        for (place, (reason, count)) in self.reasons.iter().enumerate() {
            let separator = if place == 0 { "" } else { "; " };
            let verb = if *count == 1 { "waits" } else { "wait" };
            write!(f, "{separator}{count} {verb}: {reason}")?;
        }
        Ok(())
    }
}

/// Runs one of greenlift's own commands: the real one re-executes this
/// binary; a test stands a fake in.
pub(crate) trait Greenlift {
    fn run(&self, args: &[String]) -> std::io::Result<Ran>;

    /// The pass's `capacity` probe (t51), or a claim or launch of the start
    /// walk, ended at `wall`: one that hangs fails its map's pass instead of
    /// holding the whole tick, or `starts.lock`. One that reaches its wall is
    /// an `ErrorKind::TimedOut` error; a fake answers as `run` does.
    fn run_within(&self, args: &[String], _wall: Duration) -> std::io::Result<Ran> {
        self.run(args)
    }

    /// The pass's read probe (`capacity`; the launches and the frontier are
    /// read in process), which writes nothing a kill could leave half done:
    /// a signal may end it (an `ErrorKind::Interrupted` error), besides
    /// [`PROBE_WALL`]. `claim`, `launch` and `release` go through
    /// [`Greenlift::run_within`] and always run to their end.
    fn probe(&self, args: &[String]) -> std::io::Result<Ran> {
        self.run_within(args, PROBE_WALL)
    }

    /// Several [`Greenlift::probe`]s, answered in the asked order; here one
    /// after another.
    fn probe_all(&self, commands: &[Vec<String>]) -> Vec<std::io::Result<Ran>> {
        commands.iter().map(|args| self.probe(args)).collect()
    }

    /// Has each command run from now on told the checkouts whose origin
    /// `gate` could not read by then; a fake tells nothing.
    fn share_origins(&self, _gate: &Gate) {}
}

/// How many probes of [`Greenlift::probe_all`] run at once: each is a whole
/// greenlift, and the round runs while tickets build.
const PROBES_AT_ONCE: usize = 4;

/// [`run_bounded`] over `commands`, at most [`PROBES_AT_ONCE`] running, the
/// answers in the asked order. Once `cancel` is raised no further child starts,
/// and its answer is an `ErrorKind::Interrupted` error.
fn run_all_bounded(
    commands: Vec<Command>,
    wall: Duration,
    cancel: &AtomicBool,
) -> Vec<std::io::Result<Ran>> {
    let threads = PROBES_AT_ONCE.min(commands.len());
    let queue = Mutex::new(commands.into_iter().enumerate());
    let done = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| loop {
                // Nothing under either lock can panic half way through.
                let Some((place, command)) =
                    queue.lock().unwrap_or_else(PoisonError::into_inner).next()
                else {
                    break;
                };
                let ran = if cancel.load(Ordering::SeqCst) {
                    Err(std::io::ErrorKind::Interrupted.into())
                } else {
                    run_bounded(command, wall, Some(cancel))
                };
                done.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push((place, ran));
            });
        }
    });
    let mut done = done.into_inner().unwrap_or_else(PoisonError::into_inner);
    done.sort_by_key(|(place, _)| *place);
    done.into_iter().map(|(_, ran)| ran).collect()
}

/// The two reads of a map's state a pass makes: the real one reads them in
/// this process from the programme the pass loaded; a test stands a fake in.
/// Each call reads claims, launch records and branch refs as they are then.
trait MapReads {
    /// The launches of the map, `caller`'s own unrecorded claims left out.
    fn launches(&self, caller: &str) -> Result<Vec<drive::LaunchRow>, CliError>;
    /// The tickets ready to start.
    fn frontier(&self) -> Result<Vec<FrontierRow>, CliError>;
    /// The board of the map's repository. `branches` are those the caller
    /// will look up; the real read takes the whole repository's.
    fn board(&self, branches: &[String]) -> owner::Board;
    /// Whether the ticket `branch` names has a live claim, or why that
    /// cannot be read.
    fn live_claim(&self, branch: &str) -> Result<bool, String>;
}

/// How long one read probe of a pass may run: the `capacity` probe (the
/// frontier is read in process, under the pass's budget). The wall was set
/// when the frontier was a probe too: agents-many-nodes' took 18 s at a load
/// average of 840 (2026-12-20), and on 0.112.0 over 75 minutes, holding the
/// tick (t51).
/// Longer than reap's `LAUNCHES_WALL` (120 s): that probe is one of many
/// across every map of a reap, this one gates a whole map's pass.
const PROBE_WALL: Duration = Duration::from_secs(300);

/// How long the claim or the launch of one ticket may run: the walk holds
/// the host's `starts.lock` over both. A launch only starts its session.
const START_WALL: Duration = Duration::from_secs(300);

/// Runs `command` to its end, to `wall` or to a raised `cancel`, whichever
/// comes first, in a session of its own. At the wall or the cancel every
/// process of that session is killed, the gits a probe started in groups of
/// their own included; after a normal exit the child's group alone is. A
/// launched ticket session has its own session and survives both (a survivor
/// holding a pipe adds at most the 5 s drain grace). A timeout is an
/// `ErrorKind::TimedOut` error that carries the stderr the child wrote before
/// the kill, on one line, then what the kill left running, if anything. A
/// cancel is an `ErrorKind::Interrupted` error.
fn run_bounded(
    command: Command,
    wall: Duration,
    cancel: Option<&AtomicBool>,
) -> std::io::Result<Ran> {
    use greenlift_core::procs::{run_session_with_timeout, Ended};
    let end = run_session_with_timeout(command, wall, cancel).map_err(std::io::Error::other)?;
    let code = match end.ended {
        Ended::Exited(code) => code,
        Ended::Signalled => -1,
        Ended::TimedOut => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                timed_out_text(wall, &end.stderr, &end.group),
            ));
        }
        Ended::Cancelled => {
            // The interrupted pass prints no error, so this is said here.
            if let Some(detail) = end.group.refusal() {
                pass::tell_drive(&format!("a probe was interrupted; {detail}"));
            }
            return Err(std::io::ErrorKind::Interrupted.into());
        }
    };
    // A pipe cut short is said beside the stderr, so an unreadable answer
    // names its cause.
    let mut stderr = end.stderr;
    if let greenlift_core::procs::Captured::Partial { detail } = end.captured {
        stderr.push('\n');
        for line in pass::drive_lines(&format!("output cut short: {detail}")) {
            stderr.push_str(&line);
            stderr.push('\n');
        }
    }
    Ok(Ran {
        code,
        stdout: end.stdout,
        stderr,
    })
}

/// `timed out after <n> s`, then the last three lines of `stderr` joined
/// with ` | ` and cut to their last 200 characters, so the `drive failed:`
/// line it ends up in stays one line. What the kill left running follows,
/// after the cut so that it is never lost to it.
fn timed_out_text(wall: Duration, stderr: &str, group: &GroupKill) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let tail = lines[lines.len().saturating_sub(3)..].join(" | ");
    let skip = tail.chars().count().saturating_sub(200);
    let tail: String = tail.chars().skip(skip).collect();
    let secs = wall.as_secs();
    let text = if tail.is_empty() {
        format!("timed out after {secs} s")
    } else {
        format!("timed out after {secs} s ({tail})")
    };
    match group.refusal() {
        Some(detail) => format!("{text}; {detail}"),
        None => text,
    }
}

/// One of the pass's own greenlift commands. It carries the pass's proof of
/// itself, which `claim` and `launch` require on a map the tick drives. It
/// sets no process group: [`run_bounded`] starts it in a session, which a
/// group leader cannot do.
fn pass_command(exe: &std::path::Path, args: &[String]) -> Command {
    let mut command = Command::new(exe);
    command
        .args(args)
        .env(greenlift_programme::programme::drive::PASS_ENV, "1")
        .stdin(std::process::Stdio::null());
    // A Mac start of the pass runs `claude` here; a cluster start reads its
    // launcher from machine.toml (t58).
    if matches!(args, [group, verb, ..] if group == "programme" && verb == "launch") {
        command
            .env_remove(session::LAUNCHER_ENV)
            .env_remove(session::LAUNCHER_RESUME_ENV);
    }
    command
}

/// The grant an event run carries: its own ticket, or none for a map-wide event.
fn event_grant(slug: &str, ticket: Option<&str>) -> Option<String> {
    ticket.map(|id| drive::grant_value(slug, id))
}

/// The checkouts whose origin read ran into its own wall, for a child.
const TIMED_OUT_ENV: &str = "GREENLIFT_ORIGIN_TIMED_OUT";
/// The checkouts the shared wall left unread, for a child.
const NOT_READ_ENV: &str = "GREENLIFT_ORIGIN_NOT_READ";

/// Each variable with its list of checkouts, or `None` to remove it, so that
/// a stale value never reaches a child.
fn unread_env(unread: &OriginsUnread) -> [(&'static str, Option<OsString>); 2] {
    [
        (TIMED_OUT_ENV, &unread.timed_out),
        (NOT_READ_ENV, &unread.not_read),
    ]
    .map(|(name, paths)| {
        let list = join_listed(paths);
        (name, Some(list).filter(|list| !list.is_empty()))
    })
}

/// The paths joined by `:`, over their raw bytes, each with `%` written `%25`
/// and `:` written `%3A`: every path is carried.
#[cfg(unix)]
fn join_listed(paths: &[PathBuf]) -> OsString {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let escaped: Vec<Vec<u8>> = paths
        .iter()
        .map(|path| {
            let bytes = path.as_os_str().as_bytes();
            bytes
                .iter()
                .flat_map(|byte| match byte {
                    b'%' => b"%25".as_slice(),
                    b':' => b"%3A".as_slice(),
                    other => std::slice::from_ref(other),
                })
                .copied()
                .collect()
        })
        .collect();
    OsString::from_vec(escaped.join(&b':'))
}

/// The paths [`join_listed`] wrote.
#[cfg(unix)]
fn split_listed(list: &OsStr) -> Vec<PathBuf> {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    list.as_bytes()
        .split(|byte| *byte == b':')
        .filter(|entry| !entry.is_empty())
        .map(|entry| PathBuf::from(OsString::from_vec(unescaped(entry))))
        .collect()
}

#[cfg(unix)]
fn unescaped(mut entry: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(entry.len());
    loop {
        let (byte, rest) = match entry {
            [b'%', b'2', b'5', rest @ ..] => (b'%', rest),
            [b'%', b'3', b'A', rest @ ..] => (b':', rest),
            [first, rest @ ..] => (*first, rest),
            [] => return bytes,
        };
        bytes.push(byte);
        entry = rest;
    }
}

/// The paths joined by `join_paths`, which quotes `;` and refuses only `"`,
/// which no Windows file name holds: such a path is left out.
#[cfg(not(unix))]
fn join_listed(paths: &[PathBuf]) -> OsString {
    let listed = paths
        .iter()
        .filter(|path| std::env::join_paths([path]).is_ok());
    std::env::join_paths(listed).unwrap_or_default()
}

/// The paths [`join_listed`] wrote.
#[cfg(not(unix))]
fn split_listed(list: &OsStr) -> Vec<PathBuf> {
    std::env::split_paths(list)
        .filter(|path| !path.as_os_str().is_empty())
        .collect()
}

/// The checkouts `var` names as unread; none outside a drive pass.
fn handed_down(var: impl Fn(&str) -> Option<OsString>) -> OriginsUnread {
    // Outside a pass the variables are stale: a session may carry them.
    if !drive::is_pass(var(drive::PASS_ENV)) {
        return OriginsUnread::default();
    }
    let paths = |name: &str| var(name).map_or_else(Vec::new, |list| split_listed(&list));
    OriginsUnread {
        timed_out: paths(TIMED_OUT_ENV),
        not_read: paths(NOT_READ_ENV),
    }
}

/// Seeds a command's gate with what the drive pass that runs it could not
/// read, so that it asks none of those checkouts again.
pub(super) fn inherit_unread(gate: &Gate) {
    gate.inherit_unread(handed_down(|name| std::env::var_os(name)));
}

#[derive(Default)]
struct SelfExec {
    /// Shares the origin reads of the pass's gate, once there is one.
    origins: OnceLock<Gate>,
}

impl SelfExec {
    fn command(&self, exe: &std::path::Path, args: &[String]) -> Command {
        let mut command = pass_command(exe, args);
        let unread = self.origins.get().map(Gate::origins_unread);
        for (name, list) in unread_env(&unread.unwrap_or_default()) {
            match list {
                Some(list) => command.env(name, list),
                None => command.env_remove(name),
            };
        }
        command
    }
}

impl Greenlift for SelfExec {
    fn share_origins(&self, gate: &Gate) {
        // Only the reads are asked of it, so its budget is never spent. One
        // `SelfExec` drives once.
        let _ = self.origins.set(gate.budgeted(Duration::MAX)); // a second gate is not taken
    }

    fn run(&self, args: &[String]) -> std::io::Result<Ran> {
        let mut command = self.command(&std::env::current_exe()?, args);
        // Its own group: a Ctrl-C stops the pass between steps, never a
        // claim or a launch half way through.
        greenlift_core::procs::own_process_group(&mut command);
        let output = command.output()?;
        Ok(Ran {
            code: output.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }

    fn run_within(&self, args: &[String], wall: Duration) -> std::io::Result<Ran> {
        // No cancel flag: a claim cut short would leave its ticket in doubt.
        run_bounded(self.command(&std::env::current_exe()?, args), wall, None)
    }

    fn probe(&self, args: &[String]) -> std::io::Result<Ran> {
        run_bounded(
            self.command(&std::env::current_exe()?, args),
            PROBE_WALL,
            Some(interrupt::flag()),
        )
    }

    fn probe_all(&self, commands: &[Vec<String>]) -> Vec<std::io::Result<Ran>> {
        let exe = match std::env::current_exe() {
            Ok(exe) => exe,
            Err(error) => {
                let said = |_| Err(std::io::Error::new(error.kind(), error.to_string()));
                return commands.iter().map(said).collect();
            }
        };
        let commands = commands.iter().map(|args| self.command(&exe, args));
        run_all_bounded(commands.collect(), PROBE_WALL, interrupt::flag())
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
    starts: Vec<Started>,
    /// Which of `lines` the walk's own output already prints.
    walked: std::ops::Range<usize>,
    waiting: Option<Waiting>,
    /// Why the API gate starts nothing.
    api_held: Option<String>,
    /// The tickets said to wait on an outside release.
    on_release: BTreeSet<String>,
    /// The line that says which event runs got no host place, and why.
    held_back_runs: Option<String>,
    /// The `finish` events whose branch the pass read as held: it asks no
    /// more of them, and they take no place.
    owner_held: BTreeSet<String>,
    /// The board read of the step under way, shared by its `finish` events.
    board: Option<owner::Board>,
    /// What the pass saw that says why its bumped tickets wait.
    observed: bump_waits::Seen,
}

impl Report {
    fn say(&mut self, line: String) {
        self.lines.push(line);
    }

    /// Marks the lines from `before` on as the walk's, and gives them. The
    /// walk is the only one to say lines between its first and its last.
    fn walked(&mut self, before: usize) -> Vec<String> {
        if self.walked.is_empty() {
            self.walked.start = before;
        }
        self.walked.end = self.lines.len();
        self.lines[before..].to_vec()
    }

    /// `; 3 ready, <why>`, or nothing when no ready ticket was left.
    fn waiting_suffix(&self) -> String {
        self.waiting
            .as_ref()
            .map_or_else(String::new, |waiting| format!("; {waiting}"))
    }

    fn summary(&self) -> String {
        let on_release = match self.on_release.len() {
            0 => String::new(),
            count => format!("; {count} waiting on an outside release"),
        };
        format!("{}{on_release}", self.gated_summary())
    }

    /// The pass summary; while the API gate holds, a pass that did nothing
    /// says why in place of `nothing to start`.
    fn gated_summary(&self) -> String {
        let Some(held) = &self.api_held else {
            return self.pass_summary();
        };
        let acted = self.launched + self.events + self.held + self.failures > 0;
        if self.skipped.is_some() {
            self.pass_summary()
        } else if acted {
            format!("{}; {held}", self.pass_summary())
        } else {
            let waiting = self.waiting_suffix();
            format!("idle: {held}{waiting}")
        }
    }

    fn pass_summary(&self) -> String {
        let runs = self
            .held_back_runs
            .as_ref()
            .map_or_else(String::new, |line| format!("; {line}"));
        match &self.skipped {
            Some(reason) => format!("idle: {reason}"),
            None if self.launched + self.events + self.held + self.failures == 0 => {
                match (&self.tripwire, self.main_red.idle_text()) {
                    (Some(line), _) => format!("idle: {line}{runs}"),
                    (None, Some(text)) => format!("{text}{runs}"),
                    (None, None) => {
                        let why = match (&self.waiting, &self.held_back_runs) {
                            (Some(waiting), _) => format!("{waiting}{runs}"),
                            (None, Some(line)) => line.clone(),
                            (None, None) => "nothing to start".to_string(),
                        };
                        format!("idle: {why}{}", self.main_red.pass_suffix())
                    }
                }
            }
            None => {
                let tripped = if self.tripwire.is_some() {
                    "; scope tripwire"
                } else {
                    ""
                };
                let held_back = format!(
                    "{}{}{runs}",
                    self.main_red.pass_suffix(),
                    self.waiting_suffix()
                );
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
pub(super) fn run_seen(entry: &Entry, runs_dir: &Path) -> RunSeen {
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

/// Whether `entry` is a `finish` run still at work. A recorded one that
/// never spawned is not: its own event starts it.
fn finish_run_live(entry: &Entry, runs_dir: &Path) -> bool {
    entry.kind == EventKind::Finish
        && event_run_busy(entry, runs_dir)
        && run_seen(entry, runs_dir) != RunSeen::NeverRan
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
    greenlift: &'a dyn Greenlift,
    reads: Box<dyn MapReads + 'a>,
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
    dues: Dues,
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
    /// The drive's places for event runs, shared by all its maps.
    places: &'a EventPlaces,
    /// The places this map holds, by the event each is for.
    reserved: BTreeMap<String, Place>,
    ready: Vec<String>,
    ranks: Ranks,
    /// Claims this pass holds that no session has taken over.
    unlaunched: BTreeSet<String>,
    /// The open tickets an unmet `waits_on` condition holds, each with the
    /// lines that say so.
    awaiting: BTreeMap<String, releases::Held>,
    /// The open tickets with a `held_on` entry: their holds do not count.
    held_on: BTreeSet<String>,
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
    /// What the pass knows of cluster starts (t58).
    cluster: PassCluster,
    /// The API gate as this pass uses it.
    api: api::PassApi,
    /// The command's hold on the shared primary.
    fleet: &'a fleet::Fleet,
    fleet_rows: fleet::PassRows,
    report: &'a mut Report,
}

/// What ranks this map's ready tickets among the host's.
#[derive(Default)]
struct Ranks {
    /// The ready tickets the pass resumes from their branch.
    resumed: BTreeSet<String>,
    /// The ready tickets whose last session the network cut off.
    interrupted: BTreeSet<String>,
    /// The queued bumps of open tickets, by Unix milliseconds of arrival.
    bumped: BTreeMap<String, u64>,
    /// The bumped tickets an idle launch makes ready again, ranked by their
    /// bump.
    restarting: BTreeSet<String>,
    /// The tickets whose bump a live pass would spend: a dry run orders
    /// them without it.
    spent: BTreeSet<String>,
    /// The open tickets in the factory lane.
    factory: BTreeSet<String>,
    /// Unix seconds since which each ready ticket has been ready.
    ready_since: BTreeMap<String, i64>,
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
    /// By claim key, the one reading of each repository the start walk judges
    /// by; empty until the walk, and kept after it so later judgements read
    /// the same.
    walk_free: BTreeMap<String, u64>,
    floor: u64,
    /// The directory of the checkouts a ticket names.
    root: PathBuf,
    /// The claim key of each checkout asked about, `None` when its budget is
    /// off.
    keys: BTreeMap<String, Option<String>>,
    /// The pass's starts on the Mac charged to the map's own repository.
    own_launched: usize,
}

/// What one pass knows of the cluster (t58).
#[derive(Debug, Clone, Default)]
struct PassCluster {
    /// The launcher entries of machine.toml by checkout name; none when the
    /// settings cannot be read.
    launchers: BTreeMap<String, ClusterLauncher>,
    /// Each open ticket's `place` and, when it names any, repositories.
    tickets: BTreeMap<String, TicketPlace>,
    /// The sessions whose claim is kept until the pass claims their ticket:
    /// no actor started for them.
    kept: BTreeMap<String, String>,
    /// The starts of this pass that took a cluster seat: they use none of
    /// the Mac's room.
    launched: usize,
    /// A pull request still waits to ship: the map is not drained.
    waiting: bool,
}

#[derive(Debug, Clone, Default)]
struct TicketPlace {
    place: Option<greenlift_programme::programme::model::Place>,
    repos: Option<Vec<String>>,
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

#[cfg(test)]
mod tests {
    use super::super::waits::GhReleaseSource;
    use super::eligible::spawn_failure_cause;
    use super::eligible::{capacity_line, io_error, order_rows, EligibleRow, Target};
    use super::pass::{
        next_attempt, parkable_ids, parked_heads, read_drift_while_paused, skip_reason, RetryCost,
    };
    use super::prepare::{prepare, Tools};
    use super::queue::DrivenMaps;
    use super::queue::{drive_maps, DriveMode, Readied};
    use super::tick::{failure_text, pass_fetch, Driven};
    use crate::cli::ctx::StartSwitch;
    use greenlift::shared_state::fake::FakeState;
    use greenlift::shared_state::switch::{FleetSwitch, Mirror};
    use greenlift_programme::programme::orchestrator::{self, Stop};
    use std::sync::Arc;
    /// `programme capacity --json` of an open host with `free` places.
    pub(super) fn capacity_answer(free: u32) -> String {
        json!({
            "free": free, "demand": 0, "cushion": 0, "yielded_to": [],
            "host": {"cap": free, "sessions": 0, "headroom": 0, "free": free},
            "load_gate": "open", "load_shut": null,
        })
        .to_string()
    }

    /// The walk over one prepared map.
    pub(super) fn start_ready(pass: &mut Pass<'_>) -> Result<(), CliError> {
        let switch = StartSwitch::local(&pass.state_dir);
        let walked = queue::start_in_order(&mut [pass], &[], &switch);
        walked
            .failures
            .into_iter()
            .flatten()
            .next()
            .map_or(Ok(()), Err)
    }

    /// One map's whole pass.
    fn run_steps(pass: &mut Pass<'_>, repo_dir: &Path) -> Result<(), CliError> {
        match pass.prepare(repo_dir)? {
            steps::Next::Start => start_ready(pass)?,
            steps::Next::Finish => {}
            steps::Next::Leave => return Ok(()),
        }
        pass.finish(repo_dir)
    }

    #[test]
    fn a_ticket_event_grants_that_ticket_and_a_map_event_none() {
        assert_eq!(event_grant("p", Some("t1")).as_deref(), Some("p/t1"));
        assert_eq!(event_grant("p", None), None);
    }

    #[test]
    fn a_child_is_told_each_list_and_an_empty_one_is_removed() {
        // Unix escapes the list separator; Windows refuses `"`, left out.
        let (odd, listed) = if cfg!(windows) {
            ("/r/a\"b", "/r/h")
        } else {
            ("/r/50%:b", "/r/h:/r/50%25%3Ab")
        };
        let unread = OriginsUnread {
            timed_out: Vec::new(),
            not_read: vec![PathBuf::from("/r/h"), PathBuf::from(odd)],
        };
        let [timed_out, not_read] = unread_env(&unread);
        assert_eq!(timed_out, (TIMED_OUT_ENV, None));
        assert_eq!(not_read, (NOT_READ_ENV, Some(OsString::from(listed))));
    }

    #[cfg(unix)]
    #[test]
    fn a_child_reads_back_every_path_the_pass_listed() {
        use std::os::unix::ffi::OsStringExt;
        let unread = OriginsUnread {
            timed_out: ["/r/a:b", "/r/50%", "/r/%3A"].map(PathBuf::from).to_vec(),
            not_read: vec![
                PathBuf::from("/r/%25"),
                PathBuf::from(OsString::from_vec(b"/r/\xff:c".to_vec())),
            ],
        };
        let told = unread_env(&unread);
        let inside = |name: &str| {
            if name == drive::PASS_ENV {
                return Some(OsString::from("1"));
            }
            told.iter()
                .find(|(listed, _)| *listed == name)
                .and_then(|(_, list)| list.clone())
        };
        assert_eq!(handed_down(inside), unread);
    }

    #[test]
    fn unread_checkouts_set_outside_a_pass_are_ignored() {
        let outside = |name: &str| (name == TIMED_OUT_ENV).then(|| OsString::from("/r/h"));
        assert_eq!(handed_down(outside), OriginsUnread::default());
        let inside = |name: &str| {
            if name == drive::PASS_ENV {
                Some(OsString::from("1"))
            } else {
                outside(name)
            }
        };
        assert_eq!(handed_down(inside).timed_out, [PathBuf::from("/r/h")]);
    }

    #[test]
    fn a_pass_command_carries_the_passs_proof() {
        let command = pass_command(
            std::path::Path::new("greenlift"),
            &["programme".to_string()],
        );
        let proof = command
            .get_envs()
            .find(|(name, _)| *name == greenlift_programme::programme::drive::PASS_ENV)
            .and_then(|(_, value)| value);
        assert_eq!(proof, Some(std::ffi::OsStr::new("1")));
    }

    #[test]
    fn a_launch_of_the_pass_drops_the_launcher_variables() {
        let args = ["programme", "launch", "p", "t1"].map(String::from);
        let command = pass_command(std::path::Path::new("greenlift"), &args);
        for name in [session::LAUNCHER_ENV, session::LAUNCHER_RESUME_ENV] {
            let removed = command
                .get_envs()
                .any(|(key, value)| key == name && value.is_none());
            assert!(removed, "{name}");
        }
    }

    use super::*;
    use crate::cli::outcome::CliError;
    use greenlift_programme::programme::drive::{EventHost, HostCount};

    use super::super::now_unix;
    use super::in_process::InProcess;
    use greenlift_programme::programme::budget;
    use greenlift_programme::programme::bumps::{Bumps, TicketRef};
    use greenlift_programme::programme::claim::{self, ClaimKey, Contest};
    use greenlift_programme::programme::gitgate::Gate;
    use greenlift_programme::programme::load::Programme;
    use greenlift_programme::programme::wants::Wants;

    use greenlift_programme::programme::drive::{
        self, Decision, Entry, Event, EventKind, RunState, Store,
    };

    use greenlift_programme::programme::launch::record;
    use greenlift_programme::programme::launch::{self as session, Launch, Launcher};
    use greenlift_programme::programme::load::{RefHead, Source};
    use greenlift_programme::programme::model::MapStatus;
    use greenlift_programme::programme::model::Ticket;
    use greenlift_programme::programme::reap;

    use greenlift_programme::programme::worktree_budget;

    use serde_json::{json, Value};
    use std::cell::{Cell, RefCell};
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::Duration;

    /// The fleet of a test pass on a node whose shared state is local.
    pub(super) fn local_fleet() -> &'static fleet::Fleet {
        Box::leak(Box::new(fleet::Fleet::new(fleet::Setup {
            shared: std::sync::Arc::new(greenlift::shared_state::LocalState::new()),
            node: "local".to_string(),
            host: greenlift::shared_state::tick::HostKind::Mac,
            repos: Vec::new(),
            seats: Box::new(|| 0),
            by: fleet::RunBy::Hand,
            dry_run: false,
            state_dir: PathBuf::new(),
        })))
    }

    struct FixedHost;

    impl EventHost for FixedHost {
        fn count(&self) -> HostCount {
            HostCount {
                cap: u32::MAX,
                live: 0,
            }
        }

        fn load_gate(&self) -> LoadGate {
            LoadGate::Open
        }
    }

    /// Places for any number of event runs. Leaked, so a test pass of any
    /// lifetime can hold them.
    pub(super) fn open_places() -> &'static EventPlaces {
        Box::leak(Box::new(EventPlaces::new(Box::new(FixedHost))))
    }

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
            parkable_ids(&tickets, &BTreeSet::new(), &BTreeSet::new())
                .into_iter()
                .collect::<Vec<_>>(),
            ["open"]
        );
        let head = |ticket: &str| RefHead {
            ticket: ticket.into(),
            tip: "abc".into(),
            committed_unix: 1,
            merged: false,
        };
        let kept = parked_heads(
            vec![head("open"), head("held"), head("closed")],
            &tickets,
            &BTreeSet::new(),
            &BTreeSet::new(),
        );
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].ticket, "open");
    }

    /// A `held_on` ticket's branch is held while its cause is open, and
    /// judged once every cause reads closed (`released`).
    #[test]
    fn a_held_on_branch_is_judged_once_its_cause_closes() {
        let text = "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"open\"\nblocked_by = []\nheld_on = [\"other:p/t1\"]\n+++\n# T\n";
        let (ticket, _) = greenlift_programme::programme::parse::parse_ticket("on", text);
        let tickets: BTreeMap<String, Ticket> =
            [("on".to_string(), ticket.expect("ticket"))].into();
        let head = RefHead {
            ticket: "on".into(),
            tip: "abc".into(),
            committed_unix: 1,
            merged: false,
        };
        let open = BTreeSet::new();
        assert!(parkable_ids(&tickets, &open, &open).is_empty());
        assert!(parked_heads(vec![head.clone()], &tickets, &open, &open).is_empty());
        let released = BTreeSet::from(["on".to_string()]);
        assert_eq!(
            parkable_ids(&tickets, &open, &released)
                .into_iter()
                .collect::<Vec<_>>(),
            ["on"]
        );
        assert_eq!(
            parked_heads(vec![head], &tickets, &open, &released).len(),
            1
        );
    }

    /// f221: a `held:` ticket's branch is judged while the event of that very
    /// head is re-armed or its new run is unsettled, and not after.
    #[test]
    fn a_held_handoff_branch_is_judged_only_while_its_event_is_judged_again() {
        let tickets: BTreeMap<String, Ticket> =
            [ticket_with("held", "open", "## Handoff\n\nheld: waiting\n")].into();
        let settled = Entry {
            kind: EventKind::Ended,
            ticket: Some("held".into()),
            emitted: true,
            ..entry(1, 0)
        };
        let marked = Entry {
            rerun: true,
            ..settled.clone()
        };
        let running = Entry {
            emitted: false,
            earlier: vec![drive::PastRun {
                session: "s0".into(),
                started_at: 1,
                network: false,
            }],
            ..settled.clone()
        };
        let held_again = Entry {
            emitted: true,
            ..running.clone()
        };
        for (entry, seen, tips) in [
            (settled, RunSeen::Fine, vec![]),
            (marked, RunSeen::Fine, vec!["abc"]),
            (running, RunSeen::Fine, vec!["abc"]),
            // Paged, but its run failed with attempts left: a retry is due.
            (held_again.clone(), RunSeen::Failed, vec!["abc"]),
            (held_again, RunSeen::Fine, vec![]),
        ] {
            let mut store = Store::default();
            store.events.insert("stranded:held:abc".into(), entry);
            let judged_again = store.stranded_judged_again(&|_| seen);
            let ids = parkable_ids(&tickets, &judged_again, &BTreeSet::new());
            assert_eq!(ids.is_empty(), tips.is_empty());
            let heads = ["abc", "def"]
                .map(|tip| parked("held", tip, false, 1))
                .to_vec();
            let kept: Vec<String> = parked_heads(heads, &tickets, &judged_again, &BTreeSet::new())
                .into_iter()
                .map(|head| head.tip)
                .collect();
            assert_eq!(kept, tips);
        }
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
            rerun: false,
            place_released: false,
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
        let dir = std::env::temp_dir().join(format!("greenlift-t45-{}", std::process::id()));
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

    impl Greenlift for Interrupting<'_> {
        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            let name = args.get(1).cloned().unwrap_or_default();
            if name == self.at {
                self.raised.set(true);
            }
            let stdout = if name == "capacity" {
                capacity_answer(2)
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
        let greenlift = Interrupting {
            at,
            raised: Cell::new(false),
            calls: RefCell::new(Vec::new()),
        };
        let interrupted = || greenlift.raised.get();
        let mut report = Report::default();
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let mut pass = Pass {
            gate: &gate,
            repo: "alpha".to_string(),
            slug: "p",
            dry_run: false,
            greenlift: &greenlift,
            reads: Box::new(read::tests::Answered(&greenlift)),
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
            dues: Dues::default(),
            closed: BTreeSet::new(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            places: open_places(),
            reserved: BTreeMap::new(),
            ready: vec!["t1".to_string(), "t2".to_string()],
            ranks: Ranks::default(),
            unlaunched: BTreeSet::new(),
            awaiting: BTreeMap::new(),
            held_on: Default::default(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk::default(),
            ended: Vec::new(),
            budget: PassBudget::default(),
            main_red: None,
            cluster: Default::default(),
            api: Default::default(),
            fleet: local_fleet(),
            fleet_rows: Default::default(),
            report: &mut report,
        };
        start_ready(&mut pass).expect("the pass runs");
        pass.release_unlaunched();
        drop(pass);
        greenlift.calls.into_inner()
    }

    #[derive(PartialEq)]
    enum PassMode {
        Live,
        DryRun,
    }

    /// Runs `start_ready` for two ready tickets against `Recording` (capacity
    /// answers free 5) with `pass.log` in `own_dir`; the file's text.
    fn pass_log_after_start_ready(mode: PassMode) -> String {
        let greenlift = Recording {
            launches: String::new(),
            calls: RefCell::new(Vec::new()),
        };
        pass_log_with(&greenlift, mode).1
    }

    /// `start_ready`'s result and the `pass.log` text, against `greenlift`.
    fn pass_log_with(greenlift: &dyn Greenlift, mode: PassMode) -> (Result<(), CliError>, String) {
        let own_dir = greenlift_core::test_support::short_temp_dir("f109-pass-log");
        let mut report = Report::default();
        let result = on_pass(
            greenlift,
            mode,
            (own_dir.to_path_buf(), PathBuf::new()),
            &mut report,
            |pass: &mut Pass<'_>| start_ready(pass),
        );
        (
            result,
            std::fs::read_to_string(own_dir.join("pass.log")).unwrap_or_default(),
        )
    }

    /// Runs `step` on a pass over two ready tickets against `greenlift`, with
    /// `own_dir` and `state_dir` as given.
    fn on_pass(
        greenlift: &dyn Greenlift,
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
            greenlift,
            reads: Box::new(read::tests::Answered(greenlift)),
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
            dues: Dues::default(),
            closed: BTreeSet::new(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            places: open_places(),
            reserved: BTreeMap::new(),
            ready: vec!["t1".to_string(), "t2".to_string()],
            ranks: Ranks::default(),
            unlaunched: BTreeSet::new(),
            awaiting: BTreeMap::new(),
            held_on: Default::default(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk::default(),
            ended: Vec::new(),
            budget: PassBudget::default(),
            main_red: None,
            cluster: Default::default(),
            api: Default::default(),
            fleet: local_fleet(),
            fleet_rows: Default::default(),
            report,
        };
        step(&mut pass)
    }

    /// A greenlift whose `claim` cannot run: the capacity answer still comes.
    struct ClaimFails;

    impl Greenlift for ClaimFails {
        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            match args.get(1).map(String::as_str) {
                Some("claim") => Err(std::io::Error::other("no greenlift")),
                _ => Ok(Ran {
                    code: 0,
                    stdout: capacity_answer(2),
                    stderr: String::new(),
                }),
            }
        }
    }

    /// f200: capacity answers free 7, every launch starts and leaves no
    /// record, every call recorded whole.
    struct Budgeted(RefCell<Vec<Vec<String>>>);

    impl Greenlift for Budgeted {
        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            self.0.borrow_mut().push(args.to_vec());
            let stdout = match args.get(1).map(String::as_str) {
                Some("capacity") => capacity_answer(7),
                _ => String::new(),
            };
            Ok(Ran {
                code: 0,
                stdout,
                stderr: String::new(),
            })
        }
    }

    const GB: u64 = 1_000_000_000;
    const GIB: u64 = 1024 * 1024 * 1024;

    /// One live `start_ready` over 7 ready tickets of repository `k` with
    /// `free` bytes free over a 20 GiB floor, in `state`: the calls made and
    /// the report lines.
    fn footprint_pass(state: &Path, free: u64) -> (Vec<Vec<String>>, Vec<String>) {
        footprint_pass_over(state, free, |_| {})
    }

    /// [`footprint_pass`] over the pass as `set` leaves it.
    fn footprint_pass_over(
        state: &Path,
        free: u64,
        set: impl FnOnce(&mut Pass<'_>),
    ) -> (Vec<Vec<String>>, Vec<String>) {
        let greenlift = Budgeted(RefCell::new(Vec::new()));
        let interrupted = || false;
        let mut report = Report::default();
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let mut pass = Pass {
            gate: &gate,
            repo: "happier".to_string(),
            slug: "p",
            dry_run: false,
            greenlift: &greenlift,
            reads: Box::new(read::tests::Answered(&greenlift)),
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
            dues: Dues::default(),
            closed: BTreeSet::new(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            places: open_places(),
            reserved: BTreeMap::new(),
            ready: (1..=7).map(|n| format!("f0{n}")).collect(),
            ranks: Ranks::default(),
            unlaunched: BTreeSet::new(),
            awaiting: BTreeMap::new(),
            held_on: Default::default(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk {
                repo_key: Some("k".into()),
                repo_dir: PathBuf::new(),
                free: Some(free),
                floor: 20 * GIB,
                ..PassDisk::default()
            },
            ended: Vec::new(),
            budget: PassBudget::default(),
            main_red: None,
            cluster: Default::default(),
            api: Default::default(),
            fleet: local_fleet(),
            fleet_rows: Default::default(),
            report: &mut report,
        };
        set(&mut pass);
        start_ready(&mut pass).expect("the pass runs");
        drop(pass);
        let calls = greenlift.0.into_inner();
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

    /// A git checkout `b` under `state`, with a measure of `bytes`: its claim
    /// key.
    fn checkout_b(state: &Path, bytes: u64) -> String {
        let dir = state.join("root/b");
        std::fs::create_dir_all(&dir).expect("dir");
        let made = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&dir)
            .status()
            .expect("git");
        assert!(made.success());
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let common = greenlift_programme::programme::load::git_common_dir(&gate, &dir);
        let key = greenlift_programme::programme::claim::repo_key(&common.expect("common dir"));
        let measure = worktree_budget::NewMeasure {
            source: worktree_budget::MeasureSource::Reap("prog/b/old".into()),
            bytes,
        };
        worktree_budget::record(state, &key, &[measure], 1).expect("seed");
        key
    }

    /// Two tickets of the map and `x01`, which names `b` alone.
    fn with_a_ticket_of_b(pass: &mut Pass<'_>) {
        pass.ready = ["f01", "f02", "x01"].map(String::from).into();
        pass.disk.root = pass.state_dir.join("root");
        let named = TicketPlace {
            place: None,
            repos: Some(vec!["b".into()]),
        };
        pass.cluster.tickets.insert("x01".into(), named);
    }

    #[test]
    fn a_ticket_of_another_repository_starts_though_the_maps_budget_is_full() {
        let state = greenlift_core::test_support::short_temp_dir("elsewhere-room");
        worktree_budget::record(&state, "k", &[seed("prog/p/old")], 1).expect("seed");
        checkout_b(&state, 33_000_000);
        let (calls, lines) = footprint_pass_over(&state, 27 * GB, with_a_ticket_of_b);
        let claimed: Vec<&str> = calls
            .iter()
            .filter(|call| call[1] == "claim")
            .map(|call| call[3].as_str())
            .collect();
        assert_eq!(claimed, ["x01"]);
        assert_eq!(capacity_ready(&calls).as_deref(), Some("1"));
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("worktree budget: happier allows 0")
                    && line.contains("starting 0 of 2 ready in happier;")),
            "{lines:?}"
        );
    }

    #[test]
    fn a_ticket_of_a_full_repository_waits_and_says_which() {
        let state = greenlift_core::test_support::short_temp_dir("elsewhere-full");
        worktree_budget::record(&state, "k", &[seed("prog/p/old")], 1).expect("seed");
        checkout_b(&state, 7 * GB);
        let (calls, lines) = footprint_pass_over(&state, 27 * GB, with_a_ticket_of_b);
        assert_eq!(claims(&calls), 0, "{calls:?}");
        assert_eq!(capacity_ready(&calls).as_deref(), Some("0"));
        assert!(
            lines.iter().any(|line| line
                == "skipped x01: worktree budget (b allows 0); see greenlift programme reap --all --dry-run"),
            "{lines:?}"
        );
    }

    #[test]
    fn the_walk_starts_no_more_tickets_of_a_repository_than_its_budget_allows() {
        // b's 4 GB footprint fits once in the 5.5 GB over the floor; the
        // launches write no record, so only the walk's own count stops x02.
        let state = greenlift_core::test_support::short_temp_dir("elsewhere-twice");
        worktree_budget::record(&state, "k", &[seed("prog/p/old")], 1).expect("seed");
        checkout_b(&state, 4 * GB);
        let (calls, lines) = footprint_pass_over(&state, 27 * GB, |pass| {
            with_a_ticket_of_b(pass);
            pass.ready.push("x02".into());
            let named = TicketPlace {
                place: None,
                repos: Some(vec!["b".into()]),
            };
            pass.cluster.tickets.insert("x02".into(), named);
        });
        let claimed: Vec<&str> = calls
            .iter()
            .filter(|call| call[1] == "claim")
            .map(|call| call[3].as_str())
            .collect();
        assert_eq!(claimed, ["x01"]);
        assert_eq!(capacity_ready(&calls).as_deref(), Some("1"), "b admits one");
        assert!(
            lines.iter().any(|line| line
                == "skipped x02: worktree budget (b allows 0); see greenlift programme reap --all --dry-run"),
            "{lines:?}"
        );
    }

    #[test]
    fn a_running_launch_charged_elsewhere_leaves_the_map_its_room() {
        let state = greenlift_core::test_support::short_temp_dir("elsewhere-running");
        worktree_budget::record(&state, "k", &[seed("prog/p/old")], 1).expect("seed");
        let key = checkout_b(&state, 33_000_000);
        let now = chrono::Utc::now().timestamp();
        let running = record::LaunchRecord {
            version: record::RECORD_VERSION,
            repo: "happier".into(),
            repo_key: "k".into(),
            slug: "other-map".into(),
            ticket: "t1".into(),
            session: "0a000000-0000-4000-8000-0000000000f3".into(),
            driver: "d".into(),
            pid: Some(std::process::id()),
            started: None,
            launcher_pid: None,
            launched_at: now,
            launched_at_ms: None,
            actor: false,
            resume: None,
            heartbeat: None,
            claimed_at: None,
            cluster: false,
            charged: vec![key.clone()],
            by_tick: false,
        };
        record::write(&record::launches_dir(&state), &running).expect("record");
        // 30 GB - 21.47 GB holds one 7 GB worktree.
        let (calls, _) = footprint_pass(&state, 30 * GB);
        assert_eq!(claims(&calls), 1, "{calls:?}");
        let launches = record::launches_dir(&state);
        assert_eq!(
            worktree_budget::in_flight(&launches, &key, now).expect("read"),
            1
        );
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
            launched_at_ms: None,
            actor: false,
            resume: None,
            heartbeat: None,
            claimed_at: None,
            cluster: false,
            charged: Vec::new(),
            by_tick: false,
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
        let greenlift = Budgeted(RefCell::new(Vec::new()));
        let mut report = Report::default();
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let now = chrono::Utc::now().timestamp();
        let mut pass = Pass {
            gate: &gate,
            repo: "happier".to_string(),
            slug: "p",
            dry_run: false,
            greenlift: &greenlift,
            reads: Box::new(read::tests::Answered(&greenlift)),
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
            dues: Dues::default(),
            closed: BTreeSet::new(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            places: open_places(),
            reserved: BTreeMap::new(),
            ready: Vec::new(),
            ranks: Ranks::default(),
            unlaunched: BTreeSet::new(),
            awaiting: BTreeMap::new(),
            held_on: Default::default(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk {
                repo_key: Some("k".into()),
                repo_dir: repo.clone(),
                free: Some(GB),
                floor: 0,
                ..PassDisk::default()
            },
            ended: vec![EndedSession {
                ticket: "f05".into(),
                session: "s1".into(),
                at: now - 60,
            }],
            budget: PassBudget::default(),
            main_red: None,
            cluster: Default::default(),
            api: Default::default(),
            fleet: local_fleet(),
            fleet_rows: Default::default(),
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
        start_ready(&mut pass).expect("the pass runs");
        drop(pass);
        let calls = greenlift.0.into_inner();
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
        let greenlift = Budgeted(RefCell::new(Vec::new()));
        let mut report = Report::default();
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let now = chrono::Utc::now().timestamp();
        let mut pass = Pass {
            gate: &gate,
            repo: "greenlift".to_string(),
            slug: "p",
            dry_run: true,
            greenlift: &greenlift,
            reads: Box::new(read::tests::Answered(&greenlift)),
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
            dues: Dues::default(),
            closed: BTreeSet::new(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            places: open_places(),
            reserved: BTreeMap::new(),
            ready: Vec::new(),
            ranks: Ranks::default(),
            unlaunched: BTreeSet::new(),
            awaiting: BTreeMap::new(),
            held_on: Default::default(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk {
                repo_key: Some("k".into()),
                repo_dir: repo.clone(),
                free: Some(GB),
                floor: 0,
                ..PassDisk::default()
            },
            ended: vec![EndedSession {
                ticket: "f05".into(),
                session: "s1".into(),
                at: now - 60,
            }],
            budget: PassBudget::default(),
            main_red: None,
            cluster: Default::default(),
            api: Default::default(),
            fleet: local_fleet(),
            fleet_rows: Default::default(),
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
        let greenlift = Budgeted(RefCell::new(Vec::new()));
        let mut report = Report::default();
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let now = chrono::Utc::now().timestamp();
        let mut pass = Pass {
            gate: &gate,
            repo: "greenlift".to_string(),
            slug: "p",
            dry_run: true,
            greenlift: &greenlift,
            reads: Box::new(read::tests::Answered(&greenlift)),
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
            dues: Dues::default(),
            closed: BTreeSet::new(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            places: open_places(),
            reserved: BTreeMap::new(),
            ready: Vec::new(),
            ranks: Ranks::default(),
            unlaunched: BTreeSet::new(),
            awaiting: BTreeMap::new(),
            held_on: Default::default(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk {
                repo_key: Some("k".into()),
                repo_dir: repo.clone(),
                free: Some(GB),
                floor: 0,
                ..PassDisk::default()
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
            cluster: Default::default(),
            api: Default::default(),
            fleet: local_fleet(),
            fleet_rows: Default::default(),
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
        let bare: CapacityAnswer = serde_json::from_str(&capacity_answer(2)).expect("parses");
        let answer = CapacityAnswer {
            free: 0,
            demand: 1,
            cushion: 1,
            yielded_to: vec!["a".to_string(), "b".to_string()],
            ..serde_json::from_str(&capacity_answer(0)).expect("parses")
        };
        assert_eq!(
            capacity_line(3, &answer, 0, None),
            "capacity ready=3 free=0 demand=1 cushion=1 launched=0 yielded=a,b budget=off"
        );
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

    impl Greenlift for Recording {
        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            let name = args.get(1).cloned().unwrap_or_default();
            let stdout = match name.as_str() {
                "capacity" => capacity_answer(5),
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
        let greenlift = Recording {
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
            greenlift: &greenlift,
            reads: Box::new(read::tests::Answered(&greenlift)),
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
            dues: Dues::default(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            places: open_places(),
            reserved: BTreeMap::new(),
            ready: ready.iter().map(|id| id.to_string()).collect(),
            ranks: Ranks::default(),
            unlaunched: BTreeSet::new(),
            awaiting: BTreeMap::new(),
            held_on: Default::default(),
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
            cluster: Default::default(),
            api: Default::default(),
            fleet: local_fleet(),
            fleet_rows: Default::default(),
            report: &mut report,
        };
        pass.read_launches().expect("launches");
        pass.read_frontier().expect("frontier");
        start_ready(&mut pass).expect("the pass runs");
        let pending = pass.pending.len();
        let store = pass.events.clone();
        drop(pass);
        let events = std::fs::read_to_string(
            greenlift_programme::programme::orchestrator::events_path(&state),
        )
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).expect("json"))
        .chain((pending > 0).then(|| json!({"kind": "pending_event"})))
        .collect();
        (greenlift.calls.into_inner(), events, store)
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
        let greenlift = Recording {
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
            greenlift: &greenlift,
            reads: Box::new(read::tests::Answered(&greenlift)),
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
            dues: Dues::default(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: ["t2".to_string()].into(),
            evented: ["t3".to_string()].into(),
            listed: BTreeSet::new(),
            parked: heads,
            pending: Vec::new(),
            places: open_places(),
            reserved: BTreeMap::new(),
            ready: Vec::new(),
            ranks: Ranks::default(),
            unlaunched: BTreeSet::new(),
            awaiting: BTreeMap::new(),
            held_on: Default::default(),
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
            cluster: Default::default(),
            api: Default::default(),
            fleet: local_fleet(),
            fleet_rows: Default::default(),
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
        let kept: Vec<String> = parked_heads(heads, &tickets, &BTreeSet::new(), &BTreeSet::new())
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
        let greenlift = Recording {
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
            greenlift: &greenlift,
            reads: Box::new(read::tests::Answered(&greenlift)),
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
            dues: Dues::default(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            places: open_places(),
            reserved: BTreeMap::new(),
            ready: Vec::new(),
            ranks: Ranks::default(),
            unlaunched: BTreeSet::new(),
            awaiting: BTreeMap::new(),
            held_on: Default::default(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: low,
            disk: PassDisk::default(),
            ended: Vec::new(),
            budget: PassBudget::default(),
            main_red: None,
            cluster: Default::default(),
            api: Default::default(),
            fleet: local_fleet(),
            fleet_rows: Default::default(),
            report: &mut report,
        };
        run_steps(&mut pass, &state).expect("the pass runs");
        let skipped = pass.report.skipped.clone();
        drop(pass);
        let names = greenlift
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

    impl Greenlift for ReadyOne {
        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            let name = args.get(1).cloned().unwrap_or_default();
            let stdout = match name.as_str() {
                "capacity" => &capacity_answer(5),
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
        let greenlift = ReadyOne(RefCell::new(Vec::new()));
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
            greenlift: &greenlift,
            reads: Box::new(read::tests::Answered(&greenlift)),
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
            dues: Dues::default(),
            status: Some(MapStatus::Approved),
            anchored: true,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            places: open_places(),
            reserved: BTreeMap::new(),
            ready: Vec::new(),
            ranks: Ranks::default(),
            unlaunched: BTreeSet::new(),
            awaiting: BTreeMap::new(),
            held_on: Default::default(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk::default(),
            ended: Vec::new(),
            budget: PassBudget::default(),
            main_red: None,
            cluster: Default::default(),
            api: Default::default(),
            fleet: local_fleet(),
            fleet_rows: Default::default(),
            report: &mut report,
        };
        run_steps(&mut pass, state).expect("the pass runs");
        let said = pass.report.lines.clone();
        let store = pass.events.clone();
        drop(pass);
        (greenlift.0.into_inner(), said, store)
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
            said.iter().any(|line| line == "would launch t1 (approved)"),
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
            until: "greenlift:p/d1".into(),
            unreadable: None,
        };
        read_drift_while_paused(&temp, "k", "p", &doc, &held);
        let events = drift_events(&temp);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["until"], "greenlift:p/d1");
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
        let greenlift = Recording {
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
            greenlift: &greenlift,
            reads: Box::new(read::tests::Answered(&greenlift)),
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
            dues: Dues::default(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            places: open_places(),
            reserved: BTreeMap::new(),
            ready: Vec::new(),
            ranks: Ranks::default(),
            unlaunched: BTreeSet::new(),
            awaiting: BTreeMap::new(),
            held_on: Default::default(),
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
            cluster: Default::default(),
            api: Default::default(),
            fleet: local_fleet(),
            fleet_rows: Default::default(),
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
            ["capacity", "claim", "launch"]
        );
    }

    /// f205: a host with `free` places; `claim` and `launch` succeed; every
    /// call recorded.
    struct Slots {
        free: u32,
        /// The exit code of `launch`.
        launch_code: i32,
        calls: RefCell<Vec<Vec<String>>>,
    }

    impl Greenlift for Slots {
        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            self.calls.borrow_mut().push(args.to_vec());
            let stdout = match args.get(1).map(String::as_str) {
                Some("capacity") => capacity_answer(self.free),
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
        fn new(free: u32) -> Self {
            Self {
                free,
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
        greenlift: &dyn Greenlift,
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
            greenlift,
            reads: Box::new(read::tests::Answered(greenlift)),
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
            dues: Dues::default(),
            closed: BTreeSet::new(),
            status: Some(status),
            anchored: false,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            places: open_places(),
            reserved: BTreeMap::new(),
            ready: Vec::new(),
            ranks: Ranks::default(),
            unlaunched: BTreeSet::new(),
            awaiting: BTreeMap::new(),
            held_on: Default::default(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk::default(),
            ended: Vec::new(),
            budget: PassBudget::default(),
            main_red: None,
            cluster: Default::default(),
            api: Default::default(),
            fleet: local_fleet(),
            fleet_rows: Default::default(),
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
        // Full host: nothing starts and the entry stays.
        let full = Slots::new(0);
        let state = bump_pass(
            "f205-full",
            MapStatus::Approved,
            &full,
            &["t2"],
            &["t1", "t2"],
            |pass| {
                pass.read_frontier().expect("frontier");
                start_ready(pass).expect("pass");
            },
        );
        assert!(full.launched().is_empty(), "{:?}", full.calls.borrow());
        let queued = Bumps::in_state_dir(&state).list().expect("queue");
        assert_eq!(queued.len(), 1);
        assert!(!events_of(&state).contains("ticket_bump_launched"));
        // One slot frees: the bumped ticket starts, not the earlier-ready t1.
        let one = Slots::new(1);
        let state = bump_pass(
            "f205-one",
            MapStatus::Approved,
            &one,
            &["t2"],
            &["t1", "t2"],
            |pass| {
                pass.read_frontier().expect("frontier");
                start_ready(pass).expect("pass");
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
        assert_eq!(Bumps::in_state_dir(&state).list().expect("queue").len(), 1);
        let events = events_of(&state);
        assert!(events.contains("ticket_bump_launched"), "{events}");
        assert!(
            events.contains("alpha:p/t2") && events.contains("person"),
            "{events}"
        );
        assert!(events.contains("t111 unblocks five"), "{events}");
    }

    #[test]
    fn a_standing_maps_bumped_ticket_takes_the_place_demand_asks_for() {
        let slots = Slots::new(1);
        bump_pass(
            "f205-standing",
            MapStatus::Standing,
            &slots,
            &["t2"],
            &["t1", "t2"],
            |pass| {
                let asking = ClaimKey {
                    repo_key: "k".to_string(),
                    slug: "asking".to_string(),
                };
                Wants::in_state_dir(&pass.state_dir)
                    .write(&asking, 3, now_unix())
                    .expect("want record");
                pass.read_frontier().expect("frontier");
                start_ready(pass).expect("pass");
                assert_eq!(
                    pass.report
                        .starts
                        .iter()
                        .map(|one| one.id.as_str())
                        .collect::<Vec<_>>(),
                    ["t2"]
                );
            },
        );
    }

    #[test]
    fn a_bump_never_launches_past_the_bumped_free_count_or_in_a_dry_run() {
        let two = Slots::new(1);
        bump_pass(
            "f205-cap",
            MapStatus::Approved,
            &two,
            &["t1", "t2"],
            &["t1", "t2"],
            |pass| {
                pass.read_frontier().expect("frontier");
                start_ready(pass).expect("pass");
                assert_eq!(pass.launched, 1);
            },
        );
        assert_eq!(two.launched().len(), 1);
        let dry = Slots::new(1);
        let state = bump_pass(
            "f205-dry",
            MapStatus::Approved,
            &dry,
            &["t2"],
            &["t1", "t2"],
            |pass| {
                pass.dry_run = true;
                pass.read_frontier().expect("frontier");
                start_ready(pass).expect("pass");
            },
        );
        assert!(dry.launched().is_empty());
        assert_eq!(Bumps::in_state_dir(&state).list().expect("queue").len(), 1);
    }

    #[test]
    fn a_closed_ticket_leaves_the_queue_with_a_journal_line() {
        let slots = Slots::new(1);
        let state = bump_pass(
            "f205-closed",
            MapStatus::Approved,
            &slots,
            &["t2"],
            &["t1"],
            |pass| {
                assert!(pass.queued_bumps().is_empty());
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
        let mut slots = Slots::new(1);
        slots.launch_code = 1;
        let state = bump_pass(
            "f205-fail",
            MapStatus::Approved,
            &slots,
            &["t2"],
            &["t1", "t2"],
            |pass| {
                pass.read_frontier().expect("frontier");
                start_ready(pass).expect("pass");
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

    /// A host with one place whose `launches` answers the rows set last and
    /// whose frontier is empty, so only the pass itself makes a ticket ready.
    #[derive(Default)]
    struct Launched {
        rows: RefCell<String>,
    }

    impl Greenlift for Launched {
        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            let stdout = match args.get(1).map(String::as_str) {
                Some("capacity") => capacity_answer(1),
                Some("launch") => "started s".to_string(),
                Some("launches") => self.rows.borrow().clone(),
                Some("frontier") => "[]".to_string(),
                _ => String::new(),
            };
            Ok(Ran {
                code: 0,
                stdout,
                stderr: String::new(),
            })
        }
    }

    /// A launch of t2 as `launches --json` lists it.
    fn launch_of_t2(session: &str, state: &str, launched_at: i64) -> Value {
        json!({"ticket": "t2", "session": session, "state": state,
            "launched_at": launched_at, "cluster": false, "unstarted": false})
    }

    /// Writes what the detaching shell left of `session`, dated now.
    fn exit_file(state_dir: &Path, session: &str, text: &str) {
        let launches = record::launches_dir(state_dir);
        std::fs::create_dir_all(&launches).expect("launches");
        std::fs::write(record::exit_path(&launches, session), text).expect("exit");
    }

    /// Reads `row` as a later pass would: what an earlier one decided about
    /// its tickets is gone, its events stay.
    fn read_row(pass: &mut Pass<'_>, mock: &Launched, row: Value) {
        *mock.rows.borrow_mut() = Value::Array(vec![row]).to_string();
        pass.ready.clear();
        pass.evented.clear();
        pass.running.clear();
        pass.ranks = Ranks::default();
        // The order of a pass (`steps.rs`).
        pass.read_launches().expect("launches");
        pass.read_stranded();
        pass.read_frontier().expect("frontier");
    }

    /// One pass over `row`, t2 bumped; `set` shapes the pass first.
    fn covered_pass(
        tag: &str,
        row: Value,
        set: impl FnOnce(&mut Pass<'_>),
        check: impl FnOnce(&mut Pass<'_>),
    ) -> greenlift_core::test_support::TempDir {
        let mock = Launched::default();
        bump_pass(
            tag,
            MapStatus::Approved,
            &mock,
            &["t2"],
            &["t1", "t2"],
            |pass| {
                pass.now = now_unix();
                pass.store_path = pass.own_dir.join("events.json");
                set(pass);
                read_row(pass, &mock, row);
                check(pass);
            },
        )
    }

    fn queued(state: &Path) -> usize {
        Bumps::in_state_dir(state).list().expect("queue").len()
    }

    #[test]
    fn an_idle_bumped_launch_starts_again_twice_and_is_then_judged() {
        let mock = Launched::default();
        let state = bump_pass(
            "bump-idle",
            MapStatus::Approved,
            &mock,
            &["t2"],
            &["t1", "t2"],
            |pass| {
                pass.now = now_unix();
                pass.store_path = pass.own_dir.join("events.json");
                let idle = |session| launch_of_t2(session, "ended", now_unix() - 10);
                exit_file(&pass.state_dir, "s1", "1");
                read_row(pass, &mock, idle("s1"));
                assert_eq!(pass.ready, ["t2"]);
                assert!(pass.pending.is_empty(), "{:?}", pass.pending);
                assert_eq!(pass.events.counted_holds("t2"), 0);
                start_ready(pass).expect("start");
                assert_eq!(pass.report.starts[0].id, "t2");
                assert_eq!(pass.report.starts[0].tier, "bumped");
                // The same session, read again, is recorded once.
                read_row(pass, &mock, idle("s1"));
                read_row(pass, &mock, idle("s2"));
                assert_eq!(pass.ready, ["t2"]);
                assert!(pass.pending.is_empty(), "{:?}", pass.pending);
                read_row(pass, &mock, idle("s3"));
                assert!(pass.ready.is_empty(), "{:?}", pass.ready);
                assert_eq!(pass.pending.len(), 1, "{:?}", pass.pending);
            },
        );
        assert_eq!(queued(&state), 1);
        let events = events_of(&state);
        assert_eq!(events.matches("ticket_bump_kept").count(), 3, "{events}");
        assert!(!events.contains("ticket_bump_spent"), "{events}");
        let log = std::fs::read_to_string(state.join("own/pass.log")).expect("pass.log");
        assert_eq!(log.matches("bump kept t2").count(), 3, "{log}");
        assert!(log.contains("judged as any ended launch"), "{log}");
    }

    #[test]
    fn a_report_or_five_minutes_alive_spends_the_bump() {
        for (tag, state_word, age, why) in [
            ("bump-done", "done", 10, "report"),
            ("bump-held", "held", 10, "report"),
            ("bump-lived", "ended", 3600, "lived"),
        ] {
            let mut row = launch_of_t2("s1", state_word, now_unix() - age);
            if state_word != "ended" {
                row["report"] = json!({"text": "HELD person: a key"});
            }
            let state = covered_pass(
                tag,
                row,
                |pass| exit_file(&pass.state_dir, "s1", "0"),
                |_| {},
            );
            assert_eq!(queued(&state), 0, "{tag}");
            let events = events_of(&state);
            assert!(
                events.contains("ticket_bump_spent")
                    && events.contains(&format!("\"why\":\"{why}\"")),
                "{tag}: {events}"
            );
        }
    }

    #[test]
    fn an_undated_exit_or_a_launch_in_the_bumps_second_spends_nothing() {
        let empty = covered_pass(
            "bump-empty",
            launch_of_t2("s1", "ended", now_unix() - 3600),
            |pass| exit_file(&pass.state_dir, "s1", ""),
            |pass| assert_eq!(pass.ready, ["t2"]),
        );
        assert_eq!(queued(&empty), 1);
        assert!(!events_of(&empty).contains("ticket_bump_spent"));
        // The bump arrived at 10 ms, the launch in that same second.
        let same = covered_pass(
            "bump-second",
            launch_of_t2("s1", "ended", 0),
            |pass| exit_file(&pass.state_dir, "s1", "0"),
            |pass| assert_eq!(pass.pending.len(), 1),
        );
        assert_eq!(queued(&same), 1);
        let events = events_of(&same);
        assert!(
            !events.contains("ticket_bump_spent") && !events.contains("ticket_bump_kept"),
            "{events}"
        );
    }

    #[test]
    fn a_dry_run_says_what_a_bumped_launch_means_and_writes_nothing() {
        for (tag, age) in [("bump-dry-idle", 10), ("bump-dry-lived", 3600)] {
            let state = covered_pass(
                tag,
                launch_of_t2("s1", "ended", now_unix() - age),
                |pass| {
                    pass.dry_run = true;
                    exit_file(&pass.state_dir, "s1", "0");
                },
                |pass| {
                    assert_eq!(pass.ready == ["t2"], age == 10, "{:?}", pass.ready);
                    assert_eq!(pass.ranks.bumped.contains_key("t2"), age == 10);
                },
            );
            assert_eq!(queued(&state), 1);
            assert_eq!(events_of(&state), "");
            assert!(!state.join("programme-bumps/idle").exists());
            assert!(!state.join("own/pass.log").exists());
        }
    }

    #[test]
    fn an_idle_launch_with_its_own_rule_is_not_restarted_by_the_bump() {
        let idle = || launch_of_t2("s1", "ended", now_unix() - 10);
        // An unmerged branch (ADR-0028: salvaged).
        let branch = covered_pass(
            "bump-branch",
            idle(),
            |pass| pass.parked = vec![parked("t2", "aaa", false, 0)],
            |_| {},
        );
        // A release covers it.
        let released = covered_pass(
            "bump-released",
            idle(),
            |pass| {
                pass.events.release("t2", now_unix() + 1);
            },
            |_| {},
        );
        // The network cut it off.
        let cut_off = covered_pass(
            "bump-cut",
            idle(),
            |pass| {
                pass.api = api::PassApi::new(greenlift_programme::programme::outage::Target::At {
                    host: "localhost".to_string(),
                    port: 1,
                });
                let launches = record::launches_dir(&pass.state_dir);
                std::fs::create_dir_all(&launches).expect("launches");
                let result = json!({"type": "result", "subtype": "success", "is_error": true,
                    "session_id": "s1", "result": "getaddrinfo ENOTFOUND"});
                std::fs::write(record::result_path(&launches, "s1"), result.to_string())
                    .expect("result");
            },
            |_| {},
        );
        for state in [branch, released, cut_off] {
            assert_eq!(queued(&state), 1);
            let events = events_of(&state);
            assert!(!events.contains("ticket_bump_kept"), "{events}");
        }
        // A merged branch is no salvage: the bump restarts it, and the
        // parked head is not read as a stranded one.
        let merged = covered_pass(
            "bump-merged",
            idle(),
            |pass| pass.parked = vec![parked("t2", "aaa", true, 0)],
            |pass| {
                assert_eq!(pass.ready, ["t2"]);
                assert!(pass.pending.is_empty(), "{:?}", pass.pending);
            },
        );
        assert_eq!(queued(&merged), 1);
        // One the map keeps back is judged at once.
        let kept_back = covered_pass(
            "bump-kept-back",
            idle(),
            |pass| {
                pass.fleet_rows.kept_back.insert("t2".to_string());
            },
            |pass| assert_eq!(pass.pending.len(), 1, "{:?}", pass.pending),
        );
        assert_eq!(queued(&kept_back), 1);
        assert!(!events_of(&kept_back).contains("ticket_bump_kept"));
        // One not due yet keeps its bump and waits for the date.
        let not_due = covered_pass(
            "bump-due",
            idle(),
            |pass| {
                let (id, mut ticket) = ticket_with("t2", "open", "");
                let today = chrono::Local::now().date_naive();
                ticket.due = today.succ_opt();
                pass.dues = Dues::of(&[(id, ticket)].into(), today);
            },
            |pass| {
                assert!(pass.ready.is_empty(), "{:?}", pass.ready);
                assert!(pass.pending.is_empty(), "{:?}", pass.pending);
            },
        );
        assert_eq!(queued(&not_due), 1);
    }

    #[test]
    fn a_cluster_launch_spends_the_bump_only_once_an_actor_started() {
        for (tag, unstarted, left) in [("bump-actor", false, 0), ("bump-no-actor", true, 1)] {
            let mut row = launch_of_t2("s1", "ended", now_unix() - 10);
            row["cluster"] = json!(true);
            row["unstarted"] = json!(unstarted);
            let state = covered_pass(tag, row, |_| {}, |_| {});
            assert_eq!(queued(&state), left, "{tag}");
            let events = events_of(&state);
            assert_eq!(
                events.contains("\"why\":\"cluster\""),
                !unstarted,
                "{events}"
            );
            assert!(!events.contains("ticket_bump_kept"), "{events}");
        }
    }

    #[test]
    fn a_running_bumped_ticket_stays_queued_though_it_reads_closed_and_waits_for_nothing() {
        let mock = Launched::default();
        let state = bump_pass(
            "bump-running",
            MapStatus::Approved,
            &mock,
            &["t2"],
            &["t1"],
            |pass| {
                read_row(pass, &mock, launch_of_t2("s1", "running", now_unix()));
                pass.judge_bumps_under_the_floor();
            },
        );
        assert_eq!(queued(&state), 1);
        let events = events_of(&state);
        assert!(!events.contains("ticket_unbumped"), "{events}");
        assert!(!events.contains("ticket_bump_waiting"), "{events}");
        assert!(!state.join("programme-bumps/waits").exists());
    }

    #[test]
    fn under_the_disk_floor_a_bump_starts_nothing() {
        let slots = Slots::new(3);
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
                run_steps(pass, Path::new(".")).expect("steps");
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
        let Err(error) = run_bounded(command, Duration::from_secs(1), None) else {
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
                "printf %s \"$GREENLIFT_DRIVE_PASS\"; exit 3".to_string(),
            ],
        );
        let ran = run_bounded(command, Duration::from_secs(60), None).expect("runs");
        assert_eq!(ran.code, 3);
        assert_eq!(ran.stdout, "1");
    }

    #[test]
    fn a_timeout_names_the_last_stderr_lines_on_one_line() {
        let wall = Duration::from_secs(300);
        let clean = GroupKill::Killed;
        assert_eq!(timed_out_text(wall, "", &clean), "timed out after 300 s");
        assert_eq!(
            timed_out_text(wall, "a\nb\n\nc\nd\n", &clean),
            "timed out after 300 s (b | c | d)"
        );
        let long = "x".repeat(500);
        let text = timed_out_text(wall, &long, &clean);
        assert!(!text.contains('\n'));
        assert_eq!(text.len(), "timed out after 300 s ()".len() + 200);
    }

    #[test]
    fn a_timeout_ends_with_what_the_kill_left_running() {
        let wall = Duration::from_secs(300);
        let left = GroupKill::Refused {
            detail: "still running after the kill: pid 7".to_string(),
        };
        assert_eq!(
            timed_out_text(wall, "", &left),
            "timed out after 300 s; still running after the kill: pid 7"
        );
        let text = timed_out_text(wall, &"x".repeat(500), &left);
        assert!(
            text.ends_with("x); still running after the kill: pid 7"),
            "{text}"
        );
    }

    /// A probe at work: `/bin/sh` running `script`, whose `$1` is the file it
    /// writes the pid of the process under test to. It runs to a wall of
    /// [`PROBE_TEST_WALL`], and answers the error and that pid.
    #[cfg(unix)]
    fn probe_to_its_wall(name: &str, script: &str) -> (String, u32) {
        let dir = greenlift_core::test_support::short_temp_dir(name);
        let pid_file = dir.join("pid");
        let mut command = pass_command(
            Path::new("/bin/sh"),
            &["-c".to_string(), script.to_string(), "sh".to_string()],
        );
        command.arg(&pid_file).current_dir(&dir);
        let Err(error) = run_bounded(command, PROBE_TEST_WALL, None) else {
            panic!("the probe is ended at its wall");
        };
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut, "{error}");
        assert!(
            dir.join("pid.up").exists(),
            "the process was not up before the wall"
        );
        let pid = std::fs::read_to_string(&pid_file).expect("the probe wrote a pid");
        (error.to_string(), pid.trim().parse().expect("a pid"))
    }

    /// Long enough for `sh`, `perl` and `git` to start on a loaded machine:
    /// the slowest of 18 starts took 238 ms, at a load of 180 to 290.
    #[cfg(unix)]
    const PROBE_TEST_WALL: Duration = Duration::from_secs(5);

    /// A real git in a process group of its own, as a probe starts one.
    #[cfg(unix)]
    const GIT_IN_ITS_OWN_GROUP: &str =
        "perl -e 'setpgrp(0,0); exec @ARGV' git -c 'alias.nap=!sleep 600' nap";

    /// Waits until the group whose pid `$1` holds is up, then says so. Not
    /// `kill -0`: dash, the `/bin/sh` of Ubuntu, refuses it before `--`.
    #[cfg(unix)]
    const GIT_IS_UP: &str =
        r#"until kill -s 0 -- "-$(cat "$1")" 2>/dev/null; do sleep 0.1; done; echo up > "$1.up""#;

    /// Whether the group `pid` led and `pid` itself are gone, giving whoever
    /// adopted them time to reap; kills what is not, so a failure leaks none.
    #[cfg(unix)]
    fn group_is_gone(pid: u32) -> bool {
        use greenlift_core::procs::{alive, group_alive, kill_group};
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while alive(pid) || group_alive(pid, None) {
            if std::time::Instant::now() >= deadline {
                kill_group(pid);
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        true
    }

    #[cfg(unix)]
    #[test]
    fn a_bounded_run_ends_the_git_a_probe_put_in_its_own_group() {
        let script = format!("{GIT_IN_ITS_OWN_GROUP} & echo $! > \"$1\"; {GIT_IS_UP}; wait");
        let (_, git) = probe_to_its_wall("t69-git", &script);
        assert!(group_is_gone(git), "git {git} outlived its probe");
    }

    #[cfg(unix)]
    #[test]
    fn a_raised_flag_ends_the_git_a_probe_put_in_its_own_group() {
        let dir = greenlift_core::test_support::short_temp_dir("t69-cancel");
        let pid_file = dir.join("pid");
        let script = format!("{GIT_IN_ITS_OWN_GROUP} & echo $! > \"$1\"; wait");
        let mut command = pass_command(
            Path::new("/bin/sh"),
            &["-c".to_string(), script, "sh".to_string()],
        );
        command.arg(&pid_file).current_dir(&dir);
        let raised = AtomicBool::new(false);
        let written = || {
            std::fs::read_to_string(&pid_file)
                .ok()
                .and_then(|text| text.trim().parse::<u32>().ok())
        };
        let (ran, git) = std::thread::scope(|scope| {
            let signal = scope.spawn(|| {
                // The git leads its group once `perl` has run.
                let deadline = std::time::Instant::now() + Duration::from_secs(30);
                let mut git = written();
                while !git.is_some_and(|pid| greenlift_core::procs::group_alive(pid, None))
                    && std::time::Instant::now() < deadline
                {
                    std::thread::sleep(Duration::from_millis(10));
                    git = written();
                }
                raised.store(true, std::sync::atomic::Ordering::SeqCst);
                git
            });
            let ran = run_bounded(command, Duration::from_secs(60), Some(&raised));
            (ran, signal.join().expect("the signal thread"))
        });
        let Err(error) = ran else {
            panic!("a raised flag ends the probe");
        };
        assert_eq!(error.kind(), std::io::ErrorKind::Interrupted, "{error}");
        let git = git.expect("the probe wrote a pid");
        assert!(group_is_gone(git), "git {git} outlived its probe");
    }

    #[cfg(unix)]
    #[test]
    fn a_bounded_run_ends_an_orphaned_git_and_names_no_leftover() {
        // The inner shell is the git's parent, and ends at once.
        let script = r#"sh -c 'perl -e "setpgrp(0,0); exec @ARGV" git -c "alias.nap=!sleep 600" nap & echo $! > "$1"' sh "$1""#;
        let script = format!("{script}; {GIT_IS_UP}; exec sleep 600");
        let (error, git) = probe_to_its_wall("t69-orphan", &script);
        assert!(group_is_gone(git), "git {git} outlived its probe");
        assert_eq!(error, "timed out after 5 s");
    }

    #[cfg(unix)]
    #[test]
    fn a_bounded_run_leaves_a_child_in_a_session_of_its_own() {
        use greenlift_core::procs::{alive, kill};
        // As a launch does; its pipes are closed so none is held.
        let script = "perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' sleep 600 \
                      >/dev/null 2>&1 & echo $! > \"$1\"";
        let script = format!("{script}; {GIT_IS_UP}; wait");
        let (_, child) = probe_to_its_wall("t69-session", &script);
        let survived = alive(child);
        let _ = kill(child); // ends the fixture
        assert!(survived, "the session of its own was killed");
    }

    /// Answers like `Recording`, except that the probe named `what` times
    /// out; every command is recorded by name.
    struct TimesOut {
        what: &'static str,
        calls: RefCell<Vec<String>>,
    }

    impl Greenlift for TimesOut {
        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            let name = args.get(1).cloned().unwrap_or_default();
            self.calls.borrow_mut().push(name.clone());
            let stdout = match name.as_str() {
                "capacity" => &capacity_answer(5),
                "launches" | "frontier" => "[]",
                _ => "",
            };
            Ok(Ran {
                code: 0,
                stdout: stdout.to_string(),
                stderr: String::new(),
            })
        }

        fn run_within(&self, args: &[String], wall: Duration) -> std::io::Result<Ran> {
            if args.get(1).map(String::as_str) == Some(self.what) {
                self.calls
                    .borrow_mut()
                    .push(format!("{} (timed out)", self.what));
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    timed_out_text(wall, "still reading", &GroupKill::Killed),
                ));
            }
            self.run(args)
        }
    }

    #[test]
    fn a_timed_out_probe_fails_the_pass_naming_it_and_starts_nothing() {
        let greenlift = TimesOut {
            what: "capacity",
            calls: RefCell::new(Vec::new()),
        };
        let (result, _) = pass_log_with(&greenlift, PassMode::Live);
        let error = result.expect_err("the pass fails").to_string();
        assert!(
            error.contains(
                "programme capacity: timed out after 300 s (still reading); \
                 time it by hand: greenlift programme capacity --dir d --json --no-cluster --ready 2"
            ),
            "{error}"
        );
        assert_eq!(*greenlift.calls.borrow(), ["capacity (timed out)"]);
    }

    #[test]
    fn a_bounced_ticket_leaves_the_ready_list_and_its_demand_and_its_dirty_hold_says_so() {
        let greenlift = Recording {
            launches: "[]".to_string(),
            calls: RefCell::new(Vec::new()),
        };
        let state = greenlift_core::test_support::short_temp_dir("bounce-demand");
        let mut report = Report::default();
        on_pass(
            &greenlift,
            PassMode::Live,
            (state.join("own"), state.to_path_buf()),
            &mut report,
            |pass: &mut Pass<'_>| {
                for event in ["a", "b", "c"] {
                    let record = drive::HoldRecord {
                        event: event.into(),
                        reason: "HELD x".into(),
                        own: true,
                        at: 1,
                        counts: true,
                        salvaged: false,
                    };
                    pass.events.record_hold("t1", record);
                }
                pass.open.insert("t1".into());
                pass.ready = vec!["t1".into()];
                pass.drop_bounced();
                assert!(pass.ready.is_empty());
                pass.ended.push(EndedSession {
                    ticket: "t1".into(),
                    session: "s1".into(),
                    at: 1,
                });
                let slug = pass.slug;
                pass.hold_dirty(&greenlift_programme::programme::reap::Entry {
                    branch: format!("prog/{slug}/t1"),
                    path: PathBuf::from("/w"),
                    verdict: greenlift_programme::programme::reap::Verdict::Dirty(2),
                });
                Ok(())
            },
        )
        .expect("the pass");
        let calls = greenlift.calls.borrow();
        let demand = calls.iter().any(|call| {
            call.iter()
                .collect::<Vec<_>>()
                .windows(2)
                .any(|pair| pair[0] == "--ready" && pair[1] == "0")
        });
        assert!(demand, "{calls:?}");
        let log = std::fs::read_to_string(state.join("orchestrator/events.jsonl")).expect("log");
        let line: serde_json::Value = serde_json::from_str(log.trim()).expect("one line");
        assert_eq!(line["reason"], "HELD dirty worktree /w: 2 files");
        assert_eq!(line["class"], "dirty");
        assert_eq!(line["bounced"], true);
    }

    #[test]
    fn a_refused_ship_judged_before_records_no_hold() {
        let greenlift = Recording {
            launches: "[]".to_string(),
            calls: RefCell::new(Vec::new()),
        };
        let state = greenlift_core::test_support::short_temp_dir("ship-judged");
        let mut report = Report::default();
        on_pass(
            &greenlift,
            PassMode::Live,
            (state.join("own"), state.to_path_buf()),
            &mut report,
            |pass: &mut Pass<'_>| {
                let row = |session: &str, ticket: &str| {
                    greenlift_programme::programme::drive::LaunchRow {
                        ticket: ticket.into(),
                        session: session.into(),
                        state: drive::RowState::Held,
                        report: None,
                        reason: None,
                        claim_held: false,
                        launched_at: None,
                        cluster: Some(true),
                        unstarted: None,
                    }
                };
                let judged = Entry::pending("r".into(), EventKind::Held, Some("t1".into()), 1);
                pass.events.events.insert("old".into(), judged);
                pass.open.extend(["t1".to_string(), "t2".to_string()]);
                for (session, ticket) in [("old", "t1"), ("new", "t2")] {
                    let refused = greenlift_programme::programme::drive::ShipOutcome::Refused(
                        "HELD fork-pr: no".into(),
                    );
                    pass.shipped_event(&row(session, ticket), refused);
                }
                assert!(!pass.events.holds.contains_key("t1"));
                assert_eq!(pass.events.counted_holds("t2"), 1);
                Ok(())
            },
        )
        .expect("the pass");
    }

    #[test]
    fn a_timed_out_demand_record_only_warns() {
        let greenlift = TimesOut {
            what: "capacity",
            calls: RefCell::new(Vec::new()),
        };
        let state = greenlift_core::test_support::short_temp_dir("t51-demand");
        let mut report = Report::default();
        on_pass(
            &greenlift,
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
        let mut reports = [Report::default(), Report::default()];
        let maps = drive_maps(
            &targets,
            &mut reports,
            &StartSwitch::local(&scratch),
            DriveMode::Live,
            &mut |_, target, report| {
                ran.push(target.slug.clone());
                let own = scratch.join(&target.slug);
                report.own_dir = Some(own.clone());
                let greenlift: &dyn Greenlift = if target.slug == "a" { &hangs } else { &answers };
                on_pass(
                    greenlift,
                    PassMode::Live,
                    (own, scratch.to_path_buf()),
                    report,
                    |pass: &mut Pass<'_>| pass.read_frontier(),
                )
                .map(|()| Readied::Skipped)
            },
        );
        driven.say_maps(&targets, &reports, &maps, &args);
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
             next: greenlift programme drive a"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_raised_flag_ends_a_bounded_run_long_before_its_wall() {
        let mut command = Command::new("sleep");
        command.arg("600");
        let raised = AtomicBool::new(true);
        let started = std::time::Instant::now();
        let Err(error) = run_bounded(command, Duration::from_secs(600), Some(&raised)) else {
            panic!("a raised flag ends the child");
        };
        assert_eq!(error.kind(), std::io::ErrorKind::Interrupted);
        assert!(started.elapsed() < Duration::from_secs(60));
    }

    /// A `sh` that marks itself in `dir`, notes how many marks there are,
    /// holds until `until` holds, then says `place`.
    #[cfg(unix)]
    fn marked(dir: &Path, place: usize, until: &str) -> Command {
        let script = format!(
            "cd \"$1\" || exit 1\ntouch in-$2\nls | grep -c '^in-' >> seen\ntries=0\n\
             until {until}; do tries=$((tries + 1)); [ $tries -gt 2000 ] && exit 1; sleep 0.01; done\n\
             rm in-$2\necho $2"
        );
        let mut command = Command::new("sh");
        command
            .args(["-c", &script, "sh"])
            .arg(dir)
            .arg(place.to_string());
        command
    }

    #[cfg(unix)]
    #[test]
    fn bounded_probes_run_two_together_never_five_and_answer_in_order() {
        let dir = greenlift_core::test_support::short_temp_dir("probes-at-once");
        // Each holds until two have been seen at once; the `sleep` then leaves
        // the others time to start, were they let.
        let until = "grep -qv '^1$' seen && sleep 0.2";
        let commands = (0..9).map(|n| marked(&dir, n, until)).collect();
        let ran = run_all_bounded(commands, Duration::from_secs(60), &AtomicBool::new(false));
        let said: Vec<String> = ran
            .into_iter()
            .map(|ran| ran.expect("ran").stdout.trim().to_string())
            .collect();
        assert_eq!(said, (0..9).map(|n| n.to_string()).collect::<Vec<_>>());
        let seen = std::fs::read_to_string(dir.join("seen")).expect("seen");
        let most = seen
            .lines()
            .map(|line| line.trim().parse::<usize>().expect("count"))
            .max();
        assert!(
            most.is_some_and(|most| (2..=PROBES_AT_ONCE).contains(&most)),
            "{seen}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_raised_flag_starts_no_further_probe() {
        let dir = greenlift_core::test_support::short_temp_dir("probes-cancel");
        let cancel = AtomicBool::new(false);
        // Every started child holds until the cancel kills it.
        let commands = (0..6).map(|n| marked(&dir, n, "false")).collect();
        let started_so_far =
            || std::fs::read_to_string(dir.join("seen")).map_or(0, |seen| seen.lines().count());
        let ran = std::thread::scope(|scope| {
            scope.spawn(|| {
                let waited = std::time::Instant::now();
                while started_so_far() < PROBES_AT_ONCE && waited.elapsed().as_secs() < 30 {
                    std::thread::sleep(Duration::from_millis(10));
                }
                cancel.store(true, Ordering::SeqCst);
            });
            run_all_bounded(commands, Duration::from_secs(60), &cancel)
        });
        assert_eq!(ran.len(), 6);
        for one in ran {
            let kind = one.map(|_| ()).map_err(|error| error.kind());
            assert_eq!(kind, Err(std::io::ErrorKind::Interrupted));
        }
        assert_eq!(started_so_far(), PROBES_AT_ONCE);
    }

    /// A greenlift no drive under a stop may reach.
    struct NeverRun;

    impl Greenlift for NeverRun {
        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            panic!("a stopped drive ran {args:?}");
        }
    }

    /// What one drive of two maps left, each asked through `switch`.
    fn drive_two_maps_under(switch: &StartSwitch, scratch: &Path) -> (Vec<Report>, DrivenMaps) {
        let targets: Vec<Target> = ["a", "b"]
            .iter()
            .map(|slug| Target {
                label: format!("repo/{slug}"),
                slug: slug.to_string(),
                dir: scratch.join(slug),
            })
            .collect();
        let gate = Gate::new(1);
        let places = open_places();
        let releases = GhReleaseSource::quiet(interrupt_pending);
        let ci = GhMainCi::in_state(scratch, interrupt_pending);
        let tools = Tools {
            probe: &greenlift_programme::programme::outage::Target::Off,
            gate: &gate,
            args: DriveArgs {
                slug: None,
                root: None,
                dir: None,
                fetch: Fetch::LastFetch,
                dry_run: false,
                format: Format::Text,
            },
            greenlift: &NeverRun,
            ci: &ci,
            disk: &greenlift_core::disk::StatvfsProbe,
            disk_floor: 0,
            places,
            releases: &releases,
            fleet: tests::local_fleet(),
            switch,
        };
        let mut reports: Vec<Report> = targets.iter().map(|_| Report::default()).collect();
        let maps = drive_maps(
            &targets,
            &mut reports,
            switch,
            DriveMode::Live,
            &mut |_, target, report| prepare(&tools, target, report),
        );
        let failures = maps.failures.iter().filter(|one| one.is_some()).count();
        assert_eq!(failures, 0, "a stopped map is skipped, not failed");
        let skipped = reports
            .iter()
            .map(|r| r.skipped.clone())
            .collect::<Vec<_>>();
        assert!(skipped.iter().all(Option::is_some), "{skipped:?}");
        (reports, maps)
    }

    fn switch_of(primary: &FakeState, name: &str) -> FleetSwitch {
        FleetSwitch::new(Arc::new(primary.clone()), Some(name.to_string()))
    }

    #[test]
    fn a_drive_under_a_peers_stop_skips_every_map_and_a_dry_run_writes_no_stop() {
        let primary = FakeState::new();
        let peer = greenlift_core::test_support::short_temp_dir("fleet-drive-peer");
        let stop = Stop {
            source: orchestrator::Source::Person,
            reason: "maintenance".to_string(),
            at: orchestrator::now_rfc3339(),
            day: orchestrator::today(),
            spend_micros: None,
            ceiling_micros: None,
            shared: false,
        };
        switch_of(&primary, "homelab")
            .share_stop(&peer, &stop)
            .expect("shared");

        let scratch = greenlift_core::test_support::short_temp_dir("fleet-drive-dry");
        let dry = StartSwitch::over(switch_of(&primary, "mac"), &scratch, Mirror::ReadOnly);
        let (reports, _) = drive_two_maps_under(&dry, &scratch);
        assert_eq!(
            reports[0].skipped.as_deref(),
            Some("stopped (person): lift on every node with: greenlift orchestrator start")
        );
        assert!(!orchestrator::stop_path(&scratch).exists());

        let live = StartSwitch::over(switch_of(&primary, "mac"), &scratch, Mirror::Write);
        drive_two_maps_under(&live, &scratch);
        assert!(orchestrator::stopped(&scratch).expect("mirrored").shared);
    }

    #[test]
    fn a_primary_that_did_not_answer_is_asked_once_per_drive() {
        let primary = FakeState::new();
        primary.set_degraded(Some("gone"));
        let scratch = greenlift_core::test_support::short_temp_dir("fleet-drive-unread");
        let switch = StartSwitch::over(switch_of(&primary, "mac"), &scratch, Mirror::Write);
        let first = switch.stopped().expect("unread stops");
        assert_eq!(first.source, orchestrator::Source::Unread);
        // Asked again, the primary would now answer that nothing is stopped.
        primary.set_degraded(None);
        let (reports, _) = drive_two_maps_under(&switch, &scratch);
        for report in &reports {
            let said = report.skipped.as_deref().expect("skipped");
            assert!(
                said.starts_with("stopped (shared switch unread): "),
                "{said}"
            );
            assert!(said.contains("gone"), "the error is said: {said}");
            assert!(
                said.ends_with("starts again when the primary answers"),
                "{said}"
            );
        }
        assert!(!orchestrator::stop_path(&scratch).exists());
    }

    /// Records each command with the [`Greenlift`] method it came through;
    /// every `launch` fails, so its claim is released.
    struct Methods(RefCell<BTreeSet<(&'static str, String)>>);

    impl Methods {
        fn answer(&self, method: &'static str, args: &[String]) -> std::io::Result<Ran> {
            let name = args[1].clone();
            let stdout = match name.as_str() {
                "capacity" => capacity_answer(5),
                "launches" | "frontier" => "[]".to_string(),
                _ => String::new(),
            };
            let code = i32::from(name == "launch");
            self.0.borrow_mut().insert((method, name));
            Ok(Ran {
                code,
                stdout,
                stderr: String::new(),
            })
        }
    }

    impl Greenlift for Methods {
        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            self.answer("run", args)
        }

        fn run_within(&self, args: &[String], _wall: Duration) -> std::io::Result<Ran> {
            self.answer("run_within", args)
        }

        fn probe(&self, args: &[String]) -> std::io::Result<Ran> {
            self.answer("probe", args)
        }
    }

    #[test]
    fn capacity_is_a_probe_and_claim_launch_and_release_run_to_their_end() {
        let greenlift = Methods(RefCell::new(BTreeSet::new()));
        let state = greenlift_core::test_support::short_temp_dir("t70-methods");
        let mut report = Report::default();
        on_pass(
            &greenlift,
            PassMode::Live,
            (state.join("own"), state.to_path_buf()),
            &mut report,
            |pass: &mut Pass<'_>| {
                pass.read_launches()?;
                pass.read_frontier()?;
                pass.ready = vec!["t1".to_string()];
                start_ready(pass)?;
                pass.record_demand(1);
                Ok(())
            },
        )
        .expect("the pass runs");
        // The launches and the frontier are read in process (t60): the test
        // seam answers them, and a signal ends their git, not a probe.
        let expected = [
            ("probe", "capacity"),
            ("run_within", "frontier"),
            ("run_within", "launches"),
            ("run_within", "claim"),
            ("run_within", "launch"),
            ("run_within", "release"),
        ]
        .map(|(method, name)| (method, name.to_string()));
        assert_eq!(greenlift.0.into_inner(), BTreeSet::from(expected));
    }

    /// How a [`FailsToLaunch`] launch fails.
    #[derive(Debug, Clone, Copy)]
    enum LaunchFault {
        /// It exits with this code, saying `boom`.
        Exits(i32),
        /// It reaches its wall.
        TimesOut,
        /// It cannot be spawned, with this kind of error.
        CannotSpawn(std::io::ErrorKind),
    }

    /// A greenlift whose every `launch` fails as its fault says; it counts
    /// them.
    struct FailsToLaunch {
        launches: Cell<usize>,
        fault: LaunchFault,
        /// A signal arrives once a launch has run.
        cut: bool,
    }

    thread_local! {
        /// The signal a [`FailsToLaunch`] sends once its launch ran.
        static CUT: Cell<bool> = const { Cell::new(false) };
    }

    fn signalled() -> bool {
        CUT.with(Cell::get)
    }

    impl FailsToLaunch {
        fn failing(fault: LaunchFault) -> Self {
            Self {
                launches: Cell::new(0),
                fault,
                cut: false,
            }
        }

        /// The same, with a signal arriving once each launch has run.
        fn cut_after_launch(fault: LaunchFault) -> Self {
            Self {
                cut: true,
                ..Self::failing(fault)
            }
        }

        fn launched(&self) {
            self.launches.set(self.launches.get() + 1);
            if self.cut {
                CUT.with(|signal| signal.set(true));
            }
        }
    }

    impl Greenlift for FailsToLaunch {
        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            let name = args[1].as_str();
            let stdout = match name {
                "capacity" => capacity_answer(5),
                "launches" | "frontier" => "[]".to_string(),
                _ => String::new(),
            };
            let launch = name == "launch";
            if launch {
                self.launched();
            }
            Ok(Ran {
                code: match self.fault {
                    LaunchFault::Exits(code) if launch => code,
                    LaunchFault::Exits(_) | LaunchFault::TimesOut | LaunchFault::CannotSpawn(_) => {
                        0
                    }
                },
                stdout,
                stderr: if launch {
                    "boom\n".to_string()
                } else {
                    String::new()
                },
            })
        }

        fn run_within(&self, args: &[String], wall: Duration) -> std::io::Result<Ran> {
            let launch = args.get(1).map(String::as_str) == Some("launch");
            let error = match self.fault {
                LaunchFault::TimesOut if launch => std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    timed_out_text(wall, "still reading", &GroupKill::Killed),
                ),
                LaunchFault::CannotSpawn(kind) if launch => kind.into(),
                LaunchFault::Exits(_) | LaunchFault::TimesOut | LaunchFault::CannotSpawn(_) => {
                    return self.run(args)
                }
            };
            self.launched();
            Err(error)
        }
    }

    /// Runs `passes` passes whose one ready ticket `t1` fails every launch
    /// as `greenlift` does, carrying `events.json` from one to the next.
    /// Returns the store, each pass's lines and the `ticket_bounced` pages.
    fn failing_passes(
        greenlift: &FailsToLaunch,
        passes: usize,
    ) -> (Store, Vec<Vec<String>>, Vec<serde_json::Value>) {
        let state = greenlift_core::test_support::short_temp_dir("failed-launch-cap");
        let mut store = Store::default();
        let mut said = Vec::new();
        for pass_number in 0..passes {
            let mut report = Report::default();
            CUT.with(|signal| signal.set(false));
            on_pass(
                greenlift,
                PassMode::Live,
                (state.join("own"), state.to_path_buf()),
                &mut report,
                |pass: &mut Pass<'_>| {
                    pass.interrupted = &signalled;
                    pass.events = std::mem::take(&mut store);
                    pass.store_path = state.join("events.json");
                    pass.pass_session = format!("pass-{pass_number}");
                    pass.read_launches()?;
                    pass.read_frontier()?;
                    pass.open.insert("t1".to_string());
                    pass.ready = vec!["t1".to_string()];
                    pass.page_bounced();
                    pass.drop_bounced();
                    let started = start_ready(pass);
                    store = std::mem::take(&mut pass.events);
                    started
                },
            )
            .expect("the pass runs");
            said.push(report.lines.iter().map(ToString::to_string).collect());
        }
        let pages = std::fs::read_to_string(orchestrator::events_path(&state))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .filter(|event| event["kind"] == "ticket_bounced")
            .collect();
        (store, said, pages)
    }

    #[test]
    fn a_launch_that_always_fails_is_tried_hold_cap_times_then_bounced() {
        let greenlift = FailsToLaunch::failing(LaunchFault::Exits(1));
        let (store, said, pages) = failing_passes(&greenlift, drive::HOLD_CAP + 2);
        assert_eq!(greenlift.launches.get(), drive::HOLD_CAP, "{said:?}");
        assert!(store.bounced("t1"));
        let reasons: Vec<&str> = store.holds["t1"]
            .counted()
            .map(|record| record.reason.as_str())
            .collect();
        assert_eq!(reasons, ["launch failed: boom"; drive::HOLD_CAP]);
        let bounced = said[drive::HOLD_CAP].join("\n");
        assert!(bounced.contains("t1 bounced (held 3 times)"), "{bounced}");
        assert!(!bounced.contains("failed t1"), "{bounced}");
        // Paged once, on the pass after the cap, naming every failed launch.
        assert_eq!(pages.len(), 1, "{pages:?}");
        let holds = pages[0]["holds"].as_array().expect("holds");
        assert_eq!(holds.len(), drive::HOLD_CAP);
        assert!(holds
            .iter()
            .all(|hold| hold["reason"] == "launch failed: boom"));
        let rearm = pages[0]["rearm"].as_str().unwrap_or_default();
        assert!(rearm.contains("rearm p --held --ticket t1"), "{rearm}");
    }

    #[test]
    fn the_launch_bound_is_the_hold_cap_and_a_pass_counts_once() {
        // One pass short of the cap, the ticket is still tried.
        let greenlift = FailsToLaunch::failing(LaunchFault::Exits(1));
        let (store, _, pages) = failing_passes(&greenlift, drive::HOLD_CAP - 1);
        assert_eq!(greenlift.launches.get(), drive::HOLD_CAP - 1);
        assert!(!store.bounced("t1") && pages.is_empty());
        assert_eq!(store.counted_holds("t1"), drive::HOLD_CAP - 1);
        // Two failures in one pass add one hold.
        let state = greenlift_core::test_support::short_temp_dir("failed-launch-once");
        let mut report = Report::default();
        on_pass(
            &greenlift,
            PassMode::Live,
            (state.join("own"), state.to_path_buf()),
            &mut report,
            |pass: &mut Pass<'_>| {
                pass.store_path = state.join("events.json");
                pass.note_failed_launch("t1", "boom");
                pass.note_failed_launch("t1", "boom again");
                assert_eq!(pass.events.counted_holds("t1"), 1);
                Ok(())
            },
        )
        .expect("the pass runs");
    }

    #[test]
    fn a_timed_out_launch_that_released_its_claim_counts() {
        let greenlift = FailsToLaunch::failing(LaunchFault::TimesOut);
        let (store, said, _) = failing_passes(&greenlift, 1);
        assert_eq!(greenlift.launches.get(), 1, "{said:?}");
        let reasons: Vec<&str> = store.holds["t1"]
            .counted()
            .map(|record| record.reason.as_str())
            .collect();
        assert_eq!(reasons.len(), 1, "{said:?}");
        assert!(
            reasons[0].starts_with("launch failed: launch timed out"),
            "{reasons:?}"
        );
    }

    #[test]
    fn a_refused_or_interrupted_launch_counts_nothing() {
        for code in [3, 6, 8, 129, 130, 143, -1] {
            let greenlift = FailsToLaunch::failing(LaunchFault::Exits(code));
            let (store, said, _) = failing_passes(&greenlift, drive::HOLD_CAP + 1);
            assert_eq!(
                greenlift.launches.get(),
                drive::HOLD_CAP + 1,
                "{code}: {said:?}"
            );
            assert_eq!(store.counted_holds("t1"), 0, "{code}");
        }
        // A signal that arrives once the launch ran counts no failure, on the
        // exit path and on the timed-out one.
        for fault in [LaunchFault::Exits(1), LaunchFault::TimesOut] {
            let greenlift = FailsToLaunch::cut_after_launch(fault);
            let (store, said, _) = failing_passes(&greenlift, drive::HOLD_CAP + 1);
            assert_eq!(
                greenlift.launches.get(),
                drive::HOLD_CAP + 1,
                "{fault:?}: {said:?}"
            );
            assert_eq!(store.counted_holds("t1"), 0, "{fault:?}");
        }
    }

    #[test]
    fn a_launch_that_cannot_be_spawned_is_bounced_after_hold_cap() {
        let kind = std::io::ErrorKind::NotFound;
        let greenlift = FailsToLaunch::failing(LaunchFault::CannotSpawn(kind));
        let (store, said, _) = failing_passes(&greenlift, drive::HOLD_CAP + 2);
        assert_eq!(greenlift.launches.get(), drive::HOLD_CAP, "{said:?}");
        assert!(store.bounced("t1"));
        let reasons: Vec<&str> = store.holds["t1"]
            .counted()
            .map(|record| record.reason.as_str())
            .collect();
        let failed = format!("launch failed: {}", std::io::Error::from(kind));
        assert_eq!(reasons, [failed.as_str(); drive::HOLD_CAP]);
    }

    #[test]
    fn a_launch_whose_spawn_is_interrupted_records_no_hold() {
        let greenlift =
            FailsToLaunch::failing(LaunchFault::CannotSpawn(std::io::ErrorKind::Interrupted));
        let (store, said, _) = failing_passes(&greenlift, drive::HOLD_CAP + 1);
        assert_eq!(greenlift.launches.get(), drive::HOLD_CAP + 1, "{said:?}");
        assert!(!store.holds.contains_key("t1"));
    }

    /// A greenlift whose every probe a signal cuts; it counts them.
    struct Cut(Cell<usize>);

    impl Greenlift for Cut {
        fn run(&self, _args: &[String]) -> std::io::Result<Ran> {
            Err(std::io::Error::other("only probes are expected"))
        }

        fn probe(&self, _args: &[String]) -> std::io::Result<Ran> {
            self.0.set(self.0.get() + 1);
            Err(std::io::ErrorKind::Interrupted.into())
        }
    }

    #[test]
    fn a_demand_record_a_signal_cuts_or_precedes_says_nothing() {
        let greenlift = Cut(Cell::new(0));
        let mut report = Report::default();
        on_pass(
            &greenlift,
            PassMode::Live,
            (PathBuf::new(), PathBuf::new()),
            &mut report,
            |pass: &mut Pass<'_>| {
                pass.record_demand(1);
                pass.interrupted = &|| true;
                pass.record_demand(1);
                Ok(())
            },
        )
        .expect("no failure of the pass");
        assert_eq!(greenlift.0.get(), 1, "once interrupted, no probe");
        assert_eq!(report.failures, 0);
        assert!(report.lines.is_empty(), "{:?}", report.lines);
    }

    /// Like [`Recording`], with a frontier answer and the exit of `launch`.
    struct ReleaseSeam {
        launches: String,
        frontier: String,
        launch_code: i32,
        calls: RefCell<Vec<Vec<String>>>,
    }

    impl ReleaseSeam {
        /// Answers `launches`, a frontier listing t1, and `launch` with
        /// exit `launch_code`.
        fn new(launches: &str, launch_code: i32) -> Self {
            Self {
                launches: launches.to_string(),
                frontier: r#"[{"id":"t1"}]"#.to_string(),
                launch_code,
                calls: RefCell::new(Vec::new()),
            }
        }
    }

    impl Greenlift for ReleaseSeam {
        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            let name = args.get(1).cloned().unwrap_or_default();
            let (code, stdout) = match name.as_str() {
                "capacity" => (0, capacity_answer(5)),
                "launches" => (0, self.launches.clone()),
                "frontier" => (0, self.frontier.clone()),
                "launch" => (self.launch_code, "started sx".to_string()),
                _ => (0, String::new()),
            };
            self.calls.borrow_mut().push(args.to_vec());
            Ok(Ran {
                code,
                stdout,
                stderr: String::new(),
            })
        }
    }

    /// Whether a release test's pass writes (a live pass) or only says.
    #[derive(Clone, Copy)]
    enum RunMode {
        Live,
        DryRun,
    }

    /// f221: the marks a pass keeps once its reads are done, by key.
    #[test]
    fn a_mark_is_dropped_only_when_its_key_is_unlisted_or_its_ticket_closed() {
        let temp = greenlift_core::test_support::short_temp_dir("rerun-drop");
        let state = temp.to_path_buf();
        let mut store = Store::default();
        for (key, ticket) in [
            ("listed", "t1"),
            ("moved", "t1"),
            ("closed", "t9"),
            ("unread", "t1"),
        ] {
            let mut entry = Entry::pending(key.into(), EventKind::Held, Some(ticket.into()), 1);
            entry.state = RunState::Started;
            entry.emitted = true;
            entry.rerun = true;
            store.events.insert(key.into(), entry);
        }
        let greenlift = ReleaseSeam::new("[]", 0);
        let interrupted = || false;
        let mut report = Report::default();
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let mut pass =
            release_test_pass(&gate, &greenlift, &interrupted, &mut report, &state, store);
        // `unread` stands for a stranded key kept by a failed branch listing;
        // none of the four made an event this pass.
        pass.listed = ["listed", "closed", "unread"].map(str::to_string).into();
        pass.drop_idle_reruns();
        let kept: Vec<String> = Store::read(&state.join("events.json"))
            .expect("store")
            .events
            .into_iter()
            .filter(|(_, entry)| entry.rerun)
            .map(|(key, _)| key)
            .collect();
        assert_eq!(kept, ["listed", "unread"]);
    }

    struct GatedHost(std::rc::Rc<Cell<LoadGate>>);

    impl EventHost for GatedHost {
        fn count(&self) -> HostCount {
            HostCount { cap: 1, live: 0 }
        }

        fn load_gate(&self) -> LoadGate {
            self.0.get()
        }
    }

    #[test]
    fn a_gate_shut_after_a_reservation_gives_the_place_back_and_the_summary_says_so() {
        let temp = greenlift_core::test_support::short_temp_dir("event-gate");
        let gate_state = std::rc::Rc::new(Cell::new(LoadGate::Open));
        let places = EventPlaces::new(Box::new(GatedHost(std::rc::Rc::clone(&gate_state))));
        let greenlift = ReleaseSeam::new("[]", 0);
        let interrupted = || false;
        let mut report = Report::default();
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let mut pass = release_test_pass(
            &gate,
            &greenlift,
            &interrupted,
            &mut report,
            &temp,
            Store::default(),
        );
        pass.places = &places;
        pass.pending.push(Event {
            key: "k".to_string(),
            kind: EventKind::Ended,
            ticket: Some("t1".to_string()),
            detail: String::new(),
        });
        assert_eq!(pass.reserve_event_runs(), 0);
        assert_eq!(places.free(), 0, "the place is reserved");
        gate_state.set(LoadGate::Shut(LoadShut {
            load: 381.0,
            limit: 14,
        }));
        pass.run_events(&temp).expect("runs");
        gate_state.set(LoadGate::Open);
        assert_eq!(places.free(), 1, "the place was given back");
        assert!(pass.events.events.is_empty(), "the event stays pending");
        drop(pass);
        assert_eq!(
            report.summary(),
            "idle: held back 1 event run: load 381 >= 14; the next pass retries"
        );
    }

    /// Starts nothing, or starts a run and then makes the store unwritable.
    enum Breaking {
        Spawn,
        Store(std::path::PathBuf),
    }

    impl Launcher for Breaking {
        fn start(&self, _: &Launch) -> std::io::Result<Box<dyn session::Running>> {
            let store = match self {
                Self::Spawn => return Err(std::io::Error::other("no claude")),
                Self::Store(path) => path,
            };
            std::fs::remove_file(store)?;
            std::fs::create_dir_all(store.join("in-the-way"))?;
            Ok(Box::new(NoProcess))
        }

        fn describe(&self) -> String {
            "a fake".to_string()
        }
    }

    /// Starts a run through `launcher` in the host's one place: what
    /// `start_run` answered, and the places free then and once the pass is gone.
    fn free_after_a_start(
        name: &str,
        launcher: impl Fn(&Path) -> Breaking,
    ) -> (Option<bool>, u32, u32) {
        let temp = greenlift_core::test_support::short_temp_dir(name);
        let open = std::rc::Rc::new(Cell::new(LoadGate::Open));
        let places = EventPlaces::new(Box::new(GatedHost(open)));
        let greenlift = ReleaseSeam::new("[]", 0);
        let interrupted = || false;
        let mut report = Report::default();
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let mut pass = release_test_pass(
            &gate,
            &greenlift,
            &interrupted,
            &mut report,
            &temp,
            Store::default(),
        );
        pass.places = &places;
        let event = Event {
            key: "k".to_string(),
            kind: EventKind::Ended,
            ticket: Some("t1".to_string()),
            detail: String::new(),
        };
        pass.pending.push(event.clone());
        assert_eq!(pass.reserve_event_runs(), 0);
        let launcher = launcher(&pass.store_path);
        let started = pass
            .start_run(&launcher, &event, Decision::Run, "m", &temp)
            .ok();
        let then = places.free();
        drop(pass);
        (started, then, places.free())
    }

    #[test]
    fn a_failed_spawn_gives_the_place_back() {
        let after = free_after_a_start("spawn-fails", |_| Breaking::Spawn);
        assert_eq!(after, (Some(false), 1, 1));
    }

    #[test]
    fn a_started_run_keeps_its_place_when_the_store_write_fails() {
        let after = free_after_a_start("write-fails", |store| Breaking::Store(store.to_path_buf()));
        assert_eq!(after, (None, 0, 0), "the write failed and the run is alive");
    }

    /// A pass at second 1 000 over `state`, with `store`, t1 open and the
    /// rest empty; a test sets the fields it needs.
    pub(super) fn release_test_pass<'a>(
        gate: &'a greenlift_programme::programme::gitgate::Gate,
        greenlift: &'a dyn Greenlift,
        interrupted: &'a dyn Fn() -> bool,
        report: &'a mut Report,
        state: &Path,
        store: Store,
    ) -> Pass<'a> {
        Pass {
            gate,
            repo: "alpha".to_string(),
            slug: "p",
            dry_run: false,
            greenlift,
            reads: Box::new(read::tests::Answered(greenlift)),
            interrupted,
            state_dir: state.to_path_buf(),
            own_dir: state.join("own"),
            store_path: state.join("events.json"),
            events: store,
            pass_session: "pass".to_string(),
            dir_arg: "d".to_string(),
            now: 1_000,
            open: ["t1"].map(str::to_string).into(),
            closed: BTreeSet::new(),
            titles: BTreeMap::new(),
            dues: Dues::default(),
            status: Some(MapStatus::Approved),
            anchored: false,
            running: BTreeSet::new(),
            evented: BTreeSet::new(),
            listed: BTreeSet::new(),
            parked: Vec::new(),
            pending: Vec::new(),
            places: open_places(),
            reserved: BTreeMap::new(),
            ready: Vec::new(),
            ranks: Ranks::default(),
            unlaunched: BTreeSet::new(),
            awaiting: BTreeMap::new(),
            held_on: Default::default(),
            over: Vec::new(),
            done: BTreeSet::new(),
            launched: 0,
            disk_low: None,
            disk: PassDisk::default(),
            ended: Vec::new(),
            budget: PassBudget::default(),
            main_red: None,
            cluster: Default::default(),
            api: Default::default(),
            fleet: local_fleet(),
            fleet_rows: Default::default(),
            report,
        }
    }

    /// What a release pass left: its calls, store, pending event kinds and
    /// report lines.
    struct Released {
        calls: Vec<Vec<String>>,
        store: Store,
        on_disk: Store,
        pending: Vec<EventKind>,
        lines: Vec<String>,
    }

    /// A whole pass (launches, stranded `parked`, frontier, starts) over
    /// `launches` with `store`, whose `launch` exits `launch_code`; `prepare`
    /// may seed the state directory first.
    fn release_pass(
        name: &str,
        launches: &str,
        store: Store,
        launch_code: i32,
        mode: RunMode,
        parked_heads: Vec<RefHead>,
        prepare: &dyn Fn(&Path),
    ) -> Released {
        let temp = greenlift_core::test_support::short_temp_dir(name);
        let state = temp.to_path_buf();
        prepare(&state);
        let greenlift = ReleaseSeam::new(launches, launch_code);
        let interrupted = || false;
        let mut report = Report::default();
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let mut pass =
            release_test_pass(&gate, &greenlift, &interrupted, &mut report, &state, store);
        pass.dry_run = matches!(mode, RunMode::DryRun);
        pass.now = 10 * 86_400;
        pass.parked = parked_heads;
        pass.read_launches().expect("launches");
        pass.read_stranded();
        pass.read_frontier().expect("frontier");
        start_ready(&mut pass).expect("the pass runs");
        let pending = pass.pending.iter().map(|event| event.kind).collect();
        let lines = pass.report.lines.clone();
        let store = pass.events.clone();
        drop(pass);
        Released {
            calls: greenlift.calls.into_inner(),
            on_disk: Store::read(&state.join("events.json")).expect("store"),
            store,
            pending,
            lines,
        }
    }

    /// [`release_pass`] with nothing parked and nothing seeded.
    fn plain_release_pass(
        name: &str,
        launches: &str,
        store: Store,
        launch_code: i32,
        mode: RunMode,
    ) -> Released {
        release_pass(
            name,
            launches,
            store,
            launch_code,
            mode,
            Vec::new(),
            &|_| {},
        )
    }

    /// A store whose held event of t1 (session s1) was judged and given up.
    fn judged_hold() -> Store {
        let mut held = entry(drive::MAX_ATTEMPTS, 0);
        held.kind = EventKind::Held;
        held.ticket = Some("t1".into());
        let mut store = Store::default();
        store.events.insert("s1".into(), held);
        store
    }

    /// [`judged_hold`] released at second 500.
    fn released_hold() -> Store {
        let mut store = judged_hold();
        assert!(store.release("t1", 500));
        store
    }

    const HELD_S1: &str = r#"[{"ticket":"t1","session":"s1","state":"held","launched_at":100,"report":{"text":"HELD needs the person"}}]"#;

    #[test]
    fn a_held_ticket_stays_out_until_released_then_starts_and_the_release_clears() {
        let pinned = plain_release_pass("release-pinned", HELD_S1, judged_hold(), 0, RunMode::Live);
        assert!(
            launch_tail(&pinned.calls, "t1").is_empty(),
            "{:?}",
            pinned.calls
        );
        let freed = plain_release_pass("release-freed", HELD_S1, released_hold(), 0, RunMode::Live);
        assert!(
            !launch_tail(&freed.calls, "t1").is_empty(),
            "{:?}",
            freed.calls
        );
        assert!(freed.pending.is_empty(), "no event for the released launch");
        assert!(freed.store.released.is_empty());
        assert!(freed.on_disk.released.is_empty(), "the clear is written");
        assert!(freed
            .lines
            .iter()
            .any(|line| line == "released t1: launched"));
    }

    #[test]
    fn a_failed_launch_keeps_the_release_for_the_next_pass() {
        let failed =
            plain_release_pass("release-failed", HELD_S1, released_hold(), 1, RunMode::Live);
        assert!(failed.store.released.contains_key("t1"));
    }

    #[test]
    fn a_held_launch_in_the_release_second_keeps_the_release() {
        let row = HELD_S1.replace(r#""launched_at":100"#, r#""launched_at":500"#);
        assert_ne!(row, HELD_S1);
        // A failed launch writes nothing, so seed what the pass would leave.
        let seed = |state: &Path| {
            released_hold()
                .write(&state.join("events.json"))
                .expect("events.json");
        };
        let seen = release_pass(
            "release-same-second",
            &row,
            released_hold(),
            1,
            RunMode::Live,
            Vec::new(),
            &seed,
        );
        assert!(
            !launch_tail(&seen.calls, "t1").is_empty(),
            "{:?}",
            seen.calls
        );
        assert!(seen.pending.is_empty(), "no event for the released launch");
        assert!(seen.store.released.contains_key("t1"));
        assert!(seen.on_disk.released.contains_key("t1"));
    }

    #[test]
    fn a_launch_at_or_after_the_release_clears_it_on_the_next_pass() {
        for (state, at) in [("running", 500), ("ended", 700)] {
            let rows = format!(
                r#"[{{"ticket":"t1","session":"s2","state":"{state}","launched_at":{at}}}]"#
            );
            let seen = plain_release_pass(
                &format!("release-later-{state}"),
                &rows,
                released_hold(),
                0,
                RunMode::Live,
            );
            assert!(seen.store.released.is_empty(), "{state}");
            assert!(seen.on_disk.released.is_empty(), "{state}: written");
        }
    }

    #[test]
    fn a_done_row_of_a_released_ticket_still_makes_its_fold() {
        let rows = r#"[{"ticket":"t1","session":"s3","state":"done","launched_at":100,"report":{"text":"DONE 7"}}]"#;
        let seen = plain_release_pass("release-done", rows, released_hold(), 0, RunMode::Live);
        assert_eq!(seen.pending, [EventKind::Done]);
    }

    #[test]
    fn a_dry_run_says_a_released_ticket_would_launch_and_writes_nothing() {
        let seen = plain_release_pass("release-dry", HELD_S1, released_hold(), 0, RunMode::DryRun);
        assert!(
            seen.lines
                .iter()
                .any(|line| line == "released t1: would launch"),
            "{:?}",
            seen.lines
        );
        assert!(launch_tail(&seen.calls, "t1").is_empty());
        assert!(seen.store.released.contains_key("t1"));
    }

    /// [`released_hold`] with a judgement run of t1 recorded and seen to run
    /// (its exit file is on disk), so the pass reads it as under way.
    fn released_with_run_under_way() -> (Store, impl Fn(&Path)) {
        let mut store = released_hold();
        let mut run = Entry::pending("r1".into(), EventKind::Held, Some("t1".into()), 900);
        run.state = RunState::Pending;
        store.events.insert("held:t1:r1".into(), run);
        let seed = |state: &Path| {
            let runs = state.join("own").join("runs");
            std::fs::create_dir_all(&runs).expect("runs dir");
            std::fs::write(runs.join("r1.exit"), "0\n").expect("exit file");
        };
        (store, seed)
    }

    #[test]
    fn a_released_ticket_waits_while_a_judgement_run_is_under_way() {
        for (mode, name) in [
            (RunMode::Live, "release-busy"),
            (RunMode::DryRun, "release-busy-dry"),
        ] {
            let (store, seed) = released_with_run_under_way();
            let seen = release_pass(name, HELD_S1, store, 0, mode, Vec::new(), &seed);
            assert!(
                launch_tail(&seen.calls, "t1").is_empty(),
                "{name}: {:?}",
                seen.calls
            );
            assert!(seen.store.released.contains_key("t1"), "{name}");
            if matches!(mode, RunMode::DryRun) {
                assert!(
                    seen.lines
                        .iter()
                        .any(|line| line == "released t1: waits on a judgement run"),
                    "{:?}",
                    seen.lines
                );
            }
        }
    }

    #[test]
    fn a_released_ticket_parked_on_its_branch_joins_ready_unless_a_run_is_under_way() {
        let parked_t1 = || vec![parked("t1", "aaa", false, 5 * 86_400)];
        let free = release_pass(
            "release-parked",
            "[]",
            released_hold(),
            0,
            RunMode::Live,
            parked_t1(),
            &|_| {},
        );
        assert!(free.pending.is_empty(), "no stranded event");
        assert!(
            !launch_tail(&free.calls, "t1").is_empty(),
            "{:?}",
            free.calls
        );
        let (store, seed) = released_with_run_under_way();
        let busy = release_pass(
            "release-parked-busy",
            "[]",
            store,
            0,
            RunMode::Live,
            parked_t1(),
            &seed,
        );
        assert!(
            launch_tail(&busy.calls, "t1").is_empty(),
            "{:?}",
            busy.calls
        );
    }

    #[test]
    fn an_unmet_wait_holds_a_retry_and_a_released_branch_until_it_is_met() {
        for (unmet, name) in [(true, "awaiting-unmet"), (false, "awaiting-met")] {
            let temp = greenlift_core::test_support::short_temp_dir(name);
            let relais = ReleaseSeam::new("[]", 0);
            let interrupted = || false;
            let mut report = Report::default();
            let gate = greenlift_programme::programme::gitgate::Gate::new(1);
            let mut store = Store::default();
            store.release("t2", 500);
            let mut pass =
                release_test_pass(&gate, &relais, &interrupted, &mut report, &temp, store);
            pass.open = ["t1", "t2"].map(str::to_string).into();
            pass.now = 10 * 86_400;
            // A budget or cluster retry, and a released branch.
            pass.budget.relaunch = vec!["t1".to_string()];
            pass.parked = vec![parked("t2", "aaa", false, 5 * 86_400)];
            if unmet {
                pass.awaiting = ["t1", "t2"]
                    .map(|id| {
                        (
                            id.to_string(),
                            releases::Held::OwnWaits(vec![format!("{id} waits")]),
                        )
                    })
                    .into();
            }
            pass.read_stranded();
            pass.read_frontier().expect("frontier");
            pass.add_drained();
            let mut ready = pass.ready.clone();
            ready.sort();
            assert!(pass.events.released.contains_key("t2"), "{name}");
            assert!(
                pass.pending.iter().all(|e| e.kind != EventKind::Drained),
                "{name}"
            );
            if unmet {
                assert!(ready.is_empty(), "{ready:?}");
                let mut said = pass.report.lines.clone();
                said.sort();
                assert_eq!(said, ["t1 waits", "t2 waits"]);
                assert!(pass
                    .report
                    .summary()
                    .ends_with("; 2 waiting on an outside release"));
            } else {
                assert_eq!(ready, ["t1", "t2"]);
            }
        }
    }

    #[test]
    fn only_an_open_ticket_due_after_today_is_due_later() {
        let day =
            |day_of_month| chrono::NaiveDate::from_ymd_opt(2026, 12, day_of_month).expect("a day");
        let due = |id: &str, status: &str, due: Option<chrono::NaiveDate>| {
            let (id, mut ticket) = ticket_with(id, status, "");
            ticket.due = due;
            (id, ticket)
        };
        let tickets = [
            due("past", "open", Some(day(23))),
            due("today", "open", Some(day(24))),
            due("ahead", "open", Some(day(25))),
            due("undated", "open", None),
            due("closed", "closed", Some(day(25))),
        ]
        .into();
        let dues = Dues::of(&tickets, day(24));
        let later: Vec<&str> = ["past", "today", "ahead", "undated", "closed", "unknown"]
            .into_iter()
            .filter(|id| dues.later(id).is_some())
            .collect();
        assert_eq!(later, ["ahead"]);
        assert_eq!(dues.later("ahead"), Some(day(25)));
    }

    #[test]
    fn a_closed_tickets_release_is_dropped_and_written_by_settle() {
        let mut store = Store::default();
        store.release("t1", 1);
        store.release("t2", 1);
        let temp = greenlift_core::test_support::short_temp_dir("release-closed");
        let state = temp.to_path_buf();
        store.write(&state.join("events.json")).expect("seed");
        let greenlift = ReleaseSeam::new("[]", 0);
        let interrupted = || false;
        let mut report = Report::default();
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let mut pass =
            release_test_pass(&gate, &greenlift, &interrupted, &mut report, &state, store);
        pass.open = ["t2"].map(str::to_string).into();
        pass.closed = ["t1"].map(str::to_string).into();
        pass.settle().expect("settle");
        let back = Store::read(&state.join("events.json")).expect("read back");
        assert!(!back.released.contains_key("t1"), "closed: dropped");
        assert!(back.released.contains_key("t2"), "open: kept");
    }

    /// A repository with a committed map `p` of two open tickets, and the
    /// real reads of it through `gate`, with no environment read.
    fn in_process(root: &Path, gate: &'static Gate) -> InProcess<'static> {
        let repo = root.join("repo");
        let dir = repo.join("docs/programmes/p");
        std::fs::create_dir_all(&dir).expect("programme");
        std::fs::write(dir.join("map.md"), "## Destination\n\nx\n").expect("map");
        for id in ["t1", "t2"] {
            let ticket = "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"open\"\n+++\n# T\n";
            std::fs::write(dir.join(format!("{id}.md")), ticket).expect("ticket");
        }
        git_in(&repo, &["init", "-q", "-b", "main"]);
        git_in(&repo, &["add", "-A"]);
        git_in(&repo, &["commit", "-q", "-m", "map"]);
        let programme = Programme::load(gate, &dir).expect("loads");
        let key = programme.claim_key(gate).expect("key");
        InProcess {
            gate,
            programme,
            key,
            launches: record::launches_dir(&root.join("state")),
            store: claim::Store::in_state_dir(&root.join("state")),
            dir_arg: "d".to_string(),
        }
    }

    fn claim_t1(reads: &InProcess<'_>) {
        let now = super::super::now_unix();
        let lock = reads
            .store
            .lock(&reads.key, Duration::from_secs(5), now)
            .expect("lock");
        lock.claim_work("t1", "someone-else", "/r", Contest::Refuse, now)
            .expect("claimed");
    }

    fn static_gate() -> &'static Gate {
        Box::leak(Box::new(Gate::new(2)))
    }

    #[test]
    fn a_pass_reads_a_repository_without_a_launches_or_frontier_child() {
        let root = greenlift_core::test_support::short_temp_dir("t60-reads");
        let reads = in_process(&root, static_gate());
        claim_t1(&reads);
        let greenlift = Recording {
            launches: "[]".to_string(),
            calls: RefCell::new(Vec::new()),
        };
        let mut report = Report::default();
        let mut seen = None;
        on_pass(
            &greenlift,
            PassMode::DryRun,
            (root.join("own"), root.to_path_buf()),
            &mut report,
            |pass: &mut Pass<'_>| {
                pass.reads = Box::new(reads);
                pass.ready.clear();
                pass.read_launches()?;
                pass.read_frontier()?;
                seen = Some((pass.running.clone(), pass.ready.clone()));
                Ok(())
            },
        )
        .expect("reads");
        // t1 is claimed with no record: an `unrecorded` launch, not ready.
        let (running, ready) = seen.expect("read");
        assert_eq!(running, BTreeSet::from(["t1".to_string()]));
        assert_eq!(ready, ["t2"]);
        assert!(greenlift.calls.borrow().is_empty(), "{:?}", greenlift.calls);
    }

    #[test]
    fn a_claim_taken_after_the_load_keeps_its_ticket_out_of_the_frontier() {
        let root = greenlift_core::test_support::short_temp_dir("t60-claim");
        let reads = in_process(&root, static_gate());
        let ids = || -> Vec<String> {
            let rows = reads.frontier().expect("frontier");
            rows.into_iter().map(|row| row.id).collect()
        };
        assert_eq!(ids(), ["t1", "t2"]);
        claim_t1(&reads);
        assert_eq!(ids(), ["t2"]);
    }

    #[test]
    fn the_typed_launch_rows_are_the_rows_the_command_prints() {
        let root = greenlift_core::test_support::short_temp_dir("t60-rows");
        let reads = in_process(&root, static_gate());
        claim_t1(&reads);
        // A running launch of t2, and a cluster launch of t3 whose process is
        // gone. t3 records a pid no process holds (`procs::same_process` reads
        // it as not running: it fits no Unix `pid_t`, and Windows has no such
        // process): a record with no pid is judged by `pgrep -f`,
        // and a `pgrep` past its budget reads as running, so the two reads
        // below could disagree on a loaded runner.
        let gone = u32::MAX - 7;
        for (ticket, session, pid, cluster) in [
            (
                "t2",
                "0a000000-0000-4000-8000-0000000060a2",
                Some(std::process::id()),
                false,
            ),
            (
                "t3",
                "0a000000-0000-4000-8000-0000000060a3",
                Some(gone),
                true,
            ),
        ] {
            let launch = record::LaunchRecord {
                version: record::RECORD_VERSION,
                repo: "repo".into(),
                repo_key: reads.key.repo_key.clone(),
                slug: "p".into(),
                ticket: ticket.into(),
                session: session.into(),
                driver: "d".into(),
                pid,
                started: None,
                launcher_pid: None,
                launched_at: chrono::Utc::now().timestamp() - 600,
                launched_at_ms: None,
                actor: cluster,
                resume: None,
                heartbeat: None,
                claimed_at: None,
                cluster,
                charged: Vec::new(),
                by_tick: false,
            };
            record::write(&reads.launches, &launch).expect("record");
        }
        let typed = reads.launches("caller").expect("rows");
        let (_, listing) = super::super::launches::read_listing(
            &reads.launches,
            &reads.key,
            "p",
            &reads.store,
            super::super::now_unix(),
            Some("caller"),
        );
        let printed: Vec<greenlift_programme::programme::drive::LaunchRow> = listing
            .expect("listing")
            .json_rows()
            .into_iter()
            .map(|row| serde_json::from_value(row).expect("a row"))
            .collect();
        let tickets: Vec<&str> = typed.iter().map(|row| row.ticket.as_str()).collect();
        assert_eq!(tickets, ["t1", "t2", "t3"]);
        assert_eq!(typed[1].state, drive::RowState::Running, "{typed:?}");
        assert_eq!(typed[2].cluster, Some(true), "{typed:?}");
        assert_eq!(typed[2].state, drive::RowState::Ended, "{typed:?}");
        assert_eq!(typed, printed);
    }

    #[test]
    fn a_load_a_signal_stopped_is_the_signals_cut_not_a_failure() {
        use greenlift_programme::programme::load::ProgrammeError;
        let programme_error = super::super::programme_error;
        let stopped = programme_error(ProgrammeError::Interrupted {
            repo: PathBuf::from("/r"),
            command: None,
        });
        assert!(eligible::cut_by_signal(&stopped));
        let failed = programme_error(ProgrammeError::Git {
            repo: PathBuf::from("/r"),
            detail: "x".to_string(),
        });
        assert!(!eligible::cut_by_signal(&failed));
    }

    #[test]
    fn a_failed_launches_read_names_the_command_once_and_how_to_run_it() {
        let root = greenlift_core::test_support::short_temp_dir("t60-launches-failed");
        let mut reads = in_process(&root, static_gate());
        // A file where the launch records' directory should be.
        let file = root.join("not-a-dir");
        std::fs::write(&file, "x").expect("file");
        reads.launches = file;
        let error = reads.launches("caller").expect_err("fails").to_string();
        assert_eq!(error.matches("programme launches").count(), 2, "{error}");
        assert!(
            error.contains(
                "; run it by hand: greenlift programme launches p --dir d --json --no-fetch"
            ),
            "{error}"
        );
    }

    #[test]
    fn a_frontier_past_the_pass_budget_fails_with_the_command_and_no_rows() {
        let root = greenlift_core::test_support::short_temp_dir("t60-deadline");
        let mut reads = in_process(&root, static_gate());
        // The load above read through a gate with no budget; the pass's is spent.
        reads.gate = Box::leak(Box::new(reads.gate.budgeted(Duration::ZERO)));
        let error = match reads.frontier() {
            Ok(rows) => panic!("{} rows", rows.len()),
            Err(error) => error.to_string(),
        };
        assert!(
            error.contains("timed out after 0 s (cut at the frontier)"),
            "{error}"
        );
        assert!(
            error.contains("greenlift programme drive p --dir d --dry-run"),
            "{error}"
        );
    }

    #[test]
    fn a_map_whose_prepare_panics_fails_and_the_next_map_still_runs() {
        let scratch = greenlift_core::test_support::short_temp_dir("t60-panic");
        let targets: Vec<Target> = ["a", "b"]
            .iter()
            .map(|slug| Target {
                label: format!("repo/{slug}"),
                slug: slug.to_string(),
                dir: PathBuf::from(slug),
            })
            .collect();
        let mut ran = Vec::new();
        let mut reports = [Report::default(), Report::default()];
        let maps = drive_maps(
            &targets,
            &mut reports,
            &StartSwitch::local(&scratch),
            DriveMode::Live,
            &mut |_, target, _| {
                ran.push(target.slug.clone());
                assert!(target.slug != "a", "map {} broke", target.slug);
                Ok(Readied::Skipped)
            },
        );
        assert_eq!(ran, ["a", "b"]);
        let error = maps.failures[0].as_ref().expect("a failed");
        assert_eq!(
            failure_text("repo/a: ", error, "a"),
            "repo/a: drive failed: programme drive: the pass panicked: map a broke\n\
             next: greenlift programme drive a"
        );
        assert!(maps.failures[1].is_none());
    }
}
