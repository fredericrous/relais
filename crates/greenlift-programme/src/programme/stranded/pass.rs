//! One repository's pass: at most one step per branch, within the bounds of a
//! pass. The pull request in flight goes first, then those ready to merge,
//! then the oldest head. The caller probes, holds the lock, stores the
//! ledger and appends the events.

use std::cmp::Reverse;

use serde::Serialize;

use super::act::{self, Actor, Halt};
use super::ledger::{Judged, LedgerError, Repository};
use super::probe::{self, Branch};
use super::turn::{self, Left, Turn, Unread};
use super::{after_failures, Class, Event, FailedStep, Step, WaitFor};

/// Pushes and rebases together: each lands, and a land runs the push gates.
const MAX_LANDS: usize = 1;
const MAX_PRS_OPENED: usize = 5;
/// A merge puts the other branches behind.
const MAX_MERGES: usize = 1;
/// Why a `prog/` branch is not rebased under a shared primary (ADR-0122).
pub const NO_FORCE: &str =
    "a prog/ branch is never force-pushed; its next session merges the base into it";
/// How long a PR in flight may wait on one head for its checks or for the
/// forge to judge it: the line's own limit on holding a turn.
const IN_FLIGHT_WAIT_SECS: i64 = 2 * 60 * 60;
/// How long it may wait for its turn or its merge before the wait counts as a
/// failed step and the next one goes: where merge-when-green stops too.
const QUEUED_LIMIT_SECS: i64 = 3 * 60 * 60;

/// How the pass is to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub dry_run: bool,
    /// The disk floor leaves room for a rebase's worktree.
    pub rebase_allowed: bool,
    /// The machine shares its state with peers (ADR-0122): a peer's session
    /// may be pushing a `prog/` branch, so none is rebased and force-pushed.
    pub shared_primary: bool,
}

/// What the pass asks of its caller.
pub struct Hooks<'a> {
    /// The stop file or a signal: asked before each step.
    pub should_stop: &'a dyn Fn() -> bool,
    /// Told the branch and the step right before a step runs.
    pub before_step: &'a dyn Fn(&str, Step),
    /// Stores this repository's part of the ledger.
    pub persist: &'a mut dyn FnMut(&Repository) -> Result<(), LedgerError>,
    /// Appends one event; an error when the line was not written, which the
    /// caller reports.
    pub emit: &'a mut dyn FnMut(&Line) -> Result<(), String>,
}

/// One event of the pass.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Line {
    #[serde(serialize_with = "event_name")]
    pub kind: Event,
    /// Unix seconds.
    pub at: i64,
    pub repo: String,
    pub branch: String,
    pub pr: Option<u64>,
    pub head: String,
    pub owner: Option<String>,
    /// Why the branch is held.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// An event is written by its name.
fn event_name<S: serde::Serializer>(event: &Event, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_str(event.name())
}

/// What the pass did about one branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    Done,
    /// A dry run's answer for a step it would run.
    WouldDo,
    /// A bound of the pass, the disk floor or a stop left it for later.
    Deferred,
    /// Left for a later pass while this other pull request is finished.
    Finishing(u64),
    /// In flight, waiting for what this line says.
    Queued(String),
    /// The branch was not free.
    Refused(String),
    /// Whether the step was safe could not be told: reported.
    Unsafe(String),
    Failed(String),
    NeedsSession(String),
}

/// One branch after the pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub branch: String,
    pub head: String,
    /// The class the head has after its step.
    pub class: Class,
    pub outcome: Outcome,
}

/// What one repository's pass came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub rows: Vec<Row>,
    /// Why what a killed pass left could not all be removed.
    pub sweep_error: Option<String>,
    /// Why the merge line could not be read; the pass went on without it.
    pub line_errors: Vec<Unread>,
}

/// The places of a pass still free.
struct Places {
    lands: usize,
    prs: usize,
    merges: usize,
}

