//! The sessions the tick resumed (fleet-orchestrator t33): a dead driver
//! (`<state>/watch/resumed/<id>`) or a dead detached root session
//! (`<state>/watch/roots/resumed/<id>`). Each resume writes its stamp before
//! the spawn, so the stamp's `first_at` is when the tick's spend on that
//! session began; the day's measure counts the session from then.

use std::collections::BTreeMap;
use std::fmt;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use greenlift_programme::programme::watch::resume::{self as rules, Stamp};

/// A stamp counts when it was written in the last two days, the cutoff of
/// the launch records: a session resumed before midnight still runs today.
const RECENT: Duration = Duration::from_secs(2 * 24 * 3600);

/// Why a stamp, or a stamp directory, could not be read.
#[derive(Debug)]
pub(super) enum StampError {
    /// Listing the directory, reading an entry or the file failed.
    Io(io::Error),
    /// The file is not a stamp.
    Json(serde_json::Error),
    /// The stamp's `first_at` is no time `chrono` can hold.
    Time(i64),
}

impl fmt::Display for StampError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::Json(error) => write!(f, "{error}"),
            Self::Time(first_at) => write!(f, "first_at {first_at} is not a time"),
        }
    }
}

/// The resumed sessions of the last two days.
#[derive(Debug, Default)]
pub(super) struct Resumed {
    /// Session id and the ledger bound it counts from:
    /// `max(<floor>, first_at)`, as `%Y-%m-%dT%H:%M:%S` in UTC.
    pub bounds: BTreeMap<String, String>,
    /// Each stamp or stamp directory that exists and could not be read; each
    /// makes the day's spend a lower bound.
    pub unread: Vec<(PathBuf, StampError)>,
}

impl Resumed {
    /// The stderr line for one unread path.
    pub(super) fn line(path: &Path, error: &StampError) -> String {
        format!(
            "greenlift: resume stamp {} unread: {error}; skipped, today's spend is a lower bound",
            path.display()
        )
    }
}

/// The two stamp directories under `state_dir`.
fn stamp_dirs(state_dir: &Path) -> [PathBuf; 2] {
    let watch = rules::watch_dir(state_dir);
    [watch.join("resumed"), watch.join("roots").join("resumed")]
}

/// Lists the resumed sessions at `now`, each bound clamped up to `floor`
/// (a `%Y-%m-%dT%H:%M:%S` UTC bound: the earlier of today's 00:00 and the
/// 5-hour window's start, t34). A missing directory, a dotfile (a stamp's staging file), a
/// lock, a name that is not UTF-8 and a stamp gone before it was read are
/// skipped silently; any other failure to list or read is `unread`. A
/// session stamped in both directories keeps the earlier bound.
pub(super) fn resumed_sessions(state_dir: &Path, floor: &str, now: SystemTime) -> Resumed {
    let cutoff = now.checked_sub(RECENT).unwrap_or(SystemTime::UNIX_EPOCH);
    let mut out = Resumed::default();
    for dir in stamp_dirs(state_dir) {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => {
                out.unread.push((dir, StampError::Io(error)));
                continue;
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    out.unread.push((dir.clone(), StampError::Io(error)));
                    continue;
                }
            };
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if name.starts_with('.') || name.ends_with(".lock") {
                continue;
            }
            let path = entry.path();
            let meta = match entry.metadata() {
                Ok(meta) => meta,
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => {
                    out.unread.push((path, StampError::Io(error)));
                    continue;
                }
            };
            if !meta.is_file() {
                continue;
            }
            match meta.modified() {
                Ok(modified) if modified >= cutoff => {}
                Ok(_) => continue,
                Err(error) => {
                    out.unread.push((path, StampError::Io(error)));
                    continue;
                }
            }
            let first_at = match read(&path) {
                Ok(Some(first_at)) => first_at,
                Ok(None) => continue,
                Err(error) => {
                    out.unread.push((path, error));
                    continue;
                }
            };
            let bound = if first_at.as_str() < floor {
                floor.to_string()
            } else {
                first_at
            };
            out.bounds
                .entry(name)
                .and_modify(|kept| {
                    if bound < *kept {
                        kept.clone_from(&bound);
                    }
                })
                .or_insert(bound);
        }
    }
    out
}

