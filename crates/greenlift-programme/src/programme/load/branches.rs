use super::super::gitgate::Gate;
use super::{
    answered, git_failed, git_objects, git_stdout, origin_default, run_git_ended, ObjectId,
    ProgrammeError,
};
use greenlift_core::procs::Ended;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// What a ticket's branch says of its plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchPlan {
    /// A committed plan under `docs/plans` names the ticket.
    Named,
    /// The branch exists and no plan under `docs/plans` names the ticket.
    Missing,
    /// Neither `prog/<slug>/<id>` nor `origin/prog/<slug>/<id>` exists.
    NoBranch,
}

/// Whether a committed plan on `prog/<slug>/<id>` (local or `origin`) has a
/// `ticket:` line equal to `key`. Committed plans only: an uncommitted one
/// reads as [`BranchPlan::Missing`]. The grep passes `-G --no-line-number
/// --no-column --no-color` so the user's `grep.*` config cannot change its
/// output; exit 1 with no output is "no line", any other end is an error.
pub fn branch_plan(
    gate: &Gate,
    repo: &Path,
    slug: &str,
    id: &str,
    key: &str,
) -> Result<BranchPlan, ProgrammeError> {
    let local = format!("refs/heads/prog/{slug}/{id}");
    let remote = format!("refs/remotes/origin/prog/{slug}/{id}");
    let printed = git_stdout(
        gate,
        repo,
        &["for-each-ref", "--format=%(refname)", &local, &remote],
    )?;
    let refs: Vec<&str> = printed
        .lines()
        .map(str::trim)
        .filter(|name| *name == local || *name == remote)
        .collect();
    if refs.is_empty() {
        return Ok(BranchPlan::NoBranch);
    }
    for name in refs {
        let output = run_git_ended(gate, repo, |wall| {
            let mut command = greenlift_core::git::git_command(repo);
            command.args([
                "grep",
                "-h",
                "-G",
                "--no-line-number",
                "--no-column",
                "--no-color",
                "-e",
                "^ticket:",
                name,
                "--",
                "docs/plans",
            ]);
            greenlift_core::procs::run_with_timeout(command, wall, None, super::cancel())
        })?;
        match output.ended {
            Ended::Exited(0) => {}
            Ended::Exited(1) if output.stdout.is_empty() => continue,
            Ended::Exited(_) | Ended::TimedOut | Ended::Cancelled | Ended::Signalled => {
                return Err(git_failed(repo, &output))
            }
        }
        if output.stdout.lines().any(|line| names_ticket(line, key)) {
            return Ok(BranchPlan::Named);
        }
    }
    Ok(BranchPlan::Missing)
}

/// Whether a `ticket:` line, less a trailing ` #` comment and the `\r`,
/// spaces and quotes around the value, is exactly `key`.
pub(super) fn names_ticket(line: &str, key: &str) -> bool {
    let Some(value) = line.strip_prefix("ticket:") else {
        return false;
    };
    let value = value.split(" #").next().unwrap_or(value);
    value.trim_matches(['\r', ' ', '"', '\'']) == key
}

/// The ids that a local branch or an `origin` remote-tracking branch named
/// `prog/<slug>/<id>` works, each with the latest committer date (Unix
/// seconds) among its refs.
///
/// Each ref and the default branch are read as commit ids once, so a branch
/// that moves during the listing is judged on one tip.
// holds-until: one pass reads the refs once for both listings; until then a
// pass that reads both runs `branch_is_merged` twice per ref (t46).
pub(super) fn branch_tips(
    gate: &Gate,
    repo: &Path,
    slug: &str,
    open: &BTreeSet<String>,
) -> Result<BTreeMap<String, i64>, ProgrammeError> {
    Ok(ref_heads(gate, repo, slug, Some(open))?
        .into_iter()
        .filter(|head| !head.merged) // its work is on the default branch: it holds nothing
        .fold(BTreeMap::new(), |mut tips, head| {
            let latest = tips.entry(head.ticket).or_insert(head.committed_unix);
            *latest = (*latest).max(head.committed_unix);
            tips
        }))
}

/// The newest head per ticket: an unmerged ref beats a merged one, then the
/// later commit wins.
pub fn newest_heads(heads: Vec<RefHead>) -> Vec<RefHead> {
    let mut best: BTreeMap<String, RefHead> = BTreeMap::new();
    for head in heads {
        let beats =
            |old: &RefHead| (!head.merged, head.committed_unix) > (!old.merged, old.committed_unix);
        if best.get(&head.ticket).is_none_or(beats) {
            best.insert(head.ticket.clone(), head);
        }
    }
    best.into_values().collect()
}

/// One `prog/<slug>/<id>` ref, local or `origin`'s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefHead {
    pub ticket: String,
    /// The tip's commit id.
    pub tip: String,
    /// When the tip was committed, Unix seconds.
    pub committed_unix: i64,
    /// Its work is on the default branch (see `branch_is_merged`).
    pub merged: bool,
}

