//! Pure judgement over parsed tickets: where each stands, and what is
//! wrong between them. No filesystem, no git: the branches that work
//! tickets and the repositories that exist arrive as values.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::claim::rules::Hold;
use super::ids::Reservation;
use chrono::NaiveDate;

use super::model::{
    AnchorItem, AnchorKind, MapDoc, MapMetadata, MapStatus, Mode, Problem, Status, Ticket,
    HOLD_REVIEW_DAYS, MAP_FILE,
};
use super::waits::{Answer, ReleaseCondition, Wait, Waits};
use super::words::word_pair;

/// Where a ticket stands against the others and the branches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    /// Open, every blocker closed, no branch works it.
    Frontier,
    /// Open, and these tickets (not closed, or not there) block it.
    Blocked(Vec<String>),
    /// Open and unblocked, but these outside conditions are not met.
    Waiting(Vec<WaitView>),
    /// Open, and a branch or a live claim holds it.
    InFlight {
        holder: Holder,
    },
    /// Open and unblocked, and a hold keeps it (a `held:` line under its
    /// `## Handoff`, or a `held_on` ticket not closed) until its review-by
    /// day.
    Held(TicketHold),
    /// Open, and held past its review-by day, or by a hold that waits on the
    /// person: it waits on a decision (renew `held_until`, lift the hold, or
    /// close it). Never ready, and never released by itself.
    Review(TicketHold),
    Closed,
    OutOfScope,
}

/// What holds a ticket that stands [`Standing::Held`] or
/// [`Standing::Review`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TicketHold {
    /// The reason of its `held:` line, when it has one.
    pub reason: Option<String>,
    /// Its `held_on` tickets that do not read closed.
    pub on: Vec<OpenCause>,
    /// When the hold is reviewed.
    pub review: ReviewBy,
}

impl TicketHold {
    /// The free-text reason, then `on <label>, …` for its open `held_on`
    /// tickets, in one line.
    pub fn summary(&self) -> String {
        let labels: Vec<String> = self.on.iter().map(OpenCause::line).collect();
        let on = (!labels.is_empty()).then(|| format!("on {}", labels.join(", ")));
        match (&self.reason, on) {
            (Some(reason), Some(on)) => format!("{reason}; {on}"),
            (Some(reason), None) => reason.clone(),
            (None, Some(on)) => on,
            (None, None) => String::new(),
        }
    }

    /// Whether the hold waits on the person (`held: person: …`).
    pub fn person(&self) -> bool {
        matches!(self.review, ReviewBy::Person)
    }

    /// The review-by day, when there is one.
    pub fn review_by(&self) -> Option<NaiveDate> {
        match self.review {
            ReviewBy::Day(day) => Some(day),
            ReviewBy::Person | ReviewBy::Unreadable(_) => None,
        }
    }
}

/// A `held_on` ticket that does not read closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenCause {
    /// `<repo>:<slug>/<id>`.
    pub label: String,
    /// Why it could not be read, when that is what keeps the hold.
    pub unreadable: Option<String>,
}

impl OpenCause {
    /// The label, and why it could not be read.
    pub fn line(&self) -> String {
        match &self.unreadable {
            Some(why) => format!("{} (cannot be read: {why})", self.label),
            None => self.label.clone(),
        }
    }
}

/// When a hold is reviewed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewBy {
    /// The hold covers this day; it is reviewed from the next one.
    Day(NaiveDate),
    /// It waits on the person: reviewed at once.
    Person,
    /// No `held_until`, and the day of the hold could not be read: reviewed
    /// at once, never left to renew by itself.
    Unreadable(String),
}

/// What a held ticket's hold rests on, read by the caller from git.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldFacts {
    /// Its `held_on` entries that do not read closed.
    pub open: Vec<OpenCause>,
    /// The day of the commit that last changed the hold; `Err` says why it
    /// could not be read.
    pub since: Result<NaiveDate, String>,
}

/// The facts of every held ticket, and the day they are judged on. A held
/// ticket with no facts reads every `held_on` entry as open and its hold as
/// made today: it fails closed and is not reviewed early.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holds {
    pub today: NaiveDate,
    pub facts: BTreeMap<String, HoldFacts>,
}

impl Holds {
    /// No facts read, judged on `today`.
    pub fn none(today: NaiveDate) -> Self {
        Self {
            today,
            facts: BTreeMap::new(),
        }
    }

    /// What holds `ticket`, and whether it is due for review; `None` when
    /// nothing does (no hold, or every `held_on` ticket closed and no
    /// `held:` line).
    pub fn of(&self, ticket: &Ticket) -> Option<(TicketHold, bool)> {
        if !ticket.has_hold() {
            return None;
        }
        let facts = self.facts.get(&ticket.id);
        let on = match facts {
            Some(facts) => facts.open.clone(),
            None => ticket
                .held_on
                .iter()
                .map(|cause| OpenCause {
                    label: cause.label(),
                    unreadable: None,
                })
                .collect(),
        };
        if ticket.handoff_held.is_none() && on.is_empty() {
            return None;
        }
        let review = if ticket.holds_for_person() {
            ReviewBy::Person
        } else if let Some(day) = ticket.held_until {
            ReviewBy::Day(day)
        } else {
            match facts.map(|facts| &facts.since) {
                Some(Ok(since)) => ReviewBy::Day(*since + chrono::Duration::days(HOLD_REVIEW_DAYS)),
                Some(Err(why)) => ReviewBy::Unreadable(why.clone()),
                None => ReviewBy::Day(self.today + chrono::Duration::days(HOLD_REVIEW_DAYS)),
            }
        };
        let due = match review {
            ReviewBy::Day(day) => self.today > day,
            ReviewBy::Person | ReviewBy::Unreadable(_) => true,
        };
        Some((
            TicketHold {
                reason: ticket.handoff_held.clone(),
                on,
                review,
            },
            due,
        ))
    }
}

/// One condition a waiting ticket is not yet past.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitView {
    pub condition: String,
    pub state: WaitState,
    /// When the cached answer was read; `None` when there is none.
    pub checked_unix: Option<i64>,
}

/// Why a condition does not count as met.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaitState {
    Unmet {
        latest: Option<String>,
    },
    Unknown {
        reason: String,
    },
    NotChecked,
    /// The entry is not a condition: the ticket needs fixing.
    Invalid,
}

/// The conditions of `ticket` that `waits` does not show as met.
pub fn unmet_waits(ticket: &Ticket, waits: &Waits) -> Vec<WaitView> {
    ticket
        .waits_on
        .iter()
        .filter_map(|wait| {
            let (state, checked_unix) = match wait {
                Wait::Invalid { .. } => (WaitState::Invalid, None),
                Wait::GithubRelease(condition) => match waits.get(condition.text()) {
                    None => (WaitState::NotChecked, None),
                    Some(entry) => {
                        let state = match &entry.answer {
                            Answer::Met { .. } => return None,
                            Answer::Unmet { latest } => WaitState::Unmet {
                                latest: latest.clone(),
                            },
                            Answer::Unknown { reason } => WaitState::Unknown {
                                reason: reason.clone(),
                            },
                        };
                        (state, Some(entry.checked_unix))
                    }
                },
            };
            Some(WaitView {
                condition: wait.text().to_string(),
                state,
                checked_unix,
            })
        })
        .collect()
}

