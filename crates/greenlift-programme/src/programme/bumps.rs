//! The bump queue (f205): tickets a person or an agent named to start first
//! at the next free slot. A local, per-node queue under
//! `<state dir>/programme-bumps/`, one JSON file per entry named
//! `<arrival ms, 16 digits>-<encoded ticket>.json`, so the file-name order is
//! the arrival order. The real key is the `ticket` field, never the name.
//! An entry is written whole beside its name and hard-linked into place, so
//! a signal leaves no partial entry; a repeat bump keeps the first entry's
//! place, and two bumps that race both pass the scan, so readers keep the
//! lowest name of a key. The queue writes no programme file and takes no
//! lock: each map's drive pass reads its own entries and removes them.

use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub mod idle;
pub mod waits;

const BUMPS_DIR: &str = "programme-bumps";
const SUFFIX: &str = ".json";
/// The longest encoded key kept in a file name (NAME_MAX is 255).
const NAME_KEY_MAX: usize = 200;

/// A ticket named as `<repo>:<slug>/<id>`: the repository's directory name,
/// the programme's slug and the ticket's id.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct TicketRef {
    pub repo: String,
    pub slug: String,
    pub id: String,
}

/// A ticket name that is not `<repo>:<slug>/<id>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TicketRefError {
    pub text: String,
}

