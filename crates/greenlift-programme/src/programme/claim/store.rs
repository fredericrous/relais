//! The claim store: one file per claim under
//! `<state dir>/claims/<repo-key>/<slug>/<id>.toml`.
//!
//! Everything that writes goes through a [`SlugLock`]: the kernel lock on
//! `claims/<repo-key>/<slug>/.lock`, taken for up to the caller's wait, under
//! which the claims are re-read before they are written. A claim is written
//! with `fsutil::write_atomic_unsynced`, so a killed writer never leaves a
//! partial file. The write does not wait for the disk: the lock is held during
//! it, and 20 claims at once would outwait [`LOCK_WAIT`] on syncs alone. After
//! a power cut a claim may be gone, old or empty; its session died with the
//! host, and a file that does not parse holds its ticket for a minute.
//! Every create, refresh, steal, release, sweep and
//! expiry appends one line to `claims/log.jsonl`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use super::rules::{
    held, is_work_of, Claim, ClaimKey, ClaimRecord, Hold, Kind, SessionClaim, SessionClaims,
};
use greenlift_core::procs::{interrupt, LockFile};

mod slug_lock;

pub use slug_lock::*;

/// How long a writer waits for a programme's claim lock while no other
/// writer gets anything done: past it, the holder is stuck.
pub const LOCK_WAIT: Duration = Duration::from_secs(2);
/// How long a writer waits in all behind other writers that do get their
/// claims written. A busy disk makes one write take up to half a second, so
/// a queue of 20 is served in more than [`LOCK_WAIT`] with nobody stuck.
const QUEUE_WAIT: Duration = Duration::from_secs(20);
const LOCK_POLL: Duration = Duration::from_millis(10);
/// The most one look at a held lock counts toward [`LOCK_WAIT`].
const LOOK_CREDIT: Duration = Duration::from_millis(100);
/// How long one refresh or end pass waits, in total, for programme locks.
/// A lock reads as held for a moment after its holder let go when a
/// concurrent fork copied the descriptor and has not exec'd yet (see
/// [`greenlift_core::procs::LockFile`]); a lock still held after this is skipped.
/// It is the only wait a SessionStart or SessionEnd hook spends on a busy
/// lock, so it is kept well under 100 ms (checked at compile time below);
/// the pass's file writes come on top and are not bounded by it. The hook
/// itself is killed only at `install::settings::OTHER_HANDLER_TIMEOUT`.
/// The `hook::respond` tests `…_with_the_lock_held_elsewhere_…` check that
/// a busy lock costs the grace and not [`LOCK_WAIT`].
const ONCE_GRACE: Duration = Duration::from_millis(30);
const _: () = assert!(
    ONCE_GRACE.as_millis() < 100,
    "a hook's lock wait stays well under 100 ms"
);
const CLAIM_FILE_MODE: u32 = 0o600;
/// Under `claims/`: one empty-ish file per session whose end could not delete
/// its claims, named by the session id.
const ENDED_DIR: &str = "ended";

/// The current time in Unix seconds; a clock before 1970 reads as 0.
pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok())
        .unwrap_or(0) // only a clock before 1970 lands here; every claim then reads as just made
}

/// What the launch records say about the sessions of this host, as the
/// host's count takes it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostLaunches {
    /// Sessions launched into cluster actors: their claims are not this
    /// host's.
    pub in_cluster: BTreeSet<String>,
    /// Launched sessions whose process runs here now, each of which takes a
    /// place with or without a claim. A session `watch` resumed runs under a
    /// pid its record does not hold, so only its claim counts it.
    pub running: BTreeSet<String>,
}

/// What a writer that gave up on a programme's lock saw of its holders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockState {
    /// No claim was written or deleted for the whole stall.
    Stuck,
    /// Other writers were being served to the end of the wait.
    Busy,
    /// Other writers were being served when a Ctrl-C or SIGTERM ended it.
    Interrupted,
}

/// What went wrong with the claim store.
#[derive(Debug)]
pub enum ClaimError {
    /// The programme's `.lock` was not free once in `waited`.
    LockTimeout {
        path: PathBuf,
        waited: Duration,
        state: LockState,
    },
    Io {
        operation: &'static str,
        path: PathBuf,
        cause: std::io::Error,
    },
    /// A claim could not be written as TOML.
    Encode {
        path: PathBuf,
        source: toml::ser::Error,
    },
}

