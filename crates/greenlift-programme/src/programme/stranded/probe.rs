//! The read-only probes of one repository: its branches and, for those whose
//! owner is gone, the [`Facts`] git, the forge, greengate, greenbelay and the
//! ledger hold of them. Nothing here fetches, writes a ref or changes a pull
//! request (`git merge-tree` alone leaves unreferenced objects); the caller
//! fetches first. A fact that cannot be read is `None`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::board::{judge_owner, owner_id, BoardBranch, Owner, SessionRecord};
use super::body::{body_lines, Change, ChangeKind, MergeAfter, PrName};
use super::forge::{Forge, ForgeError, ForgeKind, PrState, PullRequest};
use super::ledger::{Judged, Repository};
use super::{after_failures, classify, judged_head, Class, Facts, OpenPr, Origin, Prs};
use crate::programme::model::{Status, TicketRef};
use crate::programme::parse::parse_ticket;
use crate::programme::reap::{
    base_of, git, junk_path, parse_worktrees, work_lines, Out, ReadFailure, Runner, Worktree,
    PROBE_WALL,
};
use crate::programme::sections::{heading_title, prose_lines, HANDOFF_SECTION};
use crate::programme::session_state;

const TREE_SHA_WALL: Duration = Duration::from_secs(30);

/// Why a repository's branches could not be listed at all.
#[derive(Debug)]
pub enum ProbeError {
    Git {
        operation: &'static str,
        repo: PathBuf,
        detail: String,
    },
}

impl fmt::Display for ProbeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Git {
                operation,
                repo,
                detail,
            } => write!(f, "git {operation} in {}: {detail}", repo.display()),
        }
    }
}

impl std::error::Error for ProbeError {}

/// What the probe says while it reads.
#[derive(Debug, Clone, Copy)]
pub enum Notice<'a> {
    /// The pull requests are about to be listed.
    ReadingPulls,
    /// What their cache file could not do.
    PullsCache(&'a str),
}

/// What one repository's probe is told.
pub struct Inputs<'a> {
    /// The main checkout.
    pub repo_dir: &'a Path,
    /// Its `greenbelay board` entries; empty when the board could not be read.
    pub board: &'a [BoardBranch],
    /// Whether a branch's ticket has a live claim; `None` when unreadable.
    pub live_claim: &'a dyn Fn(&str) -> Option<bool>,
    /// Whether a `held_on` ticket reads closed on its origin; `None` when
    /// it cannot be read, which keeps the hold.
    pub cause_closed: &'a dyn Fn(&TicketRef) -> Option<bool>,
    /// greenlift's record of a session, as [`session_record`] reads it.
    pub record: &'a dyn Fn(&str) -> SessionRecord,
    pub ledger: &'a Repository,
    /// `<home>/.claude/greenbelay/implementation-review/by-tree`.
    pub review_dir: &'a Path,
    /// `<home>/.netrc`.
    pub netrc: &'a Path,
    /// Where the closed pull requests are kept between passes.
    pub pulls_dir: &'a Path,
    pub say: &'a dyn Fn(Notice<'_>),
    /// Unix seconds.
    pub now: i64,
}

/// One branch as judged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    /// The head judged; for an owner not gone, the local or else origin's tip.
    pub head: String,
    /// The local tip as judged; `None` with no local branch.
    pub local: Option<String>,
    /// Origin's tip as judged; `None` when it has no such branch.
    pub origin: Option<String>,
    /// The board owner's session, else the last one seen.
    pub owner_id: Option<String>,
    pub worktree: Option<PathBuf>,
    /// The open pull request, else the newest one: its number and URL.
    pub pr: Option<(u64, String)>,
    pub facts: Facts,
    pub class: Class,
}

impl Branch {
    /// What the ledger keeps of this branch.
    pub fn judged(&self) -> Judged {
        Judged {
            branch: self.name.clone(),
            class: self.class.clone(),
            head: self.head.clone(),
            pr: self.pr.as_ref().map(|(number, _)| *number),
        }
    }
}