impl fmt::Display for TicketRefError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}` is not <repo>:<slug>/<id>", self.text)
    }
}

impl std::error::Error for TicketRefError {}

impl TicketRef {
    pub fn parse(text: &str) -> Result<Self, TicketRefError> {
        let bad = || TicketRefError {
            text: text.to_string(),
        };
        let (repo, rest) = text.split_once(':').ok_or_else(bad)?;
        let (slug, id) = rest.split_once('/').ok_or_else(bad)?;
        let clean = |part: &str| {
            !part.is_empty() && part != "." && part != ".." && !part.contains(['/', ':', '\\'])
        };
        if clean(repo) && clean(slug) && clean(id) {
            Ok(Self {
                repo: repo.to_string(),
                slug: slug.to_string(),
                id: id.to_string(),
            })
        } else {
            Err(bad())
        }
    }

    /// The file-name part: each byte outside `[A-Za-z0-9_-]` written `%XX`,
    /// or, past [`NAME_KEY_MAX`], a 64-bit FNV-1a of the key in hex.
    fn encoded(&self) -> String {
        let text = self.to_string();
        let mut out = String::new();
        for byte in text.bytes() {
            if byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_' {
                out.push(char::from(byte));
            } else {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
        if out.len() <= NAME_KEY_MAX {
            return out;
        }
        let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
        format!("h{hash:016x}")
    }
}

impl fmt::Display for TicketRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}/{}", self.repo, self.slug, self.id)
    }
}

/// One queued bump, as journalled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub ticket: String,
    pub by: String,
    pub why: String,
    /// Unix milliseconds of the bump.
    pub at_ms: u64,
}

impl Entry {
    pub fn key(&self) -> Option<TicketRef> {
        TicketRef::parse(&self.ticket).ok()
    }
}

/// What a bump did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Added {
    New(Entry),
    /// The ticket was already queued; the older entry keeps its place.
    Already(Entry),
}

#[derive(Debug)]
pub struct BumpError {
    pub operation: &'static str,
    pub path: PathBuf,
    pub source: std::io::Error,
}

impl fmt::Display for BumpError {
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

impl std::error::Error for BumpError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

fn failed<'a>(
    operation: &'static str,
    path: &'a Path,
) -> impl FnOnce(std::io::Error) -> BumpError + 'a {
    move |source| BumpError {
        operation,
        path: path.to_path_buf(),
        source,
    }
}

/// The bump queue of one state directory.
#[derive(Debug, Clone)]
pub struct Bumps {
    dir: PathBuf,
}

impl Bumps {
    pub fn in_state_dir(state_dir: &Path) -> Self {
        Self {
            dir: state_dir.join(BUMPS_DIR),
        }
    }

    /// Every entry, oldest first, one per ticket (the lowest name of a
    /// duplicated key). Temporary and unparsable files are skipped.
    pub fn list(&self) -> Result<Vec<Entry>, BumpError> {
        Ok(self.files()?.into_iter().map(|(_, entry)| entry).collect())
    }

    /// The queued tickets of `repo`'s map `slug`, oldest first.
    pub fn for_map(&self, repo: &str, slug: &str) -> Result<Vec<TicketRef>, BumpError> {
        Ok(self
            .list()?
            .iter()
            .filter_map(Entry::key)
            .filter(|key| key.repo == repo && key.slug == slug)
            .collect())
    }

    fn parse_file(path: &Path) -> Option<Entry> {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<Entry>(&text).ok())
    }

    /// The entry files that cannot be read or parsed: skipped by every
    /// other call, listed here so a caller can say so. Temporary files are
    /// not entries and never listed.
    pub fn unreadable(&self) -> Vec<PathBuf> {
        let Ok(read) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut bad: Vec<PathBuf> = read
            .flatten()
            .map(|dir_entry| dir_entry.path())
            .filter(|path| {
                path.file_name().is_some_and(|name| {
                    let name = name.to_string_lossy();
                    !name.starts_with('.') && name.ends_with(SUFFIX)
                })
            })
            .filter(|path| Self::parse_file(path).is_none())
            .collect();
        bad.sort();
        bad
    }

    /// Entries with the file that holds each, oldest name first, duplicates
    /// of a key last-by-name removed from the answer (not from disk).
    fn files(&self) -> Result<Vec<(PathBuf, Entry)>, BumpError> {
        let read = match std::fs::read_dir(&self.dir) {
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(failed("reading", &self.dir)(error)),
        };
        let mut found = Vec::new();
        for dir_entry in read {
            let dir_entry = dir_entry.map_err(failed("reading", &self.dir))?;
            let name = dir_entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || !name.ends_with(SUFFIX) {
                continue;
            }
            let path = dir_entry.path();
            if let Some(entry) = Self::parse_file(&path) {
                found.push((name, path, entry));
            }
        }
        found.sort_by(|a, b| a.0.cmp(&b.0));
        let mut seen = std::collections::BTreeSet::new();
        Ok(found
            .into_iter()
            .filter(|(_, _, entry)| seen.insert(entry.ticket.clone()))
            .map(|(_, path, entry)| (path, entry))
            .collect())
    }

    /// Queue `ticket`, arriving at `at_ms`, or report the older entry it
    /// already has. A key too long for a file name is hashed.
    pub fn add(
        &self,
        ticket: &TicketRef,
        by: &str,
        why: &str,
        at_ms: u64,
    ) -> Result<Added, BumpError> {
        if let Some(entry) = self
            .list()?
            .into_iter()
            .find(|entry| entry.key().as_ref() == Some(ticket))
        {
            return Ok(Added::Already(entry));
        }
        self.create_dir()?;
        let entry = Entry {
            ticket: ticket.to_string(),
            by: by.to_string(),
            why: why.to_string(),
            at_ms,
        };
        let path = self.dir.join(Self::entry_name(ticket, at_ms));
        let text = serde_json::to_string(&entry).map_err(|error| BumpError {
            operation: "encoding",
            path: path.clone(),
            source: std::io::Error::other(error),
        })?;
        // Written whole beside the entry, then linked to its name (which fails
        // if it exists): a signal leaves no partial entry for a reader to see.
        let temporary = self
            .dir
            .join(format!(".{at_ms:016}.{}.tmp", std::process::id()));
        if let Err(error) = std::fs::write(&temporary, text) {
            let _ = std::fs::remove_file(&temporary); // best effort: the write's own error is the one reported
            return Err(failed("writing", &temporary)(error));
        }
        let linked = std::fs::hard_link(&temporary, &path);
        let _ = std::fs::remove_file(&temporary); // best effort: the link's own result is the one reported
        match linked {
            Ok(()) => {}
            // A bump of the same key in the same millisecond won the name.
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                if let Some(older) = self
                    .list()?
                    .into_iter()
                    .find(|other| other.key().as_ref() == Some(ticket))
                {
                    return Ok(Added::Already(older));
                }
                return Err(failed("linking", &path)(error));
            }
            Err(error) => return Err(failed("linking", &path)(error)),
        }
        Ok(Added::New(entry))
    }

    /// Remove `ticket`'s entry, duplicates included, and its wait; returns
    /// the first entry, or `None` when it was not queued.
    pub fn remove(&self, ticket: &TicketRef) -> Result<Option<Entry>, BumpError> {
        let mut removed = None;
        let read = match std::fs::read_dir(&self.dir) {
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(failed("reading", &self.dir)(error)),
        };
        let mut names: Vec<PathBuf> = Vec::new();
        for dir_entry in read {
            names.push(dir_entry.map_err(failed("reading", &self.dir))?.path());
        }
        names.sort();
        for path in names {
            let hidden = path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with('.'));
            let entry = std::fs::read_to_string(&path)
                .ok()
                .and_then(|text| serde_json::from_str::<Entry>(&text).ok());
            if let (false, Some(entry)) = (hidden, entry) {
                if entry.key().as_ref() == Some(ticket) {
                    match std::fs::remove_file(&path) {
                        Ok(()) => {
                            self.forget_idle(&path);
                            removed.get_or_insert(entry);
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                        Err(error) => return Err(failed("deleting", &path)(error)),
                    }
                }
            }
        }
        if removed.is_some() {
            waits::Waits::in_bumps_dir(&self.dir).remove(ticket);
        }
        Ok(removed)
    }

    #[cfg(unix)]
    fn create_dir(&self) -> Result<(), BumpError> {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.dir)
            .map_err(failed("creating", &self.dir))
    }

    #[cfg(not(unix))]
    fn create_dir(&self) -> Result<(), BumpError> {
        std::fs::create_dir_all(&self.dir).map_err(failed("creating", &self.dir))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("greenlift-bumps-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path); // a scratch dir that may not exist yet
        std::fs::create_dir_all(&path).expect("scratch");
        path
    }

    fn ticket(text: &str) -> TicketRef {
        TicketRef::parse(text).expect("ticket")
    }

    #[test]
    fn a_ticket_name_needs_three_clean_parts() {
        assert_eq!(ticket("homelab:happier/t111").id, "t111");
        for bad in [
            "", "a", "a:b", "a:b/", ":b/c", "a:b/c/d", "a:b:c/d", "a:b/..",
        ] {
            assert!(TicketRef::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn entries_come_back_in_arrival_order_and_a_repeat_keeps_its_place() {
        let state = scratch("order");
        let bumps = Bumps::in_state_dir(&state);
        assert!(bumps.list().expect("empty").is_empty());
        bumps
            .add(&ticket("r:p/b"), "person", "why b", 20)
            .expect("b");
        bumps
            .add(&ticket("r:p/a"), "person", "why a", 30)
            .expect("a");
        let again = bumps
            .add(&ticket("r:p/b"), "agent", "later", 21)
            .expect("again");
        assert!(
            matches!(again, Added::Already(entry) if entry.at_ms == 20 && entry.why == "why b")
        );
        let ids: Vec<String> = bumps
            .for_map("r", "p")
            .expect("map")
            .into_iter()
            .map(|key| key.id)
            .collect();
        assert_eq!(ids, ["b", "a"]);
        assert!(bumps.for_map("r", "other").expect("other").is_empty());
        assert!(bumps.for_map("x", "p").expect("repo").is_empty());
    }

    #[test]
    fn unbump_removes_one_entry_and_reports_a_missing_one() {
        let state = scratch("remove");
        let bumps = Bumps::in_state_dir(&state);
        bumps
            .add(&ticket("r:p/a"), "agent:1", "unblocks five", 5)
            .expect("a");
        let gone = bumps
            .remove(&ticket("r:p/a"))
            .expect("remove")
            .expect("queued");
        assert_eq!(
            (gone.by.as_str(), gone.why.as_str()),
            ("agent:1", "unblocks five")
        );
        assert_eq!(bumps.remove(&ticket("r:p/a")).expect("again"), None);
        assert!(bumps.list().expect("list").is_empty());
    }

    #[test]
    fn racing_bumps_leave_one_live_entry_and_unbump_clears_both_files() {
        let state = scratch("race");
        let bumps = Bumps::in_state_dir(&state);
        // What two bumps that both passed the scan leave behind.
        for (at_ms, by) in [(7_u64, "first"), (9, "second")] {
            let entry = Entry {
                ticket: "r:p/a".into(),
                by: by.into(),
                why: "w".into(),
                at_ms,
            };
            let name = format!("{at_ms:016}-{}.json", ticket("r:p/a").encoded());
            std::fs::create_dir_all(state.join(BUMPS_DIR)).expect("dir");
            std::fs::write(
                state.join(BUMPS_DIR).join(name),
                serde_json::to_string(&entry).expect("json"),
            )
            .expect("write");
        }
        let listed = bumps.list().expect("list");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].by, "first");
        bumps
            .remove(&ticket("r:p/a"))
            .expect("remove")
            .expect("queued");
        assert!(bumps.list().expect("empty").is_empty());
        assert_eq!(
            std::fs::read_dir(state.join(BUMPS_DIR))
                .expect("dir")
                .count(),
            0
        );
    }

    #[test]
    fn a_partial_or_temporary_file_is_skipped_and_a_long_key_is_hashed() {
        let state = scratch("junk");
        let bumps = Bumps::in_state_dir(&state);
        let dir = state.join(BUMPS_DIR);
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(dir.join("0000000000000001-x.json"), "{\"tick").expect("partial");
        std::fs::write(dir.join(".0000000000000002.1.tmp"), "{}").expect("tmp");
        assert!(bumps.list().expect("list").is_empty());
        let long = format!("r:{}/t1", "s.".repeat(100));
        let long = ticket(&long);
        assert!(long.encoded().len() <= NAME_KEY_MAX);
        bumps.add(&long, "person", "w", 3).expect("long");
        assert_eq!(bumps.list().expect("list")[0].ticket, long.to_string());
        let name_len = std::fs::read_dir(&dir)
            .expect("dir")
            .flatten()
            .map(|dir_entry| dir_entry.file_name().len())
            .max()
            .expect("files");
        assert!(name_len < 255);
    }
}
