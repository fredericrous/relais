//! What a launch leaves behind for a driver that comes later (drive-only
//! t11): `launches/<session>.launch.json` beside the session's result
//! `launches/<session>.json`, and how the two say whether the session still
//! runs. A driver that cleared and the one after it read the same files, so
//! the second can wait on sessions the first started.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{read_result, result_object, Report};
use crate::programme::claim::HostLaunches;

/// The record's format version.
pub const RECORD_VERSION: u32 = 1;

/// A session with no process start-time token is believed alive on its pid
/// for this long after its launch, and no longer: past it a reused pid could
/// keep a dead session `running` for good.
pub const UNTOKENED_LIFE_SECS: i64 = 24 * 60 * 60;

/// An `ended` launch is pruned once its files are this old.
pub const ENDED_PRUNE_SECS: i64 = 7 * 24 * 60 * 60;

/// One launch, as `greenlift programme launch` records it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchRecord {
    pub version: u32,
    /// The map repository's directory name.
    pub repo: String,
    /// The claim key's repository part: which repository, whatever its path.
    pub repo_key: String,
    pub slug: String,
    pub ticket: String,
    pub session: String,
    pub driver: String,
    /// The session's process; `None` before the spawn, or for a launcher
    /// with no local process.
    pub pid: Option<u32>,
    /// The process start-time token of `pid`, when it could be read.
    pub started: Option<String>,
    /// The `greenlift programme launch` process that wrote the record.
    pub launcher_pid: Option<u32>,
    /// Unix seconds.
    pub launched_at: i64,
    /// `launched_at` in unix milliseconds, from the same clock reading.
    /// `None` on a record of an older greenlift.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launched_at_ms: Option<i64>,
    /// The session runs in a cluster actor: no registry entry, no
    /// transcript and no process on this host. `watch` never judges it
    /// `dead` (a missing record reads `false`).
    #[serde(default)]
    pub actor: bool,
    /// For an actor: the command that continues it, from
    /// `GREENLIFT_LAUNCHER_RESUME` at launch with `{session}` replaced. `watch`
    /// prints it on an `unknown` row; there is no default, since `claude
    /// --resume` finds no transcript on this host.
    #[serde(default)]
    pub resume: Option<String>,
    /// The session's last tool call, as the waiting launcher last read it
    /// (follow-ups f69). Plain data, never read for liveness: a cluster
    /// actor's writer may fill it as well.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heartbeat: Option<Heartbeat>,
    /// Unix seconds of the driver's claim's last refresh, as the launcher read
    /// it just before it handed the claim over (f109); a driver claims
    /// right before it launches, so this is the claim time. `None` on a
    /// record written before the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claimed_at: Option<i64>,
    /// The session was started by `launch --cluster`, in an actor of the
    /// cluster; `actor` alone is also a local `GREENLIFT_LAUNCHER`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cluster: bool,
    /// The claim keys of the repositories whose worktree budget this launch
    /// is charged to, when its ticket leaves the map's own repository out.
    /// Empty: `repo_key`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub charged: Vec<String>,
    /// The drive started the session (a tick launch, ADR-0122): an
    /// unreachable primary then denies its tool calls. `false` for a hand
    /// launch and for a record written before the field.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_tick: bool,
}

impl LaunchRecord {
    /// What orders the launches of one ticket, newest greatest. Within one
    /// second a record without milliseconds comes first: an older greenlift
    /// wrote it. The session id only breaks an exact tie.
    pub fn launch_order(&self) -> (i64, Option<i64>, &str) {
        (self.launched_at, self.launched_at_ms, &self.session)
    }

    /// Whether the launch's worktree counts against the repository
    /// `repo_key`.
    pub fn is_charged_to(&self, repo_key: &str) -> bool {
        if self.charged.is_empty() {
            self.repo_key == repo_key
        } else {
            self.charged.iter().any(|key| key == repo_key)
        }
    }
}

/// The exit status a cluster launcher ends with when its setup failed before
/// any actor ran (`EX_TEMPFAIL`).
pub const UNSTARTED_EXIT: i32 = 75;

/// Whether a cluster record still holds a seat: its claim is held, and it
/// has neither a report nor an exit status.
pub fn is_live_cluster(
    record: &LaunchRecord,
    claim_held: bool,
    result: Option<&[u8]>,
    exit: Option<i32>,
) -> bool {
    let reported = result.is_some_and(|bytes| read_result(bytes, &record.session).report.is_some());
    record.cluster && claim_held && !reported && exit.is_none()
}

/// Whether a cluster launch never started an actor: no result object, and
/// exit status [`UNSTARTED_EXIT`]. On any other record that status is an
/// ordinary end.
pub fn unstarted(record: &LaunchRecord, result: Option<&[u8]>, exit: Option<i32>) -> bool {
    let has_result = result
        .map(String::from_utf8_lossy)
        .as_deref()
        .and_then(result_object)
        .is_some();
    record.cluster && !has_result && exit == Some(UNSTARTED_EXIT)
}

/// What a running session last did: its last tool call's label and the
/// unix seconds it ran at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heartbeat {
    pub tool: String,
    pub at: i64,
}