impl std::fmt::Display for ClaimError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LockTimeout {
                path,
                waited,
                state,
            } => write!(
                f,
                "the claim lock {} stayed held for {} s{}",
                path.display(),
                waited.as_secs(),
                match state {
                    LockState::Stuck => "",
                    LockState::Busy => " (other claims were still being written; retry)",
                    LockState::Interrupted => " (the wait was interrupted)",
                }
            ),
            Self::Io {
                operation,
                path,
                cause,
            } => write!(f, "{operation} {}: {cause}", path.display()),
            Self::Encode { path, source } => {
                write!(f, "encoding the claim {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for ClaimError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::LockTimeout { .. } => None,
            Self::Io { cause, .. } => Some(cause),
            Self::Encode { source, .. } => Some(source),
        }
    }
}

fn io_error(operation: &'static str, path: &Path) -> impl FnOnce(std::io::Error) -> ClaimError {
    let path = path.to_path_buf();
    move |cause| ClaimError::Io {
        operation,
        path,
        cause,
    }
}

/// One stderr line. Not `eprintln!`: it panics when stderr is closed.
fn say(line: std::fmt::Arguments<'_>) {
    let _ = writeln!(std::io::stderr(), "{line}"); // a wait nobody can be told of goes on
}

/// What a claim write did, as the log names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Create,
    Refresh,
    Steal,
    Release,
    Sweep,
    Expire,
    /// A hook found the programme's lock held and left the claim alone.
    Skipped,
}

impl Event {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Refresh => "refresh",
            Self::Steal => "steal",
            Self::Release => "release",
            Self::Sweep => "sweep",
            Self::Expire => "expire",
            Self::Skipped => "skipped",
        }
    }
}

/// The claims directory of one state directory.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

fn modified_unix(path: &Path) -> i64 {
    std::fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok())
        .unwrap_or(0) // an unreadable mtime reads as 1970: the file is old, so a broken claim does not hold forever
}

/// Whether a claim file is of the retired `handoff` kind: no clock holds it,
/// so it reads as 1970 and is swept as expired.
fn is_retired_handoff(text: &str) -> bool {
    // A file that is not a TOML table at all is not a retired handoff: it
    // keeps the corrupt file's grace.
    toml::from_str::<toml::Table>(text)
        .is_ok_and(|table| table.get("kind").and_then(toml::Value::as_str) == Some("handoff"))
}

fn read_record(path: &Path) -> Result<Option<ClaimRecord>, ClaimError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        // Not valid UTF-8 is a file that does not parse, not a failure of the store.
        Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
            return Ok(Some(ClaimRecord::Unparsed {
                modified_at: modified_unix(path),
            }));
        }
        Err(e) => return Err(io_error("reading the claim", path)(e)),
    };
    Ok(Some(match toml::from_str::<Claim>(&text) {
        Ok(claim) => ClaimRecord::Parsed(claim),
        Err(_) if is_retired_handoff(&text) => ClaimRecord::Unparsed { modified_at: 0 },
        Err(_) => ClaimRecord::Unparsed {
            modified_at: modified_unix(path),
        },
    }))
}

fn read_all(slug_dir: &Path) -> Result<BTreeMap<String, ClaimRecord>, ClaimError> {
    let mut records = BTreeMap::new();
    let entries = match std::fs::read_dir(slug_dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(records),
        Err(e) => return Err(io_error("listing the claims", slug_dir)(e)),
    };
    for entry in entries {
        let path = entry
            .map_err(io_error("listing the claims", slug_dir))?
            .path();
        if path.extension().is_none_or(|ext| ext != "toml") {
            continue;
        }
        let Some(id) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
            continue;
        };
        if let Some(record) = read_record(&path)? {
            records.insert(id, record);
        }
    }
    Ok(records)
}

/// How long one writer goes on asking for a programme's lock.
struct Patience {
    /// The longest wait while the claims do not change.
    stall: Duration,
    /// When the wait ends, whatever changes.
    deadline: Instant,
    /// The wait since the claims last changed, as far as it was watched.
    stalled: Duration,
    looked: Instant,
    /// When the claims were last written, as the last look found it.
    written: Option<SystemTime>,
    /// Whether another writer was served since the wait began.
    served: bool,
}

impl Patience {
    fn new(stall: Duration, total: Duration, now: Instant, written: Option<SystemTime>) -> Self {
        Self {
            stall,
            deadline: now + total,
            stalled: Duration::ZERO,
            looked: now,
            written,
            served: false,
        }
    }

    /// Busy when another writer was served less than a stall ago.
    fn state(&self) -> LockState {
        if self.served && self.stalled < self.stall {
            LockState::Busy
        } else {
            LockState::Stuck
        }
    }

