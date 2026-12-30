//! The pass starts a fresh model run for each event, and settles it.

use super::super::CliError;
use super::eligible::model_error;
use super::owner::finish_branches;
use super::pass;
use super::{finish_run_live, run_seen, EnvCause, Pass};
use greenlift_programme::programme::budget;
use greenlift_programme::programme::drive::{
    self, Decision, Entry, Event, EventKind, HeldBack, RunSeen,
};
use greenlift_programme::programme::launch::record;
use greenlift_programme::programme::launch::{self as session, ClaudeCode};
use greenlift_programme::programme::load;
use serde_json::json;
use std::path::Path;

/// What the branch of a held event answered.
pub(super) enum Preview {
    /// The key to relaunch, when there is one.
    Judged(Option<String>),
    /// The read was cut, so nothing may be concluded from it.
    Cut,
}

impl Pass<'_> {
    /// Reserves a host place for each pending `ended`, `held` and `finish`
    /// event the pass will run, and counts those it will leave without a model
    /// run: over the judgement cap, in network or disk backoff, or with no
    /// place. A ticket half done is finished before a new one starts, so a
    /// pass with any starts no ready ticket. Of the `finish` events only the
    /// one a map may run counts, and none while one is live.
    pub(super) fn reserve_event_runs(&mut self) -> usize {
        // No event run starts while the API gate holds, so none takes a place.
        if self.api_holds() {
            return 0;
        }
        let mut events: Vec<&Event> = self
            .pending
            .iter()
            .filter(|event| {
                matches!(
                    event.kind,
                    EventKind::Ended | EventKind::Held | EventKind::Finish
                )
            })
            .collect();
        events.sort_by_key(|event| event.kind.priority());
        let in_day = drive::runs_in_day(&self.events.events, self.now, EventKind::Ended);
        let mut started = 0usize;
        // Runs the day count gains: a free network or disk retry gains none,
        // as `start_run` keeps its dead run out of the count.
        let mut added = 0usize;
        let mut waiting = 0usize;
        let mut placed = Vec::new();
        let finish_live = self.finish_live();
        let (mut finish_started, mut finish_waiting) = (false, false);
        // Copied out, as judging an owner changes the pass.
        let events: Vec<Event> = events.into_iter().cloned().collect();
        let branches = finish_branches(&events);
        self.report.board = None;
        for event in &events {
            let finish = event.kind == EventKind::Finish;
            if finish && (finish_live || finish_started) {
                continue;
            }
            let decision = self.decide(&event.key);
            if decision == Decision::Skip {
                continue;
            }
            let over_day = in_day + added >= event.kind.runs_per_day();
            // A `finish` over the daily cap waits for the next UTC day and
            // takes no place, so its board is not read; a held one counts
            // nowhere, so launches and the next candidate go on.
            if finish && (over_day || !self.hold_unless_gone(event, &branches)) {
                continue;
            }
            let previous = self.events.events.get(&event.key);
            let cause = (decision == Decision::Retry)
                .then(|| self.last_run_cause(&event.key))
                .flatten();
            let env_cause = cause.is_some();
            let backing_off = cause.is_some_and(|cause| !self.gate_waits_for(cause))
                && previous
                    .is_some_and(|entry| self.now - entry.started_at < drive::NETWORK_BACKOFF_SECS);
            if backing_off || started >= event.kind.runs_per_pass() || over_day {
                // Launches never wait for a `finish`: a backlog delays them
                // by a pass, never stops them.
                if finish {
                    finish_waiting = true;
                } else {
                    waiting += 1;
                }
                continue;
            }
            let Ok(place) = self.places.reserve() else {
                if finish {
                    finish_waiting = true;
                } else {
                    waiting += 1;
                }
                continue;
            };
            placed.push((event.key.clone(), place));
            finish_started |= finish;
            started += 1;
            let free = env_cause
                && previous.is_some_and(|entry| entry.network_retries < drive::NETWORK_RETRIES_MAX);
            if !free {
                added += 1;
            }
        }
        // A key listed twice holds one place: the other is dropped.
        self.reserved.extend(placed);
        waiting + usize::from(finish_waiting && !finish_started)
    }

    /// Whether a `finish` run of this map is at work.
    fn finish_live(&self) -> bool {
        let runs_dir = self.own_dir.join("runs");
        self.events
            .events
            .values()
            .any(|entry| finish_run_live(entry, &runs_dir))
    }

    /// The place the run of `key` starts in: the one reserved for it, or a
    /// free one. A load gate shut since the reservation gives it back.
    fn claim_place(&mut self, key: &str) -> Result<(), HeldBack> {
        if let Some(shut) = self.places.shut() {
            self.reserved.remove(key);
            return Err(HeldBack::Load(shut));
        }
        if !self.reserved.contains_key(key) {
            let place = self.places.reserve()?;
            self.reserved.insert(key.to_string(), place);
        }
        Ok(())
    }

    /// The run of `key` started: its place is used for the rest of the drive.
    pub(super) fn take_place(&mut self, key: &str) {
        if let Some(place) = self.reserved.remove(key) {
            place.take();
        }
    }

    /// Whether the over-the-cap line of `key` is new today. Said keys are
    /// kept in `capped.txt` of the programme's own drive directory, one
    /// `<key> <day>` per line, and the days gone by are dropped.
    pub(super) fn cap_line_is_new(&self, key: &str) -> bool {
        let day = (self.now / 86_400).to_string();
        let path = self.own_dir.join("capped.txt");
        let before = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => {
                pass::tell_drive(&format!("could not read {}: {error}", path.display()));
                String::new()
            }
        };
        let mut kept: Vec<&str> = before
            .lines()
            .filter(|line| line.rsplit_once(' ').is_some_and(|(_, said)| said == day))
            .collect();
        let line = format!("{key} {day}");
        if kept.contains(&line.as_str()) {
            return false;
        }
        if self.dry_run {
            return true;
        }
        kept.push(&line);
        let written = std::fs::create_dir_all(&self.own_dir)
            .and_then(|()| greenlift_core::fsutil::write_atomic(&path, &kept.join("\n")));
        if let Err(error) = written {
            pass::tell_drive(&format!("could not write {}: {error}", path.display()));
        }
        true
    }

    /// One model run per event, in the order of each kind's `priority`
    /// (`finish` among them, at most one live per map), then done. A kind's runs are at most its `runs_per_pass` and
    /// `runs_per_day`: `done` runs have their own allowance.
    pub(super) fn run_events(&mut self, repo_dir: &Path) -> Result<(), CliError> {
        let env = |name: &str| std::env::var(name).ok();
        let launcher = ClaudeCode::from_environment();
        let mut started_judgement = 0usize;
        let mut started_done = 0usize;
        // How many runs found no host place, and why the first did not.
        let mut held_back: Option<(usize, HeldBack)> = None;
        // One `finish` run lives per map: the others stay for a later pass.
        let mut finish_taken = self.finish_live();
        let mut events = std::mem::take(&mut self.pending);
        events.sort_by_key(|event| event.kind.priority());
        let api_held = self.api_holds();
        let mut network_held = false;
        // Read again: ticket launches of every map ran since the reservation.
        let branches = finish_branches(&events);
        self.report.board = None;
        for event in events {
            if (self.interrupted)() {
                break;
            }
            // The drained event is made after the launches' were filtered.
            let decision = self.decide(&event.key);
            if decision == Decision::Skip {
                self.say_given_up(&event.key);
                continue;
            }
            if api_held {
                network_held |= decision == Decision::Retry
                    && self.last_run_cause(&event.key) == Some(EnvCause::Network);
                continue;
            }
            if decision == Decision::Retry && self.network_backoff(&event.key) {
                continue;
            }
            if event.kind == EventKind::Finish && finish_taken {
                continue;
            }
            let started_now = if event.kind.small() {
                started_done
            } else {
                started_judgement
            };
            if started_now >= event.kind.runs_per_pass()
                || drive::runs_in_day(&self.events.events, self.now, event.kind)
                    >= event.kind.runs_per_day()
            {
                if self.cap_line_is_new(&event.key) {
                    self.report.say(format!(
                        "event {} {}: over the run cap",
                        event.kind.word(),
                        event.subject()
                    ));
                }
                continue;
            }
            // Asked again: every map's ticket launches ran since the place
            // was reserved.
            if event.kind == EventKind::Finish
                && (self.report.owner_held.contains(&event.key)
                    || !self.hold_unless_gone(&event, &branches))
            {
                continue;
            }
            if let Err(why) = self.claim_place(&event.key) {
                held_back.get_or_insert((0, why)).0 += 1;
                continue;
            }
            let mut model = drive::model_for(event.kind, &env).map_err(model_error)?;
            if !event.kind.small() {
                let (moved, held_by) = budget::moved_model(
                    self.budget.step,
                    &model,
                    self.budget.of(event.ticket.as_deref()),
                );
                if let Some(file) = held_by {
                    self.say_skipped(event.ticket.as_deref(), &file, &moved);
                }
                model = moved;
            }
            self.report.events += 1;
            if self.dry_run {
                self.report.say(format!(
                    "would run {} {} on {model}{}",
                    event.kind.word(),
                    event.subject(),
                    if self.is_rearmed(&event.key) {
                        " (re-armed)"
                    } else {
                        ""
                    }
                ));
                // A dry run counts what it would start, so it says what a
                // real pass does.
                self.take_place(&event.key);
                if event.kind.small() {
                    started_done += 1;
                } else {
                    started_judgement += 1;
                }
                finish_taken |= event.kind == EventKind::Finish;
                continue;
            }
            self.say_again(&event, decision);
            if self.start_run(&launcher, &event, decision, &model, repo_dir)? {
                if event.kind.small() {
                    started_done += 1;
                } else {
                    started_judgement += 1;
                }
                finish_taken |= event.kind == EventKind::Finish;
            }
        }
        if network_held {
            self.report.say(format!(
                "{}; retrying once the API answers, attempts kept",
                EnvCause::Network.said()
            ));
        }
        if let Some((count, why)) = held_back {
            self.say_held_back(count, why);
        }
        Ok(())
    }

    /// Whether the person re-armed the event of `key` (f221).
    fn is_rearmed(&self, key: &str) -> bool {
        self.events.events.get(key).is_some_and(|entry| entry.rerun)
    }

    /// Says why an event that had a run gets another.
    fn say_again(&mut self, event: &Event, decision: Decision) {
        let (kind, key) = (event.kind.word(), event.subject());
        match decision {
            Decision::Retry => self.report.say(format!(
                "event {kind} {key}: the last run failed, starting another"
            )),
            Decision::Rerun => {
                let why = if self.is_rearmed(&event.key) {
                    "re-armed"
                } else {
                    "HELD wait"
                };
                self.report
                    .say(format!("event {kind} {key}: {why}, running it again"));
            }
            Decision::Run | Decision::Skip => {}
        }
    }

    /// Says once a pass how many runs found no host place, and why.
    fn say_held_back(&mut self, count: usize, why: HeldBack) {
        let runs = if count == 1 {
            "event run"
        } else {
            "event runs"
        };
        let line = format!("held back {count} {runs}: {why}; the next pass retries");
        self.report.say(line.clone());
        self.report.held_back_runs = Some(line);
    }

    /// Whether the last run of `key` failed on a dead network (no API turn
    /// was taken). Such a run is not an attempt; it is retried after
    /// [`drive::NETWORK_BACKOFF_SECS`], so one outage does not spend every
    /// event's runs in a few minutes.
    fn last_run_network_down(&self, key: &str) -> bool {
        let Some(entry) = self.events.events.get(key) else {
            return false;
        };
        let result = std::fs::read(record::result_path(
            &self.own_dir.join("runs"),
            &entry.session,
        ));
        drive::run_network_down(result.ok().as_deref())
    }

    /// Whether the last run of `key` died of a full disk (t43): the
    /// environment's failure like a dead network, so no attempt is spent.
    fn last_run_disk_full(&self, key: &str) -> bool {
        let Some(entry) = self.events.events.get(key) else {
            return false;
        };
        let runs = self.own_dir.join("runs");
        let result = std::fs::read(record::result_path(&runs, &entry.session)).ok();
        let err = std::fs::read(record::err_path(&runs, &entry.session)).ok();
        drive::run_disk_full(result.as_deref(), err.as_deref())
    }

    /// The environment cause of the last run of `key`, if it was one.
    pub(super) fn last_run_cause(&self, key: &str) -> Option<EnvCause> {
        if self.last_run_network_down(key) {
            Some(EnvCause::Network)
        } else if self.last_run_disk_full(key) {
            Some(EnvCause::Disk)
        } else {
            None
        }
    }

    /// Holds a retry back while the network is down or the disk is full. The
    /// first held event of a UTC day is written to the pass log and the
    /// budget events, once; the rest wait silently.
    fn network_backoff(&mut self, key: &str) -> bool {
        let Some(cause) = self.last_run_cause(key) else {
            return false;
        };
        if self.gate_waits_for(cause) {
            return false;
        }
        let Some(started_at) = self.events.events.get(key).map(|entry| entry.started_at) else {
            return false;
        };
        if self.now - started_at >= drive::NETWORK_BACKOFF_SECS {
            return false;
        }
        if self.dry_run {
            return true;
        }
        let day = self.budget.day.clone();
        if self
            .events
            .budget
            .first_today(&day, cause.kind(), self.slug)
        {
            let mut line = json!({
                "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
                "kind": cause.kind(),
                "source": "drive",
                "programme": self.slug,
                "reason": cause.reason(),
            });
            if let Some(class) = cause.cause() {
                line["cause"] = json!(class);
            }
            self.append_budget(line);
            if let Err(error) = self.events.write(&self.store_path) {
                self.warn(format!("could not write events.json: {error}"));
            }
            self.report.say(format!(
                "{}; retrying each after {} s, attempts kept",
                cause.said(),
                drive::NETWORK_BACKOFF_SECS
            ));
        }
        true
    }

    /// Says once that an event's runs all failed: nothing starts it again.
    pub(super) fn say_given_up(&mut self, key: &str) {
        if self.dry_run {
            return;
        }
        let runs_dir = self.own_dir.join("runs");
        let Some(entry) = self.events.events.get_mut(key) else {
            return;
        };
        if entry.failed_said || run_seen(entry, &runs_dir) != RunSeen::Failed {
            return;
        }
        let session = entry.session.clone();
        let attempts = entry.attempts;
        let ticket = entry.ticket.clone();
        // The pager's line first, then `failed_said`: a failed append is
        // tried again next pass (an outbox, as `ticket_held`).
        let line = json!({
            "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
            "kind": "session_given_up",
            "source": "drive",
            "programme": self.slug,
            "ticket": ticket,
            "title": ticket.as_ref().and_then(|id| self.titles.get(id)),
            "session": session,
            "reason": format!("{attempts} event runs failed"),
        });
        if let Err(error) =
            greenlift_programme::programme::orchestrator::append_json(&self.state_dir, &line)
        {
            self.warn(format!("could not append session_given_up: {error}"));
            return;
        }
        if let Some(entry) = self.events.events.get_mut(key) {
            entry.failed_said = true;
        }
        if let Err(error) = self.events.write(&self.store_path) {
            self.warn(format!("could not write events.json: {error}"));
        }
        self.warn(format!(
            "event {key}: {attempts} runs failed, the last {session}; nothing starts it again"
        ));
    }

    /// The final answer of the ticket session whose launch made `event`.
    pub(super) fn answer_of(&mut self, event: &Event) -> Option<String> {
        event.ticket.as_ref()?;
        let launches = record::launches_dir(&self.state_dir);
        match record::read_result_file(&launches, &event.key) {
            Ok(bytes) => bytes.and_then(|bytes| session::read_result(&bytes, &event.key).result),
            Err(error) => {
                self.warn(format!(
                    "could not read the answer of {}: {error}",
                    event.key
                ));
                None
            }
        }
    }

    /// The ticket key a held event's run is told to relaunch, when its reason
    /// names a preview and its branch carries no plan naming the ticket. A
    /// branch that cannot be read is warned about once and judged as reported.
    pub(super) fn preview_without_plan(&mut self, event: &Event, repo_dir: &Path) -> Preview {
        let Some(id) = event.ticket.as_deref() else {
            return Preview::Judged(None);
        };
        let key =
            greenlift_programme::programme::plan_holder::ticket_key(&self.repo, self.slug, id);
        let (gate, slug) = (self.gate, self.slug);
        let read = || load::branch_plan(gate, repo_dir, slug, id, &key);
        match drive::preview_without_plan(event, &key, read, &self.events.events) {
            Ok(chosen) => Preview::Judged(chosen),
            // The pass fails for it, so a warning would say it twice.
            Err(error) if error.is_out_of_time() => {
                self.gate.note_cut_at("a held branch's plan");
                Preview::Cut
            }
            // A signal stopped the read: the next tick judges the event.
            Err(error) if error.is_interrupted() => Preview::Cut,
            Err(error) => {
                let text = error.to_string();
                let line = text.lines().next().unwrap_or_default();
                self.warn(format!(
                    "could not read the plans of prog/{slug}/{id}: {line}; the hold is judged as reported"
                ));
                Preview::Judged(None)
            }
        }
    }

    /// Says, once its run started, that a held event was not held.
    /// `previous` is the entry this run replaced: marked, the run is a retry.
    pub(super) fn say_relaunch_asked(
        &mut self,
        event: &Event,
        key: Option<&str>,
        previous: Option<&Entry>,
    ) {
        let (Some(key), Some(id)) = (key, &event.ticket) else {
            return;
        };
        let retry = previous.is_some_and(|entry| entry.preview_relaunch);
        self.report.say(format!(
            "event held {id}: preview with no plan naming {key}, relaunch asked; no hold recorded{}",
            if retry { " (a retry of the same event)" } else { "" }
        ));
    }
}