/// The branches of one repository.
#[derive(Debug)]
pub struct Probed {
    pub branches: Vec<Branch>,
    /// Why the pull requests could not be listed: every branch with a gone
    /// owner then reads unknown, and the pass failed for this repository.
    pub forge_error: Option<ForgeError>,
    /// Why a fact of a branch could not be read, under the branch's name.
    pub causes: Vec<(String, ForgeError)>,
}

/// greenlift's own record of `session`, with `alive` asked of its pid.
pub fn session_record(
    state_dir: &Path,
    session: &str,
    alive: impl Fn(u32) -> bool,
) -> SessionRecord {
    if !greenlift_core::procs::is_uuid(session) {
        return SessionRecord::Missing;
    }
    let Some(record) = session_state::last_record(state_dir, session) else {
        let file = session_state::dir(state_dir).join(format!("{session}.state"));
        return match std::fs::metadata(file) {
            Err(cause) if cause.kind() == std::io::ErrorKind::NotFound => SessionRecord::Missing,
            Ok(_) | Err(_) => SessionRecord::Unreadable,
        };
    };
    if record.is_ended() {
        return SessionRecord::Ended;
    }
    let Some(pid) = record.pid else {
        return SessionRecord::Unreadable;
    };
    // Another process start under the same pid is a reused pid.
    let reused = || {
        matches!(
            (record.proc_start.as_deref(), greenlift_core::procs::start_time(pid)),
            (Some(written), Some(now)) if written != now
        )
    };
    if alive(pid) && !reused() {
        SessionRecord::Running
    } else {
        SessionRecord::Ended
    }
}

/// The stable patch id of what `head` changes since its merge base with
/// `base`; `None` when it cannot be told or nothing changes.
pub fn patch_id(runner: &dyn Runner, repo: &Path, base: &str, head: &str) -> Option<String> {
    // `patch-id` reads its input, which the runner cannot feed: a pipe, with
    // the range passed as an argument and never spliced into the script.
    const SCRIPT: &str = "git --no-optional-locks diff --no-color --no-ext-diff --no-textconv \
                          --full-index --binary \"$1\" -- | git patch-id --stable";
    let range = format!("{base}...{head}");
    let out = runner
        .run("sh", &["-c", SCRIPT, "sh", &range], repo, PROBE_WALL)
        .ok()
        .filter(|out| out.code == 0)?;
    out.stdout.split_whitespace().next().map(str::to_string)
}

/// Runs every git call without the optional index lock (what
/// `GIT_OPTIONAL_LOCKS=0` does), so a probe never collides with a session.
struct LockFree<'a>(&'a dyn Runner);

impl Runner for LockFree<'_> {
    fn run(&self, program: &str, args: &[&str], cwd: &Path, wall: Duration) -> Result<Out, String> {
        self.0.run(program, &lock_free(program, args), cwd, wall)
    }

    fn read(
        &self,
        program: &str,
        args: &[&str],
        cwd: &Path,
        wall: Duration,
    ) -> Result<Out, ReadFailure> {
        self.0.read(program, &lock_free(program, args), cwd, wall)
    }

    fn fetch(&self, args: &[&str], cwd: &Path, wall: Duration) -> Result<Out, ReadFailure> {
        self.0.fetch(&lock_free("git", args), cwd, wall)
    }
}

/// `args` of `program`, with `--no-optional-locks` first for git.
fn lock_free<'a>(program: &str, args: &[&'a str]) -> Vec<&'a str> {
    let flag = (program == "git").then_some("--no-optional-locks");
    flag.into_iter().chain(args.iter().copied()).collect()
}

/// A branch's tips.
#[derive(Default)]
struct Tips {
    local: Option<String>,
    origin: Option<String>,
}

/// The git reads of one checkout against one base commit.
struct Repo<'a> {
    runner: &'a dyn Runner,
    dir: &'a Path,
    base: String,
}

