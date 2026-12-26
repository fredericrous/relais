//! The orchestrator's kill switch and daily spend ceiling (ticket t23); the
//! graded budget's steps on top of it live in `budget` (t28).
//!
//! Everything lives under `<state_dir>/orchestrator/`: `stop.json` (the
//! switch), `lifted.json` (a day's lift of a tripped ceiling), `spend.json`
//! (the last day spend a tick measured), `events.jsonl` (one line per stop or
//! trip, read by t19) and `lock` (serialises stop, start and a trip).
//!
//! This module holds the records, the file writes and the pure decisions. It
//! has no ledger or transcript access: the tick measures the spend and hands
//! it to [`trips`].

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chrono::Utc;
use greenlift_core::fsutil::write_atomic_with_mode;
use greenlift_core::procs::LockFile;
use serde::{Deserialize, Serialize};

/// t23's name for the daily budget, in micro-USD; `budget` reads
/// it when its own name is unset.
pub const CEILING_ENV: &str = "GREENLIFT_ORCHESTRATOR_DAILY_CEILING_MICROS";
/// USD 25 a UTC day: the budget where the spend is real.
pub const DEFAULT_CEILING_MICROS: i64 = 25_000_000;
/// How long a stop or a trip waits for the lock before it gives up.
const LOCK_WAIT: Duration = Duration::from_secs(5);
/// Longest reason kept: a `kill_switch_tripped` line stays under 512 bytes
/// even when every character of it is a quote or a backslash.
const REASON_MAX: usize = 150;

/// Who stopped the switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Person,
    Ceiling,
    /// The stop file exists and cannot be read. The resume gate fails closed.
    Unreadable,
    /// The shared switch did not answer. Never written to a file.
    Unread,
}

impl Source {
    pub fn word(self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::Ceiling => "ceiling",
            Self::Unreadable => "unreadable",
            Self::Unread => "shared switch unread",
        }
    }
}

/// The stop file: present means the tick starts and resumes nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stop {
    pub source: Source,
    pub reason: String,
    /// UTC, RFC 3339.
    pub at: String,
    /// UTC `YYYY-MM-DD`.
    pub day: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spend_micros: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ceiling_micros: Option<i64>,
    /// This stop is also on the primary the nodes share.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shared: bool,
}

impl Stop {
    /// The stop a gate answers when it could not ask the shared switch: it
    /// starts nothing, and no file is written for it.
    pub fn unread(why: &str) -> Self {
        Self {
            source: Source::Unread,
            reason: sanitize_reason(why),
            at: String::new(),
            day: today(),
            spend_micros: None,
            ceiling_micros: None,
            shared: false,
        }
    }

    /// The line that says how this stop ends.
    pub fn hint(&self) -> &'static str {
        match self.source {
            Source::Unread => "starts again when the primary answers",
            Source::Person | Source::Ceiling | Source::Unreadable if self.shared => {
                "lift on every node with: greenlift orchestrator start"
            }
            Source::Person | Source::Ceiling | Source::Unreadable => {
                "lift with: greenlift orchestrator start"
            }
        }
    }
}

/// A day's lift of a tripped ceiling. Read only on the day it was written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lift {
    pub day: String,
    /// The spend the lift allowed: a further trip needs more than this.
    pub spend_micros: i64,
    /// A limit raised for the rest of the day, when `start` gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ceiling_micros: Option<i64>,
}

/// The last measured spend of the day, written by every acting tick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spend {
    pub day: String,
    pub spend_micros: i64,
    /// False when a session's cost was unknown, whether or not an estimate
    /// was added for it.
    pub complete: bool,
    pub at: String,
    /// The sessions whose unknown cost was estimated (t28).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub estimated: Vec<String>,
    /// What those estimates added to `spend_micros`.
    #[serde(default)]
    pub estimate_micros: i64,
    /// The priced spend of the last 5 hours, estimates included (t34);
    /// `None` in a record written before it, which `start` re-measures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_micros: Option<i64>,
}

/// Micro-USD as dollars, for a line a person reads.
pub fn usd(micros: i64) -> f64 {
    micros as f64 / 1_000_000.0
}

