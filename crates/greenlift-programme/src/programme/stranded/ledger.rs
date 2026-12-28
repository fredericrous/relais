//! `stranded.json`: what the pass remembers, per repository. It is replaced
//! atomically, and a file that cannot be read is an error, never empty.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use greenlift_core::fsutil::write_atomic_with_mode;
use serde::{Deserialize, Serialize};

use super::board::nullable;
use super::body::plain;
use super::{Attempt, Class, FailedStep, Step};

/// A failed head is left alone this long.
const BACKOFF_SECS: i64 = 60 * 60;
/// A head with this many failed steps needs a session.
const FAILURES_FOR_A_SESSION: u32 = 2;
/// The failed pass in a row that pages.
const PAGE_AT_FAILURES: u32 = 3;

/// Why `stranded.json` could not be read or written.
#[derive(Debug)]
pub enum LedgerError {
    Read {
        path: PathBuf,
        cause: io::Error,
    },
    Parse {
        path: PathBuf,
        cause: serde_json::Error,
    },
    Write {
        path: PathBuf,
        cause: io::Error,
    },
}

impl fmt::Display for LedgerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, cause } => write!(f, "read {}: {cause}", path.display()),
            Self::Parse { path, cause } => {
                let path = path.display().to_string();
                let quoted = path.replace('\'', r"'\''");
                write!(
                    f,
                    "parse {path}: {cause}; run `mv '{quoted}' '{quoted}.bad'`, \
                     the next pass rebuilds it"
                )
            }
            Self::Write { path, cause } => write!(f, "write {}: {cause}", path.display()),
        }
    }
}

impl std::error::Error for LedgerError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { cause, .. } | Self::Write { cause, .. } => Some(cause),
            Self::Parse { cause, .. } => Some(cause),
        }
    }
}

/// One branch as the last pass that read its repository judged it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listed {
    pub class: Class,
    pub reason: String,
    pub head: String,
    #[serde(deserialize_with = "nullable")]
    pub pr: Option<u64>,
    /// When this head was first seen (Unix seconds).
    pub first_seen: i64,
}

/// What a pass found of one branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Judged {
    pub branch: String,
    pub class: Class,
    pub head: String,
    pub pr: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Failure {
    at: i64,
    count: u32,
    last: FailedStep,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Hold {
    branch: String,
    head: String,
    reason: String,
}

/// A head the pass replaced by rebasing it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rebased {
    pub old_head: String,
    pub new_head: String,
    pub patch_id: String,
    pub old_reviewed: bool,
}

/// One repository's part of the document.
// holds-until: failures, holds, reruns and rebases are never pruned — once
// `stranded.json` passes 1 MiB, drop those whose head no branch lists
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Repository {
    pub branches: BTreeMap<String, Listed>,
    failed: BTreeMap<String, Failure>,
    held: BTreeSet<Hold>,
    reran: BTreeSet<String>,
    rebased: Vec<Rebased>,
    /// The pull request the pass is finishing, from its rebase to its merge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_flight: Option<u64>,
    /// Since when the one in flight has waited for its turn or its merge, over
    /// the passes in a row that answered so (Unix seconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queued_since: Option<i64>,
    #[serde(deserialize_with = "nullable")]
    pub last_success: Option<i64>,
    pub consecutive_failures: u32,
}

impl Repository {
    /// How long `head` of `branch` has been seen; 0 for a new or moved head.
    pub fn head_age_secs(&self, branch: &str, head: &str, now: i64) -> i64 {
        self.branches
            .get(branch)
            .filter(|listed| listed.head == head)
            .map_or(0, |listed| now.saturating_sub(listed.first_seen))
    }

    /// Replaces the branches with what a pass that read this repository
    /// found. A head that stands keeps the time it was first seen.
    pub fn replace_branches(&mut self, judged: Vec<Judged>, now: i64) {
        self.branches = judged
            .into_iter()
            .map(|found| {
                let age = self.head_age_secs(&found.branch, &found.head, now);
                let listed = Listed {
                    reason: found.class.reason(),
                    class: found.class,
                    head: found.head,
                    pr: found.pr,
                    first_seen: now.saturating_sub(age),
                };
                (found.branch, listed)
            })
            .collect();
    }