impl Places {
    /// The places `step` draws on; `None` for a step with no bound.
    fn of(&mut self, step: Step) -> Option<&mut usize> {
        match step {
            Step::Push | Step::RebaseAndLand => Some(&mut self.lands),
            Step::OpenPr => Some(&mut self.prs),
            Step::Merge => Some(&mut self.merges),
            Step::Leave
            | Step::Wait
            | Step::Report
            | Step::Hold
            | Step::NeedSession
            | Step::Rerun => None,
        }
    }
}

/// What the event of a step says of the branch.
struct Ran {
    head: String,
    pr: Option<u64>,
}

impl Ran {
    fn judged(branch: &Branch) -> Self {
        Self {
            head: branch.head.clone(),
            pr: branch.pr.as_ref().map(|(number, _)| *number),
        }
    }
}

/// Whether the pull request of `branch` keeps the place of the one in flight.
fn keeps_place(branch: &Branch) -> bool {
    let fresh = branch.facts.head_age_secs < IN_FLIGHT_WAIT_SECS;
    match branch.class {
        Class::Behind | Class::Ready | Class::CancelledChecks => true,
        Class::Waiting(WaitFor::Checks) | Class::Unknown(_) => fresh,
        Class::LiveOwner
        | Class::UnknownOwner
        | Class::Unpushed
        | Class::UnpushedDiverged
        | Class::UnpushedAfterMerge
        | Class::Held(_)
        | Class::InBase
        | Class::Waiting(WaitFor::MergeAfter | WaitFor::Draft)
        | Class::WaitedTooLong(_)
        | Class::Contained(_)
        | Class::TicketOpen
        | Class::ClosedUnmerged
        | Class::PlanActive
        | Class::NoPr
        | Class::MergedWithMore
        | Class::CancelledAgain
        | Class::RedChecks
        | Class::Conflicting
        | Class::Unreviewed
        | Class::BackingOff(_)
        | Class::FailedTwice(_) => false,
    }
}

fn number_of(branch: &Branch) -> Option<u64> {
    branch.pr.as_ref().map(|(number, _)| *number)
}

/// The pass under way.
struct Pass<'a, 'h> {
    actor: &'a Actor<'a>,
    options: Options,
    ledger: &'a mut Repository,
    hooks: Hooks<'h>,
    places: Places,
    /// The ledger's `in_flight` as this pass goes: a dry run changes this one
    /// alone.
    in_flight: Option<u64>,
    line_errors: Vec<Unread>,
}

impl Pass<'_, '_> {
    fn emit(
        &mut self,
        event: Event,
        branch: &Branch,
        ran: Ran,
        reason: Option<String>,
    ) -> Result<(), String> {
        (self.hooks.emit)(&Line {
            kind: event,
            at: self.actor.now,
            repo: self.actor.repo.to_string(),
            branch: branch.name.clone(),
            pr: ran.pr,
            head: ran.head,
            owner: branch.owner_id.clone(),
            reason,
        })
    }

    fn note(&mut self, unread: Unread) {
        if !self.line_errors.contains(&unread) {
            self.line_errors.push(unread);
        }
    }

    /// Stores which pull request is in flight.
    fn keep(&mut self, number: Option<u64>) -> Result<(), LedgerError> {
        self.in_flight = number;
        if self.options.dry_run || self.ledger.in_flight == number {
            return Ok(());
        }
        self.ledger.in_flight = number;
        self.ledger.queued_since = None;
        (self.hooks.persist)(self.ledger)
    }

    /// The one in flight waits for `why`: past the limit that is a failed
    /// step, so a line or a merge that never comes holds no other for good.
    fn queued(&mut self, branch: &Branch, step: Step, why: String) -> Result<Outcome, LedgerError> {
        let now = self.actor.now;
        let since = *self.ledger.queued_since.get_or_insert(now);
        let outcome = if now.saturating_sub(since) < QUEUED_LIMIT_SECS {
            Outcome::Queued(why)
        } else {
            let hours = QUEUED_LIMIT_SECS / 3600;
            let why = format!("still waiting after {hours} h: {why}");
            self.ledger.step_failed(&branch.head, step, &why, now);
            Outcome::Failed(why)
        };
        (self.hooks.persist)(self.ledger)?;
        Ok(outcome)
    }

