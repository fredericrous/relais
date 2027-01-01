//! The steps of the pass, one function each, every process through
//! [`Runner`]. Each asks again, right before it changes anything, whether the
//! branch is still free: no live claim, no process inside its worktree and no
//! head moved since it was judged.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::body::{last_line, plain};
use super::forge::{Forge, ForgeError};
use super::ledger::{Rebased, Repository};
use super::probe::{patch_id, ticket_of, Branch};
use super::turn::{self, Checkout, Turn, Unread};
use crate::programme::reap::push::{clear_marker, read_marker, write_marker, RETRY_SECS};
use crate::programme::reap::{
    base_of, busy_pids, git, inside, parse_worktrees, real, Out, ReadFailure, Runner, Worktree,
    FETCH_WALL, PROBE_WALL,
};

const DRY_RUN_WALL: Duration = Duration::from_secs(5 * 60);
/// A land runs the push gates.
const LAND_WALL: Duration = Duration::from_secs(20 * 60);
const SHIP_WALL: Duration = Duration::from_secs(10 * 60);
const WORKTREE_WALL: Duration = Duration::from_secs(10 * 60);
const REBASE_WALL: Duration = Duration::from_secs(5 * 60);
/// The branches of the throwaway rebase worktrees.
/// Named after greenlift, so the sweep never meets a person's own branch.
const SALVAGE: &str = "greenlift-salvage/";

/// Why a step did not do its work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Halt {
    /// The branch is not free: nothing is recorded.
    Refused(String),
    /// Whether the step is safe could not be told, or it would land elsewhere
    /// than the branch: nothing is recorded, and the pass reports it.
    Unsafe(String),
    /// Nothing to do yet: a later pass looks again.
    NotYet(String),
    /// Waiting for its place in the merge line: the branch stays in flight.
    Queued(String),
    /// Counted against the head.
    Failed(String),
    /// No retry can help.
    NeedsSession(String),
    /// A signal cut a read of origin, or a stop or signal came before `ship`
    /// started: the step waits for the next pass and nothing is recorded.
    Interrupted,
}

impl fmt::Display for Halt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(why) => write!(f, "refused: {why}"),
            Self::Unsafe(why) => write!(f, "not safe: {why}"),
            Self::NotYet(why) => write!(f, "not yet: {why}"),
            Self::Queued(why) => write!(f, "waiting: {why}"),
            Self::Failed(why) => write!(f, "failed: {why}"),
            Self::NeedsSession(why) => write!(f, "needs a session: {why}"),
            Self::Interrupted => f.write_str("interrupted"),
        }
    }
}

impl Halt {
    /// What happened, without the variant's word.
    pub fn reason(&self) -> &str {
        match self {
            Self::Refused(why)
            | Self::Unsafe(why)
            | Self::NotYet(why)
            | Self::Queued(why)
            | Self::Failed(why)
            | Self::NeedsSession(why) => why,
            Self::Interrupted => "interrupted",
        }
    }
}

impl std::error::Error for Halt {}

impl From<ForgeError> for Halt {
    fn from(error: ForgeError) -> Self {
        match error {
            ForgeError::Interrupted => Self::Interrupted,
            error @ (ForgeError::Remote { .. }
            | ForgeError::Run { .. }
            | ForgeError::Response { .. }
            | ForgeError::Cut { .. }
            | ForgeError::Repository { .. }
            | ForgeError::MergeAfter { .. }) => Self::Failed(plain(&error.to_string())),
        }
    }
}

/// What the steps of one repository are told.
pub struct Actor<'a> {
    pub runner: &'a dyn Runner,
    /// The name the events and the ledger know the repository by.
    pub repo: &'a str,
    /// The main checkout.
    pub repo_dir: &'a Path,
    /// Where throwaway worktrees go.
    pub scratch: &'a Path,
    /// f208's push failure markers.
    pub marker_dir: &'a Path,
    /// `<home>/.netrc`.
    pub netrc: &'a Path,
    /// The merge line's script where git config names none.
    pub turn_script: &'a Path,
    /// Whether a branch's ticket has a live claim; `None` when unreadable.
    pub live_claim: &'a dyn Fn(&str) -> Option<bool>,
    /// Unix seconds.
    pub now: i64,
}

