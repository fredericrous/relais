//! The notifier's state files and the digest it gathers.

use chrono::{DateTime, NaiveDate, Utc};
use greenlift_programme::programme::notify::{self as rules, DigestInput, State};
use greenlift_programme::programme::session_state;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Why the state file could not be read.
#[derive(Debug)]
pub(super) enum StateError {
    Read(std::io::Error),
    Parse(serde_json::Error),
}

impl std::fmt::Display for StateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Read(error) => write!(f, "unreadable ({error})"),
            Self::Parse(error) => write!(f, "not a notify state ({error})"),
        }
    }
}

/// `Ok(None)` when there is no state yet (a first run).
pub(super) fn read_state(path: &Path) -> Result<Option<State>, StateError> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .map(Some)
            .map_err(StateError::Parse),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(StateError::Read(error)),
    }
}

pub(super) fn write_state(path: &Path, state: &State) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(state).map_err(std::io::Error::other)?;
    greenlift_core::fsutil::write_atomic_with_mode(path, &text, Some(0o600))
}

/// The day's digest, from the logs on disk.
pub(super) fn gather_digest(
    state_dir: &Path,
    events: &[u8],
    day: NaiveDate,
    state: &State,
) -> DigestInput {
    let day_text = day.format("%Y-%m-%d").to_string();
    let mut input = DigestInput {
        day: day_text.clone(),
        spend: state.spend_by_day.get(&day_text).copied(),
        ..DigestInput::default()
    };
    let lines: Vec<Value> = rules::scan(events, 0)
        .into_iter()
        .filter_map(|line| line.value)
        .collect();
    input.add_events(&lines);
    let (started, closed) = drive_lines(state_dir, &day_text);
    input.started = started;
    input.bounced = bounced_now(state_dir);
    input.closed = closed;
    let actions = greenlift_programme::programme::watch::resume::log_path(
        &greenlift_programme::programme::watch::resume::watch_dir(state_dir),
    );
    if let Ok(text) = std::fs::read_to_string(actions) {
        input.resumed = text
            .lines()
            .filter_map(|line| rules::resumed_line(line, &day_text))
            .collect();
    }
    input.relayed = relayed_on(day);
    input.attached = attached_now(state_dir);
    input
}

/// The day's `launched` and `done` lines of every programme's `pass.log`,
/// as `slug/ticket`.
fn drive_lines(state_dir: &Path, day: &str) -> (Vec<String>, Vec<String>) {
    let (mut started, mut closed) = (Vec::new(), Vec::new());
    let Ok(entries) = std::fs::read_dir(state_dir.join("drive")) else {
        return (started, closed);
    };
    let mut dirs: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    dirs.sort();
    for dir in dirs {
        let stem = dir
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        let slug = rules::slug_of_stem(&stem);
        let Ok(text) = std::fs::read_to_string(dir.join("pass.log")) else {
            continue;
        };
        for line in text.lines() {
            match rules::pass_line(line, day) {
                Some(("launched", ticket)) => started.push(format!("{slug}/{ticket}")),
                Some(("done", ticket)) => closed.push(format!("{slug}/{ticket}")),
                Some(_) | None => {}
            }
        }
    }
    (started, closed)
}

/// The tickets bounced now, as `slug/ticket`, from every programme's store.
fn bounced_now(state_dir: &Path) -> Vec<String> {
    let drive_dir = greenlift_programme::programme::drive::dir(state_dir);
    let entries = match std::fs::read_dir(&drive_dir) {
        Ok(entries) => entries,
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                crate::cli::ctx::say(format_args!("notify: {}: {error}", drive_dir.display()));
            }
            return Vec::new();
        }
    };
    let mut bounced = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                crate::cli::ctx::say(format_args!("notify: {}: {error}", drive_dir.display()));
                continue;
            }
        };
        let path = entry.path().join("events.json");
        if !path.is_file() {
            continue;
        }
        let stem = entry.file_name().to_string_lossy().into_owned();
        match greenlift_programme::programme::drive::Store::read(&path) {
            Ok(store) => bounced.extend(
                store
                    .bounced_tickets()
                    .into_iter()
                    .map(|ticket| format!("{}/{ticket}", rules::slug_of_stem(&stem))),
            ),
            Err(error) => crate::cli::ctx::say(format_args!("notify: {}: {error}", path.display())),
        }
    }
    bounced.sort();
    bounced
}

/// The clear-relay's `submit` lines of `day`, from greenbelay's logs.
fn relayed_on(day: NaiveDate) -> Option<usize> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            greenlift_core::paths::home_dir()
                .ok()
                .map(|home| home.join(".local/state"))
        })?;
    let entries = std::fs::read_dir(base.join("greenbelay/clear-relay")).ok()?;
    let start = day.and_hms_opt(0, 0, 0)?.and_utc().timestamp_millis();
    let end = start + 24 * 3600 * 1000;
    let mut count = 0;
    for entry in entries.flatten() {
        let fresh = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .map(|modified| DateTime::<Utc>::from(modified).timestamp_millis() >= start)
            .unwrap_or(false);
        if !fresh {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(entry.path()) else {
            continue;
        };
        count += text
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter(|record| record.get("event").and_then(Value::as_str) == Some("submit"))
            .filter(|record| {
                record
                    .get("time")
                    .and_then(Value::as_i64)
                    .is_some_and(|time| (start..end).contains(&time))
            })
            .count();
    }
    Some(count)
}

/// Sessions with a terminal (`cli`) whose hook says waiting or idle, and
/// whose process still lives: `<cwd name> <state>`.
fn attached_now(state_dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(session_state::dir(state_dir)) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(session) = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_suffix(".state"))
        else {
            continue;
        };
        let Some(marker) = session_state::last_line(state_dir, session) else {
            continue;
        };
        let text = |name: &str| marker.get(name).and_then(Value::as_str);
        let state = text("state").unwrap_or("");
        if text("entrypoint") != Some("cli") || !matches!(state, "waiting" | "idle") {
            continue;
        }
        let alive = marker
            .get("pid")
            .and_then(Value::as_u64)
            .and_then(|pid| u32::try_from(pid).ok())
            .is_some_and(|pid| greenlift_core::procs::same_process(pid, text("procStart")));
        if !alive {
            continue;
        }
        let place = text("cwd")
            .and_then(|cwd| Path::new(cwd).file_name())
            .map_or_else(
                || "?".to_string(),
                |name| name.to_string_lossy().to_string(),
            );
        found.push(format!("{place} {state}"));
    }
    found.sort();
    found
}
