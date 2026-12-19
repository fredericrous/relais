// holds-until: 2027-03-01 — the programme command surface is split into a module per command once the fleet-orchestrator tickets settle
//! `relais programme list|frontier|show|check` (SPEC §31): queries over
//! programme maps. They open no ledger, no coordinator and no machine
//! config, and never write a map; the one thing they write is the
//! remote-tracking refs a `git fetch` of origin updates. They read the
//! programme's files, or origin's default branch through git, and the
//! branch names git lists in the map's repository.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use greenlift_programme::programme::analysis::{self, age_secs, Counts, Holder, Standing};
use greenlift_programme::programme::claim;
use greenlift_programme::programme::frontier::{
    due_mark, format_age, is_overdue, is_ready, order_frontier,
};
use greenlift_programme::programme::ids;
use greenlift_programme::programme::load::{
    self, main_checkout, Found, Programme, ProgrammeError, Source,
};
use greenlift_programme::programme::model::{ClaimRefusal, MapDoc, MapMetadata, Status, Ticket};
use greenlift_programme::programme::plan_holder;
use relais::shared_state::node::NodeError;
use serde::Serialize;
use serde_json::{json, Value};

use super::outcome::{CliError, CliOutcome};

mod bump;
mod capacity;
mod ci_gh;
mod drift;
mod drive;
mod follow;
mod graph;
mod launch;
mod launches;
mod list;
mod new_ticket;
mod next_id;
mod notify;
mod reap;
mod rearm;
mod reclaim;
mod relaunch;
mod rename_ticket;
mod replay;
mod reservations;
pub(crate) use bump::{bump_command, bumps_command, unbump_command, BumpArgs};
pub(crate) use capacity::{capacity_command, AskedFor};
pub(crate) use drive::{drive_command, driving, tick_command, DriveArgs, TickArgs};
pub(crate) use follow::{close_pane_command, follow_command, follow_resumed_command};
pub(crate) use graph::{graph_command, GraphArgs};
pub(crate) use launch::{launch_command, LaunchArgs};
pub(crate) use new_ticket::{new_ticket_command, NewTicketArgs};
pub(crate) use next_id::next_id_command;
pub(crate) use notify::{notify_command, Caller, NotifyArgs};
pub(crate) use reap::{reap_command, ReapArgs};
pub(crate) use rearm::{rearm_command, RearmArgs};
pub(crate) use reclaim::{reclaim_command, ReclaimArgs};
pub(crate) use relaunch::{relaunch_command, RelaunchArgs};
pub(crate) use rename_ticket::{rename_ticket_command, RenameTicketArgs};
pub(crate) use replay::{replay_command, ReplayArgs};
pub(crate) use reservations::{ids_command, IdsArgs};
mod watch;
pub(crate) use launches::{launches_command, wait_command, LaunchesArgs};
pub(crate) use watch::{watch_command, WatchArgs};

/// How a command prints what it was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    Text,
    Json,
}

impl Format {
    pub(crate) fn from_json_flag(json: bool) -> Self {
        if json {
            Self::Json
        } else {
            Self::Text
        }
    }
}

/// Whether a command fetches origin before reading it (SPEC §31).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fetch {
    /// `git fetch --prune origin` first, bounded.
    Origin,
    /// Read origin as the last fetch left it (`--no-fetch`).
    LastFetch,
}

impl Fetch {
    pub(crate) fn from_no_fetch_flag(no_fetch: bool) -> Self {
        if no_fetch {
            Self::LastFetch
        } else {
            Self::Origin
        }
    }
}

/// Which tickets `frontier` lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Listing {
    ReadyOnly,
    WithInFlight,
}

impl Listing {
    pub(crate) fn from_all_flag(all: bool) -> Self {
        if all {
            Self::WithInFlight
        } else {
            Self::ReadyOnly
        }
    }
}

fn programme_error(error: ProgrammeError) -> CliError {
    match error {
        ProgrammeError::Read { path, cause } => CliError::Read {
            what: "the programme file",
            path,
            cause,
        },
        ProgrammeError::Layout { .. } => CliError::Usage {
            detail: error.to_string(),
        },
        ProgrammeError::Git { .. } | ProgrammeError::OutOfFiles { .. } => CliError::Operational {
            operation: "programme",
            cause: Box::new(error),
        },
    }
}

pub(crate) use crate::cli::stdout::print_stdout;

/// The columns of the terminal on stdout, when stdout is one and the shell
/// exported `COLUMNS`; otherwise every name stays whole. (Platform calls
/// belong to `procs`, and a width probe would be one more unbounded wait.)
fn terminal_width() -> Option<usize> {
    use std::io::IsTerminal;
    if !std::io::stdout().is_terminal() {
        return None;
    }
    std::env::var("COLUMNS")
        .ok()
        .and_then(|text| text.trim().parse::<usize>().ok())
        .filter(|columns| *columns > 0)
}

/// The columns `text` occupies from column 0, tabs advancing to the next
/// multiple of 8.
fn display_width(text: &str) -> usize {
    text.chars().fold(0, |column, c| {
        if c == '\t' {
            (column / 8 + 1) * 8
        } else {
            column + 1
        }
    })
}

/// `name`, cut with `…` only when it would push a line that already
/// occupies `prefix_width` columns past `width`.
fn fit_name(name: &str, prefix_width: usize, width: Option<usize>) -> String {
    let Some(width) = width else {
        return name.to_string();
    };
    let room = width.saturating_sub(prefix_width);
    if name.chars().count() <= room {
        return name.to_string();
    }
    let kept: String = name.chars().take(room.saturating_sub(1)).collect();
    format!("{kept}…")
}

/// What holds a ticket, and for how long, as `frontier --all` and `show`
/// print it.
struct Tip<'a> {
    holder: &'a Holder,
    age_secs: u64,
}

impl Tip<'_> {
    /// `in-flight <branch> <age>` or `claimed <s8> <age>`.
    fn label(&self) -> String {
        let age = format_age(self.age_secs);
        match self.holder {
            Holder::Branch { branch, .. } => format!("in-flight {branch} {age}"),
            Holder::Claim(hold) => format!("claimed {} {age}", hold.holder.short()),
        }
    }

    /// `<branch> <age>` or `claimed <s8> <age>`, as `show` lists it.
    fn holder_text(&self) -> String {
        let age = format_age(self.age_secs);
        match self.holder {
            Holder::Branch { branch, .. } => format!("{branch} {age}"),
            Holder::Claim(hold) => format!("claimed {} {age}", hold.holder.short()),
        }
    }

    /// The holder as `held_by` in JSON: `null` when nothing holds the ticket.
    fn json(tip: Option<&Self>) -> Value {
        match tip {
            None => Value::Null,
            Some(Tip {
                holder: Holder::Branch { branch, .. },
                age_secs,
            }) => json!({"holder": "branch", "branch": branch, "age_secs": age_secs}),
            Some(Tip {
                holder: Holder::Claim(hold),
                age_secs,
            }) => match &hold.holder {
                claim::Holder::Session { id, kind } => json!({
                    "holder": "claim",
                    "session": id,
                    "kind": kind.as_str(),
                    "age_secs": age_secs,
                }),
                claim::Holder::Unreadable => json!({
                    "holder": "claim",
                    "session": null,
                    "kind": null,
                    "age_secs": age_secs,
                }),
            },
        }
    }
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok())
        .unwrap_or(0) // only a clock before 1970 lands here; ages then clamp to 0 rather than fail a read-only listing
}

/// The claim store the read-only views look in, or `None` when there is no
/// state directory.
fn view_store() -> Option<claim::Store> {
    claim_store().ok() // no home directory: no claim can have been written, so a listing marks nothing held
}

/// The stderr line for a ticket its `## Handoff` holds: the reason's first
/// line, without control characters, at most 50 characters.
fn handoff_held_line(id: &str, reason: &str) -> String {
    const LIMIT: usize = 50;
    let first: String = reason
        .lines()
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    let cut = if first.chars().count() > LIMIT {
        format!("{}...", first.chars().take(LIMIT).collect::<String>())
    } else {
        first
    };
    format!("{id} held (handoff): {cut}")
}

fn tip_of(standing: &Standing, now_unix: i64) -> Option<Tip<'_>> {
    match standing {
        Standing::InFlight { holder } => Some(Tip {
            holder,
            age_secs: match holder {
                Holder::Branch {
                    last_commit_unix, ..
                } => age_secs(now_unix, *last_commit_unix),
                Holder::Claim(hold) => age_secs(now_unix, hold.since),
            },
        }),
        Standing::Frontier
        | Standing::Blocked(_)
        | Standing::Held(_)
        | Standing::Closed
        | Standing::OutOfScope => None,
    }
}

/// One text row of `frontier`: only the name is cut to `width`; the
/// prefix, the due mark and the label are counted and kept whole.
fn frontier_row(prefix: &str, mark: &str, name: &str, label: &str, width: Option<usize>) -> String {
    let used = display_width(prefix) + display_width(mark) + display_width(label);
    let name = fit_name(name, used, width);
    format!("{prefix}{mark}{name}{label}\n")
}

fn ticket_json(
    programme: &Programme,
    ticket: &Ticket,
    tip: Option<&Tip<'_>>,
    today: NaiveDate,
) -> Value {
    json!({
        "id": ticket.id,
        "type": ticket.kind.as_str(),
        "mode": ticket.mode.as_str(),
        "repos": programme.repos_of(ticket),
        "name": ticket.name,
        "branch": tip.and_then(|t| match t.holder {
            Holder::Branch { branch, .. } => Some(branch.as_str()),
            Holder::Claim(_) => None,
        }),
        "branch_age_secs": tip.and_then(|t| match t.holder {
            Holder::Branch { .. } => Some(t.age_secs),
            Holder::Claim(_) => None,
        }),
        "held_by": Tip::json(tip),
        "due": ticket.due.map(|date| date.to_string()),
        "overdue": ticket.due.map(|date| is_overdue(date, today)),
    })
}

fn counts_json(counts: &Counts) -> Value {
    json!({
        "open": counts.open,
        "frontier": counts.frontier,
        "blocked": counts.blocked,
        "in_flight": counts.in_flight,
        "held": counts.held,
        "closed": counts.closed,
        "out_of_scope": counts.out_of_scope,
    })
}

