//! Stranded work, the pure part: what is known of one branch, and the class
//! and step that follow (docs/plans/2026-12-24-tick-finishes-stranded-work.md).
//! No process and no network in the table: [`probe`] reads the facts and
//! changes nothing, [`act`] runs the steps and [`pass`] orders them. An unknown fact never leads to a step: a row
//! that cannot be decided ends the table at [`Class::Unknown`].

use serde::{Deserialize, Serialize};

pub mod act;
pub mod board;
pub mod body;
pub mod forge;
pub mod intake;
pub mod ledger;
pub mod pass;
pub mod probe;
mod pull_request;
mod pulls_cache;
pub mod spawn;
pub mod turn;

use board::Owner;
use body::{docs_only, plain, BodyLines, Change, MergeAfter, PrName};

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
    /// The files the diff changes, each with what happened to it.
    pub changes: Option<Vec<Change>>,
    /// A passing review is on record for the head; a verdict that cannot be
    /// read is none.
    pub reviewed: bool,
    pub contains_base: Option<bool>,
    /// The cancelled checks of this head were already rerun.
    pub reran: bool,
    /// The open pull request to the default branch that already holds this
    /// one's changes; `None` also when git cannot tell.
    pub contained_in: Option<u64>,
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
    /// The pull requests `merge-after:` names, more than one.
    SeveralMergeAfter(Vec<PrName>),
    UnreadableMergeAfter(String),
}

/// A fact the table needed and no probe could answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Fact {
    PullRequests,
    Unpushed,
    Origin,
    Uncommitted,
    InBase,
    HandoffHeld,
    MergeAfterMerged,
    TicketOpen,
    PlanActive,
    Checks,
    Conflicting,
    Changes,
    ContainsBase,
}

impl Fact {
    const fn words(self) -> &'static str {
        match self {
            Self::PullRequests => "the pull request list",
            Self::Unpushed => "whether commits are unpushed",
            Self::Origin => "where origin's branch stands",
            Self::Uncommitted => "whether files are uncommitted",
            Self::InBase => "whether the patch is in the base",
            Self::HandoffHeld => "the ticket's Handoff",
            Self::MergeAfterMerged => "whether the merge-after PR is merged",
            Self::TicketOpen => "whether its ticket is open",
            Self::PlanActive => "whether its plan is active",
            Self::Checks => "the PR's checks",
            Self::Conflicting => "whether the PR conflicts",
            Self::Changes => "the files the diff changes",
            Self::ContainsBase => "whether the head contains the base",
        }
    }
}

/// The step that last failed on a head, and the last line of its error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FailedStep {
    pub step: Step,
    pub error: String,
}

/// The class of a branch: the rows of the plan's table, and why none applies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Class {
    LiveOwner,
    UnknownOwner,
    /// A fact the table needed could not be read.
    Unknown(Fact),
    Unpushed,
    /// Unpushed commits, and origin's branch holds others.
    UnpushedDiverged,
    /// Unpushed commits on a branch a pull request of which was merged.
    UnpushedAfterMerge,
    Held(HoldReason),
    InBase,
    Waiting(WaitFor),
    WaitedTooLong(WaitFor),
    /// All its changes are in this other open pull request.
    Contained(u64),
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
    BackingOff(FailedStep),
    /// A step failed twice on this head, or once beyond any retry.
    FailedTwice(FailedStep),
}

/// What the pass does with a class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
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
    pub const fn event(self) -> Option<Event> {
        match self {
            Self::Push | Self::RebaseAndLand => Some(Event::Pushed),
            Self::OpenPr => Some(Event::PrOpened),
            Self::Merge => Some(Event::Merged),
            Self::Hold => Some(Event::Held),
            Self::Leave | Self::Wait | Self::Report | Self::NeedSession | Self::Rerun => None,
        }
    }

    /// The step in words, for a listing.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Leave => "leave",
            Self::Wait => "wait",
            Self::Report => "report",
            Self::Hold => "hold",
            Self::NeedSession => "session request",
            Self::Push => "push",
            Self::OpenPr => "PR open",
            Self::Rerun => "rerun",
            Self::RebaseAndLand => "rebase and land",
            Self::Merge => "merge",
        }
    }
}

/// An event a step writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Pushed,
    PrOpened,
    Merged,
    Held,
}

impl Event {
    /// The name written in the event log.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Pushed => "stranded_pushed",
            Self::PrOpened => "stranded_pr_opened",
            Self::Merged => "stranded_merged",
            Self::Held => "stranded_held",
        }
    }
}

