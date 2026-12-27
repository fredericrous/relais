use super::{
    Entry, EventKind, RearmFilter, Rerun, RerunRefusal, RunSeen, RunState, TicketHolds,
    STRANDED_PREFIX,
};
use greenlift_core::fsutil::write_atomic_with_mode;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

/// The `events.json` of one programme.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Store {
    pub events: BTreeMap<String, Entry>,
    /// What the budget brownout (t28) remembers between passes.
    #[serde(default, skip_serializing_if = "BudgetMemo::is_empty")]
    pub budget: BudgetMemo,
    /// Tickets released, by the person with `rearm --held` (f280) or by a
    /// pass for an event run refused a host place, each with the Unix second
    /// of the release: the launches it covers ([`Store::covers`]) no longer
    /// pin the ticket to their events. The pass that launches the ticket
    /// removes it.
    /// An older greenlift that rewrites the store drops it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub released: BTreeMap<String, i64>,
    /// What the cluster starts (t58) remember between passes. An older
    /// greenlift that rewrites the store drops it.
    #[serde(default, skip_serializing_if = "ClusterMemo::is_empty")]
    pub cluster: ClusterMemo,
    /// Each ticket's launches that ended on a connection error, in a row. An
    /// older greenlift that rewrites the store drops it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub interrupted: BTreeMap<String, Interrupted>,
    /// Each ticket's recorded holds. An older greenlift that rewrites the
    /// store drops them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    // Counted per host: one host drives a map. A second tick would need the
    // counts on the shared primary.
    pub holds: BTreeMap<String, TicketHolds>,
}

/// How many launches of one ticket in a row may end on a connection error
/// before one of them is judged by an `ended` event.
pub const INTERRUPTED_MAX: u32 = 25;

/// A ticket's run of launches cut off by the network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Interrupted {
    /// The last one counted.
    pub session: String,
    pub count: u32,
}

/// What a pass does with a launch that ended on a connection error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interruption {
    /// Start the ticket again, with no event.
    Relaunch,
    /// Too many in a row: an `ended` event judges it.
    Judge,
}

/// The cluster starts' memory in a programme's store. An entry leaves with
/// its closed ticket or its unlisted session.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClusterMemo {
    /// The UTC day a cluster start of each ticket last failed.
    #[serde(default)]
    pub failed: BTreeMap<String, String>,
    /// The pull requests asked to ship, by the session that reported them.
    #[serde(default)]
    pub ships: BTreeMap<String, ShipMemo>,
}

impl ClusterMemo {
    pub fn is_empty(&self) -> bool {
        self.failed.is_empty() && self.ships.is_empty()
    }
}

/// One session's pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipMemo {
    /// Unix seconds.
    pub first_asked: i64,
    pub last_asked: i64,
    /// `None` while it waits.
    #[serde(default)]
    pub outcome: Option<ShipOutcome>,
}

/// How asking a pull request to ship ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShipOutcome {
    /// Merged: the pull request's URL.
    Merged(String),
    /// Refused: the held event's detail.
    Refused(String),
}

/// The budget's memory in a programme's store.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetMemo {
    /// Tickets whose newest launch reported `HELD budget`.
    #[serde(default)]
    pub held: BTreeMap<String, BudgetHold>,
    /// `<day> <kind> <ticket>` of each once-a-day line already written.
    #[serde(default)]
    pub said: BTreeSet<String>,
}

impl BudgetMemo {
    pub fn is_empty(&self) -> bool {
        self.held.is_empty() && self.said.is_empty()
    }

    /// Whether `<kind>` for `ticket` is still to be said today; marks it.
    pub fn first_today(&mut self, day: &str, kind: &str, ticket: &str) -> bool {
        self.said.retain(|key| key.starts_with(day));
        self.said.insert(format!("{day} {kind} {ticket}"))
    }
}

/// A ticket held on the budget: the session that said so, the UTC day the
/// pass first saw it, and whether the ticket was already relaunched once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetHold {
    pub session: String,
    pub day: String,
    #[serde(default)]
    pub relaunched: bool,
}

/// What a pass does with a launch that reported `HELD budget`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HoldStep {
    /// Leave the ticket until a later UTC day; `first` when this pass is
    /// the first to see the hold (it writes one `budget_held` line).
    Wait { first: bool },
    /// A later day: start the ticket again, on its branch.
    Relaunch,
    /// The relaunch was held on the budget too: an ordinary `held` event.
    Judge,
}

