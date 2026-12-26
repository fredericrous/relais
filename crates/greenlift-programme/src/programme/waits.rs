//! A ticket's `waits_on` conditions: outside releases it waits for.
//!
//! The condition, its parser, version comparison, the release-list judgement
//! and the refresh loop live here; the forge itself is a [`ReleaseSource`]
//! the caller implements. The answers are kept one file per condition in a
//! cache directory the caller names, and every standing reads that cache
//! alone. Nothing here looks a state directory up.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use greenlift_core::procs::LockFile;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const KIND: &str = "github-release:";

/// How long a met or unmet answer is served before it is read again.
const ANSWER_TTL_SECS: i64 = 3600;
/// How long an unknown answer is served.
const UNKNOWN_TTL_SECS: i64 = 600;
/// The total time one condition's pages may take.
const READ_DEADLINE: Duration = Duration::from_secs(10);
/// How long a writer waits for another to finish one condition.
const LOCK_WAIT: Duration = Duration::from_secs(5);
const LOCK_POLL: Duration = Duration::from_millis(10);

/// One entry of a ticket's `waits_on`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wait {
    GithubRelease(ReleaseCondition),
    /// An entry `check` refuses. It is kept, and never met, so a ticket with
    /// a mistyped condition does not read ready.
    Invalid {
        raw: String,
    },
}

impl Wait {
    /// The wait `raw` states, with why it was refused when it was.
    pub fn parse(raw: &str) -> (Self, Option<WaitError>) {
        match ReleaseCondition::parse(raw) {
            Ok(condition) => (Self::GithubRelease(condition), None),
            Err(error) => (
                Self::Invalid {
                    raw: raw.to_string(),
                },
                Some(error),
            ),
        }
    }

    /// The condition as the ticket wrote it.
    pub fn text(&self) -> &str {
        match self {
            Self::GithubRelease(condition) => &condition.text,
            Self::Invalid { raw } => raw,
        }
    }
}

/// `github-release:<owner>/<repo>>=<version>`: met once a stable release of
/// the repository is at least the version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseCondition {
    text: String,
    owner: String,
    repo: String,
    version: Version,
}

impl ReleaseCondition {
    pub fn parse(raw: &str) -> Result<Self, WaitError> {
        let refused = |fault| WaitError {
            raw: raw.to_string(),
            fault,
        };
        let rest = raw.strip_prefix(KIND).ok_or_else(|| refused(Fault::Kind))?;
        let (slug, version) = rest
            .split_once(">=")
            .ok_or_else(|| refused(Fault::Operator))?;
        let (owner, repo) = slug
            .split_once('/')
            .filter(|(owner, repo)| is_owner(owner) && is_repo(repo))
            .ok_or_else(|| refused(Fault::Repository))?;
        let version = Version::parse(version).ok_or_else(|| refused(Fault::Version))?;
        Ok(Self {
            text: raw.to_string(),
            owner: owner.to_string(),
            repo: repo.to_string(),
            version,
        })
    }

    /// The condition as the ticket wrote it, which is its cache identity.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }

    pub fn repo(&self) -> &str {
        &self.repo
    }
}

// Both names go into a request path, so only what GitHub allows passes.
fn is_owner(owner: &str) -> bool {
    !owner.is_empty() && owner.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn is_repo(repo: &str) -> bool {
    !matches!(repo, "" | "." | "..")
        && repo
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Why a `waits_on` entry was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitError {
    raw: String,
    fault: Fault,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    Kind,
    Operator,
    Repository,
    Version,
}

impl std::fmt::Display for WaitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let why = match self.fault {
            Fault::Kind => "unknown kind",
            Fault::Operator => "the only operator is `>=`",
            Fault::Repository => "not an `<owner>/<repo>`",
            Fault::Version => "the version is not 1 to 3 dot-separated numbers",
        };
        write!(
            f,
            "waits_on entry `{}`: {why}; use `{KIND}<owner>/<repo>>=<version>`",
            self.raw
        )
    }
}

impl std::error::Error for WaitError {}