fn exit_line(tool: &str, out: &Out) -> String {
    format!("{tool} exit {}: {}", out.code, last_line(out))
}

impl Actor<'_> {
    fn run(&self, program: &str, args: &[&str], cwd: &Path, wall: Duration) -> Result<Out, Halt> {
        self.runner
            .run(program, args, cwd, wall)
            .map_err(|cause| Halt::Failed(format!("{program}: {}", plain(&cause))))
    }

    /// A git command that has to exit 0; its trimmed output.
    fn git(&self, cwd: &Path, args: &[&str], wall: Duration) -> Result<String, Halt> {
        let out = git(self.runner, cwd, args, wall).map_err(|cause| Halt::Failed(plain(&cause)))?;
        if out.code != 0 {
            return Err(Halt::Failed(exit_line("git", &out)));
        }
        Ok(out.stdout.trim().to_string())
    }

    /// [`Self::git`] for a command that only reads origin, which a signal
    /// may end.
    fn git_read(&self, cwd: &Path, args: &[&str], wall: Duration) -> Result<String, Halt> {
        let read = self.runner.read("git", args, cwd, wall);
        self.read_out(args, read)
    }

    /// [`Self::git_read`] of a `git fetch`, whose stopped run has the ref
    /// locks it left removed ([`Runner::fetch`]).
    fn git_fetch(&self, cwd: &Path, args: &[&str], wall: Duration) -> Result<String, Halt> {
        let fetched = self.runner.fetch(args, cwd, wall);
        self.read_out(args, fetched)
    }

    /// The trimmed stdout of a read of `git <args>` that has to exit 0.
    fn read_out(&self, args: &[&str], read: Result<Out, ReadFailure>) -> Result<String, Halt> {
        let out = read.map_err(|failure| match failure {
            ReadFailure::Interrupted => Halt::Interrupted,
            ReadFailure::Failed(cause) | ReadFailure::Unstarted(cause) => {
                let command = args.first().copied().unwrap_or("");
                Halt::Failed(plain(&format!("git {command}: {cause}")))
            }
        })?;
        if out.code != 0 {
            return Err(Halt::Failed(exit_line("git", &out)));
        }
        Ok(out.stdout.trim().to_string())
    }

    /// The main checkout, for its merge line.
    pub fn checkout(&self) -> Checkout<'_> {
        Checkout {
            runner: self.runner,
            dir: self.repo_dir,
            script: self.turn_script,
        }
    }

    /// `origin/<default>` and `<default>`.
    fn base(&self) -> (String, String) {
        let base = base_of(self.runner, self.repo_dir);
        let default = base.strip_prefix("origin/").unwrap_or(&base).to_string();
        (base, default)
    }

    fn fetch_base(&self) -> Result<String, Halt> {
        let (base, default) = self.base();
        self.git_fetch(self.repo_dir, &["fetch", "origin", &default], FETCH_WALL)?;
        Ok(base)
    }

    fn origin_head(&self, cwd: &Path, branch: &str) -> Result<Option<String>, Halt> {
        let full = format!("refs/heads/{branch}");
        let listed = self.git_read(cwd, &["ls-remote", "origin", &full], PROBE_WALL)?;
        Ok(listed.split_whitespace().next().map(str::to_string))
    }

    fn local_head(&self, branch: &str) -> Result<Option<String>, Halt> {
        let full = format!("refs/heads/{branch}");
        let args = ["rev-parse", "--verify", "-q", &full];
        let out = self.run("git", &args, self.repo_dir, PROBE_WALL)?;
        match out.code {
            0 => Ok(Some(out.stdout.trim().to_string())),
            1 => Ok(None),
            _ => Err(Halt::Failed(exit_line("git rev-parse", &out))),
        }
    }

    /// Refuses a branch that is no longer free to act on.
    fn still_free(&self, branch: &Branch) -> Result<(), Halt> {
        let refused = |why: &str| Err(Halt::Refused(why.to_string()));
        match (self.live_claim)(&branch.name) {
            Some(false) => {}
            Some(true) => return refused("its ticket has a live claim"),
            None => {
                return Err(Halt::Unsafe("its ticket's claim cannot be read".into()));
            }
        }
        if let Some(worktree) = &branch.worktree {
            let table = busy_pids(self.runner, self.repo_dir).map_err(Halt::Unsafe)?;
            if let Some(pid) = inside(&table, worktree) {
                return Err(Halt::Refused(format!(
                    "process {pid} works inside its worktree"
                )));
            }
        }
        // A head that cannot be read is not known to stand.
        let unread = |halt: Halt| match halt {
            Halt::Interrupted => Halt::Interrupted,
            halt @ (Halt::Refused(_)
            | Halt::Unsafe(_)
            | Halt::NotYet(_)
            | Halt::Queued(_)
            | Halt::Failed(_)
            | Halt::NeedsSession(_)) => {
                Halt::Unsafe(format!("its head cannot be read: {}", halt.reason()))
            }
        };
        let local = self.local_head(&branch.name).map_err(unread)?;
        let origin = self
            .origin_head(self.repo_dir, &branch.name)
            .map_err(unread)?;
        if local != branch.local || origin != branch.origin {
            return refused("its head moved since it was judged");
        }
        Ok(())
    }

    fn greengate_land(&self, dir: &Path, flags: &[&str], wall: Duration) -> Result<Out, Halt> {
        let mut args = vec!["GIT_TERMINAL_PROMPT=0", "greengate", "land"];
        args.extend_from_slice(flags);
        let out = self.run("env", &args, dir, wall)?;
        if out.code != 0 {
            return Err(Halt::Failed(exit_line("greengate land", &out)));
        }
        Ok(out)
    }

    /// Lands `dir`'s HEAD on origin's `branch` and nowhere else; the head
    /// pushed. `force` holds the flag of a rebase's lease push.
    fn land(&self, dir: &Path, branch: &str, force: &[&str]) -> Result<String, Halt> {
        let head = self.git(dir, &["rev-parse", "HEAD"], PROBE_WALL)?;
        let dry_flags = [&["--dry-run", "--json"], force].concat();
        let dry = self.greengate_land(dir, &dry_flags, DRY_RUN_WALL)?;
        let answer: serde_json::Value = serde_json::from_str(&dry.stdout)
            .map_err(|cause| Halt::Failed(format!("greengate land --dry-run: {cause}")))?;
        let Some(dst) = answer.get("dst").and_then(|dst| dst.as_str()) else {
            return Err(Halt::Failed("greengate land --dry-run names no dst".into()));
        };
        let wanted = format!("refs/heads/{branch}");
        if dst != wanted || branch == self.base().1 {
            return Err(Halt::Unsafe(format!(
                "greengate land would push to {}, not {wanted}",
                plain(dst)
            )));
        }
        let flags = [&["--json"], force].concat();
        self.greengate_land(dir, &flags, LAND_WALL)?;
        // Exit 0 is not proof: the branch must read at the head on origin.
        if self.origin_head(dir, branch)?.as_deref() != Some(head.as_str()) {
            return Err(Halt::Failed(
                "greengate land exited 0 but origin does not hold the head".into(),
            ));
        }
        Ok(head)
    }

    /// Where the throwaway worktree of `branch` goes.
    fn throwaway(&self, branch: &str) -> Result<PathBuf, Halt> {
        let parent = self.scratch.join(self.repo);
        std::fs::create_dir_all(&parent)
            .map_err(|cause| Halt::Failed(format!("{}: {cause}", parent.display())))?;
        Ok(parent.join(branch.replace('/', "-")))
    }

    /// Best effort: [`sweep_scratch`] removes what stays.
    fn discard(&self, path: &Path) {
        let path = path.to_string_lossy();
        let args = ["worktree", "remove", "--force", &path];
        let _ = self.git(self.repo_dir, &args, WORKTREE_WALL); // the next sweep retries
    }
}