impl Repo<'_> {
    fn out(&self, args: &[&str]) -> Option<Out> {
        git(self.runner, self.dir, args, PROBE_WALL).ok()
    }

    fn read(&self, args: &[&str]) -> Option<String> {
        self.out(args)
            .filter(|out| out.code == 0)
            .map(|out| out.stdout)
    }

    fn is_ancestor(&self, ancestor: &str, of: &str) -> Option<bool> {
        match self
            .out(&["merge-base", "--is-ancestor", ancestor, of])?
            .code
        {
            0 => Some(true),
            1 => Some(false),
            _ => None,
        }
    }

    /// Whether the base holds `head`'s work: `head` is on it, or merging it
    /// changes nothing, as after a squash or rebase merge (the content test of
    /// `load::branches::branch_is_merged`, with a failure told apart from no).
    fn in_base(&self, head: &str) -> Option<bool> {
        self.holds(&self.base, head)
    }

    /// Whether `holder` holds `head`'s work, by the test of [`Self::in_base`].
    fn holds(&self, holder: &str, head: &str) -> Option<bool> {
        if self.is_ancestor(head, holder)? {
            return Some(true);
        }
        let merged = self.out(&["merge-tree", "--write-tree", holder, head])?;
        match merged.code {
            0 => {
                let tree = self.read(&["rev-parse", &format!("{holder}^{{tree}}")])?;
                Some(merged.stdout.lines().next().map(str::trim) == Some(tree.trim()))
            }
            1 => Some(false),
            _ => None,
        }
    }

    /// The commits of `head` with no patch equivalent in `upstream`.
    fn missing_from(&self, upstream: &str, head: &str) -> Option<BTreeSet<String>> {
        let printed = self.read(&["cherry", upstream, head])?;
        Some(
            printed
                .lines()
                .filter_map(|line| line.strip_prefix("+ "))
                .map(str::to_string)
                .collect(),
        )
    }

    /// Commits of the local head in neither origin's branch nor the base.
    fn unpushed(&self, tips: &Tips, ledger: &Repository) -> Option<bool> {
        let Some(local) = tips.local.as_deref() else {
            return Some(false);
        };
        if ledger.replaced(local) {
            return Some(false);
        }
        let mut missing = self.missing_from(&self.base, local)?;
        if let Some(origin) = tips.origin.as_deref() {
            let not_on_origin = self.missing_from(origin, local)?;
            missing.retain(|commit| not_on_origin.contains(commit));
        }
        if missing.is_empty() {
            return Some(false);
        }
        self.in_base(local).map(|merged| !merged)
    }

    fn changes(&self, head: &str) -> Option<Vec<Change>> {
        let range = format!("{}...{head}", self.base);
        let printed = self.read(&[
            "diff",
            "--name-status",
            "-z",
            "-M",
            "--no-ext-diff",
            &range,
            "--",
        ])?;
        parse_changes(&printed)
    }

    /// `path` as `rev` holds it: `Some(None)` when it has no such file.
    fn file_at(&self, rev: &str, path: &str) -> Option<Option<String>> {
        let listed = self.read(&["ls-tree", "--full-tree", "--name-only", rev, "--", path])?;
        if listed.is_empty() {
            return Some(None);
        }
        self.read(&["show", &format!("{rev}:{path}")]).map(Some)
    }

    /// Whether a plan the diff changes is still `active` at `head`.
    fn plan_active(&self, head: &str, changes: &[Change]) -> Option<bool> {
        let plans: Vec<&str> = changes
            .iter()
            .map(|change| change.path.as_str())
            .filter(|path| {
                path.strip_prefix("docs/plans/").is_some_and(|name| {
                    !name.contains('/') && name.ends_with(".md") && !name.ends_with(".reviews.md")
                })
            })
            .collect();
        let mut unread = false;
        for path in plans {
            // A deleted plan, or a rename's old name, is not at the head.
            match self.file_at(head, path) {
                Some(Some(text)) => match front_matter_active(&text) {
                    Some(true) => return Some(true),
                    Some(false) => {}
                    None => unread = true,
                },
                Some(None) => {}
                None => unread = true,
            }
        }
        (!unread).then_some(false)
    }

    /// Whether the ticket reads open at `head`, and the `held:` reasons of
    /// its Handoff at `head` and on the base. A branch with no ticket file in
    /// either is no ticket branch (a fold branch); `None` is a failed read.
    fn ticket(
        &self,
        (branch, head): (&str, &str),
        cause_closed: &dyn Fn(&TicketRef) -> Option<bool>,
    ) -> (Option<bool>, Option<Vec<String>>) {
        let Some((slug, id)) = ticket_of(branch) else {
            return (Some(false), Some(Vec::new()));
        };
        let path = format!("docs/programmes/{slug}/{id}.md");
        let Some(at_head) = self.file_at(head, &path) else {
            return (None, None);
        };
        let at_base = self.file_at(&self.base, &path);
        // The ticket as the head has it, else as the base does.
        let text = match (&at_head, &at_base) {
            (Some(text), _) | (None, Some(Some(text))) => text,
            (None, Some(None)) => return (Some(false), Some(Vec::new())),
            (None, None) => return (None, None),
        };
        let parsed = parse_ticket(id, text).0;
        let open = parsed.as_ref().map(|ticket| ticket.status == Status::Open);
        // An open `held_on` entry holds the branch as a `held:` line does;
        // one whose ticket reads closed holds nothing.
        let held_on: Vec<String> = parsed
            .iter()
            .flat_map(|ticket| &ticket.held_on)
            .filter(|cause| cause_closed(cause) != Some(true))
            .map(|cause| format!("held on {}", cause.label()))
            .collect();
        let held = at_base.as_ref().map(|at_base| {
            let mut held = handoff_held(text);
            for reason in at_base
                .as_deref()
                .map(handoff_held)
                .unwrap_or_default()
                .into_iter()
                .chain(held_on)
            {
                if !held.contains(&reason) {
                    held.push(reason);
                }
            }
            held
        });
        (open, held)
    }
}

