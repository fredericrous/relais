//! What the drive takes from `stranded.json`: the entries whose head is still
//! their branch's (plan, "Needs a session").

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use super::ledger::Repository;
use super::Step;
use crate::programme::reap::Runner;

const REFS_WALL: Duration = Duration::from_secs(60);

/// One entry that stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Standing {
    pub branch: String,
    pub head: String,
    pub pr: Option<u64>,
    pub reason: String,
    pub step: Step,
    pub first_seen: i64,
}

/// Every branch, local and origin's, with the commit each ref stands at.
pub fn branch_tips(
    runner: &dyn Runner,
    repo_dir: &Path,
) -> Result<BTreeSet<(String, String)>, String> {
    let out = runner.run(
        "git",
        &[
            "for-each-ref",
            "--format=%(refname)%09%(objectname)",
            "refs/heads/",
            "refs/remotes/origin/",
        ],
        repo_dir,
        REFS_WALL,
    )?;
    if out.code != 0 {
        return Err(format!(
            "git for-each-ref exited {}: {}",
            out.code,
            out.stderr.trim()
        ));
    }
    Ok(out
        .stdout
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter_map(|(name, id)| {
            let branch = name
                .strip_prefix("refs/heads/")
                .or_else(|| name.strip_prefix("refs/remotes/origin/"))?;
            Some((branch.to_string(), id.to_string()))
        })
        .collect())
}

/// The entries of `repository` whose head `tips` still holds, the longest
/// seen first. A moved or unreadable head leaves its entry out.
pub fn standing(repository: &Repository, tips: &BTreeSet<(String, String)>) -> Vec<Standing> {
    let mut found: Vec<Standing> = repository
        .branches
        .iter()
        .filter(|(branch, listed)| tips.contains(&((*branch).clone(), listed.head.clone())))
        .map(|(branch, listed)| Standing {
            branch: branch.clone(),
            head: listed.head.clone(),
            pr: listed.pr,
            reason: listed.reason.clone(),
            step: listed.class.step(),
            first_seen: listed.first_seen,
        })
        .collect();
    found.sort_by(|one, other| {
        (one.first_seen, &one.branch).cmp(&(other.first_seen, &other.branch))
    });
    found
}