/// Pushes an unpushed branch from its worktree, or from a throwaway one; the
/// head now on origin. A ticket branch honours and writes f208's marker.
pub fn push(actor: &Actor<'_>, branch: &Branch) -> Result<String, Halt> {
    actor.still_free(branch)?;
    let marker = ticket_of(&branch.name);
    if let Some((slug, id)) = marker {
        let fresh = read_marker(actor.marker_dir, slug, id).is_some_and(|(head, at)| {
            head == branch.head && actor.now.saturating_sub(at) < RETRY_SECS
        });
        if fresh {
            return Err(Halt::Refused("its push failed under an hour ago".into()));
        }
    }
    let landed = match &branch.worktree {
        Some(worktree) => actor.land(worktree, &branch.name, &[]),
        None => push_from_throwaway(actor, &branch.name),
    };
    let Some((slug, id)) = marker else {
        return landed;
    };
    match landed {
        Ok(head) => {
            clear_marker(actor.marker_dir, slug, id);
            Ok(head)
        }
        Err(Halt::Failed(why)) => {
            let noted = write_marker(actor.marker_dir, slug, id, &branch.head, actor.now);
            Err(Halt::Failed(format!("{why}{noted}")))
        }
        Err(halt) => Err(halt),
    }
}

fn push_from_throwaway(actor: &Actor<'_>, branch: &str) -> Result<String, Halt> {
    let path = actor.throwaway(branch)?;
    let at = path.to_string_lossy();
    let args = ["worktree", "add", &at, branch];
    actor.git(actor.repo_dir, &args, WORKTREE_WALL)?;
    let landed = actor.land(&path, branch, &[]);
    actor.discard(&path);
    landed
}

