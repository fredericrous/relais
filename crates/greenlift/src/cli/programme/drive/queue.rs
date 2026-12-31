//! The start walk (ADR-0021): the ready tickets of every kept map stand in
//! one order, and each free place of the host goes to the first of them.
//!
//! A drive prepares every map, keeps those to finish (their lock and their
//! [`Pass`] with them), walks the one list of the ready tickets that may start
//! under `starts.lock`, then finishes every kept map, whatever ended the
//! walk. The order and the room are
//! [`greenlift_programme::programme::start_order`]'s.

use crate::cli::ctx::StartSwitch;

use super::super::capacity::warn_unreadable_want;
use super::super::{now_unix, CliError};
use super::cause::{Cause, Halt, StoppedBy, NOT_STARTED};
use super::eligible::{cut_by_signal, io_error, CutBySignal, Target};
use super::fleet::Turn;
use super::pass;
use super::start::{AskSeats, Start};
use super::steps::answer_of;
use super::{main_red, CapacityAnswer, Pass, Report, Waiting};
use greenlift::shared_state::tick::{HostKind, PeerSeats};
use greenlift_core::procs::{interrupt, LockFile};
use greenlift_policy::policy::ClusterLauncher;
use greenlift_programme::programme::bumps::waits::Reason;
use greenlift_programme::programme::capacity::{self, Host, LoadGate, Priority};
use greenlift_programme::programme::claim::ClaimKey;
use greenlift_programme::programme::model::MapStatus;
use greenlift_programme::programme::orchestrator;
use greenlift_programme::programme::place::{self, StartPlace};
use greenlift_programme::programme::start_order::{self, Candidate, ReadyFacts, Room};
use greenlift_programme::programme::wants::Wants;
use greenlift_programme::programme::worktree_budget::{Budget, Charge, Named};
use serde_json::json;
use std::any::Any;
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

/// Why a map waits after one of its launches failed.
const LAUNCH_FAILED: &str = "a launch failed; see the lines above";

/// A prepared map that is not finished yet.
pub(super) struct Kept<'a> {
    pub(super) pass: Pass<'a>,
    pub(super) repo_dir: PathBuf,
    /// The programme's drive lock, held until the map is finished.
    pub(super) _lock: LockFile,
}

impl Kept<'_> {
    /// Finishes the map whatever its starts did.
    fn finish(mut self, start_failure: Option<CliError>) -> Option<CliError> {
        let finished = self.pass.finish(&self.repo_dir).err();
        self.pass.first_failure(start_failure, finished)
    }
}

/// What preparing one map left.
pub(super) enum Readied<'a> {
    /// No pass ran: a stop, a busy lock or a refusal.
    Skipped,
    /// The map's pass is over.
    Finished(ClaimKey),
    /// Its ready tickets join the walk.
    Kept(ClaimKey, Box<Kept<'a>>),
    /// It starts no ticket, and finishes after the walk: every map has then
    /// reserved its event runs' places before any run starts.
    Unwalked(ClaimKey, Box<Kept<'a>>),
}

/// Whether a held map's ready tickets are in the walk.
#[derive(Clone, Copy, PartialEq, Eq)]
enum InWalk {
    Yes,
    No,
}

/// What one drive did to its maps.
#[derive(Default)]
pub(super) struct DrivenMaps {
    /// One entry per map reached, in the maps' order.
    pub(super) failures: Vec<Option<CliError>>,
    /// The walk's start lines, each with its map's index, in walk order.
    pub(super) start_lines: Vec<(usize, String)>,
}

/// Whether a drive writes anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DriveMode {
    Live,
    DryRun,
}

/// Prepares one target, given with its index in the targets.
pub(super) type Prepare<'p, 'a> =
    &'p mut dyn FnMut(usize, &'a Target, &'a mut Report) -> Result<Readied<'a>, CliError>;

/// Prepares every target in order, starts the kept ones' tickets in the one
/// order, then finishes every map still held, in the maps' order. A map that
/// fails never holds the rest (t51).
pub(super) fn drive_maps<'a>(
    targets: &'a [Target],
    reports: &'a mut [Report],
    switch: &StartSwitch,
    mode: DriveMode,
    prepare: Prepare<'_, 'a>,
) -> DrivenMaps {
    let mut driven = DrivenMaps::default();
    let mut prepared = Vec::new();
    let mut held: Vec<(usize, InWalk, Box<Kept<'a>>)> = Vec::new();
    for (index, (target, report)) in targets.iter().zip(reports).enumerate() {
        if interrupt::pending().is_some() {
            break;
        }
        driven
            .failures
            .push(match caught(&mut *prepare, index, target, report) {
                Ok(Readied::Skipped) => None,
                Ok(Readied::Finished(key)) => {
                    prepared.push(key);
                    None
                }
                Ok(Readied::Kept(key, map)) => {
                    prepared.push(key);
                    held.push((index, InWalk::Yes, map));
                    None
                }
                Ok(Readied::Unwalked(key, map)) => {
                    prepared.push(key);
                    held.push((index, InWalk::No, map));
                    None
                }
                Err(error) => Some(error),
            });
    }
    let (maps, mut passes): (Vec<usize>, Vec<&mut Pass<'a>>) = held
        .iter_mut()
        .filter(|(_, in_walk, _)| *in_walk == InWalk::Yes)
        .map(|(index, _, map)| (*index, &mut map.pass))
        .unzip();
    let walked = start_under_lock(&mut passes, &prepared, switch, mode);
    driven.start_lines = walked
        .lines
        .into_iter()
        .map(|(place, line)| (maps[place], line))
        .collect();
    let mut start_failures = walked.failures.into_iter();
    for (index, in_walk, map) in held {
        let start_failure = match in_walk {
            InWalk::Yes => start_failures.next().flatten(),
            InWalk::No => None,
        };
        driven.failures[index] = map.finish(start_failure);
    }
    driven
}

/// Prepares one map. A panic fails that map, as one in a child process did:
/// what it held is dropped on the way out, and the next map runs.
fn caught<'a>(
    prepare: Prepare<'_, 'a>,
    index: usize,
    target: &'a Target,
    report: &'a mut Report,
) -> Result<Readied<'a>, CliError> {
    // Named so the closure is inferred `FnOnce`, which moves `report` into
    // the call for `'a`.
    fn once<R, F: FnOnce() -> R>(call: F) -> F {
        call
    }
    catch_unwind(AssertUnwindSafe(once(move || {
        prepare(index, target, report)
    })))
    .unwrap_or_else(|panic| Err(panicked(panic.as_ref())))
}

/// The failure of a map whose preparation panicked.
fn panicked(panic: &(dyn Any + Send)) -> CliError {
    let message = panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("no message");
    io_error(format!("the pass panicked: {message}"))
}

/// What the walk did, by the maps' places in its list.
#[derive(Default)]
pub(super) struct Walked {
    pub(super) failures: Vec<Option<CliError>>,
    pub(super) lines: Vec<(usize, String)>,
}

impl Walked {
    fn nothing(maps: usize) -> Self {
        Self {
            failures: (0..maps).map(|_| None).collect(),
            lines: Vec::new(),
        }
    }
}

