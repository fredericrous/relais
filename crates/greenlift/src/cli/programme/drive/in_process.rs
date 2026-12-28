//! The pass's two reads of a map, made in this process from the programme it
//! loaded under its drive lock, by the functions `programme launches` and
//! `programme frontier` print from.

use super::super::claim_cli::shell_quote;
use super::super::{launches, now_unix, render, CliError, Listing};
use super::eligible::{io_error, CutBySignal};
use super::owner::{Board, BoardUnread};
use super::reads;
use super::{FrontierRow, MapReads};
use greenlift_programme::programme::claim;
use greenlift_programme::programme::drive::LaunchRow;
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::load::{self, Programme};
use greenlift_programme::programme::reap::{RealProbes, Runner};
use greenlift_programme::programme::stranded::board::{parse_board, BoardBranch};
use greenlift_programme::programme::stranded::probe::ticket_of;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long the board of one repository may take.
const BOARD_WALL: Duration = Duration::from_secs(2 * 60);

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

/// Says on stderr the diagnostics of a read that failed, as a child's stderr
/// was kept then; those of a read that succeeds are dropped: the pass says
/// what it does with each ticket itself.
fn say_failed(diagnostics: &[String]) {
    for line in diagnostics {
        eprintln!("{line}");
    }
}

impl InProcess<'_> {
    /// `greenbelay board` for `repo`, whose main checkout is `dir`.
    fn read_board(&self, repo: &str, dir: &Path) -> Result<Vec<BoardBranch>, String> {
        let args = ["board", "--repo", repo, "--since", "14d", "--json"];
        let out = RealProbes
            .run("greenbelay", &args, dir, BOARD_WALL)
            .map_err(|cause| format!("greenbelay: {cause}"))?;
        if out.code != 0 {
            let said = out.stderr.lines().chain(out.stdout.lines());
            let last = said.map(str::trim).rfind(|line| !line.is_empty());
            return Err(format!(
                "greenbelay board exit {}: {}",
                out.code,
                last.unwrap_or_default()
            ));
        }
        parse_board(&out.stdout, dir).map_err(|error| error.to_string())
    }
}

impl MapReads for InProcess<'_> {
    fn board(&self, _branches: &[String]) -> Board {
        // A drive run from a linked worktree still asks about the repository.
        let own = &self.programme.repo_dir;
        let checkout = load::main_checkout(self.gate, own);
        let dir = checkout.as_deref().unwrap_or(own);
        let repo = dir
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let read = match &checkout {
            Ok(_) => self.read_board(&repo, dir),
            Err(error) => Err(error.to_string()),
        };
        // A read a signal ended is no failure of the board.
        let branches = if greenlift_core::procs::interrupt::pending().is_some() {
            Err(BoardUnread::Cut)
        } else {
            read.map_err(BoardUnread::Failed)
        };
        Board { repo, branches }
    }

    fn live_claim(&self, branch: &str) -> Result<bool, String> {
        let Some((slug, id)) = ticket_of(branch) else {
            return Ok(false);
        };
        let key = claim::ClaimKey {
            repo_key: self.key.repo_key.clone(),
            slug: slug.to_string(),
        };
        self.store
            .held_ids(&key, now_unix())
            .map(|held| held.contains(id))
            .map_err(|error| error.to_string())
    }

    fn launches(&self, caller: &str) -> Result<Vec<LaunchRow>, CliError> {
        let slug = &self.programme.slug;
        let (diagnostics, read) = launches::read_listing(
            &self.launches,
            &self.key,
            slug,
            &self.store,
            now_unix(),
            Some(caller),
        );
        // A signal during the read ends the pass before it releases a claim
        // on rows read as it came.
        if greenlift_core::procs::interrupt::pending().is_some() {
            return Err(io_error(CutBySignal));
        }
        let listing = read.map_err(|error| {
            say_failed(&diagnostics);
            // The read's own operations already name `programme launches`.
            let named = matches!(&error, CliError::Operational { operation, .. }
                if operation.starts_with("programme launches"));
            let text = if named {
                error.to_string()
            } else {
                format!("programme launches: {error}")
            };
            io_error(format!(
                "{text}; run it by hand: \
                 greenlift programme launches {slug} --dir {} --json --no-fetch",
                shell_quote(&self.dir_arg)
            ))
        })?;
        Ok(listing.launch_rows())
    }

    fn frontier(&self) -> Result<Vec<FrontierRow>, CliError> {
        // The pass's gate holds the budget of all its reads (t68).
        let (diagnostics, read) = render::read_frontier(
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
        reads::check_after(
            self.gate,
            "the frontier",
            &self.programme.slug,
            &self.dir_arg,
        )
        .inspect_err(|_| say_failed(&diagnostics))?;
        let read = read.map_err(|error| {
            say_failed(&diagnostics);
            io_error(format!(
                "programme frontier: {error}; run it by hand: \
                 greenlift programme frontier {} --json --no-fetch",
                shell_quote(&self.dir_arg)
            ))
        })?;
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