    /// `number` stops being in flight and leaves the line. A pass ended by
    /// the stop file or a signal keeps it.
    fn release(&mut self, number: u64) -> Result<(), LedgerError> {
        if !self.options.dry_run {
            if (self.hooks.should_stop)() {
                return Ok(());
            }
            match turn::leave(self.actor.checkout(), number) {
                Left::Gone => {}
                Left::Unreadable(unread) => self.note(unread),
                // Still in flight: the next pass leaves the line.
                Left::Interrupted => return Ok(()),
            }
        }
        self.keep(None)
    }

    /// Renews the place of the pull request in flight while its checks run.
    fn renew(&mut self, number: u64) -> Result<Outcome, LedgerError> {
        if self.options.dry_run || (self.hooks.should_stop)() {
            return Ok(Outcome::Nothing);
        }
        Ok(match turn::take(self.actor.checkout(), number) {
            Turn::Held | Turn::NoLine => {
                self.ledger.queued_since = None;
                Outcome::Nothing
            }
            Turn::Waiting(line) => Outcome::Queued(line),
            Turn::Foreign(line) => {
                self.release(number)?;
                Outcome::Refused(line)
            }
            Turn::Unreadable(unread) => {
                self.note(unread);
                Outcome::Nothing
            }
            Turn::Interrupted => Outcome::Deferred,
        })
    }

    fn hold(&mut self, branch: &Branch) -> Result<Outcome, LedgerError> {
        if self.options.dry_run {
            return Ok(Outcome::WouldDo);
        }
        let reason = branch.class.reason();
        // An open ticket's session moves the head as it resumes: its hold is
        // said once for the branch and reason, not again at each head.
        let head = match branch.facts.ticket_open {
            Some(true) => "",
            Some(false) | None => &branch.head,
        };
        if self.ledger.said_hold(&branch.name, head, &reason) {
            return Ok(Outcome::Nothing);
        }
        // A hold whose line was lost is not recorded, so the next pass says
        // and pages it; the caller reports the lost line.
        let said = self.emit(
            Event::Held,
            branch,
            Ran::judged(branch),
            Some(reason.clone()),
        );
        if said.is_err() {
            return Ok(Outcome::Nothing);
        }
        self.ledger.first_hold(&branch.name, head, &reason);
        (self.hooks.persist)(self.ledger)?;
        Ok(Outcome::Done)
    }

    /// Runs a step that acts, if the bounds leave it a place.
    fn act(&mut self, branch: &Branch, step: Step) -> Result<Outcome, LedgerError> {
        let number = number_of(branch);
        let floor = step == Step::RebaseAndLand && !self.options.rebase_allowed;
        // No room for its rebase: one that needs none may go.
        if let Some(stuck) = number.filter(|_| floor && self.in_flight == number) {
            self.release(stuck)?;
        }
        if floor || self.places.of(step).is_some_and(|free| *free == 0) {
            return Ok(Outcome::Deferred);
        }
        if step == Step::RebaseAndLand
            && self.options.shared_primary
            && probe::ticket_of(&branch.name).is_some()
        {
            return self.no_force(branch, step);
        }
        let finishes = matches!(step, Step::RebaseAndLand | Step::Merge);
        let outcome = if self.options.dry_run {
            Outcome::WouldDo
        } else {
            // Stored first: a pass killed during a land comes back to it.
            if finishes {
                self.keep(number)?;
            }
            (self.hooks.before_step)(&branch.name, step);
            self.run(branch, step)?
        };
        // A step refused, waiting or not yet due leaves its place to the next
        // branch.
        let takes_place = match outcome {
            Outcome::Refused(_)
            | Outcome::Unsafe(_)
            | Outcome::Nothing
            | Outcome::Queued(_)
            | Outcome::Finishing(_) => false,
            Outcome::Done
            | Outcome::WouldDo
            | Outcome::Deferred
            | Outcome::Failed(_)
            | Outcome::NeedsSession(_) => true,
        };
        if takes_place {
            if let Some(free) = self.places.of(step) {
                *free -= 1;
            }
        }
        match outcome {
            // `ship` left the line itself.
            Outcome::Done | Outcome::WouldDo if step == Step::Merge => self.keep(None)?,
            Outcome::WouldDo if finishes => self.keep(number)?,
            Outcome::Done
            | Outcome::WouldDo
            | Outcome::Deferred
            | Outcome::Queued(_)
            | Outcome::Finishing(_) => {}
            Outcome::Refused(_)
            | Outcome::Unsafe(_)
            | Outcome::Nothing
            | Outcome::Failed(_)
            | Outcome::NeedsSession(_) => {
                if let Some(number) = number.filter(|_| self.in_flight == number) {
                    self.release(number)?;
                }
            }
        }
        Ok(outcome)
    }