/// The step for a `HELD budget` launch of `session`, given the ticket's
/// remembered hold, on UTC `today`; and the hold to remember (`None` to
/// forget it).
pub fn budget_hold(
    mark: Option<&BudgetHold>,
    session: &str,
    today: &str,
) -> (HoldStep, Option<BudgetHold>) {
    match mark {
        Some(mark) if mark.session != session && mark.relaunched => (HoldStep::Judge, None),
        Some(mark) if mark.session == session => {
            if mark.relaunched || mark.day.as_str() < today {
                let next = BudgetHold {
                    relaunched: true,
                    ..mark.clone()
                };
                (HoldStep::Relaunch, Some(next))
            } else {
                (HoldStep::Wait { first: false }, Some(mark.clone()))
            }
        }
        _ => (
            HoldStep::Wait { first: true },
            Some(BudgetHold {
                session: session.to_string(),
                day: today.to_string(),
                relaunched: false,
            }),
        ),
    }
}

impl Store {
    /// Counts `session`, once, as a launch of `ticket` cut off by the network.
    pub fn interrupt(&mut self, ticket: &str, session: &str) -> Interruption {
        let run = self
            .interrupted
            .entry(ticket.to_string())
            .or_insert_with(|| Interrupted {
                session: String::new(),
                count: 0,
            });
        if run.session != session {
            run.session = session.to_string();
            run.count = run.count.saturating_add(1);
        }
        if run.count < INTERRUPTED_MAX {
            Interruption::Relaunch
        } else {
            Interruption::Judge
        }
    }

    /// Records that `ticket` was released at `now`, by the person or for a
    /// refused host place; false when it was already released (the earlier
    /// release stands).
    pub fn release(&mut self, ticket: &str, now: i64) -> bool {
        if self.released.contains_key(ticket) {
            return false;
        }
        self.released.insert(ticket.to_string(), now);
        // The release wins: the ticket starts again with no judgement.
        for entry in self.events.values_mut() {
            if entry.ticket.as_deref() == Some(ticket) {
                entry.rerun = false;
            }
        }
        true
    }

    /// The key of `ticket`'s newest event when that event is held, else why
    /// `rearm --rerun` refuses it.
    pub fn held_event(&self, ticket: &str) -> Result<&str, RerunRefusal> {
        let (key, entry) = self
            .events
            .iter()
            .filter(|(_, entry)| entry.ticket.as_deref() == Some(ticket))
            .max_by_key(|(_, entry)| entry.started_at)
            .ok_or(RerunRefusal::NoEvent)?;
        if self.released.contains_key(ticket) {
            return Err(RerunRefusal::Released);
        }
        if entry.is_held() {
            Ok(key)
        } else {
            Err(RerunRefusal::NotHeld)
        }
    }

    /// Marks `ticket`'s newest event, when it is held, for one more
    /// judgement run by the next pass (f221).
    pub fn rerun(&mut self, ticket: &str) -> Result<Rerun, RerunRefusal> {
        let key = self.held_event(ticket)?.to_string();
        let entry = self.events.get_mut(&key).ok_or(RerunRefusal::NoEvent)?;
        if entry.rerun {
            return Ok(Rerun::Already(key));
        }
        entry.rerun = true;
        Ok(Rerun::Marked(key))
    }

    /// The stranded events being judged again (f221), by key. A stranded
    /// run may have written a `held:` Handoff, which makes no stranded event,
    /// so the pass asks this before it leaves such a branch out.
    pub fn stranded_judged_again(&self, seen: &dyn Fn(&Entry) -> RunSeen) -> BTreeSet<String> {
        self.events
            .iter()
            .filter(|(key, entry)| key.starts_with(STRANDED_PREFIX) && entry.is_judged_again(seen))
            .map(|(key, _)| key.clone())
            .collect()
    }

    /// The tickets `rearm --rerun` can mark, sorted.
    pub fn rerunnable_tickets(&self) -> Vec<String> {
        self.held_tickets()
            .into_iter()
            .filter(|ticket| self.held_event(ticket).is_ok())
            .collect()
    }

    /// Whether a release of `ticket` covers the launch of `session` started
    /// at `launched_at`: it started before the release, or in the release's
    /// second with an event already held for `session`, so a pass saw it end
    /// before the release. A launch with no time is an old record, so
    /// it is covered.
    pub fn covers(&self, ticket: &str, launched_at: Option<i64>, session: &str) -> bool {
        self.released.get(ticket).is_some_and(|released| {
            launched_at.is_none_or(|at| {
                at < *released || (at == *released && self.events.contains_key(session))
            })
        })
    }

