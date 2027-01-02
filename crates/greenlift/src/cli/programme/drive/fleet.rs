//! One command's hold on the shared primary (ADR-0122): the node's beat, the
//! rows of a map, the renewal of its running sessions and what a primary that
//! does not answer stops. Under a local shared state nothing here runs,
//! prints or changes.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use greenlift::shared_state::node::{no_shared_key, session_holder, within, NodeError};
use greenlift::shared_state::tick::{
    self, Bar, HostKind, PeerSeats, Placement, Release, Renewal, RowChange, StartQuestion,
    TicketRef, Unstartable,
};
use greenlift::shared_state::{
    FleetRow, Launched, NodeBeat, Principal, ResourceId, RowState, Selection, Shared, SharedState,
    SharedStateError, UtcDay,
};
use greenlift_core::procs::{SignalError, SignalFailure};
use greenlift_programme::programme::bumps::waits::Reason;
use greenlift_programme::programme::claim;
use greenlift_programme::programme::launch::record as launch_record;
use greenlift_programme::programme::model::Place;
use greenlift_programme::programme::orchestrator;
use greenlift_programme::programme::place::{self, StartPlace};
use greenlift_programme::programme::session_state;
use serde_json::json;

use super::super::{now_unix, CliError};
use super::cause::Cause;
use super::pass;
use super::Pass;

/// How long one shared call of a drive may take: a renewal reads, resumes and
/// writes, so longer than one hook call.
pub(super) const SHARED_CALL_DEADLINE: Duration = Duration::from_secs(5);

/// The marker of an outage already recorded, beside `load_shut`.
const OUTAGE_MARKER: &str = "primary_unread";

/// The next step when the primary was not read.
const NEXT_CHECK_PRIMARY: &str = "next: check the primary, then greenlift programme holders";

/// Who runs the command. Each is told a refused report and a lost lease once,
/// by its own markers, so a person still hears what only the tick printed. An
/// unread primary the tick says once per outage, a hand drive every time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunBy {
    Tick,
    Hand,
}

/// What a ready ticket's turn in the walk comes to.
pub(super) enum Turn {
    Start(StartPlace),
    /// Not on this host, and why.
    Waits(Cause),
}

/// What a [`Fleet`] is built from.
pub(super) struct Setup {
    pub(super) shared: Arc<dyn SharedState>,
    /// This node's name, as the rows name it.
    pub(super) node: String,
    pub(super) host: HostKind,
    /// The repository names of `[drive.cluster]`.
    pub(super) repos: Vec<String>,
    /// Reads the cluster seats free; asked at most once, on a cluster host.
    pub(super) seats: Box<dyn Fn() -> u32>,
    pub(super) by: RunBy,
    pub(super) dry_run: bool,
    pub(super) state_dir: PathBuf,
}

/// The shared primary as one `drive` or `tick` sees it.
pub(crate) struct Fleet {
    setup: Setup,
    deadline: Duration,
    seats_read: Cell<Option<u32>>,
    cluster_starts: Cell<u32>,
    under_floor: Cell<bool>,
    /// Why the primary counts as unread, for the rest of the command.
    down: RefCell<Option<String>>,
    answered: Cell<bool>,
    /// Whether a process has a terminal (`None`: unknown).
    terminal: fn(u32) -> Option<bool>,
    /// Asks a process to stop (SIGTERM).
    stop: fn(u32) -> Result<(), SignalError>,
    #[cfg(test)]
    said: RefCell<Vec<String>>,
    /// Makes `say` report a failed write: a unit test cannot close stderr.
    #[cfg(test)]
    stderr_lost: Cell<bool>,
    /// Holding it keeps every shared call from answering.
    #[cfg(test)]
    stall: Arc<std::sync::Mutex<()>>,
}

impl Fleet {
    pub(super) fn new(setup: Setup) -> Self {
        Self {
            setup,
            deadline: SHARED_CALL_DEADLINE,
            seats_read: Cell::new(None),
            cluster_starts: Cell::new(0),
            under_floor: Cell::new(false),
            down: RefCell::new(None),
            answered: Cell::new(false),
            terminal: session_state::has_tty,
            stop: greenlift_core::procs::terminate,
            #[cfg(test)]
            said: RefCell::new(Vec::new()),
            #[cfg(test)]
            stderr_lost: Cell::new(false),
            #[cfg(test)]
            stall: Arc::default(),
        }
    }

    /// The machine's own shared state. `under_floor` is asked only for a
    /// shared one.
    pub(crate) fn open(
        by: RunBy,
        dry_run: bool,
        state_dir: &Path,
        under_floor: impl FnOnce() -> bool,
    ) -> Result<Self, CliError> {
        let shared = crate::cli::ctx::shared_state()?;
        let mut setup = Setup {
            shared,
            node: "local".to_string(),
            host: HostKind::here(),
            repos: Vec::new(),
            seats: Box::new(|| 0),
            by,
            dry_run,
            state_dir: state_dir.to_path_buf(),
        };
        if setup.shared.selection() == Selection::Local {
            return Ok(Self::new(setup));
        }
        setup.node = super::super::hold::node_name(&*setup.shared)?;
        if setup.host == HostKind::Cluster {
            // An unreadable machine.toml serves no repository.
            setup.repos = match crate::cli::ctx::machine_of(&*setup.shared) {
                Ok(machine) => machine.drive.cluster.into_keys().collect(),
                Err(error) => {
                    pass::tell_drive(&format!(
                        "{error}; this node offers no repository to its peers"
                    ));
                    Vec::new()
                }
            };
            let state_dir = setup.state_dir.clone();
            // Asked at most once, so the cause is said once.
            setup.seats = Box::new(move || match super::super::claim_store() {
                Ok(store) => super::super::capacity::cluster_seats(&store, &state_dir, now_unix())
                    .map_or(0, |seats| seats.free),
                Err(error) => {
                    pass::tell_drive(&format!("{error}; this node offers no cluster seat"));
                    0
                }
            });
        }
        let fleet = Self::new(setup);
        fleet.under_floor.set(under_floor());
        Ok(fleet)
    }

    pub(super) fn state_dir(&self) -> &Path {
        &self.setup.state_dir
    }

    fn is_shared(&self) -> bool {
        self.setup.shared.selection() == Selection::External
    }