/// The `--json` rows of `frontier`, a queued ticket marked `bumped` (f205).
fn frontier_rows(
    programme: &Programme,
    shown: &[(&Ticket, Option<Tip<'_>>)],
    bumped: &BTreeSet<String>,
    today: NaiveDate,
) -> Vec<Value> {
    shown
        .iter()
        .map(|(ticket, tip)| {
            let mut row = ticket_json(programme, ticket, tip.as_ref(), today);
            if let (true, Some(row)) = (bumped.contains(&ticket.id), row.as_object_mut()) {
                row.insert("bumped".to_string(), Value::Bool(true));
            }
            row
        })
        .collect()
}

pub(crate) fn frontier_command(
    dir: &Path,
    listing: Listing,
    format: Format,
    fetch: Fetch,
) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let found = resolve_dir(gate, dir, fetch)?;
    if let (Source::Ref(rev), true) = (&found.source, stderr_is_terminal()) {
        eprintln!("relais: reading {} from {rev}", dir.display());
    }
    let programme = found.load(gate).map_err(programme_error)?;
    let now = now_unix();
    let standings = programme
        .standings(gate, view_store().as_ref(), now)
        .map_err(programme_error)?;
    let today = chrono::Local::now().date_naive();
    let paused = programme.paused(gate, today);
    let mut shown: Vec<(&Ticket, Option<Tip<'_>>)> = programme
        .tickets
        .values()
        .filter_map(|ticket| match (&standings[&ticket.id], listing) {
            (standing, _) if is_ready(standing) && paused.is_none() => Some((ticket, None)),
            (standing @ Standing::InFlight { .. }, Listing::WithInFlight) => {
                Some((ticket, tip_of(standing, now)))
            }
            (Standing::InFlight { .. }, Listing::ReadyOnly)
            | (
                Standing::Frontier
                | Standing::Blocked(_)
                | Standing::Held(_)
                | Standing::Closed
                | Standing::OutOfScope,
                Listing::ReadyOnly | Listing::WithInFlight,
            ) => None,
        })
        .collect();
    order_frontier(&mut shown, |(ticket, _)| ticket.due);
    for ticket in programme.tickets.values() {
        if let Standing::Held(reason) = &standings[&ticket.id] {
            eprintln!("{}", handoff_held_line(&ticket.id, reason));
        }
    }
    if let (true, Some(held)) = (shown.is_empty(), &paused) {
        eprintln!("{} is paused: {}", programme.slug, held.line());
    } else if shown.is_empty() {
        let counts = analysis::counts(&standings);
        let held = if counts.held > 0 {
            format!(", {} held", counts.held)
        } else {
            String::new()
        };
        eprintln!(
            "no open ticket is ready: {} blocked, {} in flight{held}",
            counts.blocked, counts.in_flight
        );
        eprintln!("next: relais programme show {}", dir.display());
    }
    let bumped = bump::queued_ids(&found.repo, &programme.slug);
    let out = match format {
        Format::Json => {
            let rows = frontier_rows(&programme, &shown, &bumped, today);
            format!("{}\n", Value::Array(rows))
        }
        Format::Text => {
            let width = terminal_width();
            let mut text = String::new();
            for (ticket, tip) in &shown {
                let prefix = format!(
                    "{}\t{}/{}\t{}\t",
                    ticket.id,
                    ticket.kind.as_str(),
                    ticket.mode.as_str(),
                    programme.repos_of(ticket).join(",")
                );
                // Under --all every line has five fields: a ready ticket's
                // fifth is empty, so `cut` and `awk` see one shape.
                let label = match (tip, listing) {
                    (Some(t), _) => format!("\t{}", t.label()),
                    (None, Listing::WithInFlight) => "\t".to_string(),
                    (None, Listing::ReadyOnly) => String::new(),
                };
                let mut mark = due_mark(ticket.due, today);
                if bumped.contains(&ticket.id) {
                    mark = format!("[bumped] {mark}");
                }
                text.push_str(&frontier_row(&prefix, &mark, &ticket.name, &label, width));
            }
            text
        }
    };
    print_stdout(&out)?;
    Ok(CliOutcome::Accepted)
}

// holds-until: 2027-03-01 — the programme command surface is split into a module per command once the fleet-orchestrator tickets settle
pub(crate) fn show_command(
    dir: &Path,
    format: Format,
    fetch: Fetch,
) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let found = resolve_dir(gate, dir, fetch)?;
    let programme = found.load(gate).map_err(programme_error)?;
    let now = now_unix();
    let standings = programme
        .standings(gate, view_store().as_ref(), now)
        .map_err(programme_error)?;
    let counts = analysis::counts(&standings);
    let blocked: Vec<(&Ticket, &Vec<String>)> = programme
        .tickets
        .values()
        .filter_map(|t| match &standings[&t.id] {
            Standing::Blocked(by) => Some((t, by)),
            Standing::Frontier
            | Standing::InFlight { .. }
            | Standing::Held(_)
            | Standing::Closed
            | Standing::OutOfScope => None,
        })
        .collect();
    let in_flight: Vec<(&Ticket, Tip<'_>)> = programme
        .tickets
        .values()
        .filter_map(|t| tip_of(&standings[&t.id], now).map(|tip| (t, tip)))
        .collect();
    let held: Vec<(&Ticket, &String)> = programme
        .tickets
        .values()
        .filter_map(|t| match &standings[&t.id] {
            Standing::Held(reason) => Some((t, reason)),
            Standing::Frontier
            | Standing::Blocked(_)
            | Standing::InFlight { .. }
            | Standing::Closed
            | Standing::OutOfScope => None,
        })
        .collect();
    let (decisions, map_notes) = decisions_view(&programme);
    let out = match format {
        Format::Json => format!(
            "{}\n",
            json!({
                "destination": programme.map.destination,
                "source": found.source.label(),
                "counts": counts_json(&counts),
                "blocked": blocked.iter().map(|(t, by)| json!({
                    "id": t.id, "name": t.name, "blocked_by": by,
                })).collect::<Vec<_>>(),
                "held": held.iter().map(|(t, reason)| json!({
                    "id": t.id, "name": t.name, "reason": reason,
                })).collect::<Vec<_>>(),
                "in_flight": in_flight.iter().map(|(t, tip)| json!({
                    "id": t.id, "name": t.name,
                    "branch": match tip.holder {
                        Holder::Branch { branch, .. } => Some(branch.as_str()),
                        Holder::Claim(_) => None,
                    },
                    "branch_age_secs": match tip.holder {
                        Holder::Branch { .. } => Some(tip.age_secs),
                        Holder::Claim(_) => None,
                    },
                    "held_by": Tip::json(Some(tip)),
                })).collect::<Vec<_>>(),
                "decisions": decisions.iter().map(|d| json!({
                    "id": d.id, "name": d.name, "gist": d.gist.unwrap_or(""),
                })).collect::<Vec<_>>(),
                "map_notes": map_notes,
            })
        ),
        Format::Text => {
            let mut text = format!(
                "Destination\n{}\n\nRead from {}\n\n",
                programme.map.destination,
                found.source.label()
            );
            let held_count = if counts.held > 0 {
                format!(", held {}", counts.held)
            } else {
                String::new()
            };
            text.push_str(&format!(
                "open {} (frontier {}, blocked {}, in flight {}{held_count}), closed {}, out of scope {}\n",
                counts.open,
                counts.frontier,
                counts.blocked,
                counts.in_flight,
                counts.closed,
                counts.out_of_scope
            ));
            if !blocked.is_empty() {
                text.push_str("\nBlocked\n");
                for (ticket, by) in &blocked {
                    text.push_str(&format!(
                        "  {} ({}): blocked by {}\n",
                        ticket.name,
                        ticket.id,
                        by.join(", ")
                    ));
                }
            }
            if !held.is_empty() {
                text.push_str("\nHeld (handoff)\n");
                for (ticket, reason) in &held {
                    text.push_str(&format!("  {}\n", handoff_held_line(&ticket.id, reason)));
                }
            }
            if !in_flight.is_empty() {
                text.push_str("\nIn flight\n");
                for (ticket, tip) in &in_flight {
                    text.push_str(&format!(
                        "  {} ({}): {}\n",
                        ticket.name,
                        ticket.id,
                        tip.holder_text()
                    ));
                }
            }
            if !decisions.is_empty() {
                text.push_str("\nDecisions\n");
                for decision in &decisions {
                    let head = format!("  {} ({}): ", clean_text(decision.name), decision.id);
                    let gist = decision
                        .gist
                        .filter(|g| !g.is_empty())
                        .unwrap_or("(no gist)");
                    text.push_str(&format!("{head}{}\n", fit_line(&head, gist)));
                }
            }
            if !map_notes.is_empty() {
                text.push_str("\nMap notes (hand-written, from map.md)\n");
                for note in &map_notes {
                    text.push_str(&format!("  {}\n", fit_line("  ", note)));
                }
            }
            text
        }
    };
    print_stdout(&out)?;
    Ok(CliOutcome::Accepted)
}

/// One closed ticket's line of the decisions `show` derives.
struct Decision<'a> {
    id: &'a str,
    name: &'a str,
    gist: Option<&'a str>,
}

/// The decisions of the closed tickets, in id order (the digits of the
/// first number compared as a number, so `t2` precedes `t10`), and the
/// map's hand-written lines that link none of them.
fn decisions_view(programme: &Programme) -> (Vec<Decision<'_>>, Vec<String>) {
    let mut closed: Vec<&Ticket> = programme
        .tickets
        .values()
        .filter(|t| t.status == Status::Closed)
        .collect();
    closed.sort_by_cached_key(|t| id_order_key(&t.id));
    let notes = programme
        .map
        .decisions
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter(|line| !closed.iter().any(|t| analysis::links(line, &t.id)))
        .map(str::to_string)
        .collect();
    let decisions = closed
        .iter()
        .map(|t| Decision {
            id: &t.id,
            name: &t.name,
            gist: t.gist.as_deref(),
        })
        .collect();
    (decisions, notes)
}

/// `<letters><number><rest>` of an id as a sortable key. The number is
/// compared by its digit count, then its digits (leading zeros dropped), so
/// no length overflows and `t2` precedes `t10`.
fn id_order_key(id: &str) -> (String, usize, String, String) {
    let letters: String = id.chars().take_while(|c| !c.is_ascii_digit()).collect();
    let after = &id[letters.len()..];
    let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
    let rest = after[digits.len()..].to_string();
    let digits = digits.trim_start_matches('0').to_string();
    (letters, digits.len(), digits, rest)
}

/// `text` with each control character as a space and whitespace runs
/// collapsed to one, so one line stays one line on a terminal.
fn clean_text(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// `text` for a terminal, cleaned, and cut on a character boundary so that
/// `head` and the text fit in 80 characters (at least 20 of the text),
/// ending `...`.
fn fit_line(head: &str, text: &str) -> String {
    let clean = clean_text(text);
    let room = 80usize.saturating_sub(head.chars().count()).max(20);
    if clean.chars().count() <= room {
        return clean;
    }
    let kept: String = clean.chars().take(room - 3).collect();
    format!("{kept}...")
}

/// The id checks of `check`: each word-id ticket against its reservation
/// ref, and with `with_ref` each ticket the branch added against the ref it
/// was reserved under. Fetches the slug's refs first unless `fetch` says
/// not to; a fetch that fails leaves them unverified.
fn id_allocation_warnings(
    gate: &greenlift_programme::programme::gitgate::Gate,
    dir: &Path,
    fetch: Fetch,
    with_ref: Option<&str>,
) -> Result<analysis::IdAllocation, CliError> {
    let located = load::locate(gate, dir).map_err(programme_error)?;
    let own = load::branch_ticket_ids(&located.checkout, &located.slug).map_err(programme_error)?;
    let remote = "origin";
    let fetched = match fetch {
        Fetch::Origin if ids::remote_exists(&located.checkout, remote) => {
            match ids::fetch_reservations(&located.checkout, remote, &located.slug) {
                Ok(()) => true,
                Err(cause) => {
                    eprintln!("relais: warning: cannot fetch the id refs of {remote}: {cause}");
                    false
                }
            }
        }
        Fetch::Origin | Fetch::LastFetch => false,
    };
    let reservations =
        ids::read_reservations(&located.checkout, &located.slug).map_err(|cause| {
            CliError::Operational {
                operation: "programme check: reading the id refs",
                cause: cause.into(),
            }
        })?;
    let added = match with_ref {
        Some(rev) => {
            let base = load::merge_base(gate, &located.checkout, rev).map_err(programme_error)?;
            let on_base = load::ticket_stems_at(gate, &located.checkout, &located.slug, &base)
                .map_err(programme_error)?;
            let on_ref = load::ticket_stems_at(gate, &located.checkout, &located.slug, rev)
                .map_err(programme_error)?;
            Some(
                own.iter()
                    .filter(|stem| !on_base.contains(*stem) && !on_ref.contains(*stem))
                    .cloned()
                    .collect::<BTreeSet<String>>(),
            )
        }
        None => None,
    };
    Ok(analysis::id_allocation(
        &located.slug,
        &own,
        added.as_ref(),
        &reservations,
        if fetched {
            analysis::Fetch::Done
        } else {
            analysis::Fetch::NotDone
        },
    ))
}

// holds-until: 2027-03-01 — the programme command surface is split into a module per command once the fleet-orchestrator tickets settle
pub(crate) fn check_command(
    dir: &Path,
    format: Format,
    fetch: Fetch,
    with_ref: Option<&str>,
) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    if let Some(rev) = with_ref {
        if rev.is_empty() || rev.starts_with('-') {
            return Err(CliError::Usage {
                detail: format!(
                    "--with-ref `{rev}`: a ref is not empty and does not start with `-`"
                ),
            });
        }
    }
    let found = resolve_dir(gate, dir, fetch)?;
    let programme = found.load(gate).map_err(programme_error)?;
    let tag = ref_tag(&found.source);
    let mut problems = programme.problems();
    let duplicates = match with_ref {
        // The programme may be read from origin (the branch's work on it
        // being older), so the branch's own tickets come from the named
        // checkout's files, and git runs there, never in `dir`, which may
        // be absent on disk.
        Some(rev) => {
            let located = load::locate(gate, dir).map_err(programme_error)?;
            let own = load::branch_ticket_ids(&located.checkout, &located.slug)
                .map_err(programme_error)?;
            let from_ref =
                load::added_since_merge_base(gate, &located.checkout, &located.slug, rev)
                    .map_err(programme_error)?;
            analysis::duplicate_ids(&own, Some((&from_ref, rev)), dir)
        }
        None => {
            let own: BTreeSet<String> = programme
                .tickets
                .keys()
                .chain(&programme.unreadable)
                .cloned()
                .collect();
            analysis::duplicate_ids(&own, None, dir)
        }
    };
    // Under `--with-ref` the duplicates name the checkout's files, not the
    // ref's, so they carry no `(<ref>) ` tag.
    let duplicate_tag = match with_ref {
        Some(_) => "",
        None => tag.as_str(),
    };
    let print = |found: &[greenlift_programme::programme::model::Problem], tag: &str| {
        for problem in found {
            eprintln!(
                "{}:{}: {tag}{}",
                dir.join(&problem.file).display(),
                problem.line,
                problem.message
            );
        }
    };
    print(&problems, &tag);
    print(&duplicates, duplicate_tag);
    problems.extend(duplicates);
    if !problems.is_empty() {
        eprintln!("{} problems", problems.len());
    }
    let mut warnings = analysis::warnings(&programme.map, &programme.tickets);
    // Report-only until the CI job turns the id checks on: they print as
    // warnings and leave the exit code alone.
    let allocation = id_allocation_warnings(gate, dir, fetch, with_ref)?;
    if allocation.unverified {
        eprintln!(
            "unverified: id refs not fetched; run git fetch origin '+refs/programmes/ids/*:refs/programmes/ids/*'"
        );
    }
    warnings.extend(allocation.problems);
    for warning in &warnings {
        eprintln!(
            "{}:{}: {tag}warning: {}",
            dir.join(&warning.file).display(),
            warning.line,
            warning.message
        );
    }
    if format == Format::Json {
        let rows = |found: &[greenlift_programme::programme::model::Problem]| -> Vec<Value> {
            found
                .iter()
                .map(|p| {
                    json!({
                        "path": dir.join(&p.file).display().to_string(),
                        "line": p.line,
                        "message": p.message,
                    })
                })
                .collect()
        };
        print_stdout(&format!(
            "{}\n",
            json!({
                "problems": rows(&problems),
                "warnings": rows(&warnings),
                "source": found.source.label(),
            })
        ))?;
    }
    Ok(if problems.is_empty() {
        CliOutcome::Accepted
    } else {
        CliOutcome::InvalidInput
    })
}

/// The directory `list` searches when `--root` is not given: the parent of
/// the current repository's main checkout, else the working directory itself.
pub(crate) fn default_root(
    gate: &greenlift_programme::programme::gitgate::Gate,
) -> Result<PathBuf, CliError> {
    let cwd = std::env::current_dir().map_err(CliError::Cwd)?;
    Ok(main_checkout(gate, &cwd)
        .ok()
        .and_then(|repo| repo.parent().map(Path::to_path_buf))
        .unwrap_or(cwd))
}

/// The directories a scan skipped because git ran out of file descriptors,
/// even alone after the git gate drained: said in one summary on stderr,
/// not one line each.
#[derive(Default)]
struct OutOfFiles(Vec<PathBuf>);

impl OutOfFiles {
    /// Keeps `dir` when `error` is git out of file descriptors; `false`
    /// for any other error, which the caller reports as before.
    fn took(&mut self, error: &ProgrammeError, dir: &Path) -> bool {
        let took = error.is_out_of_files();
        if took {
            self.0.push(dir.to_path_buf());
        }
        took
    }

    /// [`OutOfFiles::took`] for a load that failed as a [`CliError`]: its
    /// operational cause is the programme error.
    fn took_cli(&mut self, error: &CliError, dir: &Path) -> bool {
        match error {
            CliError::Operational { cause, .. } => cause
                .downcast_ref::<ProgrammeError>()
                .is_some_and(|error| self.took(error, dir)),
            CliError::Home(_)
            | CliError::Cwd(_)
            | CliError::Locate(_)
            | CliError::Read { .. }
            | CliError::Invalid { .. }
            | CliError::Usage { .. }
            | CliError::NoDataset { .. }
            | CliError::Amend(_)
            | CliError::AppendPolicy { .. }
            | CliError::SharedStateAbsent { .. } => false,
        }
    }

    fn extend(&mut self, dirs: &[PathBuf]) {
        self.0.extend_from_slice(dirs);
    }

    fn any(&self) -> bool {
        !self.0.is_empty()
    }

    /// The summary, once, when anything was skipped.
    fn report(&self) {
        if self.any() {
            eprint!(
                "{}",
                greenlift_programme::programme::gitgate::skipped_summary(
                    &self.0,
                    greenlift_programme::programme::gitgate::soft_limit()
                )
            );
        }
    }
}

/// How many repositories `list` fetches at once.
const FETCH_PARALLEL: usize = 8;

/// Whether stderr is a terminal: progress lines go only there.
fn stderr_is_terminal() -> bool {
    use std::io::IsTerminal;
    std::io::stderr().is_terminal()
}

/// `f` over `items` on up to [`FETCH_PARALLEL`] threads, the results in
/// the items' order. Every git call costs a process, so the repositories
/// under a root are read side by side, as they are fetched.
fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: std::sync::Mutex<Vec<(usize, R)>> = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..FETCH_PARALLEL.min(items.len()) {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(item) = items.get(index) else {
                    break;
                };
                let mapped = f(item);
                results
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push((index, mapped));
            });
        }
    });
    let mut results = results
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    results.sort_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

