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
use std::cell::OnceCell;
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

/// Why the stranded entries were not read.
enum Unread {
    /// The git gate's budget cut the read; the pass fails for it.
    Cut,
    Failed(String),
}

impl Pass<'_> {
    /// The entries of `stranded.json` that stand. When it, or the branches,
    /// cannot be read, nothing is taken and no stranded key is pruned.
    pub(super) fn read_standing(&mut self) -> Stranded {
        let standing = self.standing();
        self.gate.note_cut_at("the stranded entries");
        standing.unwrap_or_else(|unread| {
            // A cut fails the pass at its end, which says it once; a signal
            // ends the pass as interrupted, which says that once.
            if let Unread::Failed(error) = unread {
                if !(self.interrupted)() {
                    let line = format!("stranded work not taken: {error}");
                    eprintln!("greenlift: {}: {line}", self.slug);
                    self.report.say(line);
                }
            }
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

    fn standing(&self) -> Result<Stranded, Unread> {
        let path = orchestrator::dir(&self.state_dir).join("stranded.json");
        let ledger = Ledger::load(&path).map_err(|error| Unread::Failed(error.to_string()))?;
        if ledger.repos.is_empty() {
            return Ok(Stranded::default());
        }
        let checkout = load::main_checkout(self.gate, &self.disk.repo_dir).map_err(|error| {
            if error.is_out_of_time() {
                Unread::Cut
            } else {
                Unread::Failed(error.to_string())
            }
        })?;
        let Some(name) = checkout.file_name() else {
            return Ok(Stranded::default());
        };
        let repo = name.to_string_lossy().into_owned();
        let Some(repository) = ledger.repos.get(&repo) else {
            return Ok(Stranded::default());
        };
        let tips = intake::branch_tips(&reap::RealProbes, &checkout).map_err(Unread::Failed)?;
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
        let driven = OnceCell::new();
        for one in &stranded.entries {
            if (self.interrupted)() {
                return;
            }
            let finishes = one.step == Step::NeedSession && self.finishes(&one.branch, &driven);
            // The signal may have stopped the listing `finishes` read.
            if (self.interrupted)() {
                return;
            }
            if !finishes {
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

    /// Whether this map finishes `branch`. `driven` holds the slugs of the
    /// repository's driven maps, read once and only by the `follow-ups` map;
    /// `None` inside when they are not all known, and then no other map's
    /// branch is taken.
    fn finishes(&self, branch: &str, driven: &OnceCell<Option<BTreeSet<String>>>) -> bool {
        match ticket_of(branch) {
            Some((slug, id)) if slug == self.slug => !self.open.contains(id),
            Some((slug, _)) => {
                self.slug == FOLLOW_UPS
                    && driven
                        .get_or_init(|| self.driven_slugs())
                        .as_ref()
                        .is_some_and(|slugs| !slugs.contains(slug))
            }
            None => self.slug == FOLLOW_UPS,
        }
    }

    /// The repository's approved or standing, unpaused maps. A map that cannot
    /// be read counts as driven, so its branches wait for a pass that reads it;
    /// `None` when the maps cannot all be listed (a failed listing, or a
    /// worktree or origin's view skipped), since a map missing from the set would
    /// hand its branches to `follow-ups`.
    fn driven_slugs(&self) -> Option<BTreeSet<String>> {
        let (driven, lines) = self.driven_maps();
        for line in lines {
            eprintln!("{line}");
        }
        driven
    }

    /// [`Self::driven_slugs`], with the lines it has for stderr: none once the
    /// gate was cut or a signal came, so a cut read is never a map's error.
    fn driven_maps(&self) -> (Option<BTreeSet<String>>, Vec<String>) {
        let listed = match load::programmes_of(self.gate, &self.disk.repo_dir) {
            Ok(listed) => listed,
            Err(error) => {
                self.gate.note_cut_at("the driven maps");
                let said = !error.is_out_of_time() && !error.is_interrupted();
                let lines = if said {
                    prefixed(self.slug, &error.to_string())
                } else {
                    Vec::new()
                };
                return (None, lines);
            }
        };
        let notes = listed
            .notes
            .iter()
            .flat_map(|note| prefixed(self.slug, note));
        // Each unreadable map has one note or one out-of-files entry, and is
        // counted as driven below. A note beyond those is a worktree skipped or
        // origin's view not read: a map may be missing from the set.
        let extra = listed.notes.len() + listed.out_of_files.len() > listed.unreadable.len();
        if extra {
            self.gate.note_cut_at("the driven maps");
            let mut lines = Vec::new();
            if !self.gate.was_cut() && !(self.interrupted)() {
                lines.extend(notes);
                lines.push(format!(
                    "greenlift: {}: not every map was listed; other maps' stranded branches wait",
                    self.slug
                ));
            }
            return (None, lines);
        }
        let today = chrono::Local::now().date_naive();
        let unread: Vec<String> = listed
            .unreadable
            .iter()
            .filter_map(|dir| dir.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        let mut failed = Vec::new();
        let mut at_work = Vec::new();
        for found in &listed.found {
            let driven = match load_listed(self.gate, found) {
                Ok(programme) => {
                    matches!(
                        programme.map.status(),
                        Some(MapStatus::Approved | MapStatus::Standing)
                    ) && programme.paused(self.gate, today).is_none()
                }
                Err(error) => {
                    let text = format!(
                        "map {} cannot be read, its branches wait: {error}",
                        found.slug
                    );
                    failed.extend(prefixed(self.slug, &text));
                    true
                }
            };
            if driven {
                at_work.push(found.slug.clone());
            }
        }
        let driven = unread.into_iter().chain(at_work).collect();
        // A pause that could not be read looks like a held map, whose
        // branches would be handed over.
        self.gate.note_cut_at("the driven maps");
        if self.gate.was_cut() {
            return (None, Vec::new());
        }
        let mut lines: Vec<String> = notes.chain(failed).collect();
        // Asked only with something to say: each ask is a poll of the signal.
        if !lines.is_empty() && (self.interrupted)() {
            lines.clear();
        }
        (Some(driven), lines)
    }
}

/// Each line of `text` as a stderr line of the pass over map `slug`. An error can
/// span lines, as git's stderr or a path does. Blank lines are dropped, and a bare
/// carriage return ends a line, or a terminal would write over the prefix.
fn prefixed(slug: &str, text: &str) -> Vec<String> {
    text.split(['\n', '\r'])
        .filter(|line| !line.trim().is_empty())
        .map(|line| format!("greenlift: {slug}: {line}"))
        .collect()
}

#[cfg(test)]
mod tests;