/// Whether a day's spend trips the switch. Above the limit, and not inside
/// a lift for this day: a lift lets spend rise to the spend it recorded, and
/// a raised limit (from `start --ceiling-micros`) replaces the limit.
pub fn trips(spend: i64, limit: i64, lift: Option<&Lift>) -> bool {
    let limit = lift.and_then(|l| l.ceiling_micros).unwrap_or(limit);
    if spend <= limit {
        return false;
    }
    match lift {
        Some(lift) => spend > lift.spend_micros,
        None => true,
    }
}

/// The stop a trip writes, for the spend and limit it passed.
pub fn ceiling_stop(spend: i64, limit: i64, at: String, day: String) -> Stop {
    Stop {
        source: Source::Ceiling,
        reason: format!(
            "daily spend USD {:.2} passed the USD {:.2} ceiling",
            usd(spend),
            usd(limit)
        ),
        at,
        day,
        spend_micros: Some(spend),
        ceiling_micros: Some(limit),
        shared: false,
    }
}

/// Printable text: control characters removed (an ESC or a newline in a
/// reason would reach the terminal), at most [`REASON_MAX`] characters.
pub fn sanitize_reason(text: &str) -> String {
    printable(text).chars().take(REASON_MAX).collect()
}

/// Control characters removed, nothing else: a message whose fix must
/// survive (the unreadable stop file's) is not capped.
fn printable(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

pub fn today() -> String {
    Utc::now().format("%Y-%m-%d").to_string()
}

pub fn now_rfc3339() -> String {
    Utc::now().to_rfc3339()
}

pub fn dir(state_dir: &Path) -> PathBuf {
    state_dir.join("orchestrator")
}

pub fn stop_path(state_dir: &Path) -> PathBuf {
    dir(state_dir).join("stop.json")
}

pub fn lift_path(state_dir: &Path) -> PathBuf {
    dir(state_dir).join("lifted.json")
}

fn spend_path(state_dir: &Path) -> PathBuf {
    dir(state_dir).join("spend.json")
}

pub fn events_path(state_dir: &Path) -> PathBuf {
    dir(state_dir).join("events.jsonl")
}

/// The directory, created private (0700) on first use.
pub fn ensure_dir(state_dir: &Path) -> io::Result<PathBuf> {
    let directory = dir(state_dir);
    fs::create_dir_all(&directory)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))?;
    }
    Ok(directory)
}