impl Heartbeat {
    /// `<label>, <m> min ago`, the age counted from `now`; the label made
    /// printable here, since a record's writer may be another host's.
    pub fn line(&self, now: i64) -> String {
        format!(
            "{}, {} min ago",
            super::printable(&self.tool),
            (now - self.at).max(0) / 60
        )
    }
}

/// `<state dir>/launches`: each launch's record, result, stderr and exit
/// status.
pub fn launches_dir(state_dir: &Path) -> PathBuf {
    state_dir.join("launches")
}

/// `<launches>/<session>.launch.json`.
pub fn record_path(launches: &Path, session: &str) -> PathBuf {
    launches.join(format!("{session}.launch.json"))
}

/// `<launches>/<session>.json`: the session's result.
pub fn result_path(launches: &Path, session: &str) -> PathBuf {
    launches.join(format!("{session}.json"))
}

/// `<launches>/<session>.err`: the session's stderr.
pub fn err_path(launches: &Path, session: &str) -> PathBuf {
    launches.join(format!("{session}.err"))
}

/// `<launches>/<session>.exit`: the session's exit status, written by the
/// detaching shell once the session ends; empty while it runs.
pub fn exit_path(launches: &Path, session: &str) -> PathBuf {
    launches.join(format!("{session}.exit"))
}

/// `<launches>/<session>.end`: the end line and the resume command the
/// follower wrote when the session ended, one per line, for `launches` to
/// print once the pane that showed them is closed.
pub fn end_path(launches: &Path, session: &str) -> PathBuf {
    launches.join(format!("{session}.end"))
}

/// The end line and the resume command of an ended session, when its
/// follower wrote them.
pub fn read_end(launches: &Path, session: &str) -> Option<(String, String)> {
    let text = std::fs::read_to_string(end_path(launches, session)).ok()?;
    let mut lines = text.lines();
    let end = lines.next()?.to_string();
    let resume = lines.next()?.to_string();
    Some((end, resume))
}

/// The exit status in an exit file, once written.
pub fn read_exit(path: &Path) -> Option<i32> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// How long [`await_exit`] still waits for the detaching shell's write once
/// the session's process is gone (or was never recorded): the shell writes
/// the status a moment after the exit.
const EXIT_GRACE: Duration = Duration::from_secs(2);

/// How long [`await_exit`] waits on a live session before it says so.
const EXIT_WAIT_NOTICE: Duration = Duration::from_secs(1);

const EXIT_POLL: Duration = Duration::from_millis(50);

/// How long [`await_exit`] waits: `bound` in all while the session runs,
/// `grace` once it is gone, and `notice` before it says it waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitWait {
    pub bound: Duration,
    pub grace: Duration,
    pub notice: Duration,
}

impl ExitWait {
    /// Up to `bound` while the session runs, with the standard grace (2 s)
    /// and notice (1 s).
    pub fn within(bound: Duration) -> Self {
        Self {
            bound,
            grace: EXIT_GRACE,
            notice: EXIT_WAIT_NOTICE,
        }
    }
}

/// What [`await_exit`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitRead {
    /// The status the detaching shell wrote.
    Status(i32),
    /// No exit file: no detaching shell on this host writes one (off Unix,
    /// or a session that runs elsewhere), so there was nothing to wait for.
    NoShell,
    /// The session was gone, or never had a recorded pid, for the whole
    /// grace, and no status came.
    Gone,
    /// The session still ran when the bound passed.
    TimedOut,
}

impl ExitRead {
    /// The status, when one was written.
    pub fn status(self) -> Option<i32> {
        match self {
            Self::Status(code) => Some(code),
            Self::NoShell | Self::Gone | Self::TimedOut => None,
        }
    }

    /// Whether a status was expected and never came, so a report is said to
    /// be unchecked. `NoShell` is not: no shell here can write a status, so
    /// `wait` stays silent for it.
    pub fn is_unchecked(self) -> bool {
        match self {
            Self::Gone | Self::TimedOut => true,
            Self::Status(_) | Self::NoShell => false,
        }
    }
}

/// The exit status of `record`'s session, waited for. A session writes its
/// result before it exits and the detaching shell writes the status after
/// (follow-ups f71), so a reported launch may have no status yet. Polls the
/// exit file while the session's process runs, up to `wait.bound` in all,
/// and for at most `wait.grace` once it is gone or has no recorded pid.
/// `on_wait` runs once, when a live session has kept the status back for
/// `wait.notice`. `now` is unix seconds, for a pid with no start token.
pub fn await_exit(
    launches: &Path,
    record: &LaunchRecord,
    wait: ExitWait,
    now: i64,
    mut on_wait: impl FnMut(),
) -> ExitRead {
    let path = exit_path(launches, &record.session);
    // The detaching shell's file is created, empty, before the session
    // starts: with none, nothing on this host will write a status. `actor`
    // is no guide: any `GREENLIFT_LAUNCHER` sets it, local or not. A file that
    // cannot be asked about is waited on as if it were there.
    if matches!(std::fs::exists(&path), Ok(false)) {
        return ExitRead::NoShell;
    }
    let start = Instant::now();
    let mut gone_since: Option<Instant> = None;
    let mut told = false;
    loop {
        if let Some(code) = read_exit(&path) {
            return ExitRead::Status(code);
        }
        // A command that deferred SIGINT and SIGTERM (`programme wait`) stops
        // waiting for the status the moment one arrives.
        if greenlift_core::procs::interrupt::pending().is_some() {
            return ExitRead::TimedOut;
        }
        let at = Instant::now();
        let waited = at.duration_since(start);
        if waited >= wait.bound {
            return ExitRead::TimedOut;
        }
        if gone_since.is_none() && pid_runs(record, now).unwrap_or(false) {
            if !told && waited >= wait.notice {
                told = true;
                on_wait();
            }
        } else {
            let gone = *gone_since.get_or_insert(at);
            if at.duration_since(gone) >= wait.grace {
                return ExitRead::Gone;
            }
        }
        std::thread::sleep(EXIT_POLL);
    }
}