/// Fetches origin in each of `repos` that has one, up to
/// [`FETCH_PARALLEL`] at once, and names each failure on stderr, in
/// repository order, before anything else is printed (SPEC §31). A
/// failure leaves the last fetch to be read and never changes the exit code.
fn fetch_all(gate: &greenlift_programme::programme::gitgate::Gate, repos: &[PathBuf]) {
    let with_origin: Vec<&PathBuf> = repos.iter().filter(|r| load::has_origin(gate, r)).collect();
    if with_origin.is_empty() {
        return;
    }
    if stderr_is_terminal() {
        let what = match with_origin.as_slice() {
            [one] => one.file_name().map_or_else(
                || one.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            ),
            many => format!("{} repositories", many.len()),
        };
        eprintln!("relais: fetching {what} (--no-fetch skips)");
    }
    let failures: Vec<(usize, load::FetchFailure)> = par_map(&with_origin, |repo| {
        load::fetch_origin(gate, repo, load::FETCH_BACKSTOP)
    })
    .into_iter()
    .enumerate()
    .filter_map(|(index, fetched)| fetched.err().map(|failure| (index, failure)))
    .collect();
    let mut out_of_files = 0;
    for (index, failure) in &failures {
        if failure.is_out_of_files() {
            out_of_files += 1;
            continue;
        }
        eprintln!(
            "relais: {}: fetch failed ({failure}); reading the last fetch",
            with_origin[*index].display()
        );
    }
    // Out of file descriptors is one cause for them all: one line.
    if out_of_files > 0 {
        eprintln!(
            "relais: {out_of_files} of {} fetches failed: too many open files \
             (raise ulimit -n); reading the last fetch",
            with_origin.len()
        );
    }
    if !failures.is_empty() {
        eprintln!("relais: run with --no-fetch to skip fetching");
    }
}

/// Locates `dir`, fetches its repository unless told not to, resolves
/// where to read it from (SPEC §31) and names on stderr what the
/// resolution set aside or skipped.
fn resolve_dir(
    gate: &greenlift_programme::programme::gitgate::Gate,
    dir: &Path,
    fetch: Fetch,
) -> Result<Found, CliError> {
    let located = load::locate(gate, dir).map_err(programme_error)?;
    match fetch {
        Fetch::Origin => fetch_all(gate, std::slice::from_ref(&located.repo)),
        Fetch::LastFetch => {}
    }
    let resolved = load::resolve(gate, &located).map_err(programme_error)?;
    for note in &resolved.notes {
        eprintln!("relais: {note}");
    }
    Ok(resolved.found)
}