impl Class {
    pub const fn step(&self) -> Step {
        match self {
            Self::LiveOwner | Self::UnknownOwner | Self::Unknown(_) => Step::Leave,
            Self::Waiting(_) | Self::Contained(_) | Self::BackingOff(_) => Step::Wait,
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
            | Self::FailedTwice(_) => Step::NeedSession,
            Self::Unpushed => Step::Push,
            Self::NoPr => Step::OpenPr,
            Self::CancelledChecks => Step::Rerun,
            Self::Behind => Step::RebaseAndLand,
            Self::Ready => Step::Merge,
        }
    }

    /// The class's stable name, for a `--json` row: the data a class carries
    /// is in [`Class::reason`].
    pub const fn name(&self) -> &'static str {
        match self {
            Self::LiveOwner => "live-owner",
            Self::UnknownOwner => "unknown-owner",
            Self::Unknown(_) => "unknown",
            Self::Unpushed => "unpushed",
            Self::UnpushedDiverged => "unpushed-diverged",
            Self::UnpushedAfterMerge => "unpushed-after-merge",
            Self::Held(_) => "held",
            Self::InBase => "in-base",
            Self::Waiting(_) => "waiting",
            Self::WaitedTooLong(_) => "waited-too-long",
            Self::Contained(_) => "contained",
            Self::TicketOpen => "ticket-open",
            Self::ClosedUnmerged => "closed-unmerged",
            Self::PlanActive => "plan-active",
            Self::NoPr => "no-pr",
            Self::MergedWithMore => "merged-with-more",
            Self::CancelledChecks => "cancelled-checks",
            Self::CancelledAgain => "cancelled-again",
            Self::RedChecks => "red-checks",
            Self::Conflicting => "conflicting",
            Self::Unreviewed => "unreviewed",
            Self::Behind => "behind",
            Self::Ready => "ready",
            Self::BackingOff(_) => "backing-off",
            Self::FailedTwice(_) => "failed-twice",
        }
    }

    /// One line saying why, for the listing, the ledger and a brief.
    pub fn reason(&self) -> String {
        let text = match self {
            Self::LiveOwner => "its owner is live",
            Self::UnknownOwner => "owner unknown",
            Self::Unknown(fact) => return format!("could not read {}", fact.words()),
            Self::Unpushed => "commits on this machine only",
            Self::UnpushedDiverged => "unpushed commits, and origin's branch diverged",
            Self::UnpushedAfterMerge => "unpushed commits after a merged PR",
            Self::Held(HoldReason::Uncommitted) => "uncommitted files",
            Self::Held(HoldReason::Line(reason)) => return format!("held: {reason}"),
            Self::Held(HoldReason::SeveralMergeAfter(names)) => {
                let names: Vec<String> = names.iter().map(PrName::to_string).collect();
                return format!("merge-after names several PRs: {}", names.join(", "));
            }
            Self::Held(HoldReason::UnreadableMergeAfter(text)) => {
                let text = if text.is_empty() { "(empty)" } else { text };
                return format!("merge-after cannot be read: {text}");
            }
            Self::InBase => "its patch is already in the base",
            Self::Waiting(WaitFor::MergeAfter) => "waits for its merge-after PR",
            Self::Waiting(WaitFor::Draft) => "the PR is a draft",
            Self::Waiting(WaitFor::Checks) => "checks pending",
            Self::WaitedTooLong(WaitFor::MergeAfter) => "merge-after not merged after 24 h",
            Self::WaitedTooLong(WaitFor::Draft) => "still a draft after 24 h",
            Self::WaitedTooLong(WaitFor::Checks) => "checks still pending after 24 h",
            Self::Contained(number) => return format!("all its changes are in open PR #{number}"),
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
            Self::Ready => "green, contains the base",
            Self::BackingOff(FailedStep { step, error }) => {
                return format!("{} failed under an hour ago: {error}", step.words())
            }
            Self::FailedTwice(FailedStep { step, error }) => {
                return format!("{} failed for good on this head: {error}", step.words())
            }
        };
        text.to_string()
    }
}

/// The class of a branch: the plan's table in its order, first match wins.
pub fn classify(facts: &Facts) -> Class {
    match facts.owner {
        Owner::Live => Class::LiveOwner,
        Owner::Unknown => Class::UnknownOwner,
        Owner::Gone => table(facts).unwrap_or_else(Class::Unknown),
    }
}