/// What holds an in-flight ticket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Holder {
    /// A `prog/<slug>/<id>` branch works it; its tip was committed at that
    /// Unix time.
    Branch {
        branch: String,
        last_commit_unix: i64,
    },
    /// A live claim file holds it.
    Claim(Hold),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub open: usize,
    pub frontier: usize,
    pub blocked: usize,
    pub waiting: usize,
    pub in_flight: usize,
    pub held: usize,
    pub closed: usize,
    pub out_of_scope: usize,
}

pub fn branch_name(slug: &str, id: &str) -> String {
    format!("prog/{slug}/{id}")
}

/// Seconds since a branch tip was committed, never negative: a committer
/// date in the future reads as 0.
pub fn age_secs(now_unix: i64, last_commit_unix: i64) -> u64 {
    u64::try_from(now_unix.saturating_sub(last_commit_unix)).unwrap_or(0)
}

/// Every ticket's standing. `working` maps the ids that a
/// `prog/<slug>/<id>` branch works to the latest committer date (Unix
/// seconds) among that branch's local and `origin` refs; `claims` maps the
/// ids that a live claim holds; `waits` holds the cached answers to
/// `waits_on`. All arrive as values, read by the caller. A branch wins over a
/// claim, and either wins over blockers, because it is the stronger fact
/// about the ticket; a hold due for review wins over a branch with no live
/// claim, so a held branch's rot surfaces. Blockers win over a hold due for
/// review, that over unmet waits, and those over a hold not yet due. `holds`
/// carries what each hold rests on.
pub fn standings(
    tickets: &BTreeMap<String, Ticket>,
    slug: &str,
    working: &BTreeMap<String, i64>,
    claims: &BTreeMap<String, Hold>,
    holds: &Holds,
    waits: &Waits,
) -> BTreeMap<String, Standing> {
    tickets
        .values()
        .map(|ticket| {
            let standing = match ticket.status {
                Status::Closed => Standing::Closed,
                Status::OutOfScope => Standing::OutOfScope,
                Status::Open => match (
                    working.get(&ticket.id),
                    claims.get(&ticket.id),
                    holds.of(ticket),
                ) {
                    (Some(_), None, Some((by, true))) => Standing::Review(by),
                    (Some(last_commit_unix), _, _) => Standing::InFlight {
                        holder: Holder::Branch {
                            branch: branch_name(slug, &ticket.id),
                            last_commit_unix: *last_commit_unix,
                        },
                    },
                    (None, Some(hold), _) => Standing::InFlight {
                        holder: Holder::Claim(hold.clone()),
                    },
                    (None, None, held) => {
                        let blockers: Vec<String> = ticket
                            .blocked_by
                            .iter()
                            .filter(|id| tickets.get(*id).map(|t| t.status) != Some(Status::Closed))
                            .cloned()
                            .collect();
                        let waiting = unmet_waits(ticket, waits);
                        match (blockers.is_empty(), held, waiting.is_empty()) {
                            (false, _, _) => Standing::Blocked(blockers),
                            // A hold due for review asks the person whatever
                            // the release does: an invalid entry never ships.
                            (true, Some((by, true)), _) => Standing::Review(by),
                            (true, _, false) => Standing::Waiting(waiting),
                            (true, Some((by, false)), true) => Standing::Held(by),
                            (true, None, true) => Standing::Frontier,
                        }
                    }
                },
            };
            (ticket.id.clone(), standing)
        })
        .collect()
}

/// The open tickets that only `waiting` tickets block, directly or through
/// others, each with one waiting ticket it sits behind: a release, not a
/// person, moves them. A ticket in `waiting` is not listed.
pub fn blocked_behind(
    tickets: &BTreeMap<String, Ticket>,
    waiting: &BTreeSet<String>,
) -> BTreeMap<String, String> {
    let mut behind: BTreeMap<String, String> = BTreeMap::new();
    // The waiting ticket a held one goes back to.
    let root = |id: &str, behind: &BTreeMap<String, String>| {
        behind.get(id).cloned().unwrap_or_else(|| id.to_string())
    };
    loop {
        let joined: Vec<(String, String)> = tickets
            .values()
            .filter(|ticket| ticket.status == Status::Open)
            .filter(|ticket| !waiting.contains(&ticket.id) && !behind.contains_key(&ticket.id))
            .filter_map(|ticket| {
                let open: Vec<&String> = ticket
                    .blocked_by
                    .iter()
                    .filter(|id| tickets.get(*id).is_some_and(|t| t.status == Status::Open))
                    .collect();
                let held = |id: &&String| waiting.contains(*id) || behind.contains_key(*id);
                let first = open.first()?;
                open.iter()
                    .all(held)
                    .then(|| (ticket.id.clone(), root(first, &behind)))
            })
            .collect();
        if joined.is_empty() {
            return behind;
        }
        behind.extend(joined);
    }
}

/// The valid conditions of the open tickets: what a refresh reads.
pub fn open_conditions(
    tickets: &BTreeMap<String, Ticket>,
) -> impl Iterator<Item = &ReleaseCondition> {
    tickets
        .values()
        .filter(|ticket| ticket.status == Status::Open)
        .flat_map(|ticket| &ticket.waits_on)
        .filter_map(|wait| match wait {
            Wait::GithubRelease(condition) => Some(condition),
            Wait::Invalid { .. } => None,
        })
}

/// The malformed `waits_on` entries of the open tickets, each with its
/// ticket: no refresh can meet them, only an edit.
pub fn open_invalid_waits(tickets: &BTreeMap<String, Ticket>) -> Vec<(&str, &str)> {
    tickets
        .values()
        .filter(|ticket| ticket.status == Status::Open)
        .flat_map(|ticket| {
            ticket.waits_on.iter().filter_map(|wait| match wait {
                Wait::Invalid { raw } => Some((ticket.id.as_str(), raw.as_str())),
                Wait::GithubRelease(_) => None,
            })
        })
        .collect()
}

pub fn counts(standings: &BTreeMap<String, Standing>) -> Counts {
    let mut counts = Counts::default();
    for standing in standings.values() {
        match standing {
            Standing::Frontier => counts.frontier += 1,
            Standing::Blocked(_) => counts.blocked += 1,
            Standing::Waiting(_) => counts.waiting += 1,
            Standing::InFlight { .. } => counts.in_flight += 1,
            Standing::Held(_) | Standing::Review(_) => counts.held += 1,
            Standing::Closed => counts.closed += 1,
            Standing::OutOfScope => counts.out_of_scope += 1,
        }
    }
    counts.open =
        counts.frontier + counts.blocked + counts.waiting + counts.in_flight + counts.held;
    counts
}

/// How one ticket relates to the others.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Relations {
    /// The tickets that still block it, read from a `Blocked` standing;
    /// empty for a ticket of any other standing, even one with an open
    /// `blocked_by` (an in-flight ticket is worked regardless).
    pub open_blockers: Vec<String>,
    /// The tickets that list it in `blocked_by`.
    pub dependents: Vec<String>,
}

/// The relations of every ticket, keyed by id.
pub fn relations(
    tickets: &BTreeMap<String, Ticket>,
    standings: &BTreeMap<String, Standing>,
) -> BTreeMap<String, Relations> {
    tickets
        .keys()
        .map(|id| {
            let open_blockers = match standings.get(id) {
                Some(Standing::Blocked(blockers)) => blockers.clone(),
                Some(
                    Standing::Frontier
                    | Standing::Waiting(_)
                    | Standing::InFlight { .. }
                    | Standing::Held(_)
                    | Standing::Review(_)
                    | Standing::Closed
                    | Standing::OutOfScope,
                )
                | None => Vec::new(),
            };
            let dependents = tickets
                .values()
                .filter(|other| other.blocked_by.contains(id))
                .map(|other| other.id.clone())
                .collect();
            (
                id.clone(),
                Relations {
                    open_blockers,
                    dependents,
                },
            )
        })
        .collect()
}