/// `(<ref>) ` before a message whose line numbers are the ref's, not the
/// files on disk; nothing when the files were read.
fn ref_tag(source: &Source) -> String {
    match source {
        Source::WorkingTree => String::new(),
        Source::Ref(rev) => format!("({rev}) "),
    }
}

// holds-until: 2027-03-01 — the programme command surface is split into a module per command once the fleet-orchestrator tickets settle
/// One `list` row: map path, destination, counts, source, status, pause,
/// and main's CI for a map the tick drives.
type ListRow = (
    PathBuf,
    String,
    Counts,
    String,
    &'static str,
    Option<greenlift_programme::programme::pause::Held>,
    Option<list::MainCiView>,
);

// holds-until: 2027-03-01 — `list` is split into its read, its rows and its print once the fleet-orchestrator tickets settle
pub(crate) fn list_command(
    root: Option<&Path>,
    format: Format,
    fetch: Fetch,
) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let root = match root {
        Some(root) => root.to_path_buf(),
        None => default_root(gate)?,
    };
    // A repository that holds no programme anywhere, as of its last fetch,
    // is neither fetched nor read: most repositories under a root have none.
    let all = load::repositories(&root).map_err(programme_error)?;
    let holds = par_map(&all, |repo| load::may_hold_programmes(gate, repo));
    let repos: Vec<PathBuf> = all
        .into_iter()
        .zip(holds)
        .filter_map(|(repo, holds)| holds.then_some(repo))
        .collect();
    match fetch {
        Fetch::Origin => fetch_all(gate, &repos),
        Fetch::LastFetch => {}
    }
    let mut rows: Vec<ListRow> = Vec::new();
    let mut outcome = CliOutcome::Accepted;
    let mut found_all = Vec::new();
    let mut out_of_files = OutOfFiles::default();
    for (repo, found) in repos
        .iter()
        .zip(par_map(&repos, |repo| load::programmes_of(gate, repo)))
    {
        match found {
            Ok(listed) => {
                for note in &listed.notes {
                    eprintln!("relais: {note}");
                }
                // A programme that could not be selected fails the listing's
                // status as the whole repository used to, but not its rows.
                if !listed.unreadable.is_empty() || !listed.out_of_files.is_empty() {
                    outcome = CliOutcome::OperationalFailure;
                }
                out_of_files.extend(&listed.out_of_files);
                found_all.extend(listed.found);
            }
            Err(error) => {
                if !out_of_files.took(&error, repo) {
                    eprintln!("relais: {}: {error}", repo.display());
                }
                outcome = CliOutcome::OperationalFailure;
            }
        }
    }
    let store = view_store();
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let now = now_unix();
    let today = chrono::Local::now().date_naive();
    let loaded_all = par_map(&found_all, |found| {
        found.load(gate).and_then(|programme| {
            programme
                .standings(gate, store.as_ref(), now)
                .map(|s| (programme, s))
        })
    });
    for (found, loaded) in found_all.iter().zip(loaded_all) {
        let dir = found.dir();
        match loaded {
            Ok((programme, standings)) => {
                let destination = programme
                    .map
                    .destination
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_string();
                rows.push((
                    dir.join(greenlift_programme::programme::model::MAP_FILE),
                    destination,
                    analysis::counts(&standings),
                    found.source.label().to_string(),
                    programme.map.status_label(),
                    programme.paused(gate, today),
                    // Only a map the tick drives is guarded: the rest say nothing.
                    matches!(
                        programme.map.status(),
                        Some(
                            greenlift_programme::programme::model::MapStatus::Approved
                                | greenlift_programme::programme::model::MapStatus::Standing
                        )
                    )
                    .then(|| list::main_ci_view(gate, &state_dir, found)),
                ));
            }
            Err(error) => {
                if !out_of_files.took(&error, &dir) {
                    eprintln!("relais: {}: {error}", dir.display());
                }
                outcome = CliOutcome::OperationalFailure;
            }
        }
    }
    out_of_files.report();
    let out = match format {
        Format::Json => {
            let items: Vec<Value> = rows
                .iter()
                .map(|(path, destination, counts, source, status, paused, main_ci)| {
                    json!({
                        "path": path.display().to_string(),
                        "destination": destination,
                        "open": counts.open,
                        "frontier": counts.frontier,
                        "closed": counts.closed,
                        "source": source,
                        "status": status,
                        "paused": paused.as_ref().map(|held| json!({
                            "reason": held.reason,
                            "until": held.until,
                            "unreadable": held.unreadable,
                        })),
                        "main_ci": main_ci.as_ref().map(list::MainCiView::json),
                    })
                })
                .collect();
            format!("{}\n", Value::Array(items))
        }
        Format::Text => rows
            .iter()
            .map(|(path, destination, counts, source, status, paused, main_ci)| {
                // A paused programme adds a sixth field: its reason and `until`.
                let pause = paused
                    .as_ref()
                    .map_or_else(String::new, |held| format!("\tpaused: {}", held.line()));
                let main_ci = main_ci
                    .as_ref()
                    .map_or_else(String::new, list::MainCiView::suffix);
                format!(
                    "{}\t{destination}\topen {} frontier {} closed {}\t{source}\t{status}{pause}{main_ci}\n",
                    path.display(),
                    counts.open,
                    counts.frontier,
                    counts.closed
                )
            })
            .collect(),
    };
    print_stdout(&out)?;
    Ok(outcome)
}

/// The session id a claim command writes under: `--session`, else the
/// environment's. The parent-PID fallback names a terminal tab, not a
/// session, and a claim under it would never be released by its owner.
fn writing_session(explicit: Option<&str>) -> Result<String, CliError> {
    use relais::coordinator::{resolve_session, SessionSource};
    if let Some(session) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(session.to_string());
    }
    let resolved = resolve_session();
    match resolved.source {
        SessionSource::ParentPidFallback => Err(CliError::Usage {
            detail: "no session id: pass --session <id>, or set RELAIS_SESSION_ID or CLAUDE_CODE_SESSION_ID"
                .to_string(),
        }),
        SessionSource::Override | SessionSource::ClaudeCode => Ok(resolved.id),
    }
}

fn claim_store() -> Result<claim::Store, CliError> {
    let state = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    Ok(claim::Store::in_state_dir(&state))
}

fn claim_io(error: claim::ClaimError) -> CliError {
    CliError::Operational {
        operation: "programme claims",
        cause: Box::new(error),
    }
}

/// A claim failure as the command's outcome: a lock that stayed held is
/// exit 1 with the retry command on stderr; anything else is an error.
fn claim_outcome(error: claim::ClaimError, retry: &str) -> Result<CliOutcome, CliError> {
    match error {
        claim::ClaimError::LockTimeout { .. } => {
            eprintln!("relais: {error}");
            eprintln!("next: {retry}");
            Ok(CliOutcome::OperationalFailure)
        }
        claim::ClaimError::Io { .. } | claim::ClaimError::Encode { .. } => Err(claim_io(error)),
    }
}

/// Moves the session's other `work` claims to `now` after a claim command
/// has done its own work. Best effort: the programme locks are waited for
/// up to `ONCE_GRACE` in total, and a failure or a lock still busy is a warning on
/// stderr, never the command's exit status, because the claim the person
/// asked for is already written.
fn refresh_session_best_effort(
    state: &std::sync::Arc<dyn relais::shared_state::SharedState>,
    store: &claim::Store,
    session: &str,
    now: i64,
) {
    let pass = relais::shared_state::node::refresh_session(state, store, session, now, None);
    if let Err(error) = pass.shared {
        eprintln!("relais: warning: shared claims: {error}");
    }
    match pass.local {
        Ok(pass) => {
            for line in pass.failure_lines() {
                eprintln!("relais: warning: {line}");
            }
            let busy = pass.skipped.saturating_sub(pass.failures.len());
            if busy > 0 {
                eprintln!(
                    "relais: warning: {busy} programme(s) were busy; your other claims there refresh at your next claim"
                );
            }
        }
        Err(error) => eprintln!("relais: warning: claims: {error}"),
    }
}