    /// Which host this is under a shared primary; `None` under a local state.
    pub(super) fn shared_host(&self) -> Option<HostKind> {
        self.is_shared().then_some(self.setup.host)
    }

    /// The seats of the fresh peers, for one walk; `None` when the primary is
    /// unread. Under a local state nothing is read.
    pub(super) fn peer_seats(&self) -> Option<PeerSeats> {
        let nodes = if self.is_shared() {
            self.call(|state| state.fleet_nodes())?
        } else {
            Shared::NodeDecides
        };
        Some(PeerSeats::fresh(&nodes, &self.setup.node))
    }

    pub(super) fn is_down(&self) -> bool {
        self.down.borrow().is_some()
    }

    /// The kill switch could not read the primary: it counts as unread, with
    /// the stop's reason, without a beat under a stop not yet mirrored.
    pub(super) fn mark_unread(&self, reason: &str) {
        if self.is_shared() && !self.is_down() {
            *self.down.borrow_mut() = Some(reason.to_string());
        }
    }

    /// The reason a pass that reads nothing gives.
    pub(super) fn unread_reason(&self) -> String {
        format!(
            "shared primary unread: {}",
            self.down.borrow().as_deref().unwrap_or("no answer")
        )
    }

    /// A map of this drive is under the disk floor: no seat is offered.
    pub(super) fn note_under_floor(&self) {
        self.under_floor.set(true);
    }

    /// The drive started a ticket in the cluster: one seat less to offer.
    pub(super) fn note_cluster_start(&self) {
        self.cluster_starts.set(self.cluster_starts.get() + 1);
    }

    /// True when the line was written.
    pub(super) fn say(&self, line: String) -> bool {
        let written = crate::cli::ctx::try_say(&line);
        #[cfg(test)]
        let written = written && !self.stderr_lost.get();
        #[cfg(test)]
        self.said.borrow_mut().push(line);
        written
    }

    /// Says `text` under the drive's head; true when every line was written.
    fn say_drive(&self, text: &str) -> bool {
        let mut written = true;
        for line in pass::drive_lines(text) {
            written &= self.say(line);
        }
        written
    }

    /// Says `text` as a warning of the drive.
    fn warn_drive(&self, text: &str) {
        for line in pass::drive_warning_lines(text) {
            self.say(line);
        }
    }

    /// One shared call under the deadline; `None` once the primary is unread.
    fn call<T: Send + 'static>(
        &self,
        call: impl FnOnce(&dyn SharedState) -> Result<T, SharedStateError> + Send + 'static,
    ) -> Option<T> {
        if self.is_down() {
            return None;
        }
        #[cfg(test)]
        let call = {
            let stall = Arc::clone(&self.stall);
            move |state: &dyn SharedState| {
                drop(stall.lock());
                call(state)
            }
        };
        let why = match within(&self.setup.shared, self.deadline, call) {
            Ok(Ok(answer)) => {
                self.answered.set(true);
                return Some(answer);
            }
            Ok(Err(error)) => error.to_string(),
            Err(unanswered) => unanswered.to_string(),
        };
        *self.down.borrow_mut() = Some(why);
        None
    }

    fn beat(&self) -> NodeBeat {
        let free_seats = match self.setup.host {
            HostKind::Mac => 0,
            HostKind::Cluster if self.under_floor.get() => 0,
            HostKind::Cluster => {
                let read = self.seats_read.get().unwrap_or_else(|| {
                    let read = (self.setup.seats)();
                    self.seats_read.set(Some(read));
                    read
                });
                read.saturating_sub(self.cluster_starts.get())
            }
        };
        let repos = match self.setup.host {
            HostKind::Mac => Vec::new(),
            HostKind::Cluster => self.setup.repos.clone(),
        };
        NodeBeat {
            node: self.setup.node.clone(),
            free_seats,
            repos,
        }
    }

    /// Writes this node's beat; a dry run and a stopped drive only read the
    /// others'. False when the primary is unread.
    pub(super) fn alive(&self) -> bool {
        if !self.is_shared() {
            return true;
        }
        if self.is_down() {
            return false;
        }
        if self.setup.dry_run || orchestrator::stopped(&self.setup.state_dir).is_some() {
            self.call(|state| state.fleet_nodes().map(drop)).is_some()
        } else {
            let beat = self.beat();
            self.call(move |state| state.beat_node(&beat).map(drop))
                .is_some()
        }
    }

    /// The rows of one map, read once, with the sessions this node's claim
    /// files name; `None` when the primary is unread. Under a local state
    /// nothing is read.
    pub(super) fn map_rows(
        &self,
        programme: &claim::ProgrammeState,
        store: &claim::Store,
        now: i64,
    ) -> Result<Option<PassRows>, CliError> {
        if !self.is_shared() {
            return Ok(Some(PassRows::default()));
        }
        let Some(repo_key) = programme.shared_repo_key.clone() else {
            return Err(crate::cli::ctx::node_error(
                "reading the ticket rows",
                NodeError::Shared(no_shared_key(&programme.repo_path)),
            ));
        };
        let claimed = store
            .holds(&programme.key, now)
            .map_err(super::eligible::io_error)?
            .into_values()
            .filter_map(|hold| match hold.holder {
                claim::Holder::Session { id, .. } => Some(id),
                claim::Holder::Unreadable => None,
            })
            .collect();
        let (key, slug) = (repo_key.clone(), programme.slug.clone());
        Ok(self
            .call(move |state| state.fleet_rows(&key, &slug))
            .map(|answer| {
                let (read, now) = match answer {
                    Shared::NodeDecides => (Vec::new(), now),
                    Shared::Shared(rows) => (rows.rows, rows.now),
                };
                PassRows {
                    repo_key: Some(repo_key),
                    read,
                    now,
                    claimed,
                    elsewhere: BTreeSet::new(),
                    kept_back: BTreeSet::new(),
                    first: None,
                }
            }))
    }

    /// At the end of the command: says an outage (the tick once per outage, a
    /// person every time) and records it once, then records its end.
    pub(super) fn note_outage(&self) {
        if !self.is_shared() {
            return;
        }
        let dir = orchestrator::dir(&self.setup.state_dir);
        let marker = dir.join(OUTAGE_MARKER);
        let down = self.down.borrow().clone();
        if let Some(error) = down {
            let first = !marker.exists();
            if self.setup.by == RunBy::Hand || self.setup.dry_run || first {
                self.say_drive(&format!(
                    "shared primary unread: {error}; nothing is started, resumed or folded"
                ));
                self.say(NEXT_CHECK_PRIMARY.to_string());
            }
            if first && !self.setup.dry_run {
                let at = orchestrator::now_rfc3339();
                let event = json!({"at": at, "kind": "primary_unread", "error": error});
                // The event before the marker: a crash repeats one and loses none.
                let noted = orchestrator::append_json(&self.setup.state_dir, &event)
                    .and_then(|()| std::fs::write(&marker, format!("{at}\n")));
                if let Err(error) = noted {
                    self.say_drive(&format!("could not record primary_unread: {error}"));
                }
            }
        } else if self.answered.get() && !self.setup.dry_run && marker.exists() {
            let event = json!({"at": orchestrator::now_rfc3339(), "kind": "primary_read"});
            let noted = orchestrator::append_json(&self.setup.state_dir, &event)
                .and_then(|()| std::fs::remove_file(&marker));
            if let Err(error) = noted {
                self.say_drive(&format!("could not record primary_read: {error}"));
            }
        }
    }
}

