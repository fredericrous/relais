//! The pass starts bumped and ready tickets within the budget.

use super::super::repos::{Asker, Cloner};
use super::super::CliError;
use super::eligible::{capacity_line, pass_log};
use super::pass::{command, first_line};
use super::{alive, CapacityAnswer, Pass, PROBE_WALL};
use greenlift_core::disk::DiskProbe;
use greenlift_programme::programme::budget;
use greenlift_programme::programme::bumps::{Bumps, TicketRef};
use greenlift_programme::programme::drive::{self, Event, EventKind};
use greenlift_programme::programme::launch::record;
use greenlift_programme::programme::model::MapStatus;
use greenlift_programme::programme::repos::Held;
use greenlift_programme::programme::worktree_budget;

/// How far one ticket's start went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Start {
    /// Its claim was asked for, whatever came of it.
    Tried,
    /// A repository it needs is not there: nothing was claimed.
    NoRepository,
}

impl Pass<'_> {
    /// The bump phase (f205): the queued ready tickets start first, at the
    /// slots `capacity --bumped` frees, never over the worktree budget.
    fn start_bumped(&mut self) -> Result<(), CliError> {
        let queued = self.queued_ids();
        let bumped: Vec<String> = self
            .ready
            .iter()
            .filter(|id| queued.contains(id))
            .cloned()
            .collect();
        if bumped.is_empty() || (self.interrupted)() {
            return Ok(());
        }
        let budget = self.worktree_budget();
        let admissible = budget
            .as_ref()
            .map_or(bumped.len(), |budget| budget.allowed.min(bumped.len()));
        let answer: CapacityAnswer = self.ask(
            &["programme", "capacity"],
            &["--dir", &self.dir_arg, "--json", "--bumped"],
        )?;
        let take = answer.free.min(admissible);
        for id in bumped.iter().take(take) {
            if (self.interrupted)() {
                break;
            }
            let key = self.queue_key(id);
            if self.dry_run {
                self.say_would_clone(id);
                self.report.say(format!("would launch {id} (bumped)"));
                self.report.launched += 1;
                self.ready.retain(|ready| ready != id);
                continue;
            }
            self.report.say(format!("starting bumped {key}"));
            let before = self.launched;
            self.start_one(id)?;
            if self.launched > before {
                self.settle_bump(id, answer.free, take);
            } else {
                self.journal_bump(
                    "ticket_bump_failed",
                    &key,
                    &[("reason", "claim or launch did not start it".into())],
                );
            }
            // Started or failed, it was tried: the normal phase does not retry it.
            self.ready.retain(|ready| ready != id);
        }
        Ok(())
    }

    /// A launched ticket that was queued leaves the queue and its launch is
    /// journalled with who bumped it and why. Any other ticket is a no-op.
    fn settle_bump(&mut self, id: &str, free: usize, take: usize) {
        let key = self.queue_key(id);
        let Ok(ticket) = TicketRef::parse(&key) else {
            return;
        };
        let removed = Bumps::in_state_dir(&self.state_dir).remove(&ticket);
        match removed {
            Ok(None) => {}
            Err(error) => self.warn(format!(
                "could not remove {key} from the bump queue: {error}"
            )),
            Ok(Some(entry)) => self.journal_bump(
                "ticket_bump_launched",
                &key,
                &[
                    ("by", entry.by.into()),
                    ("why", entry.why.into()),
                    ("free", free.into()),
                    ("take", take.into()),
                ],
            ),
        }
    }

    /// Capacity, then claim and start each ticket it allows.
    pub(super) fn start_ready(&mut self) -> Result<(), CliError> {
        if self.ready.is_empty() || (self.interrupted)() {
            return Ok(());
        }
        self.start_bumped()?;
        if self.ready.is_empty() {
            // Only bumped tickets were ready: what is unclaimed is nothing.
            if self.launched > 0 && !self.dry_run {
                self.record_demand(0);
            }
            return Ok(());
        }
        let normal_from = self.launched;
        let budget = self.worktree_budget();
        // A map the budget holds back publishes only the demand it can run,
        // so standing maps do not yield slots to it (ADR-0017).
        let admissible = budget.as_ref().map_or(self.ready.len(), |budget| {
            budget.allowed.min(self.ready.len())
        });
        let count = admissible.to_string();
        let mut tail = vec!["--dir", &self.dir_arg, "--json"];
        if !self.dry_run {
            tail.extend(["--ready", &count]);
        }
        let answer: CapacityAnswer = self.ask(&["programme", "capacity"], &tail)?;
        let take = answer.free.min(admissible);
        self.note_budget(budget.as_ref(), take, answer.free);
        let launched_before = self.launched;
        let mut failure = None;
        let mut tried = 0;
        for id in &self.ready.clone() {
            if tried == take || (self.interrupted)() {
                break;
            }
            tried += 1;
            if self.dry_run {
                if self.events.released.contains_key(id) {
                    self.report.say(format!("released {id}: would launch"));
                }
                self.say_would_clone(id);
                self.report.say(format!("would launch {id}"));
                self.report.launched += 1;
            } else {
                let before = self.launched;
                match self.start_one(id) {
                    Ok(Start::Tried) => {}
                    // It took no slot: the next ticket gets its turn.
                    Ok(Start::NoRepository) => tried -= 1,
                    Err(error) => {
                        failure = Some(error);
                        break;
                    }
                }
                if self.launched > before {
                    self.settle_bump(id, answer.free, take);
                }
            }
        }
        if !self.dry_run {
            self.log_capacity(&answer, launched_before, budget.as_ref().map(|b| b.allowed));
        }
        if let Some(error) = failure {
            return Err(error);
        }
        if self.launched > 0 {
            // What is still unclaimed stops counting the launched as demand.
            self.record_demand(admissible.saturating_sub(self.launched - normal_from));
        }
        Ok(())
    }

    /// Records the map's remaining unclaimed ready count as demand.
    pub(super) fn record_demand(&mut self, left: usize) {
        let left = left.to_string();
        // A probe too: its want record is written to a temporary file and
        // renamed, so a kill at the wall leaves no half record.
        let ran = self.relais.probe(
            &command(
                &["programme", "capacity"],
                &["--dir", &self.dir_arg, "--ready", &left, "--json"],
            ),
            PROBE_WALL,
        );
        if !matches!(&ran, Ok(ran) if ran.code == 0) {
            self.warn(format!("demand not recorded: {}", first_line(&ran)));
        }
    }

    /// The pass's capacity answer, one `pass.log` line (f109), so the wait of
    /// ready tickets can be counted later: `capacity ready=R free=F demand=D
    /// cushion=C launched=L`, and ` yielded=<slugs>` when a standing map
    /// left slots to ticket maps.
    fn log_capacity(
        &mut self,
        answer: &CapacityAnswer,
        launched_before: usize,
        budget: Option<usize>,
    ) {
        let line = capacity_line(
            self.ready.len(),
            answer,
            self.launched.saturating_sub(launched_before),
            budget,
        );
        if let Err(error) = pass_log(&self.own_dir, &line) {
            self.warn(format!("could not write pass.log: {error}"));
        }
    }

    /// The repository's worktree budget for this pass (f200), `None` when it
    /// is off: no footprint recorded, free space unread, or the running
    /// launches unreadable (said once).
    pub(super) fn worktree_budget(&mut self) -> Option<worktree_budget::Budget> {
        let repo_key = self.disk.repo_key.clone()?;
        let free = self.disk.free?;
        let footprint = worktree_budget::Footprints::read(&self.state_dir).footprint(&repo_key)?;
        let launches = record::launches_dir(&self.state_dir);
        let in_flight = match worktree_budget::in_flight(&launches, &repo_key, self.now) {
            Ok(count) => count,
            Err(error) => {
                self.warn(format!(
                    "worktree budget off: {}: {error}",
                    launches.display()
                ));
                return None;
            }
        };
        worktree_budget::Budget::of(
            &self.repo,
            &repo_key,
            free,
            self.disk.floor,
            Some(footprint),
            in_flight,
        )
    }

    /// Says a pass the budget caps, and pages it once per episode: capped is
    /// the budget starting fewer than the ready tickets the host would take.
    fn note_budget(&mut self, budget: Option<&worktree_budget::Budget>, take: usize, host: usize) {
        let ready = self.ready.len();
        let capped = budget.filter(|budget| budget.allowed < ready.min(host));
        if let Some(budget) = capped {
            let line = budget.line(take, ready);
            if !self.dry_run {
                eprintln!("relais: {}: {line}", self.slug);
                if let Err(error) = pass_log(&self.own_dir, &line) {
                    self.warn(format!("could not write pass.log: {error}"));
                }
            }
            self.report.say(line);
        }
        if self.dry_run {
            return;
        }
        let event = capped.map(|budget| budget.event(self.slug, ready));
        if let Err(error) =
            worktree_budget::note_episode(&self.state_dir, &self.own_dir, event.as_ref())
        {
            self.warn(format!("could not record worktree_budget: {error}"));
        }
    }

    /// The repositories the ticket works in: the ones it names, and the
    /// map's own.
    fn repositories_of(&self, id: &str) -> Option<(std::path::PathBuf, Vec<String>)> {
        let guard = self.main_red.as_ref()?;
        let mut names = guard.tickets.get(id)?.repos.clone();
        let own = self.disk.repo_dir.file_name();
        names.extend(own.map(|name| name.to_string_lossy().into_owned()));
        Some((guard.root.clone(), names))
    }

    /// Locks the ticket's repositories and clones back the removed ones, or
    /// says why the ticket waits.
    fn with_repositories(&mut self, id: &str) -> Option<Vec<Held>> {
        let Some((root, names)) = self.repositories_of(id) else {
            return Some(Vec::new());
        };
        let disk = (
            &greenlift_core::disk::StatvfsProbe as &dyn DiskProbe,
            self.disk.floor,
        );
        let brought = Cloner::new(&self.state_dir, &root, disk, Asker::Drive).bring_back(&names);
        match brought {
            Ok(held) => Some(held),
            Err(unmet) => {
                let line = format!("skipped {id}: {}", unmet.line());
                if unmet.failed() {
                    self.warn(line);
                } else {
                    eprintln!("relais: {}: {line}", self.slug);
                    self.report.say(line);
                }
                None
            }
        }
    }

    fn say_would_clone(&mut self, id: &str) {
        let Some((root, names)) = self.repositories_of(id) else {
            return;
        };
        let disk = (
            &greenlift_core::disk::StatvfsProbe as &dyn DiskProbe,
            self.disk.floor,
        );
        let cloner = Cloner::new(&self.state_dir, &root, disk, Asker::Drive);
        for name in cloner.removed_among(&names) {
            self.report.say(format!("would clone {name}"));
        }
    }

    fn start_one(&mut self, id: &str) -> Result<Start, CliError> {
        // Held until the claim is written: from then on the claim keeps them.
        let Some(repositories) = self.with_repositories(id) else {
            return Ok(Start::NoRepository);
        };
        super::super::claim_cli::heal_merge_driver(std::path::Path::new(&self.dir_arg));
        let claimed = self.run(
            &["programme", "claim"],
            &[
                self.slug,
                id,
                "--dir",
                &self.dir_arg,
                "--session",
                &self.pass_session,
            ],
        )?;
        drop(repositories);
        if claimed.code != 0 {
            let reason = claimed.stderr.lines().next().unwrap_or("not claimed");
            self.report.say(format!("skipped {id}: {reason}"));
            return Ok(Start::Tried);
        }
        self.unlaunched.insert(id.to_string());
        self.report.say(format!("claimed {id}"));
        if (self.interrupted)() {
            return Ok(Start::Tried);
        }
        let choice = budget::ticket_launch(self.budget.step, self.budget.of(Some(id)));
        if let Some(file) = &choice.skipped_by {
            self.say_skipped(Some(id), file, choice.model.unwrap_or_default());
        }
        let mut tail = vec![
            self.slug,
            id,
            "--dir",
            &self.dir_arg,
            "--driver",
            &self.pass_session,
            "--detach",
        ];
        if let Some(model) = choice.model {
            tail.extend(["--model", model]);
        }
        if let Some(cap) = choice.cap {
            tail.extend(["--budget-cap", cap]);
        }
        let started = self.relais.run(&command(&["programme", "launch"], &tail));
        match &started {
            Ok(ran) if ran.code == 0 => {
                self.unlaunched.remove(id);
                self.launched += 1;
                self.report.launched += 1;
                let line = format!(
                    "launched {id} {}",
                    ran.stdout.trim().trim_start_matches("started ")
                );
                // The digest counts the day's `launched` lines of pass.log.
                if let Err(error) = pass_log(&self.own_dir, &line) {
                    self.warn(format!("could not write pass.log: {error}"));
                }
                self.report.say(line);
                self.consume_release(id);
            }
            _ => {
                // A claim whose launch failed to start is released at once.
                self.warn(format!("failed {id}: {}", first_line(&started)));
                self.release_unlaunched();
            }
        }
        Ok(Start::Tried)
    }

    /// Removes the release of `id` once its launch started (f280). A write
    /// that fails is healed by the next pass, which reads the new launch row
    /// at or after the release; a launch that never started keeps it.
    fn consume_release(&mut self, id: &str) {
        if self.events.released.remove(id).is_none() {
            return;
        }
        self.report.say(format!("released {id}: launched"));
        if let Err(error) = self.events.write(&self.store_path) {
            self.warn(format!("could not clear the release of {id}: {error}"));
        }
    }

    /// Drained: nothing runs, nothing is ready, nothing is evented.
    pub(super) fn add_drained(&mut self) {
        let evented = self
            .events
            .events
            .values()
            .any(|entry| entry.ticket.is_some() && alive(entry));
        let drained = self.running.is_empty()
            && self.ready.is_empty()
            && self.pending.is_empty()
            && !evented
            && self.launched == 0
            && self.report.main_red.held_back.is_empty()
            && matches!(self.status, Some(MapStatus::Approved));
        if !drained {
            return;
        }
        let detail = if self.open.is_empty() {
            "every ticket is closed or out of scope".to_string()
        } else {
            let open = self.open.iter().cloned().collect::<Vec<_>>().join(", ");
            format!("open and not ready: {open}")
        };
        self.pending.push(Event {
            key: drive::drained_key(&self.open, &self.closed),
            kind: EventKind::Drained,
            ticket: None,
            detail,
        });
    }
}