/// Opens a pull request of a pushed branch; its number and URL.
pub fn open_pr(actor: &Actor<'_>, branch: &Branch) -> Result<(u64, String), Halt> {
    actor.still_free(branch)?;
    let (base, default) = actor.base();
    let range = format!("{base}..{}", branch.head);
    let args = ["log", "--reverse", "--format=%s", &range, "--"];
    let log = actor.git(actor.repo_dir, &args, PROBE_WALL)?;
    let subjects: Vec<String> = log.lines().map(plain).collect();
    let Some(title) = subjects.first() else {
        return Err(Halt::Refused("no commit past the base".into()));
    };
    let listed: Vec<String> = subjects.iter().map(|line| format!("- {line}")).collect();
    let body = format!(
        "{}\n\nOpened by the greenlift tick, because the session that pushed this branch ended.",
        listed.join("\n")
    );
    let forge = Forge::open(actor.runner, actor.repo_dir, actor.netrc)?;
    Ok(forge.create(&branch.name, &default, title, &body)?)
}

/// Reruns the cancelled checks of the head (GitHub), once.
pub fn rerun(actor: &Actor<'_>, branch: &Branch, ledger: &mut Repository) -> Result<(), Halt> {
    actor.still_free(branch)?;
    let forge = Forge::open(actor.runner, actor.repo_dir, actor.netrc)?;
    forge.rerun_failed(&branch.head)?;
    ledger.record_rerun(&branch.head);
    Ok(())
}

/// What a rebase in turn came to.
pub struct Landing {
    /// The new head.
    pub landed: Result<String, Halt>,
    /// Why the merge line could not be read, each time it could not.
    pub unread: Vec<Unread>,
}

