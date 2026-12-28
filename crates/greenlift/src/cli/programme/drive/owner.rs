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
        // The claim names no session, and the board's may be a gone one.
        Owner::Live if live_claim == Some(true) => Err(Taken::Live(None)),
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
    /// Holds the `finish` event `event` unless the owner of its branch is
    /// gone; true when it may start. `read` keeps the board for the next one.
    pub(super) fn hold_unless_gone(&mut self, event: &Event, read: &mut OwnerRead) -> bool {
        let board = read
            .board
            .get_or_insert_with(|| self.read_board(&read.branches));
        match self.judge_branch(board, event.subject()) {
            Ok(()) => true,
            Err(taken) => {
                self.hold_finish(event, board, &taken);
                false
            }
        }
    }

    /// The owner of `branch` now. An unreadable claim store is warned about
    /// and named as the cause.
    fn judge_branch(&mut self, board: &Board, branch: &str) -> Result<(), Taken> {
        let claim = self.reads.live_claim(branch);
        if let Err(error) = &claim {
            self.warn(format!("could not read the claim of {branch}: {error}"));
        }
        let state_dir = &self.state_dir;
        let record =
            |session: &str| probe::session_record(state_dir, session, greenlift_core::procs::alive);
        let live = claim.as_ref().ok().copied();
        judge(&board.branches, branch, &record, live, self.now).map_err(|taken| {
            match (taken, claim) {
                (Taken::Unknown(_), Err(error)) => {
                    Taken::Unknown(format!("claims unreadable: {error}"))
                }
                (taken, _) => taken,
            }
        })
    }

    /// Notes the event as held for the rest of the pass, gives its place back
    /// and says why, once a day.
    fn hold_finish(&mut self, event: &Event, board: &Board, taken: &Taken) {
        self.reserved.remove(&event.key);
        self.report.owner_held.insert(event.key.clone());
        if matches!(board.branches, Err(BoardUnread::Cut)) {
            return;
        }
        let branch = event.subject();
        let line = format!(
            "finish {branch}: not started, its owner is {}; see greenbelay board --repo {} --since 14d",
            taken.words(),
            shell_quote(&board.repo)
        );
        // A dry run always says it: it asks, and records nothing.
        if self.dry_run || self.cap_line_is_new(&format!("owner {}", event.key)) {
            self.report.say(line);
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use greenlift_programme::programme::stranded::board::{BoardOwner, OwnerState};

    fn said(state: OwnerState, live_claim: Option<bool>, branch: &str) -> Option<String> {
        let board = Ok(vec![BoardBranch {
            path: None,
            branch: "b".to_string(),
            sessions: Vec::new(),
            owner: Some(BoardOwner {
                state,
                session: Some("s".to_string()),
            }),
            pushed: None,
        }]);
        judge(&board, branch, &|_| SessionRecord::Ended, live_claim, 0)
            .err()
            .map(|taken| taken.words())
    }

    #[test]
    fn a_held_branch_says_who_or_why() {
        let gone = OwnerState::Gone;
        assert_eq!(said(gone, Some(false), "b"), None);
        assert_eq!(
            said(gone, Some(true), "b").as_deref(),
            Some("live (ticket claim)")
        );
        assert_eq!(
            said(OwnerState::Live, Some(false), "b").as_deref(),
            Some("live (session s)")
        );
        assert_eq!(
            said(gone, None, "b").as_deref(),
            Some("unknown (ownership undecided)")
        );
        assert_eq!(
            said(gone, Some(false), "other").as_deref(),
            Some("unknown (branch not on the board)")
        );
    }
}
