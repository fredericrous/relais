//! The per-repository worktree budget (follow-ups f200): how many more ticket
//! worktrees one repository's disk holds above the drive's floor.
//!
//! A repository's footprint is the largest of the last [`KEEP`] measured
//! ticket worktrees, recorded in `<state>/orchestrator/footprints.json` and
//! keyed by the claim `repo_key`, so every map of the repository shares it.
//! A pass admits at most `(free - floor) / footprint - in_flight` new
//! tickets: each running session reserves a whole footprint, since it may
//! still be installing (its bytes already written are gone from `free` too,
//! so this over-counts on purpose). A held worktree is not counted: its bytes
//! are already missing from `free`. With no footprint the budget is off.
//!
//! The budget is a clamp on how many ready tickets a pass admits, applied
//! after the host figure of `greenlift programme capacity`; it is not a second
//! capacity source.

use std::collections::BTreeMap;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::disk_floor::human;
use super::launch::record;

/// The measures kept per repository; the footprint is their largest.
pub const KEEP: usize = 5;
/// The sources remembered per repository as already measured, so a session
/// is walked once whatever its size (a size of 0 is never kept as a measure).
pub const SEEN: usize = 256;
/// The store's format version.
const VERSION: u32 = 1;
/// A new measure under the footprint divided by this is seen but not kept:
/// a session that ended before its install would otherwise push the real
/// sizes out of the last [`KEEP`] and let the budget over-admit.
const OUTLIER_DIVISOR: u64 = 4;
/// The outlier floor reads only the measures of this many seconds before the
/// new one (30 days): a repository whose worktrees shrank for good sees its
/// smaller sizes kept again once the large ones are that old.
const OUTLIER_WINDOW_SECS: i64 = 30 * 24 * 3600;

/// Where a measure comes from; its text is the store's `source`, which is
/// also what makes a session measured only once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeasureSource {
    /// The worktree of a launch whose session ended.
    Session(String),
    /// A closed ticket's worktree, at its reap.
    Reap(String),
    /// A held ticket's worktree, before its dependencies were given back.
    GiveBack(String),
}

impl MeasureSource {
    /// `session:<id>`, `reap:<branch>` or `give_back:<branch>`.
    pub fn key(&self) -> String {
        match self {
            Self::Session(id) => format!("session:{id}"),
            Self::Reap(branch) => format!("reap:{branch}"),
            Self::GiveBack(branch) => format!("give_back:{branch}"),
        }
    }
}

/// One size to record: the full ticket worktree, in bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMeasure {
    pub source: MeasureSource,
    pub bytes: u64,
}

/// One measured ticket worktree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Measure {
    pub bytes: u64,
    /// Unix seconds.
    pub at: i64,
    /// What was measured: `session:<id>`, `reap:<branch>` or
    /// `give_back:<branch>`.
    pub source: String,
}

/// One repository's measures and the sources already measured.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repository {
    #[serde(default)]
    pub measures: Vec<Measure>,
    #[serde(default)]
    pub seen: Vec<String>,
}

/// `footprints.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Footprints {
    pub version: u32,
    #[serde(default)]
    pub repos: BTreeMap<String, Repository>,
}

impl Default for Footprints {
    fn default() -> Self {
        Self {
            version: VERSION,
            repos: BTreeMap::new(),
        }
    }
}

/// `<state>/orchestrator/footprints.json`.
pub fn path(state_dir: &Path) -> PathBuf {
    super::orchestrator::dir(state_dir).join("footprints.json")
}

fn lock_path(state_dir: &Path) -> PathBuf {
    super::orchestrator::dir(state_dir).join("footprints.lock")
}

/// Why `footprints.json` was not read.
#[derive(Debug)]
pub enum ReadError {
    /// It could not be read: kept as it is.
    Io(io::Error),
    /// It does not parse: `record` moves it aside before writing.
    Corrupt(String),
    /// A newer greenlift wrote it: never overwritten.
    Newer(u32),
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::Corrupt(error) => write!(f, "does not parse ({error})"),
            Self::Newer(version) => write!(f, "format {version} is newer than {VERSION}"),
        }
    }
}