/// Rebases a green branch onto the fetched base in a throwaway worktree and
/// lands it on its own branch, in its turn of the merge line. `record` stores
/// the rebase before the push, so that a pass killed once origin took it keeps
/// the inherited review.
pub fn rebase_and_land(
    actor: &Actor<'_>,
    branch: &Branch,
    record: &mut dyn FnMut(Rebased) -> Result<(), Halt>,
) -> Landing {
    let halted = |halt: Halt| Landing {
        landed: Err(halt),
        unread: Vec::new(),
    };
    if let Err(halt) = actor.still_free(branch) {
        return halted(halt);
    }
    let number = branch.pr.as_ref().map(|(number, _)| *number);
    let asked = number.map(|number| turn::take(actor.checkout(), number));
    let unread = match asked {
        None | Some(Turn::Held | Turn::NoLine) => None,
        Some(Turn::Waiting(line)) => return halted(Halt::Queued(line)),
        Some(Turn::Foreign(line)) => return halted(Halt::Refused(line)),
        Some(Turn::Unreadable(why)) => Some(why),
        Some(Turn::Interrupted) => return halted(Halt::Interrupted),
    };
    let landed = rebase_apart(actor, branch, record);
    // A land runs for much of a place's life: renew it. A lost turn only
    // means `greengate ship` waits for it.
    let renewed = number
        .filter(|_| landed.is_ok())
        .map(|number| turn::take(actor.checkout(), number));
    let unrenewed = match renewed {
        None
        | Some(
            Turn::Held | Turn::NoLine | Turn::Waiting(_) | Turn::Foreign(_) | Turn::Interrupted,
        ) => None,
        Some(Turn::Unreadable(why)) => Some(why),
    };
    Landing {
        landed,
        unread: unread.into_iter().chain(unrenewed).collect(),
    }
}

/// The rebase and its land, in a throwaway worktree; the new head.
fn rebase_apart(
    actor: &Actor<'_>,
    branch: &Branch,
    record: &mut dyn FnMut(Rebased) -> Result<(), Halt>,
) -> Result<String, Halt> {
    let base = actor.fetch_base()?;
    let patch = patch_id(actor.runner, actor.repo_dir, &base, &branch.head);
    let path = actor.throwaway(&branch.name)?;
    let salvage = format!("{SALVAGE}{}", branch.name);
    let upstream = format!("origin/{}", branch.name);
    let at = path.to_string_lossy();
    let args = ["worktree", "add", "-b", &salvage, &at, &upstream];
    // A failed add leaves the branch alone: it may not be this pass's own.
    actor.git(actor.repo_dir, &args, WORKTREE_WALL)?;
    let mut rebased = |new_head: &str| {
        record(Rebased {
            old_head: branch.head.clone(),
            new_head: new_head.to_string(),
            old_reviewed: branch.facts.reviewed && patch.is_some(),
            patch_id: patch.clone().unwrap_or_default(),
        })
    };
    let landed = rebase_in(actor, &path, branch, (&base, &upstream), &mut rebased);
    actor.discard(&path);
    let delete = ["branch", "-D", &salvage];
    let _ = actor.git(actor.repo_dir, &delete, PROBE_WALL); // the next sweep retries
    landed
}

fn rebase_in(
    actor: &Actor<'_>,
    path: &Path,
    branch: &Branch,
    (base, upstream): (&str, &str),
    rebased: &mut dyn FnMut(&str) -> Result<(), Halt>,
) -> Result<String, Halt> {
    if actor.git(path, &["rev-parse", "HEAD"], PROBE_WALL)? != branch.head {
        return Err(Halt::Refused("its head moved since it was judged".into()));
    }
    let args = ["-c", "core.hooksPath=/dev/null", "rebase", base];
    let out = actor.run("git", &args, path, REBASE_WALL)?;
    if out.code != 0 {
        let unmerged = ["diff", "--name-only", "--diff-filter=U"];
        let conflicts = actor.git(path, &unmerged, PROBE_WALL)?;
        let _ = actor.git(path, &["rebase", "--abort"], REBASE_WALL); // the worktree goes next
        let why = exit_line("git rebase", &out);
        return Err(if conflicts.is_empty() {
            Halt::Failed(why)
        } else {
            Halt::NeedsSession(why)
        });
    }
    let set = format!("--set-upstream-to={upstream}");
    actor.git(path, &["branch", &set], PROBE_WALL)?;
    rebased(&actor.git(path, &["rev-parse", "HEAD"], PROBE_WALL)?)?;
    actor.land(path, &branch.name, &["--force"])
}

