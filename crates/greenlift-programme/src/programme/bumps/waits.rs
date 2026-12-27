//! Why a ready bumped ticket was not started: one file per queued bump under
//! `<state dir>/programme-bumps/waits/`, written by each drive pass that
//! judges it and read by `greenlift programme bumps`. A file belongs to one bump:
//! it names that bump's arrival, and [`Bumps::remove`](super::Bumps::remove)
//! takes it away with the entry. What a pass writes from a judgement is the
//! pure [`judged`].

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{failed, BumpError, TicketRef, SUFFIX};

const WAITS_DIR: &str = "waits";
/// The longest reason text, so that `  waits: <text>` fits 80 columns.
pub const TEXT_MAX: usize = 71;
/// A judgement older than this ends a streak: the passes in between said
/// nothing about the bump.
const GAP_MS: u64 = 3600 * 1000;
/// How long the worktree budget refuses a bump before it is paged.
pub const STUCK_MS: u64 = 6 * 3600 * 1000;

/// Why a ready bumped ticket was not started. Its serde name is its word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    StartFailed,
    MapFailed,
    Stopped,
    Interrupted,
    WorktreeBudget,
    LoadHigh,
    HostFull,
    CapacityUnread,
    StartsBusy,
    Drift,
    Scope,
    EventRuns,
    MainRed,
    DiskLow,
    Other,
}

/// What one pass observed of the worktree budget for a bump, apart from the
/// reason it gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Observed {
    /// The pass did not read the budget: the streak is neither broken nor
    /// paged.
    Unread,
    /// The budget would admit the ticket.
    Room,
    /// The budget of the repository `repo` refuses it, with `left` places.
    Refused { repo: String, left: usize },
}

/// A reason and its words, at most [`TEXT_MAX`] characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cause {
    reason: Reason,
    text: String,
}

impl Cause {
    /// `text` is cut to [`TEXT_MAX`] characters.
    pub fn new(reason: Reason, text: &str) -> Self {
        Self {
            reason,
            text: text.chars().take(TEXT_MAX).collect(),
        }
    }

    pub fn reason(&self) -> Reason {
        self.reason
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

/// What one pass found of one queued bump.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Finding {
    /// It is blocked, held, running or not due: it waits for no reason a
    /// pass has to give.
    NotWaiting,
    Waits {
        cause: Cause,
        budget: Observed,
    },
}

/// What the store keeps of one bump.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wait {
    pub ticket: String,
    /// The bump's arrival: a file of another arrival is another bump's.
    pub at_ms: u64,
    /// `None` when the last pass found the bump not waiting.
    pub reason: Option<Reason>,
    pub detail: String,
    pub judged_ms: u64,
    /// Since when `reason` has held.
    pub since_ms: u64,
    /// Since when the worktree budget has refused it, unbroken.
    pub refused_since_ms: Option<u64>,
    /// The reasons already written to `events.jsonl`.
    pub journalled: BTreeSet<Reason>,
    /// Whether `ticket_bump_stuck` was written.
    pub paged: bool,
}

/// What a pass writes for one judgement: the file, and the lines it owes
/// `events.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Judgement {
    pub wait: Wait,
    /// The reason to journal as `ticket_bump_waiting`, once per bump.
    pub waiting: Option<Cause>,
    /// The `ticket_bump_stuck` line, once per bump.
    pub stuck: Option<Stuck>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stuck {
    /// How long the budget has refused the bump.
    pub waited_ms: u64,
    /// The repository whose budget refuses it.
    pub repo: String,
    pub left: usize,
}