fn problem(ticket: &Ticket, line: usize, message: String) -> Problem {
    Problem {
        file: format!("{}.md", ticket.id),
        line,
        message,
    }
}

/// Whether a map line links ticket `id`: it contains `(<id>.md)`.
pub fn links(line: &str, id: &str) -> bool {
    line.contains(&format!("({id}.md)"))
}

/// What is wrong across the tickets and against the map. `unreadable`
/// names the ticket files that could not be parsed into a ticket, so a
/// reference to one is not also reported as dangling. `existing_repos` is
/// the set of named repositories that exist under the root.
pub fn check(
    tickets: &BTreeMap<String, Ticket>,
    unreadable: &BTreeSet<String>,
    map: &MapDoc,
    existing_repos: &BTreeSet<String>,
) -> Vec<Problem> {
    let linked = |section: &str, id: &str| section.lines().any(|line| links(line, id));
    let mut problems = Vec::new();
    for ticket in tickets.values() {
        for blocker in &ticket.blocked_by {
            match tickets.get(blocker) {
                None if unreadable.contains(blocker) => {}
                None => problems.push(problem(
                    ticket,
                    ticket.blocked_by_line,
                    format!("blocked_by names `{blocker}`, which is not a ticket here"),
                )),
                Some(other)
                    if ticket.status == Status::Open && other.status == Status::OutOfScope =>
                {
                    problems.push(problem(
                        ticket,
                        ticket.blocked_by_line,
                        format!("open ticket is blocked by out-of-scope ticket `{blocker}`"),
                    ));
                }
                Some(_) => {}
            }
        }
        for repo in ticket.repos.iter().flatten() {
            if !existing_repos.contains(repo) {
                problems.push(problem(
                    ticket,
                    ticket.repos_line,
                    format!(
                        "repos names `{repo}`, which is not a git repository under the root \
                         (nor the origin of exactly one); after a checkout rename, run one repos-only \
                         sweep of docs/programmes to the checkout's directory name"
                    ),
                ));
            }
        }
        problems.extend(serves_problems(ticket, map.goal_anchor.as_deref()));
        match ticket.status {
            Status::Closed => {
                if !ticket.has_resolution {
                    problems.push(problem(
                        ticket,
                        ticket.status_line,
                        "closed ticket has no `## Resolution`".to_string(),
                    ));
                }
            }
            Status::OutOfScope if !linked(&map.out_of_scope, &ticket.id) => {
                problems.push(problem(
                    ticket,
                    ticket.status_line,
                    format!(
                        "out-of-scope ticket is not linked from `## Out of scope` in {MAP_FILE}: \
                         a line must contain `({}.md)`",
                        ticket.id
                    ),
                ));
            }
            Status::Open | Status::OutOfScope => {}
        }
    }
    problems.extend(cycles(tickets));
    problems
}

/// What is wrong with a ticket's `serves` against the map's goal anchor
/// (`None` when the map has no `## Goal anchor`). An open ticket of an
/// anchored map must serve a goal; a closed or out-of-scope one is history
/// and needs none, but an entry it carries is still checked.
fn serves_problems(ticket: &Ticket, anchor: Option<&[AnchorItem]>) -> Vec<Problem> {
    let serves = ticket.serves.as_deref().unwrap_or_default();
    let Some(anchor) = anchor else {
        return if ticket.serves.is_some() {
            vec![problem(
                ticket,
                ticket.serves_line,
                "serves needs a `## Goal anchor` in map.md: add the section or remove `serves`"
                    .to_string(),
            )]
        } else {
            Vec::new()
        };
    };
    let goals: Vec<&str> = anchor
        .iter()
        .filter(|item| item.is_goal())
        .map(|item| item.id.as_str())
        .collect();
    let one_of = if goals.is_empty() {
        String::new()
    } else {
        format!(": use one of {}", goals.join(", "))
    };
    let mut problems = Vec::new();
    if serves.is_empty() && ticket.status == Status::Open {
        // An empty `serves = []` is reported on its own line; an absent
        // key on the `status` line, where the other missing-key problems sit.
        let line = if ticket.serves.is_some() {
            ticket.serves_line
        } else {
            ticket.status_line
        };
        let naming = if goals.is_empty() {
            String::new()
        } else {
            format!(" naming one of {} from `## Goal anchor`", goals.join(", "))
        };
        let first = goals.first().copied().unwrap_or("G1");
        problems.push(problem(
            ticket,
            line,
            format!("open ticket serves no goal: add serves = [\"{first}\"]{naming}"),
        ));
    }
    for id in serves {
        match anchor.iter().find(|item| &item.id == id) {
            None => problems.push(problem(
                ticket,
                ticket.serves_line,
                format!("serves names `{id}`, which is not in `## Goal anchor`{one_of}"),
            )),
            Some(item) => {
                let kind = match item.kind {
                    AnchorKind::Goal => continue,
                    AnchorKind::NonGoal => "a non-goal",
                    AnchorKind::StopCondition => "a stop condition",
                };
                problems.push(problem(
                    ticket,
                    ticket.serves_line,
                    format!("serves names `{id}`, {kind}: a ticket serves only G ids{one_of}"),
                ));
            }
        }
    }
    problems
}

/// A ticket id's leading `<letters><digits>` when the id is that and then
/// ends or continues with `-`: the letters and the digits.
fn id_prefix(id: &str) -> Option<(&str, &str)> {
    let letters_end = id
        .find(|c: char| !c.is_ascii_alphabetic())
        .filter(|end| *end > 0)?;
    let rest = &id[letters_end..];
    let digits_len = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    if digits_len == 0 {
        return None;
    }
    let after = &rest[digits_len..];
    (after.is_empty() || after.starts_with('-')).then(|| (&id[..letters_end], &rest[..digits_len]))
}

/// What [`id_allocation`] found.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct IdAllocation {
    /// Tickets whose id the forge never held for them.
    pub problems: Vec<Problem>,
    /// A word-id ticket could not be judged: its refs were not fetched.
    pub unverified: bool,
}

/// Whether the reservation refs were fetched before the check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fetch {
    Done,
    NotDone,
}

/// Checks each ticket of the directory against the reservation refs of
/// `slug`. A word-id ticket needs a reservation recording its own stem. With
/// `added` (the tickets this branch added since its merge-base), every added
/// ticket needs one: a numbered id or a stem of unknown words has none, and
/// is reported. `fetch` says whether `reservations` was read after a fetch;
/// with no reservation and no fetch, word ids stay unverified.
pub fn id_allocation(
    slug: &str,
    own: &BTreeSet<String>,
    added: Option<&BTreeSet<String>>,
    reservations: &[Reservation],
    fetch: Fetch,
) -> IdAllocation {
    let refs_known = fetch == Fetch::Done || !reservations.is_empty();
    let mut found = IdAllocation::default();
    let mut report = |stem: &str, message: String| {
        found.problems.push(Problem {
            file: format!("{stem}.md"),
            line: 1,
            message,
        });
    };
    let mut unverified = false;
    // scripts/check-programmes.sh (the CI gate) greps "was never allocated"
    // and "added after the allocator" out of these messages; a test there
    // pins them.
    for stem in own {
        let is_added = added.is_some_and(|added| added.contains(stem));
        if let Some((adjective, noun)) = word_pair(stem) {
            if !refs_known {
                unverified = true;
                continue;
            }
            let pair = format!("{adjective}-{noun}");
            match reservations.iter().find(|held| held.pair == pair) {
                None => report(
                    stem,
                    format!(
                        "id {pair} was never allocated: no reservation under refs/programmes/ids/{slug}/{pair}; rename it with greenlift programme rename-ticket {slug} {stem}"
                    ),
                ),
                Some(held) if held.stem != *stem => report(
                    stem,
                    format!(
                        "id {pair} was never allocated for {stem}: its reservation records {}; rename it with greenlift programme rename-ticket {slug} {stem}",
                        held.stem
                    ),
                ),
                Some(_) => {}
            }
        } else if is_added {
            match id_prefix(stem) {
                Some((letters, digits)) => report(
                    stem,
                    format!(
                        "numbered id {letters}{digits} added after the allocator; rename it with greenlift programme rename-ticket {slug} {stem}"
                    ),
                ),
                None => report(
                    stem,
                    format!(
                        "id {stem} was never allocated: it is neither a numbered id nor a listed word pair; rename it with greenlift programme rename-ticket {slug} {stem}"
                    ),
                ),
            }
        }
    }
    found.unverified = unverified;
    found
}

