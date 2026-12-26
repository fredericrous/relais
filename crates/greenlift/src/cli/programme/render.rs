//! The `frontier` and `show` rows of `greenlift programme`: what holds a ticket and how each view prints it.

use crate::cli::outcome::{CliError, CliOutcome};
use chrono::NaiveDate;
use greenlift_programme::programme::analysis::{
    self, age_secs, Counts, Holder, Standing, WaitState, WaitView,
};
use greenlift_programme::programme::claim;
use greenlift_programme::programme::frontier::{
    due_mark, format_age, is_overdue, is_ready, order_frontier,
};
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::load::{Programme, ProgrammeError, Source};
use greenlift_programme::programme::model::{Lane, Status, Ticket};
use greenlift_programme::programme::pause;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::check::{resolve_dir, stderr_is_terminal};
use super::waits::{waiting_line, WaitRow};
use super::{
    display_width, fit_name, hold_lines, now_unix, print_stdout, programme_error, terminal_width,
    view_store, view_waits, Fetch, Format, Listing,
};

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
        | Standing::Waiting(_)
        | Standing::Held(_)
        | Standing::Review(_)
        | Standing::Closed
        | Standing::OutOfScope => None,
    }
}

/// One text row of `frontier`: only the name is cut to `width`; the
/// prefix, the due mark and the label are counted and kept whole.
pub(super) fn frontier_row(
    prefix: &str,
    mark: &str,
    name: &str,
    label: &str,
    width: Option<usize>,
) -> String {
    let used = display_width(prefix) + display_width(mark) + display_width(label);
    let name = fit_name(name, used, width);
    format!("{prefix}{mark}{name}{label}\n")
}

fn ticket_json(
    repos: Vec<String>,
    ticket: &Ticket,
    tip: Option<&Tip<'_>>,
    today: NaiveDate,
) -> Value {
    json!({
        "id": ticket.id,
        "type": ticket.kind.as_str(),
        "mode": ticket.mode.as_str(),
        "repos": repos,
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
        "waiting": counts.waiting,
        "closed": counts.closed,
        "out_of_scope": counts.out_of_scope,
    })
}

/// What `frontier` lists of a loaded programme.
pub(super) struct Frontier<'p> {
    /// The listed tickets in the frontier's order, each with its repositories.
    pub(super) shown: Vec<(&'p Ticket, Vec<String>)>,
    standings: BTreeMap<String, Standing>,
    paused: Option<pause::Held>,
}

/// Reads the frontier of `programme`: branches from git and claims from
/// `claims` as of `now`. Prints nothing: the stderr lines of the held
/// handoffs and of the tickets an outside release holds come back beside
/// the result, which may be a failure.
pub(super) fn read_frontier<'p>(
    gate: &Gate,
    programme: &'p Programme,
    claims: Option<&claim::Store>,
    now: i64,
    today: NaiveDate,
    listing: Listing,
) -> (Vec<String>, Result<Frontier<'p>, ProgrammeError>) {
    let standings = match programme.standings(gate, claims, &view_waits(), now) {
        Ok(standings) => standings,
        Err(error) => return (Vec::new(), Err(error)),
    };
    let paused = programme.paused(gate, today);
    let mut shown: Vec<&Ticket> = programme
        .tickets
        .values()
        .filter(|ticket| match (&standings[&ticket.id], listing) {
            (standing, _) if is_ready(standing) && paused.is_none() => true,
            (Standing::InFlight { .. }, Listing::WithInFlight) => true,
            (Standing::InFlight { .. }, Listing::ReadyOnly)
            | (
                Standing::Frontier
                | Standing::Blocked(_)
                | Standing::Waiting(_)
                | Standing::Held(_)
                | Standing::Review(_)
                | Standing::Closed
                | Standing::OutOfScope,
                Listing::ReadyOnly | Listing::WithInFlight,
            ) => false,
        })
        .collect();
    order_frontier(&mut shown, |ticket| ticket.due);
    let held = programme
        .tickets
        .values()
        .flat_map(|ticket| match &standings[&ticket.id] {
            Standing::Waiting(conditions) => conditions
                .iter()
                .map(|wait| waiting_line(&ticket.id, wait, now))
                .collect(),
            standing => hold_lines(
                &ticket.id,
                standing,
                &programme.dir.join(format!("{}.md", ticket.id)),
            ),
        })
        .collect();
    let shown = shown
        .into_iter()
        .map(|ticket| Ok((ticket, programme.repos_of(gate, ticket)?)))
        .collect::<Result<_, ProgrammeError>>();
    let read = shown.map(|shown| Frontier {
        shown,
        standings,
        paused,
    });
    (held, read)
}