    /// A `prog/` branch behind its base under a shared primary: held for its
    /// next session, as a conflicting rebase is, and never force-pushed.
    fn no_force(&mut self, branch: &Branch, step: Step) -> Result<Outcome, LedgerError> {
        let number = number_of(branch);
        if let Some(stuck) = number.filter(|_| self.in_flight == number) {
            self.release(stuck)?;
        }
        if !self.options.dry_run {
            let failed = FailedStep {
                step,
                error: NO_FORCE.to_string(),
            };
            self.ledger
                .needs_session(&branch.head, &failed, self.actor.now);
            (self.hooks.persist)(self.ledger)?;
        }
        Ok(Outcome::NeedsSession(NO_FORCE.to_string()))
    }

    /// The step itself; the outer error is a ledger that could not be stored.
    fn run_step(&mut self, branch: &Branch, step: Step) -> Result<Result<Ran, Halt>, LedgerError> {
        let actor = self.actor;
        let judged = Ran::judged(branch);
        Ok(match step {
            Step::Push => act::push(actor, branch).map(|head| Ran { head, ..judged }),
            Step::RebaseAndLand => {
                let ledger = &mut *self.ledger;
                let persist = &mut self.hooks.persist;
                let mut lost = None;
                let mut record = |rebased| {
                    ledger.record_rebase(rebased);
                    persist(ledger).map_err(|error| {
                        let why = error.to_string();
                        lost = Some(error);
                        Halt::Failed(why)
                    })
                };
                let landing = act::rebase_and_land(actor, branch, &mut record);
                for why in landing.unread {
                    self.note(why);
                }
                if let Some(error) = lost {
                    return Err(error);
                }
                landing.landed.map(|head| Ran { head, ..judged })
            }
            Step::OpenPr => act::open_pr(actor, branch).map(|(number, _)| Ran {
                pr: Some(number),
                ..judged
            }),
            Step::Rerun => act::rerun(actor, branch, self.ledger).map(|()| judged),
            Step::Merge => act::merge(actor, branch, self.hooks.should_stop).map(|()| judged),
            Step::Leave | Step::Wait | Step::Report | Step::Hold | Step::NeedSession => Ok(judged),
        })
    }

    fn run(&mut self, branch: &Branch, step: Step) -> Result<Outcome, LedgerError> {
        let now = self.actor.now;
        let outcome = match self.run_step(branch, step)? {
            Ok(ran) => {
                // Another branch's step does not end the wait of the one in
                // flight.
                if self.in_flight.is_some() && number_of(branch) == self.in_flight {
                    self.ledger.queued_since = None;
                }
                // The step is done either way: the caller reports a lost line.
                if let Some(event) = step.event() {
                    let _ = self.emit(event, branch, ran, None);
                }
                Outcome::Done
            }
            Err(Halt::Refused(why)) => return Ok(Outcome::Refused(why)),
            Err(Halt::Unsafe(why)) => return Ok(Outcome::Unsafe(why)),
            Err(Halt::NotYet(_)) => return Ok(Outcome::Nothing),
            Err(Halt::Interrupted) => return Ok(Outcome::Deferred),
            Err(Halt::Queued(why)) => return self.queued(branch, step, why),
            Err(Halt::Failed(why)) => {
                self.ledger.step_failed(&branch.head, step, &why, now);
                Outcome::Failed(why)
            }
            Err(Halt::NeedsSession(why)) => {
                let failed = FailedStep {
                    step,
                    error: why.clone(),
                };
                self.ledger.needs_session(&branch.head, &failed, now);
                Outcome::NeedsSession(why)
            }
        };
        (self.hooks.persist)(self.ledger)?;
        Ok(outcome)
    }