    /// The time left to wait at `now`, or `None` to give up. A `written`
    /// that differs from the last one is another writer served: the lock
    /// moves on, and the stall starts again. One that cannot be read is no
    /// change. A look adds [`LOOK_CREDIT`] to
    /// the stall at most: when the host stops every process for a while, the
    /// holder had no more time to finish than this writer had to look.
    fn left(&mut self, now: Instant, written: Option<SystemTime>) -> Option<Duration> {
        let changed =
            matches!((self.written, written), (Some(before), Some(after)) if before != after);
        self.stalled = if changed {
            self.served = true;
            Duration::ZERO
        } else {
            self.stalled + (now - self.looked).min(LOOK_CREDIT)
        };
        self.written = written.or(self.written);
        self.looked = now;
        let left = self
            .stall
            .saturating_sub(self.stalled)
            .min(self.deadline.saturating_duration_since(now));
        (!left.is_zero()).then_some(left)
    }
}

/// When a claim of the programme was last written or deleted: both change
/// the directory's entries. `None` when it cannot be read.
fn last_written(slug_dir: &Path) -> Option<SystemTime> {
    std::fs::metadata(slug_dir)
        .and_then(|metadata| metadata.modified())
        .ok()
}

impl Store {
    /// The store under a state directory.
    pub fn in_state_dir(state_dir: &Path) -> Self {
        Self {
            dir: state_dir.join("claims"),
        }
    }

    /// The store under the state directory the environment names, or `None`
    /// when no state directory can be found.
    pub fn from_environment() -> Option<Self> {
        greenlift_core::paths::state_dir()
            .ok() // no home directory: no claims can have been written, so none are read
            .map(|state| Self::in_state_dir(&state))
    }

    fn slug_dir(&self, key: &ClaimKey) -> PathBuf {
        self.dir.join(&key.repo_key).join(&key.slug)
    }

    /// The directory holding a programme's claims, for tests that break it.
    #[cfg(test)]
    pub(crate) fn claims_dir_for_test(&self, key: &ClaimKey) -> PathBuf {
        self.slug_dir(key)
    }

    /// The ids a programme's claims hold at `now`, read without the lock:
    /// every claim is written whole, so a read sees one claim or the other.
    pub fn held_ids(&self, key: &ClaimKey, now: i64) -> Result<BTreeSet<String>, ClaimError> {
        Ok(read_all(&self.slug_dir(key))?
            .into_iter()
            .filter(|(_, record)| held(record, now))
            .map(|(id, _)| id)
            .collect())
    }

    /// The claims of a programme that hold their tickets at `now`, by ticket
    /// id, read without the lock.
    pub fn holds(&self, key: &ClaimKey, now: i64) -> Result<BTreeMap<String, Hold>, ClaimError> {
        Ok(read_all(&self.slug_dir(key))?
            .into_iter()
            .filter(|(_, record)| held(record, now))
            .map(|(id, record)| (id, record.hold()))
            .collect())
    }

    /// The sessions at work on the host: the claims that hold their ticket
    /// at `now`, over every programme, without the lock. A parsed claim of a
    /// session with an `ended/` tombstone is left out; a claim file that
    /// does not parse counts while [`held`] says so. A directory that cannot
    /// be read is an error, never a count of 0.
    /// A claim of a session in `launches.in_cluster` is not one of this
    /// host's, and each session of `launches.running` that no counted claim
    /// names counts once. Read `launches` before this call, so a claim
    /// handed over in between is not counted twice.
    pub fn live_work_claims(&self, now: i64, launches: &HostLaunches) -> Result<u32, ClaimError> {
        self.count_live(now, None, launches)
    }

    /// The sessions of the claims that hold their ticket at `now`, over
    /// every programme, those of ended sessions left out.
    pub fn live_work_sessions(&self, now: i64) -> Result<BTreeSet<String>, ClaimError> {
        let ended: BTreeSet<String> = self.ended_sessions()?.into_iter().collect();
        let mut sessions = BTreeSet::new();
        for key in self.keys()? {
            for record in read_all(&self.slug_dir(&key))?.values() {
                if let ClaimRecord::Parsed(claim) = record {
                    if held(record, now) && !ended.contains(&claim.session) {
                        sessions.insert(claim.session.clone());
                    }
                }
            }
        }
        Ok(sessions)
    }

    /// [`Self::live_work_claims`] without the claim on ticket `id` of
    /// programme `key`: the sessions that stand beside one about to start on
    /// that ticket. The same id under another key counts.
    pub fn live_work_claims_without(
        &self,
        key: &ClaimKey,
        id: &str,
        now: i64,
        launches: &HostLaunches,
    ) -> Result<u32, ClaimError> {
        self.count_live(now, Some((key, id)), launches)
    }

