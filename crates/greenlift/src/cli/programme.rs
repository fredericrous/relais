//! `greenlift programme list|frontier|show|check` (SPEC §31): queries over
//! programme maps. They open no ledger, no coordinator and no machine
//! config, and never write a map; the one thing they write is the
//! remote-tracking refs a `git fetch` of origin updates. They read the
//! programme's files, or origin's default branch through git, and the
//! branch names git lists in the map's repository.

use greenlift_programme::programme::claim;
use greenlift_programme::programme::load::{self, ProgrammeError};

use super::outcome::{CliError, CliOutcome};

mod bump;
mod capacity;
mod ci_gh;
mod drift;
mod drive;
mod file_inbox;
mod follow;
mod graph;
mod holders;
mod host_place;
mod inbox;
mod launch;
mod launches;
mod list;
mod merge_map;
mod new_ticket;
mod next_id;
mod notify;
mod reap;
mod rearm;
mod reclaim;
mod relaunch;
mod rename_ticket;
mod replay;
mod repos;
mod reservations;
mod signals;
mod stranded;
mod ticket;
pub(crate) use bump::{bump_command, bumps_command, unbump_command, BumpArgs};
pub(crate) use capacity::{capacity_command, AskedFor, ClusterPool};
pub(crate) use drive::{drive_command, driving, tick_command, DriveArgs, TickArgs};
pub(crate) use file_inbox::{file_inbox_command, Claimants, FileInboxArgs, RunMode};
pub(crate) use follow::{close_pane_command, follow_command, follow_resumed_command};
pub(crate) use graph::{graph_command, GraphArgs};
pub(crate) use holders::holders_command;
pub(crate) use launch::{launch_command, LaunchArgs, Runs};
pub(crate) use merge_map::{merge_map_command, MergeMapArgs};
pub(crate) use new_ticket::{new_ticket_command, NewTicketArgs};
pub(crate) use next_id::next_id_command;
pub(crate) use notify::{notify_command, Caller, NotifyArgs};
pub(crate) use reap::{reap_command, ReapArgs};
pub(crate) use rearm::{rearm_command, RearmArgs};
pub(crate) use reclaim::{reclaim_command, ReclaimArgs};
pub(crate) use relaunch::{relaunch_command, RelaunchArgs};
pub(crate) use rename_ticket::{rename_ticket_command, RenameTicketArgs};
pub(crate) use replay::{replay_command, ReplayArgs};
pub(crate) use repos::{repos_clone_command, repos_command};
pub(crate) use reservations::{ids_command, IdsArgs};
pub(crate) use stranded::{stranded_command, StrandedArgs};
mod check;
mod claim_cli;
mod next;
mod render;
mod session;
mod take;
mod watch;
pub(crate) use check::{check_command, default_root};
use check::{fetch_all, resolve_dir};
use claim_cli::{
    checkout_of, claim_io, claim_outcome, claim_store, claim_target, claim_target_read,
    dir_argument, paused_line, refuse_tick_driven, shell_quote, tick_driven, writing_session,
    Loaded,
};
pub(crate) use launches::{launches_command, wait_command, LaunchesArgs};
pub(crate) use list::list_command;
pub(crate) use next::next_command;
pub(crate) use render::{frontier_command, show_command};
pub(crate) use session::{release_command, session_command};
pub(crate) use take::claim_command;
use take::take_ticket;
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

/// What a verb says when a bare word pair names no single ticket.
pub(crate) fn unresolved_message(slug: &str, pair: &str, unresolved: &load::Unresolved) -> String {
    match unresolved {
        load::Unresolved::NoMatch => {
            format!("no ticket {pair} in {slug}; list them with: greenlift programme ids {slug}")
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
        eprintln!("greenlift: {}", unresolved_message(slug, id, &unresolved));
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
        ProgrammeError::Git { .. }
        | ProgrammeError::OutOfFiles { .. }
        | ProgrammeError::OutOfTime { .. }
        | ProgrammeError::Interrupted { .. } => CliError::Operational {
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
}
