//! The ready tickets of a repository's programmes, in the order
//! `relais programme frontier` lists them (SPEC §31): shared by that
//! command and by the SessionStart hook, so the two never disagree about
//! which ticket comes first. Nothing here prints.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use chrono::NaiveDate;

use super::analysis::{age_secs, Holder, Standing};
use super::claim;
use super::load::{Found, Programme};
use super::model::{Mode, Status, Ticket};

/// Whether a ticket in this standing is ready: open and not blocked, in
/// flight or out of scope. The one place that says so.
pub fn is_ready(standing: &Standing) -> bool {
    matches!(standing, Standing::Frontier)
}

/// The ready tickets of `programme`, in ticket order.
pub fn ready_tickets<'a>(
    programme: &'a Programme,
    standings: &'a BTreeMap<String, Standing>,
) -> impl Iterator<Item = &'a Ticket> {
    programme
        .tickets
        .values()
        .filter(|ticket| standings.get(&ticket.id).is_some_and(is_ready))
}

/// Whether every ticket that blocks `ticket` is closed.
fn is_unblocked(programme: &Programme, ticket: &Ticket) -> bool {
    ticket.blocked_by.iter().all(|id| {
        programme
            .tickets
            .get(id)
            .is_some_and(|blocker| blocker.status == Status::Closed)
    })
}

/// The frontier's order: tickets with a due date first, soonest first, then
/// the undated ones; the sort is stable, so ties keep the tickets' id order.
pub fn order_frontier<T>(rows: &mut [T], due_of: impl Fn(&T) -> Option<NaiveDate>) {
    rows.sort_by_key(|row| {
        let due = due_of(row);
        (due.is_none(), due)
    });
}

/// Whether a due date has passed on `today`: the same day is still due.
pub fn is_overdue(due: NaiveDate, today: NaiveDate) -> bool {
    due < today
}

/// `[due YYYY-MM-DD] ` or `[overdue YYYY-MM-DD] `, empty when undated.
pub fn due_mark(due: Option<NaiveDate>, today: NaiveDate) -> String {
    match due {
        None => String::new(),
        Some(date) if is_overdue(date, today) => format!("[overdue {date}] "),
        Some(date) => format!("[due {date}] "),
    }
}

/// `5m`, `3h` or `2d`: the largest whole unit.
pub fn format_age(secs: u64) -> String {
    match secs {
        0..=3599 => format!("{}m", secs / 60),
        3600..=86399 => format!("{}h", secs / 3600),
        _ => format!("{}d", secs / 86400),
    }
}

/// The session that holds a ready ticket by a claim, and for how long.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldBy {
    pub holder: claim::Holder,
    pub age_secs: u64,
}

/// One ready ticket, and which programme (by position in [`Ready::found`])
/// it was read from. A ticket a claim holds is listed with `held` set, so a
/// session can see what it is passing over; a branch-held ticket is not
/// listed at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadyRow {
    pub programme: usize,
    pub slug: String,
    pub id: String,
    pub name: String,
    pub due: Option<NaiveDate>,
    /// Whether the ticket can be worked without the person.
    pub afk: bool,
    pub held: Option<HeldBy>,
}

/// Every ready ticket of some programmes, ordered, with the source each
/// programme was selected from kept beside it.
#[derive(Debug)]
pub struct Ready {
    pub found: Vec<Found>,
    pub rows: Vec<ReadyRow>,
    /// The directory of each programme that failed to load, in order.
    pub unreadable: Vec<PathBuf>,
    /// The slugs of the loaded programmes whose map has a `## Handoff`.
    pub handoffs: BTreeSet<String>,
    /// The slugs of the loaded programmes whose map is proposed: not listed
    /// as ready, named so the person can approve them.
    pub awaiting_approval: Vec<String>,
}

impl Ready {
    /// How many rows no claim holds.
    pub fn unheld_count(&self) -> usize {
        self.rows.iter().filter(|row| row.held.is_none()).count()
    }

    /// How many rows a claim holds.
    pub fn held_count(&self) -> usize {
        self.rows.len() - self.unheld_count()
    }
}