fn dir_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// `text` as one shell word: unchanged when it holds only characters a
/// shell leaves alone, else single-quoted.
fn shell_quote(text: &str) -> String {
    let plain = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-./:=@%+,".contains(c));
    if plain {
        text.to_string()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

/// ` --dir <dir>` for a suggested command, or nothing without `--dir`.
fn dir_argument(dir: Option<&Path>) -> String {
    dir.map_or_else(String::new, |dir| {
        format!(" --dir {}", shell_quote(&dir.to_string_lossy()))
    })
}

/// A programme read for selection and claiming, with the directory it was
/// read from.
struct Loaded {
    state: claim::ProgrammeState,
    ticket_repos: TicketRepos,
    dir: PathBuf,
    map: MapDoc,
    paused: Option<greenlift_programme::programme::pause::Held>,
    source: Source,
}

/// Why a claim on a ticket of the map at `dir` is refused, as the line
/// `claim` prints: the reason and the next step, then where the
/// map was read from when that was a ref, which a fetch may have outdated.
fn claim_refusal_line(slug: &str, refusal: ClaimRefusal, dir: &Path, source: &Source) -> String {
    let reason = match refusal {
        ClaimRefusal::Proposed => {
            format!("{slug} is proposed: approve it first (programme skill, Chart step 5)")
        }
        ClaimRefusal::Abandoned => {
            format!("{slug} is abandoned: file new work in the follow-ups map")
        }
        ClaimRefusal::InvalidStatus => invalid_map_line(slug, dir),
    };
    match source {
        Source::WorkingTree => reason,
        Source::Ref(rev) => {
            format!("{reason} (read from {rev}; git fetch origin if the approval just merged)")
        }
    }
}

/// Whether the tick drives the map: `approved` or `standing` (ADR-0097). A
/// legacy map has no tick, and a hand drive stays as it was.
fn tick_driven(map: &MapDoc) -> bool {
    use greenlift_programme::programme::model::MapStatus;
    matches!(
        map.metadata,
        MapMetadata::Set {
            status: MapStatus::Approved | MapStatus::Standing,
            ..
        }
    )
}

/// The refusal of a hand `claim` or `launch` on a map the tick drives: the
/// tick is the one driver, nothing was claimed or started, and the way to
/// drive by hand.
fn refuse_tick_driven(slug: &str, repo: &str, id: &str) -> CliOutcome {
    eprintln!("relais: refused: {repo} {slug} {id}: {slug} is driven by the tick");
    eprintln!("nothing claimed, nothing started");
    eprintln!("next: set `pause` in map.md to drive by hand");
    CliOutcome::NeedsDecision
}

/// Why a paused programme starts nothing: its reason and `until`.
fn paused_line(slug: &str, held: &greenlift_programme::programme::pause::Held) -> String {
    format!("{slug} is paused: {}", held.line())
}

fn invalid_map_line(slug: &str, dir: &Path) -> String {
    format!(
        "{slug} has invalid map status: run relais programme check {}",
        shell_quote(&dir.to_string_lossy())
    )
}

/// What `next` skips a map that is not runnable with: the line it prints
/// and the outcome of asking for it by name.
struct Skipped {
    line: String,
    outcome: CliOutcome,
    kind: SkipKind,
}

/// Why a map is not runnable, as far as the parked path cares.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SkipKind {
    Invalid,
    Proposed,
    Finished,
    Paused,
}

fn skipped(
    slug: &str,
    map: &MapDoc,
    paused: Option<&greenlift_programme::programme::pause::Held>,
    dir: &Path,
    source: &Source,
) -> Option<Skipped> {
    if map.runnable() {
        return paused.map(|held| Skipped {
            line: paused_line(slug, held),
            outcome: CliOutcome::Parked,
            kind: SkipKind::Paused,
        });
    }
    let parked = |line: String, kind: SkipKind| Skipped {
        line,
        outcome: CliOutcome::Parked,
        kind,
    };
    Some(match map.metadata {
        MapMetadata::Invalid => Skipped {
            line: invalid_map_line(slug, dir),
            outcome: CliOutcome::InvalidInput,
            kind: SkipKind::Invalid,
        },
        MapMetadata::Legacy | MapMetadata::Set { .. } => match map.claim_refusal() {
            Some(refusal) => parked(
                claim_refusal_line(slug, refusal, dir, source),
                if map.awaits_approval() {
                    SkipKind::Proposed
                } else {
                    SkipKind::Finished
                },
            ),
            None => parked(
                format!("{slug} is {}: nothing left to pick", map.status_label()),
                SkipKind::Finished,
            ),
        },
    })
}

/// The repositories the board is asked about for each open ticket of a
/// programme: the map's own and the ticket's `repos`, by ticket id.
type TicketRepos = BTreeMap<String, Vec<String>>;

fn programme_state(
    gate: &greenlift_programme::programme::gitgate::Gate,
    found: &Found,
    store: &claim::Store,
    now: i64,
) -> Result<
    (
        claim::ProgrammeState,
        TicketRepos,
        MapDoc,
        Option<greenlift_programme::programme::pause::Held>,
    ),
    CliError,
> {
    use greenlift_programme::programme::model::Status;
    let programme = found.load(gate).map_err(programme_error)?;
    let paused = programme.paused(gate, chrono::Local::now().date_naive());
    let standings = programme
        .standings(gate, Some(store), now)
        .map_err(programme_error)?;
    let key = programme.claim_key(gate).map_err(programme_error)?;
    let mut ready: Vec<&Ticket> =
        greenlift_programme::programme::frontier::ready_tickets(&programme, &standings).collect();
    order_frontier(&mut ready, |ticket| ticket.due);
    // A map that is not runnable, or is paused, offers nothing to `next`.
    let runnable = programme.map.runnable() && paused.is_none();
    let ticket_repos: TicketRepos = programme
        .tickets
        .values()
        .filter(|ticket| ticket.status == Status::Open)
        .map(|ticket| {
            let mut repos = programme.repos_of(ticket);
            repos.push(programme.default_repo());
            repos.sort();
            repos.dedup();
            (ticket.id.clone(), repos)
        })
        .collect();
    let state = claim::ProgrammeState {
        repo: dir_name(&programme.repo_dir),
        repo_path: programme.repo_dir.display().to_string(),
        slug: programme.slug.clone(),
        key,
        ready: ready
            .into_iter()
            .filter(|_| runnable)
            .map(|ticket| claim::ReadyTicket {
                id: ticket.id.clone(),
                name: ticket.name.clone(),
                due: ticket.due,
                mode: ticket.mode,
            })
            .collect(),
        open: programme
            .tickets
            .values()
            .filter(|ticket| ticket.status == Status::Open)
            .map(|ticket| (ticket.id.clone(), ticket.name.clone()))
            .collect(),
        closed: programme
            .tickets
            .values()
            .filter(|ticket| ticket.status != Status::Open)
            .map(|ticket| ticket.id.clone())
            .collect(),
        branch_held: standings
            .iter()
            .filter(|(_, standing)| {
                matches!(
                    standing,
                    Standing::InFlight {
                        holder: Holder::Branch { .. }
                    }
                )
            })
            .map(|(id, _)| id.clone())
            .collect(),
    };
    Ok((state, ticket_repos, programme.map, paused))
}

/// What a verb says when a bare word pair names no single ticket.
pub(crate) fn unresolved_message(slug: &str, pair: &str, unresolved: &load::Unresolved) -> String {
    match unresolved {
        load::Unresolved::NoMatch => {
            format!("no ticket {pair} in {slug}; list them with: relais programme ids {slug}")
        }
        load::Unresolved::Ambiguous(stems) => format!(
            "{pair} names {} tickets in {slug}; use one full stem:\n{}",
            stems.len(),
            stems.join("\n")
        ),
    }
}

/// `id` as a ticket stem of the map: a full stem unchanged, a bare word pair
/// resolved to the one ticket it starts. A pair that names none, or several,
/// is reported on stderr and ends the verb with [`CliOutcome::NoSuchTicket`].
pub(crate) fn resolve_ticket_id<'a>(
    slug: &str,
    id: &str,
    stems: impl IntoIterator<Item = &'a str>,
) -> Result<String, CliOutcome> {
    load::resolve_ticket(id, stems).map_err(|unresolved| {
        eprintln!("relais: {}", unresolved_message(slug, id, &unresolved));
        CliOutcome::NoSuchTicket
    })
}

/// [`resolve_ticket_id`] against every ticket of `state`, open or closed.
pub(crate) fn resolve_in_state(
    state: &claim::ProgrammeState,
    slug: &str,
    id: &str,
) -> Result<String, CliOutcome> {
    resolve_ticket_id(
        slug,
        id,
        state
            .open
            .keys()
            .map(String::as_str)
            .chain(state.closed.iter().map(String::as_str)),
    )
}

/// The programme `slug` of the repository `dir` is inside (default: the
/// current directory), as the claim commands read it.
fn claim_target(
    gate: &greenlift_programme::programme::gitgate::Gate,
    slug: &str,
    dir: Option<&Path>,
    store: &claim::Store,
    now: i64,
) -> Result<Loaded, CliError> {
    claim_target_read(gate, slug, dir, store, now, Fetch::LastFetch)
}

/// [`claim_target`], fetching origin first when `fetch` says so.
fn claim_target_read(
    gate: &greenlift_programme::programme::gitgate::Gate,
    slug: &str,
    dir: Option<&Path>,
    store: &claim::Store,
    now: i64,
    fetch: Fetch,
) -> Result<Loaded, CliError> {
    let base = match dir {
        Some(dir) => dir.to_path_buf(),
        None => std::env::current_dir().map_err(CliError::Cwd)?,
    };
    let relative = Path::new("docs").join("programmes").join(slug);
    let main = main_checkout(gate, &base).map_err(programme_error)?;
    let candidates = [base.join(&relative), main.join(&relative)];
    let programme_dir = candidates
        .iter()
        .find(|candidate| candidate.is_dir())
        .unwrap_or(&candidates[1]);
    let found = resolve_dir(gate, programme_dir, fetch)?;
    let (state, ticket_repos, map, paused) = programme_state(gate, &found, store, now)?;
    Ok(Loaded {
        state,
        ticket_repos,
        dir: programme_dir.clone(),
        map,
        paused,
        source: found.source,
    })
}

// holds-until: 2027-03-01 — the programme command surface is split into a module per command once the fleet-orchestrator tickets settle
pub(crate) fn claim_command(
    slug: &str,
    id: &str,
    dir: Option<&Path>,
    session: Option<&str>,
    contest: claim::Contest,
) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let session = writing_session(session)?;
    let store = claim_store()?;
    let now = now_unix();
    let Loaded {
        state,
        ticket_repos,
        dir: programme_dir,
        map,
        paused,
        source,
    } = claim_target(gate, slug, dir, &store, now)?;
    let id = match resolve_in_state(&state, slug, id) {
        Ok(stem) => stem,
        Err(outcome) => return Ok(outcome),
    };
    let id = id.as_str();
    if let Some(refusal) = map.claim_refusal() {
        eprintln!(
            "{}",
            claim_refusal_line(slug, refusal, &programme_dir, &source)
        );
        return Ok(CliOutcome::NeedsDecision);
    }
    if let Some(held) = paused {
        // A pause stops new work. A session already on its ticket refreshes
        // its own live work claim and goes on (fleet-orchestrator t29).
        // holds-until: 2027-03-01 — this check reads the claims without the
        // lock: a claim released before `take_ticket` is created anew on this
        // paused map, and another session's steal in that window is taken back
        // only by a holder's `--steal` already in flight; a later one is refused
        // while the pause holds. Accepted as a one-command window (t29 Decision
        // log), until the check and the write share one lock.
        if !holds_live_work_claim(&store, &state, id, &session, now)? {
            eprintln!("{}", paused_line(slug, &held));
            return Ok(CliOutcome::NeedsDecision);
        }
    }
    // The tick is the one driver of its maps (f162). A ticket session that
    // refreshes its own live claim goes on.
    // holds-until: 2027-03-01 — this read of the claims shares the lock-free
    // window the pause check above accepts, until that check and the write
    // share one lock.
    if tick_driven(&map)
        && !greenlift_programme::programme::drive::permitted(slug, id)
        && !holds_live_work_claim(&store, &state, id, &session, now)?
    {
        return Ok(refuse_tick_driven(slug, &state.repo, id));
    }
    let repo = &state.repo;
    if !state.open.contains_key(id) {
        // `next` prints `<repo> <slug> drive`: an older caller that reads
        // its third field as a ticket id lands here.
        let hint = if id == "drive" {
            "\ndrive is not a ticket id: claim each id `relais programme next` lists after it"
        } else {
            ""
        };
        return Err(CliError::Usage {
            detail: format!(
                "{repo} {slug} {id}: no open ticket{hint}\nsee: relais programme show {}",
                shell_quote(&programme_dir.to_string_lossy())
            ),
        });
    }
    let steal_flag = match contest {
        claim::Contest::Refuse => "",
        claim::Contest::Steal => " --steal",
    };
    let retry = format!(
        "relais programme claim {slug} {id}{}{steal_flag}",
        dir_argument(dir)
    );
    if matches!(contest, claim::Contest::Refuse)
        && !state.branch_held.contains(id)
        && ticket_repos.contains_key(id)
        && !holds_own_claim(&store, &state, id, &session, now)?
    {
        let repos = ticket_repos.get(id).cloned().unwrap_or_default();
        let key = plan_holder::ticket_key(&state.repo, slug, id);
        let own_branch = format!("prog/{slug}/{id}");
        let holder = ask_plan_holders(&repos, std::slice::from_ref(&key), id)
            .and_then(|entries| first_holder(&entries, &key, &own_branch));
        if let Some(holder) = holder {
            // The board answered without the lock; whether this session has
            // taken the claim meanwhile is read under it.
            let own_now = match store.lock(&state.key, claim::LOCK_WAIT, now) {
                Ok(_lock) => holds_own_claim(&store, &state, id, &session, now)?,
                Err(error) => return claim_outcome(error, &retry),
            };
            if !own_now {
                eprintln!(
                    "relais: {} {slug} {id} is held by {}",
                    state.repo,
                    holder_name(&holder)
                );
                eprintln!("{}", holder_details(&holder));
                eprintln!("next: relais programme next --from {}:{slug}", state.repo);
                eprintln!("to take it over (only when the person says so):");
                eprintln!(
                    "relais programme claim {slug} {id}{} --steal",
                    dir_argument(dir)
                );
                return Ok(CliOutcome::Blocked);
            }
        }
    }
    let shared = super::ctx::shared_state()?;
    match take_ticket(&*shared, &store, &state, id, &session, contest, now)? {
        Err(error) => claim_outcome(error, &retry),
        Ok(claim::Taken::Claimed { how, from }) => {
            eprintln!("relais: {}", claimed_line(&state, slug, id, how, from));
            refresh_session_best_effort(&shared, &store, &session, now);
            record_owner_best_effort(&state.repo, slug, id, &session);
            Ok(CliOutcome::Accepted)
        }
        Ok(claim::Taken::Refused { holder, age_secs }) => {
            eprintln!("relais: {}", held_line(&state, slug, id, &holder, age_secs));
            eprintln!("next: relais programme next --from {repo}:{slug}");
            eprintln!("to take it over (only when the person says so):");
            eprintln!(
                "relais programme claim {slug} {id}{} --steal",
                dir_argument(dir)
            );
            Ok(CliOutcome::Blocked)
        }
    }
}