/// A release version: up to three numbers, the missing ones zero, after an
/// optional `v`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u64; 3]);

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.strip_prefix('v').unwrap_or(text);
        let mut numbers = [0u64; 3];
        for (index, part) in text.split('.').enumerate() {
            if !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            *numbers.get_mut(index)? = part.parse().ok()?;
        }
        Some(Self(numbers))
    }
}

/// One release as the forge lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    pub draft: bool,
    pub prerelease: bool,
}

/// The highest version among the releases that count (not a draft, not a
/// prerelease, a tag that parses), with its tag.
fn highest_stable(releases: &[Release]) -> Option<(Version, &str)> {
    releases
        .iter()
        .filter(|release| !release.draft && !release.prerelease)
        .filter_map(|release| Some((Version::parse(&release.tag)?, release.tag.as_str())))
        .max()
}

/// What the forge said about one condition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Met {
        latest: String,
    },
    /// `latest` is absent when the repository has no release that counts.
    Unmet {
        latest: Option<String>,
    },
    Unknown {
        reason: String,
    },
}

/// One condition's cached answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub condition: String,
    pub answer: Answer,
    pub checked_unix: i64,
}

impl Entry {
    /// Whether the condition should be read again at `now`. A met answer
    /// never is; a time in the future is not trusted.
    fn is_stale(&self, now: i64) -> bool {
        let ttl = match self.answer {
            Answer::Met { .. } => return false,
            Answer::Unmet { .. } => ANSWER_TTL_SECS,
            Answer::Unknown { .. } => UNKNOWN_TTL_SECS,
        };
        !(0..ttl).contains(&now.saturating_sub(self.checked_unix))
    }
}

/// The cache file's form of an [`Entry`].
#[derive(Serialize, Deserialize)]
struct EntryFile {
    condition: String,
    state: StateWord,
    latest: Option<String>,
    reason: Option<String>,
    checked_unix: i64,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StateWord {
    Met,
    Unmet,
    Unknown,
}

impl From<&Entry> for EntryFile {
    fn from(entry: &Entry) -> Self {
        let (state, latest, reason) = match &entry.answer {
            Answer::Met { latest } => (StateWord::Met, Some(latest.clone()), None),
            Answer::Unmet { latest } => (StateWord::Unmet, latest.clone(), None),
            Answer::Unknown { reason } => (StateWord::Unknown, None, Some(reason.clone())),
        };
        Self {
            condition: entry.condition.clone(),
            state,
            latest,
            reason,
            checked_unix: entry.checked_unix,
        }
    }
}

impl EntryFile {
    /// `None` when the fields do not agree with the state.
    fn into_entry(self) -> Option<Entry> {
        let answer = match self.state {
            StateWord::Met => Answer::Met {
                latest: self.latest?,
            },
            StateWord::Unmet => Answer::Unmet {
                latest: self.latest,
            },
            StateWord::Unknown => Answer::Unknown {
                reason: self.reason?,
            },
        };
        Some(Entry {
            condition: self.condition,
            answer,
            checked_unix: self.checked_unix,
        })
    }
}

/// The cached answers, as read at one moment. A condition that is not here
/// has not been checked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Waits(BTreeMap<String, Entry>);

impl Waits {
    pub fn get(&self, condition: &str) -> Option<&Entry> {
        self.0.get(condition)
    }
}

impl FromIterator<Entry> for Waits {
    fn from_iter<I: IntoIterator<Item = Entry>>(entries: I) -> Self {
        Self(
            entries
                .into_iter()
                .map(|entry| (entry.condition.clone(), entry))
                .collect(),
        )
    }
}

/// Where the cache sits under a relais state directory.
pub fn cache_dir(state_dir: &Path) -> PathBuf {
    state_dir.join("programme").join("waits")
}

fn file_stem(condition: &str) -> String {
    Sha256::digest(condition.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn entry_path(dir: &Path, condition: &str) -> PathBuf {
    dir.join(format!("{}.json", file_stem(condition)))
}

fn parse_entry(text: &str) -> Option<Entry> {
    serde_json::from_str::<EntryFile>(text).ok()?.into_entry()
}

/// Every answer cached in `dir`. A missing or unreadable directory or file
/// reads as not checked, which keeps its tickets waiting.
pub fn load(dir: &Path) -> Waits {
    let Ok(files) = std::fs::read_dir(dir) else {
        return Waits::default();
    };
    files
        .filter_map(Result::ok)
        .filter_map(|file| {
            let path = file.path();
            let entry = parse_entry(&std::fs::read_to_string(&path).ok()?)?;
            (path == entry_path(dir, &entry.condition)).then_some(entry)
        })
        .collect()
}

/// Why an answer was not written to the cache.
#[derive(Debug)]
pub enum CacheError {
    Io {
        path: PathBuf,
        cause: std::io::Error,
    },
    /// Another writer held the condition's lock past the wait, or the wait
    /// was interrupted.
    Locked { path: PathBuf },
}

impl std::fmt::Display for CacheError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io { path, cause } => {
                write!(f, "cannot write the wait cache {}: {cause}", path.display())
            }
            Self::Locked { path } => {
                write!(f, "the wait cache {} stayed locked", path.display())
            }
        }
    }
}

