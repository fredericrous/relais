//! The pass reads the launches and the frontier, and journals bumps.

use super::super::CliError;
use super::eligible::{parse_due, pass_log};
use super::holds;
use super::main_red;
use super::ship::from_an_actor;
use super::{
    alive, ended_at, event_run_busy, finished_answer, hold_class_of, run_seen, EndedSession,
    FrontierRow, Pass,
};
use greenlift_programme::programme::bumps::{Bumps, TicketRef};
use greenlift_programme::programme::drive::{
    self, Decision, Entry, EventKind, LaunchRow, RunSeen, RunState,
};
use greenlift_programme::programme::launch::record;
use std::collections::BTreeMap;
use std::path::Path;

/// The UTC `YYYY-MM-DD` of a Unix time.
fn utc_day(unix: i64) -> String {
    chrono::DateTime::from_timestamp(unix, 0)
        .map_or_else(String::new, |at| at.format("%Y-%m-%d").to_string())
}

/// The recorded times, empty when there is no file yet.
fn read_ready_since(path: &Path) -> std::io::Result<BTreeMap<String, i64>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(error),
    }
}

/// Written beside the file and renamed into place, so a reader never sees
/// half of it.
fn write_ready_since(path: &Path, since: &BTreeMap<String, i64>) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, serde_json::to_vec(since)?)?;
    std::fs::rename(&temporary, path)
}

