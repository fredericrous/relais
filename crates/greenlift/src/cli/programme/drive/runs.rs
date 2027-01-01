//! The pass starts one model run for an event, and settles the runs.

use super::super::CliError;
use super::eligible::spawn_failure_cause;
use super::eligible::{io_error, pass_log};
use super::events::Preview;
use super::holds;
use super::main_red;
use super::pass;
use super::pass::{next_attempt, RetryCost};
use super::{alive, event_grant, hold_class_of, next_waits, retained, Pass, WaitLift};
use greenlift_programme::programme::budget;
use greenlift_programme::programme::drive::{
    self, Decision, Entry, Event, EventKind, LaunchRow, ReasonClass, RunState, TicketHolds,
};
use greenlift_programme::programme::launch::record;
use greenlift_programme::programme::launch::{self as session, Launch, Launcher};
use greenlift_programme::programme::reap::{self, give_back};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// What earlier runs of a fold answered.
struct Earlier {
    /// The newest answer.
    answer: String,
    /// The result file it was read from.
    path: PathBuf,
    /// The result files of the older answers, newest first.
    older: Vec<PathBuf>,
}

impl Pass<'_> {
    /// Writes the event's key, then spawns the run; a failed spawn puts the
    /// key back as it was, so the next tick retries with the same count.
    pub(super) fn start_run(
        &mut self,
        launcher: &dyn Launcher,
        event: &Event,
        decision: Decision,
        model: &str,
        repo_dir: &Path,
    ) -> Result<bool, CliError> {
        let answer = self.answer_of(event);
        let answer_file = record::result_path(&record::launches_dir(&self.state_dir), &event.key);
        let slug = self.slug;
        let preview_key = match self.preview_without_plan(event, repo_dir) {
            Preview::Judged(key) => key,
            // Neither run nor written: the next pass judges it.
            Preview::Cut => {
                self.reserved.remove(&event.key);
                self.report.events = self.report.events.saturating_sub(1);
                return Ok(false);
            }
        };
        let run_session = session::new_session_id().map_err(io_error)?;
        let runs_dir = self.own_dir.join("runs");
        std::fs::create_dir_all(&runs_dir).map_err(io_error)?;
        // A retry (the last run executed and failed) counts one more attempt
        // and keeps that run's session; a key that never ran keeps its count.
        let previous = self.events.events.get(&event.key).cloned();
        let network_down = decision == Decision::Retry && self.last_run_cause(&event.key).is_some();
        // A dead-network run is free for NETWORK_RETRIES_MAX runs in a row,
        // so a permanent fault that reads like one still ends.
        let free = network_down
            && previous
                .as_ref()
                .is_some_and(|entry| entry.network_retries < drive::NETWORK_RETRIES_MAX);
        let cost = if free {
            RetryCost::Free
        } else {
            RetryCost::Counted
        };
        let (attempts, earlier, network_retries) = next_attempt(previous.as_ref(), decision, cost);
        // A rerun the guard lifted is no backoff rerun: it never counts.
        // One the person re-armed (f221) starts its waits over.
        let waits = previous.as_ref().map_or(0, |entry| {
            if entry.rerun {
                return 0;
            }
            let lift = if matches!(self.main_red_wait(entry), Some(main_red::RedState::Clear)) {
                WaitLift::Lifted
            } else {
                WaitLift::Standing
            };
            next_waits(entry.waits, decision, lift)
        });
        let red_note = match event.kind {
            EventKind::Held | EventKind::Ended => self.main_red_note(event.ticket.as_deref()),
            EventKind::Done
            | EventKind::Drained
            | EventKind::Relay
            | EventKind::Waiting
            | EventKind::MainRed
            | EventKind::Finish => None,
        };
        self.events.events.insert(
            event.key.clone(),
            Entry {
                attempts,
                earlier,
                network_retries,
                waits,
                preview_relaunch: preview_key.is_some(),
                left_checked: event.kind == EventKind::Done,
                ..Entry::pending(
                    run_session.clone(),
                    event.kind,
                    event.ticket.clone(),
                    self.now,
                )
            },
        );
        self.events.write(&self.store_path).map_err(io_error)?;
        let earlier = self.earlier_answers(event, previous.as_ref());
        let ticket_file = event.ticket.as_ref().map_or_else(
            || format!("docs/programmes/{slug}/map.md"),
            |id| format!("docs/programmes/{slug}/{id}.md"),
        );
        let launch = Launch {
            session: run_session.clone(),
            driver: self.pass_session.clone(),
            name: format!("{slug}/{}", event.kind.word()),
            cwd: repo_dir.to_path_buf(),
            brief: drive::brief_with_main_red(
                event,
                repo_dir,
                slug,
                &ticket_file,
                &run_session,
                &drive::Said {
                    answer: answer.as_deref(),
                    answer_path: answer.as_ref().map(|_| answer_file.as_path()),
                    truncated: answer.as_deref().is_some_and(drive::answer_truncated),
                    preview_without_plan: preview_key.as_deref(),
                    anchored: self.anchored,
                    earlier: earlier.as_ref().map(|earlier| drive::EarlierAnswer {
                        answer: &earlier.answer,
                        path: &earlier.path,
                        older: &earlier.older,
                    }),
                },
                red_note.as_ref(),
            ),
            model: Some(model.to_string()),
            budget_cap: None,
            permission_mode: "bypassPermissions".to_string(),
            result_file: record::result_path(&runs_dir, &run_session),
            grant: event_grant(slug, event.ticket.as_deref()),
        };
        match launcher.start(&launch) {
            Ok(running_run) => {
                // Before a write can fail: the run is alive.
                self.take_place(&event.key);
                if let Some(entry) = self.events.events.get_mut(&event.key) {
                    entry.state = RunState::Started;
                    entry.pid = running_run.pid();
                    entry.process_start = entry.pid.and_then(greenlift_core::procs::start_time);
                }
                self.events.write(&self.store_path).map_err(io_error)?;
                self.log_done(event);
                self.say_relaunch_asked(event, preview_key.as_deref(), previous.as_ref());
                self.report.say(format!(
                    "event {} {} -> {model} {run_session}",
                    event.kind.word(),
                    event
                        .ticket
                        .as_deref()
                        .or_else(|| drive::finish_branch(&event.key))
                        .unwrap_or(slug)
                ));
                Ok(true)
            }
            Err(error) => self.start_failed(event, previous, &error),
        }
    }

    /// What the earlier runs of a `done` event answered. A missing, partial or
    /// error result is skipped; an unreadable one is warned about and skipped.
    fn earlier_answers(&self, event: &Event, previous: Option<&Entry>) -> Option<Earlier> {
        let (EventKind::Done, Some(previous)) = (event.kind, previous) else {
            return None;
        };
        let mut found: Option<Earlier> = None;
        let runs_dir = self.own_dir.join("runs");
        let sessions = std::iter::once(&previous.session)
            .chain(previous.earlier.iter().rev().map(|run| &run.session));
        for session_id in sessions {
            let bytes = match record::read_result_file(&runs_dir, session_id) {
                Ok(Some(bytes)) => bytes,
                Ok(None) => continue,
                Err(error) => {
                    // Not a pass failure: the run starts either way.
                    pass::tell_map(
                        self.slug,
                        &format!("could not read the answer of run {session_id}: {error}"),
                    );
                    continue;
                }
            };
            let read = session::read_result(&bytes, session_id);
            if !read.answered() {
                continue;
            }
            let Some(answer) = read.result else {
                continue;
            };
            let path = record::result_path(&runs_dir, session_id);
            match &mut found {
                Some(earlier) => earlier.older.push(path),
                None => {
                    found = Some(Earlier {
                        answer,
                        path,
                        older: Vec::new(),
                    });
                }
            }
        }
        found
    }

    /// A spawn that failed gives its place back and puts the event's key back
    /// as it was, then warns.
    fn start_failed(
        &mut self,
        event: &Event,
        previous: Option<Entry>,
        error: &std::io::Error,
    ) -> Result<bool, CliError> {
        self.reserved.remove(&event.key);
        match previous {
            Some(entry) => self.events.events.insert(event.key.clone(), entry),
            None => self.events.events.remove(&event.key),
        };
        self.events.write(&self.store_path).map_err(io_error)?;
        let cause = spawn_failure_cause(error);
        self.warn(format!("failed event {}: {error}{cause}", event.key));
        Ok(false)
    }

    /// The digest counts the day's `done` lines of pass.log as closures: a
    /// DONE report's run folds the ticket's closure into the map.
    fn log_done(&mut self, event: &Event) {
        let (EventKind::Done, Some(ticket)) = (event.kind, &event.ticket) else {
            return;
        };
        if let Err(error) = pass_log(&self.own_dir, &format!("done {ticket}")) {
            self.warn(format!("could not write pass.log: {error}"));
        }
    }

    /// A ticket still held after its run is recorded once, a stale run
    /// once, and old finished entries leave the store.
    pub(super) fn settle(&mut self) -> Result<(), CliError> {
        if self.dry_run {
            return Ok(());
        }
        let now = self.now;
        let ready: BTreeSet<&String> = self.ready.iter().collect();
        let mut changed = false;
        let mut warnings = Vec::new();
        let mut unpushed = Vec::new();
        let runs_dir = self.own_dir.join("runs");
        let red_waits: BTreeSet<String> = self
            .events
            .events
            .iter()
            .filter(|(_, entry)| self.main_red_wait(entry) == Some(main_red::RedState::Red))
            .map(|(key, _)| key.clone())
            .collect();
        let ticket_holds = &self.events.holds;
        for (key, entry) in &mut self.events.events {
            if alive(entry) {
                if now - entry.started_at > drive::STALE_SECS && !entry.stale_said {
                    let line = format!("stale run {} for event {key}", entry.session);
                    match pass_log(&self.own_dir, &line) {
                        Ok(()) => {
                            entry.stale_said = true;
                            changed = true;
                        }
                        Err(error) => warnings.push(format!("could not write pass.log: {error}")),
                    }
                }
                continue;
            }
            let Some(ticket) = entry.ticket.clone() else {
                continue;
            };
            // A `HELD wait` with re-runs left is not paged: the tick runs it
            // again (t45).
            // One that released its ticket is the walk's to start.
            let waiting = entry.place_released
                || drive::wait_pending(entry, hold_class_of(entry, &runs_dir))
                || red_waits.contains(key);
            let held = entry.state == RunState::Started
                && !entry.emitted
                && !waiting
                && self.open.contains(&ticket)
                && !self.running.contains(&ticket)
                && !ready.contains(&ticket);
            if held {
                // f200: whether the held work is on origin, or only in its
                // worktree (a lower bound: the ref is as last fetched).
                let pushed =
                    give_back::pushed(&reap::Real, &self.disk.repo_dir, self.slug, &ticket);
                let holds_of = ticket_holds.get(&ticket);
                let reason =
                    holds::reason_of(holds_of.and_then(|held| held.record(key)), entry, &runs_dir);
                let mut line = json!({
                    "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
                    "kind": "ticket_held",
                    "programme": self.slug,
                    "ticket": ticket,
                    "title": self.titles.get(&ticket),
                    "event": key,
                    "pushed": pushed.as_ref().map(|(on_origin, _)| *on_origin),
                    "class": ReasonClass::of(&reason).word(),
                    "reason": reason,
                });
                if holds_of.is_some_and(TicketHolds::bounced) {
                    line["bounced"] = true.into();
                }
                if let Some((false, worktree)) = &pushed {
                    unpushed.push(format!(
                        "held, unpushed: {ticket}; run 'git -C {} push origin prog/{}/{ticket}'",
                        worktree.display(),
                        self.slug
                    ));
                }
                match greenlift_programme::programme::orchestrator::append_json(
                    &self.state_dir,
                    &line,
                ) {
                    Ok(()) => {
                        entry.emitted = true;
                        changed = true;
                        self.report.held += 1;
                        self.report.say(format!("held {ticket}"));
                    }
                    // Not emitted: the next pass appends it again.
                    Err(error) => warnings.push(format!("could not append ticket_held: {error}")),
                }
            }
        }
        for warning in warnings {
            self.warn(warning);
        }
        self.mark_held_rows();
        for line in unpushed {
            pass::tell_map(self.slug, &line);
            self.report.say(line);
        }
        let changed = self.drop_closed_releases() | self.drop_cluster_memo() || changed;
        let before = self.events.events.len();
        let listed = &self.listed;
        self.events
            .events
            .retain(|key, entry| retained(key, entry, listed, now));
        if changed || self.events.events.len() != before {
            self.events.write(&self.store_path).map_err(io_error)?;
        }
        self.forget_closed();
        Ok(())
    }

    /// Drops the release of every closed ticket, whether or not a launch
    /// record lists it (f280); true when one was dropped.
    fn drop_closed_releases(&mut self) -> bool {
        let before = self.events.released.len();
        let closed = &self.closed;
        self.events
            .released
            .retain(|ticket, _| !closed.contains(ticket));
        let held = self.events.holds.len();
        self.events
            .holds
            .retain(|ticket, _| !closed.contains(ticket));
        let cut_off = self.events.interrupted.len();
        self.events
            .interrupted
            .retain(|ticket, _| !closed.contains(ticket));
        self.events.released.len() != before
            || self.events.interrupted.len() != cut_off
            || self.events.holds.len() != held
    }

    /// Drops what the cluster starts remember of closed tickets and of
    /// sessions no longer listed; true when something was dropped.
    fn drop_cluster_memo(&mut self) -> bool {
        let memo = &mut self.events.cluster;
        let before = (memo.failed.len(), memo.ships.len());
        let closed = &self.closed;
        memo.failed.retain(|ticket, _| !closed.contains(ticket));
        let listed = &self.listed;
        memo.ships.retain(|session, _| listed.contains(session));
        before != (memo.failed.len(), memo.ships.len())
    }

    /// A launch that reported `HELD budget` while its ticket is open: the
    /// ticket waits for a later UTC day than the one the hold was first seen
    /// on, then starts again once on its branch; a second budget hold in a
    /// row is an ordinary `held` event. True when the row is dealt with.
    pub(super) fn held_on_budget(&mut self, row: &LaunchRow) -> bool {
        let report = row.report.as_ref().map(|report| report.text.as_str());
        let held = row.state == drive::RowState::Held
            && self.open.contains(&row.ticket)
            && report.is_some_and(budget::held_on_budget);
        if !held {
            return false;
        }
        let (step, mark) = drive::budget_hold(
            self.events.budget.held.get(&row.ticket),
            &row.session,
            &self.budget.day,
        );
        let changed = self.events.budget.held.get(&row.ticket) != mark.as_ref();
        match mark {
            Some(mark) => self.events.budget.held.insert(row.ticket.clone(), mark),
            None => self.events.budget.held.remove(&row.ticket),
        };
        let dealt = match step {
            drive::HoldStep::Wait { first } => {
                self.evented.insert(row.ticket.clone());
                if first {
                    self.append_budget(json!({
                        "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
                        "kind": "budget_held",
                        "slug": self.slug,
                        "ticket": row.ticket,
                        "session": row.session,
                        "message": format!("{} held on the budget; starts again after 00:00 UTC", row.ticket),
                    }));
                    self.report.say(format!(
                        "held {} on the budget until a later UTC day",
                        row.ticket
                    ));
                }
                true
            }
            drive::HoldStep::Relaunch => {
                self.budget.relaunch.push(row.ticket.clone());
                true
            }
            drive::HoldStep::Judge => false,
        };
        if changed && !self.dry_run {
            if let Err(error) = self.events.write(&self.store_path) {
                self.warn(format!("could not write events.json: {error}"));
            }
        }
        dealt
    }

    /// Logs once per ticket a day that an override held a downshift back.
    pub(super) fn say_skipped(&mut self, ticket: Option<&str>, file: &str, model: &str) {
        let subject = ticket.unwrap_or(self.slug).to_string();
        if self.dry_run
            || !self.events.budget.first_today(
                &self.budget.day,
                "budget_downshift_skipped",
                &subject,
            )
        {
            return;
        }
        // The line first, then the memo: a crash between them repeats the
        // line and never loses it.
        self.append_budget(json!({
            "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
            "kind": "budget_downshift_skipped",
            "slug": self.slug,
            "ticket": subject,
            "step": self.budget.step.word(),
            "held_by": file,
            "model": model,
        }));
        if let Err(error) = self.events.write(&self.store_path) {
            self.warn(format!("could not write events.json: {error}"));
        }
        self.report
            .say(format!("{subject}: budget downshift held back by {file}"));
    }

    pub(super) fn append_budget(&mut self, line: Value) {
        if self.dry_run {
            return;
        }
        if let Err(error) =
            greenlift_programme::programme::orchestrator::append_json(&self.state_dir, &line)
        {
            self.warn(format!("could not append a budget event: {error}"));
        }
    }

    /// Deletes the launch records of closed tickets once they are older than
    /// the spend ceiling reads and nothing is left to read from them: a
    /// `DONE` whose run has not started keeps its record for the next pass.
    fn forget_closed(&mut self) {
        let launches = record::launches_dir(&self.state_dir);
        for (session_id, ticket, launched_at) in std::mem::take(&mut self.over) {
            // A pull request still to ship keeps its record too (t58).
            let unfolded = (self.done.contains(&session_id)
                || self.events.cluster.ships.contains_key(&session_id))
                && self
                    .events
                    .events
                    .get(&session_id)
                    .is_none_or(|entry| entry.state != RunState::Started);
            let counted = self.now - launched_at < drive::CLOSED_KEEP_SECS;
            if self.closed.contains(&ticket) {
                self.events.budget.held.remove(&ticket);
            }
            if !self.closed.contains(&ticket) || unfolded || counted {
                continue;
            }
            if let Err(error) = record::remove(&launches, &session_id) {
                self.warn(format!("could not remove the launch {session_id}: {error}"));
            }
        }
    }
}