    fn branch(&mut self, branch: &Branch) -> Result<Outcome, LedgerError> {
        let number = number_of(branch);
        if let Some(gone) = number.filter(|_| self.in_flight == number && !keeps_place(branch)) {
            self.release(gone)?;
        }
        // The number of the PR in flight, when this branch is its own.
        let mine = number.filter(|_| self.in_flight == number);
        let step = branch.class.step();
        match step {
            Step::Leave | Step::Wait | Step::Report => match mine {
                Some(mine) if branch.class == Class::Waiting(WaitFor::Checks) => self.renew(mine),
                _ => Ok(Outcome::Nothing),
            },
            Step::NeedSession => Ok(Outcome::NeedsSession(branch.class.reason())),
            Step::Hold
            | Step::Push
            | Step::OpenPr
            | Step::Rerun
            | Step::RebaseAndLand
            | Step::Merge => {
                let other = self.in_flight.filter(|_| {
                    matches!(step, Step::RebaseAndLand | Step::Merge) && self.in_flight != number
                });
                if let Some(other) = other {
                    Ok(Outcome::Finishing(other))
                } else if (self.hooks.should_stop)() {
                    Ok(Outcome::Deferred)
                } else if step == Step::Hold {
                    self.hold(branch)
                } else {
                    self.act(branch, step)
                }
            }
        }
    }
}

/// Runs the pass over the probed branches. A dry run runs no step, emits
/// nothing and leaves the ledger alone. An error is a ledger that could not
/// be stored: no further step starts.
pub fn run(
    actor: &Actor<'_>,
    mut branches: Vec<Branch>,
    ledger: &mut Repository,
    options: Options,
    hooks: Hooks<'_>,
) -> Result<Report, LedgerError> {
    // The PR in flight, then those that need no rebase, then the head seen
    // longest ago.
    let in_flight = ledger.in_flight;
    branches.sort_by_key(|branch| {
        (
            in_flight.is_none() || number_of(branch) != in_flight,
            branch.class != Class::Ready,
            Reverse(branch.facts.head_age_secs),
            branch.name.clone(),
        )
    });
    let sweep_error = if options.dry_run || (hooks.should_stop)() {
        None
    } else {
        act::sweep_scratch(actor).err().map(|halt| halt.to_string())
    };
    let mut pass = Pass {
        actor,
        options,
        ledger,
        hooks,
        places: Places {
            lands: MAX_LANDS,
            prs: MAX_PRS_OPENED,
            merges: MAX_MERGES,
        },
        in_flight,
        line_errors: Vec::new(),
    };
    // Merged, closed, its branch gone or its owner back: it is not finished
    // here.
    if let Some(gone) =
        in_flight.filter(|_| !branches.iter().any(|branch| number_of(branch) == in_flight))
    {
        pass.release(gone)?;
    }
    let mut rows = Vec::new();
    let mut judged = Vec::new();
    for branch in branches {
        let outcome = pass.branch(&branch)?;
        let attempt = pass.ledger.attempt(&branch.head, actor.now);
        let class = after_failures(branch.class.clone(), attempt);
        judged.push(Judged {
            class: class.clone(),
            ..branch.judged()
        });
        rows.push(Row {
            branch: branch.name,
            head: branch.head,
            class,
            outcome,
        });
    }
    if !options.dry_run {
        pass.ledger.replace_branches(judged, actor.now);
        (pass.hooks.persist)(pass.ledger)?;
    }
    Ok(Report {
        rows,
        sweep_error,
        line_errors: pass.line_errors,
    })
}

#[cfg(test)]
mod tests;