/// The ready tickets of `found`, which are expected in slug order: the
/// frontier of each loaded programme, due ones first across all of them,
/// then the undated by programme and id. A programme that does not load
/// is counted in [`Ready::unreadable`], never fatal; `unlisted` are the
/// directories of programmes that could not even be selected, which are
/// counted the same way, before the ones that failed to load.
pub fn ready(
    gate: &super::gitgate::Gate,
    found: Vec<Found>,
    unlisted: Vec<PathBuf>,
    claims: Option<&claim::Store>,
    now: i64,
) -> Ready {
    let mut rows = Vec::new();
    let mut unreadable = unlisted;
    let mut handoffs = BTreeSet::new();
    let mut awaiting_approval = Vec::new();
    let today = chrono::Local::now().date_naive();
    // Each load spawns several git processes (about 40 ms each); one thread
    // per programme keeps a repository with many programmes inside the
    // session-start deadline. The git processes they start are bounded by
    // the git gate (`super::gitgate`), sized from the open-file limit.
    // Results are read back in `found`'s order.
    let loads: Vec<_> = std::thread::scope(|scope| {
        let handles: Vec<_> = found
            .iter()
            .map(|one| {
                super::spawn_worker(scope, move || {
                    one.load(gate).and_then(|programme| {
                        programme
                            .standings(gate, claims, now)
                            .map(|s| (programme, s))
                    })
                })
            })
            .collect();
        handles.into_iter().map(|handle| handle.join()).collect()
    });
    for ((position, one), loaded) in found.iter().enumerate().zip(loads) {
        // A load that panicked counts as one that failed.
        match loaded.ok().and_then(Result::ok) {
            Some((programme, standings)) => {
                if programme.map.awaits_approval() {
                    awaiting_approval.push(one.slug.clone());
                }
                if programme.map.is_invalid() {
                    unreadable.push(one.dir());
                }
                if !programme.map.runnable() {
                    continue;
                }
                // A paused programme lists nothing ready, as one not runnable.
                if programme.paused(gate, today).is_some() {
                    continue;
                }
                if programme.handoff {
                    handoffs.insert(one.slug.clone());
                }
                for ticket in programme.tickets.values() {
                    let held = match standings.get(&ticket.id) {
                        Some(Standing::Frontier) => None,
                        Some(Standing::InFlight {
                            holder: Holder::Claim(hold),
                        }) if is_unblocked(&programme, ticket) => Some(HeldBy {
                            holder: hold.holder.clone(),
                            age_secs: age_secs(now, hold.since),
                        }),
                        Some(
                            Standing::InFlight { .. }
                            | Standing::Blocked(_)
                            | Standing::Held(_)
                            | Standing::Closed
                            | Standing::OutOfScope,
                        )
                        | None => continue,
                    };
                    rows.push(ReadyRow {
                        programme: position,
                        slug: one.slug.clone(),
                        id: ticket.id.clone(),
                        name: ticket.name.clone(),
                        due: ticket.due,
                        afk: ticket.mode == Mode::Afk,
                        held,
                    });
                }
            }
            None => unreadable.push(one.dir()),
        }
    }
    order_frontier(&mut rows, |row| row.due);
    Ready {
        found,
        rows,
        unreadable,
        handoffs,
        awaiting_approval,
    }
}

/// Whether a map has a `## Handoff` heading outside a fenced code block.
pub fn has_handoff(map_text: &str) -> bool {
    let mut fence: Option<(char, usize)> = None;
    for line in map_text.lines() {
        let trimmed = line.trim_start();
        let marker = trimmed.chars().next().filter(|c| *c == '`' || *c == '~');
        if let Some(marker) = marker {
            let run = trimmed.chars().take_while(|c| *c == marker).count();
            if run >= 3 && line.len() - trimmed.len() <= 3 {
                match fence {
                    None => fence = Some((marker, run)),
                    Some((open, width)) if open == marker && run >= width => fence = None,
                    Some(_) => {}
                }
                continue;
            }
        }
        if fence.is_none() && line.trim_end() == "## Handoff" {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_standing_is_not_ready() {
        assert!(!is_ready(&Standing::Held("x".into())));
        assert!(is_ready(&Standing::Frontier));
    }

    #[test]
    fn an_age_is_written_in_its_largest_whole_unit() {
        assert_eq!(format_age(0), "0m");
        assert_eq!(format_age(300), "5m");
        assert_eq!(format_age(10_800), "3h");
        assert_eq!(format_age(2 * 86_400 + 5), "2d");
    }

    #[test]
    fn a_handoff_heading_inside_a_fence_is_not_one() {
        assert!(has_handoff("# M\n\n## Handoff\n\ntext\n"));
        assert!(!has_handoff("# M\n\n```\n## Handoff\n```\n"));
        assert!(!has_handoff("# M\n\n~~~md\n## Handoff\n~~~\n"));
        assert!(has_handoff("```\nx\n```\n## Handoff\n"));
        assert!(!has_handoff("## Handoffs\n### Handoff\n"));
    }
}
