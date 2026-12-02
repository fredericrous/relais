//! What a launch leaves behind for a driver that comes later (drive-only
//! t11): `launches/<session>.launch.json` beside the session's result
//! `launches/<session>.json`, and how the two say whether the session still
//! runs. A driver that cleared and the one after it read the same files, so
//! the second can wait on sessions the first started.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{read_result, result_object, Report};

/// The record's format version.
pub const RECORD_VERSION: u32 = 1;

/// A session with no process start-time token is believed alive on its pid
/// for this long after its launch, and no longer: past it a reused pid could
/// keep a dead session `running` for good.
pub const UNTOKENED_LIFE_SECS: i64 = 24 * 60 * 60;

/// A record written before the spawn, whose launcher is gone, is believed
/// to be starting for this long, then `ended`.
pub const PRE_SPAWN_GRACE_SECS: i64 = 2 * 60;

/// An `ended` launch is pruned once its files are this old.
pub const ENDED_PRUNE_SECS: i64 = 7 * 24 * 60 * 60;

/// One launch, as `relais programme launch` records it.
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
    /// The `relais programme launch` process that wrote the record.
    pub launcher_pid: Option<u32>,
    /// Unix seconds.
    pub launched_at: i64,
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

/// The exit status in an exit file, once written.
pub fn read_exit(path: &Path) -> Option<i32> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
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

