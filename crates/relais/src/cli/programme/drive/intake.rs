//! The pass takes what the stranded pass left for a session: a ticket
//! branch's `ended` event at once, and a `finish` event for every other
//! branch (docs/plans/2026-12-24-tick-finishes-stranded-work.md).

use super::super::check::load_listed;
use super::Pass;
use greenlift_programme::programme::drive::{self, Decision, Event, EventKind};
use greenlift_programme::programme::load::{self, RefHead};
use greenlift_programme::programme::model::MapStatus;
use greenlift_programme::programme::orchestrator;
use greenlift_programme::programme::reap;
use greenlift_programme::programme::stranded::intake::{self, Standing};
use greenlift_programme::programme::stranded::ledger::Ledger;
use greenlift_programme::programme::stranded::probe::ticket_of;
use greenlift_programme::programme::stranded::Step;
use std::collections::BTreeSet;

/// The map that takes the branches no other driven map of the repository does.
const FOLLOW_UPS: &str = "follow-ups";
/// A hold or a wait the stranded pass judged longer ago than this no longer
/// mutes t46's 24 h rule: the repository may not have been read since.
const JUDGED_FRESH_SECS: i64 = 24 * 60 * 60;

/// The standing entries of one repository, under the name the ledger keys it
/// by.
#[derive(Default)]
pub(super) struct Stranded {
    repo: String,
    entries: Vec<Standing>,
    /// The stranded pass read the repository within [`JUDGED_FRESH_SECS`].
    fresh: bool,
}

