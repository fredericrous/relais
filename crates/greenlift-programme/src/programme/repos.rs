//! The repositories greenlift may need (t71): which are on disk, which were
//! removed to make room, and how to bring one back.
//!
//! `<state>/orchestrator/repos.json` holds one entry per main checkout with
//! an origin, keyed by its absolute path. A removed checkout keeps its entry,
//! so its programmes are still watched and a ticket that names it gets it
//! cloned back at the same path, where its claims and launches still key.
//! [`clone`] clones and recovers; `reclaim::repository` removes.

use std::collections::BTreeMap;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::NaiveDate;
use greenlift_core::procs::LockFile;
use serde::{Deserialize, Serialize};

use super::par::par_map_wide;
use super::reap::{git, Runner};

pub mod clone;

/// The list's format version.
const VERSION: u32 = 1;
/// A clone under way: never a checkout.
pub const CLONING: &str = ".greenlift-cloning-";
/// A removal under way: never a checkout.
pub const REMOVING: &str = ".greenlift-removing-";
/// The rest of a deletion that failed: only ever deleted.
pub const LEFTOVER: &str = ".greenlift-leftover-";
/// The wait before a failed clone is tried again, doubled per failure.
const RETRY_FIRST_SECS: i64 = 10 * 60;
const RETRY_MOST_SECS: i64 = 6 * 60 * 60;
/// A failure that lasts this long is paged, once.
const PAGE_AFTER_SECS: i64 = 60 * 60;
/// How long a writer waits for the list's lock.
const LOCK_TRIES: u32 = 80;
const LOCK_PAUSE: Duration = Duration::from_millis(25);
/// The failed try at which a wait is said, 250 ms in: a momentary collision
/// says nothing.
const LOCK_SAY_AT: u32 = 11;
const PROBE_WALL: Duration = Duration::from_secs(20);

/// Whether a directory name under the root is one of greenlift's own temporary
/// copies, which hold a `.git` and are no checkout.
pub fn is_temporary(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy();
    [CLONING, REMOVING, LEFTOVER]
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

/// What is kept of a checkout that was removed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Removed {
    /// Unix seconds.
    pub at: i64,
    /// The commit of origin's default branch at the removal.
    pub head: String,
    /// The programmes it holds, whatever their status: it is watched when
    /// there is one.
    #[serde(default)]
    pub programmes: Vec<String>,
    /// The next day an open ticket comes due or a pause ends.
    #[serde(default)]
    pub wake: Option<NaiveDate>,
    /// Whether one of them was driven (approved or standing).
    #[serde(default)]
    pub driven: bool,
    /// Unix seconds of the last question to origin about its head.
    #[serde(default)]
    pub asked: i64,
    /// The checkout's size, without what an install puts back.
    #[serde(default)]
    pub bytes: Option<u64>,
    /// The local git config a fresh clone lacks, in file order.
    #[serde(default)]
    pub config: Vec<(String, String)>,
    /// The bundle that holds `refs/greenlift/*`, when there were any.
    #[serde(default)]
    pub bundle: Option<PathBuf>,
    /// The copy of `.greenlift/`, its task contracts, when it had one.
    #[serde(default)]
    pub tasks: Option<PathBuf>,
}

impl Removed {
    /// Whether the day it waits for has come.
    pub fn wakes(&self, today: NaiveDate) -> bool {
        self.wake.is_some_and(|day| day <= today)
    }
}

/// What failed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tried {
    #[default]
    Clone,
    /// Asking origin whether it moved; an answer ends the row.
    Question,
}

/// A clone, or a question to origin, that keeps failing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    /// Unix seconds of the first failure of the row, and of the last.
    pub since: i64,
    pub last: i64,
    pub count: u32,
    #[serde(default)]
    pub tried: Tried,
    pub why: String,
    /// The event was appended.
    #[serde(default)]
    pub paged: bool,
}

impl Failure {
    /// The time before which nothing is tried again.
    pub fn retry_at(&self) -> i64 {
        let doublings = self.count.saturating_sub(1).min(16);
        let wait = RETRY_FIRST_SECS
            .saturating_mul(1_i64 << doublings)
            .min(RETRY_MOST_SECS);
        self.last.saturating_add(wait)
    }

    pub fn waits(&self, now: i64) -> bool {
        now < self.retry_at()
    }

    /// Whether the failure has lasted long enough for its one page.
    pub fn page_due(&self, now: i64) -> bool {
        !self.paged && now.saturating_sub(self.since) >= PAGE_AFTER_SECS
    }
}

/// One repository of the list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub origin: String,
    /// `None` while the checkout is on disk.
    #[serde(default)]
    pub removed: Option<Removed>,
    #[serde(default)]
    pub failure: Option<Failure>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Document {
    version: u32,
    #[serde(default)]
    repos: BTreeMap<PathBuf, Entry>,
}

/// A repository that is on the list and not on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Absent {
    pub path: PathBuf,
    pub name: String,
    pub origin: String,
    pub removed: Removed,
    pub failure: Option<Failure>,
}

