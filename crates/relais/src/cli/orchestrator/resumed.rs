//! The sessions the tick resumed (fleet-orchestrator t33): a dead driver
//! (`<state>/watch/resumed/<id>`) or a dead detached root session
//! (`<state>/watch/roots/resumed/<id>`). Each resume writes its stamp before
//! the spawn, so the stamp's `first_at` is when the tick's spend on that
//! session began; the day's measure counts the session from then.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use relais::programme::watch::resume::{self as rules, Stamp};

/// A stamp counts when it was written in the last two days, the cutoff of
/// the launch records: a session resumed before midnight still runs today.
const RECENT: Duration = Duration::from_secs(2 * 24 * 3600);

/// The resumed sessions of the last two days.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Resumed {
    /// Session id and the ledger bound it counts from:
    /// `max(<today>T00:00:00, first_at)`, as `%Y-%m-%dT%H:%M:%S` in UTC.
    pub bounds: BTreeMap<String, String>,
    /// One line per stamp that exists and could not be read; each makes the
    /// day's spend a lower bound.
    pub unread: Vec<String>,
}

/// The two stamp directories under `state_dir`.
fn stamp_dirs(state_dir: &Path) -> [PathBuf; 2] {
    let watch = rules::watch_dir(state_dir);
    [watch.join("resumed"), watch.join("roots").join("resumed")]
}

/// Lists the resumed sessions as `today` (a `%Y-%m-%d` UTC day) sees them,
/// at `now`. A missing directory, a dotfile (a stamp's staging file), a
/// lock, a name that is not UTF-8 and a stamp gone before it was read are
/// skipped silently. A session stamped in both directories keeps the
/// earlier bound.
pub(super) fn resumed_sessions(state_dir: &Path, today: &str, now: SystemTime) -> Resumed {
    let day_start = format!("{today}T00:00:00");
    let cutoff = now.checked_sub(RECENT).unwrap_or(SystemTime::UNIX_EPOCH);
    let mut out = Resumed::default();
    for dir in stamp_dirs(state_dir) {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if name.starts_with('.') || name.ends_with(".lock") {
                continue;
            }
            let path = entry.path();
            let recent = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .is_ok_and(|modified| modified >= cutoff);
            if !recent || !path.is_file() {
                continue;
            }
            let first_at = match read(&path) {
                Ok(Some(first_at)) => first_at,
                Ok(None) => continue,
                Err(error) => {
                    out.unread.push(format!(
                        "relais: resume stamp {} unread: {error}; skipped, today's spend is a lower bound",
                        path.display()
                    ));
                    continue;
                }
            };
            let bound = first_at.max(day_start.clone());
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
fn read(path: &Path) -> Result<Option<String>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    let stamp: Stamp = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    chrono::DateTime::from_timestamp(stamp.first_at, 0)
        .map(|at| Some(at.format("%Y-%m-%dT%H:%M:%S").to_string()))
        .ok_or_else(|| format!("first_at {} is not a time", stamp.first_at))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TODAY: &str = "2026-12-09";
    /// 2026-12-09T08:00:00Z.
    const EIGHT: i64 = 1_796_803_200;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "relais-t33-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        std::fs::create_dir_all(&dir).expect("scratch dir");
        dir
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
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
        assert_eq!(got.bounds, want);
        assert!(got.unread.is_empty(), "{:?}", got.unread);
        std::fs::remove_dir_all(&state).ok(); // a leftover temp dir fails nothing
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
        for line in &got.unread {
            assert!(line.starts_with("relais: resume stamp "), "{line}");
            assert!(
                line.ends_with("; skipped, today's spend is a lower bound"),
                "{line}"
            );
        }
        std::fs::remove_dir_all(&state).ok(); // a leftover temp dir fails nothing
    }

    #[test]
    fn missing_directories_are_no_sessions_and_silent() {
        let state = scratch("missing");
        assert_eq!(
            resumed_sessions(&state, TODAY, SystemTime::now()),
            Resumed::default()
        );
        std::fs::remove_dir_all(&state).ok(); // a leftover temp dir fails nothing
    }

    #[test]
    fn a_stamp_older_than_two_days_is_left_out() {
        let state = scratch("old");
        let [driver, _] = stamp_dirs(&state);
        write(&driver.join("d-old"), &stamp(EIGHT));
        let later = SystemTime::now() + RECENT + Duration::from_secs(60);
        assert!(resumed_sessions(&state, TODAY, later).bounds.is_empty());
        std::fs::remove_dir_all(&state).ok(); // a leftover temp dir fails nothing
    }

    #[test]
    fn a_session_in_both_directories_keeps_the_earlier_bound() {
        let state = scratch("twice");
        let [driver, root] = stamp_dirs(&state);
        write(&driver.join("s"), &stamp(EIGHT + 600));
        write(&root.join("s"), &stamp(EIGHT));
        let got = resumed_sessions(&state, TODAY, SystemTime::now());
        assert_eq!(got.bounds["s"], "2026-12-09T08:00:00");
        std::fs::remove_dir_all(&state).ok(); // a leftover temp dir fails nothing
    }
}