/// Where a ticket id checked by [`duplicate_ids`] comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Listing<'a> {
    /// A ticket file of the directory being checked.
    Branch,
    /// A ticket the named ref added since the merge-base, absent from the
    /// branch.
    Ref(&'a str),
}

/// One problem per ticket whose id shares its leading `<letters><digits>`
/// prefix with another ticket's, on line 1 of its file. `own` and
/// `from_ref` are ticket ids (file stems) in the directory; an id in both
/// counts once. Only a branch ticket is reported: a ref's ticket is a
/// number to avoid, never a line to fix. Of several branch tickets sharing
/// a prefix, the first (by id) stays and each later one is reported; when
/// the ref took the prefix, every branch ticket is. `dir` prefixes the
/// other ticket's path in the message, and `rev` names the ref a ref-only
/// ticket is on. The digits are compared as written, so `f011` and `f11`
/// are different ids.
pub fn duplicate_ids(
    own: &BTreeSet<String>,
    from_ref: Option<(&BTreeSet<String>, &str)>,
    dir: &Path,
) -> Vec<Problem> {
    let mut tickets: Vec<(&str, Listing)> = own
        .iter()
        .map(|id| (id.as_str(), Listing::Branch))
        .collect();
    if let Some((ref_ids, rev)) = from_ref {
        tickets.extend(
            ref_ids
                .iter()
                .filter(|id| !own.contains(*id))
                .map(|id| (id.as_str(), Listing::Ref(rev))),
        );
    }
    tickets.sort_unstable();
    let mut groups: BTreeMap<(&str, &str), Vec<(&str, Listing)>> = BTreeMap::new();
    let mut highest: BTreeMap<&str, Option<u64>> = BTreeMap::new();
    for &(id, origin) in &tickets {
        let Some((letters, digits)) = id_prefix(id) else {
            continue;
        };
        // A number too long for u64 leaves the next free one unknown.
        let slot = highest.entry(letters).or_insert(Some(0));
        *slot = match (*slot, digits.parse::<u64>()) {
            (Some(high), Ok(number)) => Some(high.max(number)),
            _ => None,
        };
        groups
            .entry((letters, digits))
            .or_default()
            .push((id, origin));
    }
    let mut problems = Vec::new();
    for (&(letters, digits), group) in &groups {
        if group.len() < 2 {
            continue;
        }
        let ref_took_it = group
            .iter()
            .any(|(_, origin)| matches!(origin, Listing::Ref(_)));
        let mut first_branch_seen = false;
        for &(id, origin) in group {
            if matches!(origin, Listing::Ref(_)) {
                continue;
            }
            if !first_branch_seen && !ref_took_it {
                first_branch_seen = true;
                continue;
            }
            // The ref's ticket when the ref took the number, else the
            // branch ticket that stays.
            let Some((other, other_origin)) =
                group
                    .iter()
                    .copied()
                    .find(|&(candidate, candidate_origin)| {
                        candidate != id
                            && (!ref_took_it || matches!(candidate_origin, Listing::Ref(_)))
                    })
            else {
                continue;
            };
            let other_path = dir.join(format!("{other}.md"));
            let other_named = match other_origin {
                Listing::Ref(rev) => format!("{} on {rev}", other_path.display()),
                Listing::Branch => other_path.display().to_string(),
            };
            // Each suggestion takes the next free number, so following
            // every hint never makes a new duplicate.
            let slot = highest.entry(letters).or_insert(None);
            let next = slot.and_then(|high| high.checked_add(1));
            if next.is_some() {
                *slot = next;
            }
            let renumber = match next {
                Some(next) => format!("; renumber to {letters}{next}"),
                None => String::new(),
            };
            // scripts/check-programmes.sh greps "is also used by".
            problems.push(Problem {
                file: format!("{id}.md"),
                line: 1,
                message: format!("id {letters}{digits} is also used by {other_named}{renumber}"),
            });
        }
    }
    problems
}

/// The warnings about the map itself: no status, or a done map that still
/// has open tickets.
fn map_warnings(map: &MapDoc, tickets: &BTreeMap<String, Ticket>) -> Vec<Problem> {
    let map_problem = |message: String| Problem {
        file: MAP_FILE.to_string(),
        line: 1,
        message,
    };
    let mut found = Vec::new();
    if map.metadata == MapMetadata::Legacy {
        found.push(map_problem(
            "map has no status; its first lines should be +++ / status = \"approved\" / approved = \"YYYY-MM-DD\" / +++"
                .to_string(),
        ));
    }
    let open = tickets
        .values()
        .filter(|t| t.status == Status::Open)
        .count();
    if map.status() == Some(MapStatus::Done) && open > 0 {
        found.push(map_problem(format!(
            "map is done but {open} ticket{} still open",
            if open == 1 { " is" } else { "s are" }
        )));
    }
    found
}

/// What is worth fixing but does not fail `check`: each open dated ticket
/// whose `## Look at` names a temporary path and records no before-count,
/// on that path's line (afk or hitl: a reboot empties `/tmp` for both); and
/// each open afk ticket without a `## Look at` or a `## Answer looks like`
/// section, on its heading line.
pub fn warnings(map: &MapDoc, tickets: &BTreeMap<String, Ticket>) -> Vec<Problem> {
    let mut found = map_warnings(map, tickets);
    for ticket in tickets.values() {
        if ticket.status != Status::Open {
            continue;
        }
        if let (Some(due), Some((line, path)), false) =
            (ticket.due, &ticket.look_at_tmp, ticket.has_before_count)
        {
            found.push(problem(
                ticket,
                *line,
                format!(
                    "dated ticket (due {due}) reads `{path}`, which a reboot empties; \
                     record `Before-count: <n> (<date>)` under `## Look at`"
                ),
            ));
        }
        if ticket.mode != Mode::Afk {
            continue;
        }
        for (present, title) in [
            (ticket.has_look_at, "## Look at"),
            (ticket.has_answer_looks_like, "## Answer looks like"),
        ] {
            if !present {
                found.push(problem(
                    ticket,
                    ticket.heading_line,
                    format!("open afk ticket has no `{title}` section"),
                ));
            }
        }
    }
    found
}