impl std::error::Error for ReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Corrupt(_) | Self::Newer(_) => None,
        }
    }
}

impl Footprints {
    /// The store; a missing file is an empty one.
    pub fn read_checked(state_dir: &Path) -> Result<Self, ReadError> {
        let text = match std::fs::read_to_string(path(state_dir)) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(ReadError::Io(error)),
        };
        let store: Self =
            serde_json::from_str(&text).map_err(|error| ReadError::Corrupt(error.to_string()))?;
        if store.version > VERSION {
            return Err(ReadError::Newer(store.version));
        }
        Ok(store)
    }

    /// The store for reading the budget: one that cannot be read is empty,
    /// said on stderr. The budget is then off, and the floor still stands.
    #[deny(clippy::print_stderr)]
    pub fn read(state_dir: &Path) -> Self {
        Self::read_checked(state_dir).unwrap_or_else(|error| {
            let file = path(state_dir);
            let line = format!(
                "greenlift: {}: {error}; the worktree budget reads it as empty",
                file.display()
            );
            let _ = writeln!(io::stderr(), "{line}"); // stderr closed: nobody to tell
            Self::default()
        })
    }

    /// The repository's footprint: the largest kept measure, `None` with none.
    pub fn footprint(&self, repo_key: &str) -> Option<u64> {
        self.repos
            .get(repo_key)?
            .measures
            .iter()
            .map(|measure| measure.bytes)
            .max()
            .filter(|bytes| *bytes > 0)
    }

    /// Whether `source` was already measured for the repository.
    pub fn seen(&self, repo_key: &str, source: &str) -> bool {
        self.repos
            .get(repo_key)
            .is_some_and(|repo| repo.seen.iter().any(|seen| seen == source))
    }

    /// Adds one measure. A size of 0, or one under a quarter of the largest
    /// measure of the last 30 days, only marks `source` as seen.
    pub fn add(&mut self, repo_key: &str, source: &str, bytes: u64, at: i64) {
        let repo = self.repos.entry(repo_key.to_string()).or_default();
        let recent = repo
            .measures
            .iter()
            .filter(|measure| at.saturating_sub(measure.at) < OUTLIER_WINDOW_SECS)
            .map(|measure| measure.bytes)
            .max()
            .unwrap_or(0);
        let floor = recent / OUTLIER_DIVISOR;
        if bytes > 0 && bytes >= floor {
            repo.measures.push(Measure {
                bytes,
                at,
                source: source.to_string(),
            });
            let over = repo.measures.len().saturating_sub(KEEP);
            repo.measures.drain(..over);
        }
        if !repo.seen.iter().any(|seen| seen == source) {
            repo.seen.push(source.to_string());
            let over = repo.seen.len().saturating_sub(SEEN);
            repo.seen.drain(..over);
        }
    }
}