    fn count_live(
        &self,
        now: i64,
        without: Option<(&ClaimKey, &str)>,
        launches: &HostLaunches,
    ) -> Result<u32, ClaimError> {
        let ended: BTreeSet<String> = self.ended_sessions()?.into_iter().collect();
        let mut live = 0u32;
        let mut counted = BTreeSet::new();
        for key in self.keys()? {
            for (id, record) in &read_all(&self.slug_dir(&key))? {
                if without.is_some_and(|(left, ticket)| *left == key && ticket == id) {
                    continue;
                }
                let over = matches!(
                    record,
                    ClaimRecord::Parsed(claim)
                        if ended.contains(&claim.session)
                            || launches.in_cluster.contains(&claim.session)
                );
                if held(record, now) && !over {
                    live = live.saturating_add(1);
                    if let ClaimRecord::Parsed(claim) = record {
                        counted.insert(claim.session.clone());
                    }
                }
            }
        }
        let unclaimed = launches.running.difference(&counted).count();
        Ok(live.saturating_add(u32::try_from(unclaimed).unwrap_or(u32::MAX)))
    }

    /// Every claim of a programme, without the lock.
    pub fn records(&self, key: &ClaimKey) -> Result<BTreeMap<String, ClaimRecord>, ClaimError> {
        read_all(&self.slug_dir(key))
    }

    /// Every claim `session` wrote, across all programmes, read without the
    /// lock and without sweeping or changing anything: those holding at
    /// `now`, and the kinds of those that no longer do. A `work` claim of a
    /// session that has an `ended/<session>` tombstone is ignored, as the
    /// next locked write would delete it.
    pub fn claims_of(&self, session: &str, now: i64) -> Result<SessionClaims, ClaimError> {
        let ended = self.ended_sessions()?.iter().any(|name| name == session);
        let mut found = SessionClaims::default();
        for key in self.keys()? {
            for (id, record) in read_all(&self.slug_dir(&key))? {
                let ClaimRecord::Parsed(claim) = &record else {
                    continue;
                };
                if claim.session != session || ended {
                    continue;
                }
                if held(&record, now) {
                    found.live.push(SessionClaim {
                        key: key.clone(),
                        id,
                        claim: claim.clone(),
                    });
                } else {
                    found.expired.push(claim.kind);
                }
            }
        }
        Ok(found)
    }