/// Every `prog/<slug>/<id>` ref, with whether its work is on the default
/// branch, or only those of the tickets in `only` when it is given. A
/// default branch that does not resolve marks none merged.
pub(super) fn ref_heads(
    gate: &Gate,
    repo: &Path,
    slug: &str,
    only: Option<&BTreeSet<String>>,
) -> Result<Vec<RefHead>, ProgrammeError> {
    let local = format!("refs/heads/prog/{slug}/");
    let remote = format!("refs/remotes/origin/prog/{slug}/");
    let printed = git_stdout(
        gate,
        repo,
        &[
            "for-each-ref",
            "--format=%(refname)\t%(objectname)\t%(committerdate:unix)",
            &local,
            &remote,
        ],
    )?;
    // a base that does not resolve keeps every branch held
    let base = origin_default(gate, repo)?.map(|branch| branch.id);
    let mut heads = Vec::new();
    for line in printed.lines() {
        let mut fields = line.splitn(3, '\t');
        let (Some(name), Some(tip), Some(date)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let Some(id) = name
            .strip_prefix(&local)
            .or_else(|| name.strip_prefix(&remote))
        else {
            continue;
        };
        if only.is_some_and(|only| !only.contains(id)) {
            continue;
        }
        let merged = match &base {
            Some(base) => branch_is_merged(gate, repo, base, &ObjectId::printed_in(repo, tip)?)?,
            None => false,
        };
        let committed = date
            .trim()
            .parse::<i64>()
            .map_err(|e| ProgrammeError::Git {
                repo: repo.to_path_buf(),
                detail: format!("committer date of {name}: {e}"),
            })?;
        heads.push(RefHead {
            ticket: id.to_string(),
            tip: tip.to_string(),
            committed_unix: committed,
            merged,
        });
    }
    Ok(heads)
}

/// Whether the branch whose tip is the commit `tip` is merged into the
/// default branch whose tip is the commit `base`, in one of two cases:
///
/// - it carries commits of its own whose work `base` already holds: merging
///   it into `base` changes nothing, as after a squash or rebase merge
///   (another sha);
/// - it carries no commit of its own and its tip is on `base` but off its
///   first-parent history: it came in as the second parent of a merge commit.
///
/// A tip that is `base`'s tip or on its first-parent history is a fresh
/// claim, cut from the default branch: not merged.
///
/// Offline, in both cases: git alone, no `gh`. A git too old for
/// `merge-tree --write-tree`, a conflict, or any other git failure reads as
/// not merged.
// holds-until: claims or `gh` tell a branch merged by fast-forward (its tip
// is on `base`'s first-parent history) from a fresh claim, and a fresh claim
// cut from a commit that entered `base` as a merge's second parent (same shape
// as a merge-commit merge) from a merged branch; until then the second case
// reads as merged and releases its ticket while the session works (f147).
pub(super) fn branch_is_merged(
    gate: &Gate,
    repo: &Path,
    base: &ObjectId,
    tip: &ObjectId,
) -> Result<bool, ProgrammeError> {
    let range = format!("{}..{}", base.as_str(), tip.as_str());
    let ahead = answered(git_objects(
        gate,
        repo,
        &[base, tip],
        &["rev-list", "--count", &range],
        None,
    ))?;
    let Some(ahead) = ahead.and_then(|n| n.trim().parse::<u64>().ok()) else {
        return Ok(false);
    };
    if ahead == 0 {
        return merged_as_second_parent(gate, repo, base, tip);
    }
    let merged = answered(git_objects(
        gate,
        repo,
        &[base, tip],
        &["merge-tree", "--write-tree", base.as_str(), tip.as_str()],
        None,
    ))?;
    let tree = answered(git_objects(
        gate,
        repo,
        &[base],
        &["rev-parse", &format!("{}^{{tree}}", base.as_str())],
        None,
    ))?;
    Ok(matches!((merged, tree), (Some(m), Some(t))
        if m.lines().next().map(str::trim) == Some(t.trim())))
}

/// Whether `tip`, an ancestor of `base`, lies off `base`'s first-parent
/// history. The first-parent walk from `base` stops at the first commit `tip`
/// reaches, so the first parent of the last commit it prints is `tip` exactly
/// when `tip` is on that history. No commit printed (`tip` is `base`), a git
/// failure, or an unreadable answer reads as not merged.
pub(super) fn merged_as_second_parent(
    gate: &Gate,
    repo: &Path,
    base: &ObjectId,
    tip: &ObjectId,
) -> Result<bool, ProgrammeError> {
    let range = format!("{}..{}", tip.as_str(), base.as_str());
    let walked = answered(git_objects(
        gate,
        repo,
        &[tip, base],
        &["log", "--first-parent", "--format=%P", &range],
        None,
    ))?;
    let Some(walked) = walked else {
        return Ok(false);
    };
    let Some(parent) = walked
        .lines()
        .next_back() // a root commit prints an empty line: not merged
        .and_then(|line| line.split_whitespace().next())
    else {
        return Ok(false);
    };
    Ok(parent != tip.as_str())
}