/// The slug and ticket id of a `prog/<slug>/<id>` branch.
pub fn ticket_of(branch: &str) -> Option<(&str, &str)> {
    let (slug, id) = branch.strip_prefix("prog/")?.split_once('/')?;
    (!id.contains('/')).then_some((slug, id))
}

/// The `held:` reasons of the `## Handoff` sections outside fences.
fn handoff_held(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut inside = false;
    let mut section = String::new();
    for (_, line) in prose_lines(&lines, 0) {
        if line.starts_with("# ") || line.starts_with("## ") {
            inside = heading_title(line) == Some(HANDOFF_SECTION);
        } else if inside {
            section.push_str(line);
            section.push('\n');
        }
    }
    body_lines(&section).held
}

/// Whether the `---` front matter says `status: active`; `None` when it never
/// closes.
fn front_matter_active(text: &str) -> Option<bool> {
    let mut lines = text.lines().map(str::trim_end);
    if lines.next() != Some("---") {
        return Some(false);
    }
    let mut active = false;
    for line in lines {
        if line == "---" {
            return Some(active);
        }
        if let Some(value) = line.strip_prefix("status:") {
            let value = value.split(" #").next().unwrap_or(value);
            active = value.trim_matches([' ', '"', '\'']) == "active";
        }
    }
    None
}

/// `git diff --name-status -z`, both names of a rename kept.
fn parse_changes(printed: &str) -> Option<Vec<Change>> {
    let mut fields = printed.split_terminator('\0');
    let mut changes = Vec::new();
    while let Some(status) = fields.next() {
        let mut path = fields.next()?.to_string();
        let kind = match status.chars().next()? {
            'M' => ChangeKind::Modified,
            'A' => ChangeKind::Added,
            'D' => ChangeKind::Deleted,
            'R' => {
                changes.push(Change {
                    kind: ChangeKind::Renamed,
                    path,
                });
                path = fields.next()?.to_string();
                ChangeKind::Renamed
            }
            'C' => {
                path = fields.next()?.to_string();
                ChangeKind::Added
            }
            _ => ChangeKind::Other,
        };
        changes.push(Change { kind, path });
    }
    Some(changes)
}

/// The directory name of the main checkout, which greenbelay files a review
/// under.
fn repository_name(repo: &Repo<'_>) -> Option<String> {
    let printed = repo.read(&["rev-parse", "--git-common-dir"])?;
    let common = std::fs::canonicalize(repo.dir.join(printed.trim())).ok()?;
    let name = common.parent()?.file_name()?;
    Some(name.to_string_lossy().into_owned())
}