impl Pass<'_> {
    /// The entries of `stranded.json` that stand. When it, or the branches,
    /// cannot be read, nothing is taken and no stranded key is pruned.
    pub(super) fn read_standing(&mut self) -> Stranded {
        self.standing().unwrap_or_else(|error| {
            let line = format!("stranded work not taken: {error}");
            eprintln!("relais: {}: {line}", self.slug);
            self.report.say(line);
            let kept = self
                .events
                .events
                .keys()
                .filter(|key| key.starts_with(drive::STRANDED_PREFIX))
                .cloned();
            self.listed.extend(kept);
            Stranded::default()
        })
    }

    fn standing(&self) -> Result<Stranded, String> {
        let path = orchestrator::dir(&self.state_dir).join("stranded.json");
        let ledger = Ledger::load(&path).map_err(|error| error.to_string())?;
        if ledger.repos.is_empty() {
            return Ok(Stranded::default());
        }
        let checkout = load::main_checkout(self.gate, &self.disk.repo_dir)
            .map_err(|error| error.to_string())?;
        let Some(name) = checkout.file_name() else {
            return Ok(Stranded::default());
        };
        let repo = name.to_string_lossy().into_owned();
        let Some(repository) = ledger.repos.get(&repo) else {
            return Ok(Stranded::default());
        };
        let tips = intake::branch_tips(&reap::Real, &checkout)?;
        let entries = intake::standing(repository, &tips);
        let fresh = repository
            .last_success
            .is_some_and(|at| self.now.saturating_sub(at) < JUDGED_FRESH_SECS);
        Ok(Stranded {
            repo,
            entries,
            fresh,
        })
    }

    /// The `ended` event a parked ticket head makes now: at once when its
    /// entry needs a session, none while it is held or waits and the
    /// repository was read within a day, else by the 24 h rule.
    pub(super) fn parked_event(&self, head: &RefHead, stranded: &Stranded) -> Option<Event> {
        let branch = format!("prog/{}/{}", self.slug, head.ticket);
        let entry = stranded.entries.iter().find(|one| one.branch == branch);
        match entry.map(|one| (one.step, one.reason.as_str())) {
            Some((Step::NeedSession, reason)) => Some(drive::parked_event(head, reason)),
            Some((Step::Hold | Step::Wait, _)) if stranded.fresh => None,
            Some((
                Step::Hold
                | Step::Wait
                | Step::Leave
                | Step::Report
                | Step::Push
                | Step::OpenPr
                | Step::Rerun
                | Step::RebaseAndLand
                | Step::Merge,
                _,
            ))
            | None => {
                let launched = self
                    .over
                    .iter()
                    .filter(|(_, ticket, _)| *ticket == head.ticket)
                    .map(|(_, _, at)| *at)
                    .max();
                drive::stranded_event(head, launched, self.now)
            }
        }
    }

    /// One `finish` event per branch of this map's that needs a session and is
    /// no open ticket's, the longest seen first. Every standing head's key
    /// stays listed, so it makes one event for good.
    pub(super) fn add_finish_events(&mut self, stranded: &Stranded) {
        for one in &stranded.entries {
            self.listed
                .insert(drive::finish_key(&one.branch, &one.head));
        }
        let mut driven = None;
        for one in &stranded.entries {
            if one.step != Step::NeedSession || !self.finishes(&one.branch, &mut driven) {
                continue;
            }
            let event = Event {
                key: drive::finish_key(&one.branch, &one.head),
                kind: EventKind::Finish,
                ticket: None,
                detail: drive::finish_detail(
                    &stranded.repo,
                    &one.branch,
                    &one.head,
                    one.pr,
                    &one.reason,
                ),
            };
            if self.decide(&event.key) == Decision::Skip {
                self.say_given_up(&event.key);
            } else {
                self.pending.push(event);
            }
        }
    }

    /// Whether this map finishes `branch`. `driven` caches the slugs of the
    /// repository's driven maps, read only by the `follow-ups` map; `None`
    /// inside when no map of the repository could be listed, and then no
    /// other map's branch is taken.
    fn finishes(&self, branch: &str, driven: &mut Option<Option<BTreeSet<String>>>) -> bool {
        match ticket_of(branch) {
            Some((slug, id)) if slug == self.slug => !self.open.contains(id),
            Some((slug, _)) => {
                self.slug == FOLLOW_UPS
                    && driven
                        .get_or_insert_with(|| self.driven_slugs())
                        .as_ref()
                        .is_some_and(|slugs| !slugs.contains(slug))
            }
            None => self.slug == FOLLOW_UPS,
        }
    }

    /// The repository's approved or standing, unpaused maps. A map that cannot
    /// be read counts as driven, so its branches wait for a pass that reads it;
    /// `None` when not even the directory of maps can be listed.
    fn driven_slugs(&self) -> Option<BTreeSet<String>> {
        let repo_dir = &self.disk.repo_dir;
        let listed = match load::programmes_of(self.gate, repo_dir) {
            Ok(listed) => listed,
            Err(error) => {
                eprintln!("relais: {}: {error}", self.slug);
                // Nothing is known of any map: every one on disk counts.
                let maps = repo_dir.join("docs/programmes");
                let entries = match maps.read_dir() {
                    Ok(entries) => entries,
                    Err(cause) => {
                        eprintln!("relais: {}: {}: {cause}", self.slug, maps.display());
                        return None;
                    }
                };
                let mut slugs = BTreeSet::new();
                for entry in entries {
                    match entry {
                        Ok(entry) => {
                            slugs.insert(entry.file_name().to_string_lossy().into_owned());
                        }
                        Err(cause) => {
                            eprintln!("relais: {}: {}: {cause}", self.slug, maps.display());
                            return None;
                        }
                    }
                }
                return Some(slugs);
            }
        };
        let today = chrono::Local::now().date_naive();
        let unread = listed
            .unreadable
            .iter()
            .chain(&listed.out_of_files)
            .filter_map(|dir| dir.file_name())
            .map(|name| name.to_string_lossy().into_owned());
        let at_work = listed.found.iter().filter(|found| {
            load_listed(self.gate, found).map_or(true, |programme| {
                matches!(
                    programme.map.status(),
                    Some(MapStatus::Approved | MapStatus::Standing)
                ) && programme.paused(self.gate, today).is_none()
            })
        });
        Some(
            unread
                .chain(at_work.map(|found| found.slug.clone()))
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests;