/// Records `measures` for `repo_key`: read, add and write atomically under
/// `footprints.lock`, so two maps' passes lose no measure. A lock still busy
/// after a short wait is an error; the measure is retried by the next pass
/// that finds it unseen. A file that does not parse is moved aside to
/// `footprints.json.corrupt` first; one a newer greenlift wrote is never
/// overwritten.
#[deny(clippy::print_stderr)]
pub fn record(
    state_dir: &Path,
    repo_key: &str,
    measures: &[NewMeasure],
    at: i64,
) -> io::Result<()> {
    if measures.is_empty() {
        return Ok(());
    }
    let dir = super::orchestrator::dir(state_dir);
    std::fs::create_dir_all(&dir)?;
    let lock_file = lock_path(state_dir);
    let mut lock = None;
    for _ in 0..40 {
        lock = greenlift_core::procs::LockFile::try_acquire_private(&lock_file)?;
        if lock.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    let Some(_lock) = lock else {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            format!("{} stayed held", lock_file.display()),
        ));
    };
    let mut store = match Footprints::read_checked(state_dir) {
        Ok(store) => store,
        Err(ReadError::Corrupt(why)) => {
            let aside = path(state_dir).with_extension("json.corrupt");
            std::fs::rename(path(state_dir), &aside)?;
            // Not `eprintln!`: it panics when stderr is closed.
            let line = format!(
                "greenlift: {} did not parse ({why}); moved to {}",
                path(state_dir).display(),
                aside.display()
            );
            let _ = writeln!(io::stderr(), "{line}"); // stderr closed: nobody to tell
            Footprints::default()
        }
        Err(error) => return Err(io::Error::other(error)),
    };
    for measure in measures {
        store.add(repo_key, &measure.source.key(), measure.bytes, at);
    }
    let text = serde_json::to_string_pretty(&store).map_err(io::Error::other)?;
    greenlift_core::fsutil::write_atomic_with_mode(
        &path(state_dir),
        &format!("{text}\n"),
        Some(0o600),
    )
}

/// How many more ticket worktrees fit above the floor: `None` when the
/// footprint is 0 (the budget is off).
pub fn allowed(free: u64, floor: u64, footprint: u64, in_flight: usize) -> Option<usize> {
    if footprint == 0 {
        return None;
    }
    let fit = free.saturating_sub(floor) / footprint;
    Some(
        usize::try_from(fit)
            .unwrap_or(usize::MAX)
            .saturating_sub(in_flight),
    )
}

/// A repository a ticket names, whose own budget gates it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    /// The checkout's directory name.
    pub name: String,
    pub repo_key: String,
}

/// Whose budget a ticket's worktree is charged to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Charge {
    /// The map's own repository.
    Own,
    /// The repositories the ticket names, the map's own not among them.
    Elsewhere(Vec<Named>),
}

impl Charge {
    /// `repos` are the checkouts a ticket writes, `None` when it writes none;
    /// `own` is the map's. `key_of` gives a checkout's claim key, `None` when
    /// its budget is off: the ticket is then charged to the map, so it is
    /// never less bounded than a ticket of the map.
    pub fn of(
        repos: Option<&[String]>,
        own: &str,
        mut key_of: impl FnMut(&str) -> Option<String>,
    ) -> Self {
        let Some(repos) =
            repos.filter(|repos| !repos.is_empty() && !repos.iter().any(|name| name == own))
        else {
            return Self::Own;
        };
        repos
            .iter()
            .map(|name| {
                key_of(name).map(|repo_key| Named {
                    name: name.clone(),
                    repo_key,
                })
            })
            .collect::<Option<Vec<_>>>()
            .map_or(Self::Own, Self::Elsewhere)
    }

    /// What a launch record keeps: empty for [`Charge::Own`].
    pub fn keys(&self) -> Vec<String> {
        match self {
            Self::Own => Vec::new(),
            Self::Elsewhere(named) => named.iter().map(|one| one.repo_key.clone()).collect(),
        }
    }
}

/// The running launches charged to the repository `repo_key`, of every map:
/// the newest record per (repository, programme, ticket) that reads
/// `Running`. A cluster launch takes no worktree here and is left out.
pub fn in_flight(launches: &Path, repo_key: &str, now: i64) -> io::Result<usize> {
    let found = record::read_all(launches)?;
    let mut newest: BTreeMap<(String, String, String), record::LaunchRecord> = BTreeMap::new();
    for one in found.records.into_iter().filter(|one| !one.cluster) {
        let key = (one.repo_key.clone(), one.slug.clone(), one.ticket.clone());
        match newest.get(&key) {
            Some(kept) if kept.launch_order() >= one.launch_order() => {}
            _ => {
                newest.insert(key, one);
            }
        }
    }
    let mut running = 0;
    for one in newest.values().filter(|one| one.is_charged_to(repo_key)) {
        let live = record::liveness(one, now, false, None);
        let result = record::read_result_file(launches, &one.session)?;
        if record::judge(one, live, result.as_deref()) == record::LaunchState::Running {
            running += 1;
        }
    }
    Ok(running)
}