/// Whether greenbelay stored a passing review of `head`'s tree.
fn review_stored(repo: &Repo<'_>, review_dir: &Path, name: &str, head: &str) -> Option<bool> {
    let out = repo
        .runner
        .run("greenbelay", &["tree-sha", head], repo.dir, TREE_SHA_WALL)
        .ok()
        .filter(|out| out.code == 0)?;
    let id = out.stdout.trim();
    if id.len() != 64 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let text = std::fs::read_to_string(review_dir.join(name).join(format!("{id}.json"))).ok()?;
    let record: serde_json::Value = serde_json::from_str(&text).ok()?;
    let verdict = record.get("verdict")?.as_str()?;
    Some(matches!(verdict, "approve" | "approve-with-changes"))
}

/// The forge of a repository and its list, or why there is none.
struct Listing<'a> {
    forge: Forge<'a>,
    pulls: Vec<PullRequest>,
}

fn listing<'a>(
    runner: &'a dyn Runner,
    dir: &'a Path,
    inputs: &Inputs<'_>,
) -> Result<Listing<'a>, ForgeError> {
    let forge = Forge::open(runner, dir, inputs.netrc)?;
    (inputs.say)(Notice::ReadingPulls);
    let note = |note: &str| (inputs.say)(Notice::PullsCache(note));
    let pulls = forge.pull_requests(inputs.pulls_dir, &note)?;
    Ok(Listing { forge, pulls })
}

impl Listing<'_> {
    /// The branch's own pull requests, newest first: a fork's never counts.
    fn of(&self, branch: &str) -> Vec<&PullRequest> {
        let mut found: Vec<&PullRequest> = self
            .pulls
            .iter()
            .filter(|pr| !pr.cross_repository && pr.head_branch == branch)
            .collect();
        found.sort_by_key(|pr| std::cmp::Reverse(pr.number));
        found
    }

    /// Whether the pull request `name` is merged, or why that cannot be read.
    /// `candidate` is the number of the pull request naming it when that is
    /// not the judged branch's.
    fn merged(&self, name: &PrName, candidate: Option<u64>) -> Result<bool, ForgeError> {
        self.forge
            .merged(name.repo.as_deref(), name.number)
            .map_err(|cause| match cause {
                // Nothing failed, so there is no read to name.
                ForgeError::Interrupted => ForgeError::Interrupted,
                cause => ForgeError::MergeAfter {
                    repo: self.forge.repository_of(name.repo.as_deref()),
                    number: name.number,
                    candidate,
                    cause: Box::new(cause),
                },
            })
    }

    fn open_pr(
        &self,
        repo: &Repo<'_>,
        pr: &PullRequest,
        head: Option<&str>,
    ) -> (OpenPr, Vec<ForgeError>) {
        let mut causes = Vec::new();
        // The forge's checks and mergeability speak of its own head only.
        let same_head = head == Some(pr.head_sha.as_str());
        let checks = same_head
            .then(|| self.forge.checks(pr.number))
            .and_then(|read| match read {
                Ok(read) => {
                    causes.extend(read.diagnostic);
                    Some(read.checks)
                }
                Err(cause) => {
                    causes.push(cause);
                    None
                }
            });
        let mut conflicting = pr.conflicting.filter(|_| same_head);
        // Forgejo's "not mergeable" names no cause; git can show a conflict.
        if conflicting.is_none() && same_head && self.forge.kind() == ForgeKind::Forgejo {
            let merged = repo.out(&["merge-tree", "--write-tree", &repo.base, &pr.head_sha]);
            conflicting = merged.and_then(|out| match out.code {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            });
        }
        let body = body_lines(&pr.body);
        let merge_after_merged = match &body.merge_after {
            MergeAfter::One(name) => match self.merged(name, None) {
                Ok(merged) => Some(merged),
                Err(cause) => {
                    causes.push(cause);
                    None
                }
            },
            MergeAfter::None | MergeAfter::Several(_) | MergeAfter::Unreadable(_) => None,
        };
        let open = OpenPr {
            number: pr.number,
            draft: pr.draft,
            conflicting,
            checks,
            body,
            merge_after_merged,
        };
        (open, causes)
    }

    /// Whether `pr`, open, may stand for another's changes: nothing it says
    /// makes it wait. With it, why its `merge-after:` could not be read.
    fn may_contain(
        &self,
        repo: &Repo<'_>,
        inputs: &Inputs<'_>,
        pr: &PullRequest,
    ) -> (bool, Option<ForgeError>) {
        if pr.draft || pr.cross_repository {
            return (false, None);
        }
        let body = body_lines(&pr.body);
        if !body.held.is_empty() {
            return (false, None);
        }
        // It may name the contained PR, and each would wait for the other.
        let (waits, cause) = match &body.merge_after {
            MergeAfter::None => (false, None),
            MergeAfter::One(name) => match self.merged(name, Some(pr.number)) {
                Ok(merged) => (!merged, None),
                Err(cause) => (true, Some(cause)),
            },
            MergeAfter::Several(_) | MergeAfter::Unreadable(_) => (true, None),
        };
        let (_, held) = repo.ticket((&pr.head_branch, &pr.head_sha), inputs.cause_closed);
        (!waits && held.is_some_and(|held| held.is_empty()), cause)
    }

    /// The lowest-numbered other open pull request to `default` that holds the
    /// changes of `head`, the head of `number`. Two that hold each other: the
    /// lower number goes on. A head git cannot read holds nothing.
    fn containing(
        &self,
        repo: &Repo<'_>,
        inputs: &Inputs<'_>,
        default: &str,
        (number, head): (u64, &str),
    ) -> (Option<u64>, Vec<ForgeError>) {
        let mut holders: Vec<&PullRequest> = self
            .pulls
            .iter()
            // Before git is asked: the list holds every pull request ever made.
            .filter(|pr| pr.state == PrState::Open && pr.number != number)
            .filter(|pr| pr.base_branch.as_deref() == Some(default))
            .filter(|pr| repo.holds(&pr.head_sha, head) == Some(true))
            .filter(|pr| number > pr.number || repo.holds(head, &pr.head_sha) != Some(true))
            .collect();
        holders.sort_by_key(|pr| pr.number);
        let mut causes = Vec::new();
        for pr in holders {
            let (holds, cause) = self.may_contain(repo, inputs, pr);
            causes.extend(cause);
            if holds {
                return (Some(pr.number), causes);
            }
        }
        (None, causes)
    }
}