    /// Takes the programme's lock and applies the tombstones of ended sessions
    /// as of `now`. It retries until the claims have not changed for `stall`,
    /// or for [`QUEUE_WAIT`] in all when other writers keep being served; a
    /// wait that outlasts `stall` that way is announced once on stderr, and
    /// ends there once a deferred Ctrl-C or SIGTERM is pending. A
    /// tombstone that cannot be applied is reported on stderr and does not
    /// keep the lock from the caller.
    pub fn lock(
        &self,
        key: &ClaimKey,
        stall: Duration,
        now: i64,
    ) -> Result<SlugLock<'_>, ClaimError> {
        self.lock_within(key, stall, QUEUE_WAIT, now, || {
            interrupt::pending().is_some()
        })
    }

    /// [`Store::lock`] for a release: a pending signal does not end the wait,
    /// since the claim would stay held.
    pub fn lock_for_release(
        &self,
        key: &ClaimKey,
        stall: Duration,
        now: i64,
    ) -> Result<SlugLock<'_>, ClaimError> {
        self.lock_within(key, stall, QUEUE_WAIT, now, || false)
    }

    /// [`Store::lock`] with the wait in all given, and what ends a wait that
    /// outlasted `stall`.
    fn lock_within(
        &self,
        key: &ClaimKey,
        stall: Duration,
        total: Duration,
        now: i64,
        stopped: impl Fn() -> bool,
    ) -> Result<SlugLock<'_>, ClaimError> {
        let dir = self.slug_dir(key);
        std::fs::create_dir_all(&dir).map_err(io_error("creating", &dir))?;
        let path = dir.join(".lock");
        let started = Instant::now();
        let mut patience = Patience::new(stall, total, started, last_written(&dir));
        let mut announced = false;
        loop {
            if let Some(lock) =
                LockFile::try_acquire_private(&path).map_err(io_error("locking", &path))?
            {
                let locked = SlugLock {
                    _lock: lock,
                    store: self,
                    key: key.clone(),
                    dir,
                };
                if let Err(error) = locked.apply_tombstones(now) {
                    say(format_args!(
                        "greenlift: claims {}/{}: applying the ended sessions failed: {error}",
                        key.repo_key, key.slug
                    ));
                }
                return Ok(locked);
            }
            let written = last_written(&dir);
            let now_at = Instant::now();
            let waited = now_at - started;
            let outlasted = waited >= stall;
            let Some(left) = patience.left(now_at, written) else {
                return Err(ClaimError::LockTimeout {
                    path,
                    waited,
                    state: patience.state(),
                });
            };
            if outlasted && stopped() {
                return Err(ClaimError::LockTimeout {
                    path,
                    waited,
                    state: LockState::Interrupted,
                });
            }
            if !announced && outlasted && patience.state() == LockState::Busy {
                announced = true;
                say(format_args!(
                    "greenlift: waiting for the claim lock {}: other claims are being written",
                    path.display()
                ));
            }
            // The last sleep stops at the deadline, so `total` bounds the wait.
            std::thread::sleep(LOCK_POLL.min(left));
        }
    }

    fn log(
        &self,
        event: Event,
        key: &ClaimKey,
        id: &str,
        holder: Option<(&str, Kind)>,
        now: i64,
    ) -> Result<(), ClaimError> {
        let path = self.dir.join("log.jsonl");
        std::fs::create_dir_all(&self.dir).map_err(io_error("creating", &self.dir))?;
        let line = serde_json::json!({
            "ts": now,
            "event": event.as_str(),
            "repo_key": key.repo_key,
            "slug": key.slug,
            "id": id,
            "session": holder.map(|(session, _)| session),
            "kind": holder.map(|(_, kind)| kind.as_str()),
        });
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(io_error("opening the claims log", &path))?;
        // One write per line: appended lines from concurrent writers do not interleave.
        file.write_all(format!("{line}\n").as_bytes())
            .map_err(io_error("appending to the claims log", &path))
    }

    /// Moves every `work` claim of `session` to `now`, waiting for the
    /// programme locks no longer than [`ONCE_GRACE`] for the whole pass: one
    /// still busy is logged as `skipped` and left for the next refresh. A
    /// programme that fails is recorded in [`Pass::failures`] and the others
    /// are still refreshed.
    /// A programme whose claims of the session already carry `now` is left
    /// alone and its lock not taken: the pass that follows a claim would
    /// otherwise queue again to rewrite what that claim just wrote.
    /// The session is alive, so a tombstone left by an earlier end of the
    /// same session id is dropped.
    pub fn refresh_session_once(&self, session: &str, now: i64) -> Result<Pass, ClaimError> {
        self.forget_ended(session)?;
        self.once_per_programme(
            session,
            now,
            ONCE_GRACE,
            |record| is_work_of(record, session) && record.refreshed_at() != Some(now),
            |lock| lock.refresh_work(session, now),
        )
    }

    /// Deletes every claim of an ended session, waiting for the programme
    /// locks no longer than [`ONCE_GRACE`] for the whole pass. When a lock stayed busy, or a
    /// programme failed, the claims there stay, `ended/<session>` is written
    /// (without a lock) and the next locked write in a programme applies it.
    pub fn end_session_once(&self, session: &str, now: i64) -> Result<Pass, ClaimError> {
        self.end_session_within(session, now, ONCE_GRACE)
    }

    /// [`Store::end_session_once`] with the pass's lock wait given.
    pub(crate) fn end_session_within(
        &self,
        session: &str,
        now: i64,
        grace: Duration,
    ) -> Result<Pass, ClaimError> {
        let pass = self.once_per_programme(
            session,
            now,
            grace,
            |record| is_work_of(record, session),
            |lock| lock.remove_work(session, now),
        )?;
        if pass.skipped > 0 {
            self.mark_ended(session, now)?;
        }
        Ok(pass)
    }

    /// Runs `act` under the lock of each programme that has a claim `due`,
    /// read before the lock is asked for.
    fn once_per_programme(
        &self,
        session: &str,
        now: i64,
        grace: Duration,
        due: impl Fn(&ClaimRecord) -> bool,
        act: impl Fn(&SlugLock<'_>) -> Result<usize, ClaimError>,
    ) -> Result<Pass, ClaimError> {
        let mut pass = Pass::default();
        let deadline = Instant::now() + grace;
        for key in self.keys()? {
            let step = || -> Result<Option<usize>, ClaimError> {
                if !read_all(&self.slug_dir(&key))?.values().any(&due) {
                    return Ok(Some(0));
                }
                let wait = deadline.saturating_duration_since(Instant::now());
                match self.lock_within(&key, wait, wait, now, || false) {
                    Ok(lock) => act(&lock).map(Some),
                    Err(ClaimError::LockTimeout { .. }) => {
                        self.log(Event::Skipped, &key, "*", Some((session, Kind::Work)), now)?;
                        Ok(None)
                    }
                    Err(error) => Err(error),
                }
            };
            match step() {
                Ok(Some(done)) => pass.done += done,
                Ok(None) => pass.skipped += 1,
                Err(error) => {
                    pass.skipped += 1;
                    pass.failures.push((key, error));
                }
            }
        }
        Ok(pass)
    }

    fn has_work_claim_in(&self, key: &ClaimKey, session: &str) -> Result<bool, ClaimError> {
        Ok(read_all(&self.slug_dir(key))?
            .values()
            .any(|record| is_work_of(record, session)))
    }

    fn has_work_claim(&self, session: &str) -> Result<bool, ClaimError> {
        for key in self.keys()? {
            if self.has_work_claim_in(&key, session)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn ended_dir(&self) -> PathBuf {
        self.dir.join(ENDED_DIR)
    }

    /// Writes `ended/<session>`: this session's `work` claims are to be
    /// deleted by whichever locked write reaches their programme next.
    pub fn mark_ended(&self, session: &str, now: i64) -> Result<(), ClaimError> {
        if !is_file_name(session) {
            return Ok(());
        }
        let dir = self.ended_dir();
        std::fs::create_dir_all(&dir).map_err(io_error("creating", &dir))?;
        let path = dir.join(session);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => file
                .write_all(now.to_string().as_bytes())
                .map_err(io_error("writing the tombstone", &path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
            Err(e) => Err(io_error("creating the tombstone", &path)(e)),
        }
    }

    /// Unix seconds `ended/<session>` holds: when that session's
    /// `SessionEnd` ran with a programme lock busy. `None` when there is no
    /// tombstone (the usual case: one is deleted once applied).
    pub fn ended_at(&self, session: &str) -> Option<i64> {
        if !is_file_name(session) {
            return None;
        }
        std::fs::read_to_string(self.ended_dir().join(session))
            .ok()
            .and_then(|text| text.trim().parse().ok())
    }

    /// Deletes `ended/<session>`; there being none is not a failure.
    pub fn forget_ended(&self, session: &str) -> Result<(), ClaimError> {
        if !is_file_name(session) {
            return Ok(());
        }
        let path = self.ended_dir().join(session);
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(io_error("deleting the tombstone", &path)(e)),
        }
    }

    /// The sessions with an `ended/<session>` tombstone, by file presence
    /// (an empty or unreadable tombstone counts), as [`Store::claims_of`]
    /// reads them.
    pub fn ended_sessions(&self) -> Result<Vec<String>, ClaimError> {
        let dir = self.ended_dir();
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(io_error("listing the tombstones", &dir)(e)),
        };
        let mut sessions = Vec::new();
        for entry in entries {
            let name = entry
                .map_err(io_error("listing the tombstones", &dir))?
                .file_name()
                .to_string_lossy()
                .into_owned();
            if is_file_name(&name) {
                sessions.push(name);
            }
        }
        sessions.sort();
        Ok(sessions)
    }

    /// Every programme the store holds claims for, as `watch --all` reads
    /// them: no programme directory, no fetch.
    pub fn programmes(&self) -> Result<Vec<ClaimKey>, ClaimError> {
        self.keys()
    }

    fn keys(&self) -> Result<Vec<ClaimKey>, ClaimError> {
        let mut keys = Vec::new();
        let repos = match std::fs::read_dir(&self.dir) {
            Ok(repos) => repos,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(keys),
            Err(e) => return Err(io_error("listing", &self.dir)(e)),
        };
        for repo in repos {
            let repo = repo.map_err(io_error("listing", &self.dir))?.path();
            if !is_directory(&repo)? {
                continue;
            }
            let Some(repo_key) = repo.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                continue;
            };
            if repo_key == ENDED_DIR {
                continue;
            }
            let slugs = match std::fs::read_dir(&repo) {
                Ok(slugs) => slugs,
                // Removed since it was listed: it holds no claim.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(io_error("listing", &repo)(e)),
            };
            for slug in slugs {
                let slug = slug.map_err(io_error("listing", &repo))?.path();
                if let (true, Some(name)) = (is_directory(&slug)?, slug.file_name()) {
                    keys.push(ClaimKey {
                        repo_key: repo_key.clone(),
                        slug: name.to_string_lossy().into_owned(),
                    });
                }
            }
        }
        keys.sort_by(|a, b| (&a.repo_key, &a.slug).cmp(&(&b.repo_key, &b.slug)));
        Ok(keys)
    }
}