/// One problem per cycle, on its smallest ticket id, naming the path round.
// holds-until: ~1000 tickets in one programme — one reachability walk per
// ticket is quadratic; a strongly-connected-components pass after
fn cycles(tickets: &BTreeMap<String, Ticket>) -> Vec<Problem> {
    let mut reported: BTreeSet<&str> = BTreeSet::new();
    let mut problems = Vec::new();
    for start in tickets.values() {
        if reported.contains(start.id.as_str()) {
            continue;
        }
        let Some(path) = path_back_to(tickets, &start.id) else {
            continue;
        };
        let members = members_of_cycle_through(tickets, &start.id);
        reported.extend(members);
        problems.push(problem(
            start,
            start.blocked_by_line,
            format!("blocked_by cycle: {}", path.join(" -> ")),
        ));
    }
    problems
}

/// The tickets reachable from `start` by one or more `blocked_by` edges,
/// each with the ticket it was reached from.
fn reach<'a>(tickets: &'a BTreeMap<String, Ticket>, start: &'a str) -> BTreeMap<&'a str, &'a str> {
    let mut parents: BTreeMap<&str, &str> = BTreeMap::new();
    let mut queue = std::collections::VecDeque::from([start]);
    while let Some(current) = queue.pop_front() {
        let Some(ticket) = tickets.get(current) else {
            continue;
        };
        for next in &ticket.blocked_by {
            if !parents.contains_key(next.as_str()) {
                parents.insert(next, current);
                queue.push_back(next);
            }
        }
    }
    parents
}

/// `start -> ... -> start` when `start` blocks itself through others.
fn path_back_to(tickets: &BTreeMap<String, Ticket>, start: &str) -> Option<Vec<String>> {
    let parents = reach(tickets, start);
    parents.get(start)?;
    let mut path = vec![start.to_string()];
    let mut current = parents[start];
    while current != start {
        path.push(current.to_string());
        current = parents[current];
    }
    path.push(start.to_string());
    path.reverse();
    Some(path)
}

