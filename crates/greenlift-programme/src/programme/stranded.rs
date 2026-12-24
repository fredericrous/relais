//! Stranded work, the pure part: what is known of one branch, and the class
//! and step that follow (docs/plans/2026-12-24-tick-finishes-stranded-work.md).
//! No process and no network here. An unknown fact never leads to a step:
//! a row that cannot be decided ends the table at [`Class::Unknown`].

use serde::{Deserialize, Serialize};

pub mod board;
pub mod body;
pub mod ledger;

use board::Owner;
use body::{docs_only, BodyLines, MergeAfter};

/// A wait older than this on one head needs a session.
const WAIT_LIMIT_SECS: i64 = 24 * 60 * 60;

/// Where origin's branch stands against the head judged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Absent,
    Ancestor,
    Diverged,
}

/// The checks of an open pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checks {
    Green,
    Red,
    Pending,
    /// The only failures are `cancelled` checks.
    Cancelled,
}

/// The open pull request of a branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPr {
    pub number: u64,
    pub draft: bool,
    pub conflicting: Option<bool>,
    pub checks: Option<Checks>,
    pub body: BodyLines,
    /// Whether the one pull request of `merge-after:` is merged; read only
    /// when the body names one.
    pub merge_after_merged: Option<bool>,
}

/// The pull requests of a branch, in every state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Prs {
    pub merged: bool,
    pub closed_unmerged: bool,
    pub open: Option<OpenPr>,
}

/// What is known of one branch. In an `Option`, `None` is a probe that could
/// not answer, never "no".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    pub owner: Owner,
    pub prs: Option<Prs>,
    /// Commits in neither origin's branch nor the base by patch.
    pub unpushed: Option<bool>,
    pub origin: Option<Origin>,
    /// Uncommitted files, junk excepted.
    pub uncommitted: Option<bool>,
    /// The branch's patch is already in the base.
    pub in_base: Option<bool>,
    /// The `held:` reasons of the ticket's Handoff, at the head and on the
    /// base; empty for a branch with no ticket.
    pub handoff_held: Option<Vec<String>>,
    /// A ticket branch whose ticket reads open at its head.
    pub ticket_open: Option<bool>,
    /// A plan the branch changes is still `active`.
    pub plan_active: Option<bool>,
    /// The paths of the diff, both names of a rename.
    pub changed_paths: Option<Vec<String>>,
    /// A passing review is on record for the head; a verdict that cannot be
    /// read is none.
    pub reviewed: bool,
    pub contains_base: Option<bool>,
    /// The cancelled checks of this head were already rerun.
    pub reran: bool,
    /// Since the head was first seen.
    pub head_age_secs: i64,
}

/// The head judged: the local one while it holds commits that origin's branch
/// and the base lack, else origin's, and the local one when origin has no
/// branch. `None` when that cannot be told.
pub fn judged_head<'a>(
    local: Option<&'a str>,
    origin: Option<&'a str>,
    local_unpushed: Option<bool>,
) -> Option<&'a str> {
    match (local, local_unpushed) {
        (Some(local), Some(true)) => Some(local),
        (Some(_), None) => None,
        (local, _) => origin.or(local),
    }
}

/// What a wait is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WaitFor {
    MergeAfter,
    Draft,
    Checks,
}

/// Why a branch is held.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HoldReason {
    Uncommitted,
    Line(String),
    SeveralMergeAfter,
    UnreadableMergeAfter(String),
}

/// The class of a branch: the rows of the plan's table, and why none applies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Class {
    LiveOwner,
    UnknownOwner,
    /// A fact the table needed could not be read.
    Unknown,
    Unpushed,
    /// Unpushed commits, and origin's branch holds others.
    UnpushedDiverged,
    /// Unpushed commits on a branch a pull request of which was merged.
    UnpushedAfterMerge,
    Held(HoldReason),
    InBase,
    Waiting(WaitFor),
    WaitedTooLong(WaitFor),
    TicketOpen,
    ClosedUnmerged,
    PlanActive,
    NoPr,
    /// Commits beyond a merged pull request, and none open.
    MergedWithMore,
    CancelledChecks,
    CancelledAgain,
    RedChecks,
    Conflicting,
    Unreviewed,
    Behind,
    Ready,
    /// A step failed on this head less than an hour ago.
    BackingOff,
    /// A step failed twice on this head.
    FailedTwice,
}