/// Merges the branch's pull request with `greengate ship`. A stop or signal
/// that arrived during the reads ends the step before `ship` starts, which
/// would otherwise run to its end.
pub fn merge(
    actor: &Actor<'_>,
    branch: &Branch,
    should_stop: &dyn Fn() -> bool,
) -> Result<(), Halt> {
    actor.still_free(branch)?;
    let Some((number, _)) = &branch.pr else {
        return Err(Halt::Refused("no pull request to merge".into()));
    };
    let base = actor.fetch_base()?;
    let args = ["merge-base", "--is-ancestor", &base, &branch.head];
    let ancestor = actor.run("git", &args, actor.repo_dir, PROBE_WALL)?;
    match ancestor.code {
        0 => {}
        1 => return Err(Halt::Queued("behind the base".into())),
        _ => return Err(Halt::Failed(exit_line("git merge-base", &ancestor))),
    }
    if should_stop() {
        return Err(Halt::Interrupted);
    }
    let number = number.to_string();
    let args = ["ship", &number, "--wait", "0", "--json"];
    let out = actor.run("greengate", &args, actor.repo_dir, SHIP_WALL)?;
    match out.code {
        0 => Ok(()),
        10 | 11 => Err(Halt::NotYet(exit_line("greengate ship", &out))),
        75 => Err(Halt::Queued(ship_line(&out))),
        12 if ship_said(&out, "status").as_deref() == Some("behind") => {
            Err(Halt::Queued(ship_line(&out)))
        }
        1 | 12 => Err(Halt::NeedsSession(exit_line("greengate ship", &out))),
        _ => Err(Halt::Failed(exit_line("greengate ship", &out))),
    }
}

/// A string of `greengate ship --json`, at the top or under `detail`.
fn ship_said(out: &Out, key: &str) -> Option<String> {
    let answer: serde_json::Value = serde_json::from_str(&out.stdout).ok()?;
    let said = answer.get(key).or_else(|| answer.get("detail")?.get(key))?;
    said.as_str().filter(|said| !said.is_empty()).map(plain)
}

/// What `ship` says it waits for.
fn ship_line(out: &Out) -> String {
    ship_said(out, "why").unwrap_or_else(|| exit_line("greengate ship", out))
}

/// Removes what a killed pass left: the worktrees under `scratch`, then the
/// [`SALVAGE`] branches no worktree holds.
pub fn sweep_scratch(actor: &Actor<'_>) -> Result<(), Halt> {
    let root = real(actor.scratch);
    let list = || -> Result<Vec<Worktree>, Halt> {
        let args = ["worktree", "list", "--porcelain"];
        Ok(parse_worktrees(&actor.git(
            actor.repo_dir,
            &args,
            PROBE_WALL,
        )?))
    };
    // The main checkout is listed first and never removed.
    for worktree in list()?.iter().skip(1) {
        if real(&worktree.path).starts_with(&root) {
            actor.discard(&worktree.path);
        }
    }
    let held: Vec<String> = list()?
        .into_iter()
        .filter_map(|worktree| worktree.branch)
        .collect();
    let prefix = format!("refs/heads/{SALVAGE}");
    let args = ["for-each-ref", "--format=%(refname)", &prefix];
    let salvage = actor.git(actor.repo_dir, &args, PROBE_WALL)?;
    let loose = salvage
        .lines()
        .filter(|full| !held.iter().any(|held| held == full));
    for full in loose {
        let name = full.strip_prefix("refs/heads/").unwrap_or(full);
        actor.git(actor.repo_dir, &["branch", "-D", name], PROBE_WALL)?;
    }
    Ok(())
}