/// The facts of a branch whose owner is not gone: nothing more is read.
fn untouched(owner: Owner) -> Facts {
    Facts {
        owner,
        prs: None,
        unpushed: None,
        origin: None,
        uncommitted: None,
        in_base: None,
        handoff_held: None,
        ticket_open: None,
        plan_active: None,
        changes: None,
        reviewed: false,
        contains_base: None,
        reran: false,
        contained_in: None,
        head_age_secs: 0,
    }
}

/// Everything about a gone owner's branch, and the head judged.
fn gather(
    repo: &Repo<'_>,
    inputs: &Inputs<'_>,
    (name, tips): (&str, &Tips),
    worktree: Option<&Worktree>,
    listing: Option<&Listing<'_>>,
    (default, review_name): (&str, Option<&str>),
) -> (Facts, Option<String>, Vec<ForgeError>) {
    let mut causes = Vec::new();
    let unpushed = repo.unpushed(tips, inputs.ledger);
    let judged = judged_head(tips.local.as_deref(), tips.origin.as_deref(), unpushed);
    let origin = match (tips.origin.as_deref(), judged) {
        (None, _) => Some(Origin::Absent),
        (Some(origin), Some(head)) => repo.is_ancestor(origin, head).map(|ancestor| {
            if ancestor {
                Origin::Ancestor
            } else {
                Origin::Diverged
            }
        }),
        (Some(_), None) => None,
    };
    // A worktree whose directory is gone holds no files.
    let uncommitted = match worktree.map(|wt| (wt, wt.path.try_exists())) {
        None | Some((_, Ok(false))) => Some(false),
        Some((wt, Ok(true))) => work_lines(repo.runner, wt, junk_path)
            .ok()
            .map(|lines| lines > 0),
        Some((_, Err(_))) => None,
    };
    let prs = listing.map(|listing| {
        let found = listing.of(name);
        Prs {
            merged: found.iter().any(|pr| pr.state == PrState::Merged),
            closed_unmerged: found.iter().any(|pr| pr.state == PrState::Closed),
            open: found.iter().find(|pr| pr.state == PrState::Open).map(|pr| {
                let (open, unread) = listing.open_pr(repo, pr, judged);
                causes.extend(unread);
                open
            }),
        }
    });
    let contained_in = listing.zip(judged).and_then(|(listing, head)| {
        let open = prs.as_ref()?.open.as_ref()?.number;
        let (holder, unread) = listing.containing(repo, inputs, default, (open, head));
        causes.extend(unread);
        holder
    });
    let changes = judged.and_then(|head| repo.changes(head));
    let plan_active = judged
        .zip(changes.as_deref())
        .and_then(|(head, changes)| repo.plan_active(head, changes));
    let (ticket_open, handoff_held) = judged.map_or((None, None), |head| {
        repo.ticket((name, head), inputs.cause_closed)
    });
    let reviewed = judged.is_some_and(|head| {
        review_name.and_then(|name| review_stored(repo, inputs.review_dir, name, head))
            == Some(true)
            || patch_id(repo.runner, repo.dir, &repo.base, head)
                .is_some_and(|patch| inputs.ledger.rebased_reviewed(head, &patch))
    });
    let facts = Facts {
        owner: Owner::Gone,
        prs,
        unpushed,
        origin,
        uncommitted,
        in_base: judged.and_then(|head| repo.in_base(head)),
        handoff_held,
        ticket_open,
        plan_active,
        changes,
        reviewed,
        contains_base: judged.and_then(|head| repo.is_ancestor(&repo.base, head)),
        reran: judged.is_some_and(|head| inputs.ledger.was_rerun(head)),
        contained_in,
        head_age_secs: 0,
    };
    (facts, judged.map(str::to_string), causes)
}