/// What the pass does with a class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Leave,
    Wait,
    Report,
    Hold,
    NeedSession,
    Push,
    OpenPr,
    Rerun,
    RebaseAndLand,
    Merge,
}

impl Step {
    /// Whether the step changes the branch, its pull request or its checks.
    pub const fn acts(self) -> bool {
        matches!(
            self,
            Self::Push | Self::OpenPr | Self::Rerun | Self::RebaseAndLand | Self::Merge
        )
    }

    /// The event the step writes, when it writes one.
    pub const fn event(self) -> Option<&'static str> {
        match self {
            Self::Push | Self::RebaseAndLand => Some("stranded_pushed"),
            Self::OpenPr => Some("stranded_pr_opened"),
            Self::Merge => Some("stranded_merged"),
            Self::Hold => Some("stranded_held"),
            Self::Leave | Self::Wait | Self::Report | Self::NeedSession | Self::Rerun => None,
        }
    }
}

impl Class {
    pub const fn step(&self) -> Step {
        match self {
            Self::LiveOwner | Self::UnknownOwner | Self::Unknown => Step::Leave,
            Self::Waiting(_) | Self::BackingOff => Step::Wait,
            Self::InBase | Self::ClosedUnmerged => Step::Report,
            Self::Held(_) => Step::Hold,
            Self::UnpushedDiverged
            | Self::UnpushedAfterMerge
            | Self::WaitedTooLong(_)
            | Self::TicketOpen
            | Self::PlanActive
            | Self::MergedWithMore
            | Self::CancelledAgain
            | Self::RedChecks
            | Self::Conflicting
            | Self::Unreviewed
            | Self::FailedTwice => Step::NeedSession,
            Self::Unpushed => Step::Push,
            Self::NoPr => Step::OpenPr,
            Self::CancelledChecks => Step::Rerun,
            Self::Behind => Step::RebaseAndLand,
            Self::Ready => Step::Merge,
        }
    }

    /// One line saying why, for the listing, the ledger and a brief.
    pub fn reason(&self) -> String {
        let text = match self {
            Self::LiveOwner => "its owner is live",
            Self::UnknownOwner => "owner unknown",
            Self::Unknown => "a fact could not be read",
            Self::Unpushed => "commits on this machine only",
            Self::UnpushedDiverged => "unpushed commits, and origin's branch diverged",
            Self::UnpushedAfterMerge => "unpushed commits after a merged PR",
            Self::Held(HoldReason::Uncommitted) => "uncommitted files",
            Self::Held(HoldReason::Line(reason)) => return format!("held: {reason}"),
            Self::Held(HoldReason::SeveralMergeAfter) => "merge-after names several PRs",
            Self::Held(HoldReason::UnreadableMergeAfter(text)) => {
                return format!("merge-after cannot be read: {text}")
            }
            Self::InBase => "its patch is already in the base",
            Self::Waiting(WaitFor::MergeAfter) => "waits for its merge-after PR",
            Self::Waiting(WaitFor::Draft) => "the PR is a draft",
            Self::Waiting(WaitFor::Checks) => "checks pending",
            Self::WaitedTooLong(WaitFor::MergeAfter) => "merge-after not merged after 24 h",
            Self::WaitedTooLong(WaitFor::Draft) => "still a draft after 24 h",
            Self::WaitedTooLong(WaitFor::Checks) => "checks still pending after 24 h",
            Self::TicketOpen => "its ticket is still open",
            Self::ClosedUnmerged => "its PR was closed unmerged",
            Self::PlanActive => "no PR, and its plan is still active",
            Self::NoPr => "no PR",
            Self::MergedWithMore => "commits beyond a merged PR",
            Self::CancelledChecks => "only cancelled checks",
            Self::CancelledAgain => "checks cancelled again after a rerun",
            Self::RedChecks => "red checks",
            Self::Conflicting => "conflicts with the base",
            Self::Unreviewed => "code with no review on record",
            Self::Behind => "green, behind the base",
            Self::Ready => "green, holds the base",
            Self::BackingOff => "a step failed under an hour ago",
            Self::FailedTwice => "a step failed twice on this head",
        };
        text.to_string()
    }
}

/// The class of a branch: the plan's table in its order, first match wins.
pub fn classify(facts: &Facts) -> Class {
    match facts.owner {
        Owner::Live => Class::LiveOwner,
        Owner::Unknown => Class::UnknownOwner,
        Owner::Gone => table(facts).unwrap_or(Class::Unknown),
    }
}

