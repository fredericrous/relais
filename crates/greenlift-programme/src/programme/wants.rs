//! Want records: how many unclaimed ready tickets a ticket map's driver is
//! waiting to start. A driver writes its map's record through `greenlift
//! programme capacity --ready <n>` and clears it at its end; a standing
//! map's driver reads the other maps' fresh records and leaves that many
//! slots free. One file per map under `<state dir>/programme-wants/`; a
//! record nobody refreshes ages out, so a dead driver blocks nothing.

use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::claim::ClaimKey;

/// A record refreshed longer ago than this no longer counts. The drive loop
/// refreshes every 2 minutes.
pub const FRESH_SECS: i64 = 300;

/// A `refreshed` further ahead of the clock than this is not believed.
const FUTURE_SKEW_SECS: i64 = 60;

/// A temporary file a writer left this long ago is swept by the next write.
const STALE_TEMPORARY_SECS: i64 = 3600;

const WANTS_DIR: &str = "programme-wants";
const RECORD_SUFFIX: &str = ".json";
#[cfg(unix)]
const DIR_MODE: u32 = 0o700;

/// The record's format. A later version must stay readable by this one:
/// a reader that cannot parse a record counts it as 1 ready until it ages.
const RECORD_VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
struct Record {
    #[serde(default = "first_version")]
    v: u32,
    slug: String,
    ready: u32,
    refreshed: i64,
}

/// What went wrong reading or writing the want records.
#[derive(Debug)]
pub struct WantError {
    pub operation: &'static str,
    pub path: PathBuf,
    pub source: std::io::Error,
}

impl fmt::Display for WantError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {}: {}",
            self.operation,
            self.path.display(),
            self.source
        )
    }
}

impl std::error::Error for WantError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

fn io_error<'a>(
    operation: &'static str,
    path: &'a Path,
) -> impl FnOnce(std::io::Error) -> WantError + 'a {
    move |source| WantError {
        operation,
        path: path.to_path_buf(),
        source,
    }
}

/// The fresh records of the other maps.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Fresh {
    /// The sum of their ready counts; a record that does not parse counts 1.
    pub ready: u32,
    /// The slug of each record (the file's stem for one that does not parse).
    pub slugs: Vec<String>,
    /// The records that did not parse, young enough to count.
    pub unreadable: Vec<PathBuf>,
}

/// The want records of one state directory.
#[derive(Debug, Clone)]
pub struct Wants {
    dir: PathBuf,
}

fn first_version() -> u32 {
    RECORD_VERSION
}