/// Claims `id` of `state` for `session` as `work`, through the shared state
/// and then the claim file: the core `claim` runs. It prints
/// nothing but the one line a shared hold that could not be given back
/// earns. The inner error is a claim-store failure (a lock that stayed
/// held, or I/O), which each caller reports its own way.
fn take_ticket(
    shared: &dyn relais::shared_state::SharedState,
    store: &claim::Store,
    state: &claim::ProgrammeState,
    id: &str,
    session: &str,
    contest: claim::Contest,
    now: i64,
) -> Result<Result<claim::Taken, claim::ClaimError>, CliError> {
    store.forget_ended(session).map_err(claim_io)?;
    let holder = relais::shared_state::Principal::operator(session.to_string());
    let taken = relais::shared_state::node::claim_ticket(
        shared,
        store,
        &relais::shared_state::TicketClaim {
            key: &state.key,
            closed: &state.closed,
            id,
            holder: &holder,
            repo_display: &state.repo_path,
            contest,
            now,
        },
    )
    .map(|grant| grant.taken);
    match taken {
        Ok(taken) => Ok(Ok(taken)),
        Err(NodeError::Claim(error)) => Ok(Err(error)),
        // The claim file failed after a shared grant and the grant could
        // not be given back: the claim's own outcome still prints, with its
        // retry command, and the release failure is one more line.
        Err(NodeError::Compensation { local, release }) => match *local {
            NodeError::Claim(error) => {
                eprintln!("relais: the shared hold could not be given back: {release}");
                Ok(Err(error))
            }
            local => {
                let joined = NodeError::Compensation {
                    local: Box::new(local),
                    release,
                };
                Err(super::ctx::node_error("claiming the ticket", joined))
            }
        },
        Err(other) => Err(super::ctx::node_error("claiming the ticket", other)),
    }
}

// holds-until: greenbelay has a ticket-only `owner claim` — greenbelay runs in
// the caller's directory and takes its worktree too, so a driver claiming
// from the main checkout takes that checkout (follow-ups f41 Resolution).
/// Mirrors a claim `session` now holds into greenbelay's owner store, when
/// `session` is the Claude Code session this process runs under: greenbelay
/// finds its session from the parent processes, never from an argument. The
/// programme lock is released by now. Never changes the exit status.
fn record_owner_best_effort(repo: &str, slug: &str, id: &str, session: &str) {
    use greenlift_programme::programme::owner_record;
    let host = std::env::var("CLAUDE_CODE_SESSION_ID").unwrap_or_default();
    if host.is_empty() || host != session {
        return;
    }
    let key = owner_record::ticket_key(repo, slug, id);
    let outcome = owner_record::record_ticket(&key, owner_record::OWNER_CLAIM_TIMEOUT);
    if let Some(warning) = outcome.warning(&key) {
        eprintln!("relais: warning: {warning}");
    }
}

/// The line a claim that was written prints, after `relais: `.
fn claimed_line(
    state: &claim::ProgrammeState,
    slug: &str,
    id: &str,
    how: claim::Acquired,
    from: Option<claim::Holder>,
) -> String {
    let repo = &state.repo;
    match (how, from) {
        (claim::Acquired::Created, _) => format!("claimed {repo} {slug} {id}"),
        (claim::Acquired::Refreshed, _) => format!("refreshed your claim on {repo} {slug} {id}"),
        (claim::Acquired::Stole, Some(from)) => {
            format!("took {repo} {slug} {id} from {} (--steal)", from.short())
        }
        (claim::Acquired::Stole, None) => format!("took {repo} {slug} {id} (--steal)"),
    }
}

/// Whether `session` holds a live claim on `id` of `state`'s programme: the
/// board is never asked then.
fn holds_own_claim(
    store: &claim::Store,
    state: &claim::ProgrammeState,
    id: &str,
    session: &str,
    now: i64,
) -> Result<bool, CliError> {
    let holds = store.holds(&state.key, now).map_err(claim_io)?;
    Ok(holds.get(id).is_some_and(|hold| {
        matches!(&hold.holder, claim::Holder::Session { id: holder, .. } if holder == session)
    }))
}

/// Whether `session` holds ticket `id` of `state`'s programme as a live `work`
/// claim. Unlike `holds_own_claim`, this excludes the
/// claims of an ended session (`claims_of` skips those), so a paused map
/// never revives one.
fn holds_live_work_claim(
    store: &claim::Store,
    state: &claim::ProgrammeState,
    id: &str,
    session: &str,
    now: i64,
) -> Result<bool, CliError> {
    let claims = store.claims_of(session, now).map_err(claim_io)?;
    Ok(claims
        .live
        .iter()
        .any(|live| live.key == state.key && live.id == id))
}

/// Asks greenbelay's board, once, who works on `keys` (see
/// [`plan_holder`]). Any reason it cannot answer is one stderr line naming
/// `label`, and `None`: the caller goes on, since every part is optional.
fn ask_plan_holders(
    repos: &[String],
    keys: &[String],
    label: &str,
) -> Option<Vec<plan_holder::Entry>> {
    let setting = std::env::var("RELAIS_BOARD_TIMEOUT").ok();
    let (timeout, warning) = plan_holder::board_timeout(setting.as_deref());
    if let Some(warning) = warning {
        eprintln!("relais: {warning}");
    }
    match plan_holder::ask_board(repos, keys, timeout) {
        Ok(entries) => Some(entries),
        Err(why) => {
            eprintln!("relais: could not ask greenbelay board who holds {label}: {why}");
            None
        }
    }
}

/// The entry of `entries` that holds `key` for a session working in the
/// current directory, with its exemption notes printed.
fn first_holder(
    entries: &[plan_holder::Entry],
    key: &str,
    own_branch: &str,
) -> Option<plan_holder::Entry> {
    let cwd = std::env::current_dir().ok()?;
    let holders = plan_holder::holders_of(entries, key, own_branch, &cwd);
    for note in &holders.notes {
        eprintln!("relais: {note}");
    }
    holders.held.first().map(|entry| (*entry).clone())
}

/// `<repo>:<branch>` of a board entry.
fn holder_name(entry: &plan_holder::Entry) -> String {
    format!(
        "{}:{}",
        entry.repo,
        entry.branch.as_deref().unwrap_or("(detached)")
    )
}

/// The indented lines under a board holder's first line.
fn holder_details(entry: &plan_holder::Entry) -> String {
    let mut lines = Vec::new();
    if let Some(plan) = entry.plans.first() {
        lines.push(format!("  plan: {plan}"));
    }
    let live = if entry.session_live {
        " (session live)"
    } else {
        ""
    };
    let age = entry.tip_age_secs.map_or_else(String::new, |secs| {
        format!(", last commit {} ago", format_age(secs))
    });
    lines.push(format!("  worktree: {}{live}{age}", entry.path.display()));
    lines.join("\n")
}

/// The line a refused claim prints first, after `relais: `.
fn held_line(
    state: &claim::ProgrammeState,
    slug: &str,
    id: &str,
    holder: &claim::Holder,
    age_secs: u64,
) -> String {
    format!(
        "{} {slug} {id} is held by {} ({} old)",
        state.repo,
        holder.short(),
        format_age(age_secs)
    )
}

/// Why the null answer of `programme session` has no programme.
#[derive(Serialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Absence {
    None,
    Expired,
}

/// The answer of `programme session` when the session holds no claim.
#[derive(Serialize)]
struct NoProgrammeView {
    programme: Option<()>,
    reason: Absence,
}

#[derive(Serialize)]
struct SessionAnswer<T: Serialize> {
    programme: T,
}

#[derive(Serialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum StatusView {
    Closed,
    Frontier,
    Blocked,
    InFlight,
    Held,
    OutOfScope,
}

impl From<&Standing> for StatusView {
    fn from(standing: &Standing) -> Self {
        match standing {
            Standing::Frontier => Self::Frontier,
            Standing::Blocked(_) => Self::Blocked,
            Standing::InFlight { .. } => Self::InFlight,
            Standing::Held(_) => Self::Held,
            Standing::Closed => Self::Closed,
            Standing::OutOfScope => Self::OutOfScope,
        }
    }
}

#[derive(Serialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum KindView {
    Work,
}

impl From<claim::Kind> for KindView {
    fn from(kind: claim::Kind) -> Self {
        match kind {
            claim::Kind::Work => Self::Work,
        }
    }
}

impl KindView {
    fn as_str(self) -> &'static str {
        match self {
            Self::Work => "work",
        }
    }
}

#[derive(Serialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum HolderView {
    #[serde(rename = "self")]
    Own,
}

#[derive(Serialize)]
struct CountsView {
    open: usize,
    frontier: usize,
    blocked: usize,
    in_flight: usize,
    closed: usize,
    out_of_scope: usize,
}