/// `None` as soon as a row needs a fact nobody could read.
fn table(facts: &Facts) -> Option<Class> {
    // A failed or cut PR list makes the branch unknown.
    let prs = facts.prs.as_ref()?;
    // A closed PR beside an open one stops nothing.
    let closed = prs.closed_unmerged && prs.open.is_none();
    if facts.unpushed? && !closed {
        let origin = facts.origin?;
        return Some(match origin {
            _ if prs.merged => Class::UnpushedAfterMerge,
            Origin::Diverged => Class::UnpushedDiverged,
            Origin::Absent | Origin::Ancestor => Class::Unpushed,
        });
    }
    if facts.uncommitted? {
        return Some(Class::Held(HoldReason::Uncommitted));
    }
    if facts.in_base? {
        return Some(Class::InBase);
    }
    if let Some(hold) = held(facts, prs.open.as_ref())? {
        return Some(Class::Held(hold));
    }
    if let Some(pr) = &prs.open {
        if let Some(wait) = waits(pr)? {
            return Some(if facts.head_age_secs > WAIT_LIMIT_SECS {
                Class::WaitedTooLong(wait)
            } else {
                Class::Waiting(wait)
            });
        }
    }
    if facts.ticket_open? {
        return Some(Class::TicketOpen);
    }
    if closed {
        return Some(Class::ClosedUnmerged);
    }
    match &prs.open {
        Some(pr) => open_pr(facts, pr),
        None if prs.merged => Some(Class::MergedWithMore),
        None if facts.plan_active? => Some(Class::PlanActive),
        None => Some(Class::NoPr),
    }
}

/// The `held:` and `merge-after:` row; `None` when the Handoff is unread.
fn held(facts: &Facts, open: Option<&OpenPr>) -> Option<Option<HoldReason>> {
    let body = open.map(|pr| &pr.body);
    if let Some(reason) = body.and_then(|body| body.held.first()) {
        return Some(Some(HoldReason::Line(reason.clone())));
    }
    if let Some(reason) = facts.handoff_held.as_ref()?.first() {
        return Some(Some(HoldReason::Line(reason.clone())));
    }
    Some(match body.map(|body| &body.merge_after) {
        Some(MergeAfter::Several(_)) => Some(HoldReason::SeveralMergeAfter),
        Some(MergeAfter::Unreadable(text)) => Some(HoldReason::UnreadableMergeAfter(text.clone())),
        Some(MergeAfter::None | MergeAfter::One(_)) | None => None,
    })
}

/// What the open PR still waits for; `None` when that cannot be told.
fn waits(pr: &OpenPr) -> Option<Option<WaitFor>> {
    if matches!(pr.body.merge_after, MergeAfter::One(_)) && !pr.merge_after_merged? {
        return Some(Some(WaitFor::MergeAfter));
    }
    if pr.draft {
        return Some(Some(WaitFor::Draft));
    }
    Some((pr.checks? == Checks::Pending).then_some(WaitFor::Checks))
}

/// The rows of an open PR that waits for nothing.
fn open_pr(facts: &Facts, pr: &OpenPr) -> Option<Class> {
    match pr.checks? {
        Checks::Cancelled if facts.reran => return Some(Class::CancelledAgain),
        Checks::Cancelled => return Some(Class::CancelledChecks),
        Checks::Red => return Some(Class::RedChecks),
        // Pending never gets here: it is a wait.
        Checks::Pending => return Some(Class::Waiting(WaitFor::Checks)),
        Checks::Green => {}
    }
    if pr.conflicting? {
        return Some(Class::Conflicting);
    }
    if !facts.reviewed && !docs_only(facts.changed_paths.as_ref()?) {
        return Some(Class::Unreviewed);
    }
    Some(if facts.contains_base? {
        Class::Ready
    } else {
        Class::Behind
    })
}

/// What the failures recorded for a head allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attempt {
    Clear,
    BackingOff,
    NeedsSession,
}

/// The class once the head's failed steps are counted: they only bear on a
/// class whose step acts.
pub fn after_failures(class: Class, attempt: Attempt) -> Class {
    match attempt {
        Attempt::BackingOff if class.step().acts() => Class::BackingOff,
        Attempt::NeedsSession if class.step().acts() => Class::FailedTwice,
        Attempt::Clear | Attempt::BackingOff | Attempt::NeedsSession => class,
    }
}

#[cfg(test)]
mod tests;