/// A stamp's `first_at` as a ledger bound; `None` when the file went away
/// between the listing and the read.
fn read(path: &Path) -> Result<Option<String>, StampError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(StampError::Io(error)),
    };
    let stamp: Stamp = serde_json::from_str(&text).map_err(StampError::Json)?;
    chrono::DateTime::from_timestamp(stamp.first_at, 0)
        .map(|at| Some(at.format("%Y-%m-%dT%H:%M:%S").to_string()))
        .ok_or(StampError::Time(stamp.first_at))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TODAY: &str = "2026-12-09T00:00:00";
    /// 2026-12-09T08:00:00Z.
    const EIGHT: i64 = 1_796_803_200;

    fn scratch(tag: &str) -> greenlift_core::test_support::TempDir {
        greenlift_core::test_support::short_temp_dir(tag)
    }

    fn stamp(first_at: i64) -> String {
        serde_json::to_string(&Stamp {
            first_at,
            last_at: first_at,
            count: 1,
            gave_up_at: None,
        })
        .expect("stamp json")
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        std::fs::write(path, text).expect("write");
    }

    #[test]
    fn the_eight_constant_is_eight_utc() {
        let at = chrono::DateTime::from_timestamp(EIGHT, 0).expect("time");
        assert_eq!(
            at.format("%Y-%m-%dT%H:%M:%S").to_string(),
            "2026-12-09T08:00:00"
        );
    }

    #[test]
    fn lists_root_and_driver_stamps_from_their_first_resume() {
        let state = scratch("both");
        let [driver, root] = stamp_dirs(&state);
        write(&driver.join("d-1"), &stamp(EIGHT));
        write(&root.join("r-1"), &stamp(EIGHT + 90));
        // Yesterday's first resume clamps to today 00:00.
        write(&root.join("r-2"), &stamp(EIGHT - 10 * 3600));
        // Skipped silently: a lock, a staging file, an orphaned one.
        write(&root.join("r-1.lock"), "");
        write(&root.join(".r-1.123.tmp"), "{");
        write(&driver.join(".d-9.77.tmp"), &stamp(EIGHT));
        let got = resumed_sessions(&state, TODAY, SystemTime::now());
        let want: BTreeMap<String, String> = [
            ("d-1", "2026-12-09T08:00:00"),
            ("r-1", "2026-12-09T08:01:30"),
            ("r-2", "2026-12-09T00:00:00"),
        ]
        .into_iter()
        .map(|(session, since)| (session.to_string(), since.to_string()))
        .collect();
        assert_eq!(got.bounds, want);
        assert!(got.unread.is_empty(), "{:?}", got.unread);
    }

    #[test]
    fn a_broken_stamp_is_one_line_and_no_session() {
        let state = scratch("broken");
        let [driver, root] = stamp_dirs(&state);
        write(&driver.join("d-bad"), "not json");
        write(&root.join("r-bad-time"), &stamp(i64::MAX));
        write(&root.join("r-ok"), &stamp(EIGHT));
        let got = resumed_sessions(&state, TODAY, SystemTime::now());
        assert_eq!(got.bounds.keys().collect::<Vec<_>>(), ["r-ok"]);
        assert_eq!(got.unread.len(), 2, "{:?}", got.unread);
        let mut kinds: Vec<&str> = got
            .unread
            .iter()
            .map(|(_, error)| match error {
                StampError::Json(_) => "json",
                StampError::Time(_) => "time",
                StampError::Io(_) => "io",
            })
            .collect();
        kinds.sort_unstable();
        assert_eq!(kinds, ["json", "time"]);
        let (path, error) = &got.unread[0];
        let line = Resumed::line(path, error);
        assert!(line.starts_with("greenlift: resume stamp "), "{line}");
        assert!(
            line.ends_with("; skipped, today's spend is a lower bound"),
            "{line}"
        );
    }

    #[test]
    fn missing_directories_are_no_sessions_and_silent() {
        let state = scratch("missing");
        let got = resumed_sessions(&state, TODAY, SystemTime::now());
        assert!(got.bounds.is_empty());
        assert!(got.unread.is_empty(), "{:?}", got.unread);
    }

    #[test]
    fn a_stamp_directory_that_cannot_be_listed_is_unread_not_empty() {
        let state = scratch("unlisted");
        let [driver, root] = stamp_dirs(&state);
        write(&driver.join("d-1"), &stamp(EIGHT));
        // A file where the roots' directory belongs: listing it fails.
        write(&root, "not a directory");
        let got = resumed_sessions(&state, TODAY, SystemTime::now());
        assert_eq!(got.bounds.keys().collect::<Vec<_>>(), ["d-1"]);
        assert_eq!(got.unread.len(), 1, "{:?}", got.unread);
        assert_eq!(got.unread[0].0, root);
        assert!(matches!(got.unread[0].1, StampError::Io(_)));
    }

    #[test]
    fn a_stamp_older_than_two_days_is_left_out() {
        let state = scratch("old");
        let [driver, _] = stamp_dirs(&state);
        write(&driver.join("d-old"), &stamp(EIGHT));
        let later = SystemTime::now() + RECENT + Duration::from_secs(60);
        assert!(resumed_sessions(&state, TODAY, later).bounds.is_empty());
    }

    #[test]
    fn a_session_in_both_directories_keeps_the_earlier_bound() {
        let state = scratch("twice");
        let [driver, root] = stamp_dirs(&state);
        write(&driver.join("s"), &stamp(EIGHT + 600));
        write(&root.join("s"), &stamp(EIGHT));
        let got = resumed_sessions(&state, TODAY, SystemTime::now());
        assert_eq!(got.bounds["s"], "2026-12-09T08:00:00");
    }
}