/// The fact as an error as soon as a row needs one nobody could read.
fn table(facts: &Facts) -> Result<Class, Fact> {
    // A failed or cut PR list makes the branch unknown.
    let prs = facts.prs.as_ref().ok_or(Fact::PullRequests)?;
    // A closed PR beside an open one stops nothing.
    let closed = prs.closed_unmerged && prs.open.is_none();
    if facts.unpushed.ok_or(Fact::Unpushed)? && !closed {
        let origin = facts.origin.ok_or(Fact::Origin)?;
        return Ok(match origin {
            _ if prs.merged => Class::UnpushedAfterMerge,
            Origin::Diverged => Class::UnpushedDiverged,
            Origin::Absent | Origin::Ancestor => Class::Unpushed,
        });
    }
    if facts.uncommitted.ok_or(Fact::Uncommitted)? {
        return Ok(Class::Held(HoldReason::Uncommitted));
    }
    if facts.in_base.ok_or(Fact::InBase)? {
        return Ok(Class::InBase);
    }
    if let Some(hold) = held(facts, prs.open.as_ref())? {
        return Ok(Class::Held(hold));
    }
    if let Some(pr) = &prs.open {
        if let Some(wait) = waits(pr)? {
            return Ok(if facts.head_age_secs > WAIT_LIMIT_SECS {
                Class::WaitedTooLong(wait)
            } else {
                Class::Waiting(wait)
            });
        }
        if let Some(other) = facts.contained_in {
            return Ok(Class::Contained(other));
        }
    }
    if facts.ticket_open.ok_or(Fact::TicketOpen)? {
        return Ok(Class::TicketOpen);
    }
    if closed {
        return Ok(Class::ClosedUnmerged);
    }
    match &prs.open {
        Some(pr) => open_pr(facts, pr),
        None if prs.merged => Ok(Class::MergedWithMore),
        None if facts.plan_active.ok_or(Fact::PlanActive)? => Ok(Class::PlanActive),
        None => Ok(Class::NoPr),
    }
}

/// The `held:` and `merge-after:` row; an error when the Handoff is unread.
fn held(facts: &Facts, open: Option<&OpenPr>) -> Result<Option<HoldReason>, Fact> {
    let body = open.map(|pr| &pr.body);
    if let Some(reason) = body.and_then(|body| body.held.first()) {
        return Ok(Some(HoldReason::Line(reason.clone())));
    }
    let handoff = facts.handoff_held.as_ref().ok_or(Fact::HandoffHeld)?;
    if let Some(reason) = handoff.first() {
        return Ok(Some(HoldReason::Line(plain(reason))));
    }
    Ok(match body.map(|body| &body.merge_after) {
        Some(MergeAfter::Several(names)) => Some(HoldReason::SeveralMergeAfter(names.clone())),
        Some(MergeAfter::Unreadable(text)) => Some(HoldReason::UnreadableMergeAfter(text.clone())),
        Some(MergeAfter::None | MergeAfter::One(_)) | None => None,
    })
}

/// What the open PR still waits for; an error when that cannot be told.
fn waits(pr: &OpenPr) -> Result<Option<WaitFor>, Fact> {
    if matches!(pr.body.merge_after, MergeAfter::One(_))
        && !pr.merge_after_merged.ok_or(Fact::MergeAfterMerged)?
    {
        return Ok(Some(WaitFor::MergeAfter));
    }
    if pr.draft {
        return Ok(Some(WaitFor::Draft));
    }
    let checks = pr.checks.ok_or(Fact::Checks)?;
    Ok((checks == Checks::Pending).then_some(WaitFor::Checks))
}

/// The rows of an open PR that waits for nothing.
fn open_pr(facts: &Facts, pr: &OpenPr) -> Result<Class, Fact> {
    match pr.checks.ok_or(Fact::Checks)? {
        Checks::Cancelled if facts.reran => return Ok(Class::CancelledAgain),
        Checks::Cancelled => return Ok(Class::CancelledChecks),
        Checks::Red => return Ok(Class::RedChecks),
        // Pending never gets here: it is a wait.
        Checks::Pending => return Ok(Class::Waiting(WaitFor::Checks)),
        Checks::Green => {}
    }
    if pr.conflicting.ok_or(Fact::Conflicting)? {
        return Ok(Class::Conflicting);
    }
    if !facts.reviewed && !docs_only(facts.changes.as_ref().ok_or(Fact::Changes)?) {
        return Ok(Class::Unreviewed);
    }
    Ok(if facts.contains_base.ok_or(Fact::ContainsBase)? {
        Class::Ready
    } else {
        Class::Behind
    })
}

/// What the failures recorded for a head allow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attempt {
    Clear,
    BackingOff(FailedStep),
    NeedsSession(FailedStep),
}

/// The class once the head's failed steps are counted: they only bear on a
/// class whose step acts.
pub fn after_failures(class: Class, attempt: Attempt) -> Class {
    match attempt {
        Attempt::BackingOff(failed) if class.step().acts() => Class::BackingOff(failed),
        Attempt::NeedsSession(failed) if class.step().acts() => Class::FailedTwice(failed),
        Attempt::Clear | Attempt::BackingOff(_) | Attempt::NeedsSession(_) => class,
    }
}

#[cfg(test)]
mod tests;
