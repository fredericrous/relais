//! Why a pass left a ready bumped ticket waiting: judged from what the pass
//! saw, kept beside the bump queue, journalled once per bump and reason, and
//! said in `pass.log` at each pass. The judgement itself changes nothing in
//! the start order.

use super::cause::{Cause, Halt, NOT_STARTED};
use super::eligible::pass_log;
use super::pass;
use super::start::Start;
use super::Pass;
use greenlift_programme::programme::bumps::waits::{self, Finding, Observed, Reason, Stuck, Waits};
use greenlift_programme::programme::bumps::{Bumps, Entry, TicketRef};
use greenlift_programme::programme::drive::{Decision, EventKind};
use greenlift_programme::programme::orchestrator;
use greenlift_programme::programme::place::StartPlace;
use greenlift_programme::programme::worktree_budget::{Budget, Charge, Named};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// What a pass saw on its way that the judgement of its bumps reads.
#[derive(Debug, Default)]
pub(super) struct Seen {
    /// Why the map's ready tickets that did not start wait.
    pub(super) map: Option<Cause>,
    /// How far each bumped ticket's start went, and where it was to run.
    starts: BTreeMap<String, (Start, StartPlace)>,
    /// By claim key, what the walk left of each repository's budget.
    pub(super) ledger_left: BTreeMap<String, usize>,
    /// The cluster seats the walk left; `None` when no walk counted them.
    seats: Option<u32>,
    /// What cut the walk short.
    halt: Option<Halt>,
}

/// The words of a finding's reason, from the map's cause. They are read away
/// from the drive's own output, so none points at it.
fn waiting_text(cause: &Cause) -> String {
    match cause.reason {
        Reason::MapFailed => "a sibling's launch failed; the next pass tries again",
        Reason::Stopped => "orchestrator stopped; greenlift orchestrator start",
        Reason::Interrupted => "interrupted",
        Reason::CapacityUnread => "capacity unread; the next pass asks again",
        Reason::StartsBusy => "another drive is starting tickets",
        Reason::Drift => "held by a drift verdict",
        Reason::Scope => "more tickets than the charter allows",
        Reason::EventRuns => "event runs go first",
        Reason::Other if cause.said == NOT_STARTED => "not started",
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

/// A line of `events.jsonl` about one bump's wait; the ticket and the time are
/// added when it is appended.
struct WaitEvent {
    kind: &'static str,
    facts: Vec<(&'static str, Value)>,
}

fn waits_for(reason: Reason, text: &str, budget: Observed) -> Finding {
    Finding::Waits {
        cause: waits::Cause::new(reason, text),
        budget,
    }
}

fn budget_text(repo: &str, left: usize) -> String {
    format!("worktree budget ({repo} allows {left})")
}

impl Pass<'_> {
    /// Keeps how far a bumped ticket's start went.
    pub(super) fn keep_start(&mut self, id: &str, start: Start, place: StartPlace) {
        self.report
            .observed
            .starts
            .insert(id.to_string(), (start, place));
    }

    pub(super) fn note_walk_end(
        &mut self,
        seats: u32,
        halt: Option<Halt>,
        ledger_left: &BTreeMap<String, usize>,
    ) {
        self.report.observed.ledger_left.clone_from(ledger_left);
        self.report.observed.seats = Some(seats);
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
            // A started ticket keeps its entry but waits for nothing.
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
            // A ticket a session runs waits for nothing.
            if self.running.contains(&key.id) {
                continue;
            }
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
        pass::tell(&pass::map_warning_lines(self.slug, line));
        self.report.say(format!("warning: {line}"));
    }

    fn finding(&mut self, id: &str) -> Finding {
        // An unmet `waits_on` is a state of its own, as a blocker is.
        if self.running.contains(id) || self.awaiting.contains_key(id) {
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
        if let Some((start, place)) = self.report.observed.starts.get(id).copied() {
            let Some(text) = start.unstarted() else {
                return Finding::NotWaiting;
            };
            // On the Mac the budget admitted it before its claim. The place is
            // the one it was started for: a failed cluster start moves the
            // ticket to the Mac, whose budget this pass never asked.
            let budget = match place {
                StartPlace::Mac => Observed::Room,
                StartPlace::Cluster => Observed::Unread,
            };
            return waits_for(Reason::StartFailed, text, budget);
        }
        let budget = self.observe_budget(id);
        let elsewhere = matches!(self.charged(id), Charge::Elsewhere(_));
        // The map's budget refusal says nothing of a ticket charged elsewhere.
        let map = self
            .report
            .observed
            .map
            .clone()
            .filter(|cause| !(elsewhere && cause.reason == Reason::WorktreeBudget));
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
        if let Observed::Refused { repo, left } = &budget {
            let text = budget_text(repo, *left);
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

    /// What admission would find now: the budget the ticket is charged to,
    /// read again.
    fn observe_budget(&mut self, id: &str) -> Observed {
        // With the seats not counted, one may be free: a ticket that could take
        // it is not known to wait on the Mac's budget.
        let seats = self.report.observed.seats.unwrap_or(u32::MAX);
        if self.place_of_start(id, seats) == StartPlace::Cluster {
            return Observed::Unread;
        }
        match self.charged(id) {
            Charge::Own => self.observe_own_budget(),
            Charge::Elsewhere(named) => self.observe_named_budgets(&named),
        }
    }

    /// What `budget` allows, within what the walk left of its repository.
    fn left_of(&self, budget: &Budget) -> usize {
        self.report
            .observed
            .ledger_left
            .get(&budget.repo_key)
            .map_or(budget.allowed, |left| budget.allowed.min(*left))
    }

    fn observe_own_budget(&mut self) -> Observed {
        let Some(budget) = self.worktree_budget() else {
            return Observed::Unread;
        };
        let left = self.left_of(&budget);
        if left == 0 {
            Observed::Refused {
                repo: budget.repo,
                left,
            }
        } else {
            Observed::Room
        }
    }

    /// The first full one of the repositories a ticket is charged to.
    fn observe_named_budgets(&mut self, named: &[Named]) -> Observed {
        let mut seen = Observed::Unread;
        for one in named {
            match self.budget_of(&one.name) {
                Some(budget) if self.left_of(&budget) == 0 => {
                    return Observed::Refused {
                        repo: budget.repo,
                        left: 0,
                    };
                }
                Some(_) => seen = Observed::Room,
                None => {}
            }
        }
        seen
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
            self.say_wait(&key.id, cause.text());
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
        let waiting = judgement.waiting.as_ref().map(|cause| WaitEvent {
            kind: "ticket_bump_waiting",
            facts: vec![
                ("reason", json!(cause.reason())),
                ("detail", cause.text().into()),
            ],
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

    fn stuck_event(&self, entry: &Entry, stuck: Stuck) -> WaitEvent {
        WaitEvent {
            kind: "ticket_bump_stuck",
            facts: vec![
                ("detail", budget_text(&stuck.repo, stuck.left).into()),
                ("at_ms", entry.at_ms.into()),
                ("waited_ms", stuck.waited_ms.into()),
            ],
        }
    }

    fn append_wait_event(&self, key: &TicketRef, event: WaitEvent) -> std::io::Result<()> {
        let mut line = json!({"kind": event.kind, "at": orchestrator::now_rfc3339(),
            "ticket": key.to_string(), "repo": key.repo});
        for (name, fact) in event.facts {
            line[name] = fact;
        }
        orchestrator::append_json(&self.state_dir, &line)
    }
}

#[cfg(test)]
mod tests;