/// Whether `record`'s session process still runs, by its pid: with its start
/// token, or with none only within [`UNTOKENED_LIFE_SECS`] of the launch.
/// `None` when the record has no pid.
fn pid_runs(record: &LaunchRecord, now: i64) -> Option<bool> {
    use greenlift_core::procs;
    let pid = record.pid?;
    Some(match record.started.as_deref() {
        Some(started) => procs::same_process(pid, Some(started)),
        None => {
            procs::same_process(pid, None)
                && now.saturating_sub(record.launched_at) < UNTOKENED_LIFE_SECS
        }
    })
}

/// Writes `record` atomically (a sibling temp file, renamed), readable by
/// its owner only, so a launcher killed mid-write leaves the old record or
/// the new one, never half of one.
pub fn write(launches: &Path, record: &LaunchRecord) -> io::Result<()> {
    let mut dir = std::fs::DirBuilder::new();
    dir.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        dir.mode(0o700);
    }
    dir.create(launches)?;
    let text = serde_json::to_string_pretty(record).map_err(io::Error::other)?;
    greenlift_core::fsutil::write_atomic_with_mode(
        &record_path(launches, &record.session),
        &format!("{text}\n"),
        Some(0o600),
    )
}

/// Deletes the result, the stderr, the exit status and last the record of
/// `session`, so an interrupted removal leaves a record that a later prune
/// finds; a file already gone is not an error.
pub fn remove(launches: &Path, session: &str) -> io::Result<()> {
    for path in [
        result_path(launches, session),
        err_path(launches, session),
        exit_path(launches, session),
        end_path(launches, session),
        record_path(launches, session),
    ] {
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Whether `session` has the shape of a session id `launch` makes (hex
/// digits and dashes), so it is safe as a file name under `launches/`.
pub fn is_session_id(session: &str) -> bool {
    !session.is_empty() && session.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// The records of one programme, and the files skipped on the way.
#[derive(Debug, Default)]
pub struct ProgrammeLaunches {
    /// Sorted by ticket, then launch time.
    pub records: Vec<LaunchRecord>,
    /// One line per record file that was not read, and why.
    pub skipped: Vec<String>,
}

/// Every record under `launches` of the programme `repo_key`/`slug`. A
/// missing directory is none. A record that cannot be read or parsed, is
/// of a newer format, or names a session that is not its file's, is
/// skipped and said in `skipped`.
pub fn read_programme(
    launches: &Path,
    repo_key: &str,
    slug: &str,
) -> io::Result<ProgrammeLaunches> {
    read_matching(launches, &|record| {
        record.repo_key == repo_key && record.slug == slug
    })
}

/// Every record under `launches`, of any repository, read and skipped as
/// [`read_programme`] does.
pub fn read_all(launches: &Path) -> io::Result<ProgrammeLaunches> {
    read_matching(launches, &|_| true)
}

/// Every record under `launches` of the repository `repo_key`, whatever its
/// programme (f200: one repository's ticket worktrees share one disk), read
/// and skipped as [`read_programme`] does.
pub fn read_repository(launches: &Path, repo_key: &str) -> io::Result<ProgrammeLaunches> {
    read_matching(launches, &|record| record.repo_key == repo_key)
}

fn read_matching(
    launches: &Path,
    keep: &dyn Fn(&LaunchRecord) -> bool,
) -> io::Result<ProgrammeLaunches> {
    let entries = match std::fs::read_dir(launches) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(ProgrammeLaunches::default()),
        Err(e) => return Err(e),
    };
    let mut found = ProgrammeLaunches::default();
    for entry in entries {
        let path = entry?.path();
        let Some(stem) = path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.starts_with('.'))
            .and_then(|name| name.strip_suffix(".launch.json"))
        else {
            continue;
        };
        let text = match std::fs::read_to_string(&path) {
            // Pruned since the directory was listed: there is no record.
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            read => read.map_err(|error| error.to_string()),
        };
        let parsed = text.and_then(|text| {
            serde_json::from_str::<LaunchRecord>(&text).map_err(|error| error.to_string())
        });
        let record = match parsed {
            Ok(record) if record.version > RECORD_VERSION => {
                found.skipped.push(format!(
                    "{}: format {} is newer than this greenlift reads ({RECORD_VERSION})",
                    path.display(),
                    record.version
                ));
                continue;
            }
            Ok(record) if record.session != stem || !is_session_id(&record.session) => {
                found.skipped.push(format!(
                    "{}: names session {:?}, not its file's",
                    path.display(),
                    record.session
                ));
                continue;
            }
            Ok(record) => record,
            Err(why) => {
                found
                    .skipped
                    .push(format!("{}: not read: {why}", path.display()));
                continue;
            }
        };
        if keep(&record) {
            found.records.push(record);
        }
    }
    found.records.sort_by(|left, right| {
        (left.ticket.as_str(), left.launch_order())
            .cmp(&(right.ticket.as_str(), right.launch_order()))
    });
    Ok(found)
}

/// The sessions every record under `launches` marks as running in a
/// cluster actor, each with its recorded resume command. A missing directory
/// is none; any other read failure, or a record that does not read, is an
/// error, since a session read as no actor would be judged `dead` and freed.
pub fn read_actors(
    launches: &Path,
) -> io::Result<std::collections::BTreeMap<String, Option<String>>> {
    Ok(read_all_records(launches)?
        .into_iter()
        .filter(|record| record.actor)
        .map(|record| (record.session, record.resume))
        .collect())
}

/// The records under `launches` that `launch --cluster` wrote, read as
/// [`read_actors`] reads them.
pub fn read_cluster_records(launches: &Path) -> io::Result<Vec<LaunchRecord>> {
    Ok(read_all_records(launches)?
        .into_iter()
        .filter(|record| record.cluster)
        .collect())
}

/// Whether `record`'s session runs on this host now: not in a cluster
/// actor, no exit status written, and its recorded pid still that process.
/// A record with no pid (written before the spawn) does not: its claim
/// stands for it.
pub fn runs_here(launches: &Path, record: &LaunchRecord, now: i64) -> bool {
    !record.cluster
        && read_exit(&exit_path(launches, &record.session)).is_none()
        && pid_runs(record, now).unwrap_or(false)
}

/// What the host's count takes from the records under `launches`, read once,
/// and one line per record file that was not read.
pub fn read_host_launches(launches: &Path, now: i64) -> io::Result<(HostLaunches, Vec<String>)> {
    let read = read_all(launches)?;
    let mut host = HostLaunches::default();
    for record in read.records {
        if runs_here(launches, &record, now) {
            host.running.insert(record.session);
        } else if record.cluster {
            host.in_cluster.insert(record.session);
        }
    }
    Ok((host, read.skipped))
}

fn read_all_records(launches: &Path) -> io::Result<Vec<LaunchRecord>> {
    let mut records = Vec::new();
    let entries = match std::fs::read_dir(launches) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(records),
        Err(e) => return Err(e),
    };
    for entry in entries {
        let path = entry?.path();
        let is_record = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| !name.starts_with('.') && name.ends_with(".launch.json"));
        if !is_record {
            continue;
        }
        let text = std::fs::read_to_string(&path)?;
        let record: LaunchRecord = serde_json::from_str(&text)
            .map_err(|e| io::Error::other(format!("{}: {e}", path.display())))?;
        records.push(record);
    }
    Ok(records)
}

