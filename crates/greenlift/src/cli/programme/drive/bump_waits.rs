//! Why a pass left a ready bumped ticket waiting: judged from what the pass
//! saw, kept beside the bump queue, journalled once per bump and reason, and
//! said in `pass.log` at each pass. The judgement itself changes nothing in
//! the start order.

use super::cause::{Cause, Halt};
use super::eligible::pass_log;
use super::start::Start;
use super::Pass;
use greenlift_programme::programme::bumps::waits::{self, Finding, Observed, Reason, Stuck, Waits};
use greenlift_programme::programme::bumps::{Bumps, Entry, TicketRef};
use greenlift_programme::programme::drive::{Decision, EventKind};
use greenlift_programme::programme::orchestrator;
use greenlift_programme::programme::place::StartPlace;
use greenlift_programme::programme::worktree_budget::Budget;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// What a pass saw on its way that the judgement of its bumps reads.
#[derive(Debug, Default)]
pub(super) struct Seen {
    /// Why the map's ready tickets that did not start wait.
    pub(super) map: Option<Cause>,
    /// How far each bumped ticket's start went.
    starts: BTreeMap<String, Start>,
    /// What the worktree budget allowed when the walk opened the map.
    first_allowed: Option<usize>,
    /// The cluster seats the walk left.
    seats: u32,
    /// What cut the walk short.
    halt: Option<Halt>,
}

/// The words of a finding's reason, from the map's cause.
fn waiting_text(cause: &Cause) -> String {
    match cause.reason {
        Reason::MapFailed => "a sibling's launch failed; see the drive's output",
        Reason::Stopped => "orchestrator stopped; greenlift orchestrator start",
        Reason::Interrupted => "interrupted",
        Reason::CapacityUnread => "capacity unread; see the drive's output",
        Reason::StartsBusy => "another drive is starting tickets",
        Reason::Drift => "held by a drift verdict",
        Reason::Scope => "more tickets than the charter allows",
        Reason::EventRuns => "event runs go first",
        Reason::StartFailed
        | Reason::WorktreeBudget
        | Reason::LoadHigh
        | Reason::HostFull
        | Reason::MainRed
        | Reason::DiskLow
        | Reason::Other => &cause.said,
    }
    .to_string()
}

fn waits_for(reason: Reason, text: &str, budget: Observed) -> Finding {
    Finding::Waits {
        cause: waits::Cause::new(reason, text),
        budget,
    }
}