    /// Whether a `Held` or `Ended` event entry names `ticket` (stranded
    /// entries included): the tickets `rearm --held` may release. A `Done`
    /// entry's fold is never released.
    pub fn holds_ticket(&self, ticket: &str) -> bool {
        self.held_entries()
            .any(|entry| entry.ticket.as_deref() == Some(ticket))
    }

    /// The tickets a `Held` or `Ended` event entry names, sorted and
    /// deduplicated.
    pub fn held_tickets(&self) -> Vec<String> {
        let tickets: BTreeSet<String> = self
            .held_entries()
            .filter_map(|entry| entry.ticket.clone())
            .collect();
        tickets.into_iter().collect()
    }

    pub(super) fn held_entries(&self) -> impl Iterator<Item = &Entry> {
        self.events
            .values()
            .filter(|entry| matches!(entry.kind, EventKind::Held | EventKind::Ended))
    }

    /// Puts each given-up entry that `filter` selects back to pending with its
    /// attempts reset, and returns `(key, ticket)` of each. The entry keeps its
    /// last session, which the next pass reads as a failed run and replaces.
    pub fn rearm(&mut self, filter: &RearmFilter) -> Vec<(String, Option<String>)> {
        let mut done = Vec::new();
        for (key, entry) in &mut self.events {
            // Only an event whose give-up was reported: one whose attempts are
            // spent but not yet said is reported by the next pass first.
            let selected = entry.failed_said
                && filter.from.is_none_or(|from| entry.started_at >= from)
                && filter.to.is_none_or(|to| entry.started_at < to)
                && filter
                    .ticket
                    .as_ref()
                    .is_none_or(|ticket| entry.ticket.as_ref() == Some(ticket));
            if selected {
                entry.state = RunState::Pending;
                entry.attempts = 0;
                entry.network_retries = 0;
                entry.failed_said = false;
                done.push((key.clone(), entry.ticket.clone()));
            }
        }
        done
    }

    /// Reads the store: an absent file is empty, a corrupt one an error
    /// (a pass that cannot trust it starts nothing).
    pub fn read(path: &Path) -> io::Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).map_err(io::Error::other),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    /// Writes it atomically: a temp file in the directory, then a rename.
    pub fn write(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        write_atomic_with_mode(path, &text, Some(0o600))
    }
}

/// The sessions of the model runs started at or after `since`, in every
/// programme's store, for the spend ceiling. The flag is false when a store
/// could not be read, so a sum over the list is then a lower bound.
pub fn run_sessions_since(state_dir: &Path, since: i64) -> (Vec<String>, bool) {
    let entries = match std::fs::read_dir(dir(state_dir)) {
        Ok(entries) => entries,
        Err(error) => return (Vec::new(), error.kind() == io::ErrorKind::NotFound),
    };
    let mut sessions = Vec::new();
    let mut complete = true;
    for entry in entries {
        let Ok(entry) = entry else {
            complete = false;
            continue;
        };
        match Store::read(&entry.path().join("events.json")) {
            Ok(store) => sessions.extend(
                store
                    .events
                    .into_values()
                    .flat_map(|run| {
                        std::iter::once((run.session, run.started_at)).chain(
                            run.earlier
                                .into_iter()
                                .map(|past| (past.session, past.started_at)),
                        )
                    })
                    .filter(|(_, at)| *at >= since)
                    .map(|(session, _)| session),
            ),
            // The lock files beside the directories are not stores.
            Err(error) if error.kind() == io::ErrorKind::NotADirectory => {}
            Err(_) => complete = false,
        }
    }
    (sessions, complete)
}

/// `<state>/drive`.
pub fn dir(state_dir: &Path) -> PathBuf {
    state_dir.join("drive")
}

/// `<state>/drive/_roots`: the store of the runs the tick starts for root
/// sessions (t21). It sits among the programmes' stores, so
/// [`run_sessions_since`] counts its runs toward the spend ceiling; the `_`
/// keeps it apart from any `<repo key>-<slug>` stem.
pub fn roots_dir(state_dir: &Path) -> PathBuf {
    dir(state_dir).join("_roots")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_twenty_fifth_interrupted_session_in_a_row_is_judged() {
        let mut store = Store::default();
        for n in 1..25 {
            let session = format!("s{n}");
            assert_eq!(store.interrupt("t1", &session), Interruption::Relaunch);
            assert_eq!(
                store.interrupt("t1", &session),
                Interruption::Relaunch,
                "read again, counted once"
            );
        }
        assert_eq!(store.interrupt("t1", "s25"), Interruption::Judge);
        store.interrupted.remove("t1");
        assert_eq!(store.interrupt("t1", "s26"), Interruption::Relaunch);
    }
}