/// The lock that serialises stop, start and a trip. Waits up to
/// [`LOCK_WAIT`], then fails with `TimedOut`.
pub fn lock(state_dir: &Path) -> io::Result<LockFile> {
    let path = ensure_dir(state_dir)?.join("lock");
    let deadline = Instant::now() + LOCK_WAIT;
    loop {
        match LockFile::try_acquire_private(&path)? {
            Some(lock) => return Ok(lock),
            None if Instant::now() >= deadline => {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("the orchestrator lock {} is held", path.display()),
                ));
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

fn read_text(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn write_json<T: Serialize>(state_dir: &Path, path: &Path, value: &T) -> io::Result<()> {
    ensure_dir(state_dir)?;
    let text = serde_json::to_string(value).map_err(io::Error::other)?;
    write_atomic_with_mode(path, &text, Some(0o600))
}

/// The switch as it stands. A stop file that cannot be read or parsed is a
/// stop of its own, so the gate fails closed.
pub fn stopped(state_dir: &Path) -> Option<Stop> {
    let path = stop_path(state_dir);
    match read_text(&path) {
        Ok(None) => None,
        Ok(Some(text)) => match serde_json::from_str::<Stop>(&text) {
            Ok(stop) => Some(stop),
            Err(error) => Some(unreadable(&path, &error.to_string())),
        },
        Err(error) => Some(unreadable(&path, &error.to_string())),
    }
}

fn unreadable(path: &Path, why: &str) -> Stop {
    Stop {
        source: Source::Unreadable,
        reason: printable(&format!(
            "stop file unreadable; fix or remove with: greenlift orchestrator start ({why}: {})",
            path.display()
        )),
        at: String::new(),
        day: today(),
        spend_micros: None,
        ceiling_micros: None,
        shared: false,
    }
}

/// Writes the switch. The caller holds [`lock`].
pub fn write_stop(state_dir: &Path, stop: &Stop) -> io::Result<()> {
    write_json(state_dir, &stop_path(state_dir), stop)
}

/// Removes the switch; a missing file is already lifted.
pub fn remove_stop(state_dir: &Path) -> io::Result<()> {
    remove_if_present(&stop_path(state_dir))
}

/// Removes the lift record; a missing file is already removed.
pub fn remove_lift(state_dir: &Path) -> io::Result<()> {
    remove_if_present(&lift_path(state_dir))
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Today's lift, if one was written today.
pub fn read_lift(state_dir: &Path, day: &str) -> Option<Lift> {
    let text = read_text(&lift_path(state_dir)).ok().flatten()?;
    let lift: Lift = serde_json::from_str(&text).ok()?;
    (lift.day == day).then_some(lift)
}

pub fn write_lift(state_dir: &Path, lift: &Lift) -> io::Result<()> {
    write_json(state_dir, &lift_path(state_dir), lift)
}

/// The last spend a tick measured, when it can be read.
pub fn read_spend(state_dir: &Path) -> Option<Spend> {
    let text = read_text(&spend_path(state_dir)).ok().flatten()?;
    serde_json::from_str(&text).ok()
}

pub fn write_spend(state_dir: &Path, spend: &Spend) -> io::Result<()> {
    write_json(state_dir, &spend_path(state_dir), spend)
}

#[derive(Serialize)]
struct Event<'a> {
    at: &'a str,
    kind: &'static str,
    source: &'static str,
    reason: &'a str,
}

#[derive(Serialize)]
struct GivenUp<'a> {
    at: &'a str,
    kind: &'static str,
    source: &'static str,
    session: &'a str,
    reason: &'a str,
}

/// Which watcher gave up on a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GiveUpSource {
    /// The tick's root-session pass (t21).
    Root,
    /// `greenlift programme watch` on a claim holder.
    Watch,
    /// `greenlift programme drive` on an event run.
    Drive,
}

impl GiveUpSource {
    pub fn word(self) -> &'static str {
        match self {
            Self::Root => "root",
            Self::Watch => "watch",
            Self::Drive => "drive",
        }
    }
}

/// Appends one `session_given_up` line (the shape t19's pager reads): the
/// tick gave up on `session` after its retries.
pub fn append_session_given_up(
    state_dir: &Path,
    source: GiveUpSource,
    session: &str,
    reason: &str,
) -> io::Result<()> {
    let at = now_rfc3339();
    let line = serde_json::to_string(&GivenUp {
        at: &at,
        kind: "session_given_up",
        source: source.word(),
        session,
        reason: &sanitize_reason(reason),
    })
    .map_err(io::Error::other)?;
    append_line(state_dir, &line)
}

/// Appends one `kill_switch_tripped` line. t19 reads this file.
pub fn append_event(state_dir: &Path, source: Source, reason: &str) -> io::Result<()> {
    let at = now_rfc3339();
    let line = serde_json::to_string(&Event {
        at: &at,
        kind: "kill_switch_tripped",
        source: source.word(),
        reason: &sanitize_reason(reason),
    })
    .map_err(io::Error::other)?;
    append_line(state_dir, &line)
}

/// Appends one JSON value as a line of `events.jsonl` (a budget step, a
/// held ticket): any kind, one line.
pub fn append_json(state_dir: &Path, event: &serde_json::Value) -> io::Result<()> {
    append_line(state_dir, &event.to_string())
}