/// The session's result file: `None` when there is none yet; any other
/// failure to read it is an error.
pub fn read_result_file(launches: &Path, session: &str) -> io::Result<Option<Vec<u8>>> {
    match std::fs::read(result_path(launches, session)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// What a launch is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchState {
    Running,
    /// The session's `DONE <PR>` or `HELD <reason>`.
    Reported(Report),
    /// No report, and why.
    Ended(String),
}

impl LaunchState {
    pub fn word(&self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Reported(report) => report.kind.as_str(),
            Self::Ended(_) => "ended",
        }
    }
}

/// What is known of a launch's process and claim, read before its result
/// file: a session that writes its result and exits between the two reads
/// is then seen as `running` once more, never as gone with no result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Liveness {
    /// The recorded pid is still the session's process; with no pid
    /// recorded, a process whose arguments name the session id runs.
    pub session_alive: bool,
    /// The recorded launcher pid is still alive.
    pub launcher_alive: bool,
    /// The session still holds the ticket's `work` claim.
    pub claim_held: bool,
    /// Unix seconds of the session's `ended/<session>` tombstone.
    pub tombstone: Option<i64>,
}

/// Reads the processes a record names.
pub fn liveness(
    record: &LaunchRecord,
    now: i64,
    claim_held: bool,
    tombstone: Option<i64>,
) -> Liveness {
    use greenlift_core::procs;
    // A record with no pid (written before the spawn, or the second write
    // failed): the session id is in the session's argv.
    let session_alive = pid_runs(record, now).unwrap_or_else(|| session_in_argv(&record.session));
    let launcher_alive = record.launcher_pid.is_some_and(procs::alive);
    Liveness {
        session_alive,
        launcher_alive,
        claim_held,
        tombstone,
    }
}

/// Whether a running process has `session` among its arguments, as `claude
/// -p --session-id <session>` and its waiting shell do. A failure to ask is
/// read as running: a running session's claim must never be released on a
/// guess. Unix only: elsewhere the launcher waits on its own child and
/// records its pid, so a record with none was never spawned.
#[cfg(not(unix))]
pub fn session_in_argv(_session: &str) -> bool {
    false
}

