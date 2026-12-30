//! A queued bump leaves the queue once a launch it covers has worked. A
//! launch that did no work keeps it, and its ticket starts again at most
//! [`IDLE_RESTARTS`] times before it is judged as any ended launch.

use super::eligible::pass_log;
use super::{ended_at, Pass};
use greenlift_programme::programme::bumps::{Bumps, TicketRef};
use greenlift_programme::programme::drive::{LaunchRow, RowState};
use greenlift_programme::programme::launch::record;
use std::collections::BTreeMap;

/// Seconds a session with no report lives for its launch to have worked.
// holds-until: a session reports its first action, a cheaper proof of work than its lifetime
const WORKED_SECS: i64 = 300;
/// The idle launches of one bump after which the ticket starts again.
const IDLE_RESTARTS: usize = 2;

/// Why a launch is taken to have worked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Proof {
    Report,
    Lived,
    Cluster,
}

impl Proof {
    fn word(self) -> &'static str {
        match self {
            Self::Report => "report",
            Self::Lived => "lived",
            Self::Cluster => "cluster",
        }
    }
}

/// What a launch says of the bump that covers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Work {
    Done(Proof),
    /// It ended having done nothing.
    Idle,
    /// Nothing to say yet.
    Unknown,
}

/// `lived` is the seconds from the launch to the dated exit status, `None`
/// with no status that parses.
fn work_of(row: &LaunchRow, lived: Option<i64>) -> Work {
    match row.state {
        RowState::Running | RowState::Unrecorded => Work::Unknown,
        RowState::Done | RowState::Held => Work::Done(Proof::Report),
        // A cluster launch's end is not dated on this host.
        RowState::Ended if row.in_cluster() && row.never_started() => Work::Unknown,
        RowState::Ended if row.in_cluster() => Work::Done(Proof::Cluster),
        RowState::Ended if lived.is_some_and(|secs| secs >= WORKED_SECS) => {
            Work::Done(Proof::Lived)
        }
        RowState::Ended => Work::Idle,
    }
}

impl Pass<'_> {
    /// This map's queued tickets with the arrival of each bump, open or not.
    pub(super) fn map_bumps(&mut self) -> BTreeMap<String, u64> {
        match Bumps::in_state_dir(&self.state_dir).list() {
            Ok(entries) => entries
                .into_iter()
                .filter_map(|entry| Some((entry.key()?, entry.at_ms)))
                .filter(|(key, _)| key.repo == self.repo && key.slug == self.slug)
                .map(|(key, at_ms)| (key.id, at_ms))
                .collect(),
            Err(error) => {
                self.warn(format!(
                    "bump queue unread, no bump spent and idle launches judged as ended: {error}"
                ));
                BTreeMap::new()
            }
        }
    }

    /// Spends the bump that covers `row` once the launch has worked. Gives
    /// the arrival of the bump an idle launch leaves queued.
    pub(super) fn settle_covered_bump(
        &mut self,
        row: &LaunchRow,
        queued: &BTreeMap<String, u64>,
    ) -> Option<u64> {
        let at_ms = *queued.get(&row.ticket)?;
        let launched_at = row.launched_at?;
        // A launch in the bump's own second is ambiguous: not covered.
        let arrived = i64::try_from(at_ms).unwrap_or(i64::MAX);
        if launched_at.saturating_mul(1000) < arrived {
            return None;
        }
        let exit = record::exit_path(&record::launches_dir(&self.state_dir), &row.session);
        let lived = record::read_exit(&exit)
            .and_then(|_| ended_at(&self.state_dir, &row.session))
            .map(|ended| ended.saturating_sub(launched_at));
        match work_of(row, lived) {
            Work::Done(proof) => {
                self.spend_bump(row, at_ms, proof);
                None
            }
            Work::Idle => Some(at_ms),
            Work::Unknown => None,
        }
    }

    fn spend_bump(&mut self, row: &LaunchRow, at_ms: u64, proof: Proof) {
        let key = self.queue_key(&row.ticket);
        let Ok(ticket) = TicketRef::parse(&key) else {
            return;
        };
        // What a live pass removes, this one leaves out of its order.
        if self.dry_run {
            self.ranks.spent.insert(row.ticket.clone());
            return;
        }
        match Bumps::in_state_dir(&self.state_dir).spend(&ticket, at_ms) {
            Ok(None) => {}
            Ok(Some(_)) => self.journal_bump(
                "ticket_bump_spent",
                &key,
                &[
                    ("session", row.session.clone().into()),
                    ("why", proof.word().into()),
                ],
            ),
            Err(error) => self.warn(format!("could not spend the bump of {key}: {error}")),
        }
    }

    /// Keeps the bump of an idle launch and makes its ticket ready again.
    /// False leaves the launch to the rules of any ended one.
    pub(super) fn restart_idle_bump(&mut self, row: &LaunchRow, at_ms: u64) -> bool {
        let id = row.ticket.as_str();
        // An unmerged branch is salvaged, a ticket the map keeps back is
        // judged at once (ADR-0028), and an event already made decides it.
        let has_branch = self
            .parked
            .iter()
            .any(|head| head.ticket == id && !head.merged);
        if !self.open.contains(id)
            || has_branch
            || self.fleet_rows.kept_back.contains(id)
            || self.events.events.contains_key(&row.session)
        {
            return false;
        }
        let key = self.queue_key(id);
        let Ok(ticket) = TicketRef::parse(&key) else {
            return false;
        };
        let bumps = Bumps::in_state_dir(&self.state_dir);
        // A dry run counts the record it would write as written.
        let recorded = if self.dry_run {
            bumps.idle_launch(&ticket, at_ms, &row.session)
        } else {
            bumps.note_idle_launch(&ticket, at_ms, &row.session)
        };
        let launch = match recorded {
            Ok(launch) => launch,
            Err(error) => {
                self.warn(format!("idle launch of {key} not recorded: {error}"));
                return false;
            }
        };
        let restarts = launch.nth <= IDLE_RESTARTS;
        if launch.new {
            self.say_bump_kept(row, &key, launch.nth);
        }
        if restarts {
            self.ranks.restarting.insert(id.to_string());
        }
        restarts
    }

    fn say_bump_kept(&mut self, row: &LaunchRow, key: &str, nth: usize) {
        let next = if nth <= IDLE_RESTARTS {
            format!("starts again ({nth} of {IDLE_RESTARTS})")
        } else {
            format!("no restart after {nth}; judged as any ended launch")
        };
        let line = format!("bump kept {}: idle launch, {next}", row.ticket);
        self.report.say(line.clone());
        if self.dry_run {
            return;
        }
        if let Err(error) = pass_log(&self.own_dir, &line) {
            self.warn(format!("could not write pass.log: {error}"));
        }
        self.journal_bump(
            "ticket_bump_kept",
            key,
            &[("session", row.session.clone().into())],
        );
    }

    /// Puts the tickets of idle bumped launches in `ready`, where their bump
    /// ranks them. One due later waits for its date.
    pub(super) fn ready_restarting(&mut self) {
        for id in std::mem::take(&mut self.ranks.restarting) {
            if !self.evented.contains(&id)
                && !self.running.contains(&id)
                && !self.ready.contains(&id)
                && self.dues.later(&id).is_none()
            {
                self.ready.push(id);
            }
        }
    }
}