/// The judgement of one bump from what the store held before it. `None` when
/// there is nothing to write: a bump never found waiting.
pub fn judged(
    previous: Option<&Wait>,
    ticket: &str,
    at_ms: u64,
    finding: &Finding,
    now_ms: u64,
) -> Option<Judgement> {
    let previous = previous.filter(|wait| wait.at_ms == at_ms);
    let recent = previous.filter(|wait| now_ms.saturating_sub(wait.judged_ms) <= GAP_MS);
    let mut wait = Wait {
        ticket: ticket.to_string(),
        at_ms,
        reason: None,
        detail: String::new(),
        judged_ms: now_ms,
        since_ms: now_ms,
        refused_since_ms: None,
        journalled: previous.map_or_else(BTreeSet::new, |wait| wait.journalled.clone()),
        paged: previous.is_some_and(|wait| wait.paged),
    };
    let Finding::Waits { cause, budget } = finding else {
        previous?;
        return Some(Judgement {
            wait,
            waiting: None,
            stuck: None,
        });
    };
    wait.reason = Some(cause.reason);
    wait.detail.clone_from(&cause.text);
    wait.since_ms = recent
        .filter(|kept| kept.reason == Some(cause.reason))
        .map_or(now_ms, |kept| kept.since_ms);
    let carried = recent.and_then(|kept| kept.refused_since_ms);
    wait.refused_since_ms = match budget {
        Observed::Unread => carried,
        Observed::Room => None,
        Observed::Refused { .. } => Some(carried.unwrap_or(now_ms)),
    };
    // A full disk is not journalled: the pass has not read which bumps are
    // ready, and the tick pages that episode.
    let waiting = (cause.reason != Reason::DiskLow && wait.journalled.insert(cause.reason))
        .then(|| cause.clone());
    let stuck = match (budget, wait.refused_since_ms) {
        (Observed::Refused { repo, left }, Some(since)) if !wait.paged => {
            let waited_ms = now_ms.saturating_sub(since);
            (waited_ms >= STUCK_MS).then_some(Stuck {
                waited_ms,
                repo: repo.clone(),
                left: *left,
            })
        }
        (Observed::Unread | Observed::Room | Observed::Refused { .. }, _) => None,
    };
    wait.paged |= stuck.is_some();
    Some(Judgement {
        wait,
        waiting,
        stuck,
    })
}

/// The wait files of one state directory.
#[derive(Debug, Clone)]
pub struct Waits {
    dir: PathBuf,
}

/// A wait written beside its name and not yet renamed into place.
#[derive(Debug)]
pub struct Staged {
    temporary: PathBuf,
    path: PathBuf,
}

impl Staged {
    pub fn commit(self) -> Result<(), BumpError> {
        std::fs::rename(&self.temporary, &self.path).map_err(failed("renaming", &self.path))
    }

    /// Drops the written file, so the next pass starts from the old one.
    pub fn discard(self) {
        let _ = std::fs::remove_file(&self.temporary); // best effort: a leftover temporary is never read
    }
}

impl Waits {
    pub fn in_state_dir(state_dir: &Path) -> Self {
        Self::in_bumps_dir(&state_dir.join(super::BUMPS_DIR))
    }

    pub(super) fn in_bumps_dir(bumps_dir: &Path) -> Self {
        Self {
            dir: bumps_dir.join(WAITS_DIR),
        }
    }

    fn path(&self, ticket: &TicketRef) -> PathBuf {
        self.dir.join(format!("{}{SUFFIX}", ticket.encoded()))
    }

    /// The kept wait of `ticket`, `None` with no file.
    pub fn read(&self, ticket: &TicketRef) -> Result<Option<Wait>, BumpError> {
        let path = self.path(ticket);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(failed("reading", &path)(error)),
        };
        serde_json::from_str(&text)
            .map(Some)
            .map_err(|error| failed("parsing", &path)(std::io::Error::other(error)))
    }

    /// Writes `wait` beside its name; [`Staged::commit`] puts it in place.
    pub fn stage(&self, ticket: &TicketRef, wait: &Wait) -> Result<Staged, BumpError> {
        // Private when made; one made read-only since stays read-only.
        create_private(&self.dir)?;
        let path = self.path(ticket);
        let temporary = self
            .dir
            .join(format!(".{}.{}.tmp", ticket.encoded(), std::process::id()));
        let text = serde_json::to_string(wait)
            .map_err(|error| failed("encoding", &path)(std::io::Error::other(error)))?;
        if let Err(error) = std::fs::write(&temporary, text) {
            let _ = std::fs::remove_file(&temporary); // best effort: the write's own error is the one reported
            return Err(failed("writing", &temporary)(error));
        }
        Ok(Staged { temporary, path })
    }

    /// Takes the wait of `ticket` away; a file that stays is ignored, since a
    /// later bump has another arrival.
    pub fn remove(&self, ticket: &TicketRef) {
        let _ = std::fs::remove_file(self.path(ticket)); // best effort: see above
    }
}