/// What a pass holds of its map's rows; empty under a local shared state.
#[derive(Default)]
pub(super) struct PassRows {
    /// The map repository's shared key; `None` under a local state.
    repo_key: Option<String>,
    read: Vec<FleetRow>,
    /// The primary's clock at the read.
    now: i64,
    /// The sessions a claim file of this node names.
    claimed: BTreeSet<String>,
    /// The open tickets whose work is another node's.
    elsewhere: BTreeSet<String>,
    /// The open tickets the map itself keeps from starting (a blocker, a wait
    /// or a hold): a parked branch of one is not taken over.
    pub(super) kept_back: BTreeSet<String>,
    /// The launches the pass read first, to renew before anything else; the
    /// launch step reads them from here.
    pub(super) first: Option<Vec<greenlift_programme::programme::drive::LaunchRow>>,
}

impl PassRows {
    /// Rows whose recorded start never ran, one per ticket of `ids`.
    #[cfg(test)]
    pub(super) fn unstarted(ids: &[&str]) -> Self {
        use greenlift::shared_state::{FleetRecord, Launched, RowState, WrittenRecord};
        let read = ids
            .iter()
            .map(|id| FleetRow {
                resource: ResourceId::Ticket {
                    repo_key: "k".to_string(),
                    slug: "p".to_string(),
                    id: id.to_string(),
                },
                epoch: 1,
                hold: None,
                written: Some(WrittenRecord {
                    record: FleetRecord {
                        node: "mac".to_string(),
                        session: None,
                        launched: Launched::Tick,
                        state: RowState::Running,
                        report: None,
                        attempts: 0,
                        cluster_failed_on: None,
                    },
                    state_since: 0,
                }),
            })
            .collect();
        Self {
            read,
            ..Self::default()
        }
    }

    /// The row as it reads once a failed cluster start is written on it.
    fn note_failed_day(&mut self, id: &str, day: UtcDay) {
        if let Some(row) = self.row_mut(id) {
            row.hold = None;
            if let Some(written) = row.written.as_mut() {
                written.record.session = None;
                written.record.cluster_failed_on = Some(day);
            }
        }
    }

    fn row_mut(&mut self, id: &str) -> Option<&mut FleetRow> {
        self.read.iter_mut().find(
            |row| matches!(&row.resource, ResourceId::Ticket { id: ticket, .. } if ticket == id),
        )
    }

    fn row(&self, id: &str) -> Option<&FleetRow> {
        self.read.iter().find(
            |row| matches!(&row.resource, ResourceId::Ticket { id: ticket, .. } if ticket == id),
        )
    }
}

fn unstartable_words(why: Unstartable) -> &'static str {
    match why {
        Unstartable::Held => "held on the primary",
        Unstartable::MacOnly => "runs on the Mac only",
        Unstartable::FailedToday => "cluster start failed today and the Mac takes it",
        Unstartable::NoSeat => "no free cluster seat",
    }
}

/// What the pass does with a claim that reached its wall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ClaimAfter {
    Release,
    /// Its hold is left to lapse; only this pass's claim file is deleted.
    Keep,
}

/// What became of the clear a lost takeover claim left undone.
enum Finished {
    /// The row names no session: the takeover is done.
    Cleared,
    /// The hold or the row changed since the read back.
    Stale,
    /// The primary refused the clear.
    Refused(SharedStateError),
    /// The clear did not answer: it may still land.
    Unanswered,
}

/// What a claim that never answered did to a lapsed lease it was taking over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LostTakeover {
    /// Granted, and the old session cleared from the row.
    Done,
    /// Granted, and the row still names the old session.
    NotCleared,
}

/// Judges the claim of `ours` from `row`, read back after it: `None` when it
/// was not granted, or the row has no record or names a third session. An
/// epoch goes up once per grant, so a hold of `ours` one above `seen_epoch` is
/// this claim's, with no other grant in between.
// holds-until: one read after the claim's wall, so a grant that commits later
// is not named; the claim records its previous holder on the primary.
fn lost_takeover(
    row: &FleetRow,
    seen_epoch: u64,
    ours: &Principal,
    old_session: &str,
) -> Option<LostTakeover> {
    let is_ours =
        row.epoch == seen_epoch + 1 && row.hold.as_ref().is_some_and(|hold| hold.holder == *ours);
    if !is_ours {
        return None;
    }
    match row.written.as_ref()?.record.session.as_deref() {
        None => Some(LostTakeover::Done),
        Some(named) if named == old_session => Some(LostTakeover::NotCleared),
        Some(_) => None,
    }
}

