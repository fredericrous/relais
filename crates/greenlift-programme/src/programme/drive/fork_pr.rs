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

/// The pull request a report names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReportedPr<'a> {
    pub number: u64,
    pub url: &'a str,
}

/// The last URL of `report` that ends `/pulls/<n>` or `/pull/<n>`.
pub fn reported_pr(report: &str) -> Option<ReportedPr<'_>> {
    report.split_whitespace().rev().find_map(|word| {
        let start = word.find("https://").or_else(|| word.find("http://"))?;
        let url = word[start..].trim_end_matches(|c: char| !c.is_ascii_digit());
        let (path, number) = url.rsplit_once('/')?;
        if !(path.ends_with("/pulls") || path.ends_with("/pull"))
            || !number.chars().all(|c| c.is_ascii_digit())
        {
            return None;
        }
        Some(ReportedPr {
            number: number.parse().ok()?,
            url,
        })
    })
}

/// Why `pr` must not ship, unless its head is `branch` of the repository
/// `fork` (`owner/name`).
pub fn judge_fork_pr(pr: &PullRequest, fork: &str, branch: &str) -> Result<(), String> {
    match pr.head_repo.as_deref() {
        None => return Err("its head repository is gone".to_string()),
        Some(head) if !head.eq_ignore_ascii_case(fork) => {
            return Err(format!("its head repository is {head}, not {fork}"));
        }
        Some(_) => {}
    }
    if pr.head_branch != branch {
        return Err(format!(
            "its head branch is {}, not {branch}",
            pr.head_branch
        ));
    }
    Ok(())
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
        assert_eq!(
            reported_pr(report),
            Some(ReportedPr {
                number: 12,
                url: "https://x.org/a/b/pull/12"
            })
        );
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
            draft: false,
            conflicting: None,
            url: String::new(),
            body: String::new(),
            cross_repository: true,
            head_repo: head_repo.map(str::to_string),
        };
        let judge = |pr: PullRequest| judge_fork_pr(&pr, "bot/homelab", "prog/p/t1");
        assert_eq!(judge(pr(Some("Bot/homelab"), "prog/p/t1")), Ok(()));
        assert!(judge(pr(Some("eve/homelab"), "prog/p/t1")).is_err());
        assert!(judge(pr(None, "prog/p/t1")).is_err());
        assert!(judge(pr(Some("bot/homelab"), "main")).is_err());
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
