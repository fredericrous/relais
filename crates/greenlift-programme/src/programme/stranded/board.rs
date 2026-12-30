//! `greenbelay board --json` as the pass reads it, and who still owns a
//! branch. A document of another shape is an error, so a renamed key never
//! reads as "nobody"; keys the pass does not read are ignored.

use std::fmt;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Deserializer};

use crate::programme::reap::{self, RealProbes};

/// A session with no record of its own counts as gone only after this long.
const UNRECORDED_GONE_SECS: u64 = 24 * 60 * 60;

/// Why a board could not be read.
#[derive(Debug)]
pub enum BoardError {
    /// `greenbelay` did not run or did not end: the spawn or timeout text.
    NotRun(String),
    /// It exited non-zero, saying `last`.
    Exit { code: i32, last: String },
    /// It exited 0 with no repository, saying this on stderr.
    Unread(String),
    /// Not JSON, or a worktree entry of another shape.
    Shape(serde_json::Error),
    /// No entry with a `worktrees` list for the repository asked about.
    NoRepository,
}

impl fmt::Display for BoardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRun(cause) => write!(f, "greenbelay: {cause}"),
            Self::Exit { code, last } => write!(f, "greenbelay board exit {code}: {last}"),
            Self::Unread(last) => write!(f, "greenbelay board: {last}"),
            Self::Shape(cause) => write!(f, "board json: {cause}"),
            Self::NoRepository => f.write_str("board json: no worktrees for this repository"),
        }
    }
}

impl std::error::Error for BoardError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Shape(cause) => Some(cause),
            Self::NotRun(_) | Self::Exit { .. } | Self::Unread(_) | Self::NoRepository => None,
        }
    }
}

/// The owner states the board emits; only `gone` says the owner left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(from = "String")]
pub enum OwnerState {
    Live,
    Gone,
    Cleared,
    Stale,
    /// The board could not tell, an unreadable record included.
    Unknown,
    /// A state this pass does not know: that one entry's owner is unknown.
    Unrecognised,
}

impl From<String> for OwnerState {
    fn from(state: String) -> Self {
        match state.as_str() {
            "live" => Self::Live,
            "gone" => Self::Gone,
            "cleared" => Self::Cleared,
            "stale" => Self::Stale,
            "unknown" => Self::Unknown,
            _ => Self::Unrecognised,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct BoardOwner {
    pub state: OwnerState,
    /// The owning session, when the board names one.
    pub session: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct BoardSession {
    pub id: String,
    pub last_seen_secs: u64,
}

/// The session that last pushed the branch, and when (Unix seconds).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct BoardPush {
    pub session: String,
    pub at: i64,
}

/// One worktree or branch entry of the board. `path`, `owner` and `pushed`
/// may be `null` but must be there.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct BoardBranch {
    #[serde(deserialize_with = "nullable")]
    pub path: Option<String>,
    pub branch: String,
    pub sessions: Vec<BoardSession>,
    #[serde(deserialize_with = "nullable")]
    pub owner: Option<BoardOwner>,
    #[serde(deserialize_with = "nullable")]
    pub pushed: Option<BoardPush>,
}

/// An `Option` whose key has to be present.
pub(super) fn nullable<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(deserializer)
}

/// The board of the repository whose main checkout is `dir`, without the
/// scan of its siblings: `greenbelay` reads the repository of its working
/// directory, and under that plan root it finds no other one.
pub fn run_board(dir: &Path, wall: Duration) -> Result<Vec<BoardBranch>, BoardError> {
    let out = RealProbes
        .run_with_env(
            ("greenbelay", &["board", "--since", "14d", "--json"]),
            dir,
            wall,
            ("GREENBELAY_PLAN_ROOT", dir.as_os_str()),
        )
        .map_err(BoardError::NotRun)?;
    if out.code != 0 {
        let said = out.stderr.lines().chain(out.stdout.lines());
        let last = said.map(str::trim).rfind(|line| !line.is_empty());
        return Err(BoardError::Exit {
            code: out.code,
            last: last.unwrap_or_default().to_string(),
        });
    }
    // Without `--repo`, a repository with no entry and nothing landed is left
    // out; a `[]` that comes with words is not that.
    let empty = serde_json::from_str::<Vec<serde_json::Value>>(&out.stdout)
        .is_ok_and(|rows| rows.is_empty());
    if empty {
        let mut said = out.stderr.lines().map(str::trim);
        return match said.rfind(|line| !line.is_empty()) {
            Some(last) => Err(BoardError::Unread(last.to_string())),
            None => Ok(Vec::new()),
        };
    }
    parse_board(&out.stdout, dir)
}

/// The entries of `repo` in the output of `greenbelay board --json`.
pub fn parse_board(board: &str, repo: &Path) -> Result<Vec<BoardBranch>, BoardError> {
    let document: serde_json::Value = serde_json::from_str(board).map_err(BoardError::Shape)?;
    let here = reap::canonical(repo);
    let boards = match document {
        serde_json::Value::Array(rows) => rows,
        other => vec![other],
    };
    let worktrees = boards
        .into_iter()
        .find(|entry| {
            entry
                .get("path")
                .and_then(|path| path.as_str())
                .is_some_and(|path| reap::canonical(Path::new(path)) == here)
        })
        .and_then(|mut entry| entry.get_mut("worktrees").map(serde_json::Value::take))
        .ok_or(BoardError::NoRepository)?;
    serde_json::from_value(worktrees).map_err(BoardError::Shape)
}

/// What greenlift's own record of a session says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionRecord {
    /// It names a living process.
    Running,
    /// Its session ended, or its process is dead.
    Ended,
    Missing,
    Unreadable,
}

