//! The pass starts bumped and ready tickets within the budget.

use super::super::hold::TAKEN_OVER_FROM;
use super::super::launch::COULD_NOT_START;
use super::super::repos::{Asker, Cloner};
use super::super::CliError;
use super::eligible::{capacity_line, io_error, pass_log};
use super::pass;
use super::pass::{command, first_line};
use super::steps::answer_of;
use super::{alive, CapacityAnswer, Pass, Ran, Started, START_WALL};
use crate::cli::outcome::{exit_code, CliOutcome};
use greenlift_core::disk::DiskProbe;
use greenlift_programme::programme::budget;
use greenlift_programme::programme::bumps::waits::Waits;
use greenlift_programme::programme::bumps::{Bumps, TicketRef};
use greenlift_programme::programme::capacity::{LoadShut, Priority};
use greenlift_programme::programme::drive::{self, Event, EventKind};
use greenlift_programme::programme::launch::{catch_up, record};
use greenlift_programme::programme::model::MapStatus;
use greenlift_programme::programme::place::StartPlace;
use greenlift_programme::programme::repos::Held;
use greenlift_programme::programme::start_order::{Candidate, Room};
use greenlift_programme::programme::worktree_budget::{self, Charge};

/// How a start's line ends.
fn in_the_cluster(place: StartPlace) -> &'static str {
    match place {
        StartPlace::Cluster => " in the cluster",
        StartPlace::Mac => "",
    }
}

/// Whether a capacity question lists the cluster's seats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AskSeats {
    List,
    Skip,
}

/// How far one ticket's start went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Start {
    Launched,
    /// Its claim was refused, a signal came, or a repository it needs is
    /// not there: no session runs.
    Skipped,
    /// It was claimed and its launch failed; the claim is released.
    Failed,
    /// The cluster launcher could not be spawned: no actor runs, the claim is
    /// released and the map's other starts go on.
    Unstarted,
    /// Its launch reached the wall after the claim moved to its session: that
    /// may run, so the claim is kept.
    Unconfirmed,
}

impl Start {
    /// What to say of a start that launched nothing for sure; `None` for a
    /// launched one.
    pub(super) fn unstarted(self) -> Option<&'static str> {
        match self {
            Self::Launched => None,
            Self::Skipped | Self::Failed | Self::Unstarted => {
                Some("claim or launch did not start it")
            }
            Self::Unconfirmed => Some("its launch is unconfirmed"),
        }
    }
}

/// The launch's lines of what it changed in the ticket's branches, or could
/// not.
fn caught_up(stderr: &str) -> impl Iterator<Item = &str> {
    stderr.lines().filter(|line| {
        line.starts_with(catch_up::PREFIX)
            && !line.starts_with(catch_up::READING)
            && ![catch_up::STOPPING, catch_up::REPEAT].contains(line)
    })
}

/// Why a launch failed: that its session could not start, else its first line
/// that is not the catch-up's.
fn why_failed(ran: &std::io::Result<Ran>) -> String {
    let said = ran.as_ref().ok().and_then(|ran| {
        let mut lines = ran.stderr.lines();
        lines
            .clone()
            .find(|line| line.starts_with(COULD_NOT_START))
            .or_else(|| lines.find(|line| !line.starts_with(catch_up::PREFIX)))
    });
    said.map_or_else(|| first_line(ran), str::to_string)
}

/// The launch exits that are a refusal or an interruption, not a failure: no
/// place, the kill switch or a claim held elsewhere (blocked), a paused map
/// (needs a decision), interrupted, a signal (SIGHUP is 129, a code only unix
/// names), or killed by one (-1). A launch that crashes on a signal every time
/// reads -1 too, so it is not counted: `Ran` carries no signal number.
// holds-until: a launch that dies on a signal at every pass is observed; then
// `Ran` carries the signal number and crash signals count.
const NOT_A_FAILURE: [i32; 7] = [
    exit_code(&CliOutcome::Blocked),
    exit_code(&CliOutcome::Interrupted),
    exit_code(&CliOutcome::NeedsDecision),
    129,
    exit_code(&CliOutcome::Sigint),
    exit_code(&CliOutcome::Sigterm),
    -1,
];

/// Whether a launch that did not start counts toward the hold cap: one that
/// could not be run at all does, a refusal or an interruption does not.
fn counts_as_failed(ran: &std::io::Result<Ran>) -> bool {
    match ran {
        Ok(ran) => !NOT_A_FAILURE.contains(&ran.code),
        Err(error) => error.kind() != std::io::ErrorKind::Interrupted,
    }
}

