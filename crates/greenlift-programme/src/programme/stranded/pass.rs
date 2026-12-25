//! One repository's pass: at most one step per branch, oldest head first,
//! within the bounds of a pass. The caller probes, holds the lock, stores the
//! ledger and appends the events.

use std::cmp::Reverse;

use serde::Serialize;

use super::act::{self, Actor, Halt};
use super::ledger::{Judged, LedgerError, Repository};
use super::probe::Branch;
use super::{after_failures, Class, Event, FailedStep, Step};

/// Pushes and rebases together: each lands, and a land runs the push gates.
const MAX_LANDS: usize = 1;
const MAX_PRS_OPENED: usize = 5;
/// A merge puts the other branches behind.
const MAX_MERGES: usize = 1;

/// How the pass is to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub dry_run: bool,
    /// The disk floor leaves room for a rebase's worktree.
    pub rebase_allowed: bool,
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

fn run_step(
    actor: &Actor<'_>,
    branch: &Branch,
    step: Step,
    ledger: &mut Repository,
) -> Result<Ran, Halt> {
    let judged = Ran::judged(branch);
    match step {
        Step::Push => act::push(actor, branch).map(|head| Ran { head, ..judged }),
        Step::RebaseAndLand => {
            act::rebase_and_land(actor, branch, ledger).map(|head| Ran { head, ..judged })
        }
        Step::OpenPr => act::open_pr(actor, branch).map(|(number, _)| Ran {
            pr: Some(number),
            ..judged
        }),
        Step::Rerun => act::rerun(actor, branch, ledger).map(|()| judged),
        Step::Merge => act::merge(actor, branch).map(|()| judged),
        Step::Leave | Step::Wait | Step::Report | Step::Hold | Step::NeedSession => Ok(judged),
    }
}

/// The pass under way.
struct Pass<'a, 'h> {
    actor: &'a Actor<'a>,
    options: Options,
    ledger: &'a mut Repository,
    hooks: Hooks<'h>,
    places: Places,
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
        let floor = step == Step::RebaseAndLand && !self.options.rebase_allowed;
        if floor || self.places.of(step).is_some_and(|free| *free == 0) {
            return Ok(Outcome::Deferred);
        }
        let outcome = if self.options.dry_run {
            Outcome::WouldDo
        } else {
            (self.hooks.before_step)(&branch.name, step);
            self.run(branch, step)?
        };
        // A step refused or not yet due leaves its place to the next branch.
        let takes_place = match outcome {
            Outcome::Refused(_) | Outcome::Unsafe(_) | Outcome::Nothing => false,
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
        Ok(outcome)
    }

    fn run(&mut self, branch: &Branch, step: Step) -> Result<Outcome, LedgerError> {
        let now = self.actor.now;
        let outcome = match run_step(self.actor, branch, step, self.ledger) {
            Ok(ran) => {
                // The step is done either way: the caller reports a lost line.
                if let Some(event) = step.event() {
                    let _ = self.emit(event, branch, ran, None);
                }
                Outcome::Done
            }
            Err(Halt::Refused(why)) => return Ok(Outcome::Refused(why)),
            Err(Halt::Unsafe(why)) => return Ok(Outcome::Unsafe(why)),
            Err(Halt::NotYet(_)) => return Ok(Outcome::Nothing),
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
        let step = branch.class.step();
        match step {
            Step::Leave | Step::Wait | Step::Report => Ok(Outcome::Nothing),
            Step::NeedSession => Ok(Outcome::NeedsSession(branch.class.reason())),
            Step::Hold
            | Step::Push
            | Step::OpenPr
            | Step::Rerun
            | Step::RebaseAndLand
            | Step::Merge => {
                if (self.hooks.should_stop)() {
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
    // The head seen longest ago goes first.
    branches.sort_by_key(|branch| (Reverse(branch.facts.head_age_secs), branch.name.clone()));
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
    };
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
    Ok(Report { rows, sweep_error })
}

#[cfg(test)]
mod tests;