/// A git read the probe cannot go on without.
fn required(
    runner: &dyn Runner,
    dir: &Path,
    operation: &'static str,
    args: &[&str],
) -> Result<String, ProbeError> {
    let failed = |detail: String| ProbeError::Git {
        operation,
        repo: dir.to_path_buf(),
        detail,
    };
    let out = git(runner, dir, args, PROBE_WALL).map_err(failed)?;
    if out.code != 0 {
        return Err(failed(format!("exit {}: {}", out.code, out.stderr.trim())));
    }
    Ok(out.stdout)
}

/// The tips of every branch but `default`, from `for-each-ref`'s lines.
fn branch_tips<'a>(refs: &'a str, default: &str) -> BTreeMap<&'a str, Tips> {
    let mut branches: BTreeMap<&str, Tips> = BTreeMap::new();
    for (name, id) in refs.lines().filter_map(|line| line.split_once('\t')) {
        let (name, local) = match name.strip_prefix("refs/heads/") {
            Some(name) => (name, true),
            None => match name.strip_prefix("refs/remotes/origin/") {
                Some(name) => (name, false),
                None => continue,
            },
        };
        if name == default || name == "HEAD" {
            continue;
        }
        let tips = branches.entry(name).or_default();
        let tip = if local {
            &mut tips.local
        } else {
            &mut tips.origin
        };
        *tip = Some(id.to_string());
    }
    branches
}

/// A branch with its owner judged.
struct Owned<'a> {
    name: &'a str,
    tips: Tips,
    owner: Owner,
    owner_id: Option<String>,
}

fn owned<'a>(inputs: &Inputs<'_>, name: &'a str, tips: Tips) -> Owned<'a> {
    let entry = inputs.board.iter().find(|entry| entry.branch == name);
    let claim = (inputs.live_claim)(name);
    Owned {
        name,
        tips,
        owner: judge_owner(entry, inputs.record, claim, inputs.now),
        owner_id: entry.and_then(|entry| owner_id(entry, inputs.now)),
    }
}

/// What the judging of every branch reads.
struct Judging<'a> {
    repo: Repo<'a>,
    inputs: &'a Inputs<'a>,
    default: &'a str,
    worktrees: Vec<Worktree>,
    listing: Option<Listing<'a>>,
    review_name: Option<String>,
}