/// Who holds a branch. Only [`Owner::Gone`] is ever acted on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    Live,
    Gone,
    Unknown,
}

/// The owner of a branch from its board entry (`None`: the board could not be
/// read, or does not list it), each session's record, and whether its ticket
/// has a live claim (`None`: the claims could not be read).
pub fn judge_owner(
    entry: Option<&BoardBranch>,
    record: &dyn Fn(&str) -> SessionRecord,
    live_claim: Option<bool>,
    now: i64,
) -> Owner {
    if live_claim == Some(true) {
        return Owner::Live;
    }
    let Some(entry) = entry else {
        return Owner::Unknown;
    };
    let state = entry.owner.as_ref().map(|owner| owner.state);
    let records: Vec<(SessionRecord, u64)> = sessions_on_record(entry, now)
        .into_iter()
        .map(|(id, age)| (record(id), age))
        .collect();
    let running = records
        .iter()
        .any(|(record, _)| *record == SessionRecord::Running);
    if state == Some(OwnerState::Live) || running {
        return Owner::Live;
    }
    let unreadable = records
        .iter()
        .any(|(record, _)| *record == SessionRecord::Unreadable);
    if live_claim.is_none() || unreadable {
        return Owner::Unknown;
    }
    let all_gone = !records.is_empty()
        && records.iter().all(|(record, age)| match record {
            SessionRecord::Ended => true,
            SessionRecord::Missing => *age > UNRECORDED_GONE_SECS,
            SessionRecord::Running | SessionRecord::Unreadable => false,
        });
    match state {
        Some(OwnerState::Gone) => Owner::Gone,
        // The sessions speak only for a branch the board gives no owner.
        None if all_gone => Owner::Gone,
        None
        | Some(
            OwnerState::Live
            | OwnerState::Cleared
            | OwnerState::Stale
            | OwnerState::Unknown
            | OwnerState::Unrecognised,
        ) => Owner::Unknown,
    }
}

/// The board owner's session, else the one last seen.
pub fn owner_id(entry: &BoardBranch, now: i64) -> Option<String> {
    let owner = entry.owner.as_ref().and_then(|owner| owner.session.clone());
    owner.or_else(|| {
        sessions_on_record(entry, now)
            .into_iter()
            .min_by_key(|(_, age)| *age)
            .map(|(id, _)| id.to_string())
    })
}

