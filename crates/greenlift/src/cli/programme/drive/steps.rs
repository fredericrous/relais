//! The pass's steps: drift, reap, give-back and release.

use super::super::drift;
use super::super::hold::COULD_NOT_GIVE_BACK;
use super::super::{now_unix, CliError};
use super::cause::Cause;
use super::eligible::{io_error, CutBySignal};
use super::holds;
use super::pass;
use super::pass::{command, first_line};
use super::reads;
use super::{alive, event_run_busy, give_back_candidates, run_ended, Pass, Ran, START_WALL};
use greenlift_programme::programme::bumps::waits::Reason;
use greenlift_programme::programme::claim;
use greenlift_programme::programme::drive::{ReasonClass, RunState};
use greenlift_programme::programme::reap::{self, give_back, push};
use greenlift_programme::programme::worktree_budget;
use greenlift_programme::programme::Effects;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// What is left to do for a map once everything before its starts is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Next {
    /// Its ready tickets join the walk, then it finishes.
    Start,
    /// It starts nothing, and finishes.
    Finish,
    /// The disk is under its floor: its events stay for a later pass.
    Leave,
}

impl Pass<'_> {
    /// Every step before the starts, and what the map does next.
    pub(super) fn prepare(&mut self, repo_dir: &Path) -> Result<Next, CliError> {
        // First, so that a session whose lease was taken over is fenced
        // before any other step acts on its ticket (ADR-0122).
        self.renew_first()?;
        self.promote_executed()?;
        self.read_drift()?;
        self.release_refused_places();
        self.join_elsewhere();
        self.read_launches()?;
        self.write_unwritten_days();
        self.push_ended_branches();
        self.read_stranded();
        self.stop_if_signalled()?;
        self.page_bounced();
        self.drop_idle_reruns();
        self.open_api_gate();
        self.reap_closed(repo_dir);
        // A cut fetch deferred the reap: no later step starts.
        self.stop_if_signalled()?;
        self.measure_and_give_back(repo_dir);
        self.remove_lossless(repo_dir);
        self.stop_if_signalled()?;
        if let Some(low) = self.disk_low.clone() {
            // Under the floor the pass starts nothing and runs no event
            // model run; its events stay for when space is back.
            self.judge_bumps_under_the_floor();
            return self.leave(low.line());
        }
        self.read_frontier()?;
        self.drop_bounced();
        self.drop_barred();
        self.guard_main_red();
        self.note_ready_since();
        let waiting = self.reserve_event_runs();
        // A signal may have cut the board read of a `finish` event.
        self.stop_if_signalled()?;
        let drift_held = drift::holding(&self.events);
        if !drift_held.is_empty() {
            for line in drift::held_lines(self.slug, &drift_held) {
                if !self.dry_run {
                    pass::tell_map(self.slug, &line);
                }
                self.report.say(line);
            }
            self.wait_for(Cause::new(Reason::Drift, "held by a drift verdict"));
        } else if let Some(line) = &self.report.tripwire {
            pass::tell_map(self.slug, line);
            self.note_scope_tripped();
        } else if self.ready.is_empty() {
            return Ok(Next::Finish);
        } else if waiting == 0 {
            return Ok(Next::Start);
        } else {
            let line = format!("{waiting} ended/held ticket(s) wait for their event run");
            self.report.say(format!("held back launches: {line}"));
            self.wait_for(Cause::new(Reason::EventRuns, &line));
        }
        Ok(Next::Finish)
    }

    /// Ends the pass as interrupted when a signal is pending. A budget cut
    /// still fails it, with its own line.
    fn stop_if_signalled(&self) -> Result<(), CliError> {
        if (self.interrupted)() {
            reads::check(self.gate, self.slug, &self.dir_arg)?;
            return Err(io_error(CutBySignal));
        }
        Ok(())
    }

    /// Ends the map's pass with nothing left to finish, so a cut is judged
    /// here.
    pub(super) fn leave(&mut self, line: String) -> Result<Next, CliError> {
        pass::tell_map(self.slug, &line);
        // A cut fails the pass, and its failure, not the skip, is the reason.
        reads::check(self.gate, self.slug, &self.dir_arg)?;
        self.report.skipped = Some(line);
        Ok(Next::Leave)
    }

    /// Every step after the starts. The claims no session took over are
    /// released first and whatever fails.
    pub(super) fn finish(&mut self, repo_dir: &Path) -> Result<(), CliError> {
        self.release_unlaunched();
        self.add_drained();
        self.judge_bumps();
        // An unread primary folds nothing: the events are made again later.
        let ran = if self.fleet.alive() {
            self.run_events(repo_dir)
        } else {
            Ok(())
        };
        // What the map reserved and did not start is free for the next one.
        self.reserved.clear();
        ran?;
        self.settle()?;
        // A later step's cut took that step's fallback; the pass still fails.
        reads::check_settled(self.gate, self.slug, &self.dir_arg)
    }

    /// Reads each ended fold run's drift line once (f116). A live pass runs
    /// only on an unpaused map, so a `contradicts` read here holds the drive.
    fn read_drift(&mut self) -> Result<(), CliError> {
        if self.dry_run {
            return Ok(());
        }
        let map = drift::MapState {
            slug: self.slug,
            anchored: self.anchored,
            until: None,
        };
        let read = drift::read(
            &mut self.events,
            &self.own_dir.join("runs"),
            map,
            &alive,
            &drift::Events(&self.state_dir),
        );
        for line in &read.lines {
            pass::tell_map(self.slug, line);
            self.report.say(line.clone());
        }
        for warning in read.warnings {
            self.warn(warning);
        }
        if read.changed {
            self.events.write(&self.store_path).map_err(io_error)?;
        }
        Ok(())
    }

    /// A `pending` key whose run did execute and has ended (the pass died, or
    /// its write failed, after the spawn) is marked started, so it is judged,
    /// held and swept like any started run. Only an end on disk promotes: a
    /// run still working has no pid here, so a started key would read as
    /// ended and get its ticket held, and a failed process listing would
    /// turn a never-spawned key into a phantom run.
    fn promote_executed(&mut self) -> Result<(), CliError> {
        if self.dry_run {
            return Ok(());
        }
        let runs_dir = self.own_dir.join("runs");
        let mut promoted = false;
        for entry in self.events.events.values_mut() {
            if entry.state == RunState::Pending && run_ended(&runs_dir, &entry.session) {
                entry.state = RunState::Started;
                promoted = true;
            }
        }
        if promoted {
            self.events.write(&self.store_path).map_err(io_error)?;
        }
        Ok(())
    }

    /// Removes the worktrees of open tickets that no session or claim holds
    /// once removing them loses nothing (follow-ups f206).
    fn remove_lossless(&mut self, repo_dir: &Path) {
        let Some(repo_key) = self.disk.repo_key.clone() else {
            return;
        };
        let key = claim::ClaimKey {
            repo_key,
            slug: self.slug.to_string(),
        };
        let held = match claim::Store::in_state_dir(&self.state_dir).held_ids(&key, self.now) {
            Ok(held) => held,
            Err(error) => {
                self.warn(format!("lossless reap: claims unreadable: {error}"));
                return;
            }
        };
        let candidates: BTreeSet<String> = self
            .open
            .iter()
            .filter(|id| !self.running.contains(*id) && !held.contains(*id))
            .cloned()
            .collect();
        let ended: BTreeSet<String> = self
            .ended
            .iter()
            .map(|one| one.ticket.clone())
            .filter(|id| candidates.contains(id))
            .collect();
        // Fold runs make their own worktrees; with none alive they are over.
        let runs_dir = self.own_dir.join("runs");
        let events_idle = !self
            .events
            .events
            .values()
            .any(|entry| event_run_busy(entry, &runs_dir));
        let Some(sweep_dir) = reap::default_sweep_dir() else {
            return;
        };
        let effects = Effects::from_dry_run(self.dry_run);
        let keep_dir = self.state_dir.join("removed-files");
        let lock_dir = greenlift_programme::programme::orchestrator::dir(&self.state_dir);
        let projects = greenlift_core::paths::claude_projects_dir().ok();
        let running = self.running.clone();
        let state_dir = self.state_dir.clone();
        let done = reap::lossless::lossless(
            &reap::lossless::Request {
                repo_dir,
                slug: self.slug,
                candidates: &candidates,
                ended: &ended,
                events_idle,
                effects,
                interrupted: self.interrupted,
                sweep_dir: &sweep_dir,
                keep_dir: &keep_dir,
                lock_dir: &lock_dir,
                sweep_running: greenlift_programme::programme::sweep_spawn::alive(&self.state_dir),
                projects_dir: projects.as_deref(),
                now: self.now as f64,
                still_candidate: &|id| {
                    !running.contains(id)
                        && claim::Store::in_state_dir(&state_dir)
                            .held_ids(&key, now_unix())
                            .is_ok_and(|held| !held.contains(id))
                },
            },
            &reap::Real,
        );
        if let Some(note) = &done.note {
            if note.starts_with("UNKNOWN") {
                self.warn(format!("lossless reap: {note}"));
            } else {
                self.report.say(note.clone());
            }
        }
        for entry in &done.entries {
            for line in entry.lines() {
                self.report.say(line);
            }
            self.hold_dirty(entry);
            if matches!(entry.verdict, reap::Verdict::Removed(_)) && !self.dry_run {
                let line = serde_json::json!({
                    "kind": "worktree_removed",
                    "programme": self.slug,
                    "branch": entry.branch,
                    "path": entry.path.display().to_string(),
                    "at": self.now,
                });
                if let Err(error) = greenlift_programme::programme::orchestrator::append_json(
                    &self.state_dir,
                    &line,
                ) {
                    self.warn(format!("could not append worktree_removed: {error}"));
                }
            }
        }
        if !done.entries.is_empty() {
            self.report.say(format!("lossless {}", done.summary()));
        }
        if done.troubled() {
            self.report.failures += 1;
        }
    }

    /// f209: an ended launch left real edits in its worktree. The ticket is
    /// held (`ticket_held`, which the notifier pages) once per session, and
    /// the worktree stays.
    pub(super) fn hold_dirty(&mut self, entry: &reap::Entry) {
        let reap::Verdict::Dirty(files) = entry.verdict else {
            return;
        };
        let prefix = format!("prog/{}/", self.slug);
        let Some(ticket) = entry.branch.strip_prefix(&prefix) else {
            return;
        };
        let Some(session) = self
            .ended
            .iter()
            .find(|one| one.ticket == ticket)
            .map(|one| one.session.clone())
        else {
            return;
        };
        let marker = self.own_dir.join("dirty-held").join(&session);
        if self.dry_run || marker.exists() {
            return;
        }
        let reason = holds::scrub(&format!(
            "HELD dirty worktree {}: {files} files",
            entry.path.display()
        ));
        let mut line = json!({
            "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
            "kind": "ticket_held",
            "programme": self.slug,
            "ticket": ticket,
            "title": self.titles.get(ticket),
            "event": session,
            "reason": reason,
            "class": ReasonClass::Dirty.word(),
        });
        if self.events.bounced(ticket) {
            line["bounced"] = true.into();
        }
        match greenlift_programme::programme::orchestrator::append_json(&self.state_dir, &line) {
            Ok(()) => {
                self.report.held += 1;
                self.report.say(format!("held {ticket}: {reason}"));
                let written = std::fs::create_dir_all(marker.parent().unwrap_or(&self.own_dir))
                    .and_then(|()| std::fs::write(&marker, &reason));
                if let Err(error) = written {
                    self.warn(format!("could not record the dirty hold: {error}"));
                }
            }
            // No marker: the next pass appends it again.
            Err(error) => self.warn(format!("could not append ticket_held: {error}")),
        }
    }

    /// Removes the worktrees of closed tickets with no session at work (t42).
    fn reap_closed(&mut self, repo_dir: &Path) {
        let reapable: BTreeSet<String> = self.closed.difference(&self.running).cloned().collect();
        if reapable.is_empty() {
            return;
        }
        if !self.dry_run {
            let markers = self.push_markers();
            for id in &reapable {
                push::clear_marker(&markers, self.slug, id);
            }
        }
        let effects = Effects::from_dry_run(self.dry_run);
        let reaped = super::super::reap::reap_step(
            repo_dir,
            self.slug,
            &reapable,
            effects,
            &self.state_dir,
            self.interrupted,
        );
        if let Some(note) = &reaped.note {
            self.warn(format!("reap: {note}"));
        }
        for entry in &reaped.entries {
            for line in entry.lines() {
                self.report.say(line);
            }
        }
        if !reaped.entries.is_empty() {
            let summary = reaped.summary();
            self.report.say(summary);
        }
        if reaped.troubled() {
            self.report.failures += 1;
        }
        self.record_footprints(&reaped.measures);
    }

    /// Records measured worktree sizes as the repository's footprint (f200);
    /// a dry run records nothing.
    fn record_footprints(&mut self, measures: &[worktree_budget::NewMeasure]) {
        if self.dry_run || measures.is_empty() {
            return;
        }
        let Some(repo_key) = self.disk.repo_key.as_deref() else {
            return;
        };
        if let Err(error) = worktree_budget::record(&self.state_dir, repo_key, measures, self.now) {
            self.warn(format!("could not record the worktree footprint: {error}"));
        }
    }

    /// f200: measures the worktree of each ticket whose session ended, once
    /// per session (so the first held tickets of a repository set its
    /// footprint), then gives back the dependency directories of the tickets
    /// whose session ended [`give_back::AFTER_SECS`] ago. Runs under the disk
    /// floor too: it is what frees the disk.
    pub(super) fn measure_and_give_back(&mut self, repo_dir: &Path) {
        let Some(repo_key) = self.disk.repo_key.clone() else {
            return;
        };
        if self.ended.is_empty() {
            return;
        }
        // A store that cannot be read would read every session as unseen and
        // walk each worktree on every pass: measure nothing until it can.
        let store = match worktree_budget::Footprints::read_checked(&self.state_dir) {
            Ok(store) => Some(store),
            Err(error) => {
                self.warn(format!(
                    "worktree budget: {}: {error}; measuring nothing",
                    worktree_budget::path(&self.state_dir).display()
                ));
                None
            }
        };
        let unseen: BTreeMap<String, String> = self
            .ended
            .iter()
            .filter(|one| {
                let source = worktree_budget::MeasureSource::Session(one.session.clone());
                store
                    .as_ref()
                    .is_some_and(|store| !store.seen(&repo_key, &source.key()))
            })
            .map(|one| (one.ticket.clone(), one.session.clone()))
            .collect();
        if !unseen.is_empty() && !self.dry_run {
            let ids: BTreeSet<String> = unseen.keys().cloned().collect();
            match give_back::measure(&reap::Real, repo_dir, self.slug, &ids) {
                Ok(sizes) => {
                    let measures: Vec<worktree_budget::NewMeasure> = sizes
                        .into_iter()
                        .filter_map(|(id, bytes)| {
                            let session = unseen.get(&id)?.clone();
                            Some(worktree_budget::NewMeasure {
                                source: worktree_budget::MeasureSource::Session(session),
                                bytes,
                            })
                        })
                        .collect();
                    self.record_footprints(&measures);
                }
                Err(error) => self.warn(format!(
                    "could not measure the ended tickets' worktrees: {error}"
                )),
            }
        }
        let candidates = give_back_candidates(&self.ended, &self.running, self.now);
        if candidates.is_empty() {
            return;
        }
        let effects = Effects::from_dry_run(self.dry_run);
        let lock_dir = greenlift_programme::programme::orchestrator::dir(&self.state_dir);
        let done = give_back::give_back(
            &give_back::Request {
                repo_dir,
                slug: self.slug,
                candidates: &candidates,
                effects,
                interrupted: self.interrupted,
                lock_dir: &lock_dir,
                sweep_running: greenlift_programme::programme::sweep_spawn::alive(&self.state_dir),
            },
            &reap::Real,
        );
        if let Some(note) = &done.note {
            if note.starts_with("UNKNOWN") {
                self.warn(format!("give back: {note}"));
            } else {
                self.report.say(note.clone());
            }
        }
        for entry in &done.entries {
            if let Some(line) = entry.line(effects) {
                self.report.say(line);
            }
        }
        if done.troubled() {
            self.report.failures += 1;
        }
        self.record_footprints(&done.measures);
    }

    pub(super) fn push_markers(&self) -> PathBuf {
        greenlift_programme::programme::orchestrator::dir(&self.state_dir).join("push-failed")
    }

    /// f208: a session that ended with no report cannot push for itself, so
    /// the pass pushes the branch of each open ticket whose launch ended and
    /// that has no session at work, before anything else reads the map. One
    /// attempt a pass bounds the gate time; a ticket the marker holds back,
    /// or with nothing to push, does not count against it.
    fn push_ended_branches(&mut self) {
        self.push_ended_with(&reap::Real, push::WALL);
    }

    pub(super) fn push_ended_with(&mut self, runner: &dyn reap::Runner, wall: std::time::Duration) {
        if self.dry_run {
            return;
        }
        let tickets: BTreeSet<String> = self
            .ended
            .iter()
            .map(|one| one.ticket.clone())
            .filter(|ticket| !self.running.contains(ticket))
            .collect();
        let markers = self.push_markers();
        for ticket in tickets {
            if (self.interrupted)() {
                return;
            }
            let pushed = push::push_ended(
                runner,
                &self.disk.repo_dir,
                self.slug,
                &ticket,
                &markers,
                self.now,
                wall,
            );
            let at = greenlift_programme::programme::orchestrator::now_rfc3339();
            let (line, say) = match pushed {
                push::Pushed::Nothing => continue,
                // Neither pushed nor failed: no event, and said without a
                // failure counted.
                push::Pushed::Unconfirmed => {
                    self.report.say(format!(
                        "push of {ticket} not confirmed: interrupted; the next pass checks it"
                    ));
                    return;
                }
                push::Pushed::Pushed { head } => {
                    let short: String = head.chars().take(7).collect();
                    (
                        json!({"at": at, "kind": "pushed", "programme": self.slug,
                            "ticket": ticket, "head": head}),
                        format!("pushed {ticket} {short}"),
                    )
                }
                push::Pushed::Failed { head, reason } => {
                    let said = format!(
                        "held, push failed: {ticket}: {}",
                        push::first_line(&reason, 100)
                    );
                    pass::tell_map(self.slug, &said);
                    (
                        json!({"at": at, "kind": "push_failed", "programme": self.slug,
                            "ticket": ticket, "head": head, "reason": reason}),
                        said,
                    )
                }
            };
            if let Err(error) =
                greenlift_programme::programme::orchestrator::append_json(&self.state_dir, &line)
            {
                self.warn(format!("could not append the push event: {error}"));
            }
            self.report.say(say);
            return;
        }
    }

    /// A step that failed without ending the pass: said on stdout with the
    /// pass's other lines, and on stderr.
    pub(super) fn warn(&mut self, line: String) {
        pass::tell_map(self.slug, &line);
        self.report.failures += 1;
        self.report.say(line);
    }

    /// Releases every claim this pass took that no session holds now. A claim
    /// the launch already released is left as it is.
    pub(super) fn release_unlaunched(&mut self) {
        for id in std::mem::take(&mut self.unlaunched) {
            let session_id = self.pass_session.clone();
            self.release(&id, &session_id);
        }
    }

    /// Deletes this pass's claim file of `id` and nothing shared, so that the
    /// hold is left to lapse.
    pub(super) fn drop_claim_file(&mut self, id: &str) {
        let now = now_unix();
        let store = claim::Store::in_state_dir(&self.state_dir);
        let session = &self.pass_session;
        let dropped = store.claims_of(session, now).and_then(|claims| {
            // Under the local key the file was found under, not the shared one.
            let own = claims
                .live
                .into_iter()
                .find(|entry| entry.key.slug == self.slug && entry.id == id);
            if let Some(entry) = own {
                store
                    .lock_for_release(&entry.key, claim::LOCK_WAIT, now)?
                    .release(id, session, now)?;
            }
            Ok(())
        });
        if let Err(error) = dropped {
            self.warn(format!(
                "could not delete the claim file of {id}: {error}; \
                 it counts against the host cap, and this node cannot claim the ticket, \
                 until its hold ends, up to 8 hours"
            ));
        }
    }

    /// Releases the claim and the hold of `session_id`; whether it worked. A
    /// release that exits 0 and warns that the primary kept the hold did not.
    pub(super) fn release(&mut self, id: &str, session_id: &str) -> bool {
        let ran = self.run_release(id, session_id);
        let why = match &ran {
            Ok(ran) if ran.code == 0 => ran
                .stderr
                .lines()
                .find(|line| line.starts_with(COULD_NOT_GIVE_BACK))
                .map(|line| {
                    line.strip_prefix("greenlift: warning: ")
                        .unwrap_or(line)
                        .to_string()
                }),
            Ok(_) | Err(_) => Some(first_line(&ran)),
        };
        let Some(why) = why else {
            return true;
        };
        self.warn(format!("could not release {id}: {why}"));
        false
    }

    /// `programme release` of a claim `session_id` holds; it exits non-zero
    /// when another session does. Bounded: the walk calls it under
    /// `starts.lock`.
    pub(super) fn run_release(&self, id: &str, session_id: &str) -> std::io::Result<Ran> {
        let args = command(
            &["programme", "release"],
            &[
                self.slug,
                id,
                "--dir",
                &self.dir_arg,
                "--session",
                session_id,
            ],
        );
        self.greenlift.run_within(&args, START_WALL)
    }
}

/// What a read command `programme <what> ...` answered, from its JSON stdout;
/// a non-zero exit or an unreadable answer is an error, never an empty list.
pub(super) fn answer_of<T: serde::de::DeserializeOwned>(
    args: &[String],
    ran: std::io::Result<Ran>,
) -> Result<T, CliError> {
    let what = args.get(1).map_or("command", String::as_str);
    let ran = match ran {
        Ok(ran) => ran,
        Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
            return Err(io_error(format!(
                "programme {what}: {error}; time it by hand: greenlift {}",
                args.join(" ")
            )));
        }
        Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {
            return Err(io_error(CutBySignal));
        }
        Err(error) => return Err(io_error(error)),
    };
    if ran.code != 0 {
        let line = ran.stderr.lines().next().unwrap_or("no message");
        return Err(io_error(format!(
            "programme {what} exited {}: {line}",
            ran.code
        )));
    }
    serde_json::from_str(ran.stdout.trim())
        .map_err(|error| io_error(format!("programme {what}: unreadable answer: {error}")))
}