impl std::error::Error for CacheError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { cause, .. } => Some(cause),
            Self::Locked { .. } => None,
        }
    }
}

/// Write `entry`, holding its condition's lock across the re-read and the
/// replace, and give back what the cache then holds: a met answer already
/// there is never replaced.
pub(crate) fn write(
    dir: &Path,
    entry: Entry,
    interrupted: &dyn Fn() -> bool,
) -> Result<Entry, CacheError> {
    let path = entry_path(dir, &entry.condition);
    let failed = |cause| CacheError::Io {
        path: path.clone(),
        cause,
    };
    greenlift_core::fsutil::ensure_private_dir(dir).map_err(failed)?;
    let lock_path = path.with_extension("lock");
    let deadline = Instant::now() + LOCK_WAIT;
    let _lock = loop {
        if let Some(lock) = LockFile::try_acquire_private(&lock_path).map_err(failed)? {
            break lock;
        }
        if interrupted() || Instant::now() >= deadline {
            return Err(CacheError::Locked { path });
        }
        std::thread::sleep(LOCK_POLL);
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            if let Some(held) = parse_entry(&text) {
                if matches!(held.answer, Answer::Met { .. }) {
                    return Ok(held);
                }
            }
        }
        // Missing, or not UTF-8 (unparsable, as bad JSON is): written over.
        Err(cause)
            if matches!(
                cause.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidData
            ) => {}
        Err(cause) => return Err(failed(cause)),
    }
    let text = serde_json::to_string(&EntryFile::from(&entry))
        .map_err(|cause| failed(std::io::Error::other(cause)))?;
    greenlift_core::fsutil::write_atomic(&path, &text).map_err(failed)?;
    Ok(entry)
}

/// One page of a repository's releases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub releases: Vec<Release>,
    /// Whether no page follows this one.
    pub last: bool,
}

/// Why a page could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceError(pub String);

impl std::fmt::Display for SourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SourceError {}

/// The forge, as far as waits ask it anything.
pub trait ReleaseSource {
    /// Page `page` (from 1) of the condition's repository, within `budget`.
    fn page(
        &self,
        condition: &ReleaseCondition,
        page: u32,
        budget: Duration,
    ) -> Result<Page, SourceError>;

    /// Whether the person asked to stop: the read in hand is then not
    /// cached and no further condition is read.
    fn interrupted(&self) -> bool {
        false
    }
}