impl Pass<'_> {
    /// Keeps how far a bumped ticket's start went.
    pub(super) fn keep_start(&mut self, id: &str, start: Start) {
        self.report.observed.starts.insert(id.to_string(), start);
    }

    pub(super) fn note_first_budget(&mut self, budget: Option<&Budget>) {
        self.report.observed.first_allowed = budget.map(|budget| budget.allowed);
    }

    pub(super) fn note_walk_end(&mut self, seats: u32, halt: Option<Halt>) {
        self.report.observed.seats = seats;
        self.report.observed.halt = halt;
    }

    /// The map holds more tickets than its charter: it starts nothing.
    pub(super) fn note_scope_tripped(&mut self) {
        self.report.observed.map = Some(Cause::new(
            Reason::Scope,
            "more tickets than the charter allows",
        ));
    }

    /// Judges every bump of the map that is still queued.
    pub(super) fn judge_bumps(&mut self) {
        for (key, entry) in self.queued_entries() {
            // A live start removed its entry; a dry run's is still there.
            if self
                .report
                .starts
                .iter()
                .any(|started| started.id == key.id)
            {
                continue;
            }
            let finding = self.finding(&key.id);
            self.record_wait(&key, &entry, &finding);
        }
    }

    /// Under the disk floor the pass read neither the frontier nor which
    /// bumps are ready: each queued one waits for the disk.
    pub(super) fn judge_bumps_under_the_floor(&mut self) {
        let finding = waits_for(
            Reason::DiskLow,
            "disk low; see what reap frees: greenlift programme reap --all --dry-run",
            Observed::Unread,
        );
        for (key, entry) in self.queued_entries() {
            self.record_wait(&key, &entry, &finding);
        }
    }

    /// The map's queued bumps with their arrival. It removes nothing: unlike
    /// `queued_bumps`, it may run before the pass knows what is open.
    fn queued_entries(&mut self) -> Vec<(TicketRef, Entry)> {
        match Bumps::in_state_dir(&self.state_dir).list() {
            Ok(entries) => entries
                .into_iter()
                .filter_map(|entry| Some((entry.key()?, entry)))
                .filter(|(key, _)| key.repo == self.repo && key.slug == self.slug)
                .collect(),
            Err(error) => {
                self.say_wait_warning(&format!("bump waits not judged: {error}"));
                Vec::new()
            }
        }
    }

    /// A warning that fails nothing.
    fn say_wait_warning(&mut self, line: &str) {
        eprintln!("greenlift: {}: warning: {line}", self.slug);
        self.report.say(format!("warning: {line}"));
    }

    fn finding(&mut self, id: &str) -> Finding {
        if self.running.contains(id) {
            return Finding::NotWaiting;
        }
        if self.report.main_red.held_back.iter().any(|held| held == id) {
            return waits_for(
                Reason::MainRed,
                "main is red; it waits for a repair",
                Observed::Unread,
            );
        }
        if self.ready.iter().any(|ready| ready == id) {
            return self.ready_finding(id);
        }
        if self.waits_for_its_judgement(id) {
            return waits_for(
                Reason::EventRuns,
                "its ended session waits for its judgement run",
                Observed::Unread,
            );
        }
        Finding::NotWaiting
    }

    fn waits_for_its_judgement(&self, id: &str) -> bool {
        let pending = self.pending.iter().any(|event| {
            event.kind == EventKind::Ended
                && event.ticket.as_deref() == Some(id)
                && self.decide(&event.key) != Decision::Skip
        });
        pending
            || self.events.events.values().any(|entry| {
                entry.kind == EventKind::Ended
                    && entry.ticket.as_deref() == Some(id)
                    && super::alive(entry)
            })
    }

    /// The first reason that applies to a ready ticket that did not start.
    fn ready_finding(&mut self, id: &str) -> Finding {
        if let Some(start) = self.report.observed.starts.get(id).copied() {
            let text = match start {
                Start::Unconfirmed => "its launch is unconfirmed",
                Start::Launched | Start::Skipped | Start::Failed | Start::Unstarted => {
                    "claim or launch did not start it"
                }
            };
            // The budget admitted it before its claim.
            let budget = match self.place_of_start(id, self.report.observed.seats) {
                StartPlace::Mac => Observed::Room,
                StartPlace::Cluster => Observed::Unread,
            };
            return waits_for(Reason::StartFailed, text, budget);
        }
        let budget = self.observe_budget(id);
        let map = self.report.observed.map.clone();
        // A sibling's failed launch, then a walk cut short, whatever else the
        // map's summary says.
        let cut = self
            .report
            .observed
            .halt
            .map(Halt::cause)
            .or_else(|| (self.interrupted)().then(|| Halt::Interrupted.cause()));
        let failed = map
            .as_ref()
            .filter(|cause| cause.reason == Reason::MapFailed);
        if let Some(cause) = failed.or(cut.as_ref()) {
            return waits_for(cause.reason, &waiting_text(cause), budget);
        }
        if let Observed::Refused { left } = budget {
            let text = self.budget_text(left);
            return waits_for(Reason::WorktreeBudget, &text, budget);
        }
        match map {
            // The walk's budget refusal that no longer holds.
            Some(cause) if cause.reason == Reason::WorktreeBudget => {
                waits_for(Reason::Other, &cause.said, budget)
            }
            Some(cause) => waits_for(cause.reason, &waiting_text(&cause), budget),
            None => waits_for(Reason::Other, "not started", budget),
        }
    }

    fn budget_text(&self, left: usize) -> String {
        format!("worktree budget ({} allows {left})", self.repo)
    }

    /// What admission would find now: the budget read again, less this map's
    /// own starts.
    fn observe_budget(&mut self, id: &str) -> Observed {
        if self.place_of_start(id, self.report.observed.seats) == StartPlace::Cluster {
            return Observed::Unread;
        }
        let Some(budget) = self.worktree_budget() else {
            return Observed::Unread;
        };
        let started = self.mac_launched();
        let left = self
            .report
            .observed
            .first_allowed
            .map_or(budget.allowed, |first| {
                budget.allowed.min(first.saturating_sub(started))
            });
        if left == 0 {
            Observed::Refused { left }
        } else {
            Observed::Room
        }
    }

    /// Says the wait and keeps it. The file is written beside its name, the
    /// events appended, then the file renamed: a crash repeats a line and
    /// loses none, and a directory that cannot be written appends none.
    fn record_wait(&mut self, key: &TicketRef, entry: &Entry, finding: &Finding) {
        let store = Waits::in_state_dir(&self.state_dir);
        let previous = store.read(key).unwrap_or_else(|error| {
            self.say_wait_warning(&format!("bump wait unread: {error}"));
            None
        });
        let now_ms = u64::try_from(self.now).unwrap_or(0).saturating_mul(1000);
        if let Finding::Waits { cause, .. } = finding {
            self.say_wait(&key.id, &cause.text);
        }
        let judgement = waits::judged(
            previous.as_ref(),
            &entry.ticket,
            entry.at_ms,
            finding,
            now_ms,
        );
        let Some(judgement) = judgement.filter(|_| !self.dry_run) else {
            return;
        };
        let staged = match store.stage(key, &judgement.wait) {
            Ok(staged) => staged,
            Err(error) => {
                self.say_wait_warning(&format!("bump wait not kept: {error}"));
                return;
            }
        };
        let waiting = judgement.waiting.as_ref().map(|cause| {
            json!({"kind": "ticket_bump_waiting", "reason": cause.reason,
                "detail": cause.text})
        });
        let stuck = judgement.stuck.map(|stuck| self.stuck_event(entry, stuck));
        for event in waiting.into_iter().chain(stuck) {
            if let Err(error) = self.append_wait_event(key, event) {
                staged.discard();
                self.say_wait_warning(&format!("could not record the bump wait: {error}"));
                return;
            }
        }
        if let Err(error) = staged.commit() {
            self.say_wait_warning(&format!("bump wait not kept: {error}"));
        }
    }

    fn say_wait(&mut self, id: &str, text: &str) {
        let line = format!("bump waits {id}: {text}");
        if self.dry_run {
            self.report.say(line);
        } else if let Err(error) = pass_log(&self.own_dir, &line) {
            self.say_wait_warning(&format!("could not write pass.log: {error}"));
        }
    }

    fn stuck_event(&self, entry: &Entry, stuck: Stuck) -> Value {
        json!({"kind": "ticket_bump_stuck", "detail": self.budget_text(stuck.left),
            "at_ms": entry.at_ms, "waited_ms": stuck.waited_ms})
    }

    fn append_wait_event(&self, key: &TicketRef, mut event: Value) -> std::io::Result<()> {
        if let Some(object) = event.as_object_mut() {
            object.insert("at".into(), orchestrator::now_rfc3339().into());
            object.insert("ticket".into(), key.to_string().into());
            object.insert("repo".into(), key.repo.clone().into());
        }
        orchestrator::append_json(&self.state_dir, &event)
    }
}

#[cfg(test)]
mod tests;