/// The listed sessions and the pushing one, each with how long ago it was
/// last seen: a push is a sighting too.
fn sessions_on_record(entry: &BoardBranch, now: i64) -> Vec<(&str, u64)> {
    let mut sessions: Vec<(&str, u64)> = entry
        .sessions
        .iter()
        .map(|session| (session.id.as_str(), session.last_seen_secs))
        .collect();
    if let Some(push) = &entry.pushed {
        let age = u64::try_from(now.saturating_sub(push.at)).unwrap_or(0);
        match sessions.iter_mut().find(|(id, _)| *id == push.session) {
            Some((_, seen)) => *seen = (*seen).min(age),
            None => sessions.push((push.session.as_str(), age)),
        }
    }
    sessions
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    const NOW: i64 = 1_000_000;
    const HOUR: u64 = 3600;

    fn entry(owner: Value, sessions: &[(&str, u64)]) -> BoardBranch {
        let sessions: Vec<Value> = sessions
            .iter()
            .map(|(id, age)| json!({"id": id, "last_seen_secs": age}))
            .collect();
        let board = json!([{"path": "/r", "worktrees": [{
            "path": null, "branch": "b", "owner": owner, "sessions": sessions, "pushed": null,
        }]}]);
        parse_board(&board.to_string(), Path::new("/r"))
            .expect("parse")
            .remove(0)
    }

    fn judged(entry: &BoardBranch, record: SessionRecord) -> Owner {
        judge_owner(Some(entry), &|_| record, Some(false), NOW)
    }

    #[test]
    fn the_board_owner_is_taken_as_live_or_gone() {
        let live = entry(json!({"state": "live", "session": "s"}), &[("s", 9)]);
        assert_eq!(judged(&live, SessionRecord::Missing), Owner::Live);
        let gone = entry(json!({"state": "gone", "session": "s"}), &[("s", 9)]);
        assert_eq!(judged(&gone, SessionRecord::Missing), Owner::Gone);
    }

    /// The shape `greenbelay board --json` prints, keys the pass ignores
    /// included, with one entry per owner state.
    #[test]
    fn every_owner_state_of_a_captured_board_is_read() {
        let owned = |branch: &str, owner: Value| {
            json!({
                "path": "/r-wt", "branch": branch, "merged": false, "plans": [],
                "tickets": [], "tip_age_secs": null, "programme_ticket": null,
                "sessions": [{"id": "99d99e6e", "last_seen_secs": 200_000}],
                "owner": owner, "pushed": null,
            })
        };
        let state = |state: &str| {
            json!({"session": "4a8a451a", "name": "a session", "ref": null,
                   "pid": 59873, "state": state, "claimed_at": 1_798_100_431})
        };
        let board = json!([{"repo": "r", "path": "/r", "landed": [], "worktrees": [
            owned("live", state("live")),
            owned("gone", state("gone")),
            owned("cleared", state("cleared")),
            owned("stale", state("stale")),
            owned("unknown", json!({"state": "unknown", "record": "unreadable"})),
            owned("later", state("asleep")),
            owned("nobody", Value::Null),
        ]}]);
        let found: Vec<(String, Owner)> = parse_board(&board.to_string(), Path::new("/r"))
            .expect("parse")
            .iter()
            .map(|entry| (entry.branch.clone(), judged(entry, SessionRecord::Ended)))
            .collect();
        let expected = [
            ("live", Owner::Live),
            ("gone", Owner::Gone),
            ("cleared", Owner::Unknown),
            ("stale", Owner::Unknown),
            ("unknown", Owner::Unknown),
            ("later", Owner::Unknown),
            ("nobody", Owner::Gone),
        ]
        .map(|(branch, owner)| (branch.to_string(), owner));
        assert_eq!(found, expected);
    }

    #[test]
    fn a_running_record_or_a_claim_beats_an_undecided_owner() {
        for state in ["cleared", "stale", "unknown"] {
            let entry = entry(json!({"state": state}), &[("s", 9)]);
            assert_eq!(judged(&entry, SessionRecord::Running), Owner::Live);
            let claimed = judge_owner(Some(&entry), &|_| SessionRecord::Ended, Some(true), NOW);
            assert_eq!(claimed, Owner::Live);
        }
    }

    #[test]
    fn a_running_record_or_a_claim_beats_a_gone_owner() {
        let gone = entry(json!({"state": "gone"}), &[("s", 9)]);
        assert_eq!(judged(&gone, SessionRecord::Running), Owner::Live);
        let claimed = |claim| judge_owner(Some(&gone), &|_| SessionRecord::Ended, claim, NOW);
        assert_eq!(claimed(Some(true)), Owner::Live);
        assert_eq!(claimed(None), Owner::Unknown);
        assert_eq!(judged(&gone, SessionRecord::Unreadable), Owner::Unknown);
    }

    #[test]
    fn no_owner_with_a_live_session_is_live() {
        let entry = entry(Value::Null, &[("done", 90 * HOUR), ("busy", 90 * HOUR)]);
        let record = |id: &str| match id {
            "busy" => SessionRecord::Running,
            _ => SessionRecord::Ended,
        };
        assert_eq!(
            judge_owner(Some(&entry), &record, Some(false), NOW),
            Owner::Live
        );
    }

    #[test]
    fn no_owner_with_only_ended_sessions_is_gone() {
        let entry = entry(Value::Null, &[("a", 1), ("b", 2)]);
        assert_eq!(judged(&entry, SessionRecord::Ended), Owner::Gone);
    }

    #[test]
    fn an_unrecorded_session_is_gone_only_over_a_day_old() {
        let old = entry(Value::Null, &[("s", 24 * HOUR + 1)]);
        assert_eq!(judged(&old, SessionRecord::Missing), Owner::Gone);
        let young = entry(Value::Null, &[("s", 24 * HOUR)]);
        assert_eq!(judged(&young, SessionRecord::Missing), Owner::Unknown);
    }

    #[test]
    fn a_recent_push_counts_as_a_sighting() {
        let mut pushed = entry(Value::Null, &[("s", 30 * HOUR)]);
        pushed.pushed = Some(BoardPush {
            session: "s".into(),
            at: NOW - 60,
        });
        assert_eq!(judged(&pushed, SessionRecord::Missing), Owner::Unknown);
        pushed.sessions.clear();
        assert_eq!(judged(&pushed, SessionRecord::Missing), Owner::Unknown);
        assert_eq!(judged(&pushed, SessionRecord::Running), Owner::Live);
        assert_eq!(judged(&pushed, SessionRecord::Ended), Owner::Gone);
    }

    #[test]
    fn nobody_on_record_is_unknown() {
        let empty = entry(Value::Null, &[]);
        assert_eq!(judged(&empty, SessionRecord::Missing), Owner::Unknown);
        assert_eq!(
            judge_owner(None, &|_| SessionRecord::Ended, Some(false), NOW),
            Owner::Unknown
        );
    }

    #[test]
    fn a_document_of_another_shape_is_an_error() {
        let repo = Path::new("/r");
        assert!(matches!(
            parse_board("not json", repo),
            Err(BoardError::Shape(_))
        ));
        for other in [
            json!([{"path": "/elsewhere", "worktrees": []}]),
            json!([{"path": "/r"}]),
            json!({"repos": []}),
        ] {
            let parsed = parse_board(&other.to_string(), repo);
            assert!(matches!(parsed, Err(BoardError::NoRepository)), "{other}");
        }
        for worktrees in [
            json!({}),
            json!([{"path": null, "branch": "b", "sessions": [], "pushed": null}]),
            json!([{"path": null, "branch": "b", "sessions": [], "owner": null}]),
            json!([{"branch": "b", "sessions": [], "owner": null, "pushed": null}]),
            json!([{"path": null, "branch": "b", "sessions": [], "pushed": null,
                    "owner": {}}]),
        ] {
            let board = json!([{"path": "/r", "worktrees": worktrees}]).to_string();
            assert!(
                matches!(parse_board(&board, repo), Err(BoardError::Shape(_))),
                "{board}"
            );
        }
    }
}