impl Judging<'_> {
    /// `None` for a branch with no tip to judge. With the branch, what could
    /// not be read of it.
    fn branch(&self, found: Owned<'_>) -> Option<(Branch, Vec<ForgeError>)> {
        let Owned {
            name,
            tips,
            owner,
            owner_id,
        } = found;
        let full = format!("refs/heads/{name}");
        let worktree = self
            .worktrees
            .iter()
            .find(|wt| wt.branch.as_deref() == Some(full.as_str()));
        let tip = tips.local.clone().or_else(|| tips.origin.clone());
        let (mut facts, judged, unread) = match owner {
            Owner::Gone => gather(
                &self.repo,
                self.inputs,
                (name, &tips),
                worktree,
                self.listing.as_ref(),
                (self.default, self.review_name.as_deref()),
            ),
            Owner::Live | Owner::Unknown => (untouched(owner), None, Vec::new()),
        };
        let head = judged.or(tip)?;
        let ledger = self.inputs.ledger;
        facts.head_age_secs = ledger.head_age_secs(name, &head, self.inputs.now);
        let attempt = ledger.attempt(&head, self.inputs.now);
        let class = after_failures(classify(&facts), attempt);
        let pr = self
            .listing
            .as_ref()
            .filter(|_| owner == Owner::Gone)
            .and_then(|listing| {
                let found = listing.of(name);
                found
                    .iter()
                    .find(|pr| pr.state == PrState::Open)
                    .or_else(|| found.first())
                    .map(|pr| (pr.number, pr.url.clone()))
            });
        let branch = Branch {
            name: name.to_string(),
            head,
            local: tips.local,
            origin: tips.origin,
            owner_id,
            worktree: worktree.map(|wt| wt.path.clone()),
            pr,
            facts,
            class,
        };
        Some((branch, unread))
    }
}

/// Judges every branch of the repository but the default one, local or on
/// origin. The forge and the costly facts are read only for branches whose
/// owner is gone.
pub fn probe(runner: &dyn Runner, inputs: &Inputs<'_>) -> Result<Probed, ProbeError> {
    let runner = LockFree(runner);
    let dir = inputs.repo_dir;
    let base_name = base_of(&runner, dir);
    let base = required(
        &runner,
        dir,
        "rev-parse",
        &["rev-parse", "--verify", &format!("{base_name}^{{commit}}")],
    )?;
    let repo = Repo {
        runner: &runner,
        dir,
        base: base.trim().to_string(),
    };
    let default = base_name.strip_prefix("origin/").unwrap_or(&base_name);
    let refs = required(
        &runner,
        dir,
        "for-each-ref",
        &[
            "for-each-ref",
            "--format=%(refname)%09%(objectname)",
            "refs/heads/",
            "refs/remotes/origin/",
        ],
    )?;
    let worktrees = parse_worktrees(&required(
        &runner,
        dir,
        "worktree list",
        &["worktree", "list", "--porcelain"],
    )?);
    let branches: Vec<Owned<'_>> = branch_tips(&refs, default)
        .into_iter()
        .map(|(name, tips)| owned(inputs, name, tips))
        .collect();
    let gone = branches.iter().any(|found| found.owner == Owner::Gone);
    let (listing, forge_error) = match gone.then(|| listing(&runner, dir, inputs)) {
        Some(Ok(listing)) => (Some(listing), None),
        Some(Err(error)) => (None, Some(error)),
        None => (None, None),
    };
    let review_name = gone.then(|| repository_name(&repo)).flatten();
    let judging = Judging {
        repo,
        inputs,
        default,
        worktrees,
        listing,
        review_name,
    };
    let judged: Vec<(Branch, Vec<ForgeError>)> = branches
        .into_iter()
        .filter_map(|found| judging.branch(found))
        .collect();
    let mut causes = Vec::new();
    let mut branches = Vec::new();
    for (branch, unread) in judged {
        causes.extend(unread.into_iter().map(|cause| (branch.name.clone(), cause)));
        branches.push(branch);
    }
    Ok(Probed {
        branches,
        forge_error,
        causes,
    })
}

#[cfg(test)]
mod tests;