/// What the budget says to one pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Budget {
    /// The repository's name, for the line.
    pub repo: String,
    pub repo_key: String,
    pub free: u64,
    pub floor: u64,
    pub footprint: u64,
    pub in_flight: usize,
    pub allowed: usize,
}

impl Budget {
    /// The budget of one pass, `None` when it is off (no footprint).
    pub fn of(
        repo: &str,
        repo_key: &str,
        free: u64,
        floor: u64,
        footprint: Option<u64>,
        in_flight: usize,
    ) -> Option<Self> {
        let footprint = footprint?;
        let allowed = allowed(free, floor, footprint, in_flight)?;
        Some(Self {
            repo: repo.to_string(),
            repo_key: repo_key.to_string(),
            free,
            floor,
            footprint,
            in_flight,
            allowed,
        })
    }

    /// The line a capped pass prints. `starting` and `ready` count the
    /// tickets charged to this repository; with `elsewhere` ready ones charged
    /// to others, the line says which it counts.
    pub fn line(&self, starting: usize, ready: usize, elsewhere: usize) -> String {
        let counted = if elsewhere > 0 {
            format!(" in {}", self.repo)
        } else {
            String::new()
        };
        format!(
            "worktree budget: {} allows {} more (free {}, floor {}, footprint {}, in flight {}); starting {starting} of {ready} ready{counted}; see 'greenlift programme reap --all --dry-run'",
            self.repo,
            self.allowed,
            human(self.free),
            human(self.floor),
            human(self.footprint),
            self.in_flight,
        )
    }

    /// The `worktree_budget` event of a capped pass.
    pub fn event(&self, slug: &str, ready: usize) -> serde_json::Value {
        serde_json::json!({
            "at": super::orchestrator::now_rfc3339(),
            "kind": "worktree_budget",
            "programme": slug,
            "repo": self.repo,
            "repo_key": self.repo_key,
            "free_bytes": self.free,
            "floor_bytes": self.floor,
            "footprint_bytes": self.footprint,
            "in_flight": self.in_flight,
            "allowed": self.allowed,
            "ready": ready,
        })
    }
}