impl Pass<'_> {
    /// Releases the ticket of each event run that answered `HELD wait: no
    /// host place`, once, so the walk starts it when a place is free. It runs
    /// before the launches and the stranded branches are read, which both
    /// decide on the release. The release is dated at the refused run's
    /// start, so a launch made after it clears it. A `Done` entry's fold is
    /// never released.
    pub(super) fn release_refused_places(&mut self) {
        let runs_dir = self.own_dir.join("runs");
        let refused: Vec<(String, String, i64)> = self
            .events
            .events
            .iter()
            .filter(|(_, entry)| entry.state == RunState::Started && !entry.place_released)
            .filter(|(_, entry)| matches!(entry.kind, EventKind::Held | EventKind::Ended))
            .filter_map(|(key, entry)| {
                let ticket = entry.ticket.as_ref()?;
                let answer = finished_answer(entry, &runs_dir)?;
                (self.open.contains(ticket) && drive::waits_on_host_place(&answer))
                    .then(|| (key.clone(), ticket.clone(), entry.started_at))
            })
            .collect();
        if refused.is_empty() {
            return;
        }
        for (key, ticket, refused_at) in refused {
            if let Some(entry) = self.events.events.get_mut(&key) {
                entry.place_released = true;
            }
            if self.events.release(&ticket, refused_at) {
                self.report.say(format!(
                    "released {ticket}: no host place; starts when one is free"
                ));
            }
        }
        if self.dry_run {
            return;
        }
        if let Err(error) = self.events.write(&self.store_path) {
            self.warn(format!("could not write events.json: {error}"));
        }
    }

    /// What the launches are now: release what ended, make its events.
    pub(super) fn read_launches(&mut self) -> Result<(), CliError> {
        let renewed = self.renewed_first();
        let rows: Vec<LaunchRow> = match self.fleet_rows.first.take() {
            Some(rows) => rows,
            None => self.reads.launches(&self.pass_session)?,
        };
        let queued = self.map_bumps();
        let mut cleared = false;
        let mut fork_prs = Vec::new();
        for row in &rows {
            self.listed.insert(row.session.clone());
            // A launch a release does not cover is the ticket's next start:
            // the release has done its work (f280). Every recorded launch
            // carries its time; only an unrecorded live claim has none. With
            // no release, the removal finds nothing.
            let uncovered = row.launched_at.is_some()
                && !self
                    .events
                    .covers(&row.ticket, row.launched_at, &row.session);
            if uncovered {
                cleared |= self.events.released.remove(&row.ticket).is_some();
            }
            // Only a held or ended launch is released: a `Done` row's fold runs.
            let covered = matches!(row.state, drive::RowState::Held | drive::RowState::Ended)
                && self
                    .events
                    .covers(&row.ticket, row.launched_at, &row.session);
            if row.state == drive::RowState::Running && !renewed {
                self.renew_lease(&row.ticket, &row.session);
            }
            if !row.over() {
                self.running.insert(row.ticket.clone());
                continue;
            }
            // No actor ran: the claim stays until the pass claims the ticket
            // itself (t58).
            let unstarted = row.never_started() && self.open.contains(&row.ticket) && !covered;
            let held_on_primary = self.holds_row(&row.ticket, &row.session);
            let lapsed_here = !held_on_primary && self.hold_is(&row.ticket, &row.session);
            if (row.claim_held || held_on_primary || lapsed_here) && !self.dry_run && !unstarted {
                let released = self.release(&row.ticket, &row.session);
                if held_on_primary {
                    if !released {
                        // The primary still holds it for the session: it
                        // stays under way, and the next pass tries again.
                        // No renewal, so that the hold can lapse.
                        self.running.insert(row.ticket.clone());
                        continue;
                    }
                    self.note_released(&row.ticket);
                }
            } else if held_on_primary && self.dry_run && !unstarted {
                // As the real pass would leave it once released; only this
                // pass's row changes.
                self.note_released(&row.ticket);
            }
            // Rule 5 (ADR-0122): the report of a session whose lease was
            // taken over is refused: no event, no push of its branch.
            if let Some(node) = self.refused_report(&row.ticket, &row.session) {
                self.say_refused(&row.ticket, &row.session, node.as_deref());
                continue;
            }
            // Before the `continue` below: a released launch still spends.
            let idle_bump = self.settle_covered_bump(row, &queued);
            // Released: this launch no longer pins its ticket
            // to its event, so the frontier offers it again.
            if !covered && self.events.events.contains_key(&row.session) {
                self.evented.insert(row.ticket.clone());
            }
            self.over.push((
                row.session.clone(),
                row.ticket.clone(),
                row.launched_at.unwrap_or(self.now),
            ));
            if self.open.contains(&row.ticket) {
                let ended_at = ended_at(&self.state_dir, &row.session)
                    .unwrap_or_else(|| row.launched_at.unwrap_or(self.now));
                self.ended.push(EndedSession {
                    ticket: row.ticket.clone(),
                    session: row.session.clone(),
                    at: ended_at,
                });
            }
            // A launch the network cut off makes no event: its ticket
            // starts again once the API answers.
            let cut_off = self.note_launch_error(row);
            let interrupted = cut_off && !covered && self.restart_interrupted(row);
            if covered || interrupted {
                continue;
            }
            if unstarted {
                self.note_unstarted(row);
                continue;
            }
            if self.held_on_budget(row) {
                continue;
            }
            if row.held_fork_pr() {
                fork_prs.push(row.clone());
                continue;
            }
            if let Some(at_ms) = idle_bump {
                if !cut_off && self.restart_idle_bump(row, at_ms) {
                    continue;
                }
            }
            if let Some(event) = row.event(self.open.contains(&row.ticket)) {
                let event = if row.in_cluster() {
                    from_an_actor(event, self.slug)
                } else {
                    event
                };
                // An entry with no record was judged before holds were
                // counted: its launch is history, not a new hold.
                if matches!(event.kind, EventKind::Held | EventKind::Ended)
                    && !self.events.events.contains_key(&event.key)
                {
                    let said = row.report.as_ref().map(|report| report.text.as_str());
                    let detail = row.report.as_ref().map(|report| &report.text);
                    let detail = detail.or(row.reason.as_ref()).map_or("", String::as_str);
                    // A size handoff ends a session with no report: the
                    // work goes on, so it is no hold.
                    let answer = self.answer_of(&event);
                    if answer.as_deref().is_some_and(holds::handed_off) {
                        self.note_uncounted(&row.ticket, &event.key, detail);
                    } else {
                        self.note_hold(&row.ticket, &event.key, said, detail);
                        // The 25th cut-off launch in a row is judged.
                        if !cut_off && self.salvage(row, answer.as_deref()) {
                            continue;
                        }
                    }
                }
                self.offer(&row.ticket, event);
            }
        }
        self.ship_fork_prs(fork_prs);
        if (cleared || self.api.counted) && !self.dry_run {
            if let Err(error) = self.events.write(&self.store_path) {
                self.warn(format!("could not write events.json: {error}"));
            }
        }
        Ok(())
    }

    /// A cluster launch that started no actor: no event, and the ticket
    /// joins `ready` as a budget relaunch does, for the Mac until the next
    /// UTC day.
    fn note_unstarted(&mut self, row: &LaunchRow) {
        if row.claim_held {
            self.cluster
                .kept
                .insert(row.ticket.clone(), row.session.clone());
        }
        let day = utc_day(row.launched_at.unwrap_or(self.now));
        let said = self.events.cluster.failed.get(&row.ticket);
        if said.is_none_or(|said| *said < day) {
            let log = record::err_path(&record::launches_dir(&self.state_dir), &row.session);
            let reason = row.reason.as_deref().unwrap_or("no actor started");
            self.note_cluster_failed(&row.ticket, day.clone(), reason, &log);
        }
        self.write_failed_day(&row.ticket, &row.session, &day);
        self.budget.relaunch.push(row.ticket.clone());
    }

    /// Remembers the failed cluster start of `id` on `day` and says it.
    pub(super) fn note_cluster_failed(&mut self, id: &str, day: String, reason: &str, log: &Path) {
        self.events.cluster.failed.insert(id.to_string(), day);
        let line = format!(
            "cluster start failed {id}: {reason} (log: {}); Mac until tomorrow UTC",
            log.display()
        );
        self.report.say(line.clone());
        if self.dry_run {
            return;
        }
        self.write_store();
        if let Err(error) = pass_log(&self.own_dir, &line) {
            self.warn(format!("could not write pass.log: {error}"));
        }
        let event = serde_json::json!({
            "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
            "kind": "cluster_start_failed",
            "programme": self.slug,
            "ticket": id,
            "reason": reason,
        });
        if let Err(error) =
            greenlift_programme::programme::orchestrator::append_json(&self.state_dir, &event)
        {
            self.warn(format!("could not record cluster_start_failed: {error}"));
        }
    }

    /// An open ticket parked in flight with nobody on it becomes one `ended`
    /// event per branch head (t46). Left out: a ticket with a session at
    /// work or a live claim (`running`), a launch whose event was made or is
    /// pending (`evented`), and a budget hold that starts again today. The
    /// head's key stays listed while the branch stands there, so its entry
    /// outlives the week and the same head never makes a second event. A
    /// branch `stranded.json` judged follows its entry, and every other one
    /// that needs a session makes a `finish` event.
    pub(super) fn read_stranded(&mut self) {
        let standing = self.read_standing();
        let parked = std::mem::take(&mut self.parked);
        if self.gate.was_cut() || (self.interrupted)() {
            // The pass fails for the cut, or ends for the signal: its heads stay
            // listed, so no key is pruned, and no event comes from entries that
            // may never have been read.
            for head in &parked {
                self.listed
                    .insert(drive::stranded_key(&head.ticket, &head.tip));
            }
            return;
        }
        let before = self.pending.len();
        for head in &parked {
            let key = drive::stranded_key(&head.ticket, &head.tip);
            self.listed.insert(key.clone());
            // The frontier never lists a parked ticket: a hold on another
            // node is said here.
            if self.is_elsewhere(&head.ticket) && self.says_held(&head.ticket) {
                self.say_barred(&head.ticket);
            }
            if self.running.contains(&head.ticket)
                || self.api.interrupted.contains(&head.ticket)
                || self.evented.contains(&head.ticket)
                || self.budget.relaunch.contains(&head.ticket)
            {
                continue;
            }
            // Released, by the person (f280) or by a refused host place: the
            // frontier never lists a ticket parked on its branch, so it joins
            // `ready`, as a budget relaunch does, and its launch resumes the
            // branch. One due later keeps its release and waits for the date.
            // So does a ticket whose session on another node let its lease
            // lapse: the start takes it over from the pushed branch
            // (ADR-0122). And so does one whose start never ran, such as a
            // takeover whose launch failed, on whichever node. Merged work is
            // not redone: its event judges it.
            let starts_here = !head.merged && self.starts_parked(&head.ticket);
            if starts_here || self.events.released.contains_key(&head.ticket) {
                if self.dues.later(&head.ticket).is_none() && !self.ready.contains(&head.ticket) {
                    self.ranks.resumed.insert(head.ticket.clone());
                    self.ready.push(head.ticket.clone());
                }
                continue;
            }
            let Some(event) = self.parked_event(head, &standing) else {
                continue;
            };
            self.note_uncounted(&head.ticket, &event.key, &event.detail);
            // Whatever the answer, the ticket is the event's, not the frontier's.
            self.evented.insert(head.ticket.clone());
            if self.decide(&event.key) == Decision::Skip {
                self.say_given_up(&event.key);
            } else {
                self.pending.push(event);
            }
        }
        let made = self.pending.len() - before;
        self.add_finish_events(&standing);
        // A signal can arrive during the listing `add_finish_events` reads.
        if made > 0 && !(self.interrupted)() {
            self.report
                .say(format!("stranded: {made} ticket(s) -> events"));
        }
    }

    /// Drops a `rearm --rerun` mark that can never fire (f221): its key is
    /// no longer listed (a newer launch, a moved branch tip), or its ticket
    /// is not open. A listed key with no event this pass (a budget hold, a
    /// session at work, a branch listing that failed) keeps its mark. It
    /// writes the store itself, since `settle` does not see a cleared mark.
    pub(super) fn drop_idle_reruns(&mut self) {
        let runs_dir = self.own_dir.join("runs");
        let idle: Vec<String> = self
            .events
            .events
            .iter()
            .filter(|(key, entry)| {
                let open = entry
                    .ticket
                    .as_ref()
                    .is_some_and(|ticket| self.open.contains(ticket));
                entry.rerun
                    && !(open && self.listed.contains(*key))
                    && !event_run_busy(entry, &runs_dir)
            })
            .map(|(key, _)| key.clone())
            .collect();
        if idle.is_empty() {
            return;
        }
        for key in &idle {
            if let Some(entry) = self.events.events.get_mut(key) {
                entry.rerun = false;
            }
            self.report
                .say(format!("re-armed {key}: no event to run, mark dropped"));
        }
        if self.dry_run {
            return;
        }
        if let Err(error) = self.events.write(&self.store_path) {
            self.warn(format!("could not write events.json: {error}"));
        }
    }

    /// What to do with the event of `key`, given the store and the runs.
    pub(super) fn decide(&self, key: &str) -> Decision {
        let runs_dir = self.own_dir.join("runs");
        let entry = self.events.events.get(key);
        // Re-armed by the person (f221): one more run, whatever the last said.
        if entry.is_some_and(|entry| entry.rerun && !event_run_busy(entry, &runs_dir)) {
            return Decision::Rerun;
        }
        let decision = drive::decide(entry, &|entry| run_seen(entry, &runs_dir));
        match entry {
            Some(entry)
                if decision == Decision::Skip && run_seen(entry, &runs_dir) == RunSeen::Fine =>
            {
                match self.main_red_wait(entry) {
                    Some(main_red::RedState::Clear) => Decision::Rerun,
                    Some(main_red::RedState::Red) => Decision::Skip,
                    Some(main_red::RedState::Unread) | None
                        if drive::wait_due(entry, hold_class_of(entry, &runs_dir), self.now) =>
                    {
                        Decision::Rerun
                    }
                    Some(main_red::RedState::Unread) | None => decision,
                }
            }
            _ => decision,
        }
    }

    /// How the ticket's repositories read, when the entry's answer is
    /// `HELD wait: main red`; `None` for any other answer.
    pub(super) fn main_red_wait(&self, entry: &Entry) -> Option<main_red::RedState> {
        let answer = finished_answer(entry, &self.own_dir.join("runs"))?;
        drive::waits_on_main_red(&answer).then(|| self.main_red_state(entry.ticket.as_deref()))
    }

    /// The ready tickets: not due later, not running, not left to an
    /// event. A ticket whose newest launch has an event is left to that
    /// event's run, which relaunches, closes or holds it: the pass never
    /// starts what it just saw end. A held ticket starts again when someone
    /// launches it by hand (a newer launch), or once its record is pruned.
    pub(super) fn read_frontier(&mut self) -> Result<(), CliError> {
        let rows: Vec<FrontierRow> = self.reads.frontier()?;
        // A run still at work (a relaunch it makes, say) also holds its ticket.
        let runs_dir = self.own_dir.join("runs");
        let under_way: Vec<String> = self
            .events
            .events
            .values()
            .filter(|entry| entry.state == RunState::Pending || alive(entry))
            .filter(|entry| run_seen(entry, &runs_dir) != RunSeen::NeverRan)
            .filter_map(|entry| entry.ticket.clone())
            .collect();
        self.evented.extend(under_way);
        // A released ticket `read_stranded` put in `ready` waits for a run
        // still at work on it, like any other ticket.
        let evented = &self.evented;
        self.ready.retain(|id| !evented.contains(id));
        if self.dry_run {
            let waiting: Vec<String> = self
                .events
                .released
                .keys()
                .filter(|ticket| self.evented.contains(*ticket))
                .cloned()
                .collect();
            for ticket in waiting {
                self.report
                    .say(format!("released {ticket}: waits on a judgement run"));
            }
        }
        for id in std::mem::take(&mut self.budget.relaunch) {
            let startable = !self.evented.contains(&id) && !self.running.contains(&id);
            if self.is_elsewhere(&id) && self.dues.later(&id).is_none() {
                self.say_barred(&id);
            }
            if startable && self.dues.later(&id).is_none() {
                self.ranks.resumed.insert(id.clone());
                self.ready.push(id);
            }
        }
        self.ready_interrupted();
        self.ready_restarting();
        self.ranks.bumped = self.queued_bumps();
        for row in rows {
            let due_later = match row.due.as_deref().map(parse_due) {
                Some(Ok(due)) => self.dues.is_later(due),
                Some(Err(text)) => {
                    self.warn(format!("{}: unreadable due date {text:?}", row.id));
                    continue;
                }
                None => false,
            };
            if !due_later && !self.evented.contains(&row.id) && self.is_elsewhere(&row.id) {
                self.say_barred(&row.id);
            }
            if due_later
                || self.evented.contains(&row.id)
                || self.running.contains(&row.id)
                || self.ready.contains(&row.id)
            {
                continue;
            }
            self.ready.push(row.id);
        }
        self.hold_back_awaiting();
        if self.dry_run {
            let stuck: Vec<String> = self
                .events
                .released
                .keys()
                .filter(|ticket| {
                    !self.ready.contains(*ticket)
                        && !self.awaiting.contains_key(*ticket)
                        && !self.running.contains(*ticket)
                        && !self.evented.contains(*ticket)
                })
                .cloned()
                .collect();
            for ticket in stuck {
                let (state, reason) = match self.dues.later(&ticket) {
                    Some(due) => (
                        format!("waits until due {due}"),
                        "  starts then unless blocked, closed, or held in its Handoff",
                    ),
                    None => (
                        "not startable".to_string(),
                        "  blocked, closed, or held in its Handoff",
                    ),
                };
                self.report.say(format!("released {ticket}: {state}"));
                self.report.say(reason.to_string());
            }
        }
        Ok(())
    }

    pub(super) fn queue_key(&self, id: &str) -> String {
        format!("{}:{}/{id}", self.repo, self.slug)
    }

    /// Since when each ready ticket has been ready, kept from pass to pass in
    /// `ready-since.json`; a ticket that left the ready set is dropped. A
    /// file that cannot be read counts every ticket as ready now.
    pub(super) fn note_ready_since(&mut self) {
        let path = self.own_dir.join("ready-since.json");
        let seen = read_ready_since(&path).unwrap_or_else(|error| {
            self.warn(format!(
                "{}: {error}; every ready ticket counts as ready now",
                path.display()
            ));
            BTreeMap::new()
        });
        let since: BTreeMap<String, i64> = self
            .ready
            .iter()
            .map(|id| (id.clone(), seen.get(id).copied().unwrap_or(self.now)))
            .collect();
        if !self.dry_run && since != seen {
            if let Err(error) = write_ready_since(&path, &since) {
                self.warn(format!("could not write {}: {error}", path.display()));
            }
        }
        self.ranks.ready_since = since;
    }

    /// This map's queued bumps of open tickets, with their arrival. An entry
    /// whose ticket is no longer open (closed, out of scope or gone) is dropped here and
    /// journalled, unless a session still runs it; a dry run only skips it. A queue that cannot be read is
    /// said once and reads as empty.
    pub(super) fn queued_bumps(&mut self) -> BTreeMap<String, u64> {
        let bumps = Bumps::in_state_dir(&self.state_dir);
        let entries = match bumps.list() {
            Ok(entries) => entries,
            Err(error) => {
                self.warn(format!("bump queue unread: {error}"));
                return BTreeMap::new();
            }
        };
        for path in bumps.unreadable() {
            self.warn(format!(
                "{}: unreadable bump entry, skipped",
                path.display()
            ));
        }
        let mut live = BTreeMap::new();
        for entry in entries {
            let own = |key: &TicketRef| key.repo == self.repo && key.slug == self.slug;
            let Some(key) = entry.key().filter(own) else {
                continue;
            };
            if self.ranks.spent.contains(&key.id) {
                continue;
            }
            if self.open.contains(&key.id) {
                live.insert(key.id, entry.at_ms);
            } else if !self.dry_run && !self.running.contains(&key.id) {
                match bumps.remove(&key) {
                    Ok(Some(entry)) => self.journal_bump(
                        "ticket_unbumped",
                        &entry.ticket,
                        &[("by", "drive".into()), ("why", "closed".into())],
                    ),
                    Ok(None) => {}
                    Err(error) => self.warn(format!("could not drop {key}: {error}")),
                }
            }
        }
        live
    }

    /// One `events.jsonl` line about a bump.
    pub(super) fn journal_bump(
        &mut self,
        kind: &str,
        ticket: &str,
        more: &[(&str, serde_json::Value)],
    ) {
        let mut line = serde_json::json!({
            "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
            "kind": kind,
            "ticket": ticket,
        });
        if let Some(object) = line.as_object_mut() {
            for (field, content) in more {
                object.insert((*field).to_string(), content.clone());
            }
        }
        if let Err(error) =
            greenlift_programme::programme::orchestrator::append_json(&self.state_dir, &line)
        {
            self.warn(format!("could not record {kind}: {error}"));
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::eligible::io_error;
    use super::super::owner::Board;
    use super::super::{CliError, FrontierRow, Greenlift, MapReads, PROBE_WALL};
    use greenlift_programme::programme::drive::LaunchRow;
    use greenlift_programme::programme::stranded::board::{BoardBranch, BoardOwner, OwnerState};

    /// The reads of a test: a fake [`Greenlift`] answers each as the command
    /// would print it.
    pub(in super::super) struct Answered<'a>(pub(in super::super) &'a dyn Greenlift);

    impl Answered<'_> {
        fn ask<T: serde::de::DeserializeOwned>(&self, what: &str) -> Result<T, CliError> {
            let args = ["programme".to_string(), what.to_string()];
            let ran = self
                .0
                .run_within(&args, PROBE_WALL)
                .map_err(|error| io_error(format!("programme {what}: {error}")))?;
            serde_json::from_str(ran.stdout.trim()).map_err(io_error)
        }
    }

    impl MapReads for Answered<'_> {
        fn launches(&self, _caller: &str) -> Result<Vec<LaunchRow>, CliError> {
            self.ask("launches")
        }

        fn frontier(&self) -> Result<Vec<FrontierRow>, CliError> {
            self.ask("frontier")
        }

        /// Every branch asked about is on the board with its owner gone.
        fn board(&self, branches: &[String]) -> Board {
            let gone = |branch: &String| BoardBranch {
                path: None,
                branch: branch.clone(),
                sessions: Vec::new(),
                owner: Some(BoardOwner {
                    state: OwnerState::Gone,
                    session: None,
                }),
                pushed: None,
            };
            Board {
                repo: "alpha".to_string(),
                branches: Ok(branches.iter().map(gone).collect()),
            }
        }

        fn live_claim(&self, _branch: &str) -> Result<bool, String> {
            Ok(false)
        }
    }
}