fn create_private(dir: &Path) -> Result<(), BumpError> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir).map_err(failed("creating", dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: u64 = 3600 * 1000;

    fn waits(reason: Reason, budget: Observed) -> Finding {
        Finding::Waits {
            cause: Cause::new(reason, "why"),
            budget,
        }
    }

    fn refused_by_the_budget() -> Finding {
        let budget = Observed::Refused {
            repo: "r".into(),
            left: 0,
        };
        waits(Reason::WorktreeBudget, budget)
    }

    /// Judges `steps` in order, one `(hour, finding)` each, and gives the
    /// hours that paged and the reasons journalled.
    fn replay(steps: &[(u64, Finding)]) -> (Vec<u64>, Vec<Reason>) {
        let mut kept: Option<Wait> = None;
        let (mut paged, mut journalled) = (Vec::new(), Vec::new());
        for (tenths, finding) in steps {
            let now = tenths * HOUR / 10;
            if let Some(step) = judged(kept.as_ref(), "r:p/a", 7, finding, now) {
                if step.stuck.is_some() {
                    paged.push(*tenths);
                }
                journalled.extend(step.waiting.map(|cause| cause.reason));
                kept = Some(step.wait);
            }
        }
        (paged, journalled)
    }

    fn every_half_hour(from: u64, to: u64, finding: &Finding) -> Vec<(u64, Finding)> {
        (from..=to)
            .step_by(5)
            .map(|at| (at, finding.clone()))
            .collect()
    }

    #[test]
    fn a_streak_of_six_hours_pages_once_through_passes_that_read_no_budget() {
        let mut steps = every_half_hour(0, 40, &refused_by_the_budget());
        steps.push((45, waits(Reason::EventRuns, Observed::Unread)));
        steps.push((50, waits(Reason::StartsBusy, Observed::Unread)));
        steps.extend(every_half_hour(55, 70, &refused_by_the_budget()));
        let (paged, journalled) = replay(&steps);
        assert_eq!(paged, [60]);
        assert_eq!(
            journalled,
            [
                Reason::WorktreeBudget,
                Reason::EventRuns,
                Reason::StartsBusy
            ]
        );
    }

    #[test]
    fn room_a_bump_not_waiting_and_a_gap_each_end_the_streak() {
        let refused = refused_by_the_budget();
        for broken in [
            waits(Reason::HostFull, Observed::Room),
            waits(Reason::StartFailed, Observed::Room),
            Finding::NotWaiting,
        ] {
            let mut steps = every_half_hour(0, 50, &refused);
            steps.push((55, broken));
            steps.extend(every_half_hour(60, 80, &refused));
            assert_eq!(replay(&steps).0, Vec::<u64>::new());
        }
        let mut steps = every_half_hour(0, 50, &refused);
        steps.extend(every_half_hour(65, 80, &refused));
        assert_eq!(replay(&steps).0, Vec::<u64>::new(), "a 1.5 h gap");
        let full = every_half_hour(0, 80, &waits(Reason::HostFull, Observed::Room));
        assert_eq!(replay(&full).0, Vec::<u64>::new());
    }

    #[test]
    fn another_arrival_starts_afresh_and_a_full_disk_is_never_journalled() {
        let finding = refused_by_the_budget();
        let first = judged(None, "r:p/a", 7, &finding, 0).expect("first");
        let again = judged(Some(&first.wait), "r:p/a", 7, &finding, 1).expect("again");
        assert_eq!(again.waiting, None);
        let rebumped = judged(Some(&first.wait), "r:p/a", 9, &finding, 1).expect("new");
        assert!(rebumped.waiting.is_some());
        let disk = waits(Reason::DiskLow, Observed::Unread);
        assert_eq!(
            judged(None, "r:p/a", 7, &disk, 0).expect("disk").waiting,
            None
        );
        assert_eq!(
            judged(None, "r:p/a", 7, &Finding::NotWaiting, 0),
            None,
            "nothing to write"
        );
    }

    #[test]
    fn a_reason_text_is_cut_to_its_most() {
        let long = "x".repeat(200);
        assert_eq!(Cause::new(Reason::Other, &long).text.len(), TEXT_MAX);
    }

    #[test]
    fn a_wait_is_staged_committed_read_and_removed_with_its_bump() {
        let state = greenlift_core::test_support::short_temp_dir("waits");
        let store = Waits::in_state_dir(&state);
        let ticket = TicketRef::parse("r:p/a").expect("ticket");
        assert_eq!(store.read(&ticket).expect("none"), None);
        let bumps = super::super::Bumps::in_state_dir(&state);
        bumps.add(&ticket, "person", "w", 7).expect("add");
        let finding = waits(Reason::Drift, Observed::Room);
        let step = judged(None, "r:p/a", 7, &finding, 1).expect("step");
        let staged = store.stage(&ticket, &step.wait).expect("stage");
        assert_eq!(store.read(&ticket).expect("not yet"), None);
        staged.commit().expect("commit");
        assert_eq!(store.read(&ticket).expect("read"), Some(step.wait));
        assert_eq!(bumps.list().expect("list").len(), 1);
        bumps.remove(&ticket).expect("remove");
        assert_eq!(store.read(&ticket).expect("gone"), None);
    }
}