/// The record's file stem: the key's two parts joined by `.`, each byte
/// outside `[A-Za-z0-9_-]` written `%XX`, so it is one safe file name and
/// two keys never share it (`.` never survives inside a part).
fn stem(key: &ClaimKey) -> String {
    let encode = |text: &str| -> String {
        let mut out = String::with_capacity(text.len());
        for byte in text.bytes() {
            if byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_' {
                out.push(char::from(byte));
            } else {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
        out
    };
    format!("{}.{}", encode(&key.repo_key), encode(&key.slug))
}

impl Wants {
    pub fn in_state_dir(state_dir: &Path) -> Self {
        Self {
            dir: state_dir.join(WANTS_DIR),
        }
    }

    fn path(&self, key: &ClaimKey) -> PathBuf {
        self.dir.join(format!("{}{RECORD_SUFFIX}", stem(key)))
    }

    /// Record that `key`'s map has `ready` unclaimed ready tickets at `now`
    /// (Unix seconds): written beside the record and renamed into place.
    /// No fsync: after a crash a truncated record reads as unparseable and
    /// counts 1 ready until its file ages out, which fails safe.
    pub fn write(&self, key: &ClaimKey, ready: u32, now: i64) -> Result<(), WantError> {
        self.create_dir()?;
        self.sweep_stale_temporaries(now);
        let path = self.path(key);
        let temporary = self.dir.join(format!(
            ".{}{RECORD_SUFFIX}.{}.tmp",
            stem(key),
            std::process::id()
        ));
        let record = Record {
            v: RECORD_VERSION,
            slug: key.slug.clone(),
            ready,
            refreshed: now,
        };
        let text = serde_json::to_string(&record).map_err(|error| WantError {
            operation: "encoding",
            path: path.clone(),
            source: std::io::Error::other(error),
        })?;
        std::fs::write(&temporary, text).map_err(io_error("writing", &temporary))?;
        std::fs::rename(&temporary, &path).map_err(|error| {
            let _ = std::fs::remove_file(&temporary); // best effort: the rename's own error is the one reported
            io_error("renaming into", &path)(error)
        })
    }

    /// Remove the temporary files a killed writer left, once they are older
    /// than [`STALE_TEMPORARY_SECS`]. Best effort: a failure here never
    /// stops the write.
    fn sweep_stale_temporaries(&self, now: i64) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !(name.starts_with('.') && name.ends_with(".tmp")) {
                continue;
            }
            let path = entry.path();
            if !modified_within(&path, now, STALE_TEMPORARY_SECS) {
                let _ = std::fs::remove_file(&path); // best effort, as above
            }
        }
    }

    #[cfg(unix)]
    fn create_dir(&self) -> Result<(), WantError> {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(DIR_MODE)
            .create(&self.dir)
            .map_err(io_error("creating", &self.dir))
    }

    #[cfg(not(unix))]
    fn create_dir(&self) -> Result<(), WantError> {
        std::fs::create_dir_all(&self.dir).map_err(io_error("creating", &self.dir))
    }

    /// Delete `key`'s record; one that is not there is already cleared.
    pub fn clear(&self, key: &ClaimKey) -> Result<(), WantError> {
        let path = self.path(key);
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(io_error("deleting", &path)(error)),
        }
    }

    /// The records of the maps other than `except` that were refreshed
    /// within [`FRESH_SECS`] of `now`. A record that does not parse, or
    /// whose `refreshed` lies more than 60 s ahead, is judged by its file's
    /// modification time under the same window. A missing directory is empty.
    pub fn fresh(&self, except: &ClaimKey, now: i64) -> Result<Fresh, WantError> {
        self.fresh_outside(std::slice::from_ref(except), now)
    }

    /// [`Self::fresh`], leaving out every map of `except`.
    pub fn fresh_outside(&self, except: &[ClaimKey], now: i64) -> Result<Fresh, WantError> {
        let left_out: Vec<String> = except
            .iter()
            .map(|key| format!("{}{RECORD_SUFFIX}", stem(key)))
            .collect();
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Fresh::default())
            }
            Err(error) => return Err(io_error("listing", &self.dir)(error)),
        };
        let mut names = Vec::new();
        for entry in entries {
            let entry = entry.map_err(io_error("listing", &self.dir))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(RECORD_SUFFIX) && !left_out.contains(&name) && !name.starts_with('.')
            {
                names.push(name);
            }
        }
        names.sort();
        let mut found = Fresh::default();
        for name in names {
            let path = self.dir.join(&name);
            let parsed = std::fs::read_to_string(&path)
                .ok()
                .and_then(|text| serde_json::from_str::<Record>(&text).ok())
                .filter(|record| record.refreshed <= now.saturating_add(FUTURE_SKEW_SECS));
            match parsed {
                Some(record) => {
                    if now.saturating_sub(record.refreshed) <= FRESH_SECS {
                        found.ready = found.ready.saturating_add(record.ready);
                        found.slugs.push(record.slug);
                    }
                }
                None => {
                    if modified_within_window(&path, now) {
                        found.ready = found.ready.saturating_add(1);
                        found
                            .slugs
                            .push(name.trim_end_matches(RECORD_SUFFIX).to_string());
                        found.unreadable.push(path);
                    }
                }
            }
        }
        Ok(found)
    }
}

/// Whether `path` was modified within [`FRESH_SECS`] of `now`; a file whose
/// time cannot be read is not.
fn modified_within_window(path: &Path, now: i64) -> bool {
    modified_within(path, now, FRESH_SECS)
}