/// Read pages until a release qualifies or the list ends. A read that fails
/// or runs out of time before either is unknown, never unmet.
fn read_answer(
    source: &dyn ReleaseSource,
    condition: &ReleaseCondition,
    deadline: Duration,
) -> Answer {
    let started = Instant::now();
    let mut latest: Option<(Version, String)> = None;
    for page in 1.. {
        let budget = deadline.saturating_sub(started.elapsed());
        if budget.is_zero() {
            break;
        }
        let read = match source.page(condition, page, budget) {
            Ok(read) => read,
            Err(error) => return Answer::Unknown { reason: error.0 },
        };
        if let Some((version, tag)) = highest_stable(&read.releases) {
            if version >= condition.version {
                return Answer::Met {
                    latest: tag.to_string(),
                };
            }
            if latest.as_ref().is_none_or(|(held, _)| version > *held) {
                latest = Some((version, tag.to_string()));
            }
        }
        if read.last {
            return Answer::Unmet {
                latest: latest.map(|(_, tag)| tag),
            };
        }
    }
    Answer::Unknown {
        reason: "timed out reading the releases".to_string(),
    }
}

/// Which conditions a refresh reads again. A met one is never read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    /// Those with no answer, or one older than its time to live.
    Stale,
    /// Every one that is not met.
    Unmet,
}

impl Due {
    fn selects(self, entry: Option<&Entry>, now: i64) -> bool {
        match (entry, self) {
            (None, _) => true,
            (Some(entry), Self::Stale) => entry.is_stale(now),
            (Some(entry), Self::Unmet) => !matches!(entry.answer, Answer::Met { .. }),
        }
    }
}

/// What a refresh left one condition at.
#[derive(Debug)]
pub struct Refreshed {
    /// What the cache holds, or what was read when it could not be written.
    pub entry: Entry,
    pub write_failed: Option<CacheError>,
}

/// What a refresh did.
#[derive(Debug, Default)]
pub struct Refresh {
    /// One row per distinct condition that has an answer, in the order given.
    pub rows: Vec<Refreshed>,
    pub interrupted: bool,
}