impl From<Counts> for CountsView {
    fn from(counts: Counts) -> Self {
        Self {
            open: counts.open,
            frontier: counts.frontier,
            blocked: counts.blocked,
            in_flight: counts.in_flight,
            closed: counts.closed,
            out_of_scope: counts.out_of_scope,
        }
    }
}

#[derive(Serialize)]
struct TicketView {
    id: String,
    name: String,
    status: StatusView,
    blocked_by: Vec<String>,
    open_blockers: Vec<String>,
    dependents: Vec<String>,
    due: Option<String>,
    held: bool,
}

/// A held claim whose map was read.
#[derive(Serialize)]
struct MapView {
    repo: String,
    slug: String,
    ticket: String,
    kind: KindView,
    holder: HolderView,
    counts: CountsView,
    tickets: Vec<TicketView>,
    ready: Vec<String>,
}

/// A held claim whose map could not be read.
#[derive(Serialize)]
struct FailedView {
    repo: String,
    slug: String,
    ticket: String,
    kind: KindView,
    error: String,
}

/// Why the map of a claimed programme could not be read.
enum MapFailure {
    RepoGone,
    NotInMap { id: String },
    Programme(CliError),
}

impl std::fmt::Display for MapFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RepoGone => f.write_str("the repository is gone"),
            Self::NotInMap { id } => write!(f, "ticket {id} is not in the map"),
            Self::Programme(error) => write!(f, "{error}"),
        }
    }
}

impl From<CliError> for MapFailure {
    fn from(error: CliError) -> Self {
        Self::Programme(error)
    }
}

impl From<ProgrammeError> for MapFailure {
    fn from(error: ProgrammeError) -> Self {
        Self::Programme(programme_error(error))
    }
}

/// Where the map of a claimed programme is, in order: the programme under
/// `dir` (or its main checkout) when `dir` is in the claim's repository (by
/// repo key); else under the repository path the claim recorded, when it
/// holds the programme; else under that path's main checkout.
fn session_map_dir(
    gate: &greenlift_programme::programme::gitgate::Gate,
    held: &claim::SessionClaim,
    dir: Option<&Path>,
) -> Result<PathBuf, MapFailure> {
    let relative = Path::new("docs").join("programmes").join(&held.key.slug);
    if let Some(dir) = dir {
        let same_repo = load::git_common_dir(gate, dir)
            .is_ok_and(|common| claim::repo_key(&common) == held.key.repo_key);
        if same_repo {
            let here = dir.join(&relative);
            if here.is_dir() {
                return Ok(here);
            }
            if let Ok(main) = main_checkout(gate, dir) {
                let in_main = main.join(&relative);
                if in_main.is_dir() {
                    return Ok(in_main);
                }
            }
        }
    }
    let recorded = Path::new(&held.claim.repo);
    if held.claim.repo.is_empty() || !recorded.exists() {
        return Err(MapFailure::RepoGone);
    }
    let here = recorded.join(&relative);
    if here.is_dir() {
        return Ok(here);
    }
    Ok(main_checkout(gate, recorded)?.join(relative))
}

fn session_map_view(
    gate: &greenlift_programme::programme::gitgate::Gate,
    held: &claim::SessionClaim,
    programme_dir: &Path,
    store: &claim::Store,
    fetch: Fetch,
    now: i64,
) -> Result<MapView, MapFailure> {
    let found = resolve_dir(gate, programme_dir, fetch)?;
    let programme = found.load(gate)?;
    let standings = programme.standings(gate, Some(store), now)?;
    if !programme.tickets.contains_key(&held.id) {
        return Err(MapFailure::NotInMap {
            id: held.id.clone(),
        });
    }
    let mut ready: Vec<&Ticket> =
        greenlift_programme::programme::frontier::ready_tickets(&programme, &standings).collect();
    order_frontier(&mut ready, |ticket| ticket.due);
    let relations = analysis::relations(&programme.tickets, &standings);
    let tickets = programme
        .tickets
        .values()
        .map(|ticket| {
            let standing = &standings[&ticket.id];
            let related = relations.get(&ticket.id).cloned().unwrap_or_default();
            TicketView {
                id: ticket.id.clone(),
                name: ticket.name.clone(),
                status: StatusView::from(standing),
                blocked_by: ticket.blocked_by.clone(),
                open_blockers: related.open_blockers,
                dependents: related.dependents,
                due: ticket.due.map(|date| date.to_string()),
                held: matches!(standing, Standing::InFlight { .. }),
            }
        })
        .collect();
    Ok(MapView {
        repo: dir_name(&programme.repo_dir),
        slug: held.key.slug.clone(),
        ticket: held.id.clone(),
        kind: held.claim.kind.into(),
        holder: HolderView::Own,
        counts: analysis::counts(&standings).into(),
        tickets,
        ready: ready.iter().map(|ticket| ticket.id.clone()).collect(),
    })
}

fn json_line<T: Serialize>(answer: &T) -> Result<String, CliError> {
    serde_json::to_string(answer)
        .map(|text| format!("{text}\n"))
        .map_err(|cause| CliError::Operational {
            operation: "programme session: encoding the answer",
            cause: Box::new(cause),
        })
}

// holds-until: 2027-03-01 — the programme command surface is split into a module per command once the fleet-orchestrator tickets settle
/// `relais programme session`: which programme ticket `session` holds by
/// claim, with the programme's tickets, for the plugin's pane. Read-only:
/// no claim is swept, refreshed or written.
pub(crate) fn session_command(
    session: Option<&str>,
    dir: Option<&Path>,
    format: Format,
    fetch: Fetch,
) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let session = match writing_session(session) {
        Ok(session) => session,
        Err(CliError::Usage { .. }) => {
            eprintln!("relais: no session id");
            eprintln!("next: pass --session <id>");
            return Ok(CliOutcome::InvalidInput);
        }
        Err(other) => return Err(other),
    };
    let store = claim_store()?;
    let now = now_unix();
    let own = store.claims_of(&session, now).map_err(claim_io)?;
    let held = match claim::resolve_session(&own) {
        claim::Resolution::Claimed(claim) => claim,
        claim::Resolution::Nothing { expired } => {
            let reason = if expired {
                Absence::Expired
            } else {
                Absence::None
            };
            let out = match (format, reason) {
                (Format::Json, reason) => json_line(&NoProgrammeView {
                    programme: None,
                    reason,
                })?,
                (Format::Text, Absence::Expired) => "programme claim expired\n".to_string(),
                (Format::Text, Absence::None) => "no programme claim\n".to_string(),
            };
            print_stdout(&out)?;
            return Ok(CliOutcome::Accepted);
        }
    };
    let cwd = std::env::current_dir().ok(); // only locates the map: without it the claim's own path is tried
    let dir = dir.map(Path::to_path_buf).or(cwd);
    let map = session_map_dir(gate, &held, dir.as_deref()).and_then(|programme_dir| {
        session_map_view(gate, &held, &programme_dir, &store, fetch, now)
    });
    match map {
        Ok(view) => {
            let out = match format {
                Format::Json => json_line(&SessionAnswer { programme: &view })?,
                Format::Text => format!("{} {} ({})\n", view.slug, view.ticket, view.kind.as_str()),
            };
            print_stdout(&out)?;
            Ok(CliOutcome::Accepted)
        }
        Err(failure) => {
            let repo = dir_name(Path::new(&held.claim.repo));
            let (slug, ticket) = (&held.key.slug, &held.id);
            let kind = KindView::from(held.claim.kind);
            match format {
                Format::Json => {
                    let out = json_line(&SessionAnswer {
                        programme: FailedView {
                            repo,
                            slug: slug.clone(),
                            ticket: ticket.clone(),
                            kind,
                            error: failure.to_string(),
                        },
                    })?;
                    print_stdout(&out)?;
                    Ok(CliOutcome::Accepted)
                }
                Format::Text => {
                    print_stdout(&format!("{slug} {ticket} ({})\n", kind.as_str()))?;
                    eprintln!("relais: {repo} {slug}: {failure}");
                    // The session is named, so the hint releases this
                    // session's claim whatever the shell's environment holds.
                    let release = format!(
                        "relais programme release {} {} --session {}",
                        shell_quote(slug),
                        shell_quote(ticket),
                        shell_quote(&session)
                    );
                    let map_dir =
                        shell_quote(&format!("{}/docs/programmes/{slug}", held.claim.repo));
                    match &failure {
                        // `release` finds the map through `--dir` too, so both
                        // choices need a checkout of the repository.
                        MapFailure::RepoGone => eprintln!(
                            "next: rerun with --dir <a checkout of {repo}>, or {release} --dir <a checkout of {repo}>"
                        ),
                        MapFailure::NotInMap { .. } => {
                            eprintln!("next: fix the map at {map_dir}, or {release}")
                        }
                        MapFailure::Programme(_) => {
                            eprintln!("next: relais programme show {map_dir}")
                        }
                    }
                    Ok(CliOutcome::OperationalFailure)
                }
            }
        }
    }
}

pub(crate) fn release_command(
    slug: &str,
    id: &str,
    dir: Option<&Path>,
    session: Option<&str>,
) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let session = writing_session(session)?;
    let store = claim_store()?;
    let now = now_unix();
    let Loaded { state, .. } = claim_target(gate, slug, dir, &store, now)?;
    let id = match resolve_in_state(&state, slug, id) {
        Ok(stem) => stem,
        Err(outcome) => return Ok(outcome),
    };
    let id = id.as_str();
    let repo = &state.repo;
    let retry = format!("relais programme release {slug} {id}{}", dir_argument(dir));
    let released = store
        .lock(&state.key, claim::LOCK_WAIT, now)
        .and_then(|lock| {
            lock.sweep(&state.closed, now)?;
            lock.release(id, &session, now)
        });
    match released {
        Err(error) => claim_outcome(error, &retry),
        Ok(claim::Released::Released) => {
            eprintln!("relais: released {repo} {slug} {id}");
            Ok(CliOutcome::Accepted)
        }
        Ok(claim::Released::Absent) => Ok(CliOutcome::Accepted),
        Ok(claim::Released::NotHolder { holder }) => {
            eprintln!(
                "relais: {repo} {slug} {id} is held by {}, not this session",
                holder.short()
            );
            let ends = match &holder {
                claim::Holder::Session {
                    kind: claim::Kind::Work,
                    ..
                } => format!(
                    "at its holder's SessionEnd or after {} h",
                    claim::WORK_HOLD_SECS / 3600
                ),
                claim::Holder::Unreadable => format!(
                    "once its file is {} s old, when it stops counting",
                    claim::UNPARSEABLE_HOLD_SECS
                ),
            };
            eprintln!("next: nothing to release; it ends {ends}");
            Ok(CliOutcome::Blocked)
        }
    }
}