fn members_of_cycle_through<'a>(
    tickets: &'a BTreeMap<String, Ticket>,
    start: &'a str,
) -> Vec<&'a str> {
    let from_start = reach(tickets, start);
    from_start
        .keys()
        .copied()
        .filter(|other| reach(tickets, other).contains_key(start))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::programme::claim::rules::{Holder as ClaimHolder, Kind};
    use crate::programme::model::{Mode, TicketType};

    fn ids(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    /// `file` under the test directory `d`, with the platform's separator.
    fn in_d(file: &str) -> String {
        Path::new("d").join(file).display().to_string()
    }

    /// `(file, message)` of each duplicate found, in order.
    fn duplicates(own: &[&str], from_ref: &[&str]) -> Vec<(String, String)> {
        duplicate_ids(
            &ids(own),
            Some((&ids(from_ref), "origin/main")),
            Path::new("d"),
        )
        .into_iter()
        .map(|problem| (problem.file, problem.message))
        .collect()
    }

    #[test]
    fn id_prefix_takes_letters_then_digits_up_to_a_dash_or_the_end() {
        let cases: &[(&str, Option<(&str, &str)>)] = &[
            ("f12", Some(("f", "12"))),
            ("f12-a", Some(("f", "12"))),
            ("t011-x", Some(("t", "011"))),
            ("map", None),
            ("12-a", None),
            ("f12a", None),
            ("f-12", None),
        ];
        for (id, expected) in cases {
            assert_eq!(id_prefix(id), *expected, "{id}");
        }
    }

    #[test]
    fn of_three_branch_tickets_the_first_stays_and_the_later_two_name_it() {
        assert_eq!(
            duplicates(&["f12-a", "f12-b", "f12-c", "f3-x"], &[]),
            vec![
                (
                    "f12-b.md".to_string(),
                    format!(
                        "id f12 is also used by {}; renumber to f13",
                        in_d("f12-a.md")
                    )
                ),
                (
                    "f12-c.md".to_string(),
                    format!(
                        "id f12 is also used by {}; renumber to f14",
                        in_d("f12-a.md")
                    )
                ),
            ]
        );
    }

    #[test]
    fn a_number_the_ref_took_reports_every_branch_ticket_against_the_ref() {
        assert_eq!(
            duplicates(&["f71-b"], &["f71-a", "f72-z"]),
            vec![(
                "f71-b.md".to_string(),
                format!(
                    "id f71 is also used by {} on origin/main; renumber to f73",
                    in_d("f71-a.md")
                )
            )]
        );
    }

    #[test]
    fn duplicates_among_ref_tickets_alone_and_padded_numbers_are_not_reported() {
        assert!(duplicates(&["f5-x"], &["f9-a", "f9-b"]).is_empty());
        assert!(duplicates(&["f011-a", "f11-b"], &[]).is_empty());
    }

    #[test]
    fn a_number_too_long_for_u64_drops_the_renumber_hint() {
        let huge = "f99999999999999999999";
        assert_eq!(
            duplicates(&[&format!("{huge}-a"), &format!("{huge}-b")], &[]),
            vec![(
                format!("{huge}-b.md"),
                format!(
                    "id {huge} is also used by {}",
                    in_d(&format!("{huge}-a.md"))
                )
            )]
        );
    }

    #[test]
    fn a_ticket_only_waiting_tickets_block_sits_behind_them() {
        let tickets: BTreeMap<String, Ticket> = [
            ticket("w", Status::Open, &[]),
            ticket("a", Status::Open, &["w"]),
            ticket("b", Status::Open, &["a", "done"]),
            ticket("c", Status::Open, &["w", "free"]),
            ticket("free", Status::Open, &[]),
            ticket("done", Status::Closed, &[]),
            ticket("gone", Status::Closed, &["w"]),
        ]
        .into_iter()
        .map(|t| (t.id.clone(), t))
        .collect();
        let waiting = BTreeSet::from(["w".to_string()]);
        let behind = blocked_behind(&tickets, &waiting);
        let expected: BTreeMap<String, String> = [("a", "w"), ("b", "w")]
            .into_iter()
            .map(|(id, root)| (id.to_string(), root.to_string()))
            .collect();
        assert_eq!(
            behind, expected,
            "c also waits on `free`, a person's ticket"
        );
    }

    fn ticket(id: &str, status: Status, blocked_by: &[&str]) -> Ticket {
        Ticket {
            id: id.to_string(),
            name: format!("Ticket {id}"),
            kind: TicketType::Task,
            mode: Mode::Afk,
            status,
            blocked_by: blocked_by.iter().map(|b| b.to_string()).collect(),
            repos: None,
            has_question: true,
            has_look_at: false,
            has_answer_looks_like: false,
            look_at_tmp: None,
            has_before_count: false,
            has_resolution: status == Status::Closed,
            handoff_held: None,
            held_on: Vec::new(),
            held_until: None,
            waits_on: Vec::new(),
            waits_on_line: 2,
            gist: None,
            status_line: 4,
            blocked_by_line: 5,
            repos_line: 6,
            due: None,
            due_line: 7,
            heading_line: 8,
            serves: None,
            serves_line: 9,
            invariant: None,
            repairs_main: false,
            overrides: Default::default(),
            lane: None,
            place: None,
        }
    }

    #[test]
    fn a_handoff_held_ticket_stands_held_not_on_the_frontier() {
        let mut held = ticket("H", Status::Open, &[]);
        held.handoff_held = Some("wait".into());
        let mut blocked = ticket("K", Status::Open, &["H"]);
        blocked.handoff_held = Some("wait".into());
        let mut claimed = ticket("C", Status::Open, &[]);
        claimed.handoff_held = Some("wait".into());
        let mut closed = ticket("D", Status::Closed, &[]);
        closed.handoff_held = Some("wait".into());
        let claims = BTreeMap::from([(
            "C".to_string(),
            Hold {
                holder: ClaimHolder::Session {
                    id: "s".to_string(),
                    kind: Kind::Work,
                },
                since: 1,
            },
        )]);
        let tickets = set(vec![held, blocked, claimed, closed]);
        let all = standings(
            &tickets,
            "p",
            &BTreeMap::new(),
            &claims,
            &Holds::none(day(1)),
            &Waits::default(),
        );
        assert_eq!(
            all["H"],
            Standing::Held(TicketHold {
                reason: Some("wait".to_string()),
                on: Vec::new(),
                review: ReviewBy::Day(day(8)),
            })
        );
        assert_eq!(all["K"], Standing::Blocked(vec!["H".to_string()]));
        assert!(matches!(all["C"], Standing::InFlight { .. }));
        assert_eq!(all["D"], Standing::Closed);
        let total = counts(&all);
        assert_eq!((total.held, total.open), (1, 3));
        assert_eq!(
            total.open + total.closed + total.out_of_scope,
            tickets.len()
        );
    }

    /// Day `n` of December 2026.
    fn day(n: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, n).unwrap()
    }

    fn cause(label: &str) -> super::super::model::TicketRef {
        super::super::model::TicketRef::parse(label).unwrap()
    }

    fn facts(open: &[&str], since: Result<NaiveDate, String>) -> HoldFacts {
        HoldFacts {
            open: open
                .iter()
                .map(|label| OpenCause {
                    label: label.to_string(),
                    unreadable: None,
                })
                .collect(),
            since,
        }
    }

    fn judged(ticket: Ticket, facts: Option<HoldFacts>, today: u32) -> Standing {
        let id = ticket.id.clone();
        let holds = Holds {
            today: day(today),
            facts: facts.map(|f| (id.clone(), f)).into_iter().collect(),
        };
        let tickets = set(vec![ticket]);
        standings(
            &tickets,
            "p",
            &BTreeMap::new(),
            &BTreeMap::new(),
            &holds,
            &Waits::default(),
        )
        .remove(&id)
        .unwrap()
    }

    #[test]
    fn a_ticket_held_on_another_repository_s_ticket_is_ready_once_it_closes() {
        let mut held = ticket("H", Status::Open, &[]);
        held.held_on = vec![cause("other:p/t1")];
        let open = judged(held.clone(), Some(facts(&["other:p/t1"], Ok(day(1)))), 2);
        let Standing::Held(by) = open else {
            panic!("{open:?}")
        };
        assert_eq!(by.summary(), "on other:p/t1");
        assert_eq!(by.review_by(), Some(day(8)));
        // A reason beside the cause keeps both.
        let both = TicketHold {
            reason: Some("waits on the release".into()),
            ..by.clone()
        };
        assert_eq!(both.summary(), "waits on the release; on other:p/t1");
        // The same ticket, unedited, once the named ticket reads closed.
        assert_eq!(
            judged(held, Some(facts(&[], Ok(day(1)))), 2),
            Standing::Frontier
        );
    }

    #[test]
    fn a_held_on_ticket_that_never_closes_is_reviewed_after_its_default_date() {
        let mut held = ticket("H", Status::Open, &[]);
        held.held_on = vec![cause("other:p/t1")];
        let with = |today| {
            judged(
                held.clone(),
                Some(facts(&["other:p/t1"], Ok(day(1)))),
                today,
            )
        };
        // The hold covers its review-by day, 7 days after its commit.
        assert!(matches!(with(8), Standing::Held(_)), "{:?}", with(8));
        let Standing::Review(by) = with(9) else {
            panic!("{:?}", with(9))
        };
        assert_eq!(by.review_by(), Some(day(8)));
        assert!(!by.person());
    }

    #[test]
    fn a_free_text_hold_is_reviewed_past_held_until_and_a_person_hold_at_once() {
        let mut held = ticket("H", Status::Open, &[]);
        held.handoff_held = Some("relaunch refused".into());
        held.held_until = Some(day(20));
        let since = || Some(facts(&[], Ok(day(1))));
        assert!(matches!(
            judged(held.clone(), since(), 20),
            Standing::Held(_)
        ));
        assert!(matches!(judged(held, since(), 21), Standing::Review(_)));
        let mut person = ticket("P", Status::Open, &[]);
        person.handoff_held = Some("Person: run greengate trust".into());
        let Standing::Review(by) = judged(person, since(), 1) else {
            panic!("a person hold is reviewed at once")
        };
        assert!(by.person());
        assert_eq!(by.review_by(), None);
    }

    #[test]
    fn an_unreadable_hold_date_is_reviewed_at_once_and_a_written_date_wins() {
        let mut held = ticket("H", Status::Open, &[]);
        held.handoff_held = Some("wait".into());
        let unread = || Some(facts(&[], Err("git log failed".into())));
        let Standing::Review(by) = judged(held.clone(), unread(), 1) else {
            panic!("an unreadable date must not renew by itself")
        };
        assert_eq!(by.review, ReviewBy::Unreadable("git log failed".into()));
        held.held_until = Some(day(20));
        assert!(matches!(judged(held, unread(), 1), Standing::Held(_)));
    }

    #[test]
    fn a_due_hold_beats_a_branch_with_no_claim_and_a_live_claim_beats_it() {
        let mut held = ticket("H", Status::Open, &[]);
        held.handoff_held = Some("wait".into());
        let tickets = set(vec![held]);
        let working = BTreeMap::from([("H".to_string(), 1_000)]);
        let holds = Holds {
            today: day(20),
            facts: BTreeMap::from([("H".to_string(), facts(&[], Ok(day(1))))]),
        };
        let all = standings(
            &tickets,
            "p",
            &working,
            &BTreeMap::new(),
            &holds,
            &Waits::default(),
        );
        assert!(matches!(all["H"], Standing::Review(_)), "{:?}", all["H"]);
        let claims = BTreeMap::from([(
            "H".to_string(),
            Hold {
                holder: ClaimHolder::Session {
                    id: "s".to_string(),
                    kind: Kind::Work,
                },
                since: 1,
            },
        )]);
        let all = standings(&tickets, "p", &working, &claims, &holds, &Waits::default());
        assert!(matches!(all["H"], Standing::InFlight { .. }));
        // Not yet due: the branch holds it, as before.
        let early = Holds {
            today: day(2),
            ..holds
        };
        let all = standings(
            &tickets,
            "p",
            &working,
            &BTreeMap::new(),
            &early,
            &Waits::default(),
        );
        assert!(matches!(all["H"], Standing::InFlight { .. }));
    }

    #[test]
    fn a_held_ticket_with_no_facts_fails_closed() {
        let mut held = ticket("H", Status::Open, &[]);
        held.held_on = vec![cause("other:p/t1")];
        assert!(matches!(judged(held, None, 1), Standing::Held(_)));
    }

    fn set(tickets: Vec<Ticket>) -> BTreeMap<String, Ticket> {
        tickets.into_iter().map(|t| (t.id.clone(), t)).collect()
    }

    #[test]
    fn standings_follow_blockers_and_branches() {
        let tickets = set(vec![
            ticket("A", Status::Closed, &[]),
            ticket("B", Status::Open, &["A"]),
            ticket("C", Status::Open, &["D"]),
            ticket("D", Status::Open, &[]),
            ticket("E", Status::OutOfScope, &[]),
        ]);
        let working = BTreeMap::from([("D".to_string(), 1_000)]);
        let claims = BTreeMap::from([
            (
                "B".to_string(),
                Hold {
                    holder: ClaimHolder::Session {
                        id: "s1".to_string(),
                        kind: Kind::Work,
                    },
                    since: 5,
                },
            ),
            (
                "D".to_string(),
                Hold {
                    holder: ClaimHolder::Session {
                        id: "s2".to_string(),
                        kind: Kind::Work,
                    },
                    since: 6,
                },
            ),
            (
                "A".to_string(),
                Hold {
                    holder: ClaimHolder::Session {
                        id: "s3".to_string(),
                        kind: Kind::Work,
                    },
                    since: 7,
                },
            ),
        ]);
        let all = standings(
            &tickets,
            "demo",
            &working,
            &claims,
            &Holds::none(day(1)),
            &Waits::default(),
        );
        assert_eq!(
            all["B"],
            Standing::InFlight {
                holder: Holder::Claim(claims["B"].clone())
            }
        );
        assert_eq!(all["C"], Standing::Blocked(vec!["D".to_string()]));
        assert_eq!(
            all["D"],
            Standing::InFlight {
                holder: Holder::Branch {
                    branch: "prog/demo/D".to_string(),
                    last_commit_unix: 1_000
                }
            },
            "a branch wins over a claim"
        );
        assert_eq!(all["A"], Standing::Closed, "a closed ticket keeps no claim");
        let total = counts(&all);
        assert_eq!(
            (total.open, total.frontier, total.blocked, total.in_flight),
            (3, 0, 1, 2)
        );
    }

    #[test]
    fn a_map_without_status_and_a_done_map_with_open_tickets_are_warned_about() {
        let tickets = set(vec![ticket("A", Status::Open, &[])]);
        let legacy = map_warnings(&MapDoc::default(), &tickets);
        assert_eq!(legacy.len(), 1);
        assert_eq!((legacy[0].file.as_str(), legacy[0].line), ("map.md", 1));
        assert!(legacy[0].message.starts_with(
            "map has no status; its first lines should be +++ / status = \"approved\""
        ));
        let done = MapDoc {
            metadata: MapMetadata::Set {
                status: MapStatus::Done,
                approved: None,
            },
            ..MapDoc::default()
        };
        assert_eq!(map_warnings(&done, &tickets).len(), 1);
        assert_eq!(map_warnings(&done, &BTreeMap::new()), []);
        let invalid = MapDoc {
            metadata: MapMetadata::Invalid,
            ..MapDoc::default()
        };
        assert_eq!(map_warnings(&invalid, &tickets), []);
    }

    #[test]
    fn only_open_afk_tickets_lacking_a_section_are_warned_about() {
        let mut complete = ticket("A", Status::Open, &[]);
        complete.has_look_at = true;
        complete.has_answer_looks_like = true;
        let mut half = ticket("B", Status::Open, &[]);
        half.has_look_at = true;
        let mut hitl = ticket("C", Status::Open, &[]);
        hitl.mode = Mode::Hitl;
        let tickets = set(vec![
            complete,
            half,
            hitl,
            ticket("D", Status::Closed, &[]),
            ticket("E", Status::OutOfScope, &[]),
            ticket("F", Status::Open, &[]),
        ]);
        let approved = MapDoc {
            metadata: MapMetadata::Set {
                status: MapStatus::Approved,
                approved: None,
            },
            ..MapDoc::default()
        };
        let found: Vec<(String, String)> = warnings(&approved, &tickets)
            .into_iter()
            .map(|w| (w.file, w.message))
            .collect();
        assert_eq!(
            found,
            [
                (
                    "B.md",
                    "open afk ticket has no `## Answer looks like` section"
                ),
                ("F.md", "open afk ticket has no `## Look at` section"),
                (
                    "F.md",
                    "open afk ticket has no `## Answer looks like` section"
                ),
            ]
            .map(|(f, m)| (f.to_string(), m.to_string()))
        );
    }

    #[test]
    fn only_open_dated_tickets_reading_a_temporary_path_are_warned_about() {
        let due = chrono::NaiveDate::from_ymd_opt(2026, 12, 3);
        let reads_tmp = |id: &str, status: Status| {
            let mut t = ticket(id, status, &[]);
            t.has_look_at = true;
            t.has_answer_looks_like = true;
            t.due = due;
            t.look_at_tmp = Some((12, "/tmp/x/waits.jsonl".to_string()));
            t
        };
        let mut hitl = reads_tmp("B", Status::Open);
        hitl.mode = Mode::Hitl;
        let mut undated = reads_tmp("C", Status::Open);
        undated.due = None;
        let mut recorded = reads_tmp("E", Status::Open);
        recorded.has_before_count = true;
        let tickets = set(vec![
            reads_tmp("A", Status::Open),
            hitl,
            undated,
            reads_tmp("D", Status::Closed),
            recorded,
        ]);
        let found: Vec<(String, usize, String)> = warnings(&MapDoc::default(), &tickets)
            .into_iter()
            .filter(|w| w.file != MAP_FILE)
            .map(|w| (w.file, w.line, w.message))
            .collect();
        let message = "dated ticket (due 2026-12-03) reads `/tmp/x/waits.jsonl`, which a reboot \
                       empties; record `Before-count: <n> (<date>)` under `## Look at`";
        assert_eq!(
            found,
            [("A.md", 12, message), ("B.md", 12, message)].map(|(f, l, m)| (
                f.to_string(),
                l,
                m.to_string()
            ))
        );
    }

    #[test]
    fn an_age_is_clamped_at_zero() {
        assert_eq!(age_secs(1_000, 400), 600);
        assert_eq!(age_secs(1_000, 1_500), 0);
    }

    #[test]
    fn a_cycle_is_one_problem_on_its_smallest_id() {
        let tickets = set(vec![
            ticket("A", Status::Open, &["B"]),
            ticket("B", Status::Open, &["C"]),
            ticket("C", Status::Open, &["A"]),
            ticket("D", Status::Open, &["D"]),
        ]);
        let found = cycles(&tickets);
        let messages: Vec<&str> = found.iter().map(|p| p.message.as_str()).collect();
        assert_eq!(
            messages,
            [
                "blocked_by cycle: A -> B -> C -> A",
                "blocked_by cycle: D -> D"
            ]
        );
    }

    fn anchored(ids: &[&str]) -> MapDoc {
        MapDoc {
            goal_anchor: Some(
                ids.iter()
                    .enumerate()
                    .map(|(at, id)| AnchorItem {
                        id: id.to_string(),
                        kind: AnchorKind::from_letter(id.chars().next().unwrap()).unwrap(),
                        line: at + 4,
                    })
                    .collect(),
            ),
            ..MapDoc::default()
        }
    }

    /// `(file, line, message)` of each problem `check` finds for `one`.
    fn serves_check(one: Ticket, map: &MapDoc) -> Vec<(String, usize, String)> {
        let tickets = BTreeMap::from([(one.id.clone(), one)]);
        check(&tickets, &BTreeSet::new(), map, &BTreeSet::new())
            .into_iter()
            .map(|p| (p.file, p.line, p.message))
            .collect()
    }

    #[test]
    fn a_waiting_ticket_names_each_unmet_condition_and_blockers_win() {
        const RAW: &str = "github-release:o/r>=v2";
        let waiting = |blocked_by: &[&str], raw: &str| {
            let mut one = ticket("A", Status::Open, blocked_by);
            one.waits_on = vec![Wait::parse(raw).0];
            one.handoff_held = Some("later".to_string());
            one
        };
        let stands = |one: Ticket, answer: Option<Answer>| {
            let waits = Waits::from_iter(answer.map(|answer| crate::programme::waits::Entry {
                condition: RAW.to_string(),
                answer,
                checked_unix: 7,
            }));
            let tickets = BTreeMap::from([
                ("A".to_string(), one),
                ("B".to_string(), ticket("B", Status::Open, &[])),
            ]);
            let none = BTreeMap::new();
            let all = standings(
                &tickets,
                "p",
                &none,
                &BTreeMap::new(),
                &Holds::none(day(1)),
                &waits,
            );
            (all["A"].clone(), counts(&all))
        };
        let view = |condition: &str, state, checked_unix| {
            Standing::Waiting(vec![WaitView {
                condition: condition.to_string(),
                state,
                checked_unix,
            }])
        };

        let met = Answer::Met {
            latest: "v2".into(),
        };
        let mut released = waiting(&[], RAW);
        released.handoff_held = None;
        assert_eq!(stands(released, Some(met.clone())).0, Standing::Frontier);
        assert!(matches!(
            stands(waiting(&[], RAW), Some(met)).0,
            Standing::Held(TicketHold { reason: Some(reason), .. }) if reason == "later"
        ));

        let latest = Some("v1".to_string());
        let (unreleased, counted) = stands(
            waiting(&[], RAW),
            Some(Answer::Unmet {
                latest: latest.clone(),
            }),
        );
        assert_eq!(unreleased, view(RAW, WaitState::Unmet { latest }, Some(7)));
        assert_eq!((counted.waiting, counted.open), (1, 2));

        // A hold due for review asks the person even while the release waits.
        let mut person = waiting(&[], "nonsense");
        person.handoff_held = Some("person: renew the cert".to_string());
        assert!(matches!(stands(person, None).0, Standing::Review(_)));

        let reason = "offline".to_string();
        let unknown = Answer::Unknown {
            reason: reason.clone(),
        };
        assert_eq!(
            stands(waiting(&[], RAW), Some(unknown)).0,
            view(RAW, WaitState::Unknown { reason }, Some(7))
        );
        assert_eq!(
            stands(waiting(&[], RAW), None).0,
            view(RAW, WaitState::NotChecked, None)
        );
        assert_eq!(
            stands(waiting(&[], "nonsense"), None).0,
            view("nonsense", WaitState::Invalid, None)
        );
        assert_eq!(
            stands(waiting(&["B"], RAW), None).0,
            Standing::Blocked(vec!["B".to_string()])
        );
    }

    fn serving(status: Status, serves: Option<&[&str]>) -> Ticket {
        Ticket {
            serves: serves.map(|ids| ids.iter().map(|id| id.to_string()).collect()),
            ..ticket("t07-foo", status, &[])
        }
    }

    #[test]
    fn an_open_ticket_of_an_anchored_map_must_serve_a_goal() {
        let map = anchored(&["G1", "G2", "N1", "S1"]);
        assert_eq!(
            serves_check(serving(Status::Open, None), &map),
            [(
                "t07-foo.md".to_string(),
                4,
                "open ticket serves no goal: add serves = [\"G1\"] naming one of G1, G2 from \
                 `## Goal anchor`"
                    .to_string()
            )],
            "an absent key is reported on the status line"
        );
        let empty = serves_check(serving(Status::Open, Some(&[])), &map);
        assert_eq!(empty.len(), 1);
        assert_eq!(empty[0].1, 9, "an empty serves is reported on its own line");
        assert!(serves_check(serving(Status::Open, Some(&["G2"])), &map).is_empty());
        assert!(serves_check(serving(Status::Closed, None), &map).is_empty());
        assert!(
            serves_check(serving(Status::OutOfScope, None), &anchored(&["G1"]))
                .iter()
                .all(|(_, _, message)| !message.contains("serves"))
        );
    }

    #[test]
    fn serves_names_only_goals_the_anchor_holds() {
        let map = anchored(&["G1", "N1", "S1"]);
        let found = serves_check(serving(Status::Closed, Some(&["G9", "N1", "S1"])), &map);
        let messages: Vec<&str> = found.iter().map(|(_, _, m)| m.as_str()).collect();
        assert_eq!(
            messages,
            [
                "serves names `G9`, which is not in `## Goal anchor`: use one of G1",
                "serves names `N1`, a non-goal: a ticket serves only G ids: use one of G1",
                "serves names `S1`, a stop condition: a ticket serves only G ids: use one of G1",
            ]
        );
        assert!(found.iter().all(|(_, line, _)| *line == 9));
    }

    #[test]
    fn serves_without_an_anchor_is_a_problem_and_its_absence_changes_nothing() {
        let plain = MapDoc::default();
        assert_eq!(
            serves_check(serving(Status::Open, Some(&["G1"])), &plain),
            [(
                "t07-foo.md".to_string(),
                9,
                "serves needs a `## Goal anchor` in map.md: add the section or remove `serves`"
                    .to_string()
            )]
        );
        assert!(serves_check(serving(Status::Open, None), &plain).is_empty());
    }

    #[test]
    fn an_anchor_without_goals_drops_the_naming_clause() {
        let found = serves_check(serving(Status::Open, None), &anchored(&["N1"]));
        let messages: Vec<&str> = found.iter().map(|(_, _, m)| m.as_str()).collect();
        assert_eq!(
            messages,
            ["open ticket serves no goal: add serves = [\"G1\"]"]
        );
    }

    fn reservation(pair: &str, stem: &str) -> Reservation {
        Reservation {
            pair: pair.into(),
            stem: stem.into(),
            name: String::new(),
            session: String::new(),
            date: String::new(),
        }
    }

    fn stems(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|stem| (*stem).to_string()).collect()
    }

    #[test]
    fn a_word_id_needs_a_reservation_that_records_its_own_stem() {
        let held = [reservation("amber-otter", "amber-otter-a")];
        let own = stems(&["amber-otter-a", "amber-otter-b", "bold-fox-c"]);
        let found = id_allocation("demo", &own, None, &held, Fetch::Done);
        let messages: Vec<&str> = found
            .problems
            .iter()
            .map(|problem| problem.message.as_str())
            .collect();
        assert_eq!(messages.len(), 2, "{messages:?}");
        assert!(messages[0].starts_with("id amber-otter was never allocated for amber-otter-b"));
        assert!(messages[0].contains("records amber-otter-a"));
        assert!(messages[1].starts_with("id bold-fox was never allocated"));
        assert!(!found.unverified);
    }

    #[test]
    fn word_ids_are_unverified_when_no_refs_were_read() {
        let own = stems(&["amber-otter-a", "f1-old"]);
        let found = id_allocation("demo", &own, None, &[], Fetch::NotDone);
        assert!(found.problems.is_empty());
        assert!(found.unverified);
    }

    #[test]
    fn an_added_numbered_or_unknown_stem_is_reported_but_a_legacy_one_is_not() {
        let own = stems(&["f9-old", "f10-new", "custom-ticket"]);
        let added = stems(&["f10-new", "custom-ticket"]);
        let found = id_allocation("demo", &own, Some(&added), &[], Fetch::Done);
        let messages: Vec<&str> = found
            .problems
            .iter()
            .map(|problem| problem.message.as_str())
            .collect();
        assert_eq!(messages.len(), 2, "{messages:?}");
        assert!(messages
            .iter()
            .any(|m| m.starts_with("numbered id f10 added after the allocator")));
        assert!(messages
            .iter()
            .any(|m| m.starts_with("id custom-ticket was never allocated")));
    }
}