    /// Counts a failed step on `head`, keeping the step and the last line of
    /// `error` that says something.
    pub fn step_failed(&mut self, head: &str, step: Step, error: &str, now: i64) {
        let count = self.failed.get(head).map_or(0, |failure| failure.count);
        self.record_failure(head, count.saturating_add(1), step, error, now);
    }

    /// Records a head no retry can help: [`Self::attempt`] then answers
    /// [`Attempt::NeedsSession`] at once.
    pub fn needs_session(&mut self, head: &str, failed: &FailedStep, now: i64) {
        self.record_failure(
            head,
            FAILURES_FOR_A_SESSION,
            failed.step,
            &failed.error,
            now,
        );
    }

    fn record_failure(&mut self, head: &str, count: u32, step: Step, error: &str, now: i64) {
        let error = error
            .lines()
            .rev()
            .map(|line| plain(line).trim().to_string())
            .find(|line| !line.is_empty())
            .unwrap_or_default();
        let failure = Failure {
            at: now,
            count,
            last: FailedStep { step, error },
        };
        self.failed.insert(head.to_string(), failure);
    }

    pub fn attempt(&self, head: &str, now: i64) -> Attempt {
        match self.failed.get(head) {
            Some(failure) if failure.count >= FAILURES_FOR_A_SESSION => {
                Attempt::NeedsSession(failure.last.clone())
            }
            Some(failure) if now.saturating_sub(failure.at) < BACKOFF_SECS => {
                Attempt::BackingOff(failure.last.clone())
            }
            Some(_) | None => Attempt::Clear,
        }
    }

    /// Whether this hold was said already.
    pub fn said_hold(&self, branch: &str, head: &str, reason: &str) -> bool {
        self.held.contains(&Hold {
            branch: branch.to_string(),
            head: head.to_string(),
            reason: reason.to_string(),
        })
    }

    /// Records a hold; true the first time for this branch, head and reason,
    /// which is when it is said and paged.
    pub fn first_hold(&mut self, branch: &str, head: &str, reason: &str) -> bool {
        self.held.insert(Hold {
            branch: branch.to_string(),
            head: head.to_string(),
            reason: reason.to_string(),
        })
    }

    pub fn was_rerun(&self, head: &str) -> bool {
        self.reran.contains(head)
    }

    pub fn record_rerun(&mut self, head: &str) {
        self.reran.insert(head.to_string());
    }

    pub fn record_rebase(&mut self, rebased: Rebased) {
        self.rebased.push(rebased);
    }

    /// Whether the pass itself replaced `head`: a worktree still at it has
    /// nothing unpushed.
    pub fn replaced(&self, head: &str) -> bool {
        self.rebased.iter().any(|rebased| rebased.old_head == head)
    }

    /// Whether `head` is a rebase of a reviewed head with the same patch.
    pub fn rebased_reviewed(&self, head: &str, patch_id: &str) -> bool {
        self.rebased.iter().any(|rebased| {
            rebased.old_reviewed && rebased.new_head == head && rebased.patch_id == patch_id
        })
    }

    pub fn pass_succeeded(&mut self, now: i64) {
        self.last_success = Some(now);
        self.consecutive_failures = 0;
    }

    /// Takes back the count of a failed pass whose page was lost, so the next
    /// one pages.
    pub fn page_lost(&mut self) {
        self.consecutive_failures = self.consecutive_failures.saturating_sub(1);
    }

    /// Counts a failed pass; true on the one that pages, and on no other.
    pub fn pass_failed(&mut self) -> bool {
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        self.consecutive_failures == PAGE_AT_FAILURES
    }
}

/// The document. A pass changes only the repositories it read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ledger {
    pub repos: BTreeMap<String, Repository>,
}

impl Ledger {
    pub fn repository(&mut self, name: &str) -> &mut Repository {
        self.repos.entry(name.to_string()).or_default()
    }