/// Appends the `worktree_budget` event once per episode: `capped` with no
/// marker in `own_dir` appends and writes the marker; not capped drops it.
/// The event goes first, then the marker, so a crash between them repeats
/// one event and loses none.
pub fn note_episode(
    state_dir: &Path,
    own_dir: &Path,
    capped: Option<&serde_json::Value>,
) -> io::Result<bool> {
    let marker = own_dir.join("worktree_budget");
    let Some(event) = capped else {
        return match std::fs::remove_file(&marker) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(false),
        };
    };
    if marker.exists() {
        return Ok(false);
    }
    super::orchestrator::append_json(state_dir, event)?;
    std::fs::create_dir_all(own_dir)?;
    std::fs::write(&marker, "capped\n")?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1_000_000_000;
    const GIB: u64 = 1024 * 1024 * 1024;

    #[test]
    fn the_replay_of_2026_12_13_admits_none() {
        // 27 GB free over a 20 GiB floor (21.47 GB) leaves 5.5 GB: no 7 GB
        // worktree fits.
        assert_eq!(allowed(27 * GB, 20 * GIB, 7 * GB, 0), Some(0));
    }

    #[test]
    fn each_session_in_flight_reserves_a_footprint() {
        // 45 GB - 21.47 GB = 23.5 GB: 3 fit, one is in flight.
        assert_eq!(allowed(45 * GB, 20 * GIB, 7 * GB, 1), Some(2));
        assert_eq!(allowed(45 * GB, 20 * GIB, 7 * GB, 9), Some(0));
    }

    #[test]
    fn free_under_the_floor_admits_none_and_a_zero_footprint_is_off() {
        assert_eq!(allowed(5 * GB, 20 * GIB, 7 * GB, 0), Some(0));
        assert_eq!(allowed(100 * GB, 20 * GIB, 0, 0), None);
        assert_eq!(Budget::of("r", "k", 100 * GB, 20 * GIB, None, 0), None);
    }

    #[test]
    fn the_footprint_is_the_largest_of_the_last_five() {
        let mut store = Footprints::default();
        store.add("k", "session:a", 9 * GB, 1);
        for (index, bytes) in [3, 4, 5, 6, 7].into_iter().enumerate() {
            store.add("k", &format!("session:{index}"), bytes * GB, 2);
        }
        // The 9 GB measure is the sixth newest: dropped.
        assert_eq!(store.footprint("k"), Some(7 * GB));
        assert_eq!(store.footprint("other"), None);
        assert!(store.seen("k", "session:a"));
    }

    #[test]
    fn sessions_that_ended_before_their_install_never_push_the_real_size_out() {
        let mut store = Footprints::default();
        store.add("k", "session:big", 7 * GB, 1);
        for index in 0..6 {
            store.add("k", &format!("session:small{index}"), GB / 2, 2);
        }
        assert_eq!(store.footprint("k"), Some(7 * GB));
        assert!(store.seen("k", "session:small5"));
        // A quarter or more is a real size, and is kept.
        store.add("k", "reap:prog/p/t1", 2 * GB, 3);
        assert_eq!(store.repos["k"].measures.len(), 2);
        // Worktrees that shrank for good: once the large sizes are 30 days
        // old, the small ones are kept again and push them out.
        let later = 3 + OUTLIER_WINDOW_SECS;
        for index in 0..KEEP {
            store.add("k", &format!("session:slim{index}"), GB / 2, later);
        }
        assert_eq!(store.footprint("k"), Some(GB / 2));
    }

    #[test]
    fn a_zero_size_is_seen_but_never_a_measure() {
        let mut store = Footprints::default();
        store.add("k", "session:z", 0, 1);
        assert!(store.seen("k", "session:z"));
        assert_eq!(store.footprint("k"), None);
    }

    #[test]
    fn record_writes_under_its_lock_and_a_corrupt_file_reads_as_empty() {
        let dir = greenlift_core::test_support::short_temp_dir("footprints");
        let state: &Path = &dir;
        let measure = |source, bytes| NewMeasure { source, bytes };
        record(
            state,
            "k",
            &[measure(MeasureSource::Reap("prog/s/t1".into()), 7 * GB)],
            1,
        )
        .expect("record");
        record(
            state,
            "k",
            &[measure(MeasureSource::Session("s2".into()), 3 * GB)],
            2,
        )
        .expect("record");
        let store = Footprints::read(state);
        assert_eq!(store.footprint("k"), Some(7 * GB));
        assert!(store.seen("k", "session:s2"));
        std::fs::write(path(state), "{not json").expect("write");
        assert_eq!(Footprints::read(state), Footprints::default());
        // The next record moves the corrupt file aside, never loses it.
        record(
            state,
            "k",
            &[measure(MeasureSource::GiveBack("prog/s/t3".into()), GB)],
            3,
        )
        .expect("record");
        assert_eq!(
            std::fs::read_to_string(path(state).with_extension("json.corrupt")).expect("aside"),
            "{not json"
        );
        assert_eq!(Footprints::read(state).footprint("k"), Some(GB));
        // A newer format is read as empty and never overwritten.
        std::fs::write(path(state), r#"{"version":9,"repos":{}}"#).expect("write");
        assert!(matches!(
            Footprints::read_checked(state),
            Err(ReadError::Newer(9))
        ));
        assert!(record(
            state,
            "k",
            &[measure(MeasureSource::Session("s9".into()), GB)],
            4
        )
        .is_err());
        assert_eq!(
            std::fs::read_to_string(path(state)).expect("kept"),
            r#"{"version":9,"repos":{}}"#
        );
    }

    #[test]
    fn the_capped_line_names_the_numbers_and_the_next_command() {
        let budget = Budget::of("happier", "k", 27 * GB, 20 * GIB, Some(7 * GB), 0).expect("on");
        assert_eq!(
            budget.line(0, 7, 0),
            "worktree budget: happier allows 0 more (free 25.1 GiB, floor 20.0 GiB, footprint 6.5 GiB, in flight 0); starting 0 of 7 ready; see 'greenlift programme reap --all --dry-run'"
        );
    }

    #[test]
    fn an_episode_appends_once_and_its_marker_clears() {
        let dir = greenlift_core::test_support::short_temp_dir("footprints");
        let state = (*dir).join("state");
        let own = (*dir).join("own");
        let event = serde_json::json!({"kind": "worktree_budget"});
        assert!(note_episode(&state, &own, Some(&event)).expect("note"));
        assert!(!note_episode(&state, &own, Some(&event)).expect("note"));
        let events =
            std::fs::read_to_string(super::super::orchestrator::dir(&state).join("events.jsonl"))
                .expect("events");
        assert_eq!(events.lines().count(), 1);
        assert!(!note_episode(&state, &own, None).expect("clear"));
        assert!(!own.join("worktree_budget").exists());
        assert!(note_episode(&state, &own, Some(&event)).expect("note again"));
    }

    fn launch(
        slug: &str,
        ticket: &str,
        session: &str,
        pid: Option<u32>,
        at: i64,
    ) -> record::LaunchRecord {
        record::LaunchRecord {
            version: record::RECORD_VERSION,
            repo: "r".into(),
            repo_key: if slug == "elsewhere" {
                "other".into()
            } else {
                "k".into()
            },
            slug: slug.into(),
            ticket: ticket.into(),
            session: session.into(),
            driver: "d".into(),
            pid,
            started: None,
            launcher_pid: None,
            launched_at: at,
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
    fn in_flight_reads_the_newer_of_two_launches_of_one_second() {
        let dir = greenlift_core::test_support::short_temp_dir("footprints-second");
        let launches: &Path = &dir;
        let me = std::process::id();
        let now = chrono::Utc::now().timestamp();
        // The older launch holds the smaller session id, and it is over.
        let over = "0a000000-0000-4000-8000-000000000001";
        let mut older = launch("a", "t1", over, Some(me), now);
        older.launched_at_ms = Some(now * 1000 + 120);
        let running = "f3000000-0000-4000-8000-000000000002";
        let mut newer = launch("a", "t1", running, Some(me), now);
        newer.launched_at_ms = Some(now * 1000 + 870);
        for one in [&older, &newer] {
            record::write(launches, one).expect("write");
        }
        std::fs::write(
            record::result_path(launches, over),
            r#"{"type":"result","result":"HELD wait"}"#,
        )
        .expect("result");
        assert_eq!(in_flight(launches, "k", now).expect("read"), 1);
    }

    #[test]
    fn in_flight_counts_every_map_of_the_repository_and_no_other() {
        let dir = greenlift_core::test_support::short_temp_dir("footprints");
        let launches: &Path = &dir;
        let me = std::process::id();
        let now = chrono::Utc::now().timestamp();
        // Two maps of repository k with a live session each (this process's
        // pid, launched just now), one of another repository, and an older
        // launch of the same ticket that is superseded.
        let records = [
            launch(
                "a",
                "t1",
                "0a000000-0000-4000-8000-000000000001",
                Some(me),
                now,
            ),
            launch(
                "b",
                "t9",
                "0a000000-0000-4000-8000-000000000002",
                Some(me),
                now,
            ),
            launch(
                "elsewhere",
                "t1",
                "0a000000-0000-4000-8000-000000000003",
                Some(me),
                now,
            ),
            launch(
                "a",
                "t2",
                "0a000000-0000-4000-8000-000000000004",
                Some(me),
                now - 10,
            ),
            launch(
                "a",
                "t2",
                "0a000000-0000-4000-8000-000000000005",
                Some(me),
                now,
            ),
        ];
        for one in &records {
            record::write(launches, one).expect("write");
        }
        // t2's newest session has written its result: it is over.
        std::fs::write(
            record::result_path(launches, "0a000000-0000-4000-8000-000000000005"),
            r#"{"type":"result","result":"HELD wait"}"#,
        )
        .expect("result");
        assert_eq!(in_flight(launches, "k", now).expect("read"), 2);
        assert_eq!(in_flight(launches, "other", now).expect("read"), 1);
        assert_eq!(in_flight(&(*dir).join("none"), "k", now).expect("read"), 0);
        // A launch into a cluster actor takes no worktree here; `actor`
        // alone, a local `GREENLIFT_LAUNCHER`, still does.
        let mut actor = records[1].clone();
        actor.actor = true;
        record::write(launches, &actor).expect("write");
        assert_eq!(in_flight(launches, "k", now).expect("read"), 2);
        actor.cluster = true;
        record::write(launches, &actor).expect("write");
        assert_eq!(in_flight(launches, "k", now).expect("read"), 1);
    }

    #[test]
    fn a_charged_launch_counts_for_the_named_repositories_and_not_its_maps() {
        let dir = greenlift_core::test_support::short_temp_dir("footprints");
        let launches: &Path = &dir;
        let me = std::process::id();
        let now = chrono::Utc::now().timestamp();
        let mut charged = launch(
            "a",
            "t1",
            "0a000000-0000-4000-8000-0000000000c1",
            Some(me),
            now,
        );
        charged.charged = vec!["b".into()];
        record::write(launches, &charged).expect("write");
        assert_eq!(in_flight(launches, "b", now).expect("read"), 1);
        assert_eq!(in_flight(launches, "k", now).expect("read"), 0);
        // The same slug and ticket of a map of another repository is another
        // launch, and one with no `charged` counts under its own.
        let other = launch(
            "a",
            "t1",
            "0a000000-0000-4000-8000-0000000000c2",
            Some(me),
            now + 1,
        );
        let mut other = other;
        other.repo_key = "other".into();
        record::write(launches, &other).expect("write");
        assert_eq!(in_flight(launches, "b", now).expect("read"), 1);
        assert_eq!(in_flight(launches, "other", now).expect("read"), 1);
        // A newer launch of the ticket supersedes the charged one.
        let newer = launch(
            "a",
            "t1",
            "0a000000-0000-4000-8000-0000000000c3",
            Some(me),
            now + 2,
        );
        record::write(launches, &newer).expect("write");
        assert_eq!(in_flight(launches, "b", now).expect("read"), 0);
        assert_eq!(in_flight(launches, "k", now).expect("read"), 1);
    }

    #[test]
    fn a_ticket_is_charged_elsewhere_only_when_every_named_budget_is_read() {
        let key = |name: &str| (name != "off").then(|| format!("key-{name}"));
        let of = |repos: &[&str]| {
            let repos: Vec<String> = repos.iter().map(|name| name.to_string()).collect();
            Charge::of(Some(&repos), "own", key).keys()
        };
        assert_eq!(of(&["b", "c"]), ["key-b", "key-c"]);
        assert_eq!(of(&["b", "own"]), Vec::<String>::new());
        assert_eq!(of(&["b", "off"]), Vec::<String>::new());
        assert_eq!(of(&[]), Vec::<String>::new());
        assert_eq!(Charge::of(None, "own", key), Charge::Own);
    }
}