impl Pass<'_> {
    /// Starts one ticket of the walk, or says it would in a dry run.
    pub(super) fn start_candidate(
        &mut self,
        one: &Candidate,
        room: &Room,
        place: StartPlace,
        order: u32,
    ) -> Result<Start, CliError> {
        let id = &one.id;
        let started = if self.dry_run {
            if self.events.released.contains_key(id) {
                self.report.say(format!("released {id}: would launch"));
            }
            self.say_would_clone(id);
            self.say_would_start_parked(id);
            let tier = one.tier.word();
            self.report.say(format!(
                "would launch {id} ({tier}){}",
                in_the_cluster(place)
            ));
            self.report.launched += 1;
            Start::Launched
        } else {
            self.start_live(one, room, place)?
        };
        if started == Start::Launched && place == StartPlace::Cluster {
            self.cluster.launched += 1;
            self.fleet.note_cluster_start();
        }
        if started == Start::Launched && place == StartPlace::Mac && self.charged(id) == Charge::Own
        {
            self.disk.own_launched += 1;
        }
        if started == Start::Launched {
            self.report.starts.push(Started {
                id: id.clone(),
                tier: one.tier.word(),
                order,
            });
        }
        Ok(started)
    }

    fn start_live(
        &mut self,
        one: &Candidate,
        room: &Room,
        place: StartPlace,
    ) -> Result<Start, CliError> {
        let key = self.queue_key(&one.id);
        let bumped = self.ranks.bumped.contains_key(&one.id);
        if bumped {
            self.report.say(format!("starting bumped {key}"));
        }
        let started = self.start_one(&one.id, place).inspect_err(|_| {
            if bumped {
                self.keep_start(&one.id, Start::Failed, place);
            }
        })?;
        if bumped {
            self.keep_start(&one.id, started, place);
        }
        let Some(unstarted) = started.unstarted() else {
            self.note_bump_launched(&one.id, room.left());
            return Ok(started);
        };
        if bumped {
            self.journal_bump("ticket_bump_failed", &key, &[("reason", unstarted.into())]);
        }
        Ok(started)
    }

    /// The launch of a queued ticket is journalled with who bumped it, why,
    /// and the `free` places it found; its entry stays until a later pass
    /// reads that the launch worked. Any other ticket is a no-op.
    fn note_bump_launched(&mut self, id: &str, free: u32) {
        let key = self.queue_key(id);
        let Ok(ticket) = TicketRef::parse(&key) else {
            return;
        };
        let bumps = Bumps::in_state_dir(&self.state_dir);
        match bumps.list() {
            Err(error) => self.warn(format!("bump of {key} unread: {error}")),
            Ok(entries) => {
                let Some(entry) = entries
                    .into_iter()
                    .find(|entry| entry.key().as_ref() == Some(&ticket))
                else {
                    return;
                };
                // What it waited for is over.
                Waits::in_state_dir(&self.state_dir).remove(&ticket);
                self.journal_bump(
                    "ticket_bump_launched",
                    &key,
                    &[
                        ("by", entry.by.into()),
                        ("why", entry.why.into()),
                        ("free", free.into()),
                    ],
                );
            }
        }
    }

    /// The host as `programme capacity` reads it. An approved map's
    /// `admissible` ready tickets are recorded as demand by the ask. The
    /// cluster's seats are listed only when `seats` says so.
    pub(super) fn ask_capacity(
        &self,
        admissible: usize,
        seats: AskSeats,
    ) -> Result<CapacityAnswer, CliError> {
        self.ask(&self.capacity_probe(admissible, seats))
    }

    /// The command [`Pass::ask_capacity`] runs.
    pub(super) fn capacity_probe(&self, admissible: usize, seats: AskSeats) -> Vec<String> {
        let records = !self.dry_run && self.priority() == Priority::Ticket;
        self.capacity_args(records.then_some(admissible), seats)
    }

    /// The host as `programme capacity` reads it with no demand recorded and
    /// no seats listed.
    pub(super) fn ask_host(&self) -> Result<CapacityAnswer, CliError> {
        self.ask(&self.capacity_args(None, AskSeats::Skip))
    }

    fn capacity_args(&self, demand: Option<usize>, seats: AskSeats) -> Vec<String> {
        let count = demand.map(|demand| demand.to_string());
        let mut tail = vec!["--dir", &self.dir_arg, "--json"];
        if seats == AskSeats::Skip {
            tail.push("--no-cluster");
        }
        if let Some(count) = &count {
            tail.extend(["--ready", count]);
        }
        command(&["programme", "capacity"], &tail)
    }

    fn ask(&self, args: &[String]) -> Result<CapacityAnswer, CliError> {
        answer_of(args, self.greenlift.probe(args))
    }

    /// Whose budget the ticket is charged to; one the pass has no entry for is
    /// the map's.
    pub(super) fn charged(&mut self, id: &str) -> Charge {
        let Some(repos) = self
            .cluster
            .tickets
            .get(id)
            .and_then(|ticket| ticket.repos.clone())
        else {
            return Charge::Own;
        };
        let own = self.repo.clone();
        Charge::of(Some(&repos), &own, |name| self.key_of(name))
    }

    /// The claim key of the checkout `name`, asked once a pass.
    fn key_of(&mut self, name: &str) -> Option<String> {
        if let Some(known) = self.disk.keys.get(name) {
            return known.clone();
        }
        let footprints = worktree_budget::Footprints::read(&self.state_dir);
        let key = super::super::launch::budget_key(self.gate, &self.disk.root, &footprints, name)
            .unwrap_or_else(|error| {
                self.warn(format!("{error}; its tickets are charged to {}", self.repo));
                None
            });
        self.disk.keys.insert(name.to_string(), key.clone());
        key
    }

    /// Records the map's remaining unclaimed ready count as demand. An
    /// interrupted pass records nothing: the earlier, larger want goes stale
    /// by itself.
    pub(super) fn record_demand(&mut self, left: usize) {
        if (self.interrupted)() {
            return;
        }
        let left = left.to_string();
        // A probe too: its want record is written to a temporary file and
        // renamed, so a kill leaves no half record.
        let ran = self.greenlift.probe(&command(
            &["programme", "capacity"],
            &[
                "--dir",
                &self.dir_arg,
                "--ready",
                &left,
                "--json",
                "--no-cluster",
            ],
        ));
        if matches!(&ran, Err(error) if error.kind() == std::io::ErrorKind::Interrupted) {
            return;
        }
        if !matches!(&ran, Ok(ran) if ran.code == 0) {
            self.warn(format!("demand not recorded: {}", first_line(&ran)));
        }
    }

    /// The pass's capacity answer, one `pass.log` line (f109), so the wait of
    /// ready tickets can be counted later: `capacity ready=R free=F demand=D
    /// cushion=C launched=L`, ` yielded=<slugs>` when a standing map left
    /// places to ticket maps, and ` shut=load:<load>>=<limit>` when the
    /// load was over its limit.
    pub(super) fn log_capacity(
        &mut self,
        answer: &CapacityAnswer,
        shut: Option<LoadShut>,
        budget: Option<usize>,
    ) {
        let mut line = capacity_line(self.ready.len(), answer, self.launched, budget);
        if let Some(shut) = shut {
            line.push_str(&format!(" shut=load:{:.0}>={}", shut.load, shut.limit));
        }
        if let Err(error) = pass_log(&self.own_dir, &line) {
            self.warn(format!("could not write pass.log: {error}"));
        }
    }

    /// The map repository's worktree budget for this pass (f200), `None` when
    /// it is off: no footprint recorded, free space unread, or the running
    /// launches unreadable (said once).
    pub(super) fn worktree_budget(&mut self) -> Option<worktree_budget::Budget> {
        let repo_key = self.disk.repo_key.clone()?;
        let repo = self.repo.clone();
        self.budget_for(&repo, &repo_key)
    }

    /// The budget of the checkout `name` a ticket names, `None` when it is
    /// off.
    pub(super) fn budget_of(&mut self, name: &str) -> Option<worktree_budget::Budget> {
        let repo_key = self.key_of(name)?;
        self.budget_for(name, &repo_key)
    }

    fn budget_for(&mut self, repo: &str, repo_key: &str) -> Option<worktree_budget::Budget> {
        // holds-until: free space is read per named checkout. A repository with
        // no map in the walk has only this map's reading.
        let free = self
            .disk
            .walk_free
            .get(repo_key)
            .copied()
            .or(self.disk.free)?;
        let footprint = worktree_budget::Footprints::read(&self.state_dir).footprint(repo_key)?;
        let launches = record::launches_dir(&self.state_dir);
        let in_flight = match worktree_budget::in_flight(&launches, repo_key, self.now) {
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
            repo,
            repo_key,
            free,
            self.disk.floor,
            Some(footprint),
            in_flight,
        )
    }

    /// Says a pass the budget caps, and pages it once per episode: capped is
    /// the budget starting fewer than the ready tickets the host would take.
    /// Only the tickets charged to the map's repository count.
    pub(super) fn note_budget(&mut self, budget: Option<&worktree_budget::Budget>, host: u32) {
        let mut ready = 0;
        for id in self.ready.clone() {
            if self.charged(&id) == Charge::Own {
                ready += 1;
            }
        }
        let elsewhere = self.ready.len() - ready;
        let takes = ready.min(usize::try_from(host).unwrap_or(usize::MAX));
        let capped = budget.filter(|budget| budget.allowed < takes);
        if let Some(budget) = capped {
            let line = budget.line(self.disk.own_launched, ready, elsewhere);
            if !self.dry_run {
                pass::tell_map(self.slug, &line);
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
                    pass::tell_map(self.slug, &line);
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

    /// Claims the ticket for this pass. A claim that reached its wall may
    /// have been written: the pass releases it when it finishes, unless the
    /// takeover's clear was refused or did not answer, or its row could not be
    /// read back; then its hold is kept and only its claim file is deleted.
    fn claim(&mut self, id: &str) -> Result<Ran, CliError> {
        let args = command(
            &["programme", "claim"],
            &[
                self.slug,
                id,
                "--dir",
                &self.dir_arg,
                "--session",
                &self.pass_session,
            ],
        );
        self.greenlift
            .run_within(&args, START_WALL)
            .map_err(|error| {
                let next = if error.kind() == std::io::ErrorKind::TimedOut {
                    match self.settle_lost_takeover(id) {
                        super::fleet::ClaimAfter::Release => {
                            self.unlaunched.insert(id.to_string());
                            "; this pass releases the claim, the next one tries again"
                        }
                        super::fleet::ClaimAfter::Keep => {
                            self.drop_claim_file(id);
                            "; a pass tries again, after any hold it took lapses \
                             (30 minutes, or 8 hours for a hand launch)"
                        }
                    }
                } else {
                    ""
                };
                io_error(format!("programme claim {id}: {error}{next}"))
            })
    }

    fn start_one(&mut self, id: &str, place: StartPlace) -> Result<Start, CliError> {
        // Held until the claim is written: from then on the claim keeps them.
        let Some(repositories) = self.with_repositories(id) else {
            return Ok(Start::Skipped);
        };
        super::super::claim_cli::heal_merge_driver(std::path::Path::new(&self.dir_arg));
        // The claim an actor that never started left behind.
        if let Some(session) = self.cluster.kept.remove(id) {
            self.release(id, &session);
        }
        let claimed = self.claim(id);
        drop(repositories);
        let claimed = claimed?;
        if claimed.code != 0 {
            let reason = claimed.stderr.lines().next().unwrap_or("not claimed");
            self.report.say(format!("skipped {id}: {reason}"));
            return Ok(Start::Skipped);
        }
        self.unlaunched.insert(id.to_string());
        self.report.say(format!("claimed {id}"));
        self.say_restart(id);
        for line in claimed.stderr.lines() {
            if line.contains(TAKEN_OVER_FROM) {
                self.fleet.say(line.to_string());
            }
        }
        if (self.interrupted)() {
            return Ok(Start::Skipped);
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
        if place == StartPlace::Cluster {
            tail.push("--cluster");
        }
        let started = self
            .greenlift
            .run_within(&command(&["programme", "launch"], &tail), START_WALL);
        if let Ok(ran) = &started {
            for line in caught_up(&ran.stderr) {
                self.report.say(line.to_string());
            }
        }
        Ok(match &started {
            Ok(ran) if ran.code == 0 => self.note_launched(id, ran, place),
            Ok(ran) if ran.code == record::UNSTARTED_EXIT && place == StartPlace::Cluster => {
                self.note_unspawned(id, ran)
            }
            Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
                self.settle_timed_out(id, error)
            }
            _ => {
                // A claim whose launch failed to start is released at once.
                let why = why_failed(&started);
                self.warn(format!("failed {id}: {why}"));
                if counts_as_failed(&started) && !(self.interrupted)() {
                    self.note_failed_launch(id, &why);
                }
                self.release_unlaunched();
                Start::Failed
            }
        })
    }

    /// The launch started: said, counted and its release consumed.
    fn note_launched(&mut self, id: &str, ran: &Ran, place: StartPlace) -> Start {
        self.unlaunched.remove(id);
        self.launched += 1;
        self.report.launched += 1;
        let line = format!(
            "launched {id} {}{}",
            ran.stdout.trim().trim_start_matches("started "),
            in_the_cluster(place)
        );
        // The digest counts the day's `launched` lines of pass.log.
        if let Err(error) = pass_log(&self.own_dir, &line) {
            self.warn(format!("could not write pass.log: {error}"));
        }
        self.report.say(line);
        self.consume_release(id);
        Start::Launched
    }

    /// `launch --cluster` could not spawn the launcher: the claim is given
    /// back and the ticket goes to the Mac until the next UTC day.
    fn note_unspawned(&mut self, id: &str, ran: &Ran) -> Start {
        self.release_unlaunched();
        // The launch names its session and why it could not start on stderr.
        let session = ran
            .stderr
            .split_once(" as session ")
            .and_then(|(_, rest)| rest.split(';').next())
            .unwrap_or("unknown");
        let reason = ran
            .stderr
            .lines()
            .find_map(|line| line.strip_prefix(COULD_NOT_START))
            .map_or_else(
                || "the cluster launcher could not be spawned".to_string(),
                |why| format!("could not start {why}"),
            );
        let log = record::err_path(&record::launches_dir(&self.state_dir), session);
        self.note_cluster_failed(id, self.budget.day.clone(), &reason, &log);
        Start::Unstarted
    }

    /// A launch that reached its wall. The launch moves the claim to its
    /// session before it starts it, so a claim this pass can still release
    /// had no session. One it cannot release may have: it stays, or a second
    /// session would start on the ticket.
    fn settle_timed_out(&mut self, id: &str, error: &std::io::Error) -> Start {
        self.unlaunched.remove(id);
        let released = self.run_release(id, &self.pass_session);
        if matches!(&released, Ok(ran) if ran.code == 0) {
            self.warn(format!("failed {id}: launch {error}; claim released"));
            if !(self.interrupted)() {
                self.note_failed_launch(id, &format!("launch {error}"));
            }
            return Start::Failed;
        }
        // Counted as started: it holds a place, and is no more demand.
        self.launched += 1;
        self.warn(format!(
            "launch of {id} unconfirmed: {error}; its claim stays ({}); see greenlift programme holders",
            first_line(&released)
        ));
        Start::Unconfirmed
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
        // After a cut, a parked or released ticket was never marked: the map
        // only looks drained.
        if self.gate.was_cut() {
            return;
        }
        let evented = self
            .events
            .events
            .values()
            .any(|entry| entry.ticket.is_some() && alive(entry));
        let drained = self.running.is_empty()
            && self.ready.is_empty()
            && self.pending.is_empty()
            && !evented
            && !self.cluster.waiting
            && self.launched == 0
            && self.report.main_red.held_back.is_empty()
            && !self.all_open_await()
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

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(stderr: &str) -> String {
        why_failed(&Ok(Ran {
            code: 1,
            stdout: String::new(),
            stderr: stderr.to_string(),
        }))
    }

    #[test]
    fn the_signal_hint_is_neither_relayed_nor_a_reason() {
        let moved = format!("{} alpha: moved", catch_up::PREFIX);
        let hint = format!("{}\n{}", catch_up::STOPPING, catch_up::REPEAT);
        let stderr = format!("{hint}\n{moved}\nboom\n");
        assert_eq!(caught_up(&stderr).collect::<Vec<_>>(), [moved.as_str()]);
        assert_eq!(failed(&stderr), "boom");
    }

    #[test]
    fn a_failed_launch_is_told_by_its_own_line_not_the_catch_ups() {
        let moved = format!("{} alpha: moved", catch_up::PREFIX);
        assert_eq!(failed(&format!("{moved}\nboom\n")), "boom");
        let unstarted = format!("{COULD_NOT_START} claude");
        assert_eq!(
            failed(&format!("{moved}\nwarning\n{unstarted}\n")),
            unstarted
        );
    }
}
