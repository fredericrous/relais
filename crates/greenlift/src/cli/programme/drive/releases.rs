//! What a drive pass does with `waits_on`: refresh the stale answers, and
//! keep a ticket with an unmet condition out of everything it starts.

use super::super::waits::waiting_line;
use super::super::{programme_error, CliError};
use super::pass;
use super::Pass;
use greenlift_programme::programme::analysis::open_conditions;
use greenlift_programme::programme::analysis::{self, Standing};
use greenlift_programme::programme::claim;
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::load::Programme;
use greenlift_programme::programme::model::Status;
use greenlift_programme::programme::waits::{self, Due, ReleaseSource};
use std::collections::BTreeMap;
use std::path::Path;

/// Reads the stale conditions of the open tickets of `programmes`. A failure
/// is cached as unknown; one that cannot be cached comes back as a line to
/// say. It never fails the pass.
pub(super) fn refresh_stale<'a>(
    programmes: impl IntoIterator<Item = &'a Programme>,
    state_dir: &Path,
    source: &dyn ReleaseSource,
    now: i64,
) -> Vec<String> {
    let conditions: Vec<_> = programmes
        .into_iter()
        .flat_map(|programme| open_conditions(&programme.tickets))
        .collect();
    if conditions.is_empty() {
        return Vec::new();
    }
    let dir = waits::cache_dir(state_dir);
    let done = waits::refresh(&dir, conditions, source, Due::Stale, now);
    done.rows
        .iter()
        .filter_map(|row| row.write_failed.as_ref())
        .flat_map(|error| pass::drive_lines(&error.to_string()))
        .collect()
}

/// Why an open ticket waits on outside releases.
pub(super) enum Held {
    /// Its own unmet conditions, one line each.
    OwnWaits(Vec<String>),
    /// Only waiting tickets block it; the line names one of them.
    BehindWaiting(String),
}

/// The open tickets of one map that a condition holds, as the cache says.
#[derive(Default)]
pub(super) struct Awaiting {
    /// The tickets the pass starts nothing for, and why. A ticket that only
    /// waiting tickets block, directly or through others, is here too: a
    /// release, not a person, moves it.
    pub(super) held: BTreeMap<String, Held>,
    /// Those of them whose standing is waiting: nothing else holds them.
    pub(super) standing: Vec<String>,
}

impl Awaiting {
    pub(super) fn read(
        gate: &Gate,
        programme: &Programme,
        store: &claim::Store,
        state_dir: &Path,
        now: i64,
    ) -> Result<Self, CliError> {
        let cached = waits::load(&waits::cache_dir(state_dir));
        let mut held: BTreeMap<String, Held> = programme
            .tickets
            .values()
            .filter(|ticket| ticket.status == Status::Open)
            .filter_map(|ticket| {
                let unmet = analysis::unmet_waits(ticket, &cached);
                let lines: Vec<String> = unmet
                    .iter()
                    .map(|wait| waiting_line(&ticket.id, wait, now))
                    .collect();
                (!lines.is_empty()).then(|| (ticket.id.clone(), Held::OwnWaits(lines)))
            })
            .collect();
        if held.is_empty() {
            return Ok(Self::default());
        }
        let waiting = held.keys().cloned().collect();
        for (id, blocker) in analysis::blocked_behind(&programme.tickets, &waiting) {
            let line =
                format!("{id} is blocked behind {blocker}, which waits on an outside release");
            held.insert(id, Held::BehindWaiting(line));
        }
        let standing = programme
            .standings(gate, Some(store), &cached, now)
            .map_err(programme_error)?
            .into_iter()
            .filter(|(_, standing)| matches!(standing, Standing::Waiting(_)))
            .map(|(id, _)| id)
            .collect();
        Ok(Self { held, standing })
    }
}

impl Pass<'_> {
    /// Says why `id` waits, once, and counts it in the summary.
    pub(super) fn say_awaiting(&mut self, id: &str) {
        if !self.report.on_release.insert(id.to_string()) {
            return;
        }
        // A ticket behind a waiting one was said by `say_behind_waiting`.
        if let Some(Held::OwnWaits(lines)) = self.awaiting.get(id) {
            self.report.lines.extend(lines.iter().cloned());
        }
    }

    /// Says, without counting them as waiting, the tickets that only waiting
    /// tickets block: their standing is blocked, and no one else explains
    /// why nothing starts them.
    pub(super) fn say_behind_waiting(&mut self) {
        for held in self.awaiting.values() {
            if let Held::BehindWaiting(line) = held {
                self.report.lines.push(line.clone());
            }
        }
    }

    /// Drops from `ready` every ticket with an unmet condition, whichever
    /// route put it there: the frontier, a retry or a released branch. Its
    /// retry and release stay, for the pass that finds the condition met.
    pub(super) fn hold_back_awaiting(&mut self) {
        let held: Vec<String> = self
            .ready
            .iter()
            .filter(|id| self.awaiting.contains_key(*id))
            .cloned()
            .collect();
        self.ready.retain(|id| !self.awaiting.contains_key(id));
        for id in held {
            self.say_awaiting(&id);
        }
    }

    /// Whether the map has open tickets and each one waits on a release, so
    /// that there is nothing for a drained run to judge.
    pub(super) fn all_open_await(&self) -> bool {
        !self.open.is_empty() && self.open.iter().all(|id| self.awaiting.contains_key(id))
    }
}