/// The command that brings the checkout at `path` back, from any directory.
pub fn clone_command(path: &Path) -> String {
    let quoted = |text: Option<&std::ffi::OsStr>| {
        super::merge_driver::shell_quote(&text.unwrap_or_default().to_string_lossy())
    };
    format!(
        "greenlift programme repos clone {} --root {}",
        quoted(path.file_name()),
        quoted(path.parent().map(Path::as_os_str))
    )
}

/// What a [`Repos::refresh`] did with the list.
#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listing {
    /// The list says what was read.
    Written,
    /// A deferred signal came: the list is as it was.
    Interrupted,
}

/// The list as one state directory holds it.
#[derive(Debug, Clone)]
pub struct Repos {
    dir: PathBuf,
}

impl Repos {
    pub fn in_state_dir(state_dir: &Path) -> Self {
        Self {
            dir: super::orchestrator::dir(state_dir),
        }
    }

    fn file(&self) -> PathBuf {
        self.dir.join("repos.json")
    }

    /// Where the bundles of removed repositories are kept.
    pub fn bundles(&self) -> PathBuf {
        self.dir.join("repo-bundles")
    }

    /// Every entry; a missing file is an empty list, any other trouble an
    /// error: a list that cannot be trusted removes and clones nothing.
    pub fn read(&self) -> io::Result<BTreeMap<PathBuf, Entry>> {
        let path = self.file();
        let named = |why: String| io::Error::other(format!("{}: {why}", path.display()));
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
            Err(error) => return Err(named(error.to_string())),
        };
        let document: Document =
            serde_json::from_str(&text).map_err(|error| named(error.to_string()))?;
        if document.version > VERSION {
            return Err(named(format!(
                "format {} is newer than {VERSION}",
                document.version
            )));
        }
        Ok(document.repos)
    }

    /// Reads, edits and writes the list under its lock. A list that cannot
    /// be read is left as it is.
    pub fn update<T>(
        &self,
        edit: impl FnOnce(&mut BTreeMap<PathBuf, Entry>) -> T,
    ) -> io::Result<T> {
        std::fs::create_dir_all(&self.dir)?;
        let lock_path = self.dir.join("repos.lock");
        let mut lock = None;
        for tried in 1..=LOCK_TRIES {
            lock = LockFile::try_acquire_private(&lock_path)?;
            if lock.is_some() {
                break;
            }
            if tried == LOCK_SAY_AT {
                // Not `eprintln!`: it panics when stderr is closed, and a
                // removal waits here too.
                let line = format!(
                    "greenlift: the list of repositories is in use; waiting up to {} s",
                    (LOCK_PAUSE * LOCK_TRIES).as_secs()
                );
                let _ = writeln!(io::stderr(), "{line}"); // stderr closed: nobody to tell
            }
            std::thread::sleep(LOCK_PAUSE);
        }
        let Some(_lock) = lock else {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                format!("{} stayed held", lock_path.display()),
            ));
        };
        let before = self.read()?;
        let mut repos = before.clone();
        let answer = edit(&mut repos);
        if repos != before {
            let text = serde_json::to_string_pretty(&Document {
                version: VERSION,
                repos,
            })
            .map_err(io::Error::other)?;
            greenlift_core::fsutil::write_atomic_with_mode(
                &self.file(),
                &format!("{text}\n"),
                Some(0o600),
            )?;
        }
        Ok(answer)
    }

    /// The removed repositories directly under `root` whose path is free. A
    /// path that holds something again is not absent.
    pub fn absent(&self, root: &Path) -> io::Result<Vec<Absent>> {
        let root = super::reap::canonical(root);
        Ok(self
            .read()?
            .into_iter()
            .filter(|(path, _)| path.parent() == Some(root.as_path()))
            .filter(|(path, _)| std::fs::symlink_metadata(path).is_err())
            .filter_map(|(path, entry)| {
                let name = path.file_name()?.to_str()?.to_string();
                Some(Absent {
                    name,
                    origin: entry.origin,
                    removed: entry.removed?,
                    failure: entry.failure,
                    path,
                })
            })
            .collect())
    }

    /// Takes the lock of the repository at `path` without waiting: `None`
    /// while a removal, a clone or a launch holds it.
    pub fn hold(&self, path: &Path) -> io::Result<Option<Held>> {
        std::fs::create_dir_all(&self.dir)?;
        let key = super::claim::repo_key(path);
        let lock = LockFile::try_acquire_private(&self.dir.join(format!("repo-{key}.lock")))?;
        Ok(lock.map(|lock| Held {
            _lock: lock,
            path: path.to_path_buf(),
        }))
    }

    /// Holds the lock every clone on this machine takes.
    fn hold_clones(&self) -> io::Result<Option<LockFile>> {
        LockFile::try_acquire_private(&self.dir.join("clone.lock"))
    }

    /// Records one more failure of the repository at `path`. `Some` when it
    /// is time for its one page: the caller appends it, then says
    /// [`Repos::paged`]. Until it did, the next failure answers it again.
    pub fn failed(
        &self,
        path: &Path,
        (tried, why): (Tried, &str),
        now: i64,
    ) -> io::Result<Option<Failure>> {
        self.update(|repos| {
            let entry = repos.get_mut(path)?;
            let mut failure = entry.failure.take().unwrap_or(Failure {
                since: now,
                last: now,
                count: 0,
                tried,
                why: String::new(),
                paged: false,
            });
            failure.last = now;
            failure.count = failure.count.saturating_add(1);
            // A failed clone keeps its wait until a clone works: an origin
            // that answers does not end it.
            failure.tried = match failure.tried {
                Tried::Clone => Tried::Clone,
                Tried::Question => tried,
            };
            failure.why = why.to_string();
            let due = failure.page_due(now);
            entry.failure = Some(failure.clone());
            due.then_some(failure)
        })
    }

    /// The page of the failure at `path` is written.
    pub fn paged(&self, path: &Path) -> io::Result<()> {
        self.update(|repos| {
            if let Some(failure) = repos.get_mut(path).and_then(|entry| entry.failure.as_mut()) {
                failure.paged = true;
            }
        })
    }

    /// Lists the main checkouts among `present` that have an origin, each as
    /// on disk, with `origin` the url of a checkout (`None` when it cannot be
    /// read). One that came back without greenlift keeps its record of the
    /// removal, which names what was saved of it ([`clone::recover`]). A
    /// symlink is another checkout's second name and is not listed. A
    /// deferred signal pending once the origins are read ends it with
    /// [`Listing::Interrupted`]; a later one does not stop the write.
    ///
    /// Every checkout is read, up to `width` at once: fewer hung checkouts
    /// than that do not hold the others back. A drive passes its gate's origin
    /// ceiling ([`Gate::origin_limit`]), so no thread only waits for a permit.
    /// A checkout left unread keeps its entry and is asked again by the next
    /// refresh; it is answered only once fewer than `width` hung checkouts sort
    /// ahead of it, since that many spend the wall a drive's reads share.
    /// A drive reads through its gate (`load::origin_url`), so these answers
    /// are the ones its name resolution reuses.
    ///
    /// [`Gate::origin_limit`]: super::gitgate::Gate::origin_limit
    pub fn refresh(
        &self,
        origin: &(dyn Fn(&Path) -> Option<String> + Sync),
        present: &[PathBuf],
        width: usize,
    ) -> io::Result<Listing> {
        // A list that is not understood is never overwritten.
        self.read()?;
        if greenlift_core::procs::interrupt::pending().is_some() {
            return Ok(Listing::Interrupted);
        }
        let checkouts: Vec<&PathBuf> = present
            .iter()
            .filter(|path| {
                std::fs::symlink_metadata(path).is_ok_and(|meta| !meta.file_type().is_symlink())
            })
            .collect();
        let read = par_map_wide(&checkouts, width, |path| origin(path));
        // A signal ends the listing, and nothing is written: what it cut is
        // not an answer.
        if greenlift_core::procs::interrupt::pending().is_some() {
            return Ok(Listing::Interrupted);
        }
        // A checkout git cannot read keeps the entry it has.
        let found: Vec<(PathBuf, String)> = checkouts
            .into_iter()
            .zip(read)
            .filter_map(|(path, origin)| Some((super::reap::canonical(path), origin?)))
            .collect();
        self.update(|repos| {
            for (path, origin) in found {
                // Removed since it was read: the removal's entry stands.
                if std::fs::symlink_metadata(&path).is_err() {
                    continue;
                }
                let entry = repos.entry(path).or_default();
                if entry.removed.is_none() {
                    *entry = Entry {
                        origin,
                        ..Entry::default()
                    };
                }
            }
        })?;
        Ok(Listing::Written)
    }
}

/// The `origin` url git reports for the checkout at `path` itself.
pub(crate) fn origin_of(runner: &dyn Runner, path: &Path) -> Option<String> {
    git(
        runner,
        path,
        &["--git-dir=.git", "remote", "get-url", "origin"],
        PROBE_WALL,
    )
    .ok()
    .filter(|out| out.code == 0)
    .map(|out| out.stdout.trim().to_string())
    .filter(|url| !url.is_empty())
}

/// The lock on one repository, held from the check that it is there (or
/// gone) to the end of what relies on the answer.
#[derive(Debug)]
pub struct Held {
    _lock: LockFile,
    path: PathBuf,
}

impl Held {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// `<root>/<prefix><name>` beside the checkout at `path`.
pub(crate) fn beside(path: &Path, prefix: &str) -> PathBuf {
    let mut name = std::ffi::OsString::from(prefix);
    name.push(path.file_name().unwrap_or_default());
    path.with_file_name(name)
}

// Off unix no removal ever happens (free space is read through statvfs), so
// nothing is ever cloned back.
#[cfg(all(test, unix))]
pub(crate) mod tests;