/// Nothing starts on an unread primary.
fn primary_unread(passes: &mut [&mut Pass<'_>]) -> Walked {
    for pass in passes.iter_mut() {
        pass.wait_for(Cause::new(Reason::Other, "shared primary unread"));
    }
    Walked::nothing(passes.len())
}

/// Walks under `starts.lock`, which keeps a hand drive and the tick from
/// reading the same free place. Never waits for it: a busy lock starts
/// nothing. A dry run takes no lock.
fn start_under_lock(
    passes: &mut [&mut Pass<'_>],
    prepared: &[ClaimKey],
    switch: &StartSwitch,
    mode: DriveMode,
) -> Walked {
    if passes.is_empty() {
        return Walked::default();
    }
    // The walk beats too: a round over every map outlasts a beat.
    if !passes.first().is_some_and(|pass| pass.fleet.alive()) {
        return primary_unread(passes);
    }
    if mode == DriveMode::DryRun {
        return start_in_order(passes, prepared, switch);
    }
    let state_dir = switch.state_dir();
    let path = orchestrator::dir(state_dir).join("starts.lock");
    let locked = std::fs::create_dir_all(orchestrator::dir(state_dir))
        .and_then(|()| LockFile::try_acquire_private(&path));
    match locked {
        Ok(Some(_lock)) => start_in_order(passes, prepared, switch),
        Ok(None) => {
            pass::tell_drive(
                "another drive is starting tickets; nothing started; run again when it ends",
            );
            for pass in passes.iter_mut() {
                pass.wait_for(Cause::new(
                    Reason::StartsBusy,
                    "another drive is starting tickets",
                ));
            }
            Walked::nothing(passes.len())
        }
        Err(error) => {
            for pass in passes.iter_mut() {
                pass.warn(format!("could not lock {}: {error}", path.display()));
                pass.wait_for(Cause::new(
                    Reason::Other,
                    "the starts lock could not be taken",
                ));
            }
            Walked::nothing(passes.len())
        }
    }
}

/// One map in the walk.
struct MapLine {
    answer: Option<CapacityAnswer>,
    budget: Option<Budget>,
    /// The ready tickets the worktree budget admits.
    admissible: usize,
    /// Why the map starts no more tickets this walk.
    over: Option<Cause>,
    /// Why the map starts no more on the Mac; the cluster still takes its
    /// tickets.
    mac_over: Option<Cause>,
    /// The ready tickets the shared primary's rules kept from this host, and
    /// the latest of their reasons.
    kept_back: Option<(usize, Cause)>,
    /// Why each ticket the walk judged and did not start waits, in walk
    /// order; the summary groups them. Once `over` is set, only a ticket kept
    /// from this host is still added: `over` covers the others.
    judged: Vec<Cause>,
    failure: Option<CliError>,
}

impl MapLine {
    /// Ends the map's starts on the Mac at a ticket that waits for `cause`.
    fn close_mac(&mut self, cause: Cause) {
        self.judged.push(cause.clone());
        self.mac_over = Some(cause);
    }
}

/// The host as the maps' answers gave it, and the demand from outside.
struct HostView {
    host: Host,
    load: LoadGate,
    room: Room,
    /// The slugs of the maps the outside demand comes from.
    asking: Vec<String>,
}

/// Asks each map's capacity, then starts the ready tickets of them all in
/// the one order while the host has room. `prepared` are the maps this
/// drive read: their want records are not outside demand.
pub(super) fn start_in_order(
    passes: &mut [&mut Pass<'_>],
    prepared: &[ClaimKey],
    switch: &StartSwitch,
) -> Walked {
    let Some(fleet) = passes.first().map(|pass| pass.fleet) else {
        return Walked::default();
    };
    // Read once a walk: every map's tickets consume the same peer seats.
    let Some(peers) = fleet.peer_seats() else {
        return primary_unread(passes);
    };
    share_readings(passes);
    let lines = ask_maps(passes);
    let Some(mut view) = host_view(passes, &lines, prepared) else {
        for (pass, line) in passes.iter_mut().zip(&lines) {
            pass.wait_for(match line.failure {
                Some(_) => Cause::new(Reason::CapacityUnread, "a start failed"),
                None => Halt::Interrupted.cause(),
            });
        }
        return Walked {
            failures: lines.into_iter().map(|line| line.failure).collect(),
            lines: Vec::new(),
        };
    };
    let seats = lines
        .iter()
        .find_map(|line| line.answer.as_ref()?.cluster.as_ref())
        .map_or(0, |cluster| cluster.free);
    let mut ledger = Ledger::default();
    for budget in lines.iter().filter_map(|line| line.budget.as_ref()) {
        ledger.seed(budget);
    }
    let mut walk = Walk {
        lines,
        room: view.room,
        seats,
        cluster_starts: 0,
        shut: view.load.shut().is_some(),
        said: Vec::new(),
        ledger,
        shared: fleet.shared_host().is_some(),
        peers,
    };
    let halt = walk.start_tickets(passes, switch);
    view.room = walk.room;
    let left = walk.ledger.left();
    for pass in passes.iter_mut() {
        pass.note_walk_end(walk.seats, halt, &left);
    }
    let mut walked = Walked {
        failures: Vec::new(),
        lines: walk.said,
    };
    for (pass, line) in passes.iter_mut().zip(walk.lines) {
        pass.close_line(&line, &view, halt, &left);
        walked.failures.push(line.failure);
    }
    walked
}

/// Gives every pass the walk's one free-space reading of each repository: the
/// newest readable one, the passes being in prepare order. Maps of one
/// repository then judge one budget.
fn share_readings(passes: &mut [&mut Pass<'_>]) {
    let readings: BTreeMap<String, u64> = passes
        .iter()
        .filter_map(|pass| Some((pass.disk.repo_key.clone()?, pass.disk.free?)))
        .collect();
    for pass in passes.iter_mut() {
        pass.disk.walk_free.clone_from(&readings);
    }
}

/// Each map's capacity answer, the approved maps first: their answers
/// record their demand, which the standing maps' then read.
fn ask_maps(passes: &mut [&mut Pass<'_>]) -> Vec<MapLine> {
    let mut lines: Vec<MapLine> = passes.iter_mut().map(|pass| pass.open_line()).collect();
    // The seats are listed once a drive: `kubectl-ate` is not free.
    let mut listed = false;
    for asked in [Priority::Ticket, Priority::Standing] {
        let mut left: Vec<usize> = (0..passes.len())
            .filter(|&map| passes[map].priority() == asked)
            .collect();
        while !listed {
            let Some(next) = left.iter().position(|&map| passes[map].wants_a_seat()) else {
                break;
            };
            let map = left.remove(next);
            let (pass, line) = (&passes[map], &mut lines[map]);
            if (pass.interrupted)() {
                line.over = Some(Halt::Interrupted.cause());
                continue;
            }
            let answer = pass.ask_capacity(line.admissible, AskSeats::List);
            listed = answer.is_ok();
            line.land(answer);
        }
        let maps: Vec<(usize, usize)> = left
            .iter()
            .map(|&map| (map, lines[map].admissible))
            .collect();
        for (map, answer) in ask_together(passes, &maps) {
            lines[map].land(answer);
        }
    }
    lines
}

/// What each of `maps` answers, asked at once and none of them for the seats.
/// `maps` holds each one's place and what it could admit; a map unasked at a
/// signal answers that it was cut.
fn ask_together(
    passes: &[&mut Pass<'_>],
    maps: &[(usize, usize)],
) -> Vec<(usize, Result<CapacityAnswer, CliError>)> {
    let mut answers = Vec::new();
    let mut asked = Vec::new();
    let mut commands = Vec::new();
    for &(map, admissible) in maps {
        if (passes[map].interrupted)() {
            answers.push((map, Err(io_error(CutBySignal))));
        } else {
            asked.push(map);
            commands.push(passes[map].capacity_probe(admissible, AskSeats::Skip));
        }
    }
    // Every pass of a drive runs its commands through the same `Greenlift`.
    if let Some(&first) = asked.first() {
        let ran = passes[first].greenlift.probe_all(&commands);
        let read = commands.iter().zip(ran);
        answers.extend(
            asked
                .into_iter()
                .zip(read.map(|(args, ran)| answer_of(args, ran))),
        );
    }
    answers
}

impl MapLine {
    /// Takes the map's capacity answer, or why it has none.
    fn land(&mut self, answer: Result<CapacityAnswer, CliError>) {
        match answer {
            Ok(answer) => {
                let unread = answer
                    .cluster
                    .as_ref()
                    .and_then(|seats| seats.unread.as_ref());
                if let Some(why) = unread {
                    pass::tell_drive(&format!(
                        "cluster seats unread: {why}; eligible tickets go to the Mac"
                    ));
                }
                self.answer = Some(answer);
            }
            Err(error) if cut_by_signal(&error) => {
                self.over = Some(Halt::Interrupted.cause());
            }
            Err(error) => {
                self.failure = Some(error);
                self.over = Some(Cause::new(Reason::CapacityUnread, "a start failed"));
            }
        }
    }
}

/// The host count of one map asked with no other probe running: probes run
/// side by side can read too few free places. `None` when that ask fails.
fn host_asked_alone(passes: &[&mut Pass<'_>], lines: &[MapLine]) -> Option<Host> {
    let (pass, _) = passes
        .iter()
        .zip(lines)
        .find(|(_, line)| line.answer.is_some())?;
    if (pass.interrupted)() {
        return None;
    }
    // The caller falls back to the smallest count, so a failure loses nothing.
    pass.ask_host().ok().map(|answer| answer.host)
}

/// The host as the answers gave it; `None` when no map was answered.
fn host_view(
    passes: &mut [&mut Pass<'_>],
    lines: &[MapLine],
    prepared: &[ClaimKey],
) -> Option<HostView> {
    let answers = || lines.iter().filter_map(|line| line.answer.as_ref());
    // The standing maps were asked last, but they may sit anywhere here:
    // the smallest count is the safe reading of answers a moment apart.
    let last = answers().min_by_key(|answer| answer.host.free)?;
    let agreed = answers().all(|answer| answer.host.free == last.host.free);
    let host = (!agreed)
        .then(|| host_asked_alone(passes, lines))
        .flatten()
        .unwrap_or(last.host);
    let load = answers()
        .map(CapacityAnswer::gate)
        .find(|gate| gate.shut().is_some())
        .unwrap_or_else(|| last.gate());
    let first = passes.first_mut()?;
    if !first.dry_run {
        if let Err(error) = note_load(&first.state_dir, load) {
            first.warn(format!("could not record the load gate: {error}"));
        }
    }
    let outside = match Wants::in_state_dir(&first.state_dir).fresh_outside(prepared, now_unix()) {
        Ok(fresh) => fresh,
        Err(error) => {
            first.warn(format!("{error}; leaving no places for ticket demand"));
            Default::default()
        }
    };
    for path in &outside.unreadable {
        warn_unreadable_want(path);
    }
    Some(HostView {
        host,
        load,
        room: Room {
            free: host.free,
            launched: 0,
            outside_demand: outside.ready,
            cushion: capacity::cushion(&outside.slugs, host.slot_cap()),
        },
        asking: outside.slugs,
    })
}

/// Appends `load_shut` once per episode, and `load_open` when a later pass
/// reads the gate open. A gate that could not be read changes nothing. The
/// event goes before the marker, so a crash between them repeats one event
/// and loses none.
fn note_load(state_dir: &Path, load: LoadGate) -> std::io::Result<()> {
    let marker = orchestrator::dir(state_dir).join("load_shut");
    let at = orchestrator::now_rfc3339();
    match load {
        LoadGate::Shut(shut) => {
            if marker.exists() {
                return Ok(());
            }
            let event =
                json!({"at": at, "kind": "load_shut", "load": shut.load, "limit": shut.limit});
            orchestrator::append_json(state_dir, &event)?;
            std::fs::write(&marker, format!("{at}\n"))
        }
        LoadGate::Open => {
            if !marker.exists() {
                return Ok(());
            }
            orchestrator::append_json(state_dir, &json!({"at": at, "kind": "load_open"}))?;
            std::fs::remove_file(&marker)
        }
        LoadGate::Unknown => Ok(()),
    }
}

/// The walk under way: each map's line, the room left, and what was said.
struct Walk {
    lines: Vec<MapLine>,
    /// The Mac's room.
    room: Room,
    /// The cluster's free seats.
    seats: u32,
    cluster_starts: u32,
    /// The load gate is shut: nothing starts on the Mac.
    shut: bool,
    /// The start lines, each with its map's place.
    said: Vec<(usize, String)>,
    /// The repositories' budgets, shared by every map.
    ledger: Ledger,
    /// The command runs under a shared primary.
    shared: bool,
    /// The fresh peers' seats, consumed as tickets are left to them.
    peers: PeerSeats,
}

/// By claim key, each repository's budget over the walk, for a map's own
/// tickets and for those of another repository's map alike.
#[derive(Default)]
struct Ledger(BTreeMap<String, Taken>);

/// One repository's budget over the walk.
struct Taken {
    /// The starts the walk may make: what the budget allowed when first read,
    /// lowered to `started` by a refusal.
    limit: usize,
    /// The walk's starts on the Mac charged to it.
    started: usize,
}

impl Ledger {
    fn seed(&mut self, budget: &Budget) -> &mut Taken {
        self.0.entry(budget.repo_key.clone()).or_insert(Taken {
            limit: budget.allowed,
            started: 0,
        })
    }

    /// Whether the repository of `now`, its budget as just read, takes one
    /// more start. A refusal is final for the walk: a session that ends
    /// between two tickets must not let a lower one start after a higher one
    /// was refused.
    fn admits(&mut self, now: &Budget) -> bool {
        let taken = self.seed(now);
        let admits = taken.started < taken.limit && now.allowed > 0;
        if !admits {
            taken.limit = taken.started;
        }
        admits
    }

    fn start(&mut self, repo_key: &str) {
        if let Some(taken) = self.0.get_mut(repo_key) {
            taken.started += 1;
        }
    }

    /// What each repository has left for this walk.
    fn left(&self) -> BTreeMap<String, usize> {
        self.0
            .iter()
            .map(|(key, taken)| (key.clone(), taken.limit.saturating_sub(taken.started)))
            .collect()
    }
}

impl Walk {
    fn mac_full(&self) -> bool {
        self.shut || self.room.left() == 0
    }

    /// Starts the list's tickets while there is a seat or room; what halted
    /// it.
    fn start_tickets(
        &mut self,
        passes: &mut [&mut Pass<'_>],
        switch: &StartSwitch,
    ) -> Option<Halt> {
        for one in candidates(passes, &self.lines) {
            // Under a shared primary every ticket is judged: a full host still
            // leaves tickets to its peers.
            if !self.shared && self.seats == 0 && self.mac_full() {
                break;
            }
            let pass = &mut *passes[one.map];
            if (pass.interrupted)() {
                return Some(Halt::Interrupted);
            }
            if let Some(stop) = switch.stopped() {
                let by = StoppedBy::of(&stop);
                if by == StoppedBy::Unread {
                    pass.fleet.mark_unread(&stop.reason);
                }
                return Some(Halt::Stopped(by));
            }
            self.start(pass, &one);
        }
        None
    }

    /// Starts `one` where it goes, unless its map is over or the Mac has no
    /// room for a ticket that must go there.
    fn start(&mut self, pass: &mut Pass<'_>, one: &Candidate) {
        let place = match pass.turn_of(&one.id, self.seats, &mut self.peers) {
            Turn::Start(place) => place,
            Turn::Waits(cause) => {
                self.keep_back(one.map, cause);
                return;
            }
        };
        if self.lines[one.map].over.is_some() {
            return;
        }
        let mut charged = Vec::new();
        if place == StartPlace::Mac {
            if pass.api_holds() {
                self.lines[one.map].close_mac(Cause::new(Reason::Other, "api unreachable"));
                return;
            }
            if self.mac_full() || !self.room.admits(one) {
                return;
            }
            match pass.charged(&one.id) {
                Charge::Own => {
                    let line = &mut self.lines[one.map];
                    if let Some(over) = &line.mac_over {
                        line.judged.push(over.clone());
                        return;
                    }
                    // Read again: a start outside the walk counts too.
                    let budget = pass.worktree_budget().or_else(|| line.budget.clone());
                    if budget.is_some_and(|budget| !self.ledger.admits(&budget)) {
                        line.close_mac(Cause::new(
                            Reason::WorktreeBudget,
                            "worktree budget full; see greenlift programme reap --all --dry-run",
                        ));
                        return;
                    }
                    charged.extend(pass.disk.repo_key.clone());
                }
                Charge::Elsewhere(named) => {
                    if let Some(full) = self.full_of(pass, &named) {
                        self.hold_for(pass, one, &full);
                        return;
                    }
                    charged.extend(named.into_iter().map(|one| one.repo_key));
                }
            }
        }
        let before = pass.report.lines.len();
        let order = self
            .room
            .launched
            .saturating_add(self.cluster_starts)
            .saturating_add(1);
        let started = pass.start_candidate(one, &self.room, place, order);
        if matches!(started, Ok(Start::Launched | Start::Unconfirmed)) {
            for repo_key in &charged {
                self.ledger.start(repo_key);
            }
        }
        match started {
            Ok(Start::Launched) => self.take(place),
            // It took no place: the next ticket gets its turn.
            Ok(Start::Skipped | Start::Unstarted) => {
                let cause = if (pass.interrupted)() {
                    Halt::Interrupted.cause()
                } else {
                    Cause::new(Reason::Other, NOT_STARTED)
                };
                self.lines[one.map].judged.push(cause);
            }
            Ok(Start::Failed) if pass.restarts_unstarted(&one.id) => {
                self.restart_failed(one.map);
            }
            Ok(Start::Failed) => self.close_after_failed_launch(one.map),
            Ok(Start::Unconfirmed) => {
                self.take(place);
                self.lines[one.map].over = Some(Cause::new(
                    Reason::MapFailed,
                    "a launch is unconfirmed; see the lines above",
                ));
            }
            Err(error) => {
                let line = &mut self.lines[one.map];
                line.failure = Some(error);
                line.over = Some(Cause::new(Reason::MapFailed, "a start failed"));
            }
        }
        let new = pass.report.walked(before);
        self.said
            .extend(new.into_iter().map(|text| (one.map, text)));
    }

    /// What failed one launch fails its siblings': its map starts no more, and
    /// the other maps go on.
    fn close_after_failed_launch(&mut self, map: usize) {
        self.lines[map].over = Some(Cause::new(Reason::MapFailed, LAUNCH_FAILED));
    }

    /// A restart of a start that never ran is tried every pass, and ranks
    /// first, so its failure closes nothing: a ticket that always fails would
    /// hold its siblings back for good.
    fn restart_failed(&mut self, map: usize) {
        self.lines[map]
            .judged
            .push(Cause::new(Reason::Other, LAUNCH_FAILED));
    }

    /// The first of `named` with no worktree left for this walk.
    fn full_of(&mut self, pass: &mut Pass<'_>, named: &[Named]) -> Option<String> {
        named.iter().find_map(|one| {
            let budget = pass.budget_of(&one.name)?;
            (!self.ledger.admits(&budget)).then(|| one.name.clone())
        })
    }

    /// Keeps one ticket back for the budget of `full`. The summary counts
    /// such tickets together, so each one gets a line that names it.
    fn hold_for(&mut self, pass: &mut Pass<'_>, one: &Candidate, full: &str) {
        let text = format!("worktree budget ({full} allows 0)");
        self.keep_back(one.map, Cause::new(Reason::WorktreeBudget, &text));
        let before = pass.report.lines.len();
        pass.report.say(format!(
            "skipped {}: {text}; see greenlift programme reap --all --dry-run",
            one.id
        ));
        let new = pass.report.walked(before);
        self.said
            .extend(new.into_iter().map(|line| (one.map, line)));
    }

    /// Counts one more ready ticket of the map kept from this host.
    fn keep_back(&mut self, map: usize, cause: Cause) {
        self.lines[map].judged.push(cause.clone());
        let kept = &mut self.lines[map].kept_back;
        let count = kept.as_ref().map_or(0, |(count, _)| *count);
        *kept = Some((count.saturating_add(1), cause));
    }

    fn take(&mut self, place: StartPlace) {
        match place {
            StartPlace::Cluster => {
                self.seats = self.seats.saturating_sub(1);
                self.cluster_starts += 1;
            }
            StartPlace::Mac => self.room.launched += 1,
        }
    }
}

/// The ready tickets of every answered map, in the host's order.
fn candidates(passes: &[&mut Pass<'_>], lines: &[MapLine]) -> Vec<Candidate> {
    let mut found: Vec<Candidate> = passes
        .iter()
        .zip(lines)
        .enumerate()
        .filter(|(_, (_, line))| line.answer.is_some())
        .flat_map(|(map, (pass, _))| pass.ready.iter().map(move |id| pass.candidate(map, id)))
        .collect();
    start_order::sort(&mut found);
    found
}

fn places(count: u32) -> String {
    format!("{count} {}", if count == 1 { "place" } else { "places" })
}

impl HostView {
    /// Why a map's ready ticket was not started, when neither its own map
    /// nor a halt says so.
    fn reason(&self, priority: Priority) -> Cause {
        if let Some(shut) = self.load.shut() {
            return Cause::new(Reason::LoadHigh, &capacity::load_shut_reason(shut));
        }
        if self.room.left() == 0 {
            let sessions = self.host.sessions.saturating_add(self.room.launched);
            return Cause::new(
                Reason::HostFull,
                &capacity::host_full_reason(sessions, self.host.cap),
            );
        }
        if priority == Priority::Standing && self.room.left() <= self.room.reserved() {
            return Cause::new(
                Reason::Other,
                &format!(
                    "{} left for ticket demand ({})",
                    places(self.room.reserved()),
                    self.asking.join(", ")
                ),
            );
        }
        Cause::new(Reason::Other, NOT_STARTED)
    }
}

impl Pass<'_> {
    pub(super) fn priority(&self) -> Priority {
        match self.status {
            Some(MapStatus::Standing) => Priority::Standing,
            Some(
                MapStatus::Proposed | MapStatus::Approved | MapStatus::Abandoned | MapStatus::Done,
            )
            | None => Priority::Ticket,
        }
    }

    fn open_line(&mut self) -> MapLine {
        let budget = self.worktree_budget();
        // A map the budget holds back publishes only the demand it can run,
        // so standing maps do not yield places to it (ADR-0021).
        let admissible = self.admissible(budget.as_ref(), &BTreeMap::new());
        MapLine {
            answer: None,
            budget,
            admissible,
            over: None,
            mac_over: None,
            kept_back: None,
            judged: Vec::new(),
            failure: None,
        }
    }

    /// The ready tickets the worktree budgets admit: the map's own up to what
    /// its budget allows, and those charged elsewhere while every repository
    /// they name has room left, each counted against it. `taken` is what the
    /// walk left of each repository it counted. A ticket this pass started is
    /// no longer admitted.
    fn admissible(&mut self, budget: Option<&Budget>, taken: &BTreeMap<String, usize>) -> usize {
        let capped = |budget: &Budget| {
            taken
                .get(&budget.repo_key)
                .map_or(budget.allowed, |left| budget.allowed.min(*left))
        };
        let (mut own, mut elsewhere) = (0, 0);
        // The room left per named repository key; `None` when its budget is off.
        let mut left: BTreeMap<String, Option<usize>> = BTreeMap::new();
        for id in self.ready.clone() {
            if self.report.starts.iter().any(|start| start.id == id) {
                continue;
            }
            match self.charged(&id) {
                Charge::Own => own += 1,
                Charge::Elsewhere(named) => {
                    for one in &named {
                        if !left.contains_key(&one.repo_key) {
                            let room = self.budget_of(&one.name).map(|budget| capped(&budget));
                            left.insert(one.repo_key.clone(), room);
                        }
                    }
                    let room = named
                        .iter()
                        .all(|one| left[&one.repo_key].is_none_or(|room| room > 0));
                    if room {
                        elsewhere += 1;
                        for one in &named {
                            if let Some(Some(room)) = left.get_mut(&one.repo_key) {
                                *room = room.saturating_sub(1);
                            }
                        }
                    }
                }
            }
        }
        budget.map_or(own, |budget| capped(budget).min(own)) + elsewhere
    }

    /// A cluster start of the ticket failed today, as this node or its row
    /// on the shared primary remembers it.
    pub(super) fn failed_today(&self, id: &str) -> bool {
        self.events.cluster.failed.get(id) == Some(&self.budget.day) || self.row_failed_today(id)
    }

    /// The ticket as the place rule reads it.
    pub(super) fn placed<'b>(&'b self, id: &str) -> Option<place::Candidate<'b, ClusterLauncher>> {
        let ticket = self.cluster.tickets.get(id)?;
        Some(place::Candidate {
            place: ticket.place,
            map_repo: &self.repo,
            repos: ticket.repos.as_deref(),
            launchers: &self.cluster.launchers,
        })
    }

    /// Where a start of the ticket would go. Under a shared primary each host
    /// starts on its own seats only (ADR-0122).
    pub(super) fn place_of_start(&self, id: &str, free_seats: u32) -> StartPlace {
        match self.fleet.shared_host() {
            Some(HostKind::Mac) => StartPlace::Mac,
            Some(HostKind::Cluster) => StartPlace::Cluster,
            None => self.placed(id).map_or(StartPlace::Mac, |ticket| {
                ticket.place_of_start(self.failed_today(id), free_seats)
            }),
        }
    }

    /// Whether a ready ticket would take a cluster seat.
    fn wants_a_seat(&self) -> bool {
        // A Mac under a shared primary takes no cluster seat.
        if self.fleet.shared_host() == Some(HostKind::Mac) {
            return false;
        }
        self.ready.iter().any(|id| {
            !self.failed_today(id) && self.placed(id).is_some_and(|ticket| ticket.eligible())
        })
    }

    fn candidate(&self, map: usize, id: &str) -> Candidate {
        let repairs_red_main = self
            .main_red
            .as_ref()
            .and_then(|guard| guard.tickets.get(id))
            .is_some_and(|ticket| ticket.repairs_main)
            && self.main_red_state(Some(id)) == main_red::RedState::Red;
        let facts = ReadyFacts {
            map: self.priority(),
            interrupted: self.ranks.interrupted.contains(id),
            resumed: self.ranks.resumed.contains(id),
            bumped_at_ms: self.ranks.bumped.get(id).copied(),
            factory: self.ranks.factory.contains(id) || repairs_red_main,
            due: self.dues.of_ticket(id),
        };
        Candidate {
            map,
            id: id.to_string(),
            priority: facts.map,
            tier: facts.tier(),
            interrupted: facts.interrupted,
            due: facts.due,
            ready_since: self.ranks.ready_since.get(id).copied().unwrap_or(self.now),
        }
    }

    /// Says what the walk left of this map: the budget's episode, the
    /// capacity line, the demand still waiting and why its tickets wait.
    fn close_line(
        &mut self,
        line: &MapLine,
        view: &HostView,
        halt: Option<Halt>,
        left: &BTreeMap<String, usize>,
    ) {
        if let Some(answer) = &line.answer {
            self.note_budget(line.budget.as_ref(), view.host.free);
            if !self.dry_run {
                self.log_capacity(
                    answer,
                    view.load.shut(),
                    line.budget.as_ref().map(|b| b.allowed),
                );
            }
        }
        if self.launched > 0 && self.priority() == Priority::Ticket {
            // What is still unclaimed stops counting the launched as demand.
            let started_here = self.launched.saturating_sub(self.cluster.launched);
            let on_the_mac = line.admissible.saturating_sub(started_here);
            let unstarted = self.ready.len().saturating_sub(self.launched);
            // A sibling map may have used the rest of the budget.
            let still = self.admissible(line.budget.as_ref(), left);
            self.record_demand(on_the_mac.min(unstarted).min(still));
        } else if line.answer.is_some() && !self.dry_run && self.priority() == Priority::Ticket {
            // The demand it published may be more than the walk left room for.
            let still = self.admissible(line.budget.as_ref(), left);
            if still < line.admissible {
                self.record_demand(still);
            }
        }
        let cause = match (line.over.as_ref().or(line.mac_over.as_ref()), halt) {
            (Some(own), _) => own.clone(),
            (None, Some(halt)) => halt.cause(),
            (None, None) => self.kept_cause(line, view),
        };
        self.wait_after(&line.judged, cause);
    }

    /// Why the map's tickets wait when neither it nor a halt says so: what
    /// kept them from this host, when that covers every one of them.
    fn kept_cause(&self, line: &MapLine, view: &HostView) -> Cause {
        let started = self.report.launched.max(self.launched);
        let unstarted = self.ready.len().saturating_sub(started);
        match &line.kept_back {
            Some((count, cause)) if *count >= unstarted => cause.clone(),
            Some(_) | None => view.reason(self.priority()),
        }
    }

    /// The failure the map ends with; one after it is said, never dropped.
    fn first_failure(
        &mut self,
        start: Option<CliError>,
        finish: Option<CliError>,
    ) -> Option<CliError> {
        match (start, finish) {
            (Some(start), Some(finish)) => {
                self.warn(finish.to_string());
                Some(start)
            }
            (start, finish) => start.or(finish),
        }
    }

    /// Notes why the ready tickets not started wait, for the summary.
    pub(super) fn wait_for(&mut self, cause: Cause) {
        self.wait_after(&[], cause);
    }

    /// Notes why each ticket the walk judged waits, then the rest for
    /// `cause`, which is also the map's one cause.
    fn wait_after(&mut self, judged: &[Cause], cause: Cause) {
        // `report` alone counts a dry run's starts, `self` alone an
        // unconfirmed one.
        let started = self.report.launched.max(self.launched);
        let left = self.ready.len().saturating_sub(started);
        let unjudged = left.saturating_sub(judged.len());
        let waits = judged
            .iter()
            .map(|one| (one.said.as_str(), 1))
            .chain((unjudged > 0).then_some((cause.said.as_str(), unjudged)));
        self.report.waiting = (left > 0).then(|| Waiting::grouped(waits));
        self.report.observed.map = Some(cause);
    }
}

#[cfg(test)]
mod tests {
    use super::super::eligible::io_error;
    use super::super::tests::{capacity_answer, local_fleet};
    use super::super::{
        Dues, Greenlift, PassBudget, PassCluster, PassDisk, Ran, Ranks, TicketPlace,
    };
    use super::*;
    use greenlift_core::test_support::{short_temp_dir, TempDir};
    use greenlift_programme::programme::bumps::{Bumps, TicketRef};
    use greenlift_programme::programme::drive::Store;
    use greenlift_programme::programme::gitgate::Gate;
    use greenlift_programme::programme::launch::record;
    use greenlift_programme::programme::worktree_budget::{self, MeasureSource, NewMeasure};
    use std::cell::{Cell, RefCell};
    use std::collections::{BTreeMap, BTreeSet};

    /// A capacity probe: the map, its place in a `probe_all` (`None` when made
    /// alone) and its command.
    type Probe = (String, Option<usize>, Vec<String>);

    /// The host every map asks, and what its commands did.
    struct FakeHost {
        answer: RefCell<String>,
        /// The ticket whose claim is refused.
        refused: Option<&'static str>,
        /// The command that reaches its wall, and its ticket.
        hung: Option<(&'static str, &'static str)>,
        /// Whether the claims moved to a session, so no pass releases them.
        moved: bool,
        /// The ticket whose launch fails.
        broken: Option<&'static str>,
        /// Run after each claim, to interrupt the start.
        after_claim: Box<dyn Fn()>,
        /// Run after each launch, to stop or interrupt the walk.
        after_launch: Box<dyn Fn()>,
        launched: RefCell<Vec<String>>,
        released: RefCell<Vec<String>>,
        demand: RefCell<Vec<Vec<String>>>,
        /// The map whose capacity probe a signal cuts.
        cut: Option<&'static str>,
        /// The launches that passed `--cluster`.
        in_cluster: RefCell<Vec<String>>,
        /// The ticket whose cluster launcher cannot be spawned.
        unspawnable: Option<&'static str>,
        /// The capacity probes, in the order made.
        probes: RefCell<Vec<Probe>>,
        /// What a map's probes answer in place of `answer`, one after another;
        /// the last one stays.
        answers: RefCell<BTreeMap<&'static str, Vec<String>>>,
    }

    impl FakeHost {
        fn new(answer: String) -> Self {
            Self {
                answer: RefCell::new(answer),
                refused: None,
                hung: None,
                moved: false,
                broken: None,
                after_claim: Box::new(|| {}),
                after_launch: Box::new(|| {}),
                launched: RefCell::new(Vec::new()),
                released: RefCell::new(Vec::new()),
                demand: RefCell::new(Vec::new()),
                cut: None,
                in_cluster: RefCell::new(Vec::new()),
                unspawnable: None,
                probes: RefCell::new(Vec::new()),
                answers: RefCell::new(BTreeMap::new()),
            }
        }
    }

    impl FakeHost {
        fn probed(&self, args: &[String], place: Option<usize>) -> std::io::Result<Ran> {
            let slug = args[3].clone();
            self.probes
                .borrow_mut()
                .push((slug.clone(), place, args.to_vec()));
            let mut ran = self.run_within(args, std::time::Duration::MAX)?;
            if let Some(answers) = self.answers.borrow_mut().get_mut(slug.as_str()) {
                ran.stdout = if answers.len() > 1 {
                    answers.remove(0)
                } else {
                    answers[0].clone()
                };
            }
            Ok(ran)
        }

        /// The maps probed and each one's place in its `probe_all`.
        fn order(&self) -> Vec<(String, Option<usize>)> {
            let probes = self.probes.borrow();
            probes
                .iter()
                .map(|(slug, place, _)| (slug.clone(), *place))
                .collect()
        }
    }

    impl Greenlift for FakeHost {
        fn probe(&self, args: &[String]) -> std::io::Result<Ran> {
            self.probed(args, None)
        }

        fn probe_all(&self, commands: &[Vec<String>]) -> Vec<std::io::Result<Ran>> {
            commands
                .iter()
                .enumerate()
                .map(|(place, args)| self.probed(args, Some(place)))
                .collect()
        }

        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            let mut code = 0;
            let mut stdout = String::new();
            match args[1].as_str() {
                "capacity" => {
                    self.demand.borrow_mut().push(args.to_vec());
                    stdout = self.answer.borrow().clone();
                }
                "claim" => {
                    code = i32::from(self.refused == Some(args[3].as_str()));
                    (self.after_claim)();
                }
                "launch" => {
                    self.launched.borrow_mut().push(args[3].clone());
                    code = i32::from(self.broken == Some(args[3].as_str()));
                    if args.iter().any(|arg| arg == "--cluster") {
                        self.in_cluster.borrow_mut().push(args[3].clone());
                        if self.unspawnable == Some(args[3].as_str()) {
                            code = 75;
                        }
                    }
                    (self.after_launch)();
                }
                "release" if self.moved => code = 1,
                "release" => self.released.borrow_mut().push(args[3].clone()),
                _ => {}
            }
            Ok(Ran {
                code,
                stdout,
                stderr: String::new(),
            })
        }

        fn run_within(&self, args: &[String], _wall: std::time::Duration) -> std::io::Result<Ran> {
            if args[1] == "capacity" && self.cut == Some(args[3].as_str()) {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            if self.hung == Some((args[1].as_str(), args[3].as_str())) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "timed out after 300 s",
                ));
            }
            self.run(args)
        }
    }

    /// A map of the walk: its status and its ready tickets.
    struct Map {
        slug: &'static str,
        status: MapStatus,
        ready: &'static [&'static str],
        ranks: Ranks,
        running: &'static [&'static str],
        /// Its ready tickets are eligible for the cluster.
        eligible: bool,
        /// Its repository's claim key and the free space it read.
        disk: Option<(&'static str, u64)>,
        /// The repositories its ready tickets name.
        names: &'static [&'static str],
        /// The tickets whose row records a start that never ran.
        unstarted: &'static [&'static str],
    }

    fn map(slug: &'static str, status: MapStatus, ready: &'static [&'static str]) -> Map {
        Map {
            slug,
            status,
            ready,
            ranks: Ranks::default(),
            running: &[],
            eligible: false,
            disk: None,
            names: &[],
            unstarted: &[],
        }
    }

    fn eligible(slug: &'static str, ready: &'static [&'static str]) -> Map {
        Map {
            eligible: true,
            ..map(slug, MapStatus::Approved, ready)
        }
    }

    fn cluster_of(map: &Map) -> PassCluster {
        let launcher = ClusterLauncher {
            launcher: PathBuf::from("/launch.sh"),
            resume: None,
            fork: "bot/alpha".to_string(),
        };
        PassCluster {
            launchers: map
                .eligible
                .then(|| ("alpha".to_string(), launcher))
                .into_iter()
                .collect(),
            tickets: map
                .ready
                .iter()
                .map(|id| {
                    let repos = (!map.names.is_empty())
                        .then(|| map.names.iter().map(|name| name.to_string()).collect());
                    (id.to_string(), TicketPlace { place: None, repos })
                })
                .collect(),
            ..PassCluster::default()
        }
    }

    fn ids(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    /// What one walk over `maps` left.
    struct Seen {
        reports: Vec<Report>,
        walked: Walked,
    }

    impl Seen {
        fn waiting(&self) -> Vec<String> {
            self.reports.iter().map(Report::summary).collect()
        }
    }

    struct Scene<'a> {
        state: &'a Path,
        host: &'a FakeHost,
        interrupted: &'a dyn Fn() -> bool,
        mode: DriveMode,
    }

    impl Scene<'_> {
        fn walk(&self, maps: Vec<Map>) -> Seen {
            let gate = Gate::new(1);
            let mut reports: Vec<Report> = maps.iter().map(|_| Report::default()).collect();
            let mut passes: Vec<Pass<'_>> = maps
                .into_iter()
                .zip(&mut reports)
                .map(|(map, report)| self.pass(&gate, map, report))
                .collect();
            let mut borrowed: Vec<&mut Pass<'_>> = passes.iter_mut().collect();
            let switch = StartSwitch::local(self.state);
            let walked = start_under_lock(&mut borrowed, &[], &switch, self.mode);
            drop(passes);
            Seen { reports, walked }
        }

        fn pass<'p>(&'p self, gate: &'p Gate, map: Map, report: &'p mut Report) -> Pass<'p> {
            let cluster = cluster_of(&map);
            Pass {
                gate,
                repo: "alpha".to_string(),
                slug: map.slug,
                dry_run: self.mode == DriveMode::DryRun,
                greenlift: self.host,
                reads: Box::new(crate::cli::programme::drive::read::tests::Answered(
                    self.host,
                )),
                interrupted: self.interrupted,
                state_dir: self.state.to_path_buf(),
                own_dir: self.state.join(map.slug),
                store_path: self.state.join(map.slug).join("events.json"),
                events: Store::default(),
                pass_session: "pass".to_string(),
                dir_arg: map.slug.to_string(),
                now: 1000,
                open: ids(map.ready),
                titles: BTreeMap::new(),
                dues: Dues::default(),
                closed: BTreeSet::new(),
                status: Some(map.status),
                anchored: false,
                running: ids(map.running),
                evented: BTreeSet::new(),
                listed: BTreeSet::new(),
                parked: Vec::new(),
                pending: Vec::new(),
                places: super::super::tests::open_places(),
                reserved: Default::default(),
                ready: map.ready.iter().map(|id| id.to_string()).collect(),
                ranks: map.ranks,
                unlaunched: BTreeSet::new(),
                awaiting: std::collections::BTreeMap::new(),
                held_on: Default::default(),
                over: Vec::new(),
                done: BTreeSet::new(),
                launched: 0,
                disk_low: None,
                disk: PassDisk {
                    repo_key: map.disk.map(|(key, _)| key.to_string()),
                    free: map.disk.map(|(_, free)| free),
                    floor: 20 * GIB,
                    // The checkout `shared` is the repository `k`.
                    keys: [("shared".to_string(), Some("k".to_string()))].into(),
                    ..PassDisk::default()
                },
                ended: Vec::new(),
                budget: PassBudget::default(),
                main_red: None,
                cluster,
                api: Default::default(),
                fleet: local_fleet(),
                fleet_rows: super::super::fleet::PassRows::unstarted(map.unstarted),
                report,
            }
        }
    }

    fn live<'a>(state: &'a Path, host: &'a FakeHost) -> Scene<'a> {
        Scene {
            state,
            host,
            interrupted: &|| false,
            mode: DriveMode::Live,
        }
    }

    fn state(tag: &str) -> TempDir {
        short_temp_dir(&format!("queue-{tag}"))
    }

    fn events(state: &Path) -> Vec<serde_json::Value> {
        std::fs::read_to_string(orchestrator::events_path(state))
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).expect("json"))
            .collect()
    }

    fn answer_with(free: u32, host_free: u32, seats: Option<u32>) -> String {
        let mut answer: serde_json::Value =
            serde_json::from_str(&capacity_answer(free)).expect("json");
        answer["host"]["free"] = json!(host_free);
        if let Some(seats) = seats {
            answer["cluster"] = json!({"free": seats});
        }
        answer.to_string()
    }

    /// Asks the maps' capacity alone: their lines, and the host's free places
    /// as the walk would use them.
    fn asked(
        host: &FakeHost,
        interrupted: &dyn Fn() -> bool,
        maps: Vec<Map>,
    ) -> (Vec<MapLine>, Option<u32>) {
        let state = state("asked");
        let scene = Scene {
            state: &state,
            host,
            interrupted,
            mode: DriveMode::Live,
        };
        let gate = Gate::new(1);
        let mut reports: Vec<Report> = maps.iter().map(|_| Report::default()).collect();
        let mut passes: Vec<Pass<'_>> = maps
            .into_iter()
            .zip(&mut reports)
            .map(|(map, report)| scene.pass(&gate, map, report))
            .collect();
        let mut borrowed: Vec<&mut Pass<'_>> = passes.iter_mut().collect();
        let lines = ask_maps(&mut borrowed);
        let free = host_view(&mut borrowed, &lines, &[]).map(|view| view.host.free);
        (lines, free)
    }

    fn four_maps() -> Vec<Map> {
        vec![
            map("upkeep", MapStatus::Standing, &["s1"]),
            eligible("a", &["a1"]),
            map("b", MapStatus::Approved, &["b1"]),
            eligible("c", &["c1"]),
        ]
    }

    #[test]
    fn ticket_maps_are_answered_first_and_the_seats_listed_once() {
        for seats in [Some(3), None] {
            let host = FakeHost::new(answer_with(5, 5, None));
            host.answers
                .borrow_mut()
                .insert("a", vec![answer_with(5, 5, seats)]);
            host.answers
                .borrow_mut()
                .insert("b", vec![answer_with(2, 5, None)]);
            let (lines, free) = asked(&host, &|| false, four_maps());
            let expected = [
                ("a", None),
                ("b", Some(0)),
                ("c", Some(1)),
                ("upkeep", Some(0)),
            ];
            assert_eq!(
                host.order(),
                expected.map(|(slug, place)| (slug.to_string(), place))
            );
            let listed: Vec<String> = host
                .probes
                .borrow()
                .iter()
                .filter(|(_, _, args)| !args.iter().any(|arg| arg == "--no-cluster"))
                .map(|(slug, _, _)| slug.clone())
                .collect();
            assert_eq!(listed, ["a"]);
            let maps_free: Vec<Option<u32>> = lines
                .iter()
                .map(|line| line.answer.as_ref().map(|answer| answer.free))
                .collect();
            assert_eq!(maps_free, [Some(5), Some(5), Some(2), Some(5)]);
            assert_eq!(free, Some(5), "they agree: no further ask");
        }
    }

    #[test]
    fn answers_that_disagree_on_the_host_are_settled_by_one_ask_alone() {
        let host = FakeHost::new(answer_with(5, 4, None));
        host.answers.borrow_mut().insert(
            "upkeep",
            vec![answer_with(5, 4, None), answer_with(5, 3, None)],
        );
        host.answers
            .borrow_mut()
            .insert("b", vec![answer_with(5, 1, None)]);
        let (_, free) = asked(&host, &|| false, four_maps());
        assert_eq!(free, Some(3));
        let probes = host.probes.borrow();
        assert_eq!(probes.len(), 5);
        let (slug, place, args) = &probes[4];
        assert_eq!((slug.as_str(), *place), ("upkeep", None));
        assert!(args.iter().any(|arg| arg == "--no-cluster"), "{args:?}");
        assert!(!args.iter().any(|arg| arg == "--ready"), "{args:?}");
    }

    #[test]
    fn a_map_unasked_at_a_signal_reads_as_interrupted() {
        let host = FakeHost::new(capacity_answer(5));
        let signalled = || !host.probes.borrow().is_empty();
        let (lines, free) = asked(&host, &signalled, four_maps());
        assert_eq!(host.order(), [("a".to_string(), None)]);
        assert_eq!(free, Some(5));
        for (place, line) in lines.iter().enumerate().filter(|(place, _)| *place != 1) {
            assert!(line.answer.is_none() && line.failure.is_none(), "{place}");
            let said = line.over.as_ref().map(|cause| cause.said.clone());
            assert_eq!(said, Some(Halt::Interrupted.cause().said), "{place}");
        }
    }

    /// A map of every tier but the approved one, and an approved map.
    fn every_tier() -> Vec<Map> {
        let ranks = Ranks {
            resumed: ids(&["salvage"]),
            bumped: [("bumped".to_string(), 7)].into(),
            factory: ids(&["factory"]),
            ready_since: BTreeMap::new(),
            interrupted: BTreeSet::new(),
            restarting: BTreeSet::new(),
            spent: BTreeSet::new(),
        };
        vec![
            Map {
                ranks,
                running: &["r1", "r2"],
                ..map(
                    "upkeep",
                    MapStatus::Standing,
                    &["plain", "factory", "bumped", "salvage"],
                )
            },
            map("tickets", MapStatus::Approved, &["approved"]),
        ]
    }

    #[test]
    fn the_free_places_go_to_the_tiers_in_order_across_the_maps() {
        let state = state("tiers");
        let host = FakeHost::new(capacity_answer(5));
        let seen = live(&state, &host).walk(every_tier());
        assert_eq!(
            *host.launched.borrow(),
            ["salvage", "bumped", "factory", "approved", "plain"]
        );
        let starts: Vec<(&str, &str, u32)> = seen.reports[0]
            .starts
            .iter()
            .map(|one| (one.id.as_str(), one.tier, one.order))
            .collect();
        assert_eq!(
            starts,
            [
                ("salvage", "salvage", 1),
                ("bumped", "bumped", 2),
                ("factory", "factory", 3),
                ("plain", "standing", 5)
            ]
        );
        assert!(seen.walked.lines.iter().any(|(map, _)| *map == 1));
    }

    #[test]
    fn a_bumped_or_factory_ticket_starts_though_its_map_already_runs_two() {
        for left in [1, 2, 3] {
            let state = state("busy-map");
            let host = FakeHost::new(capacity_answer(left));
            live(&state, &host).walk(every_tier());
            let expected = ["salvage", "bumped", "factory"];
            assert_eq!(*host.launched.borrow(), expected[..left as usize]);
        }
    }

    #[test]
    fn a_factory_ticket_goes_ahead_of_its_maps_other_tickets() {
        let state = state("sibling");
        let host = FakeHost::new(capacity_answer(1));
        let ranks = Ranks {
            factory: ids(&["t2"]),
            ..Ranks::default()
        };
        live(&state, &host).walk(vec![Map {
            ranks,
            ..map("p", MapStatus::Approved, &["t1", "t2"])
        }]);
        assert_eq!(*host.launched.borrow(), ["t2"]);
    }

    #[test]
    fn the_walks_own_approved_tickets_are_not_taken_off_a_second_time() {
        let state = state("mixed");
        let host = FakeHost::new(capacity_answer(5));
        let seen = live(&state, &host).walk(vec![
            map(
                "upkeep",
                MapStatus::Standing,
                &["s1", "s2", "s3", "s4", "s5"],
            ),
            map("tickets", MapStatus::Approved, &["a1", "a2"]),
        ]);
        assert_eq!(*host.launched.borrow(), ["a1", "a2", "s1", "s2", "s3"]);
        assert_eq!(
            seen.waiting(),
            [
                "pass: 3 launched, 0 events, 0 held; 2 ready, host full (5 of 5); see greenlift programme watch --all",
                "pass: 2 launched, 0 events, 0 held"
            ]
        );
    }

    #[test]
    fn a_standing_map_leaves_the_places_a_map_outside_the_drive_asks_for() {
        let state = state("outside");
        let outside = ClaimKey {
            repo_key: "k".to_string(),
            slug: "by-hand".to_string(),
        };
        Wants::in_state_dir(&state)
            .write(&outside, 2, now_unix())
            .expect("want record");
        let host = FakeHost::new(capacity_answer(3));
        let seen =
            live(&state, &host).walk(vec![map("upkeep", MapStatus::Standing, &["s1", "s2"])]);
        assert_eq!(*host.launched.borrow(), ["s1"]);
        assert_eq!(
            seen.waiting(),
            ["pass: 1 launched, 0 events, 0 held; 1 ready, 2 places left for ticket demand (by-hand)"]
        );
    }

    #[test]
    fn a_failed_launch_ends_its_own_maps_starts_and_no_others() {
        let state = state("failed");
        let host = FakeHost {
            broken: Some("t1"),
            ..FakeHost::new(capacity_answer(5))
        };
        let seen = live(&state, &host).walk(vec![
            map("p", MapStatus::Approved, &["t1", "t3"]),
            map("q", MapStatus::Approved, &["t2"]),
        ]);
        assert_eq!(*host.launched.borrow(), ["t1", "t2"]);
        assert_eq!(
            seen.waiting(),
            [
                "pass: 0 launched, 0 events, 0 held, 1 failed; 2 ready, a launch failed; see the lines above",
                "pass: 1 launched, 0 events, 0 held"
            ]
        );
    }

    #[test]
    fn a_parked_restart_whose_launch_fails_leaves_its_map_open() {
        let state = state("restart-failed");
        let host = FakeHost {
            broken: Some("t1"),
            ..FakeHost::new(capacity_answer(5))
        };
        let ranks = Ranks {
            resumed: ids(&["t1"]),
            ..Ranks::default()
        };
        let seen = live(&state, &host).walk(vec![Map {
            ranks,
            unstarted: &["t1"],
            ..map("p", MapStatus::Approved, &["t1", "t3"])
        }]);
        assert_eq!(*host.launched.borrow(), ["t1", "t3"]);
        assert_eq!(*host.released.borrow(), ["t1"]);
        assert_eq!(
            seen.waiting(),
            ["pass: 1 launched, 0 events, 0 held, 1 failed; 1 ready, a launch failed; see the lines above"]
        );
    }

    #[test]
    fn an_unconfirmed_launch_keeps_its_claim_and_its_place() {
        let state = state("hung");
        let host = FakeHost {
            hung: Some(("launch", "t1")),
            moved: true,
            ..FakeHost::new(capacity_answer(2))
        };
        let seen = live(&state, &host).walk(vec![
            map("p", MapStatus::Approved, &["t1", "t3"]),
            map("q", MapStatus::Approved, &["t2", "t4"]),
        ]);
        assert_eq!(*host.launched.borrow(), ["t2"], "t1 took the other place");
        assert!(host.released.borrow().is_empty());
        let said = seen.waiting();
        assert!(
            said[0].contains("; 1 ready, a launch is unconfirmed"),
            "{said:?}"
        );
        assert!(said[1].contains("host full (2 of 2)"), "{said:?}");
    }

    #[test]
    fn a_launch_cut_before_its_claim_moved_gives_the_claim_and_the_place_back() {
        let state = state("cut");
        let host = FakeHost {
            hung: Some(("launch", "t1")),
            ..FakeHost::new(capacity_answer(1))
        };
        live(&state, &host).walk(vec![
            map("p", MapStatus::Approved, &["t1"]),
            map("q", MapStatus::Approved, &["t2"]),
        ]);
        assert_eq!(*host.released.borrow(), ["t1"]);
        assert_eq!(*host.launched.borrow(), ["t2"]);
    }

    #[test]
    fn a_claim_that_reaches_its_wall_fails_its_map_and_is_released_after() {
        let state = state("claim");
        let host = FakeHost {
            hung: Some(("claim", "t1")),
            ..FakeHost::new(capacity_answer(1))
        };
        let scene = live(&state, &host);
        let gate = Gate::new(1);
        let mut report = Report::default();
        let mut pass = scene.pass(&gate, map("p", MapStatus::Approved, &["t1"]), &mut report);
        let switch = StartSwitch::local(&pass.state_dir);
        let walked = start_in_order(&mut [&mut pass], &[], &switch);
        let failure = walked.failures[0].as_ref().expect("fails").to_string();
        assert!(failure.contains("the next one tries again"), "{failure}");
        pass.release_unlaunched();
        assert_eq!(*host.released.borrow(), ["t1"]);
        assert!(host.launched.borrow().is_empty());
    }

    #[test]
    fn a_map_whose_start_and_finish_both_fail_says_both() {
        let state = state("both");
        let host = FakeHost::new(capacity_answer(1));
        let scene = live(&state, &host);
        let gate = Gate::new(1);
        let mut report = Report::default();
        let failure = scene
            .pass(&gate, map("p", MapStatus::Standing, &[]), &mut report)
            .first_failure(Some(io_error("the start")), Some(io_error("the finish")))
            .expect("fails");
        assert!(failure.to_string().contains("the start"), "{failure}");
        assert_eq!(report.lines, ["programme drive: the finish"]);
        assert_eq!(report.failures, 1);
    }

    #[test]
    fn a_refused_claim_gives_its_place_to_the_next_ticket() {
        let state = state("refused");
        let host = FakeHost {
            refused: Some("t1"),
            ..FakeHost::new(capacity_answer(1))
        };
        let seen = live(&state, &host).walk(vec![
            map("p", MapStatus::Approved, &["t1"]),
            map("q", MapStatus::Approved, &["t2"]),
        ]);
        assert_eq!(*host.launched.borrow(), ["t2"]);
        assert!(seen.walked.failures.iter().all(Option::is_none));
    }

    const SHUT: &str = r#"{"free":0,"demand":0,"cushion":0,"yielded_to":[],"host":{"cap":5,"sessions":2,"headroom":2,"free":0},"load_gate":"shut","load_shut":{"load":19.4,"limit":14}}"#;

    #[test]
    fn a_host_shut_by_load_starts_nothing_and_is_journalled_once_an_episode() {
        let state = state("shut");
        let host = FakeHost::new(SHUT.to_string());
        let walk = || live(&state, &host).walk(vec![map("p", MapStatus::Approved, &["t1"])]);
        let seen = walk();
        walk();
        assert!(host.launched.borrow().is_empty());
        assert_eq!(
            seen.waiting(),
            ["idle: 1 ready, load too high to start: load 19 >= 14"]
        );
        let journal = events(&state);
        assert_eq!(journal.len(), 1, "{journal:?}");
        assert_eq!(journal[0]["kind"], "load_shut");
        assert_eq!(journal[0]["load"], 19.4);
        assert_eq!(journal[0]["limit"], 14);
        let log = std::fs::read_to_string(state.join("p/pass.log")).expect("pass.log");
        assert_eq!(log.matches(" shut=load:19>=14").count(), 2, "{log}");
        // An unread gate ends no episode; an open one does, once.
        for (gate, kinds) in [("unknown", 1), ("open", 2), ("open", 2)] {
            *host.answer.borrow_mut() =
                capacity_answer(0).replace("\"open\"", &format!("\"{gate}\""));
            walk();
            assert_eq!(events(&state).len(), kinds, "{gate}");
        }
        assert_eq!(events(&state)[1]["kind"], "load_open");
    }

    #[test]
    fn a_dry_run_names_the_tier_and_writes_nothing() {
        let state = state("dry");
        let host = FakeHost::new(SHUT.to_string());
        let dry = Scene {
            mode: DriveMode::DryRun,
            ..live(&state, &host)
        };
        dry.walk(every_tier());
        assert!(events(&state).is_empty());
        *host.answer.borrow_mut() = capacity_answer(2);
        let seen = dry.walk(every_tier());
        let said: Vec<&str> = seen
            .walked
            .lines
            .iter()
            .map(|(_, line)| line.as_str())
            .collect();
        assert_eq!(
            said,
            [
                "would launch salvage (salvage)",
                "would launch bumped (bumped)"
            ]
        );
        assert!(host.launched.borrow().is_empty());
        let asked = host.demand.borrow();
        assert!(
            !asked.iter().flatten().any(|arg| arg == "--ready"),
            "{asked:?}"
        );
        assert_eq!(std::fs::read_dir(&*state).expect("state").count(), 0);
    }

    #[test]
    fn a_busy_starts_lock_starts_nothing_and_asks_nothing() {
        let state = state("lock");
        let dir = orchestrator::dir(&state);
        std::fs::create_dir_all(&dir).expect("dir");
        let _held = LockFile::try_acquire_private(&dir.join("starts.lock"))
            .expect("lock")
            .expect("free");
        let host = FakeHost::new(capacity_answer(5));
        let seen = live(&state, &host).walk(vec![map("p", MapStatus::Approved, &["t1"])]);
        assert!(host.demand.borrow().is_empty());
        assert_eq!(
            seen.waiting(),
            ["idle: 1 ready, another drive is starting tickets"]
        );
        assert!(seen.walked.failures.iter().all(Option::is_none));
    }

    #[test]
    fn the_stop_file_ends_the_walk_after_the_start_under_way() {
        let state = state("stop");
        let at = state.to_path_buf();
        let host = FakeHost {
            after_launch: Box::new(move || {
                let dir = orchestrator::dir(&at);
                // An unreadable stop file reads as a stop.
                std::fs::write(dir.join("stop.json"), "{").expect("stop");
            }),
            ..FakeHost::new(capacity_answer(5))
        };
        let seen = live(&state, &host).walk(vec![
            map("p", MapStatus::Approved, &["t1"]),
            map("q", MapStatus::Approved, &["t2"]),
        ]);
        assert_eq!(*host.launched.borrow(), ["t1"]);
        assert_eq!(
            seen.waiting(),
            [
                "pass: 1 launched, 0 events, 0 held",
                "idle: 1 ready, stopped: run 'greenlift orchestrator start' to lift"
            ]
        );
    }

    #[test]
    fn a_signal_ends_the_walk_and_every_map_says_what_it_left() {
        let state = state("signal");
        let raised = std::rc::Rc::new(Cell::new(false));
        let raise = raised.clone();
        let host = FakeHost {
            after_launch: Box::new(move || raise.set(true)),
            ..FakeHost::new(capacity_answer(5))
        };
        let interrupted = || raised.get();
        let scene = Scene {
            interrupted: &interrupted,
            ..live(&state, &host)
        };
        let seen = scene.walk(vec![
            map("p", MapStatus::Approved, &["t1", "t3"]),
            map("q", MapStatus::Approved, &["t2"]),
        ]);
        assert_eq!(*host.launched.borrow(), ["t1"]);
        assert_eq!(
            seen.waiting(),
            [
                "pass: 1 launched, 0 events, 0 held; 1 ready, interrupted",
                "idle: 1 ready, interrupted"
            ]
        );
    }

    #[test]
    fn a_capacity_probe_a_signal_cuts_leaves_interrupted_and_no_failure() {
        let state = state("cut");
        let host = FakeHost {
            cut: Some("p"),
            ..FakeHost::new(capacity_answer(5))
        };
        let seen = live(&state, &host).walk(vec![map("p", MapStatus::Approved, &["t1"])]);
        assert_eq!(seen.waiting(), ["idle: 1 ready, interrupted"]);
        assert!(seen.walked.failures.iter().all(Option::is_none));
        assert_eq!(seen.reports[0].failures, 0);
        // Beside a map that was answered, the cut map keeps its own reason.
        let seen = live(&state, &host).walk(vec![
            map("p", MapStatus::Approved, &["t1"]),
            map("q", MapStatus::Approved, &["t2"]),
        ]);
        assert_eq!(seen.waiting()[0], "idle: 1 ready, interrupted");
        assert!(seen.walked.failures.iter().all(Option::is_none));
    }

    #[test]
    fn a_ticket_keeps_the_time_it_became_ready_until_it_leaves() {
        let state = state("since");
        let host = FakeHost::new(capacity_answer(0));
        let scene = live(&state, &host);
        let gate = Gate::new(1);
        let read = |now, ready: &'static [&'static str]| {
            let mut report = Report::default();
            let mut pass = scene.pass(&gate, map("p", MapStatus::Approved, ready), &mut report);
            pass.now = now;
            pass.note_ready_since();
            pass.ranks.ready_since.clone()
        };
        read(10, &["t1"]);
        assert_eq!(
            read(20, &["t1", "t2"]),
            [("t1".to_string(), 10), ("t2".to_string(), 20)].into()
        );
        read(30, &["t2"]);
        assert_eq!(read(40, &["t1"]), [("t1".to_string(), 40)].into());
        std::fs::write(state.join("p/ready-since.json"), "{").expect("corrupt");
        assert_eq!(read(50, &["t1"]), [("t1".to_string(), 50)].into());
    }

    /// A capacity answer with `free` Mac places and the cluster's `seats`.
    fn seats(free: u32, seats: u32) -> String {
        with_cluster(&capacity_answer(free), &format!("{{\"free\":{seats}}}"))
    }

    fn with_cluster(answer: &str, cluster: &str) -> String {
        format!("{{\"cluster\":{cluster},{}", &answer[1..])
    }

    #[test]
    fn a_full_or_load_shut_mac_still_starts_one_ticket_in_the_free_seat() {
        let shut = with_cluster(SHUT, r#"{"free":1}"#);
        for (tag, answer, reason) in [
            ("full", seats(0, 1), "host full"),
            ("seat-shut", shut, "load too high to start"),
        ] {
            let state = state(tag);
            let host = FakeHost::new(answer);
            let seen = live(&state, &host).walk(vec![eligible("p", &["t1", "t2"])]);
            assert_eq!(*host.in_cluster.borrow(), ["t1"], "{tag}");
            assert_eq!(*host.launched.borrow(), ["t1"], "{tag}");
            let said = seen.waiting().remove(0);
            assert!(
                said.contains("1 ready, ") && said.contains(reason),
                "{said}"
            );
            assert!(seen.walked.lines[1].1.ends_with(" in the cluster"));
        }
    }

    #[test]
    fn one_mac_place_and_one_seat_start_both_tickets() {
        let state = state("both-places");
        let host = FakeHost::new(seats(1, 1));
        let seen = live(&state, &host).walk(vec![eligible("p", &["t1", "t2"])]);
        assert_eq!(*host.launched.borrow(), ["t1", "t2"]);
        assert_eq!(*host.in_cluster.borrow(), ["t1"]);
        assert_eq!(seen.waiting(), ["pass: 2 launched, 0 events, 0 held"]);
    }

    #[test]
    fn no_seat_or_unread_seats_send_eligible_tickets_to_the_mac() {
        for (tag, cluster) in [
            ("no-seat", r#"{"free":0}"#),
            ("unread", r#"{"free":0,"unread":"timed out"}"#),
        ] {
            let state = state(tag);
            let host = FakeHost::new(with_cluster(&capacity_answer(2), cluster));
            live(&state, &host).walk(vec![eligible("p", &["t1", "t2"])]);
            assert_eq!(*host.launched.borrow(), ["t1", "t2"], "{tag}");
            assert!(host.in_cluster.borrow().is_empty(), "{tag}");
        }
    }

    #[test]
    fn the_seats_are_listed_only_for_an_eligible_ticket_and_once() {
        let skipped = |host: &FakeHost| {
            host.demand
                .borrow()
                .iter()
                .filter(|args| args.contains(&"--ready".to_string()))
                .map(|args| args.contains(&"--no-cluster".to_string()))
                .collect::<Vec<_>>()
        };
        let none = state("no-eligible");
        let host = FakeHost::new(capacity_answer(0));
        live(&none, &host).walk(vec![map("p", MapStatus::Approved, &["t1"])]);
        assert_eq!(skipped(&host), [true]);
        let two = state("listed-once");
        let host = FakeHost::new(seats(0, 0));
        live(&two, &host).walk(vec![eligible("p", &["t1"]), eligible("q", &["t2"])]);
        assert_eq!(skipped(&host), [false, true]);
    }

    #[test]
    fn a_launcher_that_cannot_be_spawned_lets_the_maps_other_tickets_start() {
        let state = state("unspawnable");
        let host = FakeHost {
            unspawnable: Some("t1"),
            ..FakeHost::new(seats(2, 1))
        };
        let seen = live(&state, &host).walk(vec![eligible("p", &["t1", "t2"])]);
        assert_eq!(*host.released.borrow(), ["t1"]);
        assert_eq!(*host.in_cluster.borrow(), ["t1", "t2"]);
        assert!(seen.reports[0]
            .lines
            .iter()
            .any(|line| line.starts_with("cluster start failed t1: ")));
        assert_eq!(events(&state)[0]["kind"], "cluster_start_failed");
    }

    const GIB: u64 = 1024 * 1024 * 1024;
    /// Free space with room for no worktree of `k`, for one and for two.
    const NONE: u64 = 21 * GIB;
    const ONE: u64 = 28 * GIB;
    const TWO: u64 = 35 * GIB;

    /// A state dir in which a worktree of `k` takes 7 GiB.
    fn budgeted(tag: &str) -> TempDir {
        let state = state(tag);
        let measure = NewMeasure {
            source: MeasureSource::Reap("prog/p/old".into()),
            bytes: 7 * GIB,
        };
        worktree_budget::record(&state, "k", &[measure], 1).expect("footprint");
        state
    }

    /// An approved map of the repository `k` that read `free`.
    fn of_k(slug: &'static str, free: u64, ready: &'static [&'static str]) -> Map {
        Map {
            disk: Some(("k", free)),
            ..map(slug, MapStatus::Approved, ready)
        }
    }

    fn bumped_at(at: &[(&str, u64)]) -> Ranks {
        Ranks {
            bumped: at.iter().map(|(id, ms)| (id.to_string(), *ms)).collect(),
            ..Ranks::default()
        }
    }

    fn pass_log_of(state: &Path, slug: &str) -> String {
        std::fs::read_to_string(state.join(slug).join("pass.log")).expect("pass.log")
    }

    #[test]
    fn maps_of_one_repository_judge_the_newest_reading() {
        let state = budgeted("newest");
        let host = FakeHost::new(capacity_answer(1));
        live(&state, &host).walk(vec![
            Map {
                ranks: bumped_at(&[("t1", 7)]),
                ..of_k("p", NONE, &["t1"])
            },
            of_k("q", ONE, &["t2"]),
        ]);
        assert_eq!(*host.launched.borrow(), ["t1"]);
        for slug in ["p", "q"] {
            let log = pass_log_of(&state, slug);
            assert!(log.contains(" budget=1"), "{slug}: {log}");
        }
    }

    #[test]
    fn a_newest_reading_with_no_room_holds_every_map() {
        let state = budgeted("newest-full");
        let host = FakeHost::new(capacity_answer(2));
        live(&state, &host).walk(vec![
            Map {
                ranks: bumped_at(&[("t1", 7)]),
                ..of_k("p", ONE, &["t1"])
            },
            of_k("q", NONE, &["t2"]),
        ]);
        assert!(host.launched.borrow().is_empty());
    }

    #[test]
    fn maps_of_one_repository_count_their_starts_together() {
        let state = budgeted("ledger");
        let host = FakeHost::new(capacity_answer(2));
        live(&state, &host).walk(vec![of_k("p", ONE, &["t1"]), of_k("q", ONE, &["t2"])]);
        assert_eq!(*host.launched.borrow(), ["t1"]);
        // The map that started nothing takes its demand back.
        let asked = host.demand.borrow();
        let last = asked.last().expect("asked");
        assert!(
            last.windows(2).any(|pair| pair == ["--dir", "q"])
                && last.windows(2).any(|pair| pair == ["--ready", "0"]),
            "{last:?}"
        );
    }

    #[test]
    fn a_ticket_charged_elsewhere_and_the_repositorys_own_share_one_budget() {
        let state = budgeted("shared");
        let host = FakeHost::new(capacity_answer(2));
        live(&state, &host).walk(vec![
            Map {
                disk: Some(("j", NONE)),
                names: &["shared"],
                ..map("p", MapStatus::Approved, &["t1"])
            },
            of_k("q", ONE, &["t2"]),
        ]);
        assert_eq!(*host.launched.borrow(), ["t1"]);
    }

    #[test]
    fn a_map_that_started_one_publishes_no_demand_a_sibling_used_up() {
        let state = budgeted("demand");
        let host = FakeHost::new(capacity_answer(3));
        live(&state, &host).walk(vec![
            Map {
                ranks: bumped_at(&[("t1", 1), ("t3", 3)]),
                ..of_k("p", TWO, &["t1", "t3"])
            },
            Map {
                ranks: bumped_at(&[("t2", 2)]),
                ..of_k("q", TWO, &["t2"])
            },
        ]);
        assert_eq!(*host.launched.borrow(), ["t1", "t2"]);
        let asked = host.demand.borrow();
        let last_of_p = asked
            .iter()
            .rfind(|args| args.windows(2).any(|pair| pair == ["--dir", "p"]))
            .expect("asked");
        assert!(
            last_of_p.windows(2).any(|pair| pair == ["--ready", "0"]),
            "{last_of_p:?}"
        );
    }

    #[test]
    fn a_started_ticket_is_not_demand_in_a_map_of_mixed_charges() {
        let state = budgeted("mixed-demand");
        let measure = NewMeasure {
            source: MeasureSource::Reap("prog/p/old".into()),
            bytes: 7 * GIB,
        };
        worktree_budget::record(&state, "j", &[measure], 1).expect("footprint");
        let host = FakeHost::new(capacity_answer(3));
        let gate = Gate::new(1);
        let scene = live(&state, &host);
        let mut reports = [Report::default(), Report::default()];
        let [first, second] = &mut reports;
        // p's t1 is of its repository j; its t3 names the repository k.
        let mut p = scene.pass(
            &gate,
            Map {
                disk: Some(("j", TWO)),
                ranks: bumped_at(&[("t1", 1), ("t3", 3)]),
                ..map("p", MapStatus::Approved, &["t1", "t3"])
            },
            first,
        );
        p.cluster.tickets.insert(
            "t3".to_string(),
            TicketPlace {
                place: None,
                repos: Some(vec!["shared".to_string()]),
            },
        );
        let mut q = scene.pass(
            &gate,
            Map {
                ranks: bumped_at(&[("t2", 2)]),
                ..of_k("q", ONE, &["t2"])
            },
            second,
        );
        start_in_order(&mut [&mut p, &mut q], &[], &StartSwitch::local(&state));
        assert_eq!(*host.launched.borrow(), ["t1", "t2"]);
        let asked = host.demand.borrow();
        let last_of_p = asked
            .iter()
            .rfind(|args| args.windows(2).any(|pair| pair == ["--dir", "p"]))
            .expect("asked");
        assert!(
            last_of_p.windows(2).any(|pair| pair == ["--ready", "0"]),
            "{last_of_p:?}"
        );
    }

    /// A running launch of another repository's map, charged to `k`.
    fn outside_launch(ticket: &str) -> record::LaunchRecord {
        record::LaunchRecord {
            version: record::RECORD_VERSION,
            repo: "other".into(),
            repo_key: "k".into(),
            slug: "x".into(),
            ticket: ticket.into(),
            session: format!("0a000000-0000-4000-8000-00000000000{ticket}"),
            driver: "d".into(),
            pid: Some(std::process::id()),
            started: None,
            launcher_pid: None,
            launched_at: 1000,
            launched_at_ms: None,
            actor: false,
            resume: None,
            heartbeat: None,
            claimed_at: None,
            cluster: false,
            charged: Vec::new(),
            by_tick: false,
        }
    }

    #[test]
    fn a_refused_budget_stays_refused_after_the_outside_sessions_end() {
        let state = budgeted("closed");
        let launches = record::launches_dir(&state);
        let at = launches.clone();
        let calls = Cell::new(0);
        let host = FakeHost {
            after_launch: Box::new(move || {
                calls.set(calls.get() + 1);
                match calls.get() {
                    1 => {
                        for ticket in ["1", "2"] {
                            record::write(&at, &outside_launch(ticket)).expect("record");
                        }
                    }
                    _ => std::fs::remove_dir_all(&at).expect("ended"),
                }
            }),
            ..FakeHost::new(capacity_answer(5))
        };
        live(&state, &host).walk(vec![
            Map {
                ranks: bumped_at(&[("t1", 1), ("t2", 2)]),
                ..of_k("p", TWO, &["t1", "t2"])
            },
            Map {
                ranks: bumped_at(&[("o1", 3)]),
                ..map("o", MapStatus::Approved, &["o1"])
            },
            Map {
                ranks: bumped_at(&[("t3", 4)]),
                ..of_k("q", TWO, &["t3"])
            },
        ]);
        assert!(!launches.exists(), "the outside sessions ended");
        assert_eq!(*host.launched.borrow(), ["t1", "o1"]);
    }

    #[test]
    fn a_closed_budget_stays_closed_when_the_next_read_has_room() {
        let budget =
            |free| worktree_budget::Budget::of("alpha", "k", free, 0, Some(1), 0).expect("on");
        let mut ledger = Ledger::default();
        assert!(ledger.admits(&budget(2)));
        ledger.start("k");
        assert!(!ledger.admits(&budget(0)));
        assert!(!ledger.admits(&budget(2)));
        assert_eq!(ledger.left(), [("k".to_string(), 0)].into());
    }

    const BUDGET_WAIT: &str = "worktree budget (shared allows 0)";
    const HOST_WAIT: &str = "host full (1 of 1); see greenlift programme watch --all";

    /// Walks one map of the repository `j`, which has no budget of its own,
    /// with `ready` in that order. The tickets of `named` name the
    /// repository `k`, which has no room.
    fn walk_named(
        scene: &Scene<'_>,
        ready: &'static [&'static str],
        named: &[&str],
        set: impl FnOnce(&mut Pass<'_>),
    ) -> Report {
        let gate = Gate::new(1);
        let mut report = Report::default();
        let at: Vec<(&str, u64)> = ready.iter().copied().zip(1..).collect();
        let mut pass = scene.pass(
            &gate,
            Map {
                disk: Some(("j", NONE)),
                ranks: bumped_at(&at),
                ..map("p", MapStatus::Approved, ready)
            },
            &mut report,
        );
        for id in named {
            pass.cluster.tickets.insert(
                id.to_string(),
                TicketPlace {
                    place: None,
                    repos: Some(vec!["shared".to_string()]),
                },
            );
        }
        set(&mut pass);
        let switch = StartSwitch::local(scene.state);
        start_in_order(&mut [&mut pass], &[], &switch);
        drop(pass);
        report
    }

    #[test]
    fn each_distinct_reason_is_named_with_its_count() {
        let state = budgeted("reasons");
        let host = FakeHost::new(capacity_answer(1));
        let scene = live(&state, &host);
        let report = walk_named(&scene, &["t1", "t2", "t3"], &["t1"], |_| {});
        assert_eq!(*host.launched.borrow(), ["t2"]);
        assert_eq!(
            report.summary(),
            format!(
                "pass: 1 launched, 0 events, 0 held; 2 ready, \
                 1 waits: {BUDGET_WAIT}; 1 waits: {HOST_WAIT}"
            )
        );
    }

    #[test]
    fn tickets_sharing_a_reason_are_counted_together() {
        let state = budgeted("reasons-shared");
        let host = FakeHost::new(capacity_answer(1));
        let scene = live(&state, &host);
        let report = walk_named(&scene, &["t1", "t2", "t3", "t4"], &["t1", "t2"], |_| {});
        assert_eq!(
            report.summary(),
            format!(
                "pass: 1 launched, 0 events, 0 held; 3 ready, \
                 2 wait: {BUDGET_WAIT}; 1 waits: {HOST_WAIT}"
            )
        );
    }

    #[test]
    fn an_outside_release_is_counted_apart_from_the_reasons() {
        let state = budgeted("reasons-release");
        let host = FakeHost::new(capacity_answer(1));
        let scene = live(&state, &host);
        let report = walk_named(&scene, &["t1", "t2", "t3"], &["t1"], |pass| {
            pass.report.on_release.insert("t9".to_string());
        });
        assert_eq!(
            report.summary(),
            format!(
                "pass: 1 launched, 0 events, 0 held; 2 ready, 1 waits: {BUDGET_WAIT}; \
                 1 waits: {HOST_WAIT}; 1 waiting on an outside release"
            )
        );
    }

    #[test]
    fn a_judged_ticket_keeps_its_reason_when_a_signal_ends_the_walk() {
        let state = budgeted("reasons-signal");
        let raised = std::rc::Rc::new(Cell::new(false));
        let raise = raised.clone();
        let host = FakeHost {
            after_launch: Box::new(move || raise.set(true)),
            ..FakeHost::new(capacity_answer(5))
        };
        let interrupted = || raised.get();
        let scene = Scene {
            interrupted: &interrupted,
            ..live(&state, &host)
        };
        let report = walk_named(&scene, &["t1", "t2", "t3"], &["t1"], |_| {});
        assert_eq!(
            report.summary(),
            format!(
                "pass: 1 launched, 0 events, 0 held; 2 ready, \
                 1 waits: {BUDGET_WAIT}; 1 waits: interrupted"
            )
        );
    }

    #[test]
    fn a_start_a_signal_cuts_after_its_claim_says_interrupted() {
        let state = budgeted("reasons-cut-claim");
        let raised = std::rc::Rc::new(Cell::new(false));
        let raise = raised.clone();
        let host = FakeHost {
            after_claim: Box::new(move || raise.set(true)),
            ..FakeHost::new(capacity_answer(5))
        };
        let interrupted = || raised.get();
        let scene = Scene {
            interrupted: &interrupted,
            ..live(&state, &host)
        };
        let report = walk_named(&scene, &["t1", "t2"], &["t1"], |_| {});
        assert!(host.launched.borrow().is_empty());
        assert_eq!(
            report.summary(),
            format!("idle: 2 ready, 1 waits: {BUDGET_WAIT}; 1 waits: interrupted")
        );
    }

    #[test]
    fn tickets_the_maps_budget_refused_keep_it_beside_a_failed_launch() {
        let state = budgeted("reasons-own-budget");
        let host = FakeHost {
            broken: Some("t3"),
            ..FakeHost::new(seats(5, 1))
        };
        let gate = Gate::new(1);
        let scene = live(&state, &host);
        let mut report = Report::default();
        let mut pass = scene.pass(
            &gate,
            Map {
                eligible: true,
                ranks: bumped_at(&[("t1", 1), ("t2", 2), ("t3", 3)]),
                ..of_k("p", NONE, &["t1", "t2", "t3"])
            },
            &mut report,
        );
        // Only t3 may take the cluster's seat, where no budget holds it.
        for id in ["t1", "t2"] {
            let ticket = pass.cluster.tickets.get_mut(id).expect("a ticket");
            ticket.place = Some(greenlift_programme::programme::model::Place::Mac);
        }
        start_in_order(&mut [&mut pass], &[], &StartSwitch::local(&state));
        drop(pass);
        assert_eq!(*host.in_cluster.borrow(), ["t3"]);
        assert_eq!(
            report.summary(),
            "pass: 0 launched, 0 events, 0 held, 1 failed; 3 ready, \
             2 wait: worktree budget full; see greenlift programme reap --all --dry-run; \
             1 waits: a launch failed; see the lines above"
        );
    }

    #[test]
    fn a_refused_claim_is_a_reason_beside_the_hosts_which_stays_the_maps() {
        let state = state("reasons-refused");
        let host = FakeHost {
            refused: Some("t1"),
            ..FakeHost::new(capacity_answer(1))
        };
        let scene = live(&state, &host);
        let report = walk_named(&scene, &["t1", "t2", "t3"], &[], |_| {});
        assert_eq!(
            report.summary(),
            format!(
                "pass: 1 launched, 0 events, 0 held; 2 ready, \
                 1 waits: not started; see the lines above; 1 waits: {HOST_WAIT}"
            )
        );
        let cause = report.observed.map.expect("a cause");
        assert_eq!(
            (cause.reason, cause.said.as_str()),
            (Reason::HostFull, HOST_WAIT)
        );
    }

    #[test]
    fn an_unconfirmed_launch_is_started_and_its_sibling_says_why_it_waits() {
        let state = budgeted("reasons-unconfirmed");
        let host = FakeHost {
            hung: Some(("launch", "t2")),
            moved: true,
            ..FakeHost::new(capacity_answer(5))
        };
        let scene = live(&state, &host);
        let report = walk_named(&scene, &["t1", "t2", "t3"], &["t1"], |_| {});
        assert_eq!(
            report.summary(),
            format!(
                "pass: 0 launched, 0 events, 0 held, 1 failed; 2 ready, 1 waits: {BUDGET_WAIT}; \
                 1 waits: a launch is unconfirmed; see the lines above"
            )
        );
    }

    #[test]
    fn a_failed_launch_then_a_stop_leave_one_reason() {
        let state = state("reasons-failed-stop");
        let at = state.to_path_buf();
        let host = FakeHost {
            broken: Some("t1"),
            after_launch: Box::new(move || {
                let dir = orchestrator::dir(&at);
                // An unreadable stop file reads as a stop.
                std::fs::write(dir.join("stop.json"), "{").expect("stop");
            }),
            ..FakeHost::new(capacity_answer(5))
        };
        let seen = live(&state, &host).walk(vec![map("p", MapStatus::Approved, &["t1", "t3"])]);
        assert_eq!(
            seen.waiting(),
            ["pass: 0 launched, 0 events, 0 held, 1 failed; 2 ready, a launch failed; see the lines above"]
        );
    }

    #[test]
    fn a_dry_run_bump_refused_by_a_siblings_start_waits_on_the_budget() {
        let state = budgeted("dry-budget");
        let ticket = TicketRef::parse("alpha:q/t2").expect("ticket");
        Bumps::in_state_dir(&state)
            .add(&ticket, "person", "first", 7)
            .expect("bump");
        let host = FakeHost::new(capacity_answer(2));
        let scene = Scene {
            mode: DriveMode::DryRun,
            ..live(&state, &host)
        };
        let gate = Gate::new(1);
        let (mut first, mut second) = (Report::default(), Report::default());
        let mut p = scene.pass(&gate, of_k("p", ONE, &["t1"]), &mut first);
        let mut q = scene.pass(&gate, of_k("q", ONE, &["t2"]), &mut second);
        start_in_order(&mut [&mut p, &mut q], &[], &StartSwitch::local(&state));
        q.judge_bumps();
        drop((p, q));
        assert!(
            second
                .lines
                .iter()
                .any(|line| line == "bump waits t2: worktree budget (alpha allows 0)"),
            "{:?}",
            second.lines
        );
    }
}