/// Whether `path` is a directory. One that is gone is not; one that cannot
/// be examined is an error, so its claims are never read as none.
fn is_directory(path: &Path) -> Result<bool, ClaimError> {
    match std::fs::metadata(path) {
        Ok(metadata) => Ok(metadata.is_dir()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(io_error("examining", path)(e)),
    }
}

/// Whether a session id is safe to use as one file name.
fn is_file_name(session: &str) -> bool {
    !session.is_empty()
        && session
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::programme::claim::Contest;
    use greenlift_core::test_support::short_temp_dir;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    const STALL: Duration = Duration::from_secs(2);
    const TOTAL: Duration = Duration::from_secs(20);

    fn at(secs: u64) -> Option<SystemTime> {
        Some(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
    }

    /// Looks every [`LOCK_POLL`] from `from` until `left` gives up, and
    /// returns when it did.
    fn gives_up(patience: &mut Patience, from: Instant, written: Option<SystemTime>) -> Instant {
        let mut now = from;
        while patience.left(now, written).is_some() {
            now += LOCK_POLL;
        }
        now
    }

    #[test]
    fn a_lock_whose_claims_never_change_is_given_up_after_the_stall() {
        let start = Instant::now();
        let mut patience = Patience::new(STALL, TOTAL, start, at(0));
        assert_eq!(gives_up(&mut patience, start, at(0)), start + STALL);
    }

    #[test]
    fn a_queue_that_moves_is_waited_for_past_the_stall_and_not_past_the_total() {
        let start = Instant::now();
        let mut patience = Patience::new(STALL, TOTAL, start, at(0));
        for second in 1..20 {
            let now = start + Duration::from_secs(second);
            assert!(patience.left(now, at(second)).is_some(), "at {second} s");
        }
        assert_eq!(patience.left(start + TOTAL, at(20)), None);
    }

    #[test]
    fn a_queue_that_stops_moving_is_given_up_one_stall_later() {
        let start = Instant::now();
        let mut patience = Patience::new(STALL, TOTAL, start, at(0));
        let moved = start + Duration::from_secs(1);
        assert_eq!(patience.left(moved, at(1)), Some(STALL));
        assert_eq!(gives_up(&mut patience, moved, at(1)), moved + STALL);
    }

    #[test]
    fn a_pause_of_the_whole_host_is_not_a_stuck_holder() {
        let start = Instant::now();
        let mut patience = Patience::new(STALL, TOTAL, start, at(0));
        let resumed = start + STALL * 2;
        assert_eq!(patience.left(resumed, at(0)), Some(STALL - LOOK_CREDIT));
    }

    fn key() -> ClaimKey {
        ClaimKey {
            repo_key: "k".into(),
            slug: "p".into(),
        }
    }

    /// A programme's lock, held by a thread that writes a claim every 50 ms
    /// until it is let go.
    struct BusyHolder {
        let_go: Arc<AtomicBool>,
        thread: std::thread::JoinHandle<()>,
    }

    impl BusyHolder {
        /// Returns once the first claim is written.
        fn start(store: &Store) -> Self {
            let (wrote, is_written) = std::sync::mpsc::channel();
            let let_go = Arc::new(AtomicBool::new(false));
            let (store, asked) = (store.clone(), Arc::clone(&let_go));
            let thread = std::thread::spawn(move || {
                let lock = store.lock(&key(), LOCK_WAIT, 1_000).expect("lock");
                while !asked.load(Ordering::SeqCst) {
                    lock.claim_work("t1", "holder", "/r", Contest::Refuse, 1_000)
                        .expect("claim");
                    let _ = wrote.send(()); // only the first is waited for
                    std::thread::sleep(Duration::from_millis(50));
                }
            });
            is_written.recv().expect("the holder writes");
            Self { let_go, thread }
        }

        fn stop(self) {
            self.let_go.store(true, Ordering::SeqCst);
            self.thread.join().expect("holder");
        }
    }

    fn state_of(lock_attempt: Result<SlugLock<'_>, ClaimError>) -> LockState {
        match lock_attempt {
            Err(ClaimError::LockTimeout { state, .. }) => state,
            other => panic!("not a lock timeout: {other:?}"),
        }
    }

    #[test]
    fn a_lock_whose_holder_writes_claims_is_waited_for_past_the_stall() {
        let scratch = short_temp_dir("claim-busy");
        let store = Store::in_state_dir(&scratch);
        let holder = BusyHolder::start(&store);
        std::thread::scope(|scope| {
            let waiter = scope.spawn(|| {
                let started = Instant::now();
                let taken = store.lock(&key(), STALL, 1_000);
                (taken.map(drop), started.elapsed())
            });
            std::thread::sleep(STALL * 5 / 4);
            assert!(!waiter.is_finished(), "it still waits past the stall");
            holder.stop();
            let (taken, waited) = waiter.join().expect("waiter");
            assert!(taken.is_ok(), "{:?}", taken.err());
            assert!(waited > STALL);
        });
    }

    #[test]
    fn a_release_waits_past_the_stall_for_a_busy_lock() {
        let scratch = short_temp_dir("claim-release");
        let store = Store::in_state_dir(&scratch);
        let holder = BusyHolder::start(&store);
        std::thread::scope(|scope| {
            let waiter = scope.spawn(|| store.lock_for_release(&key(), STALL, 1_000).map(drop));
            std::thread::sleep(STALL * 5 / 4);
            assert!(!waiter.is_finished(), "it still waits past the stall");
            holder.stop();
            let taken = waiter.join().expect("waiter");
            assert!(taken.is_ok(), "{:?}", taken.err());
        });
    }

    #[test]
    fn a_wait_in_all_that_ends_says_whether_claims_were_being_written() {
        let scratch = short_temp_dir("claim-total");
        let store = Store::in_state_dir(&scratch);
        let holder = BusyHolder::start(&store);
        let busy = state_of(store.lock_within(&key(), QUEUE_WAIT, STALL, 1_000, || false));
        holder.stop();
        assert_eq!(busy, LockState::Busy);

        let _silent = store.lock(&key(), LOCK_WAIT, 1_000).expect("lock");
        let total = Duration::from_millis(100);
        let stuck = state_of(store.lock_within(&key(), QUEUE_WAIT, total, 1_000, || false));
        assert_eq!(stuck, LockState::Stuck);
    }

    #[test]
    fn a_signal_ends_a_wait_for_a_busy_lock_after_the_stall() {
        let scratch = short_temp_dir("claim-signal");
        let store = Store::in_state_dir(&scratch);
        let holder = BusyHolder::start(&store);
        let started = Instant::now();
        let ended = store.lock_within(&key(), STALL, QUEUE_WAIT, 1_000, || true);
        let took = started.elapsed();
        holder.stop();
        assert!(took >= STALL, "{took:?}");
        assert_eq!(state_of(ended), LockState::Interrupted);
    }

    #[test]
    fn a_timeout_names_the_seconds_waited_and_a_busy_queue() {
        let timeout = |secs, state| {
            ClaimError::LockTimeout {
                path: "/p/.lock".into(),
                waited: Duration::from_secs(secs),
                state,
            }
            .to_string()
        };
        assert_eq!(
            timeout(2, LockState::Stuck),
            "the claim lock /p/.lock stayed held for 2 s"
        );
        assert_eq!(
            timeout(20, LockState::Busy),
            "the claim lock /p/.lock stayed held for 20 s (other claims were still being written; retry)"
        );
    }

    #[test]
    fn an_unreadable_directory_does_not_restart_the_stall() {
        let start = Instant::now();
        let mut patience = Patience::new(STALL, TOTAL, start, at(0));
        let half = start + Duration::from_secs(1);
        assert_eq!(gives_up(&mut patience, start, None), start + STALL);
        let mut patience = Patience::new(STALL, TOTAL, start, at(0));
        assert!(patience.left(half, None).is_some());
        let left = patience.left(half, at(0));
        assert_eq!(left, Some(STALL - LOOK_CREDIT), "the same time read again");
        let mut patience = Patience::new(STALL, TOTAL, start, None);
        let left = patience.left(half, at(0));
        assert_eq!(left, Some(STALL - LOOK_CREDIT), "the first time read");
        assert_eq!(patience.state(), LockState::Stuck);
    }

    #[test]
    fn a_hook_pass_waits_no_longer_for_a_queue_that_moves() {
        let start = Instant::now();
        let mut patience = Patience::new(ONCE_GRACE, ONCE_GRACE, start, at(0));
        assert_eq!(patience.left(start + ONCE_GRACE, at(1)), None);
    }

    #[test]
    fn a_hook_pass_skips_a_programme_whose_holder_keeps_writing() {
        let scratch = short_temp_dir("claim-hook");
        let store = Store::in_state_dir(&scratch);
        let holder = BusyHolder::start(&store);
        // A grace wide enough for the holder to write in it: were the pass to
        // wait for a moving queue, the holder, which stops only after it,
        // would keep it for QUEUE_WAIT.
        let started = Instant::now();
        let pass = store
            .end_session_within("holder", 1_001, STALL)
            .expect("pass");
        let took = started.elapsed();
        holder.stop();
        assert_eq!((pass.done, pass.skipped), (0, 1));
        assert!(took < QUEUE_WAIT / 2, "{took:?}");
    }
}