// holds-until: 2027-03-01 — the programme command surface is split into a module per command once the fleet-orchestrator tickets settle
pub(crate) fn next_command(
    from: Option<&str>,
    root: Option<&Path>,
    session: Option<&str>,
    format: Format,
) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let from = from
        .map(|spec| {
            spec.split_once(':')
                .filter(|(repo, slug)| !repo.is_empty() && !slug.is_empty())
                .ok_or_else(|| CliError::Usage {
                    detail: format!("--from {spec}: expected <repo>:<slug>"),
                })
        })
        .transpose()?;
    let root = match root {
        Some(root) => root.to_path_buf(),
        None => default_root(gate)?,
    };
    let store = claim_store()?;
    let now = now_unix();
    let today = chrono::Local::now().date_naive();
    let all = load::repositories(&root).map_err(programme_error)?;
    let holds = par_map(&all, |repo| load::may_hold_programmes(gate, repo));
    let repos: Vec<PathBuf> = all
        .into_iter()
        .zip(holds)
        .filter_map(|(repo, holds)| holds.then_some(repo))
        .collect();
    let mut load_failed = false;
    let mut founds = Vec::new();
    let mut out_of_files = OutOfFiles::default();
    for (repo, listed) in repos
        .iter()
        .zip(par_map(&repos, |repo| load::programmes_of(gate, repo)))
    {
        match listed {
            Ok(listed) => {
                for note in &listed.notes {
                    eprintln!("relais: {note}");
                }
                load_failed |= !listed.unreadable.is_empty() || !listed.out_of_files.is_empty();
                out_of_files.extend(&listed.out_of_files);
                founds.extend(listed.found);
            }
            Err(error) => {
                if !out_of_files.took(&error, repo) {
                    eprintln!("relais: {}: {error}", repo.display());
                }
                load_failed = true;
            }
        }
    }
    let mut states = Vec::new();
    let mut not_runnable: BTreeMap<(String, String), Skipped> = BTreeMap::new();
    for (found, state) in founds.iter().zip(par_map(&founds, |found| {
        programme_state(gate, found, &store, now)
    })) {
        match state {
            Ok((state, _, map, paused)) => {
                if let Some(skip) = skipped(
                    &state.slug,
                    &map,
                    paused.as_ref(),
                    &found.dir(),
                    &found.source,
                ) {
                    not_runnable.insert((state.repo.clone(), state.slug.clone()), skip);
                }
                states.push(state);
            }
            Err(error) => {
                if !out_of_files.took_cli(&error, &found.dir()) {
                    eprintln!("relais: {}: {error}", found.dir().display());
                }
                load_failed = true;
            }
        }
    }
    out_of_files.report();
    let from_state = match from {
        Some((repo, slug)) => {
            let Some(position) = states
                .iter()
                .position(|state| state.repo == repo && state.slug == slug)
            else {
                if load_failed {
                    eprintln!(
                        "relais: --from {repo}:{slug}: its programme failed to load (see above)"
                    );
                    return Ok(CliOutcome::OperationalFailure);
                }
                return Err(CliError::Usage {
                    detail: format!(
                        "--from {repo}:{slug}: no such programme under {}",
                        root.display()
                    ),
                });
            };
            if let Some(skip) = not_runnable.get(&(repo.to_string(), slug.to_string())) {
                eprintln!("{}", skip.line);
                if skip.kind == SkipKind::Paused {
                    print_stdout(&paused_output(format))?;
                }
                return Ok(skip.outcome);
            }
            Some(states.remove(position))
        }
        None => None,
    };
    // The same command, without the deprecated `--claim`, so a pasted retry
    // reads for the same session.
    let retry = format!(
        "relais programme next{} --root {}{}{}",
        from.map_or_else(String::new, |(repo, slug)| format!(" --from {repo}:{slug}")),
        shell_quote(&root.to_string_lossy()),
        session.map_or_else(String::new, |id| format!(" --session {}", shell_quote(id))),
        match format {
            Format::Json => " --json",
            Format::Text => "",
        }
    );
    let chosen = match claim::next(&store, from_state.as_ref(), &states, today, now) {
        Ok(chosen) => chosen,
        Err(error) => return claim_outcome(error, &retry),
    };
    match chosen {
        claim::Next::Pick(pick) => {
            let out = match format {
                Format::Json => format!(
                    "{}\n",
                    json!({
                        "repo": pick.repo,
                        "slug": pick.slug,
                        "drive": true,
                        "ready": pick
                            .ready
                            .iter()
                            .map(|(id, name)| json!({"id": id, "name": name}))
                            .collect::<Vec<_>>(),
                        "claimed": false,
                    })
                ),
                Format::Text => format!(
                    "{} {} drive\t{}\n",
                    pick.repo,
                    pick.slug,
                    pick.ready
                        .iter()
                        .map(|(id, _)| id.as_str())
                        .collect::<Vec<_>>()
                        .join(" ")
                ),
            };
            print_stdout(&out)?;
            Ok(CliOutcome::Accepted)
        }
        claim::Next::Parked { .. } if load_failed && from.is_none() => {
            eprintln!("relais: not parking: a programme failed to load (see above)");
            Ok(CliOutcome::OperationalFailure)
        }
        claim::Next::Parked {
            next_due,
            elsewhere,
            unreadable,
        } => {
            for programme in &unreadable {
                eprintln!(
                    "relais: {} {}: {}",
                    programme.repo, programme.slug, programme.cause
                );
            }
            let invalid_elsewhere = not_runnable
                .values()
                .any(|skip| skip.kind == SkipKind::Invalid);
            let partial = load_failed || invalid_elsewhere || !unreadable.is_empty();
            if partial {
                eprintln!(
                    "relais: the ready-elsewhere list may be partial: a programme failed to load (see above)"
                );
            }
            print_stdout(&parked_output(next_due, &elsewhere, partial, format))?;
            for skip in not_runnable.values() {
                let shown = match skip.kind {
                    SkipKind::Invalid => true,
                    SkipKind::Proposed => from.is_none(),
                    SkipKind::Paused => true,
                    SkipKind::Finished => false,
                };
                if shown {
                    eprintln!("{}", skip.line);
                }
            }
            Ok(CliOutcome::Parked)
        }
    }
}

/// What `next --from` prints for a paused programme: `parked: paused`,
/// which wins over `next due`; with `--json`, one object.
fn paused_output(format: Format) -> String {
    match format {
        Format::Json => format!("{}\n", json!({"parked": true, "paused": true})),
        Format::Text => format!("{}\n", claim::Next::PAUSED_LINE),
    }
}

/// What `next` prints when it parks: the `parked: …` line, then one
/// `ready elsewhere: <repo>:<slug> (<n> ready)` line per programme the
/// person may start (ADR-0084); with `--json`, one object.
fn parked_output(
    next_due: Option<chrono::NaiveDate>,
    elsewhere: &[claim::Elsewhere],
    partial: bool,
    format: Format,
) -> String {
    match format {
        Format::Json => format!(
            "{}\n",
            json!({
                "parked": true,
                "next_due": next_due.map(|date| date.to_string()),
                "elsewhere": elsewhere
                    .iter()
                    .map(|programme| json!({
                        "repo": programme.repo,
                        "slug": programme.slug,
                        "ready": programme.ready,
                    }))
                    .collect::<Vec<_>>(),
                "elsewhere_partial": partial,
            })
        ),
        Format::Text => {
            use std::fmt::Write as _;
            let mut out = format!("{}\n", claim::Next::parked_line(next_due));
            for programme in elsewhere {
                writeln!(
                    out,
                    "ready elsewhere: {}:{} ({} ready)",
                    programme.repo, programme.slug, programme.ready
                )
                .expect("writing to a String cannot fail");
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_held_line_is_one_short_clean_line() {
        assert_eq!(
            super::handoff_held_line("t1", "wait\nmore"),
            "t1 held (handoff): wait"
        );
        let long = "é".repeat(80);
        let line = super::handoff_held_line("t1", &long);
        assert!(line.ends_with("...") && line.chars().count() < 80);
    }

    use super::*;

    #[test]
    fn a_name_is_cut_only_when_the_terminal_is_narrower_than_the_line() {
        assert_eq!(fit_name("A long name", 10, None), "A long name");
        assert_eq!(fit_name("A long name", 10, Some(21)), "A long name");
        assert_eq!(fit_name("A long name", 10, Some(15)), "A lo…");
        assert_eq!(fit_name("A long name", 30, Some(15)), "…");
    }

    fn day(year: i32, month: u32, date: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, date).expect("a real day")
    }

    #[test]
    fn dated_rows_come_first_soonest_first_then_undated_in_id_order() {
        let mut rows = vec![
            ("A", None),
            ("B", Some(day(2026, 12, 1))),
            ("C", None),
            ("D", Some(day(2026, 11, 1))),
            ("E", Some(day(2026, 12, 1))),
        ];
        order_frontier(&mut rows, |row| row.1);
        let ids: Vec<&str> = rows.iter().map(|row| row.0).collect();
        assert_eq!(ids, ["D", "B", "E", "A", "C"]);
    }

    #[test]
    fn a_narrow_row_cuts_the_due_name_never_its_mark() {
        let prefix = "F\ttask/afk\talpha\t";
        let mark = due_mark(Some(day(2000, 1, 1)), day(2026, 11, 12));
        let long = "A rather long ticket name to cut";
        // 40 columns: the prefix and the mark already fill them, so the name
        // shrinks to the ellipsis and the mark stays whole.
        assert_eq!(
            frontier_row(prefix, &mark, long, "", Some(40)),
            format!("{prefix}[overdue 2000-01-01] …\n")
        );
        // 60 columns: the name is cut to fit, the row is exactly 60 wide.
        let row = frontier_row(prefix, &mark, long, "", Some(60));
        assert!(row.contains("\t[overdue 2000-01-01] A rath"), "{row}");
        assert_eq!(display_width(row.trim_end_matches('\n')), 60, "{row}");
        // No width: nothing is cut.
        assert_eq!(
            frontier_row(prefix, &mark, long, "", None),
            format!("{prefix}[overdue 2000-01-01] {long}\n")
        );
    }

    #[test]
    fn a_due_date_is_overdue_only_before_today() {
        let today = day(2026, 11, 12);
        assert_eq!(due_mark(None, today), "");
        assert_eq!(
            due_mark(Some(day(2026, 11, 11)), today),
            "[overdue 2026-11-11] "
        );
        assert_eq!(due_mark(Some(today), today), "[due 2026-11-12] ");
        assert_eq!(
            due_mark(Some(day(2026, 11, 13)), today),
            "[due 2026-11-13] "
        );
    }

    #[test]
    fn tabs_advance_to_the_next_multiple_of_eight() {
        assert_eq!(display_width("A\tB"), 9);
        assert_eq!(display_width("\t\t"), 16);
    }
}