/// Read the due conditions from `source` and cache each answer as it
/// arrives, stamped `now`.
pub fn refresh<'a>(
    dir: &Path,
    conditions: impl IntoIterator<Item = &'a ReleaseCondition>,
    source: &dyn ReleaseSource,
    due: Due,
    now: i64,
) -> Refresh {
    let cached = load(dir);
    let mut seen = BTreeSet::new();
    let mut done = Refresh::default();
    for condition in conditions {
        if !seen.insert(condition.text()) {
            continue;
        }
        let held = cached.get(condition.text());
        if let Some(entry) = held.filter(|entry| !due.selects(Some(entry), now)) {
            done.rows.push(Refreshed {
                entry: entry.clone(),
                write_failed: None,
            });
            continue;
        }
        if source.interrupted() {
            done.interrupted = true;
            break;
        }
        let answer = read_answer(source, condition, READ_DEADLINE);
        if source.interrupted() && matches!(answer, Answer::Unknown { .. }) {
            done.interrupted = true;
            break;
        }
        let entry = Entry {
            condition: condition.text().to_string(),
            answer,
            checked_unix: now,
        };
        done.rows
            .push(match write(dir, entry.clone(), &|| source.interrupted()) {
                Ok(persisted) => Refreshed {
                    entry: persisted,
                    write_failed: None,
                },
                Err(error) => Refreshed {
                    entry,
                    write_failed: Some(error),
                },
            });
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const CONDITION: &str = "github-release:authelia/authelia>=v4.39.29";

    fn condition() -> ReleaseCondition {
        ReleaseCondition::parse(CONDITION).expect("parses")
    }

    fn release(tag: &str) -> Release {
        Release {
            tag: tag.to_string(),
            draft: false,
            prerelease: false,
        }
    }

    fn page(tags: &[&str], last: bool) -> Result<Page, SourceError> {
        Ok(Page {
            releases: tags.iter().map(|tag| release(tag)).collect(),
            last,
        })
    }

    /// Serves the given pages and records each page number asked.
    struct Fake {
        pages: Vec<Result<Page, SourceError>>,
        asked: RefCell<Vec<u32>>,
    }

    impl Fake {
        fn new(pages: Vec<Result<Page, SourceError>>) -> Self {
            Self {
                pages,
                asked: RefCell::default(),
            }
        }
    }

    impl ReleaseSource for Fake {
        fn page(
            &self,
            _: &ReleaseCondition,
            page: u32,
            budget: Duration,
        ) -> Result<Page, SourceError> {
            assert!(budget <= READ_DEADLINE);
            self.asked.borrow_mut().push(page);
            self.pages[usize::try_from(page - 1).expect("small")].clone()
        }
    }

    fn entry(answer: Answer, checked_unix: i64) -> Entry {
        Entry {
            condition: CONDITION.to_string(),
            answer,
            checked_unix,
        }
    }

    fn unmet() -> Answer {
        Answer::Unmet {
            latest: Some("v4.39.28".to_string()),
        }
    }

    fn met() -> Answer {
        Answer::Met {
            latest: "v4.39.29".to_string(),
        }
    }

    #[test]
    fn a_condition_is_parsed_and_malformed_ones_are_refused() {
        let parsed = condition();
        assert_eq!((parsed.owner(), parsed.repo()), ("authelia", "authelia"));
        assert_eq!(parsed.text(), CONDITION);
        for (raw, fault) in [
            ("github-pr:o/r>=1", Fault::Kind),
            ("github-release:o/r>1.0", Fault::Operator),
            ("github-release:o>=1.0", Fault::Repository),
            ("github-release:o/r/x>=1.0", Fault::Repository),
            ("github-release:o/..>=1.0", Fault::Repository),
            ("github-release:o/r>=1.2.3.4", Fault::Version),
            ("github-release:o/r>=1.0-rc1", Fault::Version),
            ("github-release:o/r>=", Fault::Version),
        ] {
            let (wait, error) = Wait::parse(raw);
            assert_eq!(wait, Wait::Invalid { raw: raw.into() }, "{raw}");
            assert_eq!(error.map(|e| e.fault), Some(fault), "{raw}");
        }
    }

    #[test]
    fn versions_compare_as_padded_numbers() {
        let version = |text| Version::parse(text).expect("parses");
        assert!(version("v4.39.29") > version("v4.39.28"));
        assert!(version("4.100") > version("4.99.9"));
        assert_eq!(version("4.39"), version("4.39.0"));
        assert_eq!(Version::parse("+1"), None);
        assert_eq!(Version::parse("1..2"), None);
    }

    #[test]
    fn drafts_prereleases_and_unparsable_tags_do_not_count() {
        let mut draft = release("v9.0.0");
        draft.draft = true;
        let mut pre = release("v8.0.0");
        pre.prerelease = true;
        let releases = [
            draft,
            pre,
            release("v7.0.0-rc1"),
            release("nightly"),
            release("v4.39.28"),
        ];
        let highest = highest_stable(&releases).map(|(_, tag)| tag);
        assert_eq!(highest, Some("v4.39.28"));
    }

    #[test]
    fn a_qualifying_release_on_page_two_is_found() {
        let source = Fake::new(vec![page(&["v4.39.28"], false), page(&["v4.39.29"], false)]);
        assert_eq!(read_answer(&source, &condition(), READ_DEADLINE), met());
        assert_eq!(*source.asked.borrow(), [1, 2]);
    }

    #[test]
    fn exhaustion_is_unmet_and_a_failure_after_a_page_is_unknown() {
        let source = Fake::new(vec![page(&["v4.39.28"], false), page(&["v4.0.0"], true)]);
        assert_eq!(read_answer(&source, &condition(), READ_DEADLINE), unmet());
        let source = Fake::new(vec![
            page(&["v4.39.28"], false),
            Err(SourceError("gh exit 1".into())),
        ]);
        assert_eq!(
            read_answer(&source, &condition(), READ_DEADLINE),
            Answer::Unknown {
                reason: "gh exit 1".into()
            }
        );
        let spent = read_answer(&Fake::new(Vec::new()), &condition(), Duration::ZERO);
        assert!(matches!(spent, Answer::Unknown { .. }));
    }

    #[test]
    fn each_answer_has_its_time_to_live() {
        let unknown = Answer::Unknown { reason: "x".into() };
        for (answer, age, stale) in [
            (met(), 1_000_000, false),
            (unmet(), 3599, false),
            (unmet(), 3600, true),
            (unknown.clone(), 599, false),
            (unknown, 600, true),
            (unmet(), -1, true),
        ] {
            let held = entry(answer.clone(), 10_000);
            assert_eq!(held.is_stale(10_000 + age), stale, "{answer:?} {age}");
        }
    }

    #[test]
    fn a_refresh_reads_due_conditions_and_never_a_met_one() {
        let scratch = greenlift_core::test_support::short_temp_dir("waits-refresh");
        let dir = cache_dir(&scratch);
        let wanted = condition();
        let source = Fake::new(vec![page(&["v4.39.28"], true)]);
        let done = refresh(&dir, [&wanted, &wanted], &source, Due::Stale, 100);
        assert_eq!(done.rows.len(), 1);
        assert_eq!(load(&dir).get(CONDITION), Some(&entry(unmet(), 100)));
        refresh(&dir, [&wanted], &source, Due::Stale, 200);
        assert_eq!(source.asked.borrow().len(), 1, "fresh");
        refresh(&dir, [&wanted], &source, Due::Unmet, 200);
        assert_eq!(source.asked.borrow().len(), 2, "forced");
        let released = Fake::new(vec![page(&["v4.39.29"], true)]);
        refresh(&dir, [&wanted], &released, Due::Stale, 4000);
        assert_eq!(load(&dir).get(CONDITION), Some(&entry(met(), 4000)));
        for due in [Due::Stale, Due::Unmet] {
            refresh(&dir, [&wanted], &source, due, 100_000);
        }
        assert_eq!(source.asked.borrow().len(), 2, "met is latched");
    }

    #[test]
    fn an_unreachable_forge_is_cached_as_unknown() {
        let scratch = greenlift_core::test_support::short_temp_dir("waits-unknown");
        let source = Fake::new(vec![Err(SourceError("offline".into()))]);
        refresh(&scratch, [&condition()], &source, Due::Stale, 5);
        let expected = entry(
            Answer::Unknown {
                reason: "offline".into(),
            },
            5,
        );
        assert_eq!(load(&scratch).get(CONDITION), Some(&expected));
    }

    /// Another writer records `met` while this source is still reading.
    struct Overtaken(PathBuf);

    impl ReleaseSource for Overtaken {
        fn page(&self, _: &ReleaseCondition, _: u32, _: Duration) -> Result<Page, SourceError> {
            write(&self.0, entry(met(), 1), &|| false).expect("writes");
            page(&["v4.39.28"], true)
        }
    }

    #[test]
    fn a_late_negative_answer_does_not_replace_met() {
        let scratch = greenlift_core::test_support::short_temp_dir("waits-race");
        let dir = scratch.to_path_buf();
        let done = refresh(&dir, [&condition()], &Overtaken(dir.clone()), Due::Stale, 2);
        assert_eq!(done.rows[0].entry, entry(met(), 1));
        assert_eq!(load(&dir).get(CONDITION), Some(&entry(met(), 1)));
    }

    #[test]
    fn a_cache_file_that_is_not_utf8_is_written_over() {
        let scratch = greenlift_core::test_support::short_temp_dir("waits-bytes");
        let dir = scratch.to_path_buf();
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(entry_path(&dir, CONDITION), [0xff, 0xfe]).expect("garbage");
        let kept = write(&dir, entry(unmet(), 3), &|| false).expect("written over");
        assert_eq!(kept, entry(unmet(), 3));
        assert_eq!(load(&dir).get(CONDITION), Some(&entry(unmet(), 3)));
    }

    struct Stopped;

    impl ReleaseSource for Stopped {
        fn page(&self, _: &ReleaseCondition, _: u32, _: Duration) -> Result<Page, SourceError> {
            Err(SourceError("killed".into()))
        }

        fn interrupted(&self) -> bool {
            true
        }
    }

    #[test]
    fn an_interrupted_refresh_caches_nothing() {
        let scratch = greenlift_core::test_support::short_temp_dir("waits-stop");
        let done = refresh(&scratch, [&condition()], &Stopped, Due::Stale, 1);
        assert!(done.interrupted && done.rows.is_empty());
        assert_eq!(load(&scratch), Waits::default());
    }
}