/// One write to an append-only file, so two writers never interleave
/// inside a line.
fn append_line(state_dir: &Path, line: &str) -> io::Result<()> {
    ensure_dir(state_dir)?;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(events_path(state_dir))?;
    file.write_all(format!("{line}\n").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "greenlift-orchestrator-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("scratch dir");
        path
    }

    fn person_stop(reason: &str) -> Stop {
        Stop {
            source: Source::Person,
            reason: reason.to_string(),
            at: now_rfc3339(),
            day: today(),
            spend_micros: None,
            ceiling_micros: None,
            shared: false,
        }
    }

    #[test]
    fn the_stop_file_round_trips_and_lifts() {
        let state = scratch("round-trip");
        assert_eq!(stopped(&state), None);
        write_stop(&state, &person_stop("maintenance")).expect("write");
        let read = stopped(&state).expect("stopped");
        assert_eq!(read.source, Source::Person);
        assert_eq!(read.reason, "maintenance");
        remove_stop(&state).expect("remove");
        assert_eq!(stopped(&state), None);
        remove_stop(&state).expect("a second remove is a no-op");
    }

    #[test]
    fn a_corrupt_stop_file_fails_closed_and_names_the_fix() {
        let state = scratch("corrupt");
        ensure_dir(&state).expect("dir");
        fs::write(stop_path(&state), "{not json").expect("write");
        let stop = stopped(&state).expect("a corrupt file still stops");
        assert_eq!(stop.source, Source::Unreadable);
        assert!(stop.reason.contains("greenlift orchestrator start"));
    }

    #[test]
    fn the_stop_file_is_private() {
        let state = scratch("mode");
        write_stop(&state, &person_stop("x")).expect("write");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(stop_path(&state))
                .expect("meta")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
            let dir_mode = fs::metadata(dir(&state))
                .expect("meta")
                .permissions()
                .mode();
            assert_eq!(dir_mode & 0o777, 0o700);
        }
    }

    #[test]
    fn no_temp_file_is_left_beside_the_stop_file() {
        let state = scratch("atomic");
        write_stop(&state, &person_stop("x")).expect("write");
        let names: Vec<String> = fs::read_dir(dir(&state))
            .expect("read")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(names, vec!["stop.json".to_string()]);
    }

    #[test]
    fn spend_trips_only_above_the_limit() {
        assert!(!trips(24_999_999, 25_000_000, None));
        assert!(!trips(25_000_000, 25_000_000, None));
        assert!(trips(25_000_001, 25_000_000, None));
    }

    #[test]
    fn a_lift_suppresses_a_re_trip_until_spend_rises_past_it() {
        let lift = Lift {
            day: today(),
            spend_micros: 30_000_000,
            ceiling_micros: None,
        };
        assert!(!trips(30_000_000, 25_000_000, Some(&lift)));
        assert!(trips(30_000_001, 25_000_000, Some(&lift)));
    }

    #[test]
    fn a_raised_limit_replaces_the_one_in_force() {
        let lift = Lift {
            day: today(),
            spend_micros: 24_990_000,
            ceiling_micros: Some(40_000_000),
        };
        assert!(!trips(30_000_000, 25_000_000, Some(&lift)));
        assert!(trips(41_000_000, 25_000_000, Some(&lift)));
    }

    #[test]
    fn a_lift_from_another_day_is_ignored() {
        let state = scratch("lift-day");
        write_lift(
            &state,
            &Lift {
                day: "2000-01-01".into(),
                spend_micros: 1,
                ceiling_micros: None,
            },
        )
        .expect("write");
        assert_eq!(read_lift(&state, &today()), None);
    }

    #[test]
    fn reasons_lose_control_characters_and_are_capped() {
        assert_eq!(sanitize_reason("a\u{1b}[31mb\nc"), "a[31mbc");
        assert_eq!(sanitize_reason(&"x".repeat(400)).len(), REASON_MAX);
    }

    #[test]
    fn an_event_is_one_line_under_512_bytes() {
        let state = scratch("events");
        let hostile = format!("\"\\{}", "\"".repeat(400));
        append_event(&state, Source::Person, &hostile).expect("append");
        append_event(&state, Source::Ceiling, "second").expect("append");
        let text = fs::read_to_string(events_path(&state)).expect("read");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].len() < 512, "line is {} bytes", lines[0].len());
        let parsed: serde_json::Value = serde_json::from_str(lines[1]).expect("json");
        assert_eq!(parsed["kind"], "kill_switch_tripped");
        assert_eq!(parsed["source"], "ceiling");
    }

    #[test]
    fn a_trip_stop_records_its_spend_and_limit() {
        let stop = ceiling_stop(26_500_000, 25_000_000, now_rfc3339(), today());
        assert_eq!(stop.source, Source::Ceiling);
        assert_eq!(
            stop.reason,
            "daily spend USD 26.50 passed the USD 25.00 ceiling"
        );
        assert_eq!(stop.spend_micros, Some(26_500_000));
    }
}