/// Deletes the record, the result, the stderr and the exit status of
/// `session`; a file already gone is not an error.
pub fn remove(launches: &Path, session: &str) -> io::Result<()> {
    for path in [
        record_path(launches, session),
        result_path(launches, session),
        err_path(launches, session),
        exit_path(launches, session),
    ] {
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Every record under `launches` of the programme `repo_key`/`slug`. A
/// missing directory is none; a record that does not parse is skipped.
pub fn read_programme(
    launches: &Path,
    repo_key: &str,
    slug: &str,
) -> io::Result<Vec<LaunchRecord>> {
    let entries = match std::fs::read_dir(launches) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut records = Vec::new();
    for entry in entries {
        let path = entry?.path();
        let is_record = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with(".launch.json") && !name.starts_with('.'));
        if !is_record {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        if let Ok(record) = serde_json::from_str::<LaunchRecord>(&text) {
            if record.repo_key == repo_key && record.slug == slug {
                records.push(record);
            }
        }
    }
    records.sort_by(|a, b| {
        (a.ticket.as_str(), a.launched_at, a.session.as_str()).cmp(&(
            b.ticket.as_str(),
            b.launched_at,
            b.session.as_str(),
        ))
    });
    Ok(records)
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
    /// The recorded pid is still the session's process.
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
    let session_alive = match (record.pid, record.started.as_deref()) {
        (Some(pid), Some(started)) => procs::same_process(pid, Some(started)),
        (Some(pid), None) => {
            procs::same_process(pid, None) && now - record.launched_at < UNTOKENED_LIFE_SECS
        }
        (None, _) => false,
    };
    let launcher_alive = record.launcher_pid.is_some_and(procs::alive);
    Liveness {
        session_alive,
        launcher_alive,
        claim_held,
        tombstone,
    }
}

/// Judges a launch from its record, what was read of its processes, and
/// its result file's bytes (`None` when there is no file).
pub fn judge(
    record: &LaunchRecord,
    live: Liveness,
    result: Option<&[u8]>,
    now: i64,
) -> LaunchState {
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
        // Before the spawn: the launcher is still at work, or it died a
        // moment ago and the claim moved to the session.
        None => {
            live.launcher_alive
                || (live.claim_held && now - record.launched_at <= PRE_SPAWN_GRACE_SECS)
        }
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
    match state {
        LaunchState::Running => false,
        _ if !ticket_open => true,
        LaunchState::Ended(_) => age_secs.is_some_and(|age| age > ENDED_PRUNE_SECS),
        LaunchState::Reported(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::programme::launch::ReportKind;

    fn record(pid: Option<u32>) -> LaunchRecord {
        LaunchRecord {
            version: RECORD_VERSION,
            repo: "alpha".into(),
            repo_key: "k".into(),
            slug: "p".into(),
            ticket: "t1".into(),
            session: "s1".into(),
            driver: "d".into(),
            pid,
            started: None,
            launcher_pid: None,
            launched_at: 1_000,
        }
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
        serde_json::json!({"type": "result", "is_error": false, "session_id": "s1", "result": text})
            .to_string()
            .into_bytes()
    }

    #[test]
    fn a_result_decides_even_while_the_pid_lives() {
        let r = record(Some(7));
        let done = judge(
            &r,
            live(true, false, true),
            Some(&result("x\nDONE pr/1")),
            1_001,
        );
        assert_eq!(
            done,
            LaunchState::Reported(Report {
                kind: ReportKind::Done,
                text: "DONE pr/1".into()
            })
        );
        let none = judge(&r, live(true, false, true), Some(&result("no line")), 1_001);
        assert_eq!(none, LaunchState::Ended("no DONE or HELD line".into()));
    }

    #[test]
    fn no_result_is_running_while_the_session_lives() {
        let r = record(Some(7));
        assert_eq!(
            judge(&r, live(true, false, true), Some(b""), 1_001),
            LaunchState::Running
        );
        assert_eq!(
            judge(&r, live(true, false, true), None, 1_001),
            LaunchState::Running
        );
    }

    #[test]
    fn a_gone_session_says_why() {
        let r = record(Some(7));
        assert_eq!(
            judge(&r, live(false, false, true), Some(b""), 1_001),
            LaunchState::Ended("gone with no result; its claim is still held".into())
        );
        assert_eq!(
            judge(&r, live(false, false, false), None, 1_001),
            LaunchState::Ended("gone with no result".into())
        );
        let mut with_tombstone = live(false, false, false);
        with_tombstone.tombstone = Some(0);
        match judge(&r, with_tombstone, None, 1_001) {
            LaunchState::Ended(why) => assert!(why.ends_with("(SessionEnd ran)"), "{why}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_record_before_the_spawn_runs_while_its_launcher_does_then_ends() {
        let r = record(None);
        assert_eq!(
            judge(&r, live(false, true, false), None, 5_000),
            LaunchState::Running
        );
        assert_eq!(
            judge(&r, live(false, false, true), None, 1_060),
            LaunchState::Running
        );
        assert_eq!(
            judge(
                &r,
                live(false, false, true),
                None,
                1_000 + PRE_SPAWN_GRACE_SECS + 1
            ),
            LaunchState::Ended("gone before the session started; its claim is still held".into())
        );
        assert_eq!(
            judge(&r, live(false, false, false), None, 1_060),
            LaunchState::Ended("gone before the session started".into())
        );
    }

    #[test]
    fn a_pid_without_a_token_is_believed_for_a_day_only() {
        let me = std::process::id();
        let mut r = record(Some(me));
        r.launched_at = 10_000;
        assert!(liveness(&r, 10_000 + 60, true, None).session_alive);
        assert!(!liveness(&r, 10_000 + UNTOKENED_LIFE_SECS, true, None).session_alive);
    }

    #[test]
    fn a_pid_now_owned_by_another_process_is_not_the_session() {
        let me = std::process::id();
        let mut r = record(Some(me));
        r.started = Some("not-this-process".into());
        assert!(!liveness(&r, r.launched_at, true, None).session_alive);
        r.started = greenlift_core::procs::start_time(me);
        if r.started.is_some() {
            assert!(liveness(&r, r.launched_at, true, None).session_alive);
        }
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
        let mut a = record(Some(1));
        write(&launches, &a).expect("write");
        a.pid = Some(2);
        write(&launches, &a).expect("rewrite");
        let mut other = record(None);
        other.session = "s2".into();
        other.slug = "q".into();
        write(&launches, &other).expect("write other");
        std::fs::write(launches.join("s1.json"), "{}").expect("result");
        let read = read_programme(&launches, "k", "p").expect("read");
        assert_eq!(read, vec![a]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(record_path(&launches, "s1"))
                .expect("meta")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        remove(&launches, "s1").expect("remove");
        remove(&launches, "s1").expect("remove again");
        assert!(read_programme(&launches, "k", "p")
            .expect("read")
            .is_empty());
    }
}
