//! Whether the branch of a `finish` event is still nobody's, asked just
//! before the drive acts on it: the stranded entry the event came from is
//! minutes old (docs/plans/2026-12-28-finish-run-asks-owner.md).

use super::super::claim_cli::shell_quote;
use super::Pass;
use greenlift_programme::programme::drive::Event;
use greenlift_programme::programme::stranded::board::{
    judge_owner, owner_id, BoardBranch, Owner, SessionRecord,
};
use greenlift_programme::programme::stranded::probe;

/// What `greenbelay board` said of one repository.
pub(super) struct Board {
    /// The repository's name, as the board is asked by.
    pub(super) repo: String,
    pub(super) branches: Result<Vec<BoardBranch>, BoardUnread>,
}

/// Why the board was not read.
pub(super) enum BoardUnread {
    /// A signal ended the read, so nothing is said of it.
    Cut,
    Failed(String),
}

/// The one board read the candidates of a step share, made for the first of
/// them. A failed one holds them all and is not made again.
pub(super) struct OwnerRead {
    branches: Vec<String>,
    board: Option<Board>,
}

impl OwnerRead {
    /// A read for the branches of the `finish` events among `events`.
    pub(super) fn of<'e>(events: impl IntoIterator<Item = &'e Event>) -> Self {
        Self {
            branches: events
                .into_iter()
                .filter_map(|event| {
                    greenlift_programme::programme::drive::finish_branch(&event.key)
                        .map(str::to_string)
                })
                .collect(),
            board: None,
        }
    }
}

/// Why a branch is not to be worked.
enum Taken {
    /// Its owner is live: the session, else the ticket claim.
    Live(Option<String>),
    /// Its owner could not be told, and why.
    Unknown(String),
}

impl Taken {
    fn words(&self) -> String {
        match self {
            Self::Live(Some(session)) => format!("live (session {session})"),
            Self::Live(None) => "live (ticket claim)".to_string(),
            Self::Unknown(cause) => format!("unknown ({cause})"),
        }
    }
}

/// The owner of `branch` by `board`, the session records and the ticket claim.
fn judge(
    board: &Result<Vec<BoardBranch>, BoardUnread>,
    branch: &str,
    record: &dyn Fn(&str) -> SessionRecord,
    live_claim: Option<bool>,
    now: i64,
) -> Result<(), Taken> {
    let entry = board
        .as_ref()
        .ok()
        .and_then(|entries| entries.iter().find(|entry| entry.branch == branch));
    match judge_owner(entry, record, live_claim, now) {
        Owner::Gone => Ok(()),
        Owner::Live => Err(Taken::Live(entry.and_then(|entry| owner_id(entry, now)))),
        Owner::Unknown => Err(Taken::Unknown(match board {
            Err(BoardUnread::Failed(error)) => error.clone(),
            Err(BoardUnread::Cut) => "the read was cut".to_string(),
            Ok(_) if entry.is_none() => "branch not on the board".to_string(),
            Ok(_) => "ownership undecided".to_string(),
        })),
    }
}

impl Pass<'_> {
    /// Whether the owner of the branch of the `finish` event `event` is gone.
    /// When it is not, the event is noted as held for the rest of the pass, its
    /// place is given back and the line is said, once a day.
    pub(super) fn owner_is_gone(&mut self, event: &Event, read: &mut OwnerRead) -> bool {
        let board = read
            .board
            .get_or_insert_with(|| self.read_board(&read.branches));
        let branch = event.subject();
        let state_dir = &self.state_dir;
        let record =
            |session: &str| probe::session_record(state_dir, session, greenlift_core::procs::alive);
        let claim = self.reads.live_claim(branch);
        let Err(taken) = judge(&board.branches, branch, &record, claim, self.now) else {
            return true;
        };
        self.reserved.remove(&event.key);
        self.report.owner_held.insert(event.key.clone());
        if matches!(board.branches, Err(BoardUnread::Cut)) {
            return false;
        }
        let line = format!(
            "finish {branch}: not started, its owner is {}; see greenbelay board --repo {} --since 14d",
            taken.words(),
            shell_quote(&board.repo)
        );
        // A dry run always says it: it asks, and records nothing.
        if self.dry_run || self.cap_line_is_new(&format!("owner {}", event.key)) {
            self.report.say(line);
        }
        false
    }

    /// Reads the board, and warns when it cannot be.
    fn read_board(&mut self, branches: &[String]) -> Board {
        let board = self.reads.board(branches);
        if let Err(BoardUnread::Failed(error)) = &board.branches {
            let line = format!("could not read the board of {}: {error}", board.repo);
            self.warn(line);
        }
        board
    }
}