impl Pass<'_> {
    /// What on the ticket's row keeps this node from starting it.
    fn bar_of(&self, id: &str) -> Option<Bar> {
        tick::start_bar(
            self.fleet_rows.row(id),
            &self.fleet.setup.node,
            self.fleet_rows.now,
        )
    }

    /// Whether a ticket parked on its branch starts here (ADR-0122): another
    /// node's lease on it lapsed, or the start its row records never ran
    /// ([`tick::start_never_ran`], whichever node it names), and nothing in the
    /// map keeps it from starting. The frontier, which drops every ticket with
    /// a branch, never judges it.
    pub(super) fn starts_parked(&self, id: &str) -> bool {
        (self.never_ran(id) || self.lapsed_elsewhere(id).is_some())
            && !self.fleet_rows.kept_back.contains(id)
    }

    /// Whether `id` is resumed from its branch because the start its row
    /// records never ran. Each failed launch counts as a hold, so one that
    /// always fails bounces after `HOLD_CAP` passes (one killed by a signal is
    /// not counted, see `NOT_A_FAILURE`), as a ticket with
    /// no branch does.
    pub(super) fn restarts_unstarted(&self, id: &str) -> bool {
        self.ranks.resumed.contains(id) && self.never_ran(id)
    }

    fn never_ran(&self, id: &str) -> bool {
        self.fleet_rows
            .row(id)
            .is_some_and(|row| tick::start_never_ran(row, self.fleet_rows.now))
    }

    /// The session another node launched on the ticket whose lapsed lease a
    /// start here takes over.
    fn lapsed_elsewhere(&self, id: &str) -> Option<tick::NodeSession> {
        let row = self
            .fleet_rows
            .row(id)
            .filter(|row| tick::open_to_takeover(row, self.fleet_rows.now))?;
        tick::launched_elsewhere(row, &self.fleet.setup.node)
    }

    /// Settles the takeover a claim that reached its wall was making, from
    /// the row read back before the pass releases the claim, and says what
    /// became of it: the claim's own line is lost with the process, or cut
    /// from its error. A grant the claim got but whose clear it did not reach,
    /// the pass finishes ([`Pass::finish_takeover`]). The claim is kept, not
    /// released, when that clear was refused or did not answer, or the row
    /// could not be read back: released with the old session still named, the
    /// row would bar the ticket on every node; kept, the hold lapses and the
    /// row is open to a takeover again.
    pub(super) fn settle_lost_takeover(&self, id: &str) -> ClaimAfter {
        let Some(from) = self.lapsed_elsewhere(id) else {
            return ClaimAfter::Release;
        };
        let (Some(repo_key), Some(seen)) =
            (self.fleet_rows.repo_key.clone(), self.fleet_rows.row(id))
        else {
            return ClaimAfter::Release;
        };
        let seen_epoch = seen.epoch;
        let slug = self.slug;
        let ticket = TicketRef {
            repo_key,
            slug: slug.to_string(),
            id: id.to_string(),
        };
        let (node, session) = (&from.node, &from.session);
        let read = ticket.clone();
        let Some(answer) = self
            .fleet
            .call(move |state| tick::read_row_at(state, &read))
        else {
            self.fleet.say_drive(&format!(
                "{slug} {id} may have been taken over from {node} ({session}): \
                 the claim did not answer and the primary was not read"
            ));
            self.fleet.say(NEXT_CHECK_PRIMARY.to_string());
            return ClaimAfter::Keep;
        };
        let Shared::Shared((Some(row), _)) = answer else {
            return ClaimAfter::Release;
        };
        let ours = self.holder_of(&self.pass_session);
        let finished = match lost_takeover(&row, seen_epoch, &ours, session) {
            Some(LostTakeover::Done) => Finished::Cleared,
            Some(LostTakeover::NotCleared) => self.finish_takeover(ticket, row, &from),
            None => return ClaimAfter::Release,
        };
        match finished {
            Finished::Cleared => {
                self.fleet
                    .say(super::super::hold::taken_over_line(slug, id, &from));
            }
            // The row read back is stale: as for a third session, nothing.
            Finished::Stale => {}
            Finished::Refused(error) => {
                self.fleet.say_drive(&format!(
                    "{slug} {id} was not taken over: the row still names {node} ({session}): \
                     the clear could not be finished: {error}"
                ));
                self.fleet.say(format!(
                    "next: after the hold lapses, greenlift programme drive {slug}"
                ));
                return ClaimAfter::Keep;
            }
            Finished::Unanswered => {
                self.fleet.say_drive(&format!(
                    "{slug} {id} may have been taken over from {node} ({session}): \
                     the clear did not answer"
                ));
                self.fleet.say(NEXT_CHECK_PRIMARY.to_string());
                return ClaimAfter::Keep;
            }
        }
        ClaimAfter::Release
    }

    /// Clears the old session the lost claim left on `row`, under the grant
    /// the claim got, before the pass releases it. A refusal is no outage: the
    /// primary answered the read back. An unreachable primary is one, as for
    /// every shared call.
    fn finish_takeover(
        &self,
        ticket: TicketRef,
        row: FleetRow,
        from: &tick::NodeSession,
    ) -> Finished {
        let (session, theirs) = (self.pass_session.clone(), from.clone());
        let finished = self.fleet.call(move |state| {
            match tick::finish_takeover(state, &ticket, &row, &session, &theirs) {
                Ok(cleared) => Ok(Ok(cleared)),
                Err(error @ SharedStateError::Unreachable { .. }) => Err(error),
                Err(error) => Ok(Err(error)),
            }
        });
        match finished {
            Some(Ok(true)) => Finished::Cleared,
            Some(Ok(false)) => Finished::Stale,
            Some(Err(error)) => Finished::Refused(error),
            None => Finished::Unanswered,
        }
    }

    /// Says that a start about to run is one the row records and that never ran.
    pub(super) fn say_restart(&self, id: &str) {
        if self.restarts_unstarted(id) {
            let slug = self.slug;
            self.fleet.say_drive(&format!(
                "{slug} {id}: its recorded start never ran, starting from its branch"
            ));
        }
    }

    /// Rule 7: a dry run names the lapsed lease a start would take over, or
    /// the start that never ran.
    pub(super) fn say_would_start_parked(&self, id: &str) {
        let slug = self.slug;
        if self.restarts_unstarted(id) {
            self.fleet.say_drive(&format!(
                "would start {slug} {id} from its branch: its recorded start never ran"
            ));
        } else if let Some(from) = self.lapsed_elsewhere(id) {
            self.fleet
                .say_drive(&format!("would take over {slug} {id} from {}", from.node));
        }
    }

    /// Says why a ticket that would have been ready is not.
    pub(super) fn say_barred(&self, id: &str) {
        let slug = self.slug;
        match self.bar_of(id) {
            // Before the live hold: under a task scope it is not released.
            Some(Bar::OnNode(launch)) if self.says_held(id) => {
                let node = launch.node;
                let command = self.rearm_command(id);
                self.fleet
                    .say_drive(&format!("{slug} {id} is held on {node}"));
                self.fleet
                    .say(format!("next: on {node}, fix what held it, then {command}"));
            }
            Some(Bar::OnNode(launch)) if self.has_live_hold(id) => {
                let node = launch.node;
                self.fleet
                    .say_drive(&format!("{slug} {id} is running on {node}"));
            }
            Some(Bar::OnNode(launch)) => {
                let node = launch.node;
                self.fleet.say_drive(&format!("{slug} {id} is on {node}"));
                self.fleet
                    .say(format!("next: on {node}, greenlift programme drive {slug}"));
            }
            Some(Bar::Held(holder)) => {
                let holder = holder.label();
                self.fleet
                    .say_drive(&format!("{slug} {id} is held by {holder}"));
                self.fleet
                    .say("next: greenlift programme holders".to_string());
            }
            None => {}
        }
    }

    /// Whether the ticket's row says its session ended held.
    pub(super) fn says_held(&self, id: &str) -> bool {
        self.fleet_rows
            .row(id)
            .and_then(|row| row.written.as_ref())
            .is_some_and(|written| written.record.state == RowState::Held)
    }

    /// Puts the holds on record here on their rows (ADR-0122), so that a peer
    /// reports them with this node gone. The local record is read each pass,
    /// so a write that failed is made by a later one.
    pub(super) fn mark_held_rows(&mut self) {
        let Some(repo_key) = self.fleet_rows.repo_key.clone() else {
            return;
        };
        let unmarked: Vec<(String, String)> = self
            .fleet_rows
            .read
            .iter()
            .filter_map(|row| {
                let ResourceId::Ticket { id, .. } = &row.resource else {
                    return None;
                };
                let record = &row.written.as_ref()?.record;
                let session = record.session.as_deref()?;
                let stale = record.node == self.fleet.setup.node
                    && record.state == RowState::Running
                    && row
                        .hold
                        .as_ref()
                        .is_none_or(|hold| hold.holder == self.holder_of(session));
                let waits = self.open.contains(id)
                    && !self.running.contains(id)
                    && !self.events.released.contains_key(id);
                (stale && waits && self.hold_on_record(id, session))
                    .then(|| (id.clone(), session.to_string()))
            })
            .collect();
        for (id, session) in unmarked {
            let ticket = TicketRef {
                repo_key: repo_key.clone(),
                slug: self.slug.to_string(),
                id: id.clone(),
            };
            let node = self.fleet.setup.node.clone();
            let marked = self.fleet.call(move |state| {
                match tick::mark_held(state, &ticket, &node, &session) {
                    Err(error @ SharedStateError::Unreachable { .. }) => Err(error),
                    marked => Ok(marked),
                }
            });
            if let Some(Err(error)) = marked {
                self.warn(format!("could not mark {id} held on the primary: {error}"));
            }
        }
    }

    /// Whether this node recorded that `session`'s ticket ended held: its
    /// event, or a later one of the ticket (a stranded run), was
    /// paged as held or given up, or its dirty worktree holds it.
    fn hold_on_record(&self, id: &str, session: &str) -> bool {
        let launched_at = self
            .over
            .iter()
            .find(|(over, ..)| over == session)
            .map(|(.., at)| *at);
        self.events.events.iter().any(|(key, entry)| {
            (entry.emitted || entry.failed_said)
                && (key == session
                    || (entry.ticket.as_deref() == Some(id)
                        && launched_at.is_some_and(|at| entry.started_at >= at)))
        }) || self.own_dir.join("dirty-held").join(session).exists()
    }

    fn has_live_hold(&self, id: &str) -> bool {
        self.fleet_rows
            .row(id)
            .and_then(|row| row.hold.as_ref())
            .is_some_and(|hold| hold.expires_at > self.fleet_rows.now)
    }

    /// Whether the row's live hold is `session`'s: a renewal that ran after
    /// the session ended took it again, and no claim file may be left to name
    /// it.
    pub(super) fn holds_row(&self, id: &str, session: &str) -> bool {
        self.has_live_hold(id) && self.hold_is(id, session)
    }

    /// Whether the row's hold, live or lapsed, is `session`'s. An ended
    /// session's lapsed hold is given back too, or a peer would take the
    /// ticket over and redo finished work (ADR-0122, jade-grouse).
    pub(super) fn hold_is(&self, id: &str, session: &str) -> bool {
        self.fleet_rows
            .row(id)
            .and_then(|row| row.hold.as_ref())
            .is_some_and(|hold| hold.holder == self.holder_of(session))
    }

    /// Who the primary knows as holding `session`'s tickets.
    fn holder_of(&self, session: &str) -> Principal {
        let scope = self.fleet.setup.shared.task_scope();
        session_holder(scope.as_deref(), session)
    }

    /// The pass gave back an ended session's hold: the ticket is no longer
    /// kept as work under way for it.
    pub(super) fn note_released(&mut self, id: &str) {
        if let Some(row) = self.fleet_rows.row_mut(id) {
            row.hold = None;
        }
        if self.bar_of(id).is_none() && self.fleet_rows.elsewhere.remove(id) {
            self.running.remove(id);
        }
    }

    /// Whether the ticket's row says its cluster start failed today.
    pub(super) fn row_failed_today(&self, id: &str) -> bool {
        let today = UtcDay::parse(&orchestrator::today()).ok();
        today.is_some()
            && self
                .fleet_rows
                .row(id)
                .and_then(|row| row.written.as_ref())
                .is_some_and(|written| written.record.cluster_failed_on == today)
    }

    /// Rule 6 (ADR-0122): whose ticket this is, and where it starts here. A
    /// ticket left to a peer takes one of its seats and is said.
    pub(super) fn turn_of(&mut self, id: &str, free_seats: u32, peers: &mut PeerSeats) -> Turn {
        if self.fleet.shared_host().is_none() {
            return Turn::Start(self.place_of_start(id, free_seats));
        }
        match self.placement_of(id, free_seats, peers) {
            Some(Placement::Here) => Turn::Start(self.place_of_start(id, free_seats)),
            Some(Placement::LeftTo(node)) => {
                let slug = self.slug;
                self.fleet.say_drive(&format!("{slug} left {id} to {node}"));
                Turn::Waits(Cause::new(Reason::Other, &format!("left to {node}")))
            }
            Some(Placement::OnNode(node)) => {
                self.say_barred(id);
                Turn::Waits(Cause::new(Reason::Other, &format!("already on {node}")))
            }
            Some(Placement::NotHere(why)) => {
                Turn::Waits(Cause::new(Reason::Other, unstartable_words(why)))
            }
            None => Turn::Waits(Cause::new(Reason::Other, "today's date unreadable")),
        }
    }

    /// [`tick::placement`] of one ready ticket; `None` when today cannot be
    /// read, under which nothing starts.
    fn placement_of(&self, id: &str, free_seats: u32, peers: &mut PeerSeats) -> Option<Placement> {
        let today = UtcDay::parse(&orchestrator::today()).ok()?;
        // A ticket the map's load did not describe runs on the Mac alone.
        let none = BTreeMap::new();
        let ticket = self.placed(id).unwrap_or(place::Candidate {
            place: Some(Place::Mac),
            map_repo: &self.repo,
            repos: None,
            launchers: &none,
        });
        let question = StartQuestion {
            ticket,
            row: self.fleet_rows.row(id),
            node: &self.fleet.setup.node,
            now: self.fleet_rows.now,
            today,
            failed_here: self.failed_today(id),
            free_seats,
        };
        Some(tick::placement(self.fleet.setup.host, &question, peers))
    }

    /// Rule 10: a failed cluster start this node remembers and its row lacks
    /// is written when no claim file and no running launch here names the
    /// row's session: the launch that gave the claim back could not write it.
    /// Read after the launches.
    pub(super) fn write_unwritten_days(&mut self) {
        let unwritten: Vec<(String, String)> = self
            .events
            .cluster
            .failed
            .iter()
            .filter(|(_, day)| **day == self.budget.day)
            .filter_map(|(id, _)| {
                let record = &self.fleet_rows.row(id)?.written.as_ref()?.record;
                let session = record.session.clone()?;
                let running = self.listed.contains(&session)
                    && !self.over.iter().any(|(over, ..)| *over == session);
                (!running && !self.fleet_rows.claimed.contains(&session))
                    .then(|| (id.clone(), session))
            })
            .collect();
        let day = self.budget.day.clone();
        for (id, session) in unwritten {
            self.write_failed_day(&id, &session, &day);
        }
    }

    /// Rule 10: puts `day` on the row that still names this node's `session`,
    /// clears the session and gives the lease back, so the Mac takes the
    /// ticket at once.
    pub(super) fn write_failed_day(&mut self, id: &str, session: &str, day: &str) {
        if self.dry_run {
            return;
        }
        let (Some(repo_key), Ok(day)) = (self.fleet_rows.repo_key.clone(), UtcDay::parse(day))
        else {
            return;
        };
        let node = self.fleet.setup.node.clone();
        let unwritten = self
            .fleet_rows
            .row(id)
            .and_then(|row| row.written.as_ref())
            .map(|written| &written.record)
            .is_some_and(|record| {
                record.node == node
                    && record.session.as_deref() == Some(session)
                    && record.cluster_failed_on != Some(day)
            });
        if !unwritten {
            return;
        }
        let ticket = TicketRef {
            repo_key,
            slug: self.slug.to_string(),
            id: id.to_string(),
        };
        let held = session.to_string();
        let change = RowChange::ClusterFailed(day);
        let released = self
            .fleet
            .call(move |state| tick::release(state, &ticket, &node, &held, change));
        if released == Some(Release::Released) {
            self.fleet_rows.note_failed_day(id, day);
            // The hold that made it look like another node's work is gone.
            if self.fleet_rows.elsewhere.remove(id) {
                self.running.remove(id);
            }
        }
    }

    /// Whether the ticket joined `running` as another node's work.
    pub(super) fn is_elsewhere(&self, id: &str) -> bool {
        self.fleet_rows.elsewhere.contains(id)
    }

    /// Every open ticket another node launched, or holds with a session no
    /// claim file here names, counts as running: no event, start, give-back
    /// or `drained` is made of another node's work.
    pub(super) fn join_elsewhere(&mut self) {
        let others: BTreeSet<String> = self
            .open
            .iter()
            .filter(|id| match self.bar_of(id) {
                Some(Bar::Held(holder)) => !self
                    .fleet_rows
                    .claimed
                    .iter()
                    .any(|session| self.holder_of(session) == holder),
                Some(Bar::OnNode(_)) => true,
                None => false,
            })
            .cloned()
            .collect();
        self.running.extend(others.iter().cloned());
        self.fleet_rows.elsewhere = others;
    }

    /// Drops the ready tickets their row still bars. A hold this pass gave
    /// back, or keeps for a start that found no actor, is this node's own.
    pub(super) fn drop_barred(&mut self) {
        let barred: Vec<String> = self
            .ready
            .iter()
            .filter(|id| match self.bar_of(id) {
                Some(Bar::Held(holder)) => {
                    !self
                        .over
                        .iter()
                        .any(|(session, ..)| self.holder_of(session) == holder)
                        && !self
                            .cluster
                            .kept
                            .values()
                            .any(|kept| self.holder_of(kept) == holder)
                }
                Some(Bar::OnNode(_)) => true,
                None => false,
            })
            .cloned()
            .collect();
        for id in barred {
            self.say_barred(&id);
            self.ready.retain(|ready| *ready != id);
            self.running.insert(id);
        }
    }

    /// The other node that launched `holder`'s session, as the rows this pass
    /// read name it; `None` when they name no such session.
    fn launched_on(&self, id: &str, holder: &Principal) -> Option<String> {
        let row = self.fleet_rows.row(id)?;
        tick::launched_elsewhere(row, &self.fleet.setup.node)
            .filter(|launch| Principal::operator(launch.session.as_str()) == *holder)
            .map(|launch| launch.node)
    }

    /// The pass's first step under a shared primary (ADR-0122): renew the
    /// lease of each session of this node found running, so that a session
    /// whose lease was taken over is fenced before anything else runs. The
    /// launches read here serve the launch step.
    pub(super) fn renew_first(&mut self) -> Result<(), CliError> {
        if self.fleet.shared_host().is_none() {
            return Ok(());
        }
        let rows = self.reads.launches(&self.pass_session)?;
        for row in &rows {
            if row.state == greenlift_programme::programme::drive::RowState::Running {
                self.renew_lease(&row.ticket, &row.session);
            }
        }
        self.fleet_rows.first = Some(rows);
        Ok(())
    }

    /// Whether `renew_first` renewed this pass's sessions already.
    pub(super) fn renewed_first(&self) -> bool {
        self.fleet_rows.first.is_some()
    }

    /// The marker that a session's lease was lost and it was fenced: its
    /// report is refused and its branch not pushed; the stranded pass holds
    /// the branch while that session is the ticket's latest launch here. It
    /// holds the ticket's id, then the holder, for a person reading it.
    fn fence_marker(&self, session: &str) -> PathBuf {
        self.own_dir.join(format!("fenced-{session}"))
    }

    /// Rule 5: an ended session's report is refused when the session was
    /// fenced here, or when the row read this pass names another node's
    /// session. The node that holds the ticket, when the row names one.
    pub(super) fn refused_report(&self, id: &str, session: &str) -> Option<Option<String>> {
        let record = self
            .fleet_rows
            .row(id)
            .and_then(|row| row.written.as_ref())
            .map(|written| &written.record);
        let taken = record.filter(|record| {
            record.node != self.fleet.setup.node
                && record
                    .session
                    .as_deref()
                    .is_some_and(|other| other != session)
        });
        if let Some(record) = taken {
            return Some(Some(record.node.clone()));
        }
        self.fence_marker(session)
            .exists()
            .then(|| record.map(|record| record.node.clone()))
    }

    /// Where the tick and where a hand drive record that they said `name`.
    fn tick_and_hand_markers(&self, name: &str) -> [PathBuf; 2] {
        [
            self.own_dir.join(name),
            self.own_dir.join(format!("{name}.hand")),
        ]
    }

    /// The markers of a line said once: this run reads the first and, on
    /// saying the line, writes all. A hand drive writes the tick's `<name>`
    /// too, so the tick does not repeat it.
    fn said_markers(&self, name: &str) -> Vec<PathBuf> {
        let [tick, hand] = self.tick_and_hand_markers(name);
        match self.fleet.setup.by {
            RunBy::Tick => vec![tick],
            RunBy::Hand => vec![hand, tick],
        }
    }

    /// Whether the map repository's checkout holds the local branch
    /// `branch`: `Err` carries why the checkout could not say.
    fn holds_local_branch(&self, branch: &str) -> Result<bool, String> {
        use greenlift_programme::programme::reap::{Real, Runner};
        let full = format!("refs/heads/{branch}");
        let args = ["rev-parse", "--verify", "-q", full.as_str()];
        let out = Real.run("git", &args, &self.disk.repo_dir, Duration::from_secs(30))?;
        match out.code {
            0 => Ok(true),
            1 => Ok(false),
            code => Err(format!("git rev-parse exit {code}")),
        }
    }

    /// Says a refused report: no event is made of it and its branch is not
    /// pushed. The tick and a hand drive each say it once per session, and
    /// once more when another node is first named ([`Pass::said_markers`]);
    /// a dry run always says it.
    pub(super) fn say_refused(&mut self, id: &str, session: &str, node: Option<&str>) {
        // The other node the line names; empty in the marker when it names none.
        let other = node.filter(|node| *node != self.fleet.setup.node);
        let markers = self.said_markers(&format!("refused-{session}"));
        let marker = &markers[0];
        // One that cannot be read is warned about and left as it is.
        let (seen, unread) = match std::fs::read_to_string(marker) {
            Ok(seen) => (Some(seen), None),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (None, None),
            Err(error) => (None, Some(error)),
        };
        let said = seen
            .as_deref()
            .is_some_and(|seen| !seen.is_empty() || other.is_none());
        if !self.dry_run && said {
            return;
        }
        let slug = self.slug;
        let on = node.unwrap_or("another holder");
        let verb = if self.dry_run {
            "would refuse report of"
        } else {
            "report of"
        };
        let end = if self.dry_run { "" } else { " refused" };
        // The branch is named only when this checkout holds it; a checkout
        // that cannot say is reported as unread, not as empty.
        let branch = format!("prog/{slug}/{id}");
        let left = match self.holds_local_branch(&branch) {
            Ok(true) => format!("its commits stay unpushed on local branch {branch}"),
            Ok(false) => {
                "this checkout holds no local branch for it, so nothing is left unpushed here"
                    .to_string()
            }
            Err(why) => format!(
                "this checkout could not be read ({why}), so any commits on local branch \
                 {branch} may stay unpushed"
            ),
        };
        let written = self
            .fleet
            .say_drive(&format!("{verb} {session}{end}: {id} is on {on}; {left}"));
        if let Some(error) = unread {
            self.warn(format!("could not read {}: {error}", marker.display()));
            return;
        }
        // A lost line leaves no marker, so that the next pass says it.
        if self.dry_run || !written {
            return;
        }
        // Written whole or not at all, as the fence marker is.
        let partial = self.own_dir.join(format!(".refused-{session}.partial"));
        for marker in &markers {
            // A line naming no other node never empties a marker that names one.
            if other.is_none() {
                match marker.try_exists() {
                    Ok(false) => {}
                    Ok(true) => continue,
                    Err(error) => {
                        self.warn(format!("could not read {}: {error}", marker.display()));
                        continue;
                    }
                }
            }
            let kept = std::fs::create_dir_all(&self.own_dir)
                .and_then(|()| std::fs::write(&partial, other.unwrap_or_default()))
                .and_then(|()| std::fs::rename(&partial, marker));
            if let Err(error) = kept {
                self.warn(format!("could not write {}: {error}", marker.display()));
            }
        }
    }

    /// Keeps the lease of a session found running, and says when its row
    /// names another holder: one with a live hold (a session or a task), or a
    /// session another node launched, which may hold no lease. A session of
    /// this node whose lease is lost is fenced ([`Pass::fence`]). The tick and
    /// a hand drive each say a lost lease once per ticket, holder and named
    /// node ([`Pass::said_markers`]); a renewed or claimed one forgets both.
    pub(super) fn renew_lease(&mut self, id: &str, session: &str) {
        if self.dry_run {
            return;
        }
        let Some(repo_key) = self.fleet_rows.repo_key.clone() else {
            return;
        };
        let ticket = TicketRef {
            repo_key,
            slug: self.slug.to_string(),
            id: id.to_string(),
        };
        let (node, held) = (self.fleet.setup.node.clone(), session.to_string());
        let renewal = self
            .fleet
            .call(move |state| tick::renew(state, &ticket, &node, &held, Launched::Tick));
        let name = format!("lease-lost-{id}");
        match renewal {
            Some(Renewal::Lost { holder }) => {
                let on = self.launched_on(id, &holder);
                let slug = self.slug;
                let next = match &on {
                    Some(node) => format!("next: on {node}, greenlift programme drive {slug}"),
                    None => "next: greenlift programme holders".to_string(),
                };
                let (notice, step) = match self.fence(id, session, on.as_deref()) {
                    Fence::Stopped => return,
                    Fence::Warned(line) => {
                        let holder = on.as_deref().unwrap_or("another holder");
                        (
                            line,
                            format!("next: end that session; {holder} holds the ticket"),
                        )
                    }
                    Fence::NotHere => (
                        format!(
                            "lease lost {slug} {id}: the row names {}; two sessions may be on it",
                            holder.label()
                        ),
                        next,
                    ),
                };
                // The node is part of the mark: a notice said before the rows
                // named it is said once more with it.
                let mark = match &on {
                    Some(node) => format!("{}\n{node}", holder.id),
                    None => holder.id.clone(),
                };
                let markers = self.said_markers(&name);
                if std::fs::read_to_string(&markers[0]).is_ok_and(|seen| seen == mark) {
                    return;
                }
                let noticed = self.fleet.say_drive(&notice);
                let stepped = self.fleet.say(step);
                // A lost line leaves no marker, so that the next pass says both.
                if !(noticed && stepped) {
                    return;
                }
                for marker in &markers {
                    let kept = std::fs::create_dir_all(&self.own_dir)
                        .and_then(|()| std::fs::write(marker, &mark));
                    if let Err(error) = kept {
                        self.warn(format!("could not write {}: {error}", marker.display()));
                    }
                }
            }
            Some(Renewal::Renewed | Renewal::Claimed) => {
                for marker in self.tick_and_hand_markers(&name) {
                    match std::fs::remove_file(&marker) {
                        Ok(()) => {}
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                        Err(error) => {
                            self.warn(format!("could not drop {}: {error}", marker.display()))
                        }
                    }
                }
            }
            Some(Renewal::NodeDecides) | None => {}
        }
    }

    /// Rule 3: a session of this node whose lease another holder has. Its
    /// marker is written first, then the session's own process is sent
    /// SIGTERM, once. When the process is gone or is not ours, the fence
    /// stands and the line says which; any other failed signal drops the
    /// marker, and a later pass tries again. A process with, or maybe with,
    /// a terminal is warned only; one with no start time on record, not alive, or with no launch
    /// record here is not this pass's to stop.
    fn fence(&self, id: &str, session: &str, on: Option<&str>) -> Fence {
        let marker = self.fence_marker(session);
        if marker.exists() {
            return Fence::Stopped;
        }
        let slug = self.slug;
        let holder = on.unwrap_or("another holder");
        let launches = launch_record::launches_dir(&self.state_dir);
        let record: Option<launch_record::LaunchRecord> =
            std::fs::read(launch_record::record_path(&launches, session))
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        // A record with no start time is never signalled: its pid may be
        // another process's by now.
        let Some(pid) = record
            .and_then(|record| Some((record.pid?, record.started?)))
            .filter(|(pid, started)| greenlift_core::procs::same_process(*pid, Some(started)))
            .map(|(pid, _)| pid)
        else {
            return Fence::NotHere;
        };
        if (self.fleet.terminal)(pid) != Some(false) {
            return Fence::Warned(format!(
                "lease lost {slug} {id}: {session} has or may have a terminal; it was not stopped"
            ));
        }
        let next = match on {
            Some(node) => format!("next: on {node}, greenlift programme drive {slug}"),
            None => "next: greenlift programme holders".to_string(),
        };
        // Written whole or not at all, so that a half-written file is never
        // mistaken for a fence.
        let partial = self.own_dir.join(format!(".fenced-{session}.partial"));
        let written = std::fs::create_dir_all(&self.own_dir)
            .and_then(|()| std::fs::write(&partial, format!("{id}\n{holder}\n")))
            .and_then(|()| std::fs::rename(&partial, &marker));
        if let Err(error) = written {
            return Fence::Warned(format!(
                "lease lost {slug} {id}: {session} was not stopped; \
                 its fence marker could not be written: {error}"
            ));
        }
        let (line, next) = match (self.fleet.stop)(pid) {
            Ok(()) => (
                format!(
                    "lease lost {slug} {id}: stopped {session} (pid {pid}); \
                     {holder} holds the ticket"
                ),
                next,
            ),
            Err(error) => match error.cause {
                // The process ended on its own: the fence stands.
                SignalFailure::Gone => (
                    format!("lease lost {slug} {id}: {session} (pid {pid}) had already ended"),
                    next,
                ),
                // Not this user's to signal: the fence stands, and a person looks.
                SignalFailure::NotOurs => (
                    format!(
                        "lease lost {slug} {id}: {session} was not stopped; \
                         permission denied for pid {pid}"
                    ),
                    {
                        let ticket = match on {
                            Some(node) => format!("{node} holds the ticket"),
                            None => "greenlift programme holders names the holder".to_string(),
                        };
                        format!(
                            "next: check ps -ww -o user,command -p {pid}; if it is {session}, end it; {ticket}"
                        )
                    },
                ),
                SignalFailure::Refused => {
                    // No marker without the signal: the next pass tries again.
                    if let Err(kept) = std::fs::remove_file(&marker) {
                        self.fleet
                            .warn_drive(&format!("could not drop {}: {kept}", marker.display()));
                    }
                    return Fence::Warned(format!(
                        "lease lost {slug} {id}: could not stop {session} (pid {pid}): {error}"
                    ));
                }
            },
        };
        self.fleet.say_drive(&line);
        self.fleet.say(next);
        Fence::Stopped
    }
}

/// What [`Pass::fence`] did with a session whose lease was lost.
enum Fence {
    /// Stopped now or before (its marker is there): nothing more is said.
    Stopped,
    /// Not stopped, for the reason said once per holder.
    Warned(String),
    /// No process of this node to stop: the plain lease-lost notice.
    NotHere,
}

#[cfg(test)]
pub(super) mod tests;
