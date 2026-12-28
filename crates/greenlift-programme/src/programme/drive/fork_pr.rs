//! What a pass does with the pull request a cluster actor reported as `HELD
//! fork-pr …: <URL>` (fleet-orchestrator t58). Pure: the caller reads the
//! forge, runs `greengate ship` and keeps the memory.
//!
//! The report is the actor's own text. Only the pull request's number is taken
//! from it: the request is then read from the map repository's forge, and
//! ships only when its head is the configured fork's `prog/<slug>/<ticket>`.

use crate::programme::stranded::forge::PullRequest;

/// How a report that hands its pull request to the drive starts.
pub const FORK_PR_HELD: &str = "HELD fork-pr";

/// How long after the first ask a pull request that neither merges nor is
/// refused is held for the person.
pub const SHIP_DEADLINE_SECS: i64 = 2 * 60 * 60;

/// The number of the pull request a report names: the last URL of `report`
/// that ends `/pulls/<n>` or `/pull/<n>`. The URL itself is not kept: it is the
/// actor's text, and the forge gives the real one.
pub fn reported_pr(report: &str) -> Option<u64> {
    report.split_whitespace().rev().find_map(|word| {
        let start = word.find("https://").or_else(|| word.find("http://"))?;
        let url = word[start..].trim_end_matches(|c: char| !c.is_ascii_digit());
        let (path, number) = url.rsplit_once('/')?;
        if !(path.ends_with("/pulls") || path.ends_with("/pull"))
            || !number.chars().all(|c| c.is_ascii_digit())
        {
            return None;
        }
        number.parse().ok()
    })
}

/// Why a pull request is not the actor's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotOwn {
    HeadGone,
    OtherRepository { head: String, fork: String },
    OtherBranch { head: String, branch: String },
}

impl std::fmt::Display for NotOwn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::HeadGone => write!(f, "its head repository is gone"),
            Self::OtherRepository { head, fork } => {
                write!(f, "its head repository is {head}, not {fork}")
            }
            Self::OtherBranch { head, branch } => {
                write!(f, "its head branch is {head}, not {branch}")
            }
        }
    }
}

impl std::error::Error for NotOwn {}

/// Why `pr` must not ship, unless its head is `branch` of the repository
/// `fork` (`owner/name`).
pub fn judge_fork_pr(pr: &PullRequest, fork: &str, branch: &str) -> Result<(), NotOwn> {
    let head = pr.head_repo.as_deref().ok_or(NotOwn::HeadGone)?;
    if !head.eq_ignore_ascii_case(fork) {
        return Err(NotOwn::OtherRepository {
            head: head.to_string(),
            fork: fork.to_string(),
        });
    }
    if pr.head_branch != branch {
        return Err(NotOwn::OtherBranch {
            head: pr.head_branch.clone(),
            branch: branch.to_string(),
        });
    }
    Ok(())
}

/// Why `greengate ship` did not merge, from its stderr: its `why:` line, else
/// its last line.
pub fn ship_cause(stderr: &str) -> Option<&str> {
    let lines = || {
        stderr
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
    };
    lines()
        .rev()
        .find_map(|line| line.strip_prefix("greengate: ship: why: "))
        .or_else(|| lines().next_back())
}

/// What `greengate ship`'s exit status says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShipExit {
    Merged,
    Refused,
    /// Pending, blocked or unread: asked again.
    Wait,
}

pub fn ship_exit(code: i32) -> ShipExit {
    match code {
        0 => ShipExit::Merged,
        // 3: there is no such pull request.
        3 | 10 | 12 => ShipExit::Refused,
        _ => ShipExit::Wait,
    }
}

/// Whether a pull request first asked at `first_asked` has waited too long.
pub fn ship_overdue(first_asked: i64, now: i64) -> bool {
    now.saturating_sub(first_asked) >= SHIP_DEADLINE_SECS
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::programme::stranded::forge::PrState;

    #[test]
    fn the_last_pull_request_url_of_a_report_is_the_one() {
        let report = "HELD fork-pr see https://x.org/a/b/pulls/3, then \
                      (https://x.org/a/b/pull/12).";
        assert_eq!(reported_pr(report), Some(12));
        for none in [
            "HELD fork-pr: no link",
            "HELD fork-pr https://x.org/a/b/issues/4",
            "HELD fork-pr https://x.org/a/b/pulls/x4",
            "HELD fork-pr pulls/4",
        ] {
            assert_eq!(reported_pr(none), None, "{none}");
        }
    }

    #[test]
    fn only_the_forks_own_ticket_branch_ships() {
        let pr = |head_repo: Option<&str>, branch: &str| PullRequest {
            number: 1,
            state: PrState::Open,
            head_branch: branch.to_string(),
            head_sha: String::new(),
            base_branch: None,
            draft: false,
            conflicting: None,
            url: String::new(),
            body: String::new(),
            cross_repository: true,
            head_repo: head_repo.map(str::to_string),
        };
        let judge = |pr: PullRequest| judge_fork_pr(&pr, "bot/homelab", "prog/p/t1");
        assert_eq!(judge(pr(Some("Bot/homelab"), "prog/p/t1")), Ok(()));
        assert!(matches!(
            judge(pr(Some("eve/homelab"), "prog/p/t1")),
            Err(NotOwn::OtherRepository { .. })
        ));
        assert_eq!(judge(pr(None, "prog/p/t1")), Err(NotOwn::HeadGone));
        assert!(matches!(
            judge(pr(Some("bot/homelab"), "main")),
            Err(NotOwn::OtherBranch { .. })
        ));
    }

    #[test]
    fn ships_cause_is_its_why_line_not_the_command_after_it() {
        let stderr = "greengate: ship: 3 checks: 0 pass\ngreengate: ship: why: a check is red\n\
                      greengate: ship: next: fix it\nrerun: greengate ship 7\n";
        assert_eq!(ship_cause(stderr), Some("a check is red"));
        assert_eq!(ship_cause("one\ntwo\n\n"), Some("two"));
        assert_eq!(ship_cause(" \n"), None);
    }

    #[test]
    fn ships_exit_is_merged_refused_or_waited_on_for_two_hours() {
        assert_eq!(ship_exit(0), ShipExit::Merged);
        for code in [3, 10, 12] {
            assert_eq!(ship_exit(code), ShipExit::Refused, "{code}");
        }
        for code in [1, 2, 11, 75, -1] {
            assert_eq!(ship_exit(code), ShipExit::Wait, "{code}");
        }
        assert!(!ship_overdue(100, 100 + SHIP_DEADLINE_SECS - 1));
        assert!(ship_overdue(100, 100 + SHIP_DEADLINE_SECS));
    }
}
