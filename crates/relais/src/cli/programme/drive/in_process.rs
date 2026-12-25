//! The pass's two reads of a map, made in this process from the programme it
//! loaded under its drive lock, by the functions `programme launches` and
//! `programme frontier` print from.

use super::super::{launches, now_unix, render, CliError, Listing};
use super::eligible::{io_error, CutBySignal};
use super::reads;
use super::{FrontierRow, MapReads};
use greenlift_programme::programme::claim;
use greenlift_programme::programme::drive::LaunchRow;
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::load::Programme;
use std::path::PathBuf;

pub(super) struct InProcess<'a> {
    pub(super) gate: &'a Gate,
    pub(super) programme: Programme,
    pub(super) key: claim::ClaimKey,
    /// The directory of the launch records.
    pub(super) launches: PathBuf,
    pub(super) store: claim::Store,
    /// The programme's directory, for the command to run by hand.
    pub(super) dir_arg: String,
}

// The diagnostics of a read that succeeds are dropped, as a child's stderr
// was: the pass says what it does with each ticket itself.
impl MapReads for InProcess<'_> {
    fn launches(&self, caller: &str) -> Result<Vec<LaunchRow>, CliError> {
        let slug = &self.programme.slug;
        let failed = |error: String| {
            io_error(format!(
                "programme launches: {error}; run it by hand: \
                 relais programme launches {slug} --dir {} --json --no-fetch",
                self.dir_arg
            ))
        };
        let (_, read) = launches::read_listing(
            &self.launches,
            &self.key,
            slug,
            &self.store,
            now_unix(),
            Some(caller),
        );
        read.map_err(|error| failed(error.to_string()))?
            .json_rows()
            .into_iter()
            .map(|row| serde_json::from_value(row).map_err(|error| failed(error.to_string())))
            .collect()
    }

    fn frontier(&self) -> Result<Vec<FrontierRow>, CliError> {
        let failed = |error: String, how: &str| {
            io_error(format!(
                "programme frontier: {error}; {how} by hand: \
                 relais programme frontier {} --json --no-fetch",
                self.dir_arg
            ))
        };
        // The pass's gate holds the budget of all its reads (t68).
        let (_, read) = render::read_frontier(
            self.gate,
            &self.programme,
            Some(&self.store),
            now_unix(),
            chrono::Local::now().date_naive(),
            Listing::ReadyOnly,
        );
        // A signal stops the read's git; its rows are not an answer.
        if greenlift_core::procs::interrupt::pending().is_some() {
            return Err(io_error(CutBySignal));
        }
        // Rows read past the budget may miss what git was not asked.
        reads::check_after(self.gate, "the frontier", &self.programme.slug, &self.dir_arg)?;
        let read = read.map_err(|error| failed(error.to_string(), "run it"))?;
        Ok(read
            .shown
            .into_iter()
            .map(|(ticket, _)| FrontierRow {
                id: ticket.id.clone(),
                due: ticket.due.map(|date| date.to_string()),
            })
            .collect())
    }
}