    /// The document at `path`; an absent file is an empty one.
    pub fn load(path: &Path) -> Result<Self, LedgerError> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(cause) if cause.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(cause) => {
                return Err(LedgerError::Read {
                    path: path.to_path_buf(),
                    cause,
                })
            }
        };
        serde_json::from_str(&text).map_err(|cause| LedgerError::Parse {
            path: path.to_path_buf(),
            cause,
        })
    }

    /// Replaces the file at `path`, whose directory exists.
    pub fn store(&self, path: &Path) -> Result<(), LedgerError> {
        let failed = |cause: io::Error| LedgerError::Write {
            path: path.to_path_buf(),
            cause,
        };
        let text = serde_json::to_string_pretty(self).map_err(|cause| failed(cause.into()))?;
        write_atomic_with_mode(path, &text, Some(0o600)).map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use greenlift_core::test_support::temp_dir;

    fn judged(branch: &str, head: &str) -> Judged {
        Judged {
            branch: branch.into(),
            class: Class::NoPr,
            head: head.into(),
            pr: None,
        }
    }

    #[test]
    fn replacing_one_repository_keeps_the_other_on_disk() {
        let dir = temp_dir("stranded-ledger");
        let path = dir.join("stranded.json");
        assert_eq!(Ledger::load(&path).expect("absent"), Ledger::default());
        let mut ledger = Ledger::default();
        ledger
            .repository("a")
            .replace_branches(vec![judged("x", "1")], 10);
        ledger
            .repository("b")
            .replace_branches(vec![judged("y", "2")], 10);
        ledger.store(&path).expect("store");
        let mut read = Ledger::load(&path).expect("load");
        read.repository("a")
            .replace_branches(vec![judged("z", "3")], 20);
        read.store(&path).expect("store");
        let read = Ledger::load(&path).expect("load");
        assert_eq!(read.repos["a"].branches.keys().collect::<Vec<_>>(), ["z"]);
        assert_eq!(read.repos["b"], ledger.repos["b"]);
        std::fs::remove_dir_all(&dir).ok(); // best-effort scratch cleanup
    }

    #[test]
    fn an_unreadable_file_is_an_error() {
        let dir = temp_dir("stranded-unreadable");
        let path = dir.join("stranded.json");
        std::fs::write(&path, "not json").expect("write");
        let error = Ledger::load(&path).expect_err("not json");
        assert!(matches!(error, LedgerError::Parse { .. }));
        assert!(std::error::Error::source(&error).is_some());
        let next = format!("mv '{0}' '{0}.bad'", path.display());
        assert!(error.to_string().contains(&next), "{error}");
        assert!(matches!(Ledger::load(&dir), Err(LedgerError::Read { .. })));
        std::fs::remove_dir_all(&dir).ok(); // best-effort scratch cleanup
    }

    #[test]
    fn first_seen_stands_with_the_head_and_resets_when_it_moves() {
        let mut repo = Repository::default();
        repo.replace_branches(vec![judged("x", "1")], 10);
        repo.replace_branches(vec![judged("x", "1")], 50);
        assert_eq!(repo.branches["x"].first_seen, 10);
        assert_eq!(repo.head_age_secs("x", "1", 70), 60);
        assert_eq!(repo.head_age_secs("x", "2", 70), 0);
        repo.replace_branches(vec![judged("x", "2")], 90);
        assert_eq!(repo.branches["x"].first_seen, 90);
    }

    #[test]
    fn a_failed_head_waits_an_hour_and_fails_only_twice() {
        let failed = |step, error: &str| FailedStep {
            step,
            error: error.into(),
        };
        let mut repo = Repository::default();
        assert_eq!(repo.attempt("h", 0), Attempt::Clear);
        let output = "hint\n\u{1b}[31mrejected\u{1b}[0m\r\n\n";
        repo.step_failed("h", Step::Push, output, 100);
        let backing = Attempt::BackingOff(failed(Step::Push, "rejected"));
        assert_eq!(repo.attempt("h", 100 + 3599), backing);
        assert_eq!(repo.attempt("h", 100 + 3600), Attempt::Clear);
        assert_eq!(repo.attempt("other", 100), Attempt::Clear);
        repo.step_failed("h", Step::Merge, "exit 13", 9000);
        assert_eq!(
            repo.attempt("h", 1_000_000),
            Attempt::NeedsSession(failed(Step::Merge, "exit 13"))
        );
    }

    #[test]
    fn a_missing_or_unknown_key_is_an_error_in_every_struct() {
        let dir = temp_dir("stranded-strict");
        let path = dir.join("stranded.json");
        let mut ledger = Ledger::default();
        let repo = ledger.repository("a");
        repo.replace_branches(vec![judged("x", "1")], 10);
        repo.step_failed("1", Step::Push, "no", 10);
        repo.first_hold("x", "1", "dirty");
        repo.record_rebase(Rebased {
            old_head: "1".into(),
            new_head: "2".into(),
            patch_id: "p".into(),
            old_reviewed: true,
        });
        let whole = serde_json::to_value(&ledger).expect("value");
        for object in [
            "",
            "/repos/a",
            "/repos/a/branches/x",
            "/repos/a/failed/1",
            "/repos/a/failed/1/last",
            "/repos/a/held/0",
            "/repos/a/rebased/0",
        ] {
            let keys = whole
                .pointer(object)
                .and_then(|found| found.as_object())
                .expect("object")
                .keys();
            // Each key removed in turn, then one added.
            for key in keys.map(Some).chain([None]) {
                let mut changed = whole.clone();
                let target = changed
                    .pointer_mut(object)
                    .and_then(|found| found.as_object_mut())
                    .expect("object");
                match key {
                    Some(key) => target.remove(key),
                    None => target.insert("extra".into(), 1.into()),
                };
                std::fs::write(&path, changed.to_string()).expect("write");
                assert!(
                    matches!(Ledger::load(&path), Err(LedgerError::Parse { .. })),
                    "{object} {key:?}"
                );
            }
        }
        std::fs::remove_dir_all(&dir).ok(); // best-effort scratch cleanup
    }

    #[test]
    fn an_old_document_reads_with_nothing_in_flight_and_none_is_left_out() {
        let dir = temp_dir("stranded-old");
        let path = dir.join("stranded.json");
        let old = r#"{"repos":{"a":{"branches":{},"failed":{},"held":[],"reran":[],
            "rebased":[],"last_success":null,"consecutive_failures":0}}}"#;
        std::fs::write(&path, old).expect("write");
        let mut ledger = Ledger::load(&path).expect("old");
        assert_eq!(ledger.repos["a"].in_flight, None);
        ledger.store(&path).expect("store");
        let written = std::fs::read_to_string(&path).expect("read");
        assert!(!written.contains("in_flight"), "{written}");
        ledger.repository("a").in_flight = Some(7);
        ledger.store(&path).expect("store");
        assert_eq!(Ledger::load(&path).expect("new"), ledger);
        std::fs::remove_dir_all(&dir).ok(); // best-effort scratch cleanup
    }

    #[test]
    fn a_hold_is_said_once_per_head_and_reason() {
        let mut repo = Repository::default();
        assert!(repo.first_hold("x", "1", "dirty"));
        assert!(!repo.first_hold("x", "1", "dirty"));
        assert!(repo.first_hold("x", "1", "held: ask"));
        assert!(repo.first_hold("x", "2", "dirty"));
        assert!(repo.first_hold("y", "1", "dirty"));
        assert!(repo.said_hold("y", "1", "dirty"));
        assert!(!repo.said_hold("y", "2", "dirty"));
    }

    #[test]
    fn a_rerun_and_a_rebase_are_remembered_by_head() {
        let mut repo = Repository::default();
        assert!(!repo.was_rerun("h"));
        repo.record_rerun("h");
        assert!(repo.was_rerun("h"));
        for (old, new, old_reviewed) in [("a", "b", true), ("c", "d", false)] {
            repo.record_rebase(Rebased {
                old_head: old.into(),
                new_head: new.into(),
                patch_id: "p".into(),
                old_reviewed,
            });
        }
        assert!(repo.replaced("a") && repo.replaced("c") && !repo.replaced("b"));
        assert!(repo.rebased_reviewed("b", "p"));
        assert!(!repo.rebased_reviewed("b", "q"));
        assert!(!repo.rebased_reviewed("d", "p"));
    }

    #[test]
    fn the_third_failed_pass_pages_and_only_the_third() {
        let mut repo = Repository::default();
        let pages: Vec<bool> = (0..5).map(|_| repo.pass_failed()).collect();
        assert_eq!(pages, [false, false, true, false, false]);
        repo.pass_succeeded(42);
        assert_eq!(
            (repo.last_success, repo.consecutive_failures),
            (Some(42), 0)
        );
        assert!(!repo.pass_failed());
    }

    #[test]
    fn a_lost_page_is_paged_by_the_next_failed_pass() {
        let mut repo = Repository::default();
        assert!(!repo.pass_failed());
        assert!(!repo.pass_failed());
        assert!(repo.pass_failed());
        repo.page_lost();
        assert!(repo.pass_failed());
    }
}
