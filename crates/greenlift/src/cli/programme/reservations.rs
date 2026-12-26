//! `greenlift programme ids <slug>`: every id the forge holds for a programme
//! (docs/plans/2026-12-18-ticket-id-allocator.md, Behaviour 4), read-only.
//!
//! Stdout is one TSV line per id: pair, stem, date, session and a state
//! word (`on main`, `on branch <b>`, `reserved`, `expired`). A header line
//! only on a terminal; `-z` ends each record with NUL; `--json` prints the
//! full records. Exit 23 when the remote cannot be read.

use std::io::IsTerminal;
use std::path::Path;

use chrono::NaiveDate;
use greenlift_programme::programme::ids::{self, id_state, Landed, Reservation};
use serde_json::{json, Value};

use super::ticket::{remote_name, rev_parse_path};
use super::{print_stdout, CliError, CliOutcome, Format};

/// What `ids` was asked for.
pub(crate) struct IdsArgs<'a> {
    pub(crate) slug: &'a str,
    pub(crate) dir: Option<&'a Path>,
    pub(crate) remote: Option<&'a str>,
    pub(crate) format: Format,
    pub(crate) nul_records: bool,
}

/// The days between a reservation's date and `today`; `None` when the date
/// does not read.
fn age_days(date: &str, today: NaiveDate) -> Option<i64> {
    let day = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    Some((today - day).num_days())
}

fn tsv_row(held: &Reservation, state: &str) -> String {
    [&held.pair, &held.stem, &held.date, &held.session, state]
        .map(|field| field.replace(['\t', '\n'], " "))
        .join("\t")
}

fn unreadable(remote: &str, slug: &str, cause: &str) -> CliOutcome {
    eprintln!("greenlift: cannot read the id refs of {remote}: {cause}");
    eprintln!("check the connection to {remote}, then rerun: greenlift programme ids {slug}");
    CliOutcome::ForgeUnreachable
}

pub(crate) fn ids_command(args: &IdsArgs<'_>) -> Result<CliOutcome, CliError> {
    let base = match args.dir {
        Some(dir) => dir.to_path_buf(),
        None => std::env::current_dir().map_err(CliError::Cwd)?,
    };
    let repo = rev_parse_path(&base, "--show-toplevel")?;
    let remote = remote_name(args.remote, std::env::var("GREENLIFT_REMOTE").ok());
    if let Err(cause) = ids::fetch_reservations(&repo, &remote, args.slug) {
        return Ok(unreadable(&remote, args.slug, &cause));
    }
    if let Err(cause) = ids::fetch_branches(&repo, &remote) {
        return Ok(unreadable(&remote, args.slug, &cause));
    }
    let held = ids::read_reservations(&repo, args.slug).map_err(|cause| CliError::Operational {
        operation: "programme ids: reading the id refs",
        cause: cause.into(),
    })?;
    let on_main = ids::stems_on_default_branch(&repo, &remote, args.slug);
    let today = chrono::Local::now().date_naive();
    let rows: Vec<(Reservation, String)> = held
        .into_iter()
        .map(|reservation| {
            let branch = if on_main.contains(&reservation.stem) {
                None
            } else {
                ids::branch_holding(&repo, &remote, args.slug, &reservation.stem)
            };
            let landed = if on_main.contains(&reservation.stem) {
                Landed::Yes
            } else {
                Landed::No
            };
            let state = id_state(
                age_days(&reservation.date, today),
                landed,
                branch.as_deref(),
            );
            (reservation, state.label())
        })
        .collect();
    let text = match args.format {
        Format::Json => {
            let records: Vec<Value> = rows
                .iter()
                .map(|(held, state)| {
                    json!({
                        "pair": held.pair,
                        "stem": held.stem,
                        "name": held.name,
                        "date": held.date,
                        "session": held.session,
                        "state": state,
                    })
                })
                .collect();
            format!("{}\n", Value::Array(records))
        }
        Format::Text => {
            let end = if args.nul_records { '\0' } else { '\n' };
            let mut text = String::new();
            if std::io::stdout().is_terminal() {
                text.push_str("pair\tstem\tdate\tsession\tstate");
                text.push(end);
            }
            for (held, state) in &rows {
                text.push_str(&tsv_row(held, state));
                text.push(end);
            }
            text
        }
    };
    print_stdout(&text)?;
    Ok(CliOutcome::Accepted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_reads_as_whole_days_before_today() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 18).expect("date");
        assert_eq!(age_days("2026-12-11", today), Some(7));
        assert_eq!(age_days("soon", today), None);
    }
}