/// Whether a running process has `session` among its arguments (Unix: asks
/// `pgrep -f`, through [`procs::pgrep_argv`], the one probe). A failure to
/// ask is read as running: a running session's claim must never be released
/// on a guess.
#[cfg(unix)]
pub fn session_in_argv(session: &str) -> bool {
    use greenlift_core::procs::{pgrep_argv, Argv};
    is_session_id(session) && pgrep_argv(session) != Argv::NoMatch
}

/// Judges a launch from its record, what was read of its processes, and
/// its result file's bytes (`None` when there is no file).
pub fn judge(record: &LaunchRecord, live: Liveness, result: Option<&[u8]>) -> LaunchState {
    let text = result.map(String::from_utf8_lossy);
    let has_result = text.as_deref().and_then(result_object).is_some();
    if has_result {
        let read = read_result(result.unwrap_or_default(), &record.session);
        return match read.report {
            Some(report) => LaunchState::Reported(report),
            None => LaunchState::Ended(
                read.problem
                    .unwrap_or_else(|| "no DONE or HELD line".to_string()),
            ),
        };
    }
    let running = match record.pid {
        Some(_) => live.session_alive,
        // Before the spawn: the launcher is still at work, or the session
        // runs and its pid was never recorded.
        None => live.launcher_alive || live.session_alive,
    };
    if running {
        return LaunchState::Running;
    }
    LaunchState::Ended(match (record.pid, live.tombstone, live.claim_held) {
        (None, _, true) => "gone before the session started; its claim is still held".to_string(),
        (None, _, false) => "gone before the session started".to_string(),
        (Some(_), Some(at), _) => format!("ended at {} (SessionEnd ran)", clock(at)),
        (Some(_), None, true) => "gone with no result; its claim is still held".to_string(),
        (Some(_), None, false) => "gone with no result".to_string(),
    })
}