/// The `--json` rows of `frontier`, a queued ticket marked `bumped` (f205).
fn frontier_rows(
    programme: &Programme,
    read: &Frontier<'_>,
    bumped: &BTreeSet<String>,
    now: i64,
    today: NaiveDate,
) -> Vec<Value> {
    read.shown
        .iter()
        .map(|(ticket, repos)| {
            let tip = tip_of(&read.standings[&ticket.id], now);
            let mut row = ticket_json(repos.clone(), ticket, tip.as_ref(), today);
            if let (true, Some(row)) = (bumped.contains(&ticket.id), row.as_object_mut()) {
                row.insert("bumped".to_string(), Value::Bool(true));
            }
            let lane = Lane::of(ticket, &programme.map);
            if let (Lane::Factory, Some(row)) = (lane, row.as_object_mut()) {
                row.insert("lane".to_string(), Value::from(lane.as_str()));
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
        eprintln!("greenlift: reading {} from {rev}", dir.display());
    }
    let programme = found.load(gate).map_err(programme_error)?;
    let now = now_unix();
    let today = chrono::Local::now().date_naive();
    let (held_lines, read) =
        read_frontier(gate, &programme, view_store().as_ref(), now, today, listing);
    for line in &held_lines {
        eprintln!("{line}");
    }
    let read = read.map_err(programme_error)?;
    if let (true, Some(held)) = (read.shown.is_empty(), &read.paused) {
        eprintln!("{} is paused: {}", programme.slug, held.line());
    } else if read.shown.is_empty() {
        say_nothing_ready(&read.standings, dir);
    }
    say_refresh_hint(&read.standings, dir);
    let bumped = super::bump::queued_ids(&found.repo, &programme.slug);
    let out = match format {
        Format::Json => {
            let rows = frontier_rows(&programme, &read, &bumped, now, today);
            format!("{}\n", Value::Array(rows))
        }
        Format::Text => {
            let width = terminal_width();
            let mut text = String::new();
            for (ticket, repos) in &read.shown {
                let tip = tip_of(&read.standings[&ticket.id], now);
                let prefix = format!(
                    "{}\t{}/{}\t{}\t",
                    ticket.id,
                    ticket.kind.as_str(),
                    ticket.mode.as_str(),
                    repos.join(",")
                );
                // Under --all every line has five fields: a ready ticket's
                // fifth is empty, so `cut` and `awk` see one shape.
                let label = match (tip, listing) {
                    (Some(t), _) => format!("\t{}", t.label()),
                    (None, Listing::WithInFlight) => "\t".to_string(),
                    (None, Listing::ReadyOnly) => String::new(),
                };
                let mut mark = due_mark(ticket.due, today);
                match Lane::of(ticket, &programme.map) {
                    Lane::Factory => mark = format!("[factory] {mark}"),
                    Lane::Normal => {}
                }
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

fn say_nothing_ready(standings: &BTreeMap<String, Standing>, dir: &Path) {
    let counts = analysis::counts(standings);
    let count = |number: usize, what: &str| {
        if number > 0 {
            format!(", {number} {what}")
        } else {
            String::new()
        }
    };
    eprintln!(
        "no open ticket is ready: {} blocked, {} in flight{}{}",
        counts.blocked,
        counts.in_flight,
        count(counts.held, "held"),
        count(counts.waiting, "waiting")
    );
    eprintln!("next: greenlift programme show {}", dir.display());
}

/// Names the refresh when a ticket waits on a condition a read could change,
/// and `check` when one waits on an entry only an edit can fix.
fn say_refresh_hint(standings: &BTreeMap<String, Standing>, dir: &Path) {
    let waits = || {
        standings.values().flat_map(|standing| match standing {
            Standing::Waiting(conditions) => conditions.as_slice(),
            Standing::Frontier
            | Standing::Blocked(_)
            | Standing::InFlight { .. }
            | Standing::Held(_)
            | Standing::Review(_)
            | Standing::Closed
            | Standing::OutOfScope => &[],
        })
    };
    let dir = super::shell_quote(&dir.to_string_lossy());
    if waits().any(|wait| wait.state == WaitState::Invalid) {
        eprintln!("next: greenlift programme check {dir}");
    }
    if waits().any(|wait| wait.state != WaitState::Invalid) {
        eprintln!("next: greenlift programme waits refresh {dir}");
    }
}

/// The tickets an outside release holds, each with its unmet conditions.
fn waiting_of<'a>(
    programme: &'a Programme,
    standings: &'a BTreeMap<String, Standing>,
) -> Vec<(&'a Ticket, &'a Vec<WaitView>)> {
    programme
        .tickets
        .values()
        .filter_map(|ticket| match &standings[&ticket.id] {
            Standing::Waiting(conditions) => Some((ticket, conditions)),
            Standing::Frontier
            | Standing::Blocked(_)
            | Standing::InFlight { .. }
            | Standing::Held(_)
            | Standing::Review(_)
            | Standing::Closed
            | Standing::OutOfScope => None,
        })
        .collect()
}

fn waiting_json(waiting: &[(&Ticket, &Vec<WaitView>)]) -> Value {
    waiting
        .iter()
        .map(|(ticket, conditions)| {
            let rows: Vec<WaitRow> = conditions.iter().map(WaitRow::from).collect();
            json!({"id": ticket.id, "name": ticket.name, "waits_on": rows})
        })
        .collect()
}

/// The `Waiting` section of `show`, empty when nothing waits.
fn waiting_section(waiting: &[(&Ticket, &Vec<WaitView>)], now: i64) -> String {
    let mut text = String::new();
    for (ticket, conditions) in waiting {
        for wait in conditions.iter() {
            text.push_str(&format!("  {}\n", waiting_line(&ticket.id, wait, now)));
        }
    }
    if text.is_empty() {
        text
    } else {
        format!("\nWaiting\n{text}")
    }
}

// holds-until: 2027-03-01 — this function is split into its read and its report once the fleet-orchestrator tickets settle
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
        .standings(gate, view_store().as_ref(), &view_waits(), now)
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
            | Standing::Review(_)
            | Standing::Waiting(_)
            | Standing::Closed
            | Standing::OutOfScope => None,
        })
        .collect();
    let in_flight: Vec<(&Ticket, Tip<'_>)> = programme
        .tickets
        .values()
        .filter_map(|t| tip_of(&standings[&t.id], now).map(|tip| (t, tip)))
        .collect();
    // Held tickets, and those whose hold waits on a decision.
    let mut held: Vec<(&Ticket, &analysis::TicketHold)> = Vec::new();
    let mut review: Vec<(&Ticket, &analysis::TicketHold)> = Vec::new();
    for t in programme.tickets.values() {
        match &standings[&t.id] {
            Standing::Held(hold) => held.push((t, hold)),
            Standing::Review(hold) => review.push((t, hold)),
            Standing::Frontier
            | Standing::Blocked(_)
            | Standing::InFlight { .. }
            | Standing::Waiting(_)
            | Standing::Closed
            | Standing::OutOfScope => {}
        }
    }
    let file = |t: &Ticket| programme.dir.join(format!("{}.md", t.id));
    let waiting = waiting_of(&programme, &standings);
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
                "held": held.iter().chain(&review).map(|(t, hold)| json!({
                    "id": t.id, "name": t.name, "reason": hold.summary(),
                    "held_on": hold.on.iter().map(|cause| json!({
                        "ticket": cause.label, "unreadable": cause.unreadable,
                    })).collect::<Vec<_>>(),
                    "needs_decision": matches!(standings[&t.id], Standing::Review(_)),
                    "review_by": hold.review_by().map(|day| day.format("%Y-%m-%d").to_string()),
                    "person": hold.person(),
                    "review_error": match &hold.review {
                        analysis::ReviewBy::Unreadable(why) => Some(why.as_str()),
                        analysis::ReviewBy::Day(_) | analysis::ReviewBy::Person => None,
                    },
                })).collect::<Vec<_>>(),
                "waiting": waiting_json(&waiting),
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
            let waiting_count = if counts.waiting > 0 {
                format!(", waiting {}", counts.waiting)
            } else {
                String::new()
            };
            text.push_str(&format!(
                "open {} (frontier {}, blocked {}, in flight {}{held_count}{waiting_count}), closed {}, out of scope {}\n",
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
            for (title, tickets) in [("Held", &held), ("Needs a decision", &review)] {
                if tickets.is_empty() {
                    continue;
                }
                text.push_str(&format!("\n{title}\n"));
                for (ticket, _) in tickets {
                    for line in hold_lines(&ticket.id, &standings[&ticket.id], &file(ticket)) {
                        text.push_str(&format!("  {line}\n"));
                    }
                }
            }
            text.push_str(&waiting_section(&waiting, now));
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
    // After the report, so that on a terminal the next step reads last.
    say_refresh_hint(&standings, dir);
    Ok(CliOutcome::Accepted)
}

/// One closed ticket's line of the decisions `show` derives.
pub(super) struct Decision<'a> {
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

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;
    use greenlift_programme::programme::frontier::{due_mark, order_frontier};

    use super::super::{display_width, fit_name};
    use super::frontier_row;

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