/// Whether `path` was modified within `window` seconds of `now`.
fn modified_within(path: &Path, now: i64, window: i64) -> bool {
    let modified = std::fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok());
    modified.is_some_and(|seconds| now.saturating_sub(seconds) <= window)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::programme::claim::now_unix;

    fn key(slug: &str) -> ClaimKey {
        ClaimKey {
            repo_key: "abc123".to_string(),
            slug: slug.to_string(),
        }
    }

    fn scratch(tag: &str) -> (greenlift_core::test_support::TempDir, Wants) {
        let dir = greenlift_core::test_support::short_temp_dir(&format!("wants-{tag}"));
        let wants = Wants::in_state_dir(&dir);
        (dir, wants)
    }

    fn plant(wants: &Wants, name: &str, text: &str) -> PathBuf {
        std::fs::create_dir_all(&wants.dir).expect("dir");
        let path = wants.dir.join(name);
        std::fs::write(&path, text).expect("plant");
        path
    }

    #[test]
    fn a_young_record_that_does_not_parse_counts_as_one_ready() {
        let (_dir, wants) = scratch("young");
        let path = plant(&wants, "r-broken.json", "{not json");
        let found = wants.fresh(&key("me"), now_unix()).expect("fresh");
        assert_eq!(found.ready, 1);
        assert_eq!(found.slugs, ["r-broken"]);
        assert_eq!(found.unreadable, [path]);
    }

    #[test]
    fn every_map_left_out_is_left_out_of_the_sum() {
        let (_dir, wants) = scratch("outside");
        let now = now_unix();
        for (slug, ready) in [("a", 1), ("b", 2), ("c", 4)] {
            wants.write(&key(slug), ready, now).expect("write");
        }
        let found = wants
            .fresh_outside(&[key("a"), key("b")], now)
            .expect("fresh");
        assert_eq!((found.ready, found.slugs), (4, vec!["c".to_string()]));
    }

    #[test]
    fn an_old_record_that_does_not_parse_is_ignored() {
        let (_dir, wants) = scratch("old");
        plant(&wants, "r-broken.json", "{not json");
        let later = now_unix() + FRESH_SECS + 60;
        assert_eq!(
            wants.fresh(&key("me"), later).expect("fresh"),
            Fresh::default()
        );
    }

    #[test]
    fn a_refresh_more_than_60_seconds_ahead_is_unparseable() {
        let (_dir, wants) = scratch("future");
        let now = now_unix();
        wants.write(&key("tickets"), 5, now + 120).expect("write");
        let found = wants.fresh(&key("me"), now).expect("fresh");
        assert_eq!(found.ready, 1, "judged by mtime, as a corrupt record");
        assert_eq!(found.unreadable.len(), 1);
    }

    #[test]
    fn four_minutes_old_is_fresh_and_six_is_not() {
        let (_dir, wants) = scratch("age");
        let now = now_unix();
        wants.write(&key("four"), 2, now - 240).expect("write");
        wants.write(&key("six"), 7, now - 360).expect("write");
        let found = wants.fresh(&key("me"), now).expect("fresh");
        assert_eq!(found.ready, 2);
        assert_eq!(found.slugs, ["four"]);
        assert!(found.unreadable.is_empty());
    }

    #[test]
    fn the_maps_own_key_is_excluded() {
        let (_dir, wants) = scratch("own");
        let now = now_unix();
        wants.write(&key("me"), 4, now).expect("write");
        wants.write(&key("other"), 1, now).expect("write");
        let found = wants.fresh(&key("me"), now).expect("fresh");
        assert_eq!(found.ready, 1);
        assert_eq!(found.slugs, ["other"]);
    }

    #[test]
    fn clearing_a_missing_record_succeeds_and_clearing_deletes() {
        let (_dir, wants) = scratch("clear");
        wants.clear(&key("none")).expect("missing is cleared");
        let now = now_unix();
        wants.write(&key("a"), 2, now).expect("write");
        wants.clear(&key("a")).expect("clear");
        assert_eq!(
            wants.fresh(&key("me"), now).expect("fresh"),
            Fresh::default()
        );
    }

    #[test]
    fn keys_that_differ_only_in_unsafe_characters_get_their_own_records() {
        assert_ne!(stem(&key("a.b")), stem(&key("a_b")));
        assert_ne!(stem(&key("a/b")), stem(&key("a%2Fb")));
        assert_eq!(stem(&key("follow-ups")), "abc123.follow-ups");
    }

    #[test]
    fn a_write_sweeps_temporaries_older_than_an_hour() {
        let (_dir, wants) = scratch("sweep");
        let stale = plant(&wants, ".r-a.json.1.tmp", "x");
        let young = plant(&wants, ".r-b.json.2.tmp", "x");
        // Both planted files are new: a write now keeps them, and a write
        // judged more than an hour later sweeps them.
        wants.write(&key("a"), 1, now_unix()).expect("write");
        assert!(young.exists() && stale.exists(), "young temporaries stay");
        wants
            .write(&key("a"), 1, now_unix() + STALE_TEMPORARY_SECS + 60)
            .expect("write");
        assert!(!stale.exists() && !young.exists(), "old temporaries go");
    }

    #[test]
    fn names_that_are_not_json_are_skipped_and_a_missing_directory_is_empty() {
        let (_dir, wants) = scratch("names");
        assert_eq!(
            wants.fresh(&key("me"), now_unix()).expect("fresh"),
            Fresh::default()
        );
        plant(&wants, "notes.txt", "x");
        plant(&wants, ".r-a.json.1.tmp", "x");
        assert_eq!(
            wants.fresh(&key("me"), now_unix()).expect("fresh"),
            Fresh::default()
        );
    }
}