/// `YYYY-MM-DD HH:MM` local time of unix seconds `at`.
fn clock(at: i64) -> String {
    chrono::DateTime::from_timestamp(at, 0)
        .map(|utc| {
            utc.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| at.to_string())
}

/// Whether `--prune` deletes a launch: never a running one; one whose
/// ticket is no longer open; an `ended` one whose files are older than
/// [`ENDED_PRUNE_SECS`]. A report of an open ticket stays.
pub fn prunable(state: &LaunchState, ticket_open: bool, age_secs: Option<i64>) -> bool {
    match (state, ticket_open) {
        (LaunchState::Running, _) => false,
        (LaunchState::Reported(_) | LaunchState::Ended(_), false) => true,
        (LaunchState::Reported(_), true) => false,
        (LaunchState::Ended(_), true) => age_secs.is_some_and(|age| age > ENDED_PRUNE_SECS),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::programme::launch::ReportKind;

    const SESSION: &str = "0a1b2c3d-0000-4000-8000-00000000abcd";

    #[cfg(unix)]
    #[test]
    fn a_session_id_in_a_running_argv_reads_as_running_then_gone() {
        // `sh -c <script> <id>`: the id is the shell's `$0`, so it is in argv; the
        // trailing `:` keeps the shell from exec-ing `sleep` in its place.
        let id = "5e55107a-0000-4000-8000-00000000f065";
        let mut child = std::process::Command::new("sh")
            .args(["-c", "sleep 30; :", id])
            .spawn()
            .expect("spawn sh");
        let seen = session_in_argv(id);
        let _ = child.kill(); // the test's own child
        let _ = child.wait(); // reaping only
        assert!(seen, "a running argv holding the id reads as running");
        assert!(!session_in_argv(id), "after it is reaped nothing holds it");
        assert!(!session_in_argv("not a session id!"));
    }

    fn record(pid: Option<u32>) -> LaunchRecord {
        LaunchRecord {
            version: RECORD_VERSION,
            repo: "alpha".into(),
            repo_key: "k".into(),
            slug: "p".into(),
            ticket: "t1".into(),
            session: SESSION.into(),
            driver: "d".into(),
            pid,
            started: None,
            launcher_pid: None,
            launched_at: 1_000,
            launched_at_ms: None,
            actor: false,
            resume: None,
            heartbeat: None,
            claimed_at: None,
            cluster: false,
            charged: Vec::new(),
            by_tick: false,
        }
    }

    #[test]
    fn only_a_cluster_record_reads_75_as_unstarted() {
        let mut cluster = record(None);
        cluster.cluster = true;
        assert!(unstarted(&cluster, None, Some(75)));
        assert!(unstarted(&cluster, Some(b""), Some(75)));
        assert!(!unstarted(&cluster, Some(&result("HELD x")), Some(75)));
        assert!(!unstarted(&cluster, None, Some(1)));
        assert!(!unstarted(&cluster, None, None));
        assert!(!unstarted(&record(None), None, Some(75)));
    }

    #[test]
    fn a_cluster_record_is_live_while_claimed_with_no_report_and_no_exit() {
        let mut cluster = record(None);
        cluster.cluster = true;
        assert!(is_live_cluster(&cluster, true, None, None));
        assert!(!is_live_cluster(&cluster, false, None, None));
        assert!(!is_live_cluster(
            &cluster,
            true,
            Some(&result("DONE pr")),
            None
        ));
        assert!(!is_live_cluster(&cluster, true, None, Some(0)));
        assert!(!is_live_cluster(&record(None), true, None, None));
    }

    #[test]
    fn a_record_without_claimed_at_still_parses() {
        let mut old_record_json = serde_json::to_value(record(None)).expect("json");
        old_record_json
            .as_object_mut()
            .expect("object")
            .remove("claimed_at");
        let parsed: LaunchRecord = serde_json::from_value(old_record_json).expect("old record");
        assert_eq!(parsed.claimed_at, None);
        let mut record_with_claim = record(None);
        record_with_claim.claimed_at = Some(990);
        let text = serde_json::to_string(&record_with_claim).expect("json");
        assert!(text.contains("\"claimed_at\":990"));
    }

    fn live(session_alive: bool, launcher_alive: bool, claim_held: bool) -> Liveness {
        Liveness {
            session_alive,
            launcher_alive,
            claim_held,
            tombstone: None,
        }
    }

    fn result(text: &str) -> Vec<u8> {
        serde_json::json!({"type": "result", "is_error": false, "session_id": SESSION, "result": text})
            .to_string()
            .into_bytes()
    }

    #[test]
    fn a_result_decides_even_while_the_pid_lives() {
        let launch = record(Some(7));
        let done = judge(
            &launch,
            live(true, false, true),
            Some(&result("x\nDONE pr/1")),
        );
        assert_eq!(
            done,
            LaunchState::Reported(Report {
                kind: ReportKind::Done,
                text: "DONE pr/1".into()
            })
        );
        let none = judge(&launch, live(true, false, true), Some(&result("no line")));
        assert_eq!(none, LaunchState::Ended("no DONE or HELD line".into()));
    }

    #[test]
    fn no_result_is_running_while_the_session_lives() {
        let launch = record(Some(7));
        assert_eq!(
            judge(&launch, live(true, false, true), Some(b"")),
            LaunchState::Running
        );
        assert_eq!(
            judge(&launch, live(true, false, true), None),
            LaunchState::Running
        );
    }

    #[test]
    fn a_gone_session_says_why() {
        let launch = record(Some(7));
        assert_eq!(
            judge(&launch, live(false, false, true), Some(b"")),
            LaunchState::Ended("gone with no result; its claim is still held".into())
        );
        assert_eq!(
            judge(&launch, live(false, false, false), None),
            LaunchState::Ended("gone with no result".into())
        );
        let mut with_tombstone = live(false, false, false);
        with_tombstone.tombstone = Some(0);
        match judge(&launch, with_tombstone, None) {
            LaunchState::Ended(why) => assert!(why.ends_with("(SessionEnd ran)"), "{why}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_record_without_a_pid_runs_while_its_launcher_or_session_does() {
        let launch = record(None);
        assert_eq!(
            judge(&launch, live(false, true, false), None),
            LaunchState::Running
        );
        assert_eq!(
            judge(&launch, live(true, false, true), None),
            LaunchState::Running,
            "a session whose pid was never recorded keeps its claim"
        );
        assert_eq!(
            judge(&launch, live(false, false, true), None),
            LaunchState::Ended("gone before the session started; its claim is still held".into())
        );
        assert_eq!(
            judge(&launch, live(false, false, false), None),
            LaunchState::Ended("gone before the session started".into())
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_session_with_no_pid_is_found_by_its_id_in_argv() {
        // `; :` keeps the shell from exec'ing `sleep`, which would drop the
        // session id from the process's arguments.
        let mut sleeper = std::process::Command::new("sh")
            .args(["-c", "sleep 30; :", SESSION])
            .spawn()
            .expect("sh runs");
        let launch = record(None);
        let seen = (0..50).any(|_| {
            let alive = liveness(&launch, launch.launched_at, true, None).session_alive;
            if !alive {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            alive
        });
        assert!(
            seen,
            "pgrep finds the session id in a running process's argv"
        );
        sleeper.kill().expect("kill");
        sleeper.wait().expect("reaped");
        assert!(!liveness(&launch, launch.launched_at, true, None).session_alive);
    }

    #[test]
    fn a_pid_without_a_token_is_believed_for_a_day_only() {
        let me = std::process::id();
        let mut launch = record(Some(me));
        launch.launched_at = 10_000;
        assert!(liveness(&launch, 10_000 + 60, true, None).session_alive);
        assert!(!liveness(&launch, 10_000 + UNTOKENED_LIFE_SECS, true, None).session_alive);
    }

    #[test]
    fn a_pid_now_owned_by_another_process_is_not_the_session() {
        let me = std::process::id();
        let mut launch = record(Some(me));
        launch.started = Some("not-this-process".into());
        assert!(!liveness(&launch, launch.launched_at, true, None).session_alive);
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn a_pid_with_its_own_token_is_the_session() {
        let me = std::process::id();
        let mut launch = record(Some(me));
        launch.started = Some(greenlift_core::procs::start_time(me).expect("a token here"));
        assert!(liveness(&launch, launch.launched_at, true, None).session_alive);
    }

    #[test]
    fn prune_keeps_running_and_an_open_tickets_report() {
        let done = LaunchState::Reported(Report {
            kind: ReportKind::Done,
            text: "DONE x".into(),
        });
        let ended = LaunchState::Ended("gone".into());
        assert!(!prunable(&LaunchState::Running, false, Some(i64::MAX)));
        assert!(prunable(&done, false, Some(0)));
        assert!(!prunable(&done, true, Some(i64::MAX)));
        assert!(!prunable(&ended, true, Some(ENDED_PRUNE_SECS)));
        assert!(prunable(&ended, true, Some(ENDED_PRUNE_SECS + 1)));
        assert!(prunable(&ended, false, None));
    }

    #[test]
    fn records_round_trip_and_are_read_per_programme() {
        let dir = greenlift_core::test_support::short_temp_dir("launch-records");
        let launches = dir.join("launches");
        let mut first = record(Some(1));
        write(&launches, &first).expect("write");
        first.pid = Some(2);
        write(&launches, &first).expect("rewrite");
        let mut other = record(None);
        other.session = "0a1b2c3d-0000-4000-8000-00000000ffff".into();
        other.slug = "q".into();
        write(&launches, &other).expect("write other");
        std::fs::write(result_path(&launches, SESSION), "{}").expect("result");
        let read = read_programme(&launches, "k", "p").expect("read");
        assert_eq!(read.records, vec![first]);
        assert!(read.skipped.is_empty(), "{:?}", read.skipped);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(record_path(&launches, SESSION))
                .expect("meta")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        remove(&launches, SESSION).expect("remove");
        remove(&launches, SESSION).expect("remove again");
        assert!(read_programme(&launches, "k", "p")
            .expect("read")
            .records
            .is_empty());
    }

    #[test]
    fn launches_of_one_second_are_ordered_by_their_milliseconds() {
        let dir = greenlift_core::test_support::short_temp_dir("launch-order");
        let launches = dir.join("launches");
        let of = |session: &str, ms: Option<i64>| {
            let mut one = record(None);
            one.session = session.into();
            one.launched_at_ms = ms;
            one
        };
        // The older launch holds the greater session id.
        let newer = of("0a000000-0000-4000-8000-000000000001", Some(1_000_870));
        let older = of("f3000000-0000-4000-8000-000000000002", Some(1_000_120));
        let unmarked = of("ff000000-0000-4000-8000-000000000003", None);
        for one in [&newer, &older, &unmarked] {
            write(&launches, one).expect("write");
        }
        let read = read_programme(&launches, "k", "p").expect("read");
        assert_eq!(read.records, vec![unmarked, older, newer]);
    }

    #[cfg(unix)]
    #[test]
    fn a_record_gone_since_the_listing_is_not_said() {
        let dir = greenlift_core::test_support::short_temp_dir("launch-gone");
        // A dangling link is listed and reads `NotFound`, as a pruned file.
        std::os::unix::fs::symlink(dir.join("gone"), dir.join("gone.launch.json")).expect("link");
        let read = read_all(&dir).expect("read");
        assert!(read.records.is_empty());
        assert!(read.skipped.is_empty(), "{:?}", read.skipped);
    }

    #[test]
    fn a_foreign_newer_or_broken_record_is_skipped_and_said() {
        let dir = greenlift_core::test_support::short_temp_dir("launch-skipped");
        let launches = dir.join("launches");
        let mut escaping = record(Some(1));
        escaping.session = "../../elsewhere".into();
        write(&launches, &record(Some(1))).expect("write");
        std::fs::rename(
            record_path(&launches, SESSION),
            launches.join("0a1b2c3d-0000-4000-8000-0000000000aa.launch.json"),
        )
        .expect("rename");
        let mut newer = record(Some(1));
        newer.session = "0a1b2c3d-0000-4000-8000-0000000000bb".into();
        newer.version = RECORD_VERSION + 1;
        write(&launches, &newer).expect("write newer");
        std::fs::write(
            launches.join("0a1b2c3d-0000-4000-8000-0000000000cc.launch.json"),
            "not json",
        )
        .expect("broken");
        let read = read_programme(&launches, "k", "p").expect("read");
        assert!(read.records.is_empty(), "{:?}", read.records);
        assert_eq!(read.skipped.len(), 3, "{:?}", read.skipped);
        assert!(!is_session_id(&escaping.session));
    }

    #[test]
    fn a_heartbeat_round_trips_and_an_older_record_reads_without_one() {
        let dir = greenlift_core::test_support::short_temp_dir("launch-heartbeat");
        let launches = dir.join("launches");
        let mut beating = record(Some(7));
        write(&launches, &beating).expect("write");
        let text = std::fs::read_to_string(record_path(&launches, SESSION)).expect("read");
        assert!(!text.contains("heartbeat"), "no field when None: {text}");
        beating.heartbeat = Some(Heartbeat {
            tool: "Bash (Run the suite)".into(),
            at: 900,
        });
        write(&launches, &beating).expect("rewrite");
        let read = read_programme(&launches, "k", "p").expect("read");
        assert_eq!(read.records, vec![beating.clone()]);
        assert_eq!(read.records[0].version, RECORD_VERSION);
        let older = r#"{"version":1,"repo":"a","repo_key":"k","slug":"p","ticket":"t","session":"s","driver":"d","pid":null,"started":null,"launcher_pid":null,"launched_at":1}"#;
        let parsed: LaunchRecord = serde_json::from_str(older).expect("older record");
        assert_eq!(parsed.heartbeat, None);
        let line = beating.heartbeat.expect("set").line(900 + 125);
        assert_eq!(line, "Bash (Run the suite), 2 min ago");
    }

    /// A live `sleep` and its record, with its start token.
    #[cfg(unix)]
    fn sleeping() -> (std::process::Child, LaunchRecord) {
        let child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("sleep");
        let mut sleeper = record(Some(child.id()));
        sleeper.started = greenlift_core::procs::start_time(child.id());
        assert!(sleeper.started.is_some(), "start token of the sleep");
        (child, sleeper)
    }

    #[cfg(unix)]
    fn stop(mut child: std::process::Child) {
        child.kill().expect("kill the sleep");
        child.wait().expect("reaped");
    }

    /// Short timings, so the tests do not wait out the real ones.
    const QUICK: ExitWait = ExitWait {
        bound: Duration::from_secs(10),
        grace: Duration::from_millis(200),
        notice: Duration::from_millis(100),
    };

    /// A launches dir whose session has the empty exit file the detaching
    /// shell's launcher creates.
    fn with_exit_file(tag: &str) -> greenlift_core::test_support::TempDir {
        let dir = greenlift_core::test_support::short_temp_dir(tag);
        std::fs::write(exit_path(&dir, SESSION), "").expect("empty exit file");
        dir
    }

    #[cfg(unix)]
    #[test]
    fn await_exit_returns_the_status_the_shell_writes_after_the_report() {
        let dir = with_exit_file("await-exit-live");
        let (child, sleeper) = sleeping();
        let path = exit_path(&dir, SESSION);
        let writer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            std::fs::write(&path, "0\n").expect("status");
        });
        let read = await_exit(&dir, &sleeper, QUICK, 1_000, || {});
        writer.join().expect("writer");
        stop(child);
        assert_eq!(read, ExitRead::Status(0));
    }

    #[cfg(unix)]
    #[test]
    fn await_exit_gives_up_a_grace_after_the_session_is_gone() {
        let dir = with_exit_file("await-exit-gone");
        let (child, sleeper) = sleeping();
        // Reaped first: a zombie still answers as the same process.
        stop(child);
        let start = Instant::now();
        let read = await_exit(&dir, &sleeper, QUICK, 1_000, || {
            panic!("a gone session is not waited on")
        });
        let took = start.elapsed();
        assert_eq!(read, ExitRead::Gone);
        assert!(took >= QUICK.grace && took < QUICK.bound, "{took:?}");
    }

    #[cfg(unix)]
    #[test]
    fn await_exit_stops_at_its_bound_on_a_live_session_and_says_so_once() {
        let dir = with_exit_file("await-exit-bound");
        let (child, sleeper) = sleeping();
        let wait = ExitWait {
            bound: Duration::from_millis(400),
            ..QUICK
        };
        let mut told = 0;
        let start = Instant::now();
        let read = await_exit(&dir, &sleeper, wait, 1_000, || told += 1);
        let took = start.elapsed();
        stop(child);
        assert_eq!((read, told), (ExitRead::TimedOut, 1));
        assert!(
            took >= wait.bound && took < wait.bound + wait.grace,
            "{took:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn await_exit_believes_an_untokened_pid_only_within_its_life() {
        let dir = with_exit_file("await-exit-untokened");
        let (child, mut sleeper) = sleeping();
        sleeper.started = None;
        let now = sleeper.launched_at + UNTOKENED_LIFE_SECS;
        let read = await_exit(&dir, &sleeper, QUICK, now, || {
            panic!("a pid past its life is not waited on")
        });
        stop(child);
        assert_eq!(read, ExitRead::Gone);
    }

    #[test]
    fn await_exit_without_a_pid_waits_a_grace_only() {
        let dir = with_exit_file("await-exit-nopid");
        let start = Instant::now();
        let read = await_exit(&dir, &record(None), QUICK, 1_000, || {});
        let took = start.elapsed();
        assert_eq!(read, ExitRead::Gone);
        assert!(took >= QUICK.grace && took < QUICK.bound, "{took:?}");
        std::fs::write(exit_path(&dir, SESSION), "3\n").expect("status");
        let read = await_exit(&dir, &record(None), QUICK, 1_000, || {});
        assert_eq!(
            read,
            ExitRead::Status(3),
            "a written status is read at once"
        );
    }

    #[test]
    fn await_exit_without_an_exit_file_returns_at_once() {
        // No detaching shell on this host made one: nothing will write it.
        let dir = greenlift_core::test_support::short_temp_dir("await-exit-none");
        let start = Instant::now();
        let read = await_exit(&dir, &record(Some(1)), QUICK, 1_000, || {});
        assert_eq!(read, ExitRead::NoShell);
        assert!(!read.is_unchecked(), "no shell is silent, not unchecked");
        assert!(ExitRead::Gone.is_unchecked() && ExitRead::TimedOut.is_unchecked());
        assert!(!ExitRead::Status(0).is_unchecked());
        assert!(start.elapsed() < QUICK.grace, "{:?}", start.elapsed());
    }

    #[test]
    fn the_standard_exit_wait_keeps_a_two_second_grace() {
        let wait = ExitWait::within(Duration::from_secs(30));
        assert_eq!(
            (wait.bound, wait.grace, wait.notice),
            (
                Duration::from_secs(30),
                Duration::from_secs(2),
                Duration::from_secs(1)
            )
        );
    }
}
